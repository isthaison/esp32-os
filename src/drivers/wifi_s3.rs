//! ESP32-S3 on-chip Wi-Fi driver using `esp-radio` and `esp-rtos`.

use esp_hal::peripherals::{FROM_CPU_INTR0, TIMG1, WIFI};
use esp_hal::timer::timg::TimerGroup;
use esp_radio::wifi::scan::ScanConfig;
use esp_radio::wifi::sta::StationConfig;
use esp_radio::wifi::{AuthenticationMethodConfig, Config, ControllerConfig, WifiController};

use crate::kernel::executor;
use crate::kernel::sync::Mutex;
use crate::kernel::time;

pub const MAX_APS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConnectStatus {
    Idle,
    Connecting,
    Connected,
    Failed,
}

#[derive(Clone, Copy)]
pub struct ApEntry {
    pub ssid: [u8; 32],
    pub ssid_len: u8,
    pub bssid: [u8; 6],
    pub channel: u8,
    pub rssi: i8,
}

impl ApEntry {
    pub const fn empty() -> Self {
        Self {
            ssid: [0; 32],
            ssid_len: 0,
            bssid: [0; 6],
            channel: 0,
            rssi: 0,
        }
    }

    pub fn ssid_str(&self) -> &str {
        core::str::from_utf8(&self.ssid[..self.ssid_len as usize]).unwrap_or("<hidden>")
    }
}

struct WifiState {
    ready: bool,
    scanning: bool,
    scan_requested: bool,
    aps: [ApEntry; MAX_APS],
    ap_count: usize,
    connect_requested: bool,
    connect_status: ConnectStatus,
    target_ssid: [u8; 32],
    target_ssid_len: usize,
    target_pass: [u8; 64],
    target_pass_len: usize,
}

impl WifiState {
    const fn new() -> Self {
        Self {
            ready: false,
            scanning: false,
            scan_requested: false,
            aps: [ApEntry::empty(); MAX_APS],
            ap_count: 0,
            connect_requested: false,
            connect_status: ConnectStatus::Idle,
            target_ssid: [0; 32],
            target_ssid_len: 0,
            target_pass: [0; 64],
            target_pass_len: 0,
        }
    }
}

static STATE: Mutex<WifiState> = Mutex::new(WifiState::new());

/// Initialise `esp-rtos` on `TIMG1` and start the ESP32-S3 Wi-Fi STA controller.
pub fn init(
    timg1: TIMG1<'static>,
    sw_int0: FROM_CPU_INTR0<'static>,
    wifi: WIFI<'static>,
) -> Result<(), &'static str> {
    let timg1_grp = TimerGroup::new(timg1);
    esp_rtos::start(timg1_grp.timer0, sw_int0);

    let config =
        ControllerConfig::default().with_initial_config(Config::Station(StationConfig::default()));
    let controller =
        WifiController::new(wifi, config).map_err(|_| "esp-radio Wi-Fi init failed")?;

    STATE.with(|s| s.ready = true);
    executor::spawn("wifi", wifi_task(controller));
    Ok(())
}

pub fn is_ready() -> bool {
    STATE.with(|s| s.ready)
}

pub fn is_scanning() -> bool {
    STATE.with(|s| s.scanning || s.scan_requested)
}

/// Request an asynchronous Wi-Fi scan. Returns `false` if Wi-Fi is not ready.
pub fn request_scan() -> bool {
    STATE.with(|s| {
        if !s.ready {
            return false;
        }
        s.scan_requested = true;
        true
    })
}

pub fn aps() -> ([ApEntry; MAX_APS], usize) {
    STATE.with(|s| (s.aps, s.ap_count))
}

pub fn connect_status() -> ConnectStatus {
    STATE.with(|s| s.connect_status)
}

pub fn connected_ssid() -> ([u8; 32], usize) {
    STATE.with(|s| (s.target_ssid, s.target_ssid_len))
}

/// Request an asynchronous Wi-Fi STA connection with `ssid` and `password` and save to flash.
pub fn request_connect(ssid: &str, password: &str) -> bool {
    if request_connect_no_save(ssid, password) {
        crate::kernel::config::set_wifi_credentials(ssid, password);
        true
    } else {
        false
    }
}

/// Request an asynchronous Wi-Fi STA connection without rewriting flash.
pub fn request_connect_no_save(ssid: &str, password: &str) -> bool {
    if ssid.is_empty() || ssid.len() > 32 || password.len() > 64 {
        return false;
    }
    STATE.with(|s| {
        if !s.ready {
            return false;
        }
        s.target_ssid = [0; 32];
        s.target_ssid[..ssid.len()].copy_from_slice(ssid.as_bytes());
        s.target_ssid_len = ssid.len();
        s.target_pass = [0; 64];
        s.target_pass[..password.len()].copy_from_slice(password.as_bytes());
        s.target_pass_len = password.len();
        s.connect_status = ConnectStatus::Connecting;
        s.connect_requested = true;
        true
    })
}

async fn wifi_task(mut controller: WifiController<'static>) {
    loop {
        let do_connect = STATE.with(|s| {
            if s.connect_requested {
                s.connect_requested = false;
                let mut ssid_buf = [0u8; 32];
                let mut pass_buf = [0u8; 64];
                let slen = s.target_ssid_len;
                let plen = s.target_pass_len;
                ssid_buf[..slen].copy_from_slice(&s.target_ssid[..slen]);
                pass_buf[..plen].copy_from_slice(&s.target_pass[..plen]);
                Some((ssid_buf, slen, pass_buf, plen))
            } else {
                None
            }
        });

        if let Some((ssid_buf, slen, pass_buf, plen)) = do_connect {
            let ssid_str = core::str::from_utf8(&ssid_buf[..slen]).unwrap_or("");
            let pass_str = core::str::from_utf8(&pass_buf[..plen]).unwrap_or("");
            let auth = if pass_str.is_empty() {
                Ok(AuthenticationMethodConfig::Open)
            } else {
                pass_str
                    .try_into()
                    .map(AuthenticationMethodConfig::Wpa2Personal)
            };
            let ok = match (ssid_str.try_into(), auth) {
                (Ok(ssid), Ok(auth_cfg)) => {
                    let sta_cfg = StationConfig::default()
                        .with_ssid(ssid)
                        .with_authentication(auth_cfg);
                    if controller.set_config(&Config::Station(sta_cfg)).is_ok() {
                        controller.connect_async().await.is_ok()
                    } else {
                        false
                    }
                }
                _ => false,
            };
            STATE.with(|s| {
                s.connect_status = if ok {
                    ConnectStatus::Connected
                } else {
                    ConnectStatus::Failed
                };
            });
            kprintln!(
                "wifi: connect to '{}' {}",
                ssid_str,
                if ok { "succeeded" } else { "failed" }
            );
            #[cfg(feature = "has-display")]
            crate::gui::mark_dirty();
        }

        let do_scan = STATE.with(|s| {
            if s.scan_requested && !s.scanning {
                s.scan_requested = false;
                s.scanning = true;
                true
            } else {
                false
            }
        });

        if do_scan {
            let scan_cfg = ScanConfig::default().with_max(MAX_APS);
            match controller.scan_async(&scan_cfg).await {
                Ok(found) => {
                    STATE.with(|s| {
                        let mut count = 0usize;
                        for ap in found.into_iter().take(MAX_APS) {
                            let mut entry = ApEntry::empty();
                            let bytes = ap.ssid.as_str().as_bytes();
                            let len = bytes.len().min(32);
                            entry.ssid[..len].copy_from_slice(&bytes[..len]);
                            entry.ssid_len = len as u8;
                            entry.bssid = ap.bssid;
                            entry.channel = ap.channel;
                            entry.rssi = ap.signal_strength;
                            s.aps[count] = entry;
                            count += 1;
                        }
                        s.ap_count = count;
                        s.scanning = false;
                    });
                    kprintln!("wifi: scan found {} APs", STATE.with(|s| s.ap_count));
                }
                Err(_) => {
                    STATE.with(|s| s.scanning = false);
                    kprintln!("wifi: scan failed");
                }
            }
            #[cfg(feature = "has-display")]
            crate::gui::mark_dirty();
        }

        time::sleep_ms(50).await;
    }
}
