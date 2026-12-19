//! ESP32-S3 on-chip BLE HCI driver using `esp-radio` (`BleConnector`).

use esp_hal::peripherals::BT;
use esp_radio::ble::Config;
use esp_radio::ble::controller::BleConnector;

use crate::kernel::executor;
use crate::kernel::sync::Mutex;
use crate::kernel::time;

pub const MAX_BLE_DEVICES: usize = 48;
pub const MAX_GATT_SERVICES: usize = 16;
pub const MAX_GATT_CHARACTERISTICS: usize = 64;
pub const MAX_GATT_DESCRIPTORS: usize = 64;

const HCI_PKT_CMD: u8 = 0x01;
const HCI_PKT_EVT: u8 = 0x04;
const HCI_PKT_ACL: u8 = 0x02;
const L2CAP_CID_ATT: u16 = 0x0004;

const EVT_CMD_COMPLETE: u8 = 0x0E;
const EVT_CMD_STATUS: u8 = 0x0F;
const EVT_DISCONN_COMPLETE: u8 = 0x05;
const EVT_LE_META: u8 = 0x3E;
const SUBEVT_LE_ADV_REPORT: u8 = 0x02;
const SUBEVT_LE_CONN_COMPLETE: u8 = 0x01;
const SUBEVT_LE_ENH_CONN_COMPLETE: u8 = 0x0A;
const SUBEVT_LE_EXT_ADV_REPORT: u8 = 0x0D;

const OPCODE_RESET: u16 = 0x0C03;
const OPCODE_SET_EVENT_MASK: u16 = 0x0C01;
const OPCODE_READ_BD_ADDR: u16 = 0x1009;
const OPCODE_LE_SET_EVENT_MASK: u16 = 0x2001;
const OPCODE_LE_SET_ADV_PARAMS: u16 = 0x2006;
const OPCODE_LE_SET_ADV_DATA: u16 = 0x2008;
const OPCODE_LE_SET_ADV_ENABLE: u16 = 0x200A;
const OPCODE_LE_SET_SCAN_PARAMS: u16 = 0x200B;
const OPCODE_LE_SET_SCAN_ENABLE: u16 = 0x200C;
const OPCODE_LE_CREATE_CONN: u16 = 0x200D;
const OPCODE_LE_CREATE_CONN_CANCEL: u16 = 0x200E;
const OPCODE_DISCONNECT: u16 = 0x0406;

const ATT_ERROR_RSP: u8 = 0x01;
const ATT_FIND_INFO_REQ: u8 = 0x04;
const ATT_FIND_INFO_RSP: u8 = 0x05;
const ATT_READ_BY_TYPE_REQ: u8 = 0x08;
const ATT_READ_BY_TYPE_RSP: u8 = 0x09;
const ATT_READ_REQ: u8 = 0x0A;
const ATT_READ_RSP: u8 = 0x0B;
const ATT_READ_BY_GROUP_REQ: u8 = 0x10;
const ATT_READ_BY_GROUP_RSP: u8 = 0x11;
const ATT_WRITE_REQ: u8 = 0x12;
const ATT_WRITE_RSP: u8 = 0x13;
const ATT_HANDLE_VALUE_NTF: u8 = 0x1B;

const HID_SERVICE_UUID: u16 = 0x1812;
const GAP_SERVICE_UUID: u16 = 0x1800;
const GAP_DEVICE_NAME_UUID: u16 = 0x2A00;
const HID_REPORT_UUID: u16 = 0x2A4D;
const HID_BOOT_KEYBOARD_INPUT_UUID: u16 = 0x2A22;
const HID_PROTOCOL_MODE_UUID: u16 = 0x2A4E;
const HID_CCCD_UUID: u16 = 0x2902;
const HID_REPORT_REFERENCE_UUID: u16 = 0x2908;

#[derive(Clone, Copy)]
struct HidCharacteristic {
    declaration: u16,
    value_handle: u16,
    properties: u8,
    uuid: BleGattUuid,
}

impl HidCharacteristic {
    const EMPTY: Self = Self {
        declaration: 0,
        value_handle: 0,
        properties: 0,
        uuid: BleGattUuid::EMPTY,
    };
}

struct HidKeyboardClient {
    input_handle: u16,
    report_id: Option<u8>,
    previous_keys: [u8; 6],
    caps_lock: bool,
    ready: bool,
}

impl HidKeyboardClient {
    const fn new() -> Self {
        Self {
            input_handle: 0,
            report_id: None,
            previous_keys: [0; 6],
            caps_lock: false,
            ready: false,
        }
    }

    fn reset(&mut self) {
        *self = Self::new();
    }

    fn process_acl(&mut self, packet: &[u8], connection_handle: u16) {
        if !self.ready {
            return;
        }
        let Some(pdu) = att_payload(packet, connection_handle) else {
            return;
        };
        if pdu.len() < 3 || pdu[0] != ATT_HANDLE_VALUE_NTF {
            return;
        }
        let input_handle = u16::from_le_bytes([pdu[1], pdu[2]]);
        if input_handle == self.input_handle {
            self.process_report(&pdu[3..]);
        }
    }

    fn process_report(&mut self, report: &[u8]) {
        let report = if let Some(report_id) = self.report_id.filter(|id| *id != 0) {
            if report.first() != Some(&report_id) {
                return;
            }
            &report[1..]
        } else {
            report
        };
        if report.len() < 8 {
            return;
        }

        let modifiers = report[0];
        let shifted = modifiers & 0x22 != 0;
        let mut keys = [0u8; 6];
        keys.copy_from_slice(&report[2..8]);
        if keys.contains(&0x01) {
            return;
        }

        for key in keys {
            if key == 0 || self.previous_keys.contains(&key) {
                continue;
            }
            if key == 0x39 {
                self.caps_lock = !self.caps_lock;
            } else {
                route_hid_key(key, shifted, self.caps_lock);
            }
        }
        self.previous_keys = keys;
    }
}

#[derive(Clone, Copy)]
pub struct BleDeviceEntry {
    pub addr: [u8; 6],
    pub addr_type: u8,
    pub rssi: i8,
    pub name: [u8; 24],
    pub name_len: u8,
    pub has_real_name: bool,
    pub has_complete_name: bool,
    pub manufacturer_id: Option<u16>,
}

impl BleDeviceEntry {
    pub const fn empty() -> Self {
        Self {
            addr: [0; 6],
            addr_type: 0,
            rssi: 0,
            name: [0; 24],
            name_len: 0,
            has_real_name: false,
            has_complete_name: false,
            manufacturer_id: None,
        }
    }

    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("")
    }
}

#[derive(Clone, Copy)]
pub struct BleGattUuid {
    pub bytes: [u8; 16],
    pub len: u8,
}

impl BleGattUuid {
    pub const EMPTY: Self = Self {
        bytes: [0; 16],
        len: 0,
    };

    fn from_att(bytes: &[u8]) -> Self {
        if bytes.len() == 2 || bytes.len() == 16 {
            let mut uuid = [0; 16];
            uuid[..bytes.len()].copy_from_slice(bytes);
            Self {
                bytes: uuid,
                len: bytes.len() as u8,
            }
        } else {
            Self::EMPTY
        }
    }

    pub fn short(self) -> Option<u16> {
        (self.len == 2).then(|| u16::from_le_bytes([self.bytes[0], self.bytes[1]]))
    }
}

#[derive(Clone, Copy)]
pub struct BleGattService {
    pub start_handle: u16,
    pub end_handle: u16,
    pub uuid: BleGattUuid,
}

impl BleGattService {
    const EMPTY: Self = Self {
        start_handle: 0,
        end_handle: 0,
        uuid: BleGattUuid::EMPTY,
    };
}

#[derive(Clone, Copy)]
pub struct BleGattCharacteristic {
    pub service_index: u8,
    pub declaration_handle: u16,
    pub value_handle: u16,
    pub properties: u8,
    pub uuid: BleGattUuid,
}

impl BleGattCharacteristic {
    const EMPTY: Self = Self {
        service_index: 0,
        declaration_handle: 0,
        value_handle: 0,
        properties: 0,
        uuid: BleGattUuid::EMPTY,
    };
}

#[derive(Clone, Copy)]
pub struct BleGattDescriptor {
    pub characteristic_index: u8,
    pub handle: u16,
    pub uuid: BleGattUuid,
}

impl BleGattDescriptor {
    const EMPTY: Self = Self {
        characteristic_index: 0,
        handle: 0,
        uuid: BleGattUuid::EMPTY,
    };
}

#[derive(Clone, Copy)]
pub struct BleGattSnapshot {
    pub addr: [u8; 6],
    pub complete: bool,
    pub truncated: bool,
    pub service_count: u8,
    pub characteristic_count: u8,
    pub descriptor_count: u8,
    pub services: [BleGattService; MAX_GATT_SERVICES],
    pub characteristics: [BleGattCharacteristic; MAX_GATT_CHARACTERISTICS],
    pub descriptors: [BleGattDescriptor; MAX_GATT_DESCRIPTORS],
}

impl BleGattSnapshot {
    pub const fn empty(addr: [u8; 6]) -> Self {
        Self {
            addr,
            complete: false,
            truncated: false,
            service_count: 0,
            characteristic_count: 0,
            descriptor_count: 0,
            services: [BleGattService::EMPTY; MAX_GATT_SERVICES],
            characteristics: [BleGattCharacteristic::EMPTY; MAX_GATT_CHARACTERISTICS],
            descriptors: [BleGattDescriptor::EMPTY; MAX_GATT_DESCRIPTORS],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BleConnectionState {
    Disconnected,
    Connecting { addr: [u8; 6] },
    Connected { addr: [u8; 6], handle: u16 },
    Disconnecting { addr: [u8; 6], handle: u16 },
    Failed { addr: [u8; 6], status: u8 },
}

struct BleState {
    ready: bool,
    enabled: bool,
    discoverable: bool,
    adv_dirty: bool,
    scanning: bool,
    scan_requested: bool,
    connect_requested: Option<([u8; 6], u8)>,
    disconnect_requested: Option<u16>,
    connection: BleConnectionState,
    gatt: BleGattSnapshot,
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
            connect_requested: None,
            disconnect_requested: None,
            connection: BleConnectionState::Disconnected,
            gatt: BleGattSnapshot::empty([0; 6]),
            bd_addr: [0; 6],
            devices: [BleDeviceEntry::empty(); MAX_BLE_DEVICES],
            device_count: 0,
        }
    }
}

static STATE: Mutex<BleState> = Mutex::new(BleState::new());

/// Initialise the ESP32-S3 BLE controller (requires `esp_rtos` already started).
pub fn init(bt: BT<'static>) -> Result<(), &'static str> {
    let connector =
        BleConnector::new(bt, Config::default()).map_err(|_| "esp-radio BLE init failed")?;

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
            s.connect_requested = None;
            if let BleConnectionState::Connecting { .. } = s.connection {
                s.connection = BleConnectionState::Disconnected;
            }
            if let BleConnectionState::Connected { handle, addr } = s.connection {
                s.disconnect_requested = Some(handle);
                s.connection = BleConnectionState::Disconnecting { addr, handle };
            }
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

pub fn gatt_snapshot() -> BleGattSnapshot {
    STATE.with(|s| s.gatt)
}

pub fn manufacturer_name(company_id: u16) -> Option<&'static str> {
    core::str::from_utf8(vendor_name(company_id)?).ok()
}

pub fn connection_state() -> BleConnectionState {
    STATE.with(|s| s.connection)
}

pub fn request_connect(addr: [u8; 6]) -> bool {
    STATE.with(|s| {
        if !s.ready || !s.enabled || s.scanning {
            return false;
        }
        if matches!(
            s.connection,
            BleConnectionState::Connecting { .. }
                | BleConnectionState::Connected { .. }
                | BleConnectionState::Disconnecting { .. }
        ) {
            return false;
        }
        let Some(device) = s.devices[..s.device_count]
            .iter()
            .find(|device| device.addr == addr)
        else {
            return false;
        };
        s.connect_requested = Some((device.addr, device.addr_type));
        s.connection = BleConnectionState::Connecting { addr };
        s.gatt = BleGattSnapshot::empty(addr);
        true
    })
}

pub fn request_disconnect() -> bool {
    let changed = STATE.with(|s| match s.connection {
        BleConnectionState::Connected { addr, handle } => {
            s.disconnect_requested = Some(handle);
            s.connection = BleConnectionState::Disconnecting { addr, handle };
            true
        }
        BleConnectionState::Connecting { .. } | BleConnectionState::Failed { .. } => {
            s.connect_requested = None;
            s.connection = BleConnectionState::Disconnected;
            true
        }
        BleConnectionState::Disconnected | BleConnectionState::Disconnecting { .. } => false,
    });
    if changed {
        #[cfg(feature = "has-display")]
        crate::gui::mark_dirty();
    }
    changed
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
            process_async_event(&out_buf[..len]);
            if len >= 7 && out_buf[0] == HCI_PKT_EVT && out_buf[1] == EVT_CMD_COMPLETE {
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

async fn send_hci_cmd_status(
    connector: &mut BleConnector<'_>,
    opcode: u16,
    params: &[u8],
    out_buf: &mut [u8],
) -> Result<(), u8> {
    let mut pkt = [0u8; 64];
    if params.len() + 4 > pkt.len() {
        return Err(0xFF);
    }
    let op = opcode.to_le_bytes();
    pkt[0] = HCI_PKT_CMD;
    pkt[1] = op[0];
    pkt[2] = op[1];
    pkt[3] = params.len() as u8;
    pkt[4..4 + params.len()].copy_from_slice(params);
    connector
        .write(&pkt[..4 + params.len()])
        .map_err(|_| 0xFF)?;

    for _ in 0..100 {
        while let len @ 1.. = connector.next(out_buf).unwrap_or(0) {
            process_async_event(&out_buf[..len]);
            if let Some(status) = command_status(&out_buf[..len], opcode) {
                return status;
            }
        }
        time::sleep_ms(10).await;
    }
    Err(0xFF)
}

async fn connect_device(
    connector: &mut BleConnector<'_>,
    addr: [u8; 6],
    addr_type: u8,
    out_buf: &mut [u8],
) {
    if !is_connecting(addr) {
        return;
    }

    let mut params = [0u8; 25];
    params[0..2].copy_from_slice(&0x0060u16.to_le_bytes());
    params[2..4].copy_from_slice(&0x0030u16.to_le_bytes());
    params[4] = 0;
    params[5] = addr_type & 1;
    for i in 0..6 {
        params[6 + i] = addr[5 - i];
    }
    params[12] = 0;
    params[13..15].copy_from_slice(&0x0018u16.to_le_bytes());
    params[15..17].copy_from_slice(&0x0028u16.to_le_bytes());
    params[17..19].copy_from_slice(&0u16.to_le_bytes());
    params[19..21].copy_from_slice(&0x01F4u16.to_le_bytes());
    params[21..23].copy_from_slice(&0u16.to_le_bytes());
    params[23..25].copy_from_slice(&0u16.to_le_bytes());

    if let Err(status) =
        send_hci_cmd_status(connector, OPCODE_LE_CREATE_CONN, &params, out_buf).await
    {
        if is_connecting(addr) {
            set_connection_state(BleConnectionState::Failed { addr, status });
        }
        crate::kprintln!("ble: connection rejected (status {:#04x})", status);
        return;
    }

    for _ in 0..1000 {
        if !is_connecting(addr) {
            let _ = send_hci_cmd(connector, OPCODE_LE_CREATE_CONN_CANCEL, &[], out_buf).await;
            return;
        }
        while let len @ 1.. = connector.next(out_buf).unwrap_or(0) {
            if len >= 4 && out_buf[0] == HCI_PKT_EVT && out_buf[1] == EVT_LE_META {
                if matches!(
                    out_buf[3],
                    SUBEVT_LE_CONN_COMPLETE | SUBEVT_LE_ENH_CONN_COMPLETE
                ) && len >= 7
                {
                    if out_buf[4] == 0 {
                        let handle = u16::from_le_bytes([out_buf[5], out_buf[6]]);
                        if !set_connection_if_connecting(
                            addr,
                            BleConnectionState::Connected { addr, handle },
                        ) {
                            let handle_bytes = handle.to_le_bytes();
                            let params = [handle_bytes[0], handle_bytes[1], 0x13];
                            let _ =
                                send_hci_cmd_status(connector, OPCODE_DISCONNECT, &params, out_buf)
                                    .await;
                        }
                    } else {
                        let _ = set_connection_if_connecting(
                            addr,
                            BleConnectionState::Failed {
                                addr,
                                status: out_buf[4],
                            },
                        );
                    }
                    return;
                }
            }
            process_async_event(&out_buf[..len]);
        }
        time::sleep_ms(10).await;
    }

    let _ = send_hci_cmd(connector, OPCODE_LE_CREATE_CONN_CANCEL, &[], out_buf).await;
    let _ = set_connection_if_connecting(addr, BleConnectionState::Failed { addr, status: 0xFF });
}

async fn disconnect_device(connector: &mut BleConnector<'_>, handle: u16, out_buf: &mut [u8]) {
    let addr = STATE.with(|s| match s.connection {
        BleConnectionState::Disconnecting {
            addr,
            handle: current,
        } if current == handle => Some(addr),
        _ => None,
    });
    let Some(addr) = addr else {
        return;
    };

    let handle_bytes = handle.to_le_bytes();
    let params = [handle_bytes[0], handle_bytes[1], 0x13];
    if let Err(status) = send_hci_cmd_status(connector, OPCODE_DISCONNECT, &params, out_buf).await {
        set_connection_state(BleConnectionState::Connected { addr, handle });
        crate::kprintln!("ble: disconnect rejected (status {:#04x})", status);
    }
}

fn set_connection_state(connection: BleConnectionState) {
    STATE.with(|s| s.connection = connection);
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

fn command_status(event: &[u8], opcode: u16) -> Option<Result<(), u8>> {
    if event.len() < 7 || event[0] != HCI_PKT_EVT || event[1] != EVT_CMD_STATUS {
        return None;
    }

    let event_opcode = u16::from_le_bytes([event[5], event[6]]);
    if event_opcode != opcode {
        return None;
    }

    Some(if event[3] == 0 { Ok(()) } else { Err(event[3]) })
}

fn is_connecting(addr: [u8; 6]) -> bool {
    STATE.with(|s| matches!(s.connection, BleConnectionState::Connecting { addr: current } if current == addr))
}

#[cfg(test)]
mod tests {
    use super::{
        BleDeviceEntry, MAX_BLE_DEVICES, att_payload, command_status, extract_adv_label,
        extract_manufacturer_id, hid_key_ascii, upsert_device,
    };

    #[test]
    fn command_status_uses_status_not_command_credit_count() {
        let success = [0x04, 0x0F, 0x04, 0x00, 0x01, 0x0D, 0x20];
        let failure = [0x04, 0x0F, 0x04, 0x3C, 0x01, 0x0D, 0x20];

        assert_eq!(command_status(&success, 0x200D), Some(Ok(())));
        assert_eq!(command_status(&failure, 0x200D), Some(Err(0x3C)));
    }

    #[test]
    fn hid_keyboard_mapping_respects_shift_and_caps_lock() {
        assert_eq!(hid_key_ascii(0x04, false, false), Some(b'a'));
        assert_eq!(hid_key_ascii(0x04, true, false), Some(b'A'));
        assert_eq!(hid_key_ascii(0x04, false, true), Some(b'A'));
        assert_eq!(hid_key_ascii(0x04, true, true), Some(b'a'));
        assert_eq!(hid_key_ascii(0x1E, true, false), Some(b'!'));
        assert_eq!(hid_key_ascii(0x38, true, false), Some(b'?'));
        assert_eq!(hid_key_ascii(0x2C, false, false), Some(b' '));
        assert_eq!(hid_key_ascii(0x00, false, false), None);
    }

    #[test]
    fn att_payload_checks_hci_acl_handle_and_l2cap_cid() {
        let packet = [
            0x02, 0x34, 0x12, 0x07, 0x00, 0x03, 0x00, 0x04, 0x00, 0x1B, 0x34, 0x12,
        ];
        assert_eq!(att_payload(&packet, 0x0234), Some(&packet[9..]));
        assert_eq!(att_payload(&packet, 0x0001), None);
    }

    #[test]
    fn complete_advertised_name_wins_over_short_name() {
        let advertisement = [4, 0x08, b'K', b'B', b'D', 5, 0x09, b'K', b'e', b'y', b's'];
        let (name, len, real, complete) = extract_adv_label(&advertisement, [0; 6]);
        assert_eq!(&name[..len as usize], b"Keys");
        assert!(real);
        assert!(complete);
    }

    #[test]
    fn manufacturer_data_reads_company_identifier_little_endian() {
        assert_eq!(
            extract_manufacturer_id(&[4, 0xFF, 0x4C, 0x00, 0x01]),
            Some(0x004C)
        );
    }

    #[test]
    fn scan_response_name_merges_with_advertisement_and_keeps_complete_name() {
        let addr = [1, 2, 3, 4, 5, 6];
        let mut devices = [BleDeviceEntry::empty(); MAX_BLE_DEVICES];
        let mut count = 0;
        upsert_device(
            addr,
            1,
            -70,
            &[4, 0x08, b'K', b'B', b'D'],
            &mut devices,
            &mut count,
        );
        upsert_device(
            addr,
            3,
            -55,
            &[5, 0x09, b'K', b'e', b'y', b's'],
            &mut devices,
            &mut count,
        );
        upsert_device(
            addr,
            1,
            -60,
            &[3, 0x08, b'K', b'B'],
            &mut devices,
            &mut count,
        );

        assert_eq!(count, 1);
        assert_eq!(devices[0].name_str(), "Keys");
        assert!(devices[0].has_complete_name);
    }
}

fn set_connection_if_connecting(addr: [u8; 6], connection: BleConnectionState) -> bool {
    let updated = STATE.with(|s| {
        if matches!(s.connection, BleConnectionState::Connecting { addr: current } if current == addr) {
            s.connection = connection;
            true
        } else {
            false
        }
    });
    if updated {
        #[cfg(feature = "has-display")]
        crate::gui::mark_dirty();
    }
    updated
}

fn route_hid_key(usage: u8, shifted: bool, caps_lock: bool) {
    #[cfg(feature = "has-display")]
    {
        use crate::gui::components::KeyboardEvent;

        let event = match usage {
            0x28 | 0x58 => Some(KeyboardEvent::Submit),
            0x2A | 0x4C => Some(KeyboardEvent::Backspace),
            0x29 => {
                crate::gui::cancel_external_input();
                None
            }
            _ => hid_key_ascii(usage, shifted, caps_lock).map(KeyboardEvent::Char),
        };
        if let Some(event) = event {
            crate::gui::handle_external_key(event);
        }
    }

    #[cfg(not(feature = "has-display"))]
    let _ = (usage, shifted, caps_lock);
}

fn hid_key_ascii(usage: u8, shifted: bool, caps_lock: bool) -> Option<u8> {
    let letter = match usage {
        0x04..=0x1D => Some(b'a' + (usage - 0x04)),
        _ => None,
    };
    if let Some(letter) = letter {
        return Some(if shifted ^ caps_lock {
            letter.to_ascii_uppercase()
        } else {
            letter
        });
    }

    let plain = match usage {
        0x1E..=0x26 => b'1' + (usage - 0x1E),
        0x27 => b'0',
        0x2C => b' ',
        0x2D => b'-',
        0x2E => b'=',
        0x2F => b'[',
        0x30 => b']',
        0x31 => b'\\',
        0x33 => b';',
        0x34 => b'\'',
        0x35 => b'`',
        0x36 => b',',
        0x37 => b'.',
        0x38 => b'/',
        _ => return None,
    };
    if !shifted {
        return Some(plain);
    }
    Some(match usage {
        0x1E..=0x26 => b'!' + (usage - 0x1E),
        0x27 => b')',
        0x2D => b'_',
        0x2E => b'+',
        0x2F => b'{',
        0x30 => b'}',
        0x31 => b'|',
        0x33 => b':',
        0x34 => b'"',
        0x35 => b'~',
        0x36 => b'<',
        0x37 => b'>',
        0x38 => b'?',
        _ => plain,
    })
}

fn att_payload(packet: &[u8], connection_handle: u16) -> Option<&[u8]> {
    if packet.len() < 9 || packet[0] != HCI_PKT_ACL {
        return None;
    }
    let packet_handle = u16::from_le_bytes([packet[1], packet[2]]) & 0x0FFF;
    if packet_handle != connection_handle {
        return None;
    }
    let acl_len = u16::from_le_bytes([packet[3], packet[4]]) as usize;
    let l2cap_len = u16::from_le_bytes([packet[5], packet[6]]) as usize;
    let cid = u16::from_le_bytes([packet[7], packet[8]]);
    if cid != L2CAP_CID_ATT
        || acl_len < 4
        || l2cap_len > acl_len - 4
        || packet.len() < 9 + l2cap_len
    {
        return None;
    }
    Some(&packet[9..9 + l2cap_len])
}

fn send_att_acl(
    connector: &mut BleConnector<'_>,
    connection_handle: u16,
    pdu: &[u8],
) -> Result<(), ()> {
    let data_len = pdu.len() + 4;
    if data_len + 5 > 64 {
        return Err(());
    }
    let mut packet = [0u8; 64];
    let handle_flags = (connection_handle & 0x0FFF) | 0x2000;
    packet[0] = HCI_PKT_ACL;
    packet[1..3].copy_from_slice(&handle_flags.to_le_bytes());
    packet[3..5].copy_from_slice(&(data_len as u16).to_le_bytes());
    packet[5..7].copy_from_slice(&(pdu.len() as u16).to_le_bytes());
    packet[7..9].copy_from_slice(&L2CAP_CID_ATT.to_le_bytes());
    packet[9..9 + pdu.len()].copy_from_slice(pdu);
    connector
        .write(&packet[..9 + pdu.len()])
        .map(|_| ())
        .map_err(|_| ())
}

async fn send_att_request(
    connector: &mut BleConnector<'_>,
    connection_handle: u16,
    request: &[u8],
    expected_response: u8,
    keyboard: &mut HidKeyboardClient,
    out_buf: &mut [u8],
) -> Result<usize, ()> {
    send_att_acl(connector, connection_handle, request)?;
    for _ in 0..100 {
        while let len @ 1.. = connector.next(out_buf).unwrap_or(0) {
            process_async_event(&out_buf[..len]);
            if let Some(pdu) = att_payload(&out_buf[..len], connection_handle) {
                if pdu.first() == Some(&expected_response) || pdu.first() == Some(&ATT_ERROR_RSP) {
                    return Ok(len);
                }
                if pdu.first() == Some(&ATT_HANDLE_VALUE_NTF) {
                    keyboard.process_acl(&out_buf[..len], connection_handle);
                }
            }
            if !matches!(
                connection_state(),
                BleConnectionState::Connected { handle, .. } if handle == connection_handle
            ) {
                return Err(());
            }
        }
        time::sleep_ms(10).await;
    }
    Err(())
}

async fn find_primary_service(
    connector: &mut BleConnector<'_>,
    connection_handle: u16,
    service_uuid: u16,
    keyboard: &mut HidKeyboardClient,
    out_buf: &mut [u8],
) -> Option<(u16, u16)> {
    let mut start = 1u16;
    for _ in 0..16 {
        let mut request = [ATT_READ_BY_GROUP_REQ, 0, 0, 0xFF, 0xFF, 0x00, 0x28];
        request[1..3].copy_from_slice(&start.to_le_bytes());
        let len = send_att_request(
            connector,
            connection_handle,
            &request,
            ATT_READ_BY_GROUP_RSP,
            keyboard,
            out_buf,
        )
        .await
        .ok()?;
        let pdu = att_payload(&out_buf[..len], connection_handle)?;
        if pdu.len() < 2 || pdu[0] != ATT_READ_BY_GROUP_RSP {
            return None;
        }

        let entry_len = pdu[1] as usize;
        if entry_len < 6 {
            return None;
        }
        let mut cursor = 2;
        let mut last_end = None;
        while cursor + entry_len <= pdu.len() {
            let entry = &pdu[cursor..cursor + entry_len];
            let service_start = u16::from_le_bytes([entry[0], entry[1]]);
            let service_end = u16::from_le_bytes([entry[2], entry[3]]);
            last_end = Some(service_end);
            if entry_len == 6 && u16::from_le_bytes([entry[4], entry[5]]) == service_uuid {
                return Some((service_start, service_end));
            }
            cursor += entry_len;
        }
        let last_end = last_end?;
        if last_end == u16::MAX {
            return None;
        }
        start = last_end + 1;
    }
    None
}

async fn find_service_characteristics(
    connector: &mut BleConnector<'_>,
    connection_handle: u16,
    service_start: u16,
    service_end: u16,
    keyboard: &mut HidKeyboardClient,
    out_buf: &mut [u8],
) -> Option<([HidCharacteristic; 32], usize)> {
    let mut characteristics = [HidCharacteristic::EMPTY; 32];
    let mut count = 0usize;
    let mut start = service_start;
    for _ in 0..16 {
        let mut request = [ATT_READ_BY_TYPE_REQ, 0, 0, 0, 0, 0x03, 0x28];
        request[1..3].copy_from_slice(&start.to_le_bytes());
        request[3..5].copy_from_slice(&service_end.to_le_bytes());
        let len = match send_att_request(
            connector,
            connection_handle,
            &request,
            ATT_READ_BY_TYPE_RSP,
            keyboard,
            out_buf,
        )
        .await
        {
            Ok(len) => len,
            Err(()) => return None,
        };
        let Some(pdu) = att_payload(&out_buf[..len], connection_handle) else {
            return None;
        };
        if pdu.first() == Some(&ATT_ERROR_RSP) {
            return (count > 0).then_some((characteristics, count));
        }
        if pdu.len() < 2 || pdu[0] != ATT_READ_BY_TYPE_RSP {
            return None;
        }

        let entry_len = pdu[1] as usize;
        if entry_len < 5 {
            return None;
        }
        let mut cursor = 2;
        let mut last_declaration = None;
        while cursor + entry_len <= pdu.len() {
            let entry = &pdu[cursor..cursor + entry_len];
            let declaration = u16::from_le_bytes([entry[0], entry[1]]);
            let value_handle = u16::from_le_bytes([entry[3], entry[4]]);
            last_declaration = Some(declaration);
            if count == characteristics.len() {
                return Some((characteristics, count));
            }
            characteristics[count] = HidCharacteristic {
                declaration,
                value_handle,
                properties: entry[2],
                uuid: match entry_len {
                    7 => BleGattUuid::from_att(&entry[5..7]),
                    21 => BleGattUuid::from_att(&entry[5..21]),
                    _ => BleGattUuid::EMPTY,
                },
            };
            count += 1;
            cursor += entry_len;
        }
        let Some(last_declaration) = last_declaration else {
            return None;
        };
        if last_declaration >= service_end {
            break;
        }
        start = last_declaration + 1;
    }
    (count > 0).then_some((characteristics, count))
}

async fn append_gatt_descriptors(
    connector: &mut BleConnector<'_>,
    connection_handle: u16,
    characteristic_index: u8,
    start: u16,
    end: u16,
    keyboard: &mut HidKeyboardClient,
    snapshot: &mut BleGattSnapshot,
    out_buf: &mut [u8],
) -> bool {
    if start > end {
        return true;
    }

    let mut next = start;
    for _ in 0..8 {
        let mut request = [ATT_FIND_INFO_REQ, 0, 0, 0, 0];
        request[1..3].copy_from_slice(&next.to_le_bytes());
        request[3..5].copy_from_slice(&end.to_le_bytes());
        let Ok(len) = send_att_request(
            connector,
            connection_handle,
            &request,
            ATT_FIND_INFO_RSP,
            keyboard,
            out_buf,
        )
        .await
        else {
            return false;
        };
        let Some(pdu) = att_payload(&out_buf[..len], connection_handle) else {
            return false;
        };
        if pdu.first() == Some(&ATT_ERROR_RSP) {
            return pdu.len() >= 5 && pdu[4] == 0x0A;
        }
        if pdu.len() < 2 || pdu[0] != ATT_FIND_INFO_RSP {
            return false;
        }

        let (entry_len, uuid_len) = match pdu[1] {
            0x01 => (4usize, 2usize),
            0x02 => (18usize, 16usize),
            _ => return false,
        };
        let mut cursor = 2;
        let mut last_handle = None;
        while cursor + entry_len <= pdu.len() {
            let entry = &pdu[cursor..cursor + entry_len];
            let descriptor_handle = u16::from_le_bytes([entry[0], entry[1]]);
            last_handle = Some(descriptor_handle);
            if snapshot.descriptor_count as usize == MAX_GATT_DESCRIPTORS {
                snapshot.truncated = true;
                return true;
            }
            snapshot.descriptors[snapshot.descriptor_count as usize] = BleGattDescriptor {
                characteristic_index,
                handle: descriptor_handle,
                uuid: BleGattUuid::from_att(&entry[2..2 + uuid_len]),
            };
            snapshot.descriptor_count += 1;
            cursor += entry_len;
        }
        let Some(last_handle) = last_handle else {
            return false;
        };
        if last_handle >= end {
            return true;
        }
        next = last_handle + 1;
    }
    snapshot.truncated = true;
    true
}

async fn discover_gatt_database(
    connector: &mut BleConnector<'_>,
    addr: [u8; 6],
    connection_handle: u16,
    keyboard: &mut HidKeyboardClient,
    out_buf: &mut [u8],
) {
    let mut snapshot = BleGattSnapshot::empty(addr);
    let mut start = 1u16;
    let mut service_scan_complete = false;

    for _ in 0..64 {
        let mut request = [ATT_READ_BY_GROUP_REQ, 0, 0, 0xFF, 0xFF, 0x00, 0x28];
        request[1..3].copy_from_slice(&start.to_le_bytes());
        let Ok(len) = send_att_request(
            connector,
            connection_handle,
            &request,
            ATT_READ_BY_GROUP_RSP,
            keyboard,
            out_buf,
        )
        .await
        else {
            break;
        };
        let Some(pdu) = att_payload(&out_buf[..len], connection_handle) else {
            break;
        };
        if pdu.first() == Some(&ATT_ERROR_RSP) {
            service_scan_complete = pdu.len() >= 5 && pdu[4] == 0x0A;
            break;
        }
        if pdu.len() < 2 || pdu[0] != ATT_READ_BY_GROUP_RSP {
            break;
        }

        let entry_len = pdu[1] as usize;
        if entry_len != 6 && entry_len != 20 {
            break;
        }
        let uuid_len = if entry_len == 6 { 2 } else { 16 };
        let mut cursor = 2;
        let mut last_end = None;
        while cursor + entry_len <= pdu.len() {
            let entry = &pdu[cursor..cursor + entry_len];
            let service_start = u16::from_le_bytes([entry[0], entry[1]]);
            let service_end = u16::from_le_bytes([entry[2], entry[3]]);
            last_end = Some(service_end);
            if snapshot.service_count as usize == MAX_GATT_SERVICES {
                snapshot.truncated = true;
                break;
            }
            snapshot.services[snapshot.service_count as usize] = BleGattService {
                start_handle: service_start,
                end_handle: service_end,
                uuid: BleGattUuid::from_att(&entry[4..4 + uuid_len]),
            };
            snapshot.service_count += 1;
            cursor += entry_len;
        }
        let Some(last_end) = last_end else {
            break;
        };
        if snapshot.truncated || last_end == u16::MAX {
            service_scan_complete = last_end == u16::MAX;
            break;
        }
        start = last_end + 1;
    }
    snapshot.complete = service_scan_complete;

    for service_index in 0..snapshot.service_count as usize {
        let service = snapshot.services[service_index];
        let Some((characteristics, count)) = find_service_characteristics(
            connector,
            connection_handle,
            service.start_handle,
            service.end_handle,
            keyboard,
            out_buf,
        )
        .await
        else {
            continue;
        };
        if count == characteristics.len() {
            snapshot.truncated = true;
        }

        let first_global_index = snapshot.characteristic_count as usize;
        for characteristic in characteristics[..count].iter().copied() {
            if snapshot.characteristic_count as usize == MAX_GATT_CHARACTERISTICS {
                snapshot.truncated = true;
                break;
            }
            snapshot.characteristics[snapshot.characteristic_count as usize] =
                BleGattCharacteristic {
                    service_index: service_index as u8,
                    declaration_handle: characteristic.declaration,
                    value_handle: characteristic.value_handle,
                    properties: characteristic.properties,
                    uuid: characteristic.uuid,
                };
            snapshot.characteristic_count += 1;
        }

        let stored_count = snapshot.characteristic_count as usize - first_global_index;
        for local_index in 0..stored_count {
            let characteristic_index = first_global_index + local_index;
            let characteristic = snapshot.characteristics[characteristic_index];
            let next_declaration = characteristics[..count]
                .iter()
                .filter(|candidate| candidate.declaration > characteristic.declaration_handle)
                .map(|candidate| candidate.declaration)
                .min()
                .unwrap_or(service.end_handle.saturating_add(1));
            let descriptor_end = next_declaration.saturating_sub(1).min(service.end_handle);
            if !append_gatt_descriptors(
                connector,
                connection_handle,
                characteristic_index as u8,
                characteristic.value_handle.saturating_add(1),
                descriptor_end,
                keyboard,
                &mut snapshot,
                out_buf,
            )
            .await
            {
                snapshot.complete = false;
            }
        }
    }

    STATE.with(|state| state.gatt = snapshot);
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

async fn read_connected_device_name(
    connector: &mut BleConnector<'_>,
    addr: [u8; 6],
    connection_handle: u16,
    keyboard: &mut HidKeyboardClient,
    out_buf: &mut [u8],
) -> bool {
    let Some((service_start, service_end)) = find_primary_service(
        connector,
        connection_handle,
        GAP_SERVICE_UUID,
        keyboard,
        out_buf,
    )
    .await
    else {
        return false;
    };
    let Some((characteristics, count)) = find_service_characteristics(
        connector,
        connection_handle,
        service_start,
        service_end,
        keyboard,
        out_buf,
    )
    .await
    else {
        return false;
    };
    let Some(name_handle) = characteristics[..count]
        .iter()
        .find(|characteristic| {
            characteristic.uuid.short() == Some(GAP_DEVICE_NAME_UUID)
                && characteristic.properties & 0x02 != 0
        })
        .map(|characteristic| characteristic.value_handle)
    else {
        return false;
    };

    let mut request = [ATT_READ_REQ, 0, 0];
    request[1..3].copy_from_slice(&name_handle.to_le_bytes());
    let Ok(len) = send_att_request(
        connector,
        connection_handle,
        &request,
        ATT_READ_RSP,
        keyboard,
        out_buf,
    )
    .await
    else {
        return false;
    };
    let Some(pdu) = att_payload(&out_buf[..len], connection_handle) else {
        return false;
    };
    if pdu.len() < 2 || pdu[0] != ATT_READ_RSP {
        return false;
    }

    let (name, name_len) = copy_name(&pdu[1..]);
    if name_len == 0 {
        return false;
    }
    let updated = STATE.with(|state| {
        let updated = if let Some(device) = state.devices[..state.device_count]
            .iter_mut()
            .find(|device| device.addr == addr)
        {
            device.name = name;
            device.name_len = name_len;
            device.has_real_name = true;
            device.has_complete_name = true;
            true
        } else {
            false
        };
        if updated {
            rank_devices(&mut state.devices[..state.device_count]);
        }
        updated
    });
    if updated {
        #[cfg(feature = "has-display")]
        crate::gui::mark_dirty();
    }
    updated
}

async fn find_hid_descriptors(
    connector: &mut BleConnector<'_>,
    connection_handle: u16,
    start: u16,
    end: u16,
    keyboard: &mut HidKeyboardClient,
    out_buf: &mut [u8],
) -> (Option<u16>, Option<u16>) {
    let mut cccd = None;
    let mut report_reference = None;
    if start > end {
        return (cccd, report_reference);
    }

    let mut next = start;
    for _ in 0..8 {
        let mut request = [ATT_FIND_INFO_REQ, 0, 0, 0, 0];
        request[1..3].copy_from_slice(&next.to_le_bytes());
        let end_bytes = end.to_le_bytes();
        request[3..5].copy_from_slice(&end_bytes);
        let len = match send_att_request(
            connector,
            connection_handle,
            &request,
            ATT_FIND_INFO_RSP,
            keyboard,
            out_buf,
        )
        .await
        {
            Ok(len) => len,
            Err(()) => return (cccd, report_reference),
        };
        let Some(pdu) = att_payload(&out_buf[..len], connection_handle) else {
            return (cccd, report_reference);
        };
        if pdu.len() < 2 || pdu[0] != ATT_FIND_INFO_RSP {
            return (cccd, report_reference);
        }

        let (entry_len, uuid_width) = match pdu[1] {
            0x01 => (4usize, 2usize),
            0x02 => (18usize, 16usize),
            _ => return (cccd, report_reference),
        };
        let mut cursor = 2;
        let mut last_handle = None;
        while cursor + entry_len <= pdu.len() {
            let entry = &pdu[cursor..cursor + entry_len];
            let descriptor_handle = u16::from_le_bytes([entry[0], entry[1]]);
            last_handle = Some(descriptor_handle);
            if uuid_width == 2 {
                match u16::from_le_bytes([entry[2], entry[3]]) {
                    HID_CCCD_UUID => cccd = Some(descriptor_handle),
                    HID_REPORT_REFERENCE_UUID => report_reference = Some(descriptor_handle),
                    _ => {}
                }
            }
            cursor += entry_len;
        }
        if cccd.is_some() && report_reference.is_some() {
            break;
        }
        let Some(last_handle) = last_handle else {
            break;
        };
        if last_handle >= end {
            break;
        }
        next = last_handle + 1;
    }
    (cccd, report_reference)
}

async fn read_hid_report_reference(
    connector: &mut BleConnector<'_>,
    connection_handle: u16,
    descriptor_handle: u16,
    keyboard: &mut HidKeyboardClient,
    out_buf: &mut [u8],
) -> Option<(u8, u8)> {
    let mut request = [ATT_READ_REQ, 0, 0];
    request[1..3].copy_from_slice(&descriptor_handle.to_le_bytes());
    let len = send_att_request(
        connector,
        connection_handle,
        &request,
        ATT_READ_RSP,
        keyboard,
        out_buf,
    )
    .await
    .ok()?;
    let pdu = att_payload(&out_buf[..len], connection_handle)?;
    if pdu.len() >= 3 && pdu[0] == ATT_READ_RSP {
        Some((pdu[1], pdu[2]))
    } else {
        None
    }
}

async fn enable_hid_notifications(
    connector: &mut BleConnector<'_>,
    connection_handle: u16,
    input_handle: u16,
    cccd_handle: u16,
    report_id: Option<u8>,
    keyboard: &mut HidKeyboardClient,
    out_buf: &mut [u8],
) -> bool {
    keyboard.input_handle = input_handle;
    keyboard.report_id = report_id;
    keyboard.ready = true;

    let mut request = [ATT_WRITE_REQ, 0, 0, 0x01, 0x00];
    request[1..3].copy_from_slice(&cccd_handle.to_le_bytes());
    let result = send_att_request(
        connector,
        connection_handle,
        &request,
        ATT_WRITE_RSP,
        keyboard,
        out_buf,
    )
    .await;
    let enabled = result
        .ok()
        .and_then(|len| att_payload(&out_buf[..len], connection_handle))
        .map(|pdu| pdu.first() == Some(&ATT_WRITE_RSP))
        .unwrap_or(false);
    if !enabled {
        keyboard.reset();
    }
    enabled
}

async fn configure_hid_keyboard(
    connector: &mut BleConnector<'_>,
    connection_handle: u16,
    keyboard: &mut HidKeyboardClient,
    out_buf: &mut [u8],
) -> bool {
    let Some((service_start, service_end)) = find_primary_service(
        connector,
        connection_handle,
        HID_SERVICE_UUID,
        keyboard,
        out_buf,
    )
    .await
    else {
        return false;
    };
    let Some((characteristics, count)) = find_service_characteristics(
        connector,
        connection_handle,
        service_start,
        service_end,
        keyboard,
        out_buf,
    )
    .await
    else {
        return false;
    };

    if let Some(boot) = characteristics[..count]
        .iter()
        .find(|characteristic| {
            characteristic.uuid.short() == Some(HID_BOOT_KEYBOARD_INPUT_UUID)
                && characteristic.properties & 0x10 != 0
        })
        .copied()
    {
        if let Some(protocol) = characteristics[..count]
            .iter()
            .find(|characteristic| characteristic.uuid.short() == Some(HID_PROTOCOL_MODE_UUID))
            .copied()
        {
            if protocol.properties & 0x08 != 0 {
                let mut request = [ATT_WRITE_REQ, 0, 0, 0x00];
                request[1..3].copy_from_slice(&protocol.value_handle.to_le_bytes());
                let _ = send_att_request(
                    connector,
                    connection_handle,
                    &request,
                    ATT_WRITE_RSP,
                    keyboard,
                    out_buf,
                )
                .await;
            }
        }

        let next_declaration = characteristics[..count]
            .iter()
            .filter(|characteristic| characteristic.declaration > boot.declaration)
            .map(|characteristic| characteristic.declaration)
            .min()
            .unwrap_or(service_end.saturating_add(1));
        let descriptor_end = next_declaration.saturating_sub(1).min(service_end);
        let (cccd, _) = find_hid_descriptors(
            connector,
            connection_handle,
            boot.value_handle.saturating_add(1),
            descriptor_end,
            keyboard,
            out_buf,
        )
        .await;
        if let Some(cccd) = cccd {
            if enable_hid_notifications(
                connector,
                connection_handle,
                boot.value_handle,
                cccd,
                None,
                keyboard,
                out_buf,
            )
            .await
            {
                return true;
            }
        }
    }

    for report in characteristics[..count].iter().copied() {
        if report.uuid.short() != Some(HID_REPORT_UUID) || report.properties & 0x10 == 0 {
            continue;
        }
        let next_declaration = characteristics[..count]
            .iter()
            .filter(|characteristic| characteristic.declaration > report.declaration)
            .map(|characteristic| characteristic.declaration)
            .min()
            .unwrap_or(service_end.saturating_add(1));
        let descriptor_end = next_declaration.saturating_sub(1).min(service_end);
        let (cccd, report_reference) = find_hid_descriptors(
            connector,
            connection_handle,
            report.value_handle.saturating_add(1),
            descriptor_end,
            keyboard,
            out_buf,
        )
        .await;
        let (Some(cccd), Some(report_reference)) = (cccd, report_reference) else {
            continue;
        };
        let Some((report_id, report_type)) = read_hid_report_reference(
            connector,
            connection_handle,
            report_reference,
            keyboard,
            out_buf,
        )
        .await
        else {
            continue;
        };
        if report_type != 0x01 {
            continue;
        }
        if enable_hid_notifications(
            connector,
            connection_handle,
            report.value_handle,
            cccd,
            Some(report_id),
            keyboard,
            out_buf,
        )
        .await
        {
            return true;
        }
    }
    false
}

fn process_async_event(event: &[u8]) {
    if event.len() < 7 || event[0] != HCI_PKT_EVT || event[1] != EVT_DISCONN_COMPLETE {
        return;
    }
    if event[3] != 0 {
        return;
    }
    let handle = u16::from_le_bytes([event[4], event[5]]);
    STATE.with(|s| {
        let matches_handle = match s.connection {
            BleConnectionState::Connected {
                handle: current, ..
            }
            | BleConnectionState::Disconnecting {
                handle: current, ..
            } => current == handle,
            _ => false,
        };
        if matches_handle {
            s.connection = BleConnectionState::Disconnected;
        }
    });
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

fn process_ble_packet(packet: &[u8], keyboard: &mut HidKeyboardClient) {
    process_async_event(packet);
    if let BleConnectionState::Connected { handle, .. } = connection_state() {
        keyboard.process_acl(packet, handle);
    } else {
        keyboard.reset();
    }
}

async fn ble_task(mut connector: BleConnector<'static>) {
    let mut buf = [0u8; 264];
    let mut keyboard = HidKeyboardClient::new();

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
        let (do_scan, do_adv, disc_on, connect_req, disconnect_req) = STATE.with(|s| {
            let sc = s.scan_requested;
            s.scan_requested = false;
            let ad = s.adv_dirty;
            s.adv_dirty = false;
            let connect = s.connect_requested.take();
            let disconnect = s.disconnect_requested.take();
            (sc, ad, s.discoverable && s.enabled, connect, disconnect)
        });

        if let Some((addr, addr_type)) = connect_req {
            keyboard.reset();
            connect_device(&mut connector, addr, addr_type, &mut buf).await;
            if let BleConnectionState::Connected { addr, handle } = connection_state() {
                if read_connected_device_name(&mut connector, addr, handle, &mut keyboard, &mut buf)
                    .await
                {
                    crate::kprintln!("ble: read connected device name from GAP");
                }
                if configure_hid_keyboard(&mut connector, handle, &mut keyboard, &mut buf).await {
                    crate::kprintln!("ble: HID keyboard input enabled");
                } else {
                    crate::kprintln!("ble: connected device has no supported HID keyboard input");
                }
                discover_gatt_database(&mut connector, addr, handle, &mut keyboard, &mut buf).await;
            }
        }
        if let Some(handle) = disconnect_req {
            disconnect_device(&mut connector, handle, &mut buf).await;
        }

        while let len @ 1.. = connector.next(&mut buf).unwrap_or(0) {
            process_ble_packet(&buf[..len], &mut keyboard);
        }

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
                let _ =
                    send_hci_cmd(&mut connector, OPCODE_LE_SET_ADV_DATA, &adv_data, &mut buf).await;
                let _ =
                    send_hci_cmd(&mut connector, OPCODE_LE_SET_ADV_ENABLE, &[0x01], &mut buf).await;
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
                    if tick % 10 == 0 && !STATE.with(|s| s.enabled) {
                        break;
                    }
                    while let len @ 1.. = connector.next(&mut buf).unwrap_or(0) {
                        process_ble_packet(&buf[..len], &mut keyboard);
                        if len >= 4 && buf[0] == HCI_PKT_EVT && buf[1] == EVT_LE_META {
                            match buf[3] {
                                SUBEVT_LE_ADV_REPORT => {
                                    parse_adv_report(&buf[4..len], &mut devs, &mut count)
                                }
                                SUBEVT_LE_EXT_ADV_REPORT => {
                                    parse_ext_adv_report(&buf[4..len], &mut devs, &mut count)
                                }
                                _ => {}
                            }
                        }
                    }
                    if tick % 50 == 49 {
                        rank_devices(&mut devs[..count]);
                        let still_enabled = STATE.with(|s| {
                            if !s.enabled {
                                return false;
                            }
                            s.devices = devs;
                            s.device_count = count;
                            true
                        });
                        if !still_enabled {
                            break;
                        }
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

                rank_devices(&mut devs[..count]);

                STATE.with(|s| {
                    if s.enabled {
                        s.devices = devs;
                        s.device_count = count;
                    } else {
                        s.device_count = 0;
                    }
                    s.scanning = false;
                });
            } else {
                STATE.with(|s| s.scanning = false);
            }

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
        let addr_type = data[off + 1];
        let adv = &data[off + 9..off + 9 + adv_len];
        let rssi = data[off + 9 + adv_len] as i8;
        off += 10 + adv_len;

        upsert_device(addr, addr_type, rssi, adv, devs, count);
    }
}

fn parse_ext_adv_report(
    data: &[u8],
    devs: &mut [BleDeviceEntry; MAX_BLE_DEVICES],
    count: &mut usize,
) {
    if data.is_empty() {
        return;
    }
    let num_reports = data[0] as usize;
    let mut off = 1usize;

    for _ in 0..num_reports {
        if off + 24 > data.len() {
            break;
        }
        let mut addr = [0u8; 6];
        for i in 0..6 {
            addr[i] = data[off + 3 + (5 - i)];
        }
        let addr_type = data[off + 2];
        let rssi = data[off + 13] as i8;
        let adv_len = data[off + 23] as usize;
        let adv_start = off + 24;
        let Some(adv_end) = adv_start.checked_add(adv_len) else {
            break;
        };
        if adv_end > data.len() {
            break;
        }
        upsert_device(
            addr,
            addr_type,
            rssi,
            &data[adv_start..adv_end],
            devs,
            count,
        );
        off = adv_end;
    }
}

fn rank_devices(devs: &mut [BleDeviceEntry]) {
    devs.sort_unstable_by(|a, b| (b.has_real_name, b.rssi).cmp(&(a.has_real_name, a.rssi)));
}

fn upsert_device(
    addr: [u8; 6],
    addr_type: u8,
    rssi: i8,
    adv: &[u8],
    devs: &mut [BleDeviceEntry; MAX_BLE_DEVICES],
    count: &mut usize,
) {
    let (name_buf, name_len, has_real_name, has_complete_name) = extract_adv_label(adv, addr);
    let manufacturer_id = extract_manufacturer_id(adv);
    if let Some(existing) = devs[..*count]
        .iter_mut()
        .find(|d| same_ble_device(d, addr, addr_type))
    {
        existing.rssi = rssi;
        existing.addr_type = addr_type;
        if manufacturer_id.is_some() {
            existing.manufacturer_id = manufacturer_id;
        }
        if has_complete_name
            || (!existing.has_complete_name
                && (has_real_name || (!existing.has_real_name && name_len > 0)))
        {
            existing.name = name_buf;
            existing.name_len = name_len;
            existing.has_real_name = has_real_name;
            existing.has_complete_name = has_complete_name;
        }
    } else {
        let entry = BleDeviceEntry {
            addr,
            addr_type,
            rssi,
            name: name_buf,
            name_len,
            has_real_name,
            has_complete_name,
            manufacturer_id,
        };
        if *count < MAX_BLE_DEVICES {
            devs[*count] = entry;
            *count += 1;
        } else if let Some(slot) = devs[..*count]
            .iter_mut()
            .min_by_key(|d| (d.has_real_name, d.rssi))
            .filter(|weakest| (has_real_name, rssi) > (weakest.has_real_name, weakest.rssi))
        {
            *slot = entry;
        }
    }
}

fn extract_manufacturer_id(adv: &[u8]) -> Option<u16> {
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

fn same_ble_device(device: &BleDeviceEntry, addr: [u8; 6], addr_type: u8) -> bool {
    if device.addr != addr || device.addr_type == 0xFF || addr_type == 0xFF {
        return false;
    }
    device.addr_type == addr_type
        || (device.addr_type <= 3 && addr_type <= 3 && (device.addr_type & 1) == (addr_type & 1))
}

fn copy_name(s: &[u8]) -> ([u8; 24], u8) {
    let mut out = [0u8; 24];
    let mut n = 0usize;
    let text = crate::services::utf8_prefix(s);
    for ch in text.chars() {
        if ch.is_control() {
            continue;
        }
        let mut encoded = [0u8; 4];
        let bytes = ch.encode_utf8(&mut encoded).as_bytes();
        if n + bytes.len() > out.len() {
            break;
        }
        out[n..n + bytes.len()].copy_from_slice(bytes);
        n += bytes.len();
    }
    (out, n as u8)
}

fn vendor_name(company_id: u16) -> Option<&'static [u8]> {
    match company_id {
        0x004C => Some(b"Apple"),
        0x00E0 => Some(b"Google"),
        0x0006 => Some(b"Microsoft"),
        0x0075 => Some(b"Samsung"),
        0x038F => Some(b"Xiaomi"),
        0x02E5 => Some(b"Espressif"),
        0x0059 => Some(b"Nordic"),
        0x0157 => Some(b"Amazfit"),
        0x0087 => Some(b"Garmin"),
        0x0046 => Some(b"MediaTek"),
        0x000D => Some(b"TI"),
        0x000F => Some(b"Broadcom"),
        _ => None,
    }
}

fn extract_adv_label(adv: &[u8], addr: [u8; 6]) -> ([u8; 24], u8, bool, bool) {
    let mut pos = 0usize;
    let mut vendor = None;
    let mut shortened_name = None;

    while pos + 2 <= adv.len() {
        let len = adv[pos] as usize;
        if len == 0 || pos + 1 + len > adv.len() {
            break;
        }
        let ad_type = adv[pos + 1];
        let payload = &adv[pos + 2..pos + 1 + len];

        if ad_type == 0x09 && !payload.is_empty() {
            let (buf, n) = copy_name(payload);
            if n > 0 {
                return (buf, n, true, true);
            }
        } else if ad_type == 0x08 && !payload.is_empty() && shortened_name.is_none() {
            let (buf, n) = copy_name(payload);
            if n > 0 {
                shortened_name = Some((buf, n));
            }
        } else if ad_type == 0xFF && payload.len() >= 2 && vendor.is_none() {
            let cid = u16::from_le_bytes([payload[0], payload[1]]);
            vendor = vendor_name(cid);
        }
        pos += 1 + len;
    }

    if let Some((buf, len)) = shortened_name {
        return (buf, len, true, false);
    }

    let prefix = vendor.unwrap_or(b"BLE");
    let (mut buf, mut len) = copy_name(prefix);
    if len < buf.len() as u8 {
        buf[len as usize] = b'-';
        len += 1;
    }
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for byte in &addr {
        if len as usize + 2 > buf.len() {
            break;
        }
        buf[len as usize] = HEX[(byte >> 4) as usize];
        buf[len as usize + 1] = HEX[(byte & 0x0F) as usize];
        len += 2;
    }
    (buf, len, false, false)
}
