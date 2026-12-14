//! TCP/IP (DHCP, DNS, HTTP/1.0 & HTTPS TLS 1.3 client) over ESP32-S3 Wi-Fi using `smoltcp`.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;

use embedded_io::{Read as IoRead, Write as IoWrite};
use embedded_tls::blocking::{TlsConnection, TlsContext};
use embedded_tls::{Aes128GcmSha256, TlsConfig, UnsecureProvider};
use esp_radio::wifi::{Interface as WifiInterface, WifiRxToken, WifiTxToken};
use rand_core::{CryptoRng, RngCore};
use smoltcp::iface::{Config as IfaceConfig, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::{dhcpv4, dns, tcp};
use smoltcp::time::Instant;
use smoltcp::wire::{
    DnsQueryType, EthernetAddress, HardwareAddress, IpAddress, IpCidr, Ipv4Address,
};

use crate::drivers::wifi_s3::{self, ConnectStatus};
use crate::kernel::executor;
use crate::kernel::sync::Mutex;
use crate::kernel::time;

struct WifiPhy {
    iface: WifiInterface,
}

struct RxTok(WifiRxToken);
struct TxTok(WifiTxToken);

impl RxToken for RxTok {
    fn consume<R, F>(self, f: F) -> R
    where
        F: FnOnce(&[u8]) -> R,
    {
        self.0.consume_token(|buf| f(buf))
    }
}

impl TxToken for TxTok {
    fn consume<R, F>(self, len: usize, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        self.0.consume_token(len, f)
    }
}

impl Device for WifiPhy {
    type RxToken<'a>
        = RxTok
    where
        Self: 'a;
    type TxToken<'a>
        = TxTok
    where
        Self: 'a;

    fn receive(&mut self, _timestamp: Instant) -> Option<(Self::RxToken<'_>, Self::TxToken<'_>)> {
        self.iface.receive().map(|(rx, tx)| (RxTok(rx), TxTok(tx)))
    }

    fn transmit(&mut self, _timestamp: Instant) -> Option<Self::TxToken<'_>> {
        self.iface.transmit().map(TxTok)
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut caps = DeviceCapabilities::default();
        caps.medium = Medium::Ethernet;
        caps.max_transmission_unit = 1500;
        caps
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HttpStatus {
    Idle,
    Busy,
    Done,
    Error,
}

struct HttpRequest {
    host: String,
    port: u16,
    path: String,
    use_tls: bool,
    post_body: Option<(String, Vec<u8>)>,
}

struct NetState {
    ready: bool,
    ip: Option<[u8; 4]>,
    pending: Option<HttpRequest>,
    http_status: HttpStatus,
    http_body: Vec<u8>,
    http_err: &'static str,
}

impl NetState {
    const fn new() -> Self {
        Self {
            ready: false,
            ip: None,
            pending: None,
            http_status: HttpStatus::Idle,
            http_body: Vec::new(),
            http_err: "",
        }
    }
}

static NET: Mutex<NetState> = Mutex::new(NetState::new());

/// Start the TCP/IP network task (must be called after `wifi_s3::init`).
pub fn init() -> Result<(), &'static str> {
    let wifi_iface = WifiInterface::try_station().ok_or("station interface unavailable")?;
    let phy = WifiPhy { iface: wifi_iface };
    NET.with(|n| n.ready = true);
    executor::spawn("net", net_task(phy));
    Ok(())
}

pub fn ip_addr() -> Option<[u8; 4]> {
    NET.with(|n| n.ip)
}

pub fn is_online() -> bool {
    wifi_s3::connect_status() == ConnectStatus::Connected && ip_addr().is_some()
}

pub fn http_status() -> HttpStatus {
    NET.with(|n| n.http_status)
}

pub fn http_error() -> &'static str {
    NET.with(|n| n.http_err)
}

pub fn take_http_body() -> Vec<u8> {
    NET.with(|n| core::mem::take(&mut n.http_body))
}

/// Queue an asynchronous HTTP/1.0 GET request.
pub fn request_http_get(host: &str, port: u16, path: &str) -> bool {
    queue_request(host, port, path, false, None)
}

/// Queue an asynchronous HTTPS/1.0 GET request.
pub fn request_https_get(host: &str, port: u16, path: &str) -> bool {
    queue_request(host, port, path, true, None)
}

/// Sync real UTC time from Google's HTTP Date header (`clients3.google.com/generate_204`).
pub fn request_time_sync() -> bool {
    queue_request("clients3.google.com", 80, "/generate_204", false, None)
}

/// Queue an asynchronous HTTPS (TLS 1.3) POST request.
pub fn request_https_post(
    host: &str,
    port: u16,
    path: &str,
    content_type: &str,
    body: &[u8],
) -> bool {
    queue_request(
        host,
        port,
        path,
        true,
        Some((String::from(content_type), body.to_vec())),
    )
}

fn queue_request(
    host: &str,
    port: u16,
    path: &str,
    use_tls: bool,
    post_body: Option<(String, Vec<u8>)>,
) -> bool {
    if !is_online() {
        return false;
    }
    NET.with(|n| {
        if n.http_status == HttpStatus::Busy {
            return false;
        }
        n.http_status = HttpStatus::Busy;
        n.http_body.clear();
        n.http_err = "";
        n.pending = Some(HttpRequest {
            host: String::from(host),
            port,
            path: String::from(path),
            use_tls,
            post_body,
        });
        true
    })
}

enum ClientPhase {
    Idle,
    Resolving {
        req: HttpRequest,
        query: smoltcp::socket::dns::QueryHandle,
        deadline_ms: u64,
    },
    Connecting {
        req: HttpRequest,
        ip: IpAddress,
        sent: bool,
        rx_buf: Vec<u8>,
        deadline_ms: u64,
    },
}

async fn net_task(mut phy: WifiPhy) {
    let mac = phy.iface.mac_address();
    let cfg = IfaceConfig::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
    let now = Instant::from_millis(time::millis() as i64);
    let mut iface = Interface::new(cfg, &mut phy, now);

    let mut sockets = SocketSet::new(vec![]);
    let dhcp_handle = sockets.add(dhcpv4::Socket::new());
    let dns_handle = sockets.add(dns::Socket::new(
        &[IpAddress::Ipv4(Ipv4Address::new(8, 8, 8, 8))],
        vec![],
    ));

    let tcp_rx = tcp::SocketBuffer::new(vec![0u8; 8192]);
    let tcp_tx = tcp::SocketBuffer::new(vec![0u8; 4096]);
    let tcp_handle: SocketHandle = sockets.add(tcp::Socket::new(tcp_rx, tcp_tx));

    let mut was_connected = false;
    let mut phase = ClientPhase::Idle;

    loop {
        let connected = wifi_s3::connect_status() == ConnectStatus::Connected;
        if !connected && was_connected {
            NET.with(|n| {
                n.ip = None;
                if n.http_status == HttpStatus::Busy {
                    n.http_status = HttpStatus::Error;
                    n.http_err = "Wi-Fi disconnected";
                }
            });
            sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).reset();
            phase = ClientPhase::Idle;
        }
        was_connected = connected;

        let ts = Instant::from_millis(time::millis() as i64);
        iface.poll(ts, &mut phy, &mut sockets);

        if connected {
            if let Some(ev) = sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).poll() {
                match ev {
                    dhcpv4::Event::Configured(config) => {
                        let octets = config.address.address().octets();
                        iface.update_ip_addrs(|addrs| {
                            addrs.clear();
                            let _ = addrs.push(IpCidr::Ipv4(config.address));
                        });
                        if let Some(router) = config.router {
                            let _ = iface.routes_mut().add_default_ipv4_route(router);
                        }
                        let mut dns_list = [IpAddress::Ipv4(Ipv4Address::new(8, 8, 8, 8)); 2];
                        let mut dns_cnt = 0usize;
                        for s in config.dns_servers.iter() {
                            if dns_cnt < 2 {
                                dns_list[dns_cnt] = IpAddress::Ipv4(*s);
                                dns_cnt += 1;
                            }
                        }
                        if dns_cnt == 0 {
                            dns_cnt = 1;
                        }
                        sockets
                            .get_mut::<dns::Socket>(dns_handle)
                            .update_servers(&dns_list[..dns_cnt]);

                        NET.with(|n| n.ip = Some(octets));
                        crate::kprintln!(
                            "net: DHCP IP {}.{}.{}.{}",
                            octets[0],
                            octets[1],
                            octets[2],
                            octets[3]
                        );
                        // Auto-sync real-time UTC clock from Internet server on first DHCP lease.
                        if !crate::kernel::time::is_wall_synced() {
                            let _ = request_time_sync();
                        }
                        #[cfg(feature = "has-display")]
                        crate::gui::mark_dirty();
                    }
                    dhcpv4::Event::Deconfigured => {
                        iface.update_ip_addrs(|addrs| addrs.clear());
                        let _ = iface.routes_mut().remove_default_ipv4_route();
                        NET.with(|n| n.ip = None);
                        #[cfg(feature = "has-display")]
                        crate::gui::mark_dirty();
                    }
                }
            }
        }

        // Advance HTTP client state machine.
        phase = match phase {
            ClientPhase::Idle => {
                let next_req = NET.with(|n| n.pending.take());
                if let Some(req) = next_req {
                    let dns_sock = sockets.get_mut::<dns::Socket>(dns_handle);
                    match dns_sock.start_query(iface.context(), &req.host, DnsQueryType::A) {
                        Ok(query) => ClientPhase::Resolving {
                            req,
                            query,
                            deadline_ms: time::millis() + 6000,
                        },
                        Err(_) => {
                            NET.with(|n| {
                                n.http_status = HttpStatus::Error;
                                n.http_err = "DNS query failed";
                            });
                            ClientPhase::Idle
                        }
                    }
                } else {
                    ClientPhase::Idle
                }
            }
            ClientPhase::Resolving {
                req,
                query,
                deadline_ms,
            } => {
                let dns_sock = sockets.get_mut::<dns::Socket>(dns_handle);
                match dns_sock.get_query_result(query) {
                    Ok(addrs) => {
                        if let Some(&ip) = addrs.first() {
                            let tcp_sock = sockets.get_mut::<tcp::Socket>(tcp_handle);
                            tcp_sock.abort();
                            let local_port = 49152 + (time::millis() % 10000) as u16;
                            if tcp_sock
                                .connect(iface.context(), (ip, req.port), local_port)
                                .is_ok()
                            {
                                if req.use_tls {
                                    match run_https_request(
                                        &mut phy,
                                        &mut iface,
                                        &mut sockets,
                                        tcp_handle,
                                        &req,
                                    ) {
                                        Ok(body) => {
                                            NET.with(|n| {
                                                n.http_body = body;
                                                n.http_status = HttpStatus::Done;
                                            });
                                        }
                                        Err(err) => {
                                            NET.with(|n| {
                                                n.http_status = HttpStatus::Error;
                                                n.http_err = err;
                                            });
                                        }
                                    }
                                    sockets.get_mut::<tcp::Socket>(tcp_handle).abort();
                                    #[cfg(feature = "has-display")]
                                    crate::gui::mark_dirty();
                                    ClientPhase::Idle
                                } else {
                                    ClientPhase::Connecting {
                                        req,
                                        ip,
                                        sent: false,
                                        rx_buf: Vec::new(),
                                        deadline_ms: time::millis() + 8000,
                                    }
                                }
                            } else {
                                NET.with(|n| {
                                    n.http_status = HttpStatus::Error;
                                    n.http_err = "TCP connect failed";
                                });
                                ClientPhase::Idle
                            }
                        } else {
                            NET.with(|n| {
                                n.http_status = HttpStatus::Error;
                                n.http_err = "DNS empty result";
                            });
                            ClientPhase::Idle
                        }
                    }
                    Err(dns::GetQueryResultError::Pending) => {
                        if time::millis() > deadline_ms {
                            NET.with(|n| {
                                n.http_status = HttpStatus::Error;
                                n.http_err = "DNS timeout";
                            });
                            ClientPhase::Idle
                        } else {
                            ClientPhase::Resolving {
                                req,
                                query,
                                deadline_ms,
                            }
                        }
                    }
                    Err(_) => {
                        NET.with(|n| {
                            n.http_status = HttpStatus::Error;
                            n.http_err = "DNS failed";
                        });
                        ClientPhase::Idle
                    }
                }
            }
            ClientPhase::Connecting {
                req,
                ip,
                mut sent,
                mut rx_buf,
                deadline_ms,
            } => {
                let tcp_sock = sockets.get_mut::<tcp::Socket>(tcp_handle);
                if !sent && tcp_sock.may_send() {
                    let mut hdr = String::new();
                    let _ = write!(
                        hdr,
                        "GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: esp32-os/0.1\r\nAccept: */*\r\nConnection: close\r\n\r\n",
                        req.path, req.host
                    );
                    if tcp_sock.send_slice(hdr.as_bytes()).is_ok() {
                        sent = true;
                    }
                }

                if tcp_sock.can_recv() {
                    let _ = tcp_sock.recv(|data| {
                        let cap = (96 * 1024usize).saturating_sub(rx_buf.len());
                        let take = data.len().min(cap);
                        rx_buf.extend_from_slice(&data[..take]);
                        (data.len(), ())
                    });
                }

                let finished = sent && !tcp_sock.may_recv() && !tcp_sock.can_recv();
                if finished || (!rx_buf.is_empty() && !tcp_sock.is_active()) {
                    tcp_sock.close();
                    let body = strip_http_headers(&rx_buf);
                    NET.with(|n| {
                        n.http_body = body;
                        n.http_status = HttpStatus::Done;
                    });
                    #[cfg(feature = "has-display")]
                    crate::gui::mark_dirty();
                    ClientPhase::Idle
                } else if time::millis() > deadline_ms {
                    tcp_sock.abort();
                    NET.with(|n| {
                        n.http_status = HttpStatus::Error;
                        n.http_err = "HTTP timeout";
                    });
                    #[cfg(feature = "has-display")]
                    crate::gui::mark_dirty();
                    ClientPhase::Idle
                } else {
                    let _ = ip;
                    ClientPhase::Connecting {
                        req,
                        ip,
                        sent,
                        rx_buf,
                        deadline_ms,
                    }
                }
            }
        };

        time::sleep_ms(10).await;
    }
}

fn strip_http_headers(raw: &[u8]) -> Vec<u8> {
    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
        sync_clock_from_http_headers(&raw[..pos]);
        raw[pos + 4..].to_vec()
    } else {
        raw.to_vec()
    }
}

/// Parse RFC 7231 `Date: Day, DD Mon YYYY HH:MM:SS GMT` header and sync full UTC date & time.
fn sync_clock_from_http_headers(hdr_bytes: &[u8]) {
    let Ok(hdr) = core::str::from_utf8(hdr_bytes) else {
        return;
    };
    for line in hdr.lines() {
        let trimmed = line.trim();
        let rest = if let Some(r) = trimmed.strip_prefix("Date:") {
            r
        } else if let Some(r) = trimmed.strip_prefix("date:") {
            r
        } else {
            continue;
        };
        // Format: "Thu, 10 Dec 2026 07:17:43 GMT"
        let mut day: Option<u8> = None;
        let mut month: Option<u8> = None;
        let mut year: Option<u16> = None;
        let mut hms: Option<(u8, u8, u8)> = None;

        for tok in rest.split_whitespace() {
            let b = tok.as_bytes();
            if b.len() == 8 && b[2] == b':' && b[5] == b':' {
                let d = |i: usize| b[i].wrapping_sub(b'0');
                if d(0) <= 9 && d(1) <= 9 && d(3) <= 9 && d(4) <= 9 && d(6) <= 9 && d(7) <= 9 {
                    let hh = d(0) * 10 + d(1);
                    let mm = d(3) * 10 + d(4);
                    let ss = d(6) * 10 + d(7);
                    if hh < 24 && mm < 60 && ss < 60 {
                        hms = Some((hh, mm, ss));
                    }
                }
            } else if b.len() == 4 && b.iter().all(|c| c.is_ascii_digit()) {
                if let Ok(y) = tok.parse::<u16>() {
                    if (2020..=2099).contains(&y) {
                        year = Some(y);
                    }
                }
            } else if (1..=2).contains(&b.len()) && b.iter().all(|c| c.is_ascii_digit()) {
                if let Ok(dd) = tok.parse::<u8>() {
                    if (1..=31).contains(&dd) && day.is_none() {
                        day = Some(dd);
                    }
                }
            } else if month.is_none() {
                month = match tok {
                    "Jan" => Some(1),
                    "Feb" => Some(2),
                    "Mar" => Some(3),
                    "Apr" => Some(4),
                    "May" => Some(5),
                    "Jun" => Some(6),
                    "Jul" => Some(7),
                    "Aug" => Some(8),
                    "Sep" => Some(9),
                    "Oct" => Some(10),
                    "Nov" => Some(11),
                    "Dec" => Some(12),
                    _ => None,
                };
            }
        }

        if let Some((hh, mm, ss)) = hms {
            let first_sync = !crate::kernel::time::is_wall_synced();
            if let (Some(y), Some(mo), Some(da)) = (year, month, day) {
                crate::kernel::time::set_utc_datetime(y, mo, da, hh, mm, ss);
            } else {
                crate::kernel::time::set_utc_hms(hh, mm, ss);
            }
            crate::drivers::rtc_pcf85063::sync_from_wall();
            if first_sync {
                let tz = crate::kernel::time::tz_offset_hours();
                if let Some(dt) = crate::kernel::time::wall_datetime() {
                    crate::kprintln!(
                        "time: synced {:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC -> {}, {:02}/{:02}/{:04} {:02}:{:02}:{:02} (UTC{:+})",
                        year.unwrap_or(dt.year),
                        month.unwrap_or(dt.month),
                        day.unwrap_or(dt.day),
                        hh,
                        mm,
                        ss,
                        dt.weekday_str(),
                        dt.day,
                        dt.month,
                        dt.year,
                        dt.hour,
                        dt.minute,
                        dt.second,
                        tz
                    );
                }
            }
            return;
        }
    }
}

struct EspHwRng;

impl RngCore for EspHwRng {
    fn next_u32(&mut self) -> u32 {
        esp_hal::rng::Rng::new().random()
    }

    fn next_u64(&mut self) -> u64 {
        let hi = self.next_u32() as u64;
        let lo = self.next_u32() as u64;
        (hi << 32) | lo
    }

    fn fill_bytes(&mut self, dest: &mut [u8]) {
        let rng = esp_hal::rng::Rng::new();
        for chunk in dest.chunks_mut(4) {
            let v = rng.random().to_le_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

impl CryptoRng for EspHwRng {}

#[derive(Debug, Clone, Copy)]
struct SmolIoErr(embedded_io::ErrorKind);

impl core::fmt::Display for SmolIoErr {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl core::error::Error for SmolIoErr {}

impl embedded_io::Error for SmolIoErr {
    fn kind(&self) -> embedded_io::ErrorKind {
        self.0
    }
}

struct SmoltcpTlsStream<'a, 'b> {
    phy: &'a mut WifiPhy,
    iface: &'a mut Interface,
    sockets: &'a mut SocketSet<'b>,
    handle: SocketHandle,
    deadline_ms: u64,
}

impl<'a, 'b> SmoltcpTlsStream<'a, 'b> {
    fn poll_net(&mut self) {
        let ts = Instant::from_millis(time::millis() as i64);
        self.iface.poll(ts, self.phy, self.sockets);
    }
}

impl<'a, 'b> embedded_io::ErrorType for SmoltcpTlsStream<'a, 'b> {
    type Error = SmolIoErr;
}

impl<'a, 'b> IoRead for SmoltcpTlsStream<'a, 'b> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        let delay = esp_hal::delay::Delay::new();
        loop {
            self.poll_net();
            let sock = self.sockets.get_mut::<tcp::Socket>(self.handle);
            if sock.can_recv() {
                match sock.recv_slice(buf) {
                    Ok(n) if n > 0 => return Ok(n),
                    Ok(_) => {}
                    Err(_) => return Err(SmolIoErr(embedded_io::ErrorKind::Other)),
                }
            } else if !sock.may_recv() || !sock.is_active() {
                return Ok(0);
            }
            if time::millis() > self.deadline_ms {
                return Err(SmolIoErr(embedded_io::ErrorKind::TimedOut));
            }
            delay.delay_millis(2);
        }
    }
}

impl<'a, 'b> IoWrite for SmoltcpTlsStream<'a, 'b> {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        let delay = esp_hal::delay::Delay::new();
        loop {
            self.poll_net();
            let sock = self.sockets.get_mut::<tcp::Socket>(self.handle);
            if sock.can_send() {
                match sock.send_slice(buf) {
                    Ok(n) if n > 0 => {
                        self.poll_net();
                        return Ok(n);
                    }
                    Ok(_) => {}
                    Err(_) => return Err(SmolIoErr(embedded_io::ErrorKind::Other)),
                }
            } else if !sock.may_send() || !sock.is_active() {
                return Err(SmolIoErr(embedded_io::ErrorKind::BrokenPipe));
            }
            if time::millis() > self.deadline_ms {
                return Err(SmolIoErr(embedded_io::ErrorKind::TimedOut));
            }
            delay.delay_millis(2);
        }
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        self.poll_net();
        Ok(())
    }
}

fn run_https_request<'b>(
    phy: &mut WifiPhy,
    iface: &mut Interface,
    sockets: &mut SocketSet<'b>,
    tcp_handle: SocketHandle,
    req: &HttpRequest,
) -> Result<Vec<u8>, &'static str> {
    let deadline_ms = time::millis() + 12_000;
    let delay = esp_hal::delay::Delay::new();

    // Wait for TCP handshake to complete.
    loop {
        let ts = Instant::from_millis(time::millis() as i64);
        iface.poll(ts, phy, sockets);
        let sock = sockets.get_mut::<tcp::Socket>(tcp_handle);
        if sock.may_send() {
            break;
        }
        if !sock.is_active() {
            return Err("TLS TCP closed");
        }
        if time::millis() > deadline_ms {
            return Err("TLS TCP timeout");
        }
        delay.delay_millis(2);
    }

    // Allocate 16 KiB TLS record buffers in PSRAM (> 4 KiB routes to PSRAM heap).
    let mut read_buf = vec![0u8; 16_384];
    let mut write_buf = vec![0u8; 16_384];

    let stream = SmoltcpTlsStream {
        phy,
        iface,
        sockets,
        handle: tcp_handle,
        deadline_ms,
    };

    let config = TlsConfig::new()
        .with_server_name(&req.host)
        .enable_rsa_signatures();
    let mut tls = TlsConnection::new(stream, &mut read_buf, &mut write_buf);
    tls.open(TlsContext::new(
        &config,
        UnsecureProvider::new::<Aes128GcmSha256>(EspHwRng),
    ))
    .map_err(|_| "TLS handshake failed")?;

    let mut hdr = String::new();
    if let Some((ct, body)) = &req.post_body {
        let _ = write!(
            hdr,
            "POST {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: esp32-os/0.1\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            req.path,
            req.host,
            ct,
            body.len()
        );
        tls.write_all(hdr.as_bytes())
            .map_err(|_| "TLS write hdr failed")?;
        tls.write_all(body).map_err(|_| "TLS write body failed")?;
    } else {
        let _ = write!(
            hdr,
            "GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: esp32-os/0.1\r\nAccept: */*\r\nConnection: close\r\n\r\n",
            req.path, req.host
        );
        tls.write_all(hdr.as_bytes())
            .map_err(|_| "TLS write failed")?;
    }
    let _ = tls.flush();

    let mut rx_buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        match tls.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let cap = (32 * 1024usize).saturating_sub(rx_buf.len());
                let take = n.min(cap);
                rx_buf.extend_from_slice(&chunk[..take]);
                if rx_buf.len() >= 32 * 1024 {
                    break;
                }
            }
            Err(_) => {
                if !rx_buf.is_empty() {
                    break;
                }
                return Err("TLS read failed");
            }
        }
    }

    let _ = tls.close();
    Ok(strip_http_headers(&rx_buf))
}
