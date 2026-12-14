//! TCP/IP (DHCPv4, DNS, HTTP/1.0 & time sync) over ESP32-C6 SDIO (`IF_STA`) using `smoltcp`.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;

use smoltcp::iface::{Config as IfaceConfig, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::{dhcpv4, dns, tcp};
use smoltcp::time::Instant;
use smoltcp::wire::{
    DnsQueryType, EthernetAddress, HardwareAddress, IpAddress, IpCidr, Ipv4Address,
};

use crate::drivers::{c6_link, wifi};
use crate::kernel::executor;
use crate::kernel::sync::Mutex;
use crate::kernel::time;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HttpStatus {
    Idle,
    Busy,
    Done,
    Error,
}

struct C6StaPhy {
    mac: [u8; 6],
}

struct C6RxToken(Vec<u8>);
struct C6TxToken;

impl RxToken for C6RxToken {
    fn consume<R, F>(self, f: F) -> R
    where
        F: FnOnce(&[u8]) -> R,
    {
        f(&self.0)
    }
}

impl TxToken for C6TxToken {
    fn consume<R, F>(self, len: usize, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        let mut buf = vec![0u8; len];
        let res = f(&mut buf);
        if c6_link::is_ready() {
            if c6_link::send_frame(c6_link::IF_STA, 0, &buf).is_ok() {
                NET.with(|n| n.tx_pkts = n.tx_pkts.wrapping_add(1));
            }
        }
        res
    }
}

impl Device for C6StaPhy {
    type RxToken<'a>
        = C6RxToken
    where
        Self: 'a;
    type TxToken<'a>
        = C6TxToken
    where
        Self: 'a;

    fn receive(&mut self, _timestamp: Instant) -> Option<(Self::RxToken<'_>, Self::TxToken<'_>)> {
        if !c6_link::is_ready() {
            return None;
        }
        c6_link::pop_sta_rx().map(|pkt| {
            NET.with(|n| n.rx_pkts = n.rx_pkts.wrapping_add(1));
            (C6RxToken(pkt), C6TxToken)
        })
    }

    fn transmit(&mut self, _timestamp: Instant) -> Option<Self::TxToken<'_>> {
        if c6_link::is_ready() {
            Some(C6TxToken)
        } else {
            None
        }
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut caps = DeviceCapabilities::default();
        caps.medium = Medium::Ethernet;
        caps.max_transmission_unit = 1500;
        caps
    }
}

struct HttpRequest {
    host: String,
    port: u16,
    path: String,
}

struct NetState {
    ready: bool,
    ip: Option<[u8; 4]>,
    pending: Option<HttpRequest>,
    http_status: HttpStatus,
    http_body: Vec<u8>,
    http_err: &'static str,
    tx_pkts: u32,
    rx_pkts: u32,
}

static NET: Mutex<NetState> = Mutex::new(NetState {
    ready: false,
    ip: None,
    pending: None,
    http_status: HttpStatus::Idle,
    http_body: Vec::new(),
    http_err: "",
    tx_pkts: 0,
    rx_pkts: 0,
});

/// Start the TCP/IP network task over ESP32-C6 SDIO (`IF_STA`).
pub fn init() -> Result<(), &'static str> {
    if NET.with(|n| n.ready) {
        return Ok(());
    }
    let mac = wifi::get_mac().unwrap_or([0x9C, 0x9E, 0x6E, 0x5A, 0xAD, 0x9D]);
    NET.with(|n| n.ready = true);
    executor::spawn("net-c6", net_task(C6StaPhy { mac }));
    Ok(())
}

pub fn ip_addr() -> Option<[u8; 4]> {
    NET.with(|n| n.ip)
}

pub fn pkt_counts() -> (u32, u32) {
    NET.with(|n| (n.tx_pkts, n.rx_pkts))
}

pub fn is_online() -> bool {
    wifi::connect_status() == wifi::ConnectStatus::Connected && ip_addr().is_some()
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

pub fn request_http_get(host: &str, port: u16, path: &str) -> bool {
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
        });
        true
    })
}

pub fn request_time_sync() -> bool {
    request_http_get("clients3.google.com", 80, "/generate_204")
}

enum ClientPhase {
    Idle,
    Resolving {
        req: HttpRequest,
        query: dns::QueryHandle,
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

async fn net_task(mut phy: C6StaPhy) {
    let cfg = IfaceConfig::new(HardwareAddress::Ethernet(EthernetAddress(phy.mac)));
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
    let mut last_evt_poll = 0u64;

    loop {
        let now_ms = time::millis();
        if now_ms.saturating_sub(last_evt_poll) >= 100 {
            last_evt_poll = now_ms;
            wifi::poll_events();
        }

        let connected = wifi::connect_status() == wifi::ConnectStatus::Connected;
        if !connected && was_connected {
            NET.with(|n| {
                n.ip = None;
                if n.http_status == HttpStatus::Busy {
                    n.http_status = HttpStatus::Error;
                    n.http_err = "Wi-Fi disconnected";
                }
            });
            iface.update_ip_addrs(|addrs| addrs.clear());
            iface.routes_mut().remove_default_ipv4_route();
            sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).reset();
            sockets.get_mut::<tcp::Socket>(tcp_handle).abort();
            phase = ClientPhase::Idle;
        }
        was_connected = connected;

        if !connected {
            time::sleep_ms(50).await;
            continue;
        }

        let instant = Instant::from_millis(now_ms as i64);
        let _ = iface.poll(instant, &mut phy, &mut sockets);

        match sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).poll() {
            Some(dhcpv4::Event::Configured(config)) => {
                let ip = config.address.address();
                let octets = ip.octets();
                iface.update_ip_addrs(|addrs| {
                    addrs.clear();
                    let _ = addrs.push(IpCidr::Ipv4(config.address));
                });
                if let Some(router) = config.router {
                    let _ = iface.routes_mut().add_default_ipv4_route(router);
                }
                let mut dns_servers = Vec::new();
                for s in config.dns_servers.iter() {
                    dns_servers.push(IpAddress::Ipv4(*s));
                }
                if !dns_servers.is_empty() {
                    sockets
                        .get_mut::<dns::Socket>(dns_handle)
                        .update_servers(&dns_servers);
                }
                NET.with(|n| n.ip = Some(octets));
                crate::kprintln!(
                    "net: DHCP IP {}.{}.{}.{}",
                    octets[0],
                    octets[1],
                    octets[2],
                    octets[3]
                );
                // Automatically sync wall-clock time via HTTP Date header on DHCP lease.
                let _ = request_time_sync();
            }
            Some(dhcpv4::Event::Deconfigured) => {
                NET.with(|n| n.ip = None);
                iface.update_ip_addrs(|addrs| addrs.clear());
                iface.routes_mut().remove_default_ipv4_route();
            }
            None => {}
        }

        phase = step_http(
            phase,
            now_ms,
            &mut iface,
            &mut sockets,
            dns_handle,
            tcp_handle,
        );

        time::sleep_ms(10).await;
    }
}

fn step_http(
    phase: ClientPhase,
    now_ms: u64,
    iface: &mut Interface,
    sockets: &mut SocketSet<'_>,
    dns_handle: SocketHandle,
    tcp_handle: SocketHandle,
) -> ClientPhase {
    match phase {
        ClientPhase::Idle => {
            let pending = NET.with(|n| n.pending.take());
            let Some(req) = pending else {
                return ClientPhase::Idle;
            };
            if let Ok(ipv4) = req.host.parse::<Ipv4Address>() {
                let sock = sockets.get_mut::<tcp::Socket>(tcp_handle);
                sock.abort();
                let local_port = 49152 + ((now_ms & 0x3FFF) as u16);
                let _ = sock.connect(
                    iface.context(),
                    (IpAddress::Ipv4(ipv4), req.port),
                    local_port,
                );
                return ClientPhase::Connecting {
                    req,
                    ip: IpAddress::Ipv4(ipv4),
                    sent: false,
                    rx_buf: Vec::new(),
                    deadline_ms: now_ms + 8000,
                };
            }
            let dns_sock = sockets.get_mut::<dns::Socket>(dns_handle);
            match dns_sock.start_query(iface.context(), &req.host, DnsQueryType::A) {
                Ok(query) => ClientPhase::Resolving {
                    req,
                    query,
                    deadline_ms: now_ms + 5000,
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
        ClientPhase::Resolving {
            req,
            query,
            deadline_ms,
        } => {
            if now_ms > deadline_ms {
                NET.with(|n| {
                    n.http_status = HttpStatus::Error;
                    n.http_err = "DNS timeout";
                });
                return ClientPhase::Idle;
            }
            let dns_sock = sockets.get_mut::<dns::Socket>(dns_handle);
            match dns_sock.get_query_result(query) {
                Ok(addrs) => {
                    if let Some(&ip) = addrs.first() {
                        let sock = sockets.get_mut::<tcp::Socket>(tcp_handle);
                        sock.abort();
                        let local_port = 49152 + ((now_ms & 0x3FFF) as u16);
                        let _ = sock.connect(iface.context(), (ip, req.port), local_port);
                        ClientPhase::Connecting {
                            req,
                            ip,
                            sent: false,
                            rx_buf: Vec::new(),
                            deadline_ms: now_ms + 8000,
                        }
                    } else {
                        NET.with(|n| {
                            n.http_status = HttpStatus::Error;
                            n.http_err = "DNS empty result";
                        });
                        ClientPhase::Idle
                    }
                }
                Err(dns::GetQueryResultError::Pending) => ClientPhase::Resolving {
                    req,
                    query,
                    deadline_ms,
                },
                Err(_) => {
                    NET.with(|n| {
                        n.http_status = HttpStatus::Error;
                        n.http_err = "DNS lookup failed";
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
            let sock = sockets.get_mut::<tcp::Socket>(tcp_handle);
            if now_ms > deadline_ms {
                sock.abort();
                NET.with(|n| {
                    n.http_status = HttpStatus::Error;
                    n.http_err = "HTTP timeout";
                });
                return ClientPhase::Idle;
            }
            if !sent && sock.can_send() {
                let mut hdr = String::new();
                let _ = write!(
                    hdr,
                    "GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: esp32-os/0.1\r\nConnection: close\r\n\r\n",
                    req.path, req.host
                );
                if sock.send_slice(hdr.as_bytes()).is_ok() {
                    sent = true;
                }
            }
            while sock.can_recv() {
                let mut tmp = [0u8; 512];
                match sock.recv_slice(&mut tmp) {
                    Ok(n) if n > 0 => {
                        if rx_buf.len() < 32768 {
                            let take = n.min(32768 - rx_buf.len());
                            rx_buf.extend_from_slice(&tmp[..take]);
                        }
                    }
                    _ => break,
                }
            }
            if sent && !sock.may_recv() && sock.state() != tcp::State::SynSent {
                sock.close();
                if let Some(pos) = rx_buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    sync_clock_from_http_headers(&rx_buf[..pos]);
                    let body = rx_buf[pos + 4..].to_vec();
                    NET.with(|n| {
                        n.http_body = body;
                        n.http_status = HttpStatus::Done;
                    });
                } else {
                    NET.with(|n| {
                        n.http_body = rx_buf;
                        n.http_status = HttpStatus::Done;
                    });
                }
                return ClientPhase::Idle;
            }
            ClientPhase::Connecting {
                req,
                ip,
                sent,
                rx_buf,
                deadline_ms,
            }
        }
    }
}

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
        let mut day: Option<u8> = None;
        let mut month: Option<u8> = None;
        let mut year: Option<u16> = None;
        let mut hms: Option<(u8, u8, u8)> = None;
        for tok in rest.split_whitespace() {
            let b = tok.as_bytes();
            if b.len() == 8 && b[2] == b':' && b[5] == b':' {
                let d = |i: usize| b[i].wrapping_sub(b'0');
                if d(0) <= 9 && d(1) <= 9 && d(3) <= 9 && d(4) <= 9 && d(6) <= 9 && d(7) <= 9 {
                    let (hh, mm, ss) = (d(0) * 10 + d(1), d(3) * 10 + d(4), d(6) * 10 + d(7));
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
        if let (Some(y), Some(m), Some(d), Some((hh, mm, ss))) = (year, month, day, hms) {
            time::set_utc_datetime(y, m, d, hh, mm, ss);
            crate::drivers::rtc_pcf85063::sync_from_wall();
        }
        break;
    }
}
