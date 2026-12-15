//! TCP/IP (DHCP, DNS, HTTP/1.0 & HTTPS TLS 1.3 client) over ESP32-S3 Wi-Fi using `smoltcp`.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;

use esp_radio::wifi::{Interface as WifiInterface, WifiRxToken, WifiTxToken};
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
    redirects: u8,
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
            redirects: 0,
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
                    if let Ok(ipv4) = req.host.parse::<Ipv4Address>() {
                        connect_or_tls(
                            req,
                            IpAddress::Ipv4(ipv4),
                            &mut phy,
                            &mut iface,
                            &mut sockets,
                            tcp_handle,
                        )
                    } else {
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
                            connect_or_tls(req, ip, &mut phy, &mut iface, &mut sockets, tcp_handle)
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
                        let cap = super::http::MAX_HTTP_RX.saturating_sub(rx_buf.len());
                        let take = data.len().min(cap);
                        rx_buf.extend_from_slice(&data[..take]);
                        (data.len(), ())
                    });
                }

                let finished = sent && !tcp_sock.may_recv() && !tcp_sock.can_recv();
                if finished || (!rx_buf.is_empty() && !tcp_sock.is_active()) {
                    tcp_sock.close();
                    handle_parsed_response(&req, &rx_buf);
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

fn handle_parsed_response(req: &HttpRequest, raw: &[u8]) {
    match super::http::parse_response(raw, &req.host, req.port, req.use_tls) {
        super::http::ParsedHttp::Ok(body) => {
            NET.with(|n| {
                n.http_body = body;
                n.http_status = HttpStatus::Done;
            });
            #[cfg(feature = "has-display")]
            crate::gui::mark_dirty();
        }
        super::http::ParsedHttp::Redirect(target) => {
            if req.redirects >= super::http::MAX_REDIRECTS {
                NET.with(|n| {
                    n.http_status = HttpStatus::Error;
                    n.http_err = "Too many redirects";
                });
                #[cfg(feature = "has-display")]
                crate::gui::mark_dirty();
            } else {
                NET.with(|n| {
                    n.pending = Some(HttpRequest {
                        host: target.host,
                        port: target.port,
                        path: target.path,
                        use_tls: target.use_tls,
                        post_body: None,
                        redirects: req.redirects + 1,
                    });
                });
            }
        }
        super::http::ParsedHttp::Err(err) => {
            NET.with(|n| {
                n.http_status = HttpStatus::Error;
                n.http_err = err;
            });
            #[cfg(feature = "has-display")]
            crate::gui::mark_dirty();
        }
    }
}

fn connect_or_tls<'b>(
    req: HttpRequest,
    ip: IpAddress,
    phy: &mut WifiPhy,
    iface: &mut Interface,
    sockets: &mut SocketSet<'b>,
    tcp_handle: SocketHandle,
) -> ClientPhase {
    let tcp_sock = sockets.get_mut::<tcp::Socket>(tcp_handle);
    tcp_sock.abort();
    let local_port = 49152 + (time::millis() % 10000) as u16;
    if tcp_sock
        .connect(iface.context(), (ip, req.port), local_port)
        .is_err()
    {
        NET.with(|n| {
            n.http_status = HttpStatus::Error;
            n.http_err = "TCP connect failed";
        });
        return ClientPhase::Idle;
    }
    if req.use_tls {
        let res = super::http::run_https_request(
            phy,
            iface,
            sockets,
            tcp_handle,
            &req.host,
            &req.path,
            req.post_body.as_ref(),
        );
        sockets.get_mut::<tcp::Socket>(tcp_handle).abort();
        match res {
            Ok(raw) => handle_parsed_response(&req, &raw),
            Err(err) => {
                NET.with(|n| {
                    n.http_status = HttpStatus::Error;
                    n.http_err = err;
                });
                #[cfg(feature = "has-display")]
                crate::gui::mark_dirty();
            }
        }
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
}
