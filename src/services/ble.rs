//! Bluetooth LE OS service (`ble:toggle`, `ble:scan`, `ble:adv`, `ble:connect:<mac>`, `ble:disconnect`, `ble:info`).

use core::fmt::Write;

use crate::kernel::app_vm;

use super::OsService;

pub struct BleService;

#[cfg(any(feature = "chip-esp32p4", feature = "drv-ble-s3"))]
fn write_ble_summary<'a>(
    out: &mut dyn Write,
    count: usize,
    mut items: impl Iterator<Item = (Option<&'a str>, [u8; 6], i8)>,
) {
    if count == 0 {
        let _ = out.write_str("No BLE devices - tap Scan BLE");
        return;
    }
    let _ = write!(out, "{} found: ", count);
    for (i, (name, addr, rssi)) in items.by_ref().take(3).enumerate() {
        if i > 0 {
            let _ = out.write_str(", ");
        }
        if let Some(n) = name.filter(|s| !s.is_empty()) {
            let _ = write!(out, "{}({}dBm)", n, rssi);
        } else {
            let _ = write!(out, "{:02X}:{:02X}({}dBm)", addr[4], addr[5], rssi);
        }
    }
}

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
                    write_ble_summary(
                        out,
                        count,
                        devs[..count].iter().map(|d| {
                            let nlen = (d.name_len as usize).min(d.name.len());
                            let raw_name = core::str::from_utf8(&d.name[..nlen])
                                .ok()
                                .map(str::trim)
                                .filter(|s| !s.is_empty());
                            let label = raw_name.or_else(|| d.manufacturer_id.and_then(manufacturer_name));
                            (label, d.addr, d.rssi)
                        }),
                    );
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    let (devs, count) = crate::drivers::ble_s3::devices();
                    write_ble_summary(
                        out,
                        count,
                        devs[..count].iter().map(|d| {
                            let label = if d.has_real_name {
                                Some(d.name_str())
                            } else {
                                d.manufacturer_id.and_then(manufacturer_name)
                            };
                            (label, d.addr, d.rssi)
                        }),
                    );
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
                    if !crate::drivers::ble::is_enabled() {
                        let _ = out.write_str("Disabled");
                    } else if crate::drivers::ble::is_scanning() {
                        let _ = out.write_str("Scanning...");
                    } else if crate::drivers::ble::is_discoverable() {
                        let _ = out.write_str("Advertising (ESP32-OS)");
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
            let raw = super::resolve_arg(arg, &mut buf);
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
                    crate::kernel::config::set_ble(next, crate::drivers::ble::is_discoverable());
                    return Some(if next { "BLE enabled" } else { "BLE disabled" });
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    let next = !crate::drivers::ble_s3::is_enabled();
                    crate::drivers::ble_s3::set_enabled(next);
                    crate::kernel::config::set_ble(next, crate::drivers::ble_s3::is_discoverable());
                    return Some(if next { "BLE enabled" } else { "BLE disabled" });
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
                Some("No BLE driver")
            }
            "adv" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    let next = !crate::drivers::ble::is_discoverable();
                    return match crate::drivers::ble::set_discoverable(next) {
                        Ok(on) => {
                            crate::kernel::config::set_ble(crate::drivers::ble::is_enabled(), on);
                            Some(if on { "BLE advertising ESP32-OS" } else { "BLE hidden" })
                        }
                        Err(e) => Some(e),
                    };
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
                {
                    let next = !crate::drivers::ble_s3::is_discoverable();
                    crate::drivers::ble_s3::set_discoverable(next);
                    crate::kernel::config::set_ble(crate::drivers::ble_s3::is_enabled(), next);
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
                        Ok(()) => Some("Scanning BLE..."),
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

/// Map a Bluetooth SIG 16-bit Company Identifier (`0xFF` AD data) to a concise vendor name.
pub fn manufacturer_name(company_id: u16) -> Option<&'static str> {
    match company_id {
        0x004C => Some("Apple"),
        0x00E0 => Some("Google"),
        0x0006 => Some("Microsoft"),
        0x0075 => Some("Samsung"),
        0x038F => Some("Xiaomi"),
        0x02E5 => Some("Espressif"),
        0x0059 => Some("Nordic"),
        0x0157 => Some("Amazfit"),
        0x0087 => Some("Garmin"),
        0x0046 => Some("MediaTek"),
        0x000D => Some("TI"),
        0x000F => Some("Broadcom"),
        0x012D => Some("Sony"),
        0x009E => Some("Bose"),
        0x067C => Some("Tile"),
        0x0499 => Some("Ruuvi"),
        _ => None,
    }
}

/// Parse the little-endian 16-bit Company Identifier from the first Manufacturer Specific Data (`0xFF`) AD structure.
pub fn extract_manufacturer_id(adv: &[u8]) -> Option<u16> {
    let mut pos = 0usize;
    while pos + 2 <= adv.len() {
        let len = adv[pos] as usize;
        if len == 0 || pos + 1 + len > adv.len() {
            break;
        }
        if adv[pos + 1] == 0xFF && len >= 3 {
            return Some(u16::from_le_bytes([adv[pos + 2], adv[pos + 3]]));
        }
        pos += 1 + len;
    }
    None
}

/// Format a concise BLE device row label for UI lists and shell summaries (`"Name"`, `"Apple (EE:FF)"`, or full MAC).
pub fn format_device_label(
    out: &mut dyn Write,
    name: Option<&str>,
    manufacturer_id: Option<u16>,
    addr: &[u8; 6],
) {
    if let Some(clean) = name.map(str::trim).filter(|s| !s.is_empty()) {
        let _ = out.write_str(clean);
    } else if let Some(vendor) = manufacturer_id.and_then(manufacturer_name) {
        let _ = write!(out, "{} ({:02X}:{:02X})", vendor, addr[4], addr[5]);
    } else if let Some(cid) = manufacturer_id {
        let _ = write!(out, "BLE 0x{:04X} ({:02X}:{:02X})", cid, addr[4], addr[5]);
    } else {
        write_mac(out, addr);
    }
}

/// Format a selected BLE device string preserving its full MAC address for `ble:connect:<selected>`.
pub fn format_device_selection(
    out: &mut dyn Write,
    name: Option<&str>,
    manufacturer_id: Option<u16>,
    addr: &[u8; 6],
) {
    let prefix = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| manufacturer_id.and_then(manufacturer_name));
    if let Some(label) = prefix {
        let _ = out.write_str(label);
        let _ = out.write_str(" (");
        write_mac(out, addr);
        let _ = out.write_str(")");
    } else {
        write_mac(out, addr);
    }
}
