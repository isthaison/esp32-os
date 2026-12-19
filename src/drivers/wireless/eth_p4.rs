//! Wired RMII Ethernet + `smoltcp` TCP/IP stack (DHCPv4, DNS, HTTP/1.0, HTTPS TLS 1.3)
//! for ESP32-P4 boards with an external RMII PHY (e.g. IP101GRI on ESP32-P4-Function-EV
//! and Waveshare ESP32-P4-NANO).
//!
//! Uses `esp-hal`'s bare-metal EMAC peripheral (`esp_hal::ethernet`) on the fixed ESP32-P4
//! IOMUX RMII pins (`REF_CLK=GPIO50`, `RXD0=GPIO29`, `RXD1=GPIO30`, `CRS_DV=GPIO28`,
//! `TXD0=GPIO34`, `TXD1=GPIO35`, `TX_EN=GPIO49`) plus board-configured `MDC`, `MDIO`, and
//! active-low hardware `PHY_RST`.

use core::sync::atomic::{AtomicBool, Ordering};

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use esp_hal::Blocking;
use esp_hal::delay::Delay;
use esp_hal::ethernet::clock::ExternalRefClock;
use esp_hal::ethernet::mac::{Duplex, Speed};
use esp_hal::ethernet::phy::generic::GenericPhy;
use esp_hal::ethernet::{Error as EthError, Ethernet, EthernetDmaStorage, RmiiPinBundle};
use esp_hal::gpio::{AnyPin, Level, Output, OutputConfig};
use esp_hal::peripherals::{ETH, GPIO28, GPIO29, GPIO30, GPIO34, GPIO35, GPIO49, GPIO50};
use smoltcp::iface::{Config as IfaceConfig, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::{dhcpv4, dns, tcp};
use smoltcp::time::Instant;
use smoltcp::wire::{EthernetAddress, HardwareAddress, IpAddress, Ipv4Address};

use crate::boards::EthernetProfile;
use crate::kernel::executor;
use crate::kernel::sync::Mutex;
use crate::kernel::time;

pub use super::http::HttpStatus;
use super::http::{ClientPhase, HttpMailbox};

/// 4 RX + 4 TX descriptors (~12.5 KiB internal SRAM) — plenty for HTTP/TLS/DHCP
/// without crowding the heap or DSI VDMA buffers.
static mut ETH_DMA: EthernetDmaStorage<4, 4> = EthernetDmaStorage::new();
static DMA_TAKEN: AtomicBool = AtomicBool::new(false);

/// Summary returned by [`init`] for boot diagnostics.
#[derive(Clone, Copy)]
pub struct EthInfo {
    pub mac: [u8; 6],
    pub phy_addr: Option<u8>,
}

struct EthState {
    ready: bool,
    link_up: bool,
    speed_mbps: u16,
    full_duplex: bool,
    mac: [u8; 6],
    ip: Option<[u8; 4]>,
    tx_pkts: u32,
    rx_pkts: u32,
}

static ETH_STATE: Mutex<EthState> = Mutex::new(EthState {
    ready: false,
    link_up: false,
    speed_mbps: 100,
    full_duplex: true,
    mac: [0; 6],
    ip: None,
    tx_pkts: 0,
    rx_pkts: 0,
});

static HTTP: Mutex<HttpMailbox> = Mutex::new(HttpMailbox::new());

struct EthPhy {
    eth: Ethernet<'static, Blocking, GenericPhy>,
}

struct EthRxToken(Vec<u8>);

struct EthTxToken<'a> {
    eth: &'a mut Ethernet<'static, Blocking, GenericPhy>,
}

impl RxToken for EthRxToken {
    fn consume<R, F>(self, f: F) -> R
    where
        F: FnOnce(&[u8]) -> R,
    {
        f(&self.0)
    }
}

impl TxToken for EthTxToken<'_> {
    fn consume<R, F>(self, len: usize, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        let mut buf = vec![0u8; len];
        let res = f(&mut buf);
        if self.eth.transmit(&buf).is_ok() {
            ETH_STATE.with(|s| s.tx_pkts = s.tx_pkts.wrapping_add(1));
        }
        res
    }
}

impl Device for EthPhy {
    type RxToken<'a>
        = EthRxToken
    where
        Self: 'a;
    type TxToken<'a>
        = EthTxToken<'a>
    where
        Self: 'a;

    fn receive(&mut self, _timestamp: Instant) -> Option<(Self::RxToken<'_>, Self::TxToken<'_>)> {
        let pkt = match self.eth.receive() {
            Ok(frame) => {
                let copy = frame.to_vec();
                self.eth.pop_rx();
                ETH_STATE.with(|s| s.rx_pkts = s.rx_pkts.wrapping_add(1));
                copy
            }
            Err(_) => return None,
        };
        Some((EthRxToken(pkt), EthTxToken { eth: &mut self.eth }))
    }

    fn transmit(&mut self, _timestamp: Instant) -> Option<Self::TxToken<'_>> {
        Some(EthTxToken { eth: &mut self.eth })
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut caps = DeviceCapabilities::default();
        caps.medium = Medium::Ethernet;
        caps.max_transmission_unit = 1500;
        caps
    }
}

/// Derive a deterministic unicast Ethernet MAC address from the chip's factory eFuse MAC
/// (following ESP-IDF's `ESP_MAC_ETH = base + 3` offset).
fn derive_eth_mac() -> [u8; 6] {
    let base = esp_hal::efuse::base_mac_address();
    let b = base.as_bytes();
    let mut mac = if b.len() >= 6 && b.iter().any(|&x| x != 0) {
        [b[0], b[1], b[2], b[3], b[4], b[5].wrapping_add(3)]
    } else {
        // Locally administered fallback MAC.
        [0x02, 0x00, 0x00, 0x50, 0x34, 0x01]
    };
    // Ensure unicast bit (bit 0 of octet 0) is cleared.
    mac[0] &= !0x01;
    mac
}

/// Initialise the ESP32-P4 EMAC + RMII PHY and spawn the `smoltcp` network task.
///
/// Must be called **before** MIPI-DSI panel bring-up so PHY hardware reset delays
/// never stall the display VDMA ring.
pub fn init(profile: EthernetProfile) -> Result<EthInfo, &'static str> {
    if ETH_STATE.with(|s| s.ready) {
        return Ok(EthInfo {
            mac: ETH_STATE.with(|s| s.mac),
            phy_addr: profile.phy_addr,
        });
    }
    if DMA_TAKEN.swap(true, Ordering::AcqRel) {
        return Err("EMAC DMA already in use");
    }

    // Hardware-reset the external RMII PHY (active-low) and keep RESET held HIGH.
    if let Some(rst_pin) = profile.phy_reset {
        let delay = Delay::new();
        let mut rst = Output::new(
            unsafe { AnyPin::steal(rst_pin) },
            Level::Low,
            OutputConfig::default(),
        );
        delay.delay_millis(20);
        rst.set_high();
        delay.delay_millis(120);
        core::mem::forget(rst);
    }

    let mac = derive_eth_mac();
    let phy = match profile.phy_addr {
        Some(addr) => GenericPhy::new(addr),
        None => GenericPhy::new_auto(),
    };

    let storage: &'static mut EthernetDmaStorage<4, 4> = unsafe { &mut *core::ptr::addr_of_mut!(ETH_DMA) };
    let eth_res = Ethernet::new(
        unsafe { ETH::steal() },
        storage,
        mac,
        phy,
        RmiiPinBundle {
            clock: ExternalRefClock::new(unsafe { GPIO50::steal() }),
            rxd0: unsafe { GPIO29::steal() },
            rxd1: unsafe { GPIO30::steal() },
            rx_dv: unsafe { GPIO28::steal() },
            txd0: unsafe { GPIO34::steal() },
            txd1: unsafe { GPIO35::steal() },
            tx_en: unsafe { GPIO49::steal() },
            mdc: unsafe { AnyPin::steal(profile.mdc) },
            mdio: unsafe { AnyPin::steal(profile.mdio) },
        },
    );

    let eth = match eth_res {
        Ok(e) => e,
        Err(e) => {
            DMA_TAKEN.store(false, Ordering::Release);
            return Err(match e {
                EthError::Phy(_) => "RMII PHY not responding",
                _ => "EMAC init failed",
            });
        }
    };

    ETH_STATE.with(|s| {
        s.ready = true;
        s.mac = mac;
    });

    executor::spawn("eth-p4", eth_task(EthPhy { eth }, mac));

    Ok(EthInfo {
        mac,
        phy_addr: profile.phy_addr,
    })
}

pub fn is_ready() -> bool {
    ETH_STATE.with(|s| s.ready)
}

pub fn is_link_up() -> bool {
    ETH_STATE.with(|s| s.link_up)
}

pub fn is_online() -> bool {
    ETH_STATE.with(|s| s.ready && s.link_up && s.ip.is_some())
}

pub fn ip_addr() -> Option<[u8; 4]> {
    ETH_STATE.with(|s| s.ip)
}

pub fn mac_addr() -> [u8; 6] {
    ETH_STATE.with(|s| s.mac)
}

/// Returns `(link_up, speed_mbps, full_duplex)`.
pub fn link_info() -> (bool, u16, bool) {
    ETH_STATE.with(|s| (s.link_up, s.speed_mbps, s.full_duplex))
}

pub fn pkt_counts() -> (u32, u32) {
    ETH_STATE.with(|s| (s.tx_pkts, s.rx_pkts))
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

/// Sync wall-clock UTC time from Google's HTTP `Date` header over Ethernet.
pub fn request_time_sync() -> bool {
    request_http_get("clients3.google.com", 80, "/generate_204")
}

fn queue_request(
    host: &str,
    port: u16,
    path: &str,
    use_tls: bool,
    post: Option<(String, Vec<u8>)>,
) -> bool {
    if !is_online() {
        return false;
    }
    HTTP.with(|h| h.queue(host, port, path, use_tls, post))
}

fn mark_ui_dirty() {
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

async fn eth_task(mut phy: EthPhy, mac: [u8; 6]) {
    let mut cfg = IfaceConfig::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
    cfg.random_seed = 0x4554_4850_3400_0001;
    let mut iface = Interface::new(cfg, &mut phy, Instant::from_millis(time::millis() as i64));

    let dhcp_socket = dhcpv4::Socket::new();
    let dns_servers = [IpAddress::Ipv4(Ipv4Address::new(8, 8, 8, 8))];
    let dns_socket = dns::Socket::new(&dns_servers, vec![]);
    let tcp_socket = tcp::Socket::new(
        tcp::SocketBuffer::new(vec![0u8; 8192]),
        tcp::SocketBuffer::new(vec![0u8; 8192]),
    );

    let mut sockets = SocketSet::new(vec![]);
    let dhcp_handle: SocketHandle = sockets.add(dhcp_socket);
    let dns_handle: SocketHandle = sockets.add(dns_socket);
    let tcp_handle: SocketHandle = sockets.add(tcp_socket);

    let mut phase = ClientPhase::Idle;
    let mut was_up = false;
    let mut last_link_poll_ms: u64 = 0;

    loop {
        let now_ms = time::millis();

        // Poll PHY link state via MDIO every 250 ms.
        if now_ms.saturating_sub(last_link_poll_ms) >= 250 {
            last_link_poll_ms = now_ms;
            let link = phy.eth.poll_link(None);

            if link.up && !was_up {
                was_up = true;
                phy.eth.set_speed(link.speed);
                phy.eth.set_duplex(link.duplex);
                let speed_mbps = match link.speed {
                    Speed::_10M => 10,
                    Speed::_100M => 100,
                    _ => 100,
                };
                let full_duplex = matches!(link.duplex, Duplex::Full);
                ETH_STATE.with(|s| {
                    s.link_up = true;
                    s.speed_mbps = speed_mbps;
                    s.full_duplex = full_duplex;
                });
                crate::kprintln!(
                    "eth: link UP ({} Mbps {})",
                    speed_mbps,
                    if full_duplex { "full-duplex" } else { "half-duplex" }
                );
                mark_ui_dirty();
            } else if !link.up && was_up {
                was_up = false;
                ETH_STATE.with(|s| {
                    s.link_up = false;
                    s.ip = None;
                });
                phase = super::http::clear_link_state(
                    phase,
                    &mut iface,
                    &mut sockets,
                    Some(dhcp_handle),
                    dns_handle,
                    tcp_handle,
                    &HTTP,
                );
                crate::kprintln!("eth: link DOWN");
                mark_ui_dirty();
            }
        }

        if !was_up {
            time::sleep_ms(50).await;
            continue;
        }

        let now = Instant::from_millis(now_ms as i64);
        let _ = iface.poll(now, &mut phy, &mut sockets);

        match super::http::poll_dhcp_events(
            &mut phase,
            &mut iface,
            &mut sockets,
            dhcp_handle,
            dns_handle,
            tcp_handle,
            &HTTP,
        ) {
            Some(super::http::DhcpOutcome::Configured(octets)) => {
                ETH_STATE.with(|s| s.ip = Some(octets));
                crate::kprintln!(
                    "eth: DHCP IPv4 {}.{}.{}.{}",
                    octets[0],
                    octets[1],
                    octets[2],
                    octets[3]
                );
                mark_ui_dirty();
                if !crate::kernel::time::is_wall_synced() {
                    let _ = request_time_sync();
                }
            }
            Some(super::http::DhcpOutcome::Deconfigured) => {
                ETH_STATE.with(|s| s.ip = None);
                mark_ui_dirty();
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
