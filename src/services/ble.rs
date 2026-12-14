//! Bluetooth LE OS service (`ble:toggle`, `ble:scan`, `ble:adv`, `{ble}`, `{ble_state}`, `{ble_devices}`).

use core::fmt::Write;

use super::OsService;

pub struct BleService;

impl OsService for BleService {
    fn name(&self) -> &'static str {
        "ble"
    }

    fn kind(&self) -> &'static str {
        "wireless"
    }

    fn detail(&self) -> &'static str {
        "Bluetooth LE radio & GATT"
    }

    fn is_available(&self) -> bool {
        #[cfg(any(feature = "chip-esp32p4", feature = "drv-ble-s3"))]
        {
            true
        }
        #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
        {
            false
        }
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "ble" | "ble_state" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    let en = crate::drivers::ble::is_enabled();
                    let adv = crate::drivers::ble::is_discoverable();
                    let sc = crate::drivers::ble::is_scanning();
                    let _ = write!(
                        out,
                        "{}{}",
                        if !en {
                            "Off"
                        } else if sc {
                            "Scanning..."
                        } else {
                            "On"
                        },
                        if en && adv { " (Adv)" } else { "" }
                    );
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    let en = crate::drivers::ble_s3::is_enabled();
                    let adv = crate::drivers::ble_s3::is_discoverable();
                    let sc = crate::drivers::ble_s3::is_scanning();
                    let _ = write!(
                        out,
                        "{}{}",
                        if !en {
                            "Off"
                        } else if sc {
                            "Scanning..."
                        } else {
                            "On"
                        },
                        if en && adv { " (Adv)" } else { "" }
                    );
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
                let _ = out.write_str("No BLE driver");
                true
            }
            "ble_devices" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    let (devs, count) = crate::drivers::ble::devices();
                    if count == 0 {
                        let _ = out.write_str("No BLE devices — tap Scan BLE");
                    } else {
                        let _ = write!(out, "{} found: ", count);
                        for (i, d) in devs[..count.min(3)].iter().enumerate() {
                            if i > 0 {
                                let _ = out.write_str(", ");
                            }
                            let nlen = (d.name_len as usize).min(d.name.len());
                            let name = core::str::from_utf8(&d.name[..nlen])
                                .ok()
                                .filter(|s| !s.is_empty());
                            if let Some(n) = name {
                                let _ = write!(out, "{}({}dBm)", n, d.rssi);
                            } else {
                                let _ = write!(
                                    out,
                                    "{:02X}:{:02X}({}dBm)",
                                    d.addr[4], d.addr[5], d.rssi
                                );
                            }
                        }
                    }
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    let (devs, count) = crate::drivers::ble_s3::devices();
                    if count == 0 {
                        let _ = out.write_str("No BLE devices — tap Scan BLE");
                    } else {
                        let _ = write!(out, "{} found: ", count);
                        for (i, d) in devs[..count.min(3)].iter().enumerate() {
                            if i > 0 {
                                let _ = out.write_str(", ");
                            }
                            let name = d.name_str();
                            if !name.is_empty() {
                                let _ = write!(out, "{}({}dBm)", name, d.rssi);
                            } else {
                                let _ = write!(
                                    out,
                                    "{:02X}:{:02X}({}dBm)",
                                    d.addr[4], d.addr[5], d.rssi
                                );
                            }
                        }
                    }
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
                let _ = out.write_str("No BLE driver");
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        match cmd {
            "toggle" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    let next = !crate::drivers::ble::is_enabled();
                    crate::drivers::ble::set_enabled(next);
                    return Some(if next { "BLE enabled" } else { "BLE disabled" });
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    let next = !crate::drivers::ble_s3::is_enabled();
                    crate::drivers::ble_s3::set_enabled(next);
                    return Some(if next { "BLE enabled" } else { "BLE disabled" });
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
                Some("No BLE driver")
            }
            "adv" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    let next = !crate::drivers::ble::is_discoverable();
                    crate::drivers::ble::set_discoverable(next);
                    return Some(if next { "BLE discoverable" } else { "BLE hidden" });
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    let next = !crate::drivers::ble_s3::is_discoverable();
                    crate::drivers::ble_s3::set_discoverable(next);
                    return Some(if next { "BLE discoverable" } else { "BLE hidden" });
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
                Some("No BLE driver")
            }
            "scan" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    crate::drivers::ble::set_enabled(true);
                    return match crate::drivers::ble::request_scan(2500) {
                        Ok(()) => Some("BLE scan complete"),
                        Err(e) => Some(e),
                    };
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    crate::drivers::ble_s3::set_enabled(true);
                    return if crate::drivers::ble_s3::request_scan() {
                        Some("Scanning BLE...")
                    } else {
                        Some("BLE not ready")
                    };
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
                Some("No BLE driver")
            }
            _ => None,
        }
    }
}
