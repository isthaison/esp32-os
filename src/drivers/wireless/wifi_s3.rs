//! ESP32-S3 on-chip Wi-Fi driver using `esp-radio` and `esp-rtos`.

use esp_hal::peripherals::{FROM_CPU_INTR0, TIMG1, WIFI};
use esp_hal::timer::timg::TimerGroup;
use esp_radio::wifi::scan::ScanConfig;
use esp_radio::wifi::sta::StationConfig;
use esp_radio::wifi::{
    AuthenticationMethod, AuthenticationMethodConfig, Config, ControllerConfig, WifiController,
};

use crate::kernel::executor;
use crate::kernel::sync::Mutex;
use crate::kernel::time;

pub const MAX_APS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConnectStatus {
    Idle,
    Connecting,
    Connected,
    Disconnecting,
    Failed,
}

#[derive(Clone, Copy)]
pub struct ConnectionInfo {
    pub ssid: [u8; 32],
    pub ssid_len: u8,
    pub bssid: [u8; 6],
    pub channel: u8,
    pub rssi: Option<i8>,
    pub auth: AuthenticationMethod,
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
    disconnect_requested: bool,
    connect_status: ConnectStatus,
    connection_info: Option<ConnectionInfo>,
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
            disconnect_requested: false,
            connect_status: ConnectStatus::Idle,
            connection_info: None,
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

pub fn connection_info() -> Option<ConnectionInfo> {
    STATE.with(|s| s.connection_info)
}

/// Request an asynchronous disconnect or cancel an in-flight/failed Wi-Fi connection.
pub fn request_disconnect() -> bool {
    let changed = STATE.with(|s| {
        if !s.ready {
            return false;
        }
        match s.connect_status {
            ConnectStatus::Connected => {
                s.disconnect_requested = true;
                s.connect_requested = false;
                s.connect_status = ConnectStatus::Disconnecting;
                true
            }
            ConnectStatus::Connecting => {
                s.disconnect_requested = true;
                s.connect_requested = false;
                s.connect_status = ConnectStatus::Disconnecting;
                s.connection_info = None;
                s.target_ssid_len = 0;
                s.target_pass = [0; 64];
                s.target_pass_len = 0;
                true
            }
            ConnectStatus::Failed => {
                s.connect_requested = false;
                s.connect_status = ConnectStatus::Idle;
                s.connection_info = None;
                s.target_ssid_len = 0;
                s.target_pass = [0; 64];
                s.target_pass_len = 0;
                true
            }
            ConnectStatus::Idle | ConnectStatus::Disconnecting => false,
        }
    });
    #[cfg(feature = "has-display")]
    if changed {
        crate::gui::mark_dirty();
    }
    changed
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
        s.disconnect_requested = false;
        s.connection_info = None;
        s.connect_status = ConnectStatus::Connecting;
        s.connect_requested = true;
        true
    })
}

async fn wifi_task(mut controller: WifiController<'static>) {
    let mut loop_ticks: u32 = 0;

    loop {
        let do_disconnect = STATE.with(|s| {
            if s.disconnect_requested {
                s.disconnect_requested = false;
                true
            } else {
                false
            }
        });

        if do_disconnect {
            let disconn_res = if controller.is_connected() {
                controller.disconnect_async().await.map(|_| ())
            } else {
                Ok(())
            };
            match disconn_res {
                Ok(_) => {
                    STATE.with(|s| {
                        s.connect_status = ConnectStatus::Idle;
                        s.connection_info = None;
                        s.target_ssid_len = 0;
                        s.target_pass = [0; 64];
                        s.target_pass_len = 0;
                    });
                    kprintln!("wifi: disconnected from AP");
                }
                Err(error) => {
                    kprintln!("wifi: disconnect failed: {:?}", error);
                    STATE.with(|s| {
                        s.connect_status = if controller.is_connected() {
                            ConnectStatus::Connected
                        } else {
                            ConnectStatus::Idle
                        };
                    });
                }
            }
            #[cfg(feature = "has-display")]
            crate::gui::mark_dirty();
        }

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
            // Disconnect cleanly first when switching networks so esp-radio accepts new STA config.
            if controller.is_connected() {
                let _ = controller.disconnect_async().await;
            }
            let auth = if pass_str.is_empty() {
                Ok(AuthenticationMethodConfig::Open)
            } else {
                pass_str
                    .try_into()
                    .map(AuthenticationMethodConfig::Wpa2Personal)
            };
            let connected = match (ssid_str.try_into(), auth) {
                (Ok(ssid), Ok(auth_cfg)) => {
                    let sta_cfg = StationConfig::default()
                        .with_ssid(ssid)
                        .with_authentication(auth_cfg);
                    if controller.set_config(&Config::Station(sta_cfg)).is_ok() {
                        match controller.connect_async().await {
                            Ok(info) => {
                                let ap_info = match controller.ap_info() {
                                    Ok(ap) => Some(ap),
                                    Err(error) => {
                                        kprintln!("wifi: AP details unavailable: {:?}", error);
                                        None
                                    }
                                };
                                let rssi = match ap_info.as_ref() {
                                    Some(ap) => Some(ap.signal_strength),
                                    None => match controller.rssi() {
                                        Ok(value) => Some(value.clamp(-128, 127) as i8),
                                        Err(error) => {
                                            kprintln!("wifi: RSSI unavailable: {:?}", error);
                                            None
                                        }
                                    },
                                };
                                let mut connected_ssid = [0; 32];
                                let ssid_str = info.ssid.as_str();
                                let mut ssid_len = ssid_str.len().min(connected_ssid.len());
                                while ssid_len > 0 && !ssid_str.is_char_boundary(ssid_len) {
                                    ssid_len -= 1;
                                }
                                connected_ssid[..ssid_len].copy_from_slice(&ssid_str.as_bytes()[..ssid_len]);
                                Some(ConnectionInfo {
                                    ssid: connected_ssid,
                                    ssid_len: ssid_len as u8,
                                    bssid: ap_info.as_ref().map_or(info.bssid, |ap| ap.bssid),
                                    channel: ap_info.as_ref().map_or(info.channel, |ap| ap.channel),
                                    rssi,
                                    auth: info.authmode,
                                })
                            }
                            Err(error) => {
                                kprintln!("wifi: connect failed: {:?}", error);
                                None
                            }
                        }
                    } else {
                        None
                    }
                }
                _ => None,
            };
            STATE.with(|s| {
                // Skip updating status if a disconnect/cancel or newer connect request preempted this attempt.
                if s.disconnect_requested || s.connect_requested || s.connect_status != ConnectStatus::Connecting {
                    return;
                }
                match connected {
                    Some(info) => {
                        s.connect_status = ConnectStatus::Connected;
                        s.connection_info = Some(info);
                    }
                    None => {
                        s.connect_status = ConnectStatus::Failed;
                        s.connection_info = None;
                    }
                }
            });
            kprintln!(
                "wifi: connect to '{}' {}",
                ssid_str,
                if matches!(connected, Some(_)) {
                    "succeeded"
                } else {
                    "failed"
                }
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
            STATE.with(|s| {
                s.aps = [ApEntry::empty(); MAX_APS];
                s.ap_count = 0;
            });
            let scan_cfg = ScanConfig::default().with_max(MAX_APS * 2);
            match controller.scan_async(&scan_cfg).await {
                Ok(found) => {
                    STATE.with(|s| {
                        let mut count = 0usize;
                        for ap in found.into_iter() {
                            let ssid_str = ap.ssid.as_str();
                            if ssid_str.is_empty() {
                                continue;
                            }
                            let mut entry = ApEntry::empty();
                            let mut len = ssid_str.len().min(32);
                            while len > 0 && !ssid_str.is_char_boundary(len) {
                                len -= 1;
                            }
                            entry.ssid[..len].copy_from_slice(&ssid_str.as_bytes()[..len]);
                            entry.ssid_len = len as u8;
                            entry.bssid = ap.bssid;
                            entry.channel = ap.channel;
                            entry.rssi = ap.signal_strength;

                            // Deduplicate mesh/repeater BSSIDs sharing the same SSID, keeping strongest RSSI.
                            if let Some(dup) = s.aps[..count]
                                .iter()
                                .position(|e| e.ssid_len == entry.ssid_len && e.ssid[..len] == entry.ssid[..len])
                            {
                                if entry.rssi <= s.aps[dup].rssi {
                                    continue;
                                }
                                for i in dup..count - 1 {
                                    s.aps[i] = s.aps[i + 1];
                                }
                                count -= 1;
                            }

                            let pos = s.aps[..count]
                                .iter()
                                .position(|e| e.rssi < entry.rssi)
                                .unwrap_or(count);
                            if pos < MAX_APS {
                                let new_count = (count + 1).min(MAX_APS);
                                for i in (pos + 1..new_count).rev() {
                                    s.aps[i] = s.aps[i - 1];
                                }
                                s.aps[pos] = entry;
                                count = new_count;
                            }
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

        loop_ticks = loop_ticks.wrapping_add(1);
        // Monitor STA association loss every 500 ms and refresh RSSI every 5 s while idle.
        if loop_ticks % 10 == 0 {
            let (is_conn, idle_now) = STATE.with(|s| {
                (
                    s.connect_status == ConnectStatus::Connected,
                    !s.connect_requested && !s.disconnect_requested && !s.scanning,
                )
            });
            if is_conn && idle_now {
                if !controller.is_connected() {
                    STATE.with(|s| {
                        s.connect_status = ConnectStatus::Idle;
                        s.connection_info = None;
                    });
                    kprintln!("wifi: AP link lost");
                    #[cfg(feature = "has-display")]
                    crate::gui::mark_dirty();
                } else if loop_ticks % 100 == 0 {
                    if let Ok(rssi_val) = controller.rssi() {
                        let clamped = rssi_val.clamp(-128, 127) as i8;
                        let changed = STATE.with(|s| {
                            if let Some(info) = s.connection_info.as_mut() {
                                let delta = info.rssi.map_or(i8::MAX, |prev| prev.saturating_sub(clamped).abs());
                                info.rssi = Some(clamped);
                                delta >= 2
                            } else {
                                false
                            }
                        });
                        #[cfg(feature = "has-display")]
                        if changed {
                            crate::gui::mark_dirty();
                        }
                        #[cfg(not(feature = "has-display"))]
                        let _ = changed;
                    }
                }
            }
        }

        time::sleep_ms(50).await;
    }
}
