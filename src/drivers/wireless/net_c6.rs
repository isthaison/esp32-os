//! TCP/IP (DHCPv4, DNS, HTTP/1.0 & time sync) over ESP32-C6 SDIO (`IF_STA`) using `smoltcp`.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use smoltcp::iface::{Config as IfaceConfig, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::{dhcpv4, dns, tcp};
use smoltcp::time::Instant;
use smoltcp::wire::{EthernetAddress, HardwareAddress, IpAddress, IpCidr, Ipv4Address};

use crate::drivers::{c6_link, wifi};
use crate::kernel::executor;
use crate::kernel::sync::Mutex;
use crate::kernel::time;

pub use super::http::HttpStatus;
use super::http::{ClientPhase, HttpMailbox};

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

struct NetState {
    ready: bool,
    ip: Option<[u8; 4]>,
    tx_pkts: u32,
    rx_pkts: u32,
}

static NET: Mutex<NetState> = Mutex::new(NetState {
    ready: false,
    ip: None,
    tx_pkts: 0,
    rx_pkts: 0,
});

static HTTP: Mutex<HttpMailbox> = Mutex::new(HttpMailbox::new());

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
    HTTP.with(|h| h.status)
}

pub fn http_error() -> &'static str {
    HTTP.with(|h| h.err)
}

pub fn take_http_body() -> Vec<u8> {
    HTTP.with(|h| core::mem::take(&mut h.body))
}

pub fn request_http_get(host: &str, port: u16, path: &str) -> bool {
    queue_request(host, port, path, false, None)
}

pub fn request_https_get(host: &str, port: u16, path: &str) -> bool {
    queue_request(host, port, path, true, None)
}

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
    HTTP.with(|h| h.queue(host, port, path, use_tls, post_body))
}

pub fn request_time_sync() -> bool {
    request_http_get("clients3.google.com", 80, "/generate_204")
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
            NET.with(|n| n.ip = None);
            HTTP.with(|h| h.on_disconnect());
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

        phase = super::http::step_client(
            phase,
            now_ms,
            &mut phy,
            &mut iface,
            &mut sockets,
            dns_handle,
            tcp_handle,
            &HTTP,
        );

        time::sleep_ms(10).await;
    }
}
