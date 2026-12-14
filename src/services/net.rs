//! Network & Wi-Fi OS service (`net:*`, `{wifi}`, `{wifi_state}`, `{wifi_aps}`).

use core::fmt::Write;

use crate::kernel::app_vm;

use super::OsService;

pub struct NetService;

impl OsService for NetService {
    fn name(&self) -> &'static str {
        "net"
    }

    fn kind(&self) -> &'static str {
        "wireless"
    }

    fn detail(&self) -> &'static str {
        "Wi-Fi STA, scan & IP stack"
    }

    fn is_available(&self) -> bool {
        #[cfg(any(feature = "chip-esp32p4", feature = "drv-wifi-s3"))]
        {
            true
        }
        #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
        {
            false
        }
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "wifi" => {
                #[cfg(feature = "drv-net-c6")]
                let ip = crate::drivers::net_c6::ip_addr();
                #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                let ip = crate::drivers::net_s3::ip_addr();
                #[cfg(not(any(feature = "drv-net-c6", feature = "drv-wifi-s3")))]
                let ip: Option<[u8; 4]> = None;
                if let Some([a, b, c, d]) = ip {
                    let _ = write!(out, "{}.{}.{}.{}", a, b, c, d);
                } else {
                    let _ = out.write_str("Disconnected");
                }
                true
            }
            "wifi_state" => {
                #[cfg(feature = "chip-esp32p4")]
                let st = match crate::drivers::wifi::connect_status() {
                    crate::drivers::wifi::ConnectStatus::Connected => "Connected",
                    crate::drivers::wifi::ConnectStatus::Connecting => "Connecting...",
                    crate::drivers::wifi::ConnectStatus::Failed => "Failed",
                    _ => "Idle",
                };
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                let st = match crate::drivers::wifi_s3::connect_status() {
                    crate::drivers::wifi_s3::ConnectStatus::Connected => "Connected",
                    crate::drivers::wifi_s3::ConnectStatus::Connecting => "Connecting...",
                    crate::drivers::wifi_s3::ConnectStatus::Failed => "Failed",
                    _ => "Idle",
                };
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                let st = "No driver";
                let _ = out.write_str(st);
                true
            }
            "wifi_ssid" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    let (buf, len) = crate::drivers::wifi::connected_ssid();
                    if len > 0 {
                        let _ = out.write_str(core::str::from_utf8(&buf[..len]).unwrap_or("Connected"));
                    } else {
                        let _ = out.write_str("Not connected");
                    }
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    if let Some(info) = crate::drivers::wifi_s3::connection_info() {
                        let len = (info.ssid_len as usize).min(info.ssid.len());
                        let _ = out.write_str(core::str::from_utf8(&info.ssid[..len]).unwrap_or("Connected"));
                    } else {
                        let _ = out.write_str("Not connected");
                    }
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                let _ = out.write_str("No Wi-Fi");
                true
            }
            "wifi_aps" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    let (aps, count) = crate::drivers::wifi::aps();
                    if count == 0 {
                        let _ = out.write_str("No APs scanned yet — tap Scan APs");
                    } else {
                        let _ = write!(out, "{} APs: ", count);
                        for (i, ap) in aps[..count.min(3)].iter().enumerate() {
                            if i > 0 {
                                let _ = out.write_str(", ");
                            }
                            let _ = write!(out, "{}({}dBm)", ap.ssid_str(), ap.rssi);
                        }
                    }
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    let (aps, count) = crate::drivers::wifi_s3::aps();
                    if count == 0 {
                        let _ = out.write_str("No APs scanned yet — tap Scan APs");
                    } else {
                        let _ = write!(out, "{} APs: ", count);
                        for (i, ap) in aps[..count.min(3)].iter().enumerate() {
                            if i > 0 {
                                let _ = out.write_str(", ");
                            }
                            let _ = write!(out, "{}({}dBm)", ap.ssid_str(), ap.rssi);
                        }
                    }
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                let _ = out.write_str("No Wi-Fi driver");
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if let Some(rest) = cmd.strip_prefix("connect:") {
            if let Some((ssid_key, pass_key)) = rest.split_once(':') {
                let mut sb = [0u8; app_vm::MAX_STR_LEN];
                let mut pb = [0u8; app_vm::MAX_STR_LEN];
                let ssid = match app_vm::read_str(ssid_key, &mut sb) {
                    Some(sl) => core::str::from_utf8(&sb[..sl]).unwrap_or("").trim(),
                    None => ssid_key.trim(),
                };
                let pass = match app_vm::read_str(pass_key, &mut pb) {
                    Some(pl) => core::str::from_utf8(&pb[..pl]).unwrap_or(""),
                    None => pass_key,
                };
                if ssid.is_empty() {
                    return Some("Tap an AP or enter SSID first");
                }
                crate::kprintln!("wifi: connecting to '{}' (pass_len={})...", ssid, pass.len());
                #[cfg(feature = "chip-esp32p4")]
                {
                    return match crate::drivers::wifi::connect(ssid, pass) {
                        Ok(()) => {
                            crate::kernel::config::set_wifi_credentials(ssid, pass);
                            Some("Connected & saved Wi-Fi")
                        }
                        Err(e) => Some(e),
                    };
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    return if crate::drivers::wifi_s3::request_connect(ssid, pass) {
                        Some("Connecting to Wi-Fi...")
                    } else {
                        Some("Invalid SSID/password")
                    };
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                return Some("No Wi-Fi driver");
            }
        }
        match cmd {
            "scan" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    return match crate::drivers::wifi::scan(crate::drivers::wifi::MAX_APS as u32) {
                        Ok(_) => Some("Wi-Fi scan complete"),
                        Err(e) => Some(e),
                    };
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    return if crate::drivers::wifi_s3::request_scan() {
                        Some("Scanning Wi-Fi...")
                    } else {
                        Some("Wi-Fi not ready")
                    };
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                Some("No Wi-Fi driver")
            }
            "disconnect" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    let _ = crate::drivers::wifi::disconnect();
                    return Some("Wi-Fi disconnected");
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    let _ = crate::drivers::wifi_s3::request_disconnect();
                    return Some("Disconnecting...");
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                Some("No Wi-Fi driver")
            }
            "wifi" => super::sys::open_rn_app("wifi"),
            "ble" => super::sys::open_rn_app("bluetooth"),
            "store" => super::sys::open_rn_app("store"),
            _ => None,
        }
    }
}
