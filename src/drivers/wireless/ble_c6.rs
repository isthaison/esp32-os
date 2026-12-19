//! Bluetooth Low Energy (BLE) H4 HCI driver over ESP32-C6 SDIO (`IF_HCI`).

use alloc::string::String;
use alloc::vec::Vec;

use esp_hal::delay::Delay;

use crate::drivers::c6_link;
use crate::kernel::sync::Mutex;

const HCI_PKT_CMD: u8 = 0x01;
const HCI_PKT_EVT: u8 = 0x04;

const EVT_CMD_COMPLETE: u8 = 0x0E;
const EVT_LE_META: u8 = 0x3E;
const SUBEVT_LE_ADV_REPORT: u8 = 0x02;

const OPCODE_SET_EVENT_MASK: u16 = 0x0C01;
const OPCODE_RESET: u16 = 0x0C03;
const OPCODE_READ_LOCAL_VERSION: u16 = 0x1001;
const OPCODE_READ_BD_ADDR: u16 = 0x1009;
const OPCODE_LE_SET_EVENT_MASK: u16 = 0x2001;
const OPCODE_LE_SET_ADV_PARAMS: u16 = 0x2006;
const OPCODE_LE_SET_ADV_DATA: u16 = 0x2008;
const OPCODE_LE_SET_ADV_ENABLE: u16 = 0x200A;
const OPCODE_LE_SET_SCAN_PARAMS: u16 = 0x200B;
const OPCODE_LE_SET_SCAN_ENABLE: u16 = 0x200C;

#[derive(Clone, Copy)]
pub struct BleVersion {
    pub hci_ver: u8,
    pub lmp_ver: u8,
    pub manufacturer: u16,
}

pub struct BleDevice {
    pub addr: [u8; 6],
    pub rssi: i8,
    pub name: String,
    pub manufacturer_id: Option<u16>,
}

pub const MAX_BLE_DEVICES: usize = 24;

#[derive(Clone, Copy)]
pub struct BleDeviceInfo {
    pub addr: [u8; 6],
    pub rssi: i8,
    pub name: [u8; 32],
    pub name_len: u8,
    pub manufacturer_id: Option<u16>,
}

impl BleDeviceInfo {
    pub const fn empty() -> Self {
        Self {
            addr: [0; 6],
            rssi: 0,
            name: [0; 32],
            name_len: 0,
            manufacturer_id: None,
        }
    }
}

struct BleState {
    ready: bool,
    scanning: bool,
    enabled: bool,
    discoverable: bool,
    bd_addr: Option<[u8; 6]>,
    version: Option<BleVersion>,
    devices: [BleDeviceInfo; MAX_BLE_DEVICES],
    device_count: usize,
}

impl BleState {
    const fn new() -> Self {
        Self {
            ready: false,
            scanning: false,
            enabled: false,
            discoverable: false,
            bd_addr: None,
            version: None,
            devices: [BleDeviceInfo::empty(); MAX_BLE_DEVICES],
            device_count: 0,
        }
    }
}

static STATE: Mutex<BleState> = Mutex::new(BleState::new());

fn hci_cmd(opcode: u16, params: &[u8], timeout_ms: u32) -> Result<Vec<u8>, &'static str> {
    let mut pkt = Vec::with_capacity(3 + params.len());
    pkt.extend_from_slice(&opcode.to_le_bytes());
    pkt.push(params.len() as u8);
    pkt.extend_from_slice(params);

    c6_link::send_frame(c6_link::IF_HCI, HCI_PKT_CMD, &pkt)?;

    let delay = Delay::new();
    let iters = (timeout_ms / 5).max(1);
    for _ in 0..iters {
        if let Some(frame) = c6_link::pop_hci_rx()? {
            if frame.if_type == c6_link::IF_HCI {
                let evt = if frame.pkt_type == HCI_PKT_EVT {
                    frame.payload.as_slice()
                } else if frame.payload.first() == Some(&HCI_PKT_EVT) {
                    &frame.payload[1..]
                } else {
                    continue;
                };
                // Command Complete event: [0x0E, param_len, num_pkts, op_lo, op_hi, status, ...]
                if evt.len() >= 6 && evt[0] == EVT_CMD_COMPLETE {
                    let resp_op = u16::from_le_bytes([evt[3], evt[4]]);
                    if resp_op == opcode {
                        if evt[5] != 0 {
                            return Err("BLE HCI command returned non-zero status");
                        }
                        return Ok(evt[6..].to_vec());
                    }
                }
            }
        }
        delay.delay_millis(5);
    }
    Err("BLE HCI command timeout")
}

/// Enable C6 BT controller, send `HCI_Reset`, and unmask LE Meta Events.
pub fn reset() -> Result<(), &'static str> {
    crate::drivers::wifi::enable_bluetooth()?;
    let _ = hci_cmd(OPCODE_RESET, &[], 1000)?;
    // Unmask LE Meta Event (bit 61 = 0x20 in byte 7) so advertising reports are delivered.
    let _ = hci_cmd(
        OPCODE_SET_EVENT_MASK,
        &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x3F],
        1000,
    )?;
    // Unmask all LE Meta sub-events (including LE Advertising Report 0x02).
    let _ = hci_cmd(
        OPCODE_LE_SET_EVENT_MASK,
        &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF],
        1000,
    )?;
    STATE.with(|s| {
        s.ready = c6_link::is_ready();
        s.enabled = true;
        s.scanning = false;
    });
    let _ = read_bd_addr();
    let _ = read_local_version();
    Ok(())
}

pub fn is_ready() -> bool {
    c6_link::is_ready() && STATE.with(|s| s.ready)
}

pub fn on_c6_restart() {
    STATE.with(|s| {
        s.ready = false;
        s.scanning = false;
        s.bd_addr = None;
        s.version = None;
        s.device_count = 0;
        s.devices = [BleDeviceInfo::empty(); MAX_BLE_DEVICES];
    });
}

pub fn is_scanning() -> bool {
    STATE.with(|s| s.scanning)
}

pub fn devices() -> ([BleDeviceInfo; MAX_BLE_DEVICES], usize) {
    STATE.with(|s| (s.devices, s.device_count))
}

pub fn set_enabled(enabled: bool) {
    if !enabled {
        let was_ready = STATE.with(|s| {
            s.enabled = false;
            s.scanning = false;
            s.discoverable = false;
            s.device_count = 0;
            s.devices = [BleDeviceInfo::empty(); MAX_BLE_DEVICES];
            s.ready
        });
        if was_ready && c6_link::is_ready() {
            let _ = hci_cmd(OPCODE_LE_SET_SCAN_ENABLE, &[0x00, 0x00], 250);
            let _ = hci_cmd(OPCODE_LE_SET_ADV_ENABLE, &[0x00], 250);
        }
        mark_ui_dirty();
        return;
    }
    STATE.with(|s| {
        s.enabled = true;
    });
    if c6_link::is_ready() && !STATE.with(|s| s.ready) {
        let _ = reset();
    }
    mark_ui_dirty();
}

/// Enable or disable BLE advertising (`"ESP32-OS"`) over C6 HCI.
pub fn set_discoverable(discoverable: bool) -> Result<bool, &'static str> {
    if !discoverable {
        let was_ready = STATE.with(|s| {
            s.discoverable = false;
            s.ready
        });
        if was_ready && c6_link::is_ready() {
            let _ = hci_cmd(OPCODE_LE_SET_ADV_ENABLE, &[0x00], 300);
        }
        mark_ui_dirty();
        return Ok(false);
    }

    if !c6_link::is_ready() {
        return Err("C6 SDIO link not ready");
    }
    if !is_ready() {
        reset()?;
    }

    let _ = hci_cmd(OPCODE_LE_SET_ADV_ENABLE, &[0x00], 300);
    // 100 ms interval (0x00A0), ADV_IND undirected connectable/scannable, all 3 channels.
    hci_cmd(
        OPCODE_LE_SET_ADV_PARAMS,
        &[
            0xA0, 0x00, 0xA0, 0x00, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0x07, 0x00,
        ],
        500,
    )?;

    let mut adv_data = [0u8; 32];
    let name = b"ESP32-OS";
    // AD Flags (len=2, type=0x01, val=0x06) + Complete Local Name (len=1+8, type=0x09).
    adv_data[0] = (3 + 2 + name.len()) as u8;
    adv_data[1] = 2;
    adv_data[2] = 0x01;
    adv_data[3] = 0x06;
    adv_data[4] = (1 + name.len()) as u8;
    adv_data[5] = 0x09;
    adv_data[6..6 + name.len()].copy_from_slice(name);
    hci_cmd(OPCODE_LE_SET_ADV_DATA, &adv_data, 500)?;
    hci_cmd(OPCODE_LE_SET_ADV_ENABLE, &[0x01], 500)?;

    STATE.with(|s| {
        s.enabled = true;
        s.discoverable = true;
    });
    mark_ui_dirty();
    Ok(true)
}

pub fn is_enabled() -> bool {
    STATE.with(|s| s.enabled)
}

pub fn is_discoverable() -> bool {
    STATE.with(|s| s.discoverable)
}

pub fn cached_bd_addr() -> Option<[u8; 6]> {
    STATE.with(|s| s.bd_addr)
}

pub fn cached_version() -> Option<BleVersion> {
    STATE.with(|s| s.version)
}

/// Query Bluetooth controller HCI/LMP version & manufacturer ID.
pub fn read_local_version() -> Result<BleVersion, &'static str> {
    let p = hci_cmd(OPCODE_READ_LOCAL_VERSION, &[], 1000)?;
    if p.len() < 8 {
        return Err("short HCI version response");
    }
    let ver = BleVersion {
        hci_ver: p[0],
        lmp_ver: p[3],
        manufacturer: u16::from_le_bytes([p[4], p[5]]),
    };
    STATE.with(|s| s.version = Some(ver));
    Ok(ver)
}

/// Read the 6-byte Bluetooth Device Address (`BD_ADDR`).
pub fn read_bd_addr() -> Result<[u8; 6], &'static str> {
    let p = hci_cmd(OPCODE_READ_BD_ADDR, &[], 1000)?;
    if p.len() < 6 {
        return Err("short BD_ADDR response");
    }
    let mut addr = [0u8; 6];
    // HCI returns BD_ADDR LSB-first; reverse for standard MSB-first display.
    for i in 0..6 {
        addr[i] = p[5 - i];
    }
    STATE.with(|s| s.bd_addr = Some(addr));
    Ok(addr)
}

struct ScanEntry {
    dev: BleDevice,
    complete_name: bool,
}

fn rank_scan_entries(entries: &mut [ScanEntry]) {
    entries.sort_by(|a, b| {
        (
            !b.dev.name.is_empty(),
            b.dev.manufacturer_id.is_some(),
            b.dev.rssi,
        )
            .cmp(&(
                !a.dev.name.is_empty(),
                a.dev.manufacturer_id.is_some(),
                a.dev.rssi,
            ))
    });
}

fn drain_adv_reports(entries: &mut Vec<ScanEntry>) -> Result<bool, &'static str> {
    let mut changed = false;
    loop {
        match c6_link::pop_hci_rx()? {
            Some(frame) if frame.if_type == c6_link::IF_HCI => {
                let evt = if frame.pkt_type == HCI_PKT_EVT {
                    frame.payload.as_slice()
                } else if frame.payload.first() == Some(&HCI_PKT_EVT) {
                    &frame.payload[1..]
                } else {
                    &[]
                };
                if evt.len() >= 14 && evt[0] == EVT_LE_META && evt[2] == SUBEVT_LE_ADV_REPORT {
                    if parse_adv_report(&evt[3..], entries) {
                        changed = true;
                    }
                }
            }
            Some(_) => {}
            None => break,
        }
    }
    Ok(changed)
}

fn store_devices(entries: &[ScanEntry]) {
    STATE.with(|s| {
        s.device_count = 0;
        s.devices = [BleDeviceInfo::empty(); MAX_BLE_DEVICES];
        for item in entries.iter().take(MAX_BLE_DEVICES) {
            let device = &item.dev;
            let name = device.name.as_bytes();
            let mut name_len = name.len().min(32);
            while name_len > 0 && !device.name.is_char_boundary(name_len) {
                name_len -= 1;
            }
            let mut entry = BleDeviceInfo::empty();
            entry.addr = device.addr;
            entry.rssi = device.rssi;
            entry.name[..name_len].copy_from_slice(&name[..name_len]);
            entry.name_len = name_len as u8;
            entry.manufacturer_id = device.manufacturer_id;
            s.devices[s.device_count] = entry;
            s.device_count += 1;
        }
    });
}

fn scan_start() -> Result<(), &'static str> {
    if !STATE.with(|s| s.ready) {
        reset()?;
    }
    STATE.with(|s| s.scanning = true);
    // Active scan (1), interval = 0x0060 (60 ms), window = 0x0030 (30 ms), own_addr=0, filter=0.
    hci_cmd(
        OPCODE_LE_SET_SCAN_PARAMS,
        &[0x01, 0x60, 0x00, 0x30, 0x00, 0x00, 0x00],
        1000,
    )?;
    // Enable scan, filter_duplicates = 0 so scan-response names merge with adv packets.
    hci_cmd(OPCODE_LE_SET_SCAN_ENABLE, &[0x01, 0x00], 1000)?;
    Ok(())
}

/// Run a blocking BLE active scan for `duration_ms` (shell `ble scan`) and return discovered advertisers.
pub fn scan(duration_ms: u32) -> Result<Vec<BleDevice>, &'static str> {
    if !c6_link::is_ready() {
        return Err("C6 SDIO link not ready");
    }
    let ms = duration_ms.clamp(200, 5000);
    let scan_result = (|| {
        scan_start()?;
        let mut entries: Vec<ScanEntry> = Vec::new();
        let delay = Delay::new();
        let steps = (ms / 10).max(1);
        for _ in 0..steps {
            let _ = drain_adv_reports(&mut entries)?;
            delay.delay_millis(10);
        }
        rank_scan_entries(&mut entries);
        Ok(entries)
    })();
    let stop_result = if c6_link::is_ready() {
        hci_cmd(OPCODE_LE_SET_SCAN_ENABLE, &[0x00, 0x00], 1000)
    } else {
        Ok(Vec::new())
    };
    STATE.with(|s| s.scanning = false);
    if let Ok(entries) = &scan_result {
        store_devices(entries);
    }
    let entries = scan_result?;
    stop_result?;
    Ok(entries.into_iter().map(|e| e.dev).collect())
}

fn parse_adv_report(data: &[u8], entries: &mut Vec<ScanEntry>) -> bool {
    if data.len() < 12 {
        return false;
    }
    let mut changed = false;
    // Layout: [num_reports, (evt_type, addr_type, addr[6], data_len, adv_data..., rssi) * num_reports]
    let num_reports = data[0] as usize;
    let mut off = 1usize;
    for _ in 0..num_reports {
        if off + 10 > data.len() {
            break;
        }
        let adv_len = data[off + 8] as usize;
        if off + 9 + adv_len >= data.len() {
            break;
        }
        let mut addr = [0u8; 6];
        for i in 0..6 {
            addr[i] = data[off + 2 + (5 - i)];
        }
        let adv = &data[off + 9..off + 9 + adv_len];
        let rssi = data[off + 9 + adv_len] as i8;
        let (name, is_complete) = extract_adv_name(adv);
        let manufacturer_id = crate::services::ble::extract_manufacturer_id(adv);

        if let Some(existing) = entries.iter_mut().find(|d| d.dev.addr == addr) {
            if existing.dev.rssi.abs_diff(rssi) >= 2 {
                changed = true;
            }
            existing.dev.rssi = rssi;
            if manufacturer_id.is_some() && existing.dev.manufacturer_id != manufacturer_id {
                existing.dev.manufacturer_id = manufacturer_id;
                changed = true;
            }
            let should_upgrade = !name.is_empty()
                && ((is_complete
                    && (!existing.complete_name || name.len() > existing.dev.name.len()))
                    || (!existing.complete_name && name.len() > existing.dev.name.len()));
            if should_upgrade {
                existing.dev.name = name;
                existing.complete_name = is_complete;
                changed = true;
            }
        } else if entries.len() < MAX_BLE_DEVICES {
            entries.push(ScanEntry {
                dev: BleDevice {
                    addr,
                    rssi,
                    name,
                    manufacturer_id,
                },
                complete_name: is_complete,
            });
            changed = true;
        } else if let Some((evict_idx, weakest)) = entries
            .iter()
            .enumerate()
            .min_by_key(|(_, e)| {
                (
                    !e.dev.name.is_empty(),
                    e.dev.manufacturer_id.is_some(),
                    e.dev.rssi,
                )
            })
        {
            let new_key = (!name.is_empty(), manufacturer_id.is_some(), rssi);
            let old_key = (
                !weakest.dev.name.is_empty(),
                weakest.dev.manufacturer_id.is_some(),
                weakest.dev.rssi,
            );
            if new_key > old_key {
                entries[evict_idx] = ScanEntry {
                    dev: BleDevice {
                        addr,
                        rssi,
                        name,
                        manufacturer_id,
                    },
                    complete_name: is_complete,
                };
                changed = true;
            }
        }
        off += 10 + adv_len;
    }
    changed
}

fn decode_adv_name_slice(raw: &[u8]) -> Option<String> {
    let valid = match core::str::from_utf8(raw) {
        Ok(s) => s,
        Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 => {
            core::str::from_utf8(&raw[..e.valid_up_to()]).ok()?
        }
        Err(_) => return None,
    };
    let clean: String = valid.chars().filter(|c| !c.is_control()).collect();
    if clean.is_empty() { None } else { Some(clean) }
}

/// Extract `(device_name, is_complete_0x09)` from BLE advertising / scan-response AD structures.
fn extract_adv_name(adv: &[u8]) -> (String, bool) {
    let mut pos = 0usize;
    let mut shortened: Option<String> = None;
    while pos + 2 <= adv.len() {
        let len = adv[pos] as usize;
        if len == 0 || pos + 1 + len > adv.len() {
            break;
        }
        let ad_type = adv[pos + 1];
        let payload = &adv[pos + 2..pos + 1 + len];
        // Prefer Complete Local Name (0x09) over Shortened Local Name (0x08).
        if ad_type == 0x09 && !payload.is_empty() {
            if let Some(s) = decode_adv_name_slice(payload) {
                return (s, true);
            }
        } else if ad_type == 0x08 && !payload.is_empty() && shortened.is_none() {
            shortened = decode_adv_name_slice(payload);
        }
        pos += 1 + len;
    }
    (shortened.unwrap_or_default(), false)
}

fn mark_ui_dirty() {
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

/// Start a non-blocking BLE scan in the cooperative executor so GUI/touch stay responsive.
pub fn request_scan(duration_ms: u32) -> Result<(), &'static str> {
    if !c6_link::is_ready() {
        return Err("C6 SDIO link not ready");
    }
    let already_scanning = STATE.with(|s| {
        if s.scanning {
            true
        } else {
            s.scanning = true;
            false
        }
    });
    if already_scanning {
        return Ok(());
    }
    mark_ui_dirty();

    let ms = duration_ms.clamp(200, 5000);
    crate::kernel::executor::spawn("ble-scan", async move {
        if let Err(e) = scan_start() {
            STATE.with(|s| s.scanning = false);
            crate::kprintln!("ble: async scan start failed: {}", e);
            mark_ui_dirty();
            return;
        }

        let mut entries: Vec<ScanEntry> = Vec::new();
        let steps = (ms / 20).max(1);
        for _ in 0..steps {
            if !STATE.with(|s| s.enabled && s.scanning) || !c6_link::is_ready() {
                break;
            }
            match drain_adv_reports(&mut entries) {
                Ok(true) => {
                    rank_scan_entries(&mut entries);
                    store_devices(&entries);
                    mark_ui_dirty();
                }
                Ok(false) => {}
                Err(_) => break,
            }
            crate::kernel::time::sleep_ms(20).await;
        }

        if c6_link::is_ready() {
            let _ = hci_cmd(OPCODE_LE_SET_SCAN_ENABLE, &[0x00, 0x00], 300);
        }
        let still_enabled = STATE.with(|s| s.enabled);
        if still_enabled {
            rank_scan_entries(&mut entries);
            store_devices(&entries);
        }
        STATE.with(|s| s.scanning = false);
        mark_ui_dirty();
    });
    Ok(())
}
