//! Wi-Fi driver over ESP32-C6 ESP-Hosted-MCU RPC (`IF_SERIAL`).

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::drivers::c6_link;

const ENDPOINT_RPC_REQ: &[u8] = b"RPCRsp";

// ESP-Hosted-MCU Rpc_MsgType
const MSG_TYPE_REQ: u32 = 1;
const MSG_TYPE_RESP: u32 = 2;

// ESP-Hosted-MCU RpcId (standard esp-hosted-mcu enum values)
const RPC_REQ_GET_MAC: u32 = 257;
const RPC_REQ_WIFI_SET_MODE: u32 = 260;
const RPC_REQ_WIFI_INIT: u32 = 264;
const RPC_REQ_WIFI_START: u32 = 266;
const RPC_REQ_WIFI_CONNECT: u32 = 268;
const RPC_REQ_WIFI_DISCONNECT: u32 = 269;
const RPC_REQ_WIFI_SCAN_START: u32 = 271;
const RPC_REQ_WIFI_SCAN_GET_AP_RECORDS: u32 = 275;
const RPC_REQ_WIFI_SET_CONFIG: u32 = 277;
const RPC_REQ_GET_FW_VERSION: u32 = 327;

static RPC_UID: AtomicU32 = AtomicU32::new(1);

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

    let rx = c6_link::wait_frame(c6_link::IF_SERIAL, timeout_ms)?;
    let resp_proto = unwrap_serial_tlv(&rx.payload).ok_or("malformed RPC TLV response")?;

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
    if resp_type != MSG_TYPE_RESP {
        return Err("unexpected RPC message type");
    }
    Ok((resp_msg_id, resp_body))
}

/// Query ESP-Hosted-MCU coprocessor firmware version.
pub fn get_fw_version() -> Result<FwVersion, &'static str> {
    let (_id, body) = rpc_call(RPC_REQ_GET_FW_VERSION, None, 1000)?;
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
    pb_write_u32(&mut req, 1, 1); // mode = WIFI_MODE_STA (1)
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
                if mac_bytes.len() == 6 {
                    let mut mac = [0u8; 6];
                    mac.copy_from_slice(mac_bytes);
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
    let _ = rpc_call(RPC_REQ_WIFI_INIT, None, 1500)?;
    let mut mode_req = Vec::new();
    pb_write_u32(&mut mode_req, 1, 1); // WIFI_MODE_STA = 1
    let _ = rpc_call(RPC_REQ_WIFI_SET_MODE, Some((RPC_REQ_WIFI_SET_MODE, &mode_req)), 1500)?;
    let _ = rpc_call(RPC_REQ_WIFI_START, None, 2000)?;
    Ok(())
}

/// Trigger a blocking Wi-Fi scan and fetch up to `max_aps` AP records.
pub fn scan(max_aps: u32) -> Result<Vec<ApRecord>, &'static str> {
    let mut scan_req = Vec::new();
    pb_write_u32(&mut scan_req, 2, 1); // block = true
    let _ = rpc_call(
        RPC_REQ_WIFI_SCAN_START,
        Some((RPC_REQ_WIFI_SCAN_START, &scan_req)),
        5000,
    )?;

    let mut rec_req = Vec::new();
    pb_write_u32(&mut rec_req, 1, max_aps.clamp(1, 20));
    let (_id, body) = rpc_call(
        RPC_REQ_WIFI_SCAN_GET_AP_RECORDS,
        Some((RPC_REQ_WIFI_SCAN_GET_AP_RECORDS, &rec_req)),
        2000,
    )?;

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
    let mut sta_cfg = Vec::new();
    pb_write_bytes(&mut sta_cfg, 1, ssid.as_bytes());
    pb_write_bytes(&mut sta_cfg, 2, password.as_bytes());

    let mut cfg = Vec::new();
    pb_write_bytes(&mut cfg, 2, &sta_cfg); // WifiConfig.sta

    let mut req = Vec::new();
    pb_write_u32(&mut req, 1, 0); // WIFI_IF_STA = 0
    pb_write_bytes(&mut req, 2, &cfg);

    let _ = rpc_call(
        RPC_REQ_WIFI_SET_CONFIG,
        Some((RPC_REQ_WIFI_SET_CONFIG, &req)),
        2000,
    )?;
    let _ = rpc_call(RPC_REQ_WIFI_CONNECT, None, 3000)?;
    Ok(())
}

/// Disconnect from the current Wi-Fi AP.
pub fn disconnect() -> Result<(), &'static str> {
    let _ = rpc_call(RPC_REQ_WIFI_DISCONNECT, None, 1500)?;
    Ok(())
}
