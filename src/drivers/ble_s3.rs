//! ESP32-S3 on-chip BLE HCI driver using `esp-radio` (`BleConnector`).

use esp_hal::peripherals::BT;
use esp_radio::ble::Config;
use esp_radio::ble::controller::BleConnector;

use crate::kernel::executor;
use crate::kernel::sync::Mutex;
use crate::kernel::time;

pub const MAX_BLE_DEVICES: usize = 48;

const HCI_PKT_CMD: u8 = 0x01;
const HCI_PKT_EVT: u8 = 0x04;

const EVT_CMD_COMPLETE: u8 = 0x0E;
const EVT_LE_META: u8 = 0x3E;
const SUBEVT_LE_ADV_REPORT: u8 = 0x02;

const OPCODE_RESET: u16 = 0x0C03;
const OPCODE_SET_EVENT_MASK: u16 = 0x0C01;
const OPCODE_READ_BD_ADDR: u16 = 0x1009;
const OPCODE_LE_SET_EVENT_MASK: u16 = 0x2001;
const OPCODE_LE_SET_ADV_PARAMS: u16 = 0x2006;
const OPCODE_LE_SET_ADV_DATA: u16 = 0x2008;
const OPCODE_LE_SET_ADV_ENABLE: u16 = 0x200A;
const OPCODE_LE_SET_SCAN_PARAMS: u16 = 0x200B;
const OPCODE_LE_SET_SCAN_ENABLE: u16 = 0x200C;

#[derive(Clone, Copy)]
pub struct BleDeviceEntry {
    pub addr: [u8; 6],
    pub rssi: i8,
    pub name: [u8; 24],
    pub name_len: u8,
    pub has_real_name: bool,
}

impl BleDeviceEntry {
    pub const fn empty() -> Self {
        Self {
            addr: [0; 6],
            rssi: 0,
            name: [0; 24],
            name_len: 0,
            has_real_name: false,
        }
    }

    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("")
    }
}

struct BleState {
    ready: bool,
    enabled: bool,
    discoverable: bool,
    adv_dirty: bool,
    scanning: bool,
    scan_requested: bool,
    bd_addr: [u8; 6],
    devices: [BleDeviceEntry; MAX_BLE_DEVICES],
    device_count: usize,
}

impl BleState {
    const fn new() -> Self {
        Self {
            ready: false,
            enabled: true,
            discoverable: false,
            adv_dirty: false,
            scanning: false,
            scan_requested: false,
            bd_addr: [0; 6],
            devices: [BleDeviceEntry::empty(); MAX_BLE_DEVICES],
            device_count: 0,
        }
    }
}

static STATE: Mutex<BleState> = Mutex::new(BleState::new());

/// Initialise the ESP32-S3 BLE controller (requires `esp_rtos` already started).
pub fn init(bt: BT<'static>) -> Result<(), &'static str> {
    let connector = BleConnector::new(bt, Config::default())
        .map_err(|_| "esp-radio BLE init failed")?;

    STATE.with(|s| {
        s.ready = true;
        s.enabled = true;
    });
    executor::spawn("ble", ble_task(connector));
    Ok(())
}

pub fn is_ready() -> bool {
    STATE.with(|s| s.ready)
}

pub fn is_enabled() -> bool {
    STATE.with(|s| s.enabled)
}

pub fn set_enabled(on: bool) {
    STATE.with(|s| {
        s.enabled = on;
        if !on {
            s.discoverable = false;
            s.adv_dirty = true;
            s.scan_requested = false;
            s.device_count = 0;
        }
    });
}

pub fn is_discoverable() -> bool {
    STATE.with(|s| s.discoverable)
}

pub fn set_discoverable(on: bool) {
    STATE.with(|s| {
        if on {
            s.enabled = true;
        }
        if s.discoverable != on {
            s.discoverable = on;
            s.adv_dirty = true;
        }
    });
}

pub fn is_scanning() -> bool {
    STATE.with(|s| s.scanning)
}

pub fn bd_addr() -> [u8; 6] {
    STATE.with(|s| s.bd_addr)
}

/// Request an asynchronous BLE scan. Returns `false` if BLE is not ready.
pub fn request_scan() -> bool {
    STATE.with(|s| {
        if !s.ready {
            return false;
        }
        s.enabled = true;
        s.scan_requested = true;
        true
    })
}

pub fn devices() -> ([BleDeviceEntry; MAX_BLE_DEVICES], usize) {
    STATE.with(|s| (s.devices, s.device_count))
}

async fn send_hci_cmd(
    connector: &mut BleConnector<'_>,
    opcode: u16,
    params: &[u8],
    out_buf: &mut [u8],
) -> Result<usize, ()> {
    let mut pkt = [0u8; 64];
    if params.len() + 4 > pkt.len() {
        return Err(());
    }
    let op = opcode.to_le_bytes();
    pkt[0] = HCI_PKT_CMD;
    pkt[1] = op[0];
    pkt[2] = op[1];
    pkt[3] = params.len() as u8;
    pkt[4..4 + params.len()].copy_from_slice(params);

    connector.write(&pkt[..4 + params.len()]).map_err(|_| ())?;

    for _ in 0..80 {
        while let len @ 1.. = connector.next(out_buf).unwrap_or(0) {
            if len >= 7
                && out_buf[0] == HCI_PKT_EVT
                && out_buf[1] == EVT_CMD_COMPLETE
            {
                let resp_op = u16::from_le_bytes([out_buf[4], out_buf[5]]);
                if resp_op == opcode {
                    if out_buf[6] != 0 {
                        return Err(());
                    }
                    return Ok(len);
                }
            }
        }
        time::sleep_ms(10).await;
    }
    Err(())
}

async fn ble_task(mut connector: BleConnector<'static>) {
    let mut buf = [0u8; 264];

    let _ = send_hci_cmd(&mut connector, OPCODE_RESET, &[], &mut buf).await;
    // Allow LE Meta Event in standard event mask (bit 61 = byte 7 bit 5) and LE Scan/Adv events.
    let _ = send_hci_cmd(
        &mut connector,
        OPCODE_SET_EVENT_MASK,
        &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x3F],
        &mut buf,
    )
    .await;
    let _ = send_hci_cmd(
        &mut connector,
        OPCODE_LE_SET_EVENT_MASK,
        &[0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        &mut buf,
    )
    .await;

    if let Ok(len) = send_hci_cmd(&mut connector, OPCODE_READ_BD_ADDR, &[], &mut buf).await {
        if len >= 13 {
            let mut addr = [0u8; 6];
            for i in 0..6 {
                addr[i] = buf[7 + (5 - i)];
            }
            STATE.with(|s| s.bd_addr = addr);
        }
    }

    loop {
        let (do_scan, do_adv, disc_on) = STATE.with(|s| {
            let sc = s.scan_requested;
            s.scan_requested = false;
            let ad = s.adv_dirty;
            s.adv_dirty = false;
            (sc, ad, s.discoverable && s.enabled)
        });

        if do_adv {
            let _ = send_hci_cmd(&mut connector, OPCODE_LE_SET_ADV_ENABLE, &[0x00], &mut buf).await;
            if disc_on {
                // Min/Max interval 0x00A0 (100ms), ADV_IND (0), own=0, peer=0, all channels (7), filter=0
                let _ = send_hci_cmd(
                    &mut connector,
                    OPCODE_LE_SET_ADV_PARAMS,
                    &[
                        0xA0, 0x00, 0xA0, 0x00, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0x07, 0x00,
                    ],
                    &mut buf,
                )
                .await;
                // AD: Flags (0x06) + Complete Local Name "ESP32-OS"
                let mut adv_data = [0u8; 32];
                let name = b"ESP32-OS";
                adv_data[0] = 1 + 3 + 1 + name.len() as u8;
                adv_data[1] = 2;
                adv_data[2] = 0x01;
                adv_data[3] = 0x06;
                adv_data[4] = (1 + name.len()) as u8;
                adv_data[5] = 0x09;
                adv_data[6..6 + name.len()].copy_from_slice(name);
                let _ = send_hci_cmd(&mut connector, OPCODE_LE_SET_ADV_DATA, &adv_data, &mut buf).await;
                let _ = send_hci_cmd(&mut connector, OPCODE_LE_SET_ADV_ENABLE, &[0x01], &mut buf).await;
            }
        }

        if do_scan {
            STATE.with(|s| {
                s.scanning = true;
                s.device_count = 0;
            });

            // Active scan (0x01) with Wi-Fi coex-friendly duty cycle: interval 0x0060 (60ms), window 0x0040 (40ms).
            let params_ok = send_hci_cmd(
                &mut connector,
                OPCODE_LE_SET_SCAN_PARAMS,
                &[0x01, 0x60, 0x00, 0x40, 0x00, 0x00, 0x00],
                &mut buf,
            )
            .await
            .is_ok();
            if params_ok
                && send_hci_cmd(
                    &mut connector,
                    OPCODE_LE_SET_SCAN_ENABLE,
                    &[0x01, 0x00],
                    &mut buf,
                )
                .await
                .is_ok()
            {
                let mut devs = [BleDeviceEntry::empty(); MAX_BLE_DEVICES];
                let mut count = 0usize;
                for tick in 0..300 {
                    while let len @ 1.. = connector.next(&mut buf).unwrap_or(0) {
                        if len >= 15
                            && buf[0] == HCI_PKT_EVT
                            && buf[1] == EVT_LE_META
                            && buf[3] == SUBEVT_LE_ADV_REPORT
                        {
                            parse_adv_report(&buf[4..len], &mut devs, &mut count);
                        }
                    }
                    if tick % 50 == 49 {
                        STATE.with(|s| {
                            s.devices = devs;
                            s.device_count = count;
                        });
                        #[cfg(feature = "has-display")]
                        crate::gui::mark_dirty();
                    }
                    time::sleep_ms(10).await;
                }
                let _ = send_hci_cmd(
                    &mut connector,
                    OPCODE_LE_SET_SCAN_ENABLE,
                    &[0x00, 0x00],
                    &mut buf,
                )
                .await;

                // Sort: real local names first, then vendor-identified, then strongest RSSI.
                devs[..count].sort_unstable_by(|a, b| {
                    b.has_real_name
                        .cmp(&a.has_real_name)
                        .then_with(|| (b.name_len > 0).cmp(&(a.name_len > 0)))
                        .then_with(|| b.rssi.cmp(&a.rssi))
                });

                STATE.with(|s| {
                    s.devices = devs;
                    s.device_count = count;
                });
            }

            STATE.with(|s| s.scanning = false);
            #[cfg(feature = "has-display")]
            crate::gui::mark_dirty();
        }

        time::sleep_ms(50).await;
    }
}

fn parse_adv_report(data: &[u8], devs: &mut [BleDeviceEntry; MAX_BLE_DEVICES], count: &mut usize) {
    if data.is_empty() {
        return;
    }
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
        off += 10 + adv_len;

        let (name_buf, name_len, has_real_name) = extract_adv_label(adv);

        if let Some(existing) = devs[..*count].iter_mut().find(|d| d.addr == addr) {
            existing.rssi = rssi;
            if has_real_name || (!existing.has_real_name && existing.name_len == 0 && name_len > 0) {
                existing.name = name_buf;
                existing.name_len = name_len;
                existing.has_real_name = has_real_name;
            }
        } else if *count < MAX_BLE_DEVICES {
            devs[*count] = BleDeviceEntry {
                addr,
                rssi,
                name: name_buf,
                name_len,
                has_real_name,
            };
            *count += 1;
        } else if has_real_name {
            if let Some(slot) = devs[..*count]
                .iter_mut()
                .filter(|d| !d.has_real_name)
                .min_by_key(|d| d.rssi)
            {
                *slot = BleDeviceEntry {
                    addr,
                    rssi,
                    name: name_buf,
                    name_len,
                    has_real_name,
                };
            }
        }
    }
}

fn copy_name(s: &[u8]) -> ([u8; 24], u8) {
    let mut out = [0u8; 24];
    let mut n = 0usize;
    for &b in s {
        if n >= out.len() {
            break;
        }
        if (0x20..=0x7E).contains(&b) {
            out[n] = b;
            n += 1;
        }
    }
    (out, n as u8)
}

fn vendor_name(company_id: u16) -> Option<&'static [u8]> {
    match company_id {
        0x004C => Some(b"Apple BLE"),
        0x00E0 => Some(b"Google BLE"),
        0x0006 => Some(b"Microsoft BLE"),
        0x0075 => Some(b"Samsung BLE"),
        0x038F => Some(b"Xiaomi BLE"),
        0x02E5 => Some(b"Espressif BLE"),
        0x0059 => Some(b"Nordic BLE"),
        0x0157 => Some(b"Amazfit BLE"),
        0x0087 => Some(b"Garmin BLE"),
        0x0046 => Some(b"MediaTek BLE"),
        0x000D => Some(b"TI BLE"),
        0x000F => Some(b"Broadcom BLE"),
        _ => None,
    }
}

fn extract_adv_label(adv: &[u8]) -> ([u8; 24], u8, bool) {
    let mut pos = 0usize;
    let mut fallback: Option<([u8; 24], u8)> = None;

    while pos + 2 <= adv.len() {
        let len = adv[pos] as usize;
        if len == 0 || pos + 1 + len > adv.len() {
            break;
        }
        let ad_type = adv[pos + 1];
        let payload = &adv[pos + 2..pos + 1 + len];

        // 0x08 = Shortened Local Name, 0x09 = Complete Local Name
        if (ad_type == 0x08 || ad_type == 0x09) && !payload.is_empty() {
            let (buf, n) = copy_name(payload);
            if n > 0 {
                return (buf, n, true);
            }
        } else if ad_type == 0xFF && payload.len() >= 2 && fallback.is_none() {
            let cid = u16::from_le_bytes([payload[0], payload[1]]);
            if let Some(v) = vendor_name(cid) {
                fallback = Some(copy_name(v));
            }
        }
        pos += 1 + len;
    }

    if let Some((buf, n)) = fallback {
        (buf, n, false)
    } else {
        ([0u8; 24], 0, false)
    }
}
