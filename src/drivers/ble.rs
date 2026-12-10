//! Bluetooth Low Energy (BLE) H4 HCI driver over ESP32-C6 SDIO (`IF_HCI`).

use alloc::string::String;
use alloc::vec::Vec;

use esp_hal::delay::Delay;

use crate::drivers::c6_link;

const HCI_PKT_CMD: u8 = 0x01;
const HCI_PKT_EVT: u8 = 0x04;

const EVT_CMD_COMPLETE: u8 = 0x0E;
const EVT_LE_META: u8 = 0x3E;
const SUBEVT_LE_ADV_REPORT: u8 = 0x02;

const OPCODE_RESET: u16 = 0x0C03;
const OPCODE_READ_LOCAL_VERSION: u16 = 0x1001;
const OPCODE_READ_BD_ADDR: u16 = 0x1009;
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
}

fn hci_cmd(opcode: u16, params: &[u8], timeout_ms: u32) -> Result<Vec<u8>, &'static str> {
    let mut pkt = Vec::with_capacity(3 + params.len());
    pkt.extend_from_slice(&opcode.to_le_bytes());
    pkt.push(params.len() as u8);
    pkt.extend_from_slice(params);

    c6_link::send_frame(c6_link::IF_HCI, HCI_PKT_CMD, &pkt)?;

    let delay = Delay::new();
    let iters = (timeout_ms / 5).max(1);
    for _ in 0..iters {
        if let Some(frame) = c6_link::poll_rx_once()? {
            if frame.if_type == c6_link::IF_HCI && frame.pkt_type == HCI_PKT_EVT {
                // Command Complete event: [0x0E, param_len, num_pkts, op_lo, op_hi, status, ...]
                if frame.payload.len() >= 6 && frame.payload[0] == EVT_CMD_COMPLETE {
                    let resp_op = u16::from_le_bytes([frame.payload[3], frame.payload[4]]);
                    if resp_op == opcode {
                        if frame.payload[5] != 0 {
                            return Err("BLE HCI command returned non-zero status");
                        }
                        return Ok(frame.payload[6..].to_vec());
                    }
                }
            }
        }
        delay.delay_millis(5);
    }
    Err("BLE HCI command timeout")
}

/// Send `HCI_Reset` to the ESP32-C6 Bluetooth controller.
pub fn reset() -> Result<(), &'static str> {
    let _ = hci_cmd(OPCODE_RESET, &[], 1000)?;
    Ok(())
}

/// Query Bluetooth controller HCI/LMP version & manufacturer ID.
pub fn read_local_version() -> Result<BleVersion, &'static str> {
    let p = hci_cmd(OPCODE_READ_LOCAL_VERSION, &[], 1000)?;
    if p.len() < 8 {
        return Err("short HCI version response");
    }
    Ok(BleVersion {
        hci_ver: p[0],
        lmp_ver: p[3],
        manufacturer: u16::from_le_bytes([p[4], p[5]]),
    })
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
    Ok(addr)
}

/// Run a passive BLE scan for `duration_ms` and return unique discovered advertisers.
pub fn scan(duration_ms: u32) -> Result<Vec<BleDevice>, &'static str> {
    let ms = duration_ms.clamp(200, 5000);
    // Passive scan (0), interval = 0x0060 (60 ms), window = 0x0030 (30 ms), own_addr=0, filter=0.
    let _ = hci_cmd(OPCODE_LE_SET_SCAN_PARAMS, &[0x00, 0x60, 0x00, 0x30, 0x00, 0x00, 0x00], 1000)?;
    let _ = hci_cmd(OPCODE_LE_SET_SCAN_ENABLE, &[0x01, 0x01], 1000)?;

    let mut devices: Vec<BleDevice> = Vec::new();
    let delay = Delay::new();
    let steps = (ms / 10).max(1);

    for _ in 0..steps {
        while let Ok(Some(frame)) = c6_link::poll_rx_once() {
            if frame.if_type == c6_link::IF_HCI
                && frame.pkt_type == HCI_PKT_EVT
                && frame.payload.len() >= 14
                && frame.payload[0] == EVT_LE_META
                && frame.payload[2] == SUBEVT_LE_ADV_REPORT
            {
                parse_adv_report(&frame.payload[3..], &mut devices);
            }
        }
        delay.delay_millis(10);
    }

    let _ = hci_cmd(OPCODE_LE_SET_SCAN_ENABLE, &[0x00, 0x00], 1000);
    Ok(devices)
}

fn parse_adv_report(data: &[u8], devices: &mut Vec<BleDevice>) {
    if data.len() < 12 {
        return;
    }
    // Single report layout: [num_reports, evt_type, addr_type, addr[6], data_len, adv_data..., rssi]
    let adv_len = data[9] as usize;
    if 10 + adv_len >= data.len() {
        return;
    }
    let mut addr = [0u8; 6];
    for i in 0..6 {
        addr[i] = data[3 + (5 - i)];
    }
    let rssi = data[10 + adv_len] as i8;
    let adv = &data[10..10 + adv_len];
    let name = extract_adv_name(adv);

    if let Some(existing) = devices.iter_mut().find(|d| d.addr == addr) {
        existing.rssi = rssi;
        if existing.name.is_empty() && !name.is_empty() {
            existing.name = name;
        }
    } else if devices.len() < 24 {
        devices.push(BleDevice { addr, rssi, name });
    }
}

fn extract_adv_name(adv: &[u8]) -> String {
    let mut pos = 0usize;
    while pos + 2 <= adv.len() {
        let len = adv[pos] as usize;
        if len == 0 || pos + 1 + len > adv.len() {
            break;
        }
        let ad_type = adv[pos + 1];
        // 0x08 = Shortened Local Name, 0x09 = Complete Local Name
        if (ad_type == 0x08 || ad_type == 0x09) && len > 1 {
            if let Ok(s) = core::str::from_utf8(&adv[pos + 2..pos + 1 + len]) {
                return String::from(s);
            }
        }
        pos += 1 + len;
    }
    String::new()
}
