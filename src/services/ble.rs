//! Bluetooth LE OS service (`ble:toggle`, `ble:scan`, `ble:adv`, `ble:connect:<mac>`, `ble:disconnect`, `ble:info`).

use core::fmt::Write;

use crate::kernel::app_vm;

use super::OsService;

pub struct BleService;

fn write_mac(out: &mut dyn Write, addr: &[u8; 6]) {
    let _ = write!(
        out,
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        addr[0], addr[1], addr[2], addr[3], addr[4], addr[5]
    );
}

fn parse_mac(s: &str) -> Option<[u8; 6]> {
    let b = s.as_bytes();
    if b.len() < 17 {
        return None;
    }
    for start in 0..=b.len() - 17 {
        if start > 0 && b[start - 1].is_ascii_hexdigit() {
            continue;
        }
        if start + 17 < b.len() && b[start + 17].is_ascii_hexdigit() {
            continue;
        }
        let cand = &b[start..start + 17];
        let mut ok = true;
        let mut addr = [0u8; 6];
        for i in 0..6 {
            let p = i * 3;
            if i > 0 && cand[p - 1] != b':' && cand[p - 1] != b'-' {
                ok = false;
                break;
            }
            let Ok(hex) = core::str::from_utf8(&cand[p..p + 2]) else {
                ok = false;
                break;
            };
            let Ok(v) = u8::from_str_radix(hex, 16) else {
                ok = false;
                break;
            };
            addr[i] = v;
        }
        if ok {
            return Some(addr);
        }
    }
    None
}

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
                        let _ = out.write_str("No BLE devices - tap Scan BLE");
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
                        let _ = out.write_str("No BLE devices - tap Scan BLE");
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
            "ble_addr" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    if let Some(addr) = crate::drivers::ble::cached_bd_addr() {
                        write_mac(out, &addr);
                    } else {
                        let _ = out.write_str("Tap Info to probe");
                    }
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    let addr = crate::drivers::ble_s3::bd_addr();
                    if addr == [0; 6] {
                        let _ = out.write_str("Not ready");
                    } else {
                        write_mac(out, &addr);
                    }
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
                let _ = out.write_str("No BLE driver");
                true
            }
            "ble_conn" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    if crate::drivers::ble::is_scanning() {
                        let _ = out.write_str("Scanning...");
                    } else if crate::drivers::ble::is_ready() {
                        let _ = out.write_str("C6 HCI Ready");
                    } else {
                        let _ = out.write_str("Idle (Reset/Scan)");
                    }
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    use crate::drivers::ble_s3::BleConnectionState;
                    match crate::drivers::ble_s3::connection_state() {
                        BleConnectionState::Disconnected => {
                            let _ = out.write_str("Disconnected");
                        }
                        BleConnectionState::Connecting { addr } => {
                            let _ = out.write_str("Connecting ");
                            write_mac(out, &addr);
                        }
                        BleConnectionState::Connected { addr, .. } => {
                            let gatt = crate::drivers::ble_s3::gatt_snapshot();
                            let _ = out.write_str("Connected ");
                            write_mac(out, &addr);
                            let _ = write!(out, " ({} svcs)", gatt.service_count);
                        }
                        BleConnectionState::Disconnecting { .. } => {
                            let _ = out.write_str("Disconnecting...");
                        }
                        BleConnectionState::Failed { status, .. } => {
                            let _ = write!(out, "Failed (0x{:02X})", status);
                        }
                    }
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
                let _ = out.write_str("No BLE driver");
                true
            }
            "ble_gatt" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    if let Some(v) = crate::drivers::ble::cached_version() {
                        let _ = write!(out, "HCI {} · LMP {} · 0x{:04X}", v.hci_ver, v.lmp_ver, v.manufacturer);
                    } else {
                        let _ = out.write_str("Tap Info for C6 HCI ver");
                    }
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    let gatt = crate::drivers::ble_s3::gatt_snapshot();
                    if gatt.service_count == 0 {
                        let _ = out.write_str("No GATT services");
                    } else {
                        let _ = write!(out, "{} svcs/{} chrs: ", gatt.service_count, gatt.characteristic_count);
                        let shown = (gatt.service_count as usize).min(4);
                        for (i, svc) in gatt.services[..shown].iter().enumerate() {
                            if i > 0 {
                                let _ = out.write_str(", ");
                            }
                            if let Some(u) = svc.uuid.short() {
                                let _ = write!(out, "{:04X}", u);
                            } else {
                                let _ = out.write_str("128b");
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
        if let Some(arg) = cmd.strip_prefix("connect:") {
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let raw = match app_vm::read_str(arg.trim(), &mut buf) {
                Some(n) => core::str::from_utf8(&buf[..n]).unwrap_or("").trim(),
                None => arg.trim(),
            };
            let Some(addr) = parse_mac(raw) else {
                return Some("Select a BLE device first");
            };
            #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
            {
                return if crate::drivers::ble_s3::request_connect(addr) {
                    Some("Connecting BLE GATT...")
                } else {
                    Some("Stop scan or disconnect first")
                };
            }
            #[cfg(feature = "chip-esp32p4")]
            {
                let _ = addr;
                return Some("GATT connect on S3 (P4 HCI scan)");
            }
            #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
            {
                let _ = addr;
                return Some("No BLE driver");
            }
        }
        match cmd {
            "disconnect" => {
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    return if crate::drivers::ble_s3::request_disconnect() {
                        Some("Disconnecting BLE...")
                    } else {
                        Some("Not connected")
                    };
                }
                #[cfg(feature = "chip-esp32p4")]
                return Some("Not connected");
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
                return Some("No BLE driver");
            }
            "info" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    if !crate::drivers::ble::is_ready() {
                        if crate::drivers::ble::reset().is_err() {
                            return Some("C6 BLE not ready");
                        }
                    }
                    let _ = crate::drivers::ble::read_bd_addr();
                    let _ = crate::drivers::ble::read_local_version();
                    return Some("C6 BLE info updated");
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    return if crate::drivers::ble_s3::is_ready() {
                        Some("S3 BLE controller ready")
                    } else {
                        Some("BLE not ready")
                    };
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
                return Some("No BLE driver");
            }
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
