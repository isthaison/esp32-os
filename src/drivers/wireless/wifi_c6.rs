//! Wi-Fi driver over ESP32-C6 ESP-Hosted-MCU RPC (`IF_SERIAL`).

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::drivers::c6_link;
use crate::kernel::sync::Mutex;

const ENDPOINT_RPC_REQ: &[u8] = b"RPCRsp";

// ESP-Hosted-MCU Rpc_MsgType
const MSG_TYPE_REQ: u32 = 1;
const MSG_TYPE_RESP: u32 = 2;
const MSG_TYPE_EVENT: u32 = 3;

// ESP-Hosted-MCU RpcId (rpc_v2.proto enum values)
const RPC_REQ_GET_MAC: u32 = 257;
const RPC_REQ_WIFI_SET_MODE: u32 = 260;
const RPC_REQ_OTA_BEGIN: u32 = 272;
const RPC_REQ_OTA_WRITE: u32 = 273;
const RPC_REQ_OTA_END: u32 = 274;
const RPC_REQ_WIFI_SET_MAX_TX_POWER: u32 = 275;
const RPC_REQ_WIFI_INIT: u32 = 278;
const RPC_REQ_WIFI_START: u32 = 280;
const RPC_REQ_WIFI_CONNECT: u32 = 282;
const RPC_REQ_WIFI_DISCONNECT: u32 = 283;
const RPC_REQ_WIFI_SET_CONFIG: u32 = 284;
const RPC_REQ_WIFI_SCAN_START: u32 = 286;
const RPC_REQ_WIFI_SCAN_GET_AP_RECORDS: u32 = 289;
const RPC_REQ_WIFI_STA_GET_AP_INFO: u32 = 294;
const RPC_REQ_GET_FW_VERSION_LEGACY: u32 = 327;
const RPC_REQ_GET_FW_VERSION: u32 = 350;
const RPC_EVT_WIFI_NO_ARGS: u32 = 773;
const RPC_EVT_STA_SCAN_DONE: u32 = 774;
const RPC_EVT_STA_CONNECTED: u32 = 775;
const RPC_EVT_STA_DISCONNECTED: u32 = 776;
const RPC_RESP_ID_OFFSET: u32 = 256;
const OTA_CHUNK_SIZE: usize = 1400;
const OTA_MAX_IMAGE_SIZE: usize = 1024 * 1024;
const ESP_IMAGE_HEADER_LEN: usize = 24;
const ESP32C6_CHIP_ID: u16 = 13;

static RPC_UID: AtomicU32 = AtomicU32::new(1);
static OTA_BUSY: AtomicBool = AtomicBool::new(false);
// Non-interrupt-disabling exclusion lock for SDIO RPC transactions.
// NEVER wrap blocking SDIO I/O in `Mutex::with` (which disables all interrupts
// via `critical_section::with` and starves the MIPI-DSI VDMA block-done ISR!).
static RPC_BUSY: AtomicBool = AtomicBool::new(false);

struct RpcGuard;

impl RpcGuard {
    fn acquire() -> Result<Self, &'static str> {
        if RPC_BUSY
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("Wi-Fi RPC busy");
        }
        Ok(Self)
    }
}

impl Drop for RpcGuard {
    fn drop(&mut self) {
        RPC_BUSY.store(false, Ordering::Release);
    }
}

#[derive(Clone, Copy)]
pub struct FwVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

pub struct ApRecord {
    pub ssid: String,
    pub bssid: [u8; 6],
    pub channel: u8,
    pub rssi: i8,
}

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
}

#[derive(Clone, Copy)]
pub struct ConnectionInfo {
    pub ssid: [u8; 32],
    pub ssid_len: u8,
    pub bssid: [u8; 6],
    pub channel: u8,
    pub rssi: Option<i8>,
}

struct WifiState {
    ready: bool,
    started: bool,
    scanning: bool,
    aps: [ApEntry; MAX_APS],
    ap_count: usize,
    connect_status: ConnectStatus,
    connection_info: Option<ConnectionInfo>,
    target_ssid: [u8; 32],
    target_ssid_len: usize,
}

impl WifiState {
    const fn new() -> Self {
        Self {
            ready: false,
            started: false,
            scanning: false,
            aps: [ApEntry::empty(); MAX_APS],
            ap_count: 0,
            connect_status: ConnectStatus::Idle,
            connection_info: None,
            target_ssid: [0; 32],
            target_ssid_len: 0,
        }
    }
}

static STATE: Mutex<WifiState> = Mutex::new(WifiState::new());

// ── Minimal protobuf helpers ──────────────────────────────────────────────────

fn pb_write_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn pb_write_tag(out: &mut Vec<u8>, field: u32, wire_type: u32) {
    pb_write_varint(out, ((field << 3) | wire_type) as u64);
}

fn pb_write_u32(out: &mut Vec<u8>, field: u32, v: u32) {
    pb_write_tag(out, field, 0);
    pb_write_varint(out, v as u64);
}

fn pb_write_bytes(out: &mut Vec<u8>, field: u32, data: &[u8]) {
    pb_write_tag(out, field, 2);
    pb_write_varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

/// Read the `resp` (field 1, varint) result code from an ESP-Hosted response body.
fn resp_code(body: &[u8]) -> Option<i32> {
    let mut pos = 0usize;
    while pos < body.len() {
        let tag = pb_read_varint(body, &mut pos)?;
        let field = (tag >> 3) as u32;
        let wire = (tag & 7) as u32;
        if field == 1 && wire == 0 {
            return pb_read_varint(body, &mut pos).map(|v| v as u32 as i32);
        }
        pb_skip(body, &mut pos, wire)?;
    }
    None
}

fn pb_read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut val = 0u64;
    let mut shift = 0u32;
    while *pos < buf.len() && shift < 64 {
        let b = buf[*pos];
        *pos += 1;
        val |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Some(val);
        }
        shift += 7;
    }
    None
}

fn pb_read_bytes<'a>(buf: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    let len = pb_read_varint(buf, pos)? as usize;
    if *pos + len > buf.len() {
        return None;
    }
    let slice = &buf[*pos..*pos + len];
    *pos += len;
    Some(slice)
}

fn pb_skip(buf: &[u8], pos: &mut usize, wire_type: u32) -> Option<()> {
    match wire_type {
        0 => {
            pb_read_varint(buf, pos)?;
            Some(())
        }
        1 => {
            if *pos + 8 > buf.len() {
                return None;
            }
            *pos += 8;
            Some(())
        }
        2 => {
            pb_read_bytes(buf, pos)?;
            Some(())
        }
        5 => {
            if *pos + 4 > buf.len() {
                return None;
            }
            *pos += 4;
            Some(())
        }
        _ => None,
    }
}

/// Wrap a protobuf `Rpc` message in the ESP-Hosted serial TLV envelope.
fn wrap_serial_tlv(proto: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(6 + ENDPOINT_RPC_REQ.len() + proto.len());
    // TLV 1: endpoint name
    out.push(0x01);
    out.extend_from_slice(&(ENDPOINT_RPC_REQ.len() as u16).to_le_bytes());
    out.extend_from_slice(ENDPOINT_RPC_REQ);
    // TLV 2: protobuf payload
    out.push(0x02);
    out.extend_from_slice(&(proto.len() as u16).to_le_bytes());
    out.extend_from_slice(proto);
    out
}

/// Extract the protobuf `Rpc` payload from an ESP-Hosted serial TLV envelope.
fn unwrap_serial_tlv(raw: &[u8]) -> Option<&[u8]> {
    let mut pos = 0usize;
    while pos + 3 <= raw.len() {
        let t = raw[pos];
        let len = u16::from_le_bytes([raw[pos + 1], raw[pos + 2]]) as usize;
        pos += 3;
        if pos + len > raw.len() {
            return None;
        }
        if t == 0x02 {
            return Some(&raw[pos..pos + len]);
        }
        pos += len;
    }
    None
}

/// Send an ESP-Hosted RPC request and wait for its `Resp` protobuf body.
fn rpc_call(
    msg_id: u32,
    body_field: Option<(u32, &[u8])>,
    timeout_ms: u32,
) -> Result<(u32, Vec<u8>), &'static str> {
    if OTA_BUSY.load(Ordering::Acquire) {
        return Err("C6 OTA update in progress");
    }
    let _guard = RpcGuard::acquire()?;
    if OTA_BUSY.load(Ordering::Acquire) {
        return Err("C6 OTA update in progress");
    }
    rpc_call_locked(msg_id, body_field, timeout_ms)
}

fn parse_mac_bytes(raw: &[u8]) -> Option<[u8; 6]> {
    if raw.len() == 6 {
        let mut mac = [0u8; 6];
        mac.copy_from_slice(raw);
        return Some(mac);
    }
    // ESP-Hosted-MCU returns MAC as ASCII "aa:bb:cc:dd:ee:ff" (optionally NUL-terminated).
    let trimmed = match raw.iter().position(|&b| b == 0) {
        Some(i) => &raw[..i],
        None => raw,
    };
    let s = core::str::from_utf8(trimmed).ok()?;
    let mut mac = [0u8; 6];
    let mut idx = 0usize;
    for part in s.split(':') {
        if idx >= 6 {
            return None;
        }
        mac[idx] = u8::from_str_radix(part.trim(), 16).ok()?;
        idx += 1;
    }
    if idx == 6 { Some(mac) } else { None }
}

fn handle_rpc_event(evt_id: u32, body: &[u8]) {
    match evt_id {
        RPC_EVT_STA_CONNECTED => {
            // Rpc_Event_StaConnected: field 2 = wifi_event_sta_connected { ssid=1, bssid=2, channel=3 }
            let mut pos = 0usize;
            let mut ssid = [0u8; 32];
            let mut ssid_len = 0u8;
            let mut bssid = [0u8; 6];
            let mut channel = 0u8;
            while pos < body.len() {
                let Some(tag) = pb_read_varint(body, &mut pos) else {
                    break;
                };
                let field = (tag >> 3) as u32;
                let wire = (tag & 7) as u32;
                if field == 2 && wire == 2 {
                    if let Some(sub) = pb_read_bytes(body, &mut pos) {
                        let mut sp = 0usize;
                        while sp < sub.len() {
                            let Some(stag) = pb_read_varint(sub, &mut sp) else {
                                break;
                            };
                            let sf = (stag >> 3) as u32;
                            let sw = (stag & 7) as u32;
                            match (sf, sw) {
                                // wifi_event_sta_connected: ssid=1, ssid_len=2, bssid=3, channel=4
                                (1, 2) => {
                                    if let Some(b) = pb_read_bytes(sub, &mut sp) {
                                        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
                                        let n = end.min(32);
                                        ssid[..n].copy_from_slice(&b[..n]);
                                        ssid_len = n as u8;
                                    }
                                }
                                (2, 0) => {
                                    let len = pb_read_varint(sub, &mut sp).unwrap_or(0) as u8;
                                    if len > 0 && len <= 32 {
                                        ssid_len = len;
                                    }
                                }
                                (3, 2) => {
                                    if let Some(b) = pb_read_bytes(sub, &mut sp) {
                                        if let Some(m) = parse_mac_bytes(b) {
                                            bssid = m;
                                        }
                                    }
                                }
                                (4, 0) => channel = pb_read_varint(sub, &mut sp).unwrap_or(0) as u8,
                                _ => {
                                    if pb_skip(sub, &mut sp, sw).is_none() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                } else if pb_skip(body, &mut pos, wire).is_none() {
                    break;
                }
            }
            STATE.with(|s| {
                if ssid_len == 0 && s.target_ssid_len > 0 {
                    ssid[..s.target_ssid_len].copy_from_slice(&s.target_ssid[..s.target_ssid_len]);
                    ssid_len = s.target_ssid_len as u8;
                } else if ssid_len > 0 {
                    s.target_ssid = ssid;
                    s.target_ssid_len = ssid_len as usize;
                }
                s.connect_status = ConnectStatus::Connected;
                s.connection_info = Some(ConnectionInfo {
                    ssid,
                    ssid_len,
                    bssid,
                    channel,
                    rssi: None,
                });
            });
        }
        RPC_EVT_STA_DISCONNECTED => {
            STATE.with(|s| {
                s.connect_status = if s.connect_status == ConnectStatus::Connecting {
                    ConnectStatus::Failed
                } else {
                    ConnectStatus::Idle
                };
                s.connection_info = None;
            });
        }
        RPC_EVT_STA_SCAN_DONE => {
            STATE.with(|s| s.scanning = false);
        }
        RPC_EVT_WIFI_NO_ARGS | _ => {}
    }
}

fn rpc_call_locked(
    msg_id: u32,
    body_field: Option<(u32, &[u8])>,
    timeout_ms: u32,
) -> Result<(u32, Vec<u8>), &'static str> {
    let uid = RPC_UID.fetch_add(1, Ordering::Relaxed);
    let mut proto = Vec::with_capacity(64);
    pb_write_u32(&mut proto, 1, MSG_TYPE_REQ);
    pb_write_u32(&mut proto, 2, msg_id);
    pb_write_u32(&mut proto, 3, uid);
    if let Some((field, body)) = body_field {
        pb_write_bytes(&mut proto, field, body);
    }

    let tlv = wrap_serial_tlv(&proto);
    c6_link::send_frame(c6_link::IF_SERIAL, 0, &tlv)?;

    let expected_resp_id = msg_id + RPC_RESP_ID_OFFSET;
    let delay = esp_hal::delay::Delay::new();
    let iters = (timeout_ms / 5).max(1);
    for _ in 0..iters {
        if let Some(rx) = c6_link::pop_serial_rx()? {
            if rx.if_type != c6_link::IF_SERIAL {
                continue;
            }
            let Some(resp_proto) = unwrap_serial_tlv(&rx.payload) else {
                continue;
            };

            let mut pos = 0usize;
            let mut resp_msg_id = 0u32;
            let mut resp_type = 0u32;
            let mut resp_body = Vec::new();
            while pos < resp_proto.len() {
                let Some(tag) = pb_read_varint(resp_proto, &mut pos) else {
                    break;
                };
                let field = (tag >> 3) as u32;
                let wire = (tag & 7) as u32;
                match (field, wire) {
                    (1, 0) => resp_type = pb_read_varint(resp_proto, &mut pos).unwrap_or(0) as u32,
                    (2, 0) => resp_msg_id = pb_read_varint(resp_proto, &mut pos).unwrap_or(0) as u32,
                    (3, 0) => {
                        let _ = pb_read_varint(resp_proto, &mut pos);
                    }
                    (_, 2) => {
                        if let Some(b) = pb_read_bytes(resp_proto, &mut pos) {
                            resp_body = b.to_vec();
                        }
                    }
                    _ => {
                        if pb_skip(resp_proto, &mut pos, wire).is_none() {
                            break;
                        }
                    }
                }
            }
            if resp_type == MSG_TYPE_EVENT {
                handle_rpc_event(resp_msg_id, &resp_body);
                continue;
            }
            if resp_type == MSG_TYPE_RESP
                && (resp_msg_id == expected_resp_id || resp_msg_id == 0)
            {
                return Ok((resp_msg_id, resp_body));
            }
            crate::kprintln!(
                "wifi: ignoring rpc type={} id={} (want resp id={})",
                resp_type,
                resp_msg_id,
                expected_resp_id
            );
        }
        delay.delay_millis(5);
    }
    Err("C6 response timeout")
}

fn check_ota_response(
    response_id: u32,
    expected_id: u32,
    body: &[u8],
    failure: &'static str,
) -> Result<(), &'static str> {
    if response_id != expected_id {
        return Err("unexpected C6 OTA response ID");
    }
    let mut pos = 0usize;
    while pos < body.len() {
        let tag = pb_read_varint(body, &mut pos).ok_or("malformed C6 OTA response")?;
        let field = (tag >> 3) as u32;
        let wire = (tag & 7) as u32;
        if field == 1 && wire == 0 {
            let status = pb_read_varint(body, &mut pos)
                .ok_or("malformed C6 OTA response")? as u32 as i32;
            return if status == 0 { Ok(()) } else { Err(failure) };
        }
        pb_skip(body, &mut pos, wire).ok_or("malformed C6 OTA response")?;
    }
    Err("C6 OTA response did not contain a status")
}

/// Stream and activate an ESP32-C6 application image over the SDIO RPC link.
/// The legacy ESP-Hosted OTA end command reboots the coprocessor automatically.
pub fn ota_update<F>(image: &[u8], mut progress: F) -> Result<(), &'static str>
where
    F: FnMut(usize, usize),
{
    if !c6_link::is_ready() {
        return Err("C6 SDIO link not ready");
    }
    if is_scanning() || crate::drivers::ble::is_scanning() {
        return Err("stop Wi-Fi and BLE scans before C6 OTA");
    }
    if image.len() < ESP_IMAGE_HEADER_LEN
        || image[0] != 0xE9
        || u16::from_le_bytes([image[12], image[13]]) != ESP32C6_CHIP_ID
    {
        return Err("invalid ESP32-C6 firmware image");
    }
    if image.len() > OTA_MAX_IMAGE_SIZE {
        return Err("ESP32-C6 firmware image exceeds the OTA partition size");
    }
    if OTA_BUSY
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("C6 OTA update already in progress");
    }

    let mut ota_end_attempted = false;
    let result = (|| -> Result<(), &'static str> {
        let _guard = RpcGuard::acquire()?;
        let (response_id, body) = rpc_call_locked(RPC_REQ_OTA_BEGIN, None, 5000)?;
        check_ota_response(
            response_id,
            RPC_REQ_OTA_BEGIN + RPC_RESP_ID_OFFSET,
            &body,
            "C6 OTA begin rejected",
        )?;

        let mut written = 0usize;
        while written < image.len() {
            let end = (written + OTA_CHUNK_SIZE).min(image.len());
            let mut write_req = Vec::with_capacity(end - written + 4);
            pb_write_bytes(&mut write_req, 1, &image[written..end]);
            let (response_id, body) = rpc_call_locked(
                RPC_REQ_OTA_WRITE,
                Some((RPC_REQ_OTA_WRITE, &write_req)),
                3000,
            )?;
            check_ota_response(
                response_id,
                RPC_REQ_OTA_WRITE + RPC_RESP_ID_OFFSET,
                &body,
                "C6 OTA write rejected",
            )?;
            written = end;
            progress(written, image.len());
        }

        ota_end_attempted = true;
        let (response_id, body) = rpc_call_locked(RPC_REQ_OTA_END, None, 5000)?;
        check_ota_response(
            response_id,
            RPC_REQ_OTA_END + RPC_RESP_ID_OFFSET,
            &body,
            "C6 OTA image validation failed",
        )?;
        Ok(())
    })();

    OTA_BUSY.store(false, Ordering::Release);
    if result.is_ok() || ota_end_attempted {
        on_c6_restart();
        crate::drivers::ble::on_c6_restart();
    }
    result
}

pub(crate) fn ota_in_progress() -> bool {
    OTA_BUSY.load(Ordering::Acquire)
}

/// Enable the ESP32-C6 Bluetooth/BLE controller via ESP-Hosted `Req_FeatureControl` (387).
pub fn enable_bluetooth() -> Result<(), &'static str> {
    const RPC_REQ_FEATURE_CONTROL: u32 = 387;
    const FEATURE_BLUETOOTH: u32 = 1;
    const CMD_BT_INIT: u32 = 1;
    const CMD_BT_ENABLE: u32 = 3;

    for cmd in [CMD_BT_INIT, CMD_BT_ENABLE] {
        let mut req = Vec::with_capacity(8);
        pb_write_u32(&mut req, 1, FEATURE_BLUETOOTH);
        pb_write_u32(&mut req, 2, cmd);
        let (_id, body) = rpc_call(RPC_REQ_FEATURE_CONTROL, Some((RPC_REQ_FEATURE_CONTROL, &req)), 2000)?;
        let mut pos = 0usize;
        let mut resp_code = 0i32;
        while pos < body.len() {
            let Some(tag) = pb_read_varint(&body, &mut pos) else {
                break;
            };
            let field = (tag >> 3) as u32;
            let wire = (tag & 7) as u32;
            if field == 1 && wire == 0 {
                resp_code = pb_read_varint(&body, &mut pos).unwrap_or(0) as i32;
            } else if pb_skip(&body, &mut pos, wire).is_none() {
                break;
            }
        }
        if resp_code != 0 {
            return Err("C6 BT FeatureControl rejected");
        }
    }
    Ok(())
}

/// Query ESP-Hosted-MCU coprocessor firmware version.
pub fn get_fw_version() -> Result<FwVersion, &'static str> {
    let (_id, body) = match rpc_call(RPC_REQ_GET_FW_VERSION, None, 400) {
        Ok(res) => res,
        Err(_) => rpc_call(RPC_REQ_GET_FW_VERSION_LEGACY, None, 600)?,
    };
    let mut pos = 0usize;
    let mut major = 0u32;
    let mut minor = 0u32;
    let mut patch = 0u32;
    while pos < body.len() {
        let Some(tag) = pb_read_varint(&body, &mut pos) else {
            break;
        };
        let field = (tag >> 3) as u32;
        let wire = (tag & 7) as u32;
        match (field, wire) {
            (2, 0) => major = pb_read_varint(&body, &mut pos).unwrap_or(0) as u32,
            (3, 0) => minor = pb_read_varint(&body, &mut pos).unwrap_or(0) as u32,
            (4, 0) => patch = pb_read_varint(&body, &mut pos).unwrap_or(0) as u32,
            _ => {
                if pb_skip(&body, &mut pos, wire).is_none() {
                    break;
                }
            }
        }
    }
    Ok(FwVersion { major, minor, patch })
}

/// Read the Wi-Fi station MAC address from ESP32-C6.
pub fn get_mac() -> Result<[u8; 6], &'static str> {
    let mut req = Vec::new();
    pb_write_u32(&mut req, 1, 0); // WIFI_IF_STA = 0
    let (_id, body) = rpc_call(RPC_REQ_GET_MAC, Some((RPC_REQ_GET_MAC, &req)), 1000)?;
    let mut pos = 0usize;
    while pos < body.len() {
        let Some(tag) = pb_read_varint(&body, &mut pos) else {
            break;
        };
        let field = (tag >> 3) as u32;
        let wire = (tag & 7) as u32;
        if field == 1 && wire == 2 {
            if let Some(mac_bytes) = pb_read_bytes(&body, &mut pos) {
                if let Some(mac) = parse_mac_bytes(mac_bytes) {
                    return Ok(mac);
                }
            }
        } else if pb_skip(&body, &mut pos, wire).is_none() {
            break;
        }
    }
    Err("MAC address not found in RPC response")
}

/// Initialise and start Wi-Fi in Station mode on ESP32-C6.
pub fn start_sta() -> Result<(), &'static str> {
    if !c6_link::is_ready() {
        STATE.with(|s| {
            s.ready = false;
            s.started = false;
        });
        return Err("C6 SDIO link not ready");
    }
    if STATE.with(|s| s.started) {
        STATE.with(|s| s.ready = true);
        return Ok(());
    }
    let mut init_cfg = Vec::with_capacity(64);
    pb_write_u32(&mut init_cfg, 1, 10); // static_rx_buf_num
    pb_write_u32(&mut init_cfg, 2, 32); // dynamic_rx_buf_num
    pb_write_u32(&mut init_cfg, 3, 1); // tx_buf_type = dynamic
    pb_write_u32(&mut init_cfg, 5, 32); // dynamic_tx_buf_num
    pb_write_u32(&mut init_cfg, 8, 1); // ampdu_rx_enable
    pb_write_u32(&mut init_cfg, 9, 1); // ampdu_tx_enable
    pb_write_u32(&mut init_cfg, 11, 0); // nvs_enable = 0 (keep config in RAM)
    pb_write_u32(&mut init_cfg, 13, 6); // rx_ba_win
    pb_write_u32(&mut init_cfg, 15, 752); // beacon_max_len
    pb_write_u32(&mut init_cfg, 16, 32); // mgmt_sbuf_num
    pb_write_u32(&mut init_cfg, 20, 0x1F2F_3F4F); // WIFI_INIT_CONFIG_MAGIC

    let mut init_req = Vec::with_capacity(init_cfg.len() + 4);
    pb_write_bytes(&mut init_req, 1, &init_cfg);

    if let Err(reason) = rpc_call(
        RPC_REQ_WIFI_INIT,
        Some((RPC_REQ_WIFI_INIT, &init_req)),
        2000,
    ) {
        STATE.with(|s| s.ready = false);
        return Err(reason);
    }
    let mut mode_req = Vec::new();
    pb_write_u32(&mut mode_req, 1, 1); // WIFI_MODE_STA = 1
    if let Err(reason) = rpc_call(
        RPC_REQ_WIFI_SET_MODE,
        Some((RPC_REQ_WIFI_SET_MODE, &mode_req)),
        1500,
    ) {
        STATE.with(|s| s.ready = false);
        return Err(reason);
    }
    if let Err(reason) = rpc_call(RPC_REQ_WIFI_START, None, 2000) {
        STATE.with(|s| s.ready = false);
        return Err(reason);
    }
    // Disable 802.11ax (HE) to avoid router interop drops; use 11b|11g|11n (0x07).
    let mut proto_req = Vec::with_capacity(6);
    pb_write_u32(&mut proto_req, 1, 0); // WIFI_IF_STA
    pb_write_u32(&mut proto_req, 2, 7); // 11B | 11G | 11N
    let _ = rpc_call(297, Some((297, &proto_req)), 1000);
    // Disable Wi-Fi power save (WIFI_PS_NONE = 0).
    let mut ps_req = Vec::with_capacity(4);
    pb_write_u32(&mut ps_req, 1, 0);
    let _ = rpc_call(270, Some((270, &ps_req)), 1000);
    // Cap C6 TX power to 12 dBm (48 * 0.25 dBm) to prevent USB brownout.
    if let Err(e) = set_max_tx_power(48) {
        crate::kprintln!("wifi: set_max_tx_power(48) failed ({})", e);
    }
    c6_link::open_data_path();
    STATE.with(|s| {
        s.ready = true;
        s.started = true;
    });
    Ok(())
}

/// Set ESP32-C6 Wi-Fi maximum TX power in quarter-dBm units (range 8..=84, i.e. 2..21 dBm).
pub fn set_max_tx_power(quarter_dbm: u32) -> Result<(), &'static str> {
    let mut req = Vec::with_capacity(4);
    pb_write_u32(&mut req, 1, quarter_dbm.clamp(8, 84));
    let _ = rpc_call(
        RPC_REQ_WIFI_SET_MAX_TX_POWER,
        Some((RPC_REQ_WIFI_SET_MAX_TX_POWER, &req)),
        1000,
    )?;
    Ok(())
}

/// Drain any pending asynchronous ESP-Hosted Wi-Fi events (connected/disconnected/scan done).
pub fn poll_events() {
    if !c6_link::is_ready() || OTA_BUSY.load(Ordering::Acquire) {
        return;
    }
    let Ok(_guard) = RpcGuard::acquire() else {
        return;
    };
    for _ in 0..8 {
        let Ok(Some(rx)) = c6_link::pop_serial_rx() else {
            break;
        };
        if rx.if_type != c6_link::IF_SERIAL {
            continue;
        }
        let Some(proto) = unwrap_serial_tlv(&rx.payload) else {
            continue;
        };
        let mut pos = 0usize;
        let mut msg_type = 0u32;
        let mut msg_id = 0u32;
        let mut body = Vec::new();
        while pos < proto.len() {
            let Some(tag) = pb_read_varint(proto, &mut pos) else {
                break;
            };
            let field = (tag >> 3) as u32;
            let wire = (tag & 7) as u32;
            match (field, wire) {
                (1, 0) => msg_type = pb_read_varint(proto, &mut pos).unwrap_or(0) as u32,
                (2, 0) => msg_id = pb_read_varint(proto, &mut pos).unwrap_or(0) as u32,
                (_, 2) => {
                    if let Some(b) = pb_read_bytes(proto, &mut pos) {
                        body = b.to_vec();
                    }
                }
                _ => {
                    if pb_skip(proto, &mut pos, wire).is_none() {
                        break;
                    }
                }
            }
        }
        if msg_type == MSG_TYPE_EVENT {
            handle_rpc_event(msg_id, &body);
        }
    }
}

/// Query currently associated AP info (`esp_wifi_sta_get_ap_info`) and refresh state.
pub fn refresh_connection_info() -> Option<ConnectionInfo> {
    if !is_ready() {
        return None;
    }
    poll_events();
    let Ok((_id, body)) = rpc_call(RPC_REQ_WIFI_STA_GET_AP_INFO, None, 1000) else {
        return connection_info();
    };
    let mut pos = 0usize;
    let mut resp_code: i32 = -1;
    let mut ap: Option<ApRecord> = None;
    while pos < body.len() {
        let Some(tag) = pb_read_varint(&body, &mut pos) else {
            break;
        };
        let field = (tag >> 3) as u32;
        let wire = (tag & 7) as u32;
        match (field, wire) {
            (1, 0) => resp_code = pb_read_varint(&body, &mut pos).unwrap_or(1) as u32 as i32,
            (2, 2) => {
                if let Some(rec) = pb_read_bytes(&body, &mut pos) {
                    ap = Some(parse_ap_record(rec));
                }
            }
            _ => {
                if pb_skip(&body, &mut pos, wire).is_none() {
                    break;
                }
            }
        }
    }
    if resp_code == 0 {
        if let Some(rec) = ap {
            let mut ssid = [0u8; 32];
            let len = rec.ssid.as_bytes().len().min(32);
            ssid[..len].copy_from_slice(&rec.ssid.as_bytes()[..len]);
            let info = ConnectionInfo {
                ssid,
                ssid_len: len as u8,
                bssid: rec.bssid,
                channel: rec.channel,
                rssi: Some(rec.rssi),
            };
            STATE.with(|s| {
                s.connect_status = ConnectStatus::Connected;
                s.connection_info = Some(info);
                s.target_ssid = ssid;
                s.target_ssid_len = len;
            });
            return Some(info);
        }
    }
    connection_info()
}

pub fn is_ready() -> bool {
    c6_link::is_ready() && STATE.with(|s| s.started)
}

pub fn on_c6_restart() {
    STATE.with(|s| {
        s.ready = false;
        s.started = false;
        s.scanning = false;
        s.connect_status = ConnectStatus::Idle;
        s.connection_info = None;
        s.target_ssid = [0; 32];
        s.target_ssid_len = 0;
    });
}

pub fn is_scanning() -> bool {
    STATE.with(|s| s.scanning)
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

/// Trigger a blocking Wi-Fi scan and fetch up to `max_aps` AP records.
pub fn scan(max_aps: u32) -> Result<Vec<ApRecord>, &'static str> {
    if !is_ready() {
        start_sta()?;
    }
    STATE.with(|s| s.scanning = true);
    // Non-blocking scan with the slave's default config (config_set = 0).
    // A blocking scan with a hand-built wifi_scan_config made the C6 slave
    // reboot (SDIO RTO followed by a brown-out from its RF re-calibration).
    let mut scan_req = Vec::with_capacity(8);
    pb_write_u32(&mut scan_req, 2, 0); // block = false
    pb_write_u32(&mut scan_req, 3, 0); // config_set = 0 -> esp_wifi_scan_start(NULL, false)
    let result = rpc_call(
        RPC_REQ_WIFI_SCAN_START,
        Some((RPC_REQ_WIFI_SCAN_START, &scan_req)),
        2000,
    );
    match &result {
        Err(e) => {
            STATE.with(|s| s.scanning = false);
            crate::kprintln!("wifi: scan start failed ({})", e);
            return Err(*e);
        }
        Ok((_id, body)) => {
            if let Some(code) = resp_code(body) {
                if code != 0 {
                    STATE.with(|s| s.scanning = false);
                    crate::kprintln!("wifi: scan start rejected by C6 (err {:#x})", code);
                    return Err("C6 rejected scan start");
                }
            }
        }
    }

    // Wait for Event_StaScanDone (up to ~6 s); keep the SDIO link drained meanwhile.
    let delay = esp_hal::delay::Delay::new();
    for _ in 0..120 {
        poll_events();
        if !STATE.with(|s| s.scanning) {
            break;
        }
        delay.delay_millis(50);
    }

    let mut rec_req = Vec::new();
    pb_write_u32(&mut rec_req, 1, max_aps.clamp(1, 20));
    let records = rpc_call(
        RPC_REQ_WIFI_SCAN_GET_AP_RECORDS,
        Some((RPC_REQ_WIFI_SCAN_GET_AP_RECORDS, &rec_req)),
        2000,
    );
    STATE.with(|s| s.scanning = false);
    let (_id, body) = records?;

    let mut aps = Vec::new();
    let mut pos = 0usize;
    while pos < body.len() {
        let Some(tag) = pb_read_varint(&body, &mut pos) else {
            break;
        };
        let field = (tag >> 3) as u32;
        let wire = (tag & 7) as u32;
        if field == 3 && wire == 2 {
            if let Some(rec) = pb_read_bytes(&body, &mut pos) {
                aps.push(parse_ap_record(rec));
            }
        } else if pb_skip(&body, &mut pos, wire).is_none() {
            break;
        }
    }
    STATE.with(|s| {
        s.ap_count = 0;
        s.aps = [ApEntry::empty(); MAX_APS];
        for ap in aps.iter().take(MAX_APS) {
            let bytes = ap.ssid.as_bytes();
            let len = bytes.len().min(32);
            let mut entry = ApEntry::empty();
            entry.ssid[..len].copy_from_slice(&bytes[..len]);
            entry.ssid_len = len as u8;
            entry.bssid = ap.bssid;
            entry.channel = ap.channel;
            entry.rssi = ap.rssi;
            s.aps[s.ap_count] = entry;
            s.ap_count += 1;
        }
    });
    Ok(aps)
}

fn parse_ap_record(rec: &[u8]) -> ApRecord {
    let mut pos = 0usize;
    let mut bssid = [0u8; 6];
    let mut ssid = String::new();
    let mut channel = 0u8;
    let mut rssi = 0i8;
    while pos < rec.len() {
        let Some(tag) = pb_read_varint(rec, &mut pos) else {
            break;
        };
        let field = (tag >> 3) as u32;
        let wire = (tag & 7) as u32;
        match (field, wire) {
            (1, 2) => {
                if let Some(b) = pb_read_bytes(rec, &mut pos) {
                    let n = b.len().min(6);
                    bssid[..n].copy_from_slice(&b[..n]);
                }
            }
            (2, 2) => {
                if let Some(s) = pb_read_bytes(rec, &mut pos) {
                    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
                    if let Ok(text) = core::str::from_utf8(&s[..end]) {
                        ssid = String::from(text);
                    }
                }
            }
            (3, 0) => channel = pb_read_varint(rec, &mut pos).unwrap_or(0) as u8,
            (5, 0) => rssi = pb_read_varint(rec, &mut pos).unwrap_or(0) as i8,
            _ => {
                if pb_skip(rec, &mut pos, wire).is_none() {
                    break;
                }
            }
        }
    }
    ApRecord {
        ssid,
        bssid,
        channel,
        rssi,
    }
}

/// Configure STA credentials and connect to an AP.
pub fn connect(ssid: &str, password: &str) -> Result<(), &'static str> {
    if ssid.is_empty() || ssid.len() > 32 || password.len() > 64 {
        return Err("invalid SSID or password length");
    }
    if !is_ready() {
        if let Err(reason) = start_sta() {
            STATE.with(|s| s.connect_status = ConnectStatus::Failed);
            return Err(reason);
        }
    }
    STATE.with(|s| {
        s.connect_status = ConnectStatus::Connecting;
        s.target_ssid = [0; 32];
        let len = ssid.as_bytes().len();
        s.target_ssid[..len].copy_from_slice(ssid.as_bytes());
        s.target_ssid_len = len;
    });
    let mut threshold = Vec::with_capacity(8);
    pb_write_u32(&mut threshold, 1, 0); // rssi = 0
    pb_write_u32(&mut threshold, 2, 0); // authmode = WIFI_AUTH_OPEN (0)

    let mut pmf_cfg = Vec::with_capacity(6);
    pb_write_u32(&mut pmf_cfg, 1, 1); // capable = true
    pb_write_u32(&mut pmf_cfg, 2, 0); // required = false

    let mut sta_cfg = Vec::with_capacity(64);
    pb_write_bytes(&mut sta_cfg, 1, ssid.as_bytes());
    pb_write_bytes(&mut sta_cfg, 2, password.as_bytes());
    pb_write_u32(&mut sta_cfg, 3, 0); // scan_method = FAST_SCAN
    pb_write_u32(&mut sta_cfg, 4, 0); // bssid_set = false
    pb_write_bytes(&mut sta_cfg, 9, &threshold);
    pb_write_bytes(&mut sta_cfg, 10, &pmf_cfg);

    let mut cfg = Vec::with_capacity(sta_cfg.len() + 4);
    pb_write_bytes(&mut cfg, 2, &sta_cfg); // WifiConfig.sta

    let mut req = Vec::with_capacity(cfg.len() + 6);
    pb_write_u32(&mut req, 1, 0); // WIFI_IF_STA = 0
    pb_write_bytes(&mut req, 2, &cfg);

    if let Err(reason) = rpc_call(
        RPC_REQ_WIFI_SET_CONFIG,
        Some((RPC_REQ_WIFI_SET_CONFIG, &req)),
        2000,
    ) {
        crate::kprintln!("wifi: set_config failed ({})", reason);
        STATE.with(|s| s.connect_status = ConnectStatus::Failed);
        return Err(reason);
    }
    crate::kprintln!("wifi: set_config ok, sending connect...");
    let _ = set_max_tx_power(48);
    if let Err(reason) = rpc_call(RPC_REQ_WIFI_CONNECT, None, 3000) {
        crate::kprintln!("wifi: connect rpc failed ({})", reason);
        STATE.with(|s| s.connect_status = ConnectStatus::Failed);
        return Err(reason);
    }
    STATE.with(|s| {
        // The RPC only acknowledges the request; association completes later.
        s.connect_status = ConnectStatus::Connecting;
        s.connection_info = None;
    });
    crate::kernel::config::set_wifi_credentials(ssid, password);
    Ok(())
}

/// Disconnect from the current Wi-Fi AP.
pub fn disconnect() -> Result<(), &'static str> {
    STATE.with(|s| s.connect_status = ConnectStatus::Disconnecting);
    if let Err(reason) = rpc_call(RPC_REQ_WIFI_DISCONNECT, None, 1500) {
        STATE.with(|s| s.connect_status = ConnectStatus::Failed);
        return Err(reason);
    }
    STATE.with(|s| {
        s.connect_status = ConnectStatus::Idle;
        s.connection_info = None;
        s.target_ssid = [0; 32];
        s.target_ssid_len = 0;
    });
    Ok(())
}

/// Request a blocking C6 scan from GUI/shell code. The result is cached in
/// `aps()` and can be rendered by the normal Wi-Fi app.
pub fn request_scan() -> bool {
    if !c6_link::is_ready() {
        return false;
    }
    if start_sta().is_err() {
        return false;
    }
    match scan(MAX_APS as u32) {
        Ok(_) => true,
        Err(_) => false,
    }
}

pub fn request_connect(ssid: &str, password: &str) -> bool {
    connect(ssid, password).is_ok()
}

pub fn request_disconnect() -> bool {
    disconnect().is_ok()
}
