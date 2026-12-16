//! TCP/IP (DHCP, DNS, HTTP/1.0 & HTTPS TLS 1.3 client) over ESP32-S3 Wi-Fi using `smoltcp`.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use esp_radio::wifi::{Interface as WifiInterface, WifiRxToken, WifiTxToken};
use smoltcp::iface::{Config as IfaceConfig, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::{dhcpv4, dns, tcp};
use smoltcp::time::Instant;
use smoltcp::wire::{EthernetAddress, HardwareAddress, IpAddress, IpCidr, Ipv4Address};

use crate::drivers::wifi_s3::{self, ConnectStatus};
use crate::kernel::executor;
use crate::kernel::sync::Mutex;
use crate::kernel::time;

pub use super::http::HttpStatus;
use super::http::{ClientPhase, HttpMailbox};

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

struct NetState {
    ready: bool,
    ip: Option<[u8; 4]>,
}

impl NetState {
    const fn new() -> Self {
        Self {
            ready: false,
            ip: None,
        }
    }
}

static NET: Mutex<NetState> = Mutex::new(NetState::new());
static HTTP: Mutex<HttpMailbox> = Mutex::new(HttpMailbox::new());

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
    HTTP.with(|h| h.status)
}

pub fn http_error() -> &'static str {
    HTTP.with(|h| h.err)
}

pub fn take_http_body() -> Vec<u8> {
    HTTP.with(|h| core::mem::take(&mut h.body))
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
    HTTP.with(|h| h.queue(host, port, path, use_tls, post_body))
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
            NET.with(|n| n.ip = None);
            HTTP.with(|h| h.on_disconnect());
            iface.update_ip_addrs(|addrs| addrs.clear());
            iface.routes_mut().remove_default_ipv4_route();
            sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).reset();
            sockets.get_mut::<tcp::Socket>(tcp_handle).abort();
            phase = ClientPhase::Idle;
            #[cfg(feature = "has-display")]
            crate::gui::mark_dirty();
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
        phase = super::http::step_client(
            phase,
            time::millis(),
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
