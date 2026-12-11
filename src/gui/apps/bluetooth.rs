//! Bluetooth Settings app: BLE toggle, discoverable mode & device scan.

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components::{self, ButtonStyle, TextProps, TextStyle};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::{STATE, in_rect, mark_dirty, show_toast};

const COMPACT_CONTROL_W: i32 = 88;

#[cfg(feature = "drv-ble-s3")]
static DETAIL_ADDR: crate::kernel::sync::Mutex<Option<[u8; 6]>> =
    crate::kernel::sync::Mutex::new(None);

pub struct Layout {
    pub toggle: (i32, i32, i32, i32),
    pub discoverable: (i32, i32, i32, i32),
    pub scan: (i32, i32, i32, i32),
}

pub fn geometry(width: i32, height: i32) -> Layout {
    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 4;
        let avail_h = (height - FOOTER - top - 4).max(90);
        let lw = COMPACT_CONTROL_W;
        let bh = ((avail_h - 14) / 3).clamp(24, 32);
        return Layout {
            toggle: (MARGIN + 4, top + 4, lw - 8, bh),
            discoverable: (MARGIN + 4, top + 8 + bh, lw - 8, bh),
            scan: (MARGIN + 4, top + 12 + 2 * bh, lw - 8, bh),
        };
    }

    let narrow = width < 640;
    let title_y = super::super::screens::top_bar_h(height) + if narrow { 14 } else { 24 };
    let y0 = title_y + if narrow { 42 } else { 58 };
    let avail_w = width - 2 * MARGIN;
    let btn_y = y0 + if narrow { 56 } else { 66 };
    let btn_w = (avail_w - 48) / 3;
    Layout {
        toggle: (MARGIN + 14, btn_y, btn_w, 36),
        discoverable: (MARGIN + 14 + btn_w + 10, btn_y, btn_w, 36),
        scan: (MARGIN + 14 + 2 * (btn_w + 10), btn_y, btn_w, 36),
    }
}

pub fn list_rect(width: i32, height: i32) -> (i32, i32, i32, i32) {
    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 4;
        let avail_h = (height - FOOTER - top - 4).max(90);
        let rx = MARGIN + COMPACT_CONTROL_W + 6;
        let rw = (width - rx - MARGIN).max(120);
        return (rx + 6, top + 24, rw - 12, (avail_h - 28).max(40));
    }

    let narrow = width < 640;
    let title_y = super::super::screens::top_bar_h(height) + if narrow { 14 } else { 24 };
    let y0 = title_y + if narrow { 42 } else { 58 };
    let card_h = if narrow { 106 } else { 120 };
    let list_y = y0 + card_h + 12;
    let list_h = height - FOOTER - 14 - list_y;
    (MARGIN + 10, list_y + 34, width - 2 * MARGIN - 20, (list_h - 40).max(40))
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    #[cfg(feature = "drv-ble-s3")]
    if let Some(addr) = DETAIL_ADDR.with(|selected| *selected) {
        draw_device_details(canvas, frame, addr);
        return;
    }

    let layout = geometry(width, height);
    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 4;
        let avail_h = (height - FOOTER - top - 4).max(90);
        let rx = MARGIN + COMPACT_CONTROL_W + 6;
        let rw = (width - rx - MARGIN).max(120);
        components::card(
            canvas,
            MARGIN,
            top,
            COMPACT_CONTROL_W,
            avail_h,
            "",
            theme::VIOLET,
            false,
        );
        components::card(canvas, rx, top, rw, avail_h, "BLE DEVICES", theme::BLUE, false);
        components::button(
            canvas,
            layout.toggle,
            if frame.ble_enabled { "BLE: ON" } else { "BLE: OFF" },
            ButtonStyle::Toggle(frame.ble_enabled),
            components::is_pressed(frame.press_pos, layout.toggle, 3),
        );
        components::button(
            canvas,
            layout.discoverable,
            if frame.ble_discoverable {
                "DISC: ON"
            } else {
                "DISC: OFF"
            },
            ButtonStyle::Toggle(frame.ble_discoverable),
            components::is_pressed(frame.press_pos, layout.discoverable, 3),
        );
        #[cfg(feature = "drv-ble-s3")]
        let scanning = crate::drivers::ble_s3::is_scanning();
        #[cfg(feature = "chip-esp32p4")]
        let scanning = crate::drivers::ble::is_scanning();
        #[cfg(not(feature = "drv-ble-s3"))]
        #[cfg(not(feature = "chip-esp32p4"))]
        let scanning = false;
        components::button(
            canvas,
            layout.scan,
            if scanning { "SCANNING" } else { "SCAN BLE" },
            ButtonStyle::Primary,
            components::is_pressed(frame.press_pos, layout.scan, 3),
        );
        let lr = list_rect(width, height);
        #[cfg(feature = "drv-ble-s3")]
        {
            let (devs, count) = crate::drivers::ble_s3::devices();
            let connection = crate::drivers::ble_s3::connection_state();
            let mut summary = FmtBuf::<16>::new();
            if scanning {
                let _ = write!(summary, "SCANNING");
            } else if !crate::drivers::c6_link::is_ready() {
                let _ = write!(summary, "LINK DOWN");
            } else if count > 0 {
                let _ = write!(summary, "{} FOUND", count);
            } else {
                let _ = write!(summary, "READY");
            }
            canvas.text_right(rx + rw - 8, top + 14, summary.as_str(), 1, theme::BLUE);
            if count == 0 {
                let message = if !frame.ble_enabled {
                    "BLE disabled"
                } else if scanning {
                    "Scanning..."
                } else if frame.ble_scanned {
                    "No devices found"
                } else {
                    "Tap SCAN BLE"
                };
                components::text(
                    canvas,
                    lr.0 + 4,
                    lr.1 + 6,
                    message,
                    TextProps::new(if scanning {
                        TextStyle::Accent
                    } else {
                        TextStyle::Muted
                    }),
                );
            } else {
                components::scroll_list(
                    canvas,
                    lr,
                    count,
                    24,
                    2,
                    frame.ble_scroll,
                    frame.press_pos,
                    |canvas, row_rect, idx, pressed| {
                        let d = &devs[idx];
                        draw_device_row(canvas, row_rect, *d, connection, pressed, true);
                    },
                );
            }
        }
        #[cfg(feature = "chip-esp32p4")]
        {
            let (devs, count) = crate::drivers::ble::devices();
            let mut summary = FmtBuf::<16>::new();
            if scanning {
                let _ = write!(summary, "SCANNING");
            } else if count > 0 {
                let _ = write!(summary, "{} FOUND", count);
            } else {
                let _ = write!(summary, "READY");
            }
            canvas.text_right(rx + rw - 8, top + 14, summary.as_str(), 1, theme::BLUE);
            if count == 0 {
                let message = if !frame.ble_enabled {
                    "BLE disabled"
                } else if scanning {
                    "Scanning..."
                } else if frame.ble_scanned {
                    "No devices found"
                } else {
                    "Tap SCAN BLE"
                };
                components::text(
                    canvas,
                    lr.0 + 4,
                    lr.1 + 6,
                    message,
                    TextProps::new(if scanning {
                        TextStyle::Accent
                    } else {
                        TextStyle::Muted
                    }),
                );
            } else {
                components::scroll_list(
                    canvas,
                    lr,
                    count,
                    24,
                    2,
                    frame.ble_scroll,
                    frame.press_pos,
                    |canvas, row_rect, idx, pressed| {
                        let d = &devs[idx];
                        let name = core::str::from_utf8(&d.name[..d.name_len as usize])
                            .unwrap_or("<unnamed>");
                        let mut address = FmtBuf::<28>::new();
                        let _ = write!(
                            address,
                            "{:02X}:{:02X}:{:02X} {}dBm",
                            d.addr[3],
                            d.addr[4],
                            d.addr[5],
                            d.rssi
                        );
                        components::list_row(
                            canvas,
                            row_rect,
                            truncate(name, 18),
                            address.as_str(),
                            if d.rssi >= -65 { theme::GREEN } else { theme::BLUE },
                            pressed,
                        );
                    },
                );
            }
        }
        return;
    }

    let narrow = width < 640;
    let title_y = super::super::screens::top_bar_h(height) + if narrow { 14 } else { 24 };
    components::screen_header(canvas, MARGIN, title_y, "Bluetooth", "BLE & devices");

    let avail_w = width - 2 * MARGIN;
    let y0 = title_y + if narrow { 42 } else { 58 };
    let card_h = if narrow { 106 } else { 120 };

    #[cfg(feature = "drv-ble-s3")]
    let ble_ready = crate::drivers::ble_s3::is_ready();
    #[cfg(feature = "chip-esp32p4")]
    let ble_ready = crate::drivers::ble::is_ready();
    #[cfg(not(feature = "drv-ble-s3"))]
    #[cfg(not(feature = "chip-esp32p4"))]
    let ble_ready = false;

    #[cfg(feature = "drv-ble-s3")]
    let scanning = crate::drivers::ble_s3::is_scanning();
    #[cfg(feature = "chip-esp32p4")]
    let scanning = crate::drivers::ble::is_scanning();
    #[cfg(not(feature = "drv-ble-s3"))]
    #[cfg(not(feature = "chip-esp32p4"))]
    let scanning = false;

    components::card(
        canvas,
        MARGIN,
        y0,
        avail_w,
        card_h,
        "BLE ADAPTER",
        theme::VIOLET,
        false,
    );
    let (badge, badge_col) = if !frame.ble_enabled {
        ("DISABLED", theme::text_dim())
    } else if scanning {
        ("SCANNING", theme::BLUE)
    } else if ble_ready {
        ("BLE READY", theme::GREEN)
    } else if cfg!(feature = "chip-esp32p4") {
        if crate::drivers::c6_link::is_ready() {
            ("C6 HCI DOWN", theme::AMBER)
        } else {
            ("C6 LINK DOWN", theme::AMBER)
        }
    } else {
        ("ON (NO DRIVER)", theme::AMBER)
    };
    canvas.text_right(MARGIN + avail_w - 16, y0 + 14, badge, 1, badge_col);
    icons::badge(
        canvas,
        MARGIN + 14,
        y0 + 30,
        24,
        Icon::Bluetooth,
        if frame.ble_enabled {
            theme::BLUE
        } else {
            theme::text_faint()
        },
        theme::surface_hi(),
    );

    let mut sub = FmtBuf::<40>::new();
    #[cfg(feature = "drv-ble-s3")]
    {
        let a = crate::drivers::ble_s3::bd_addr();
        if a != [0; 6] {
            let _ = write!(
                sub,
                "ESP32-OS {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                a[0], a[1], a[2], a[3], a[4], a[5]
            );
        } else {
            let _ = write!(sub, "ESP32-OS");
        }
    }
    #[cfg(feature = "chip-esp32p4")]
    {
        let _ = write!(sub, "ESP32-OS (C6)");
    }
    #[cfg(not(feature = "drv-ble-s3"))]
    #[cfg(not(feature = "chip-esp32p4"))]
    {
        let _ = write!(sub, "ESP32-OS");
    }
    components::text(
        canvas,
        MARGIN + 46,
        y0 + 38,
        sub.as_str(),
        TextProps::new(TextStyle::Muted),
    );

    components::button(
        canvas,
        layout.toggle,
        if frame.ble_enabled { "BLE: ON" } else { "BLE: OFF" },
        ButtonStyle::Toggle(frame.ble_enabled),
        components::is_pressed(frame.press_pos, layout.toggle, 4),
    );
    components::button(
        canvas,
        layout.discoverable,
        if frame.ble_discoverable {
            "DISC: ON"
        } else {
            "DISC: OFF"
        },
        ButtonStyle::Toggle(frame.ble_discoverable),
        components::is_pressed(frame.press_pos, layout.discoverable, 4),
    );
    components::button(
        canvas,
        layout.scan,
        if scanning { "SCAN..." } else { "SCAN" },
        ButtonStyle::Primary,
        components::is_pressed(frame.press_pos, layout.scan, 4),
    );
    icons::draw(
        canvas,
        layout.scan.0 + 10,
        layout.scan.1 + 10,
        Icon::Search,
        1,
        theme::accent(),
    );

    let list_y = y0 + card_h + 12;
    let list_h = canvas.height() - FOOTER - 14 - list_y;
    components::card(
        canvas,
        MARGIN,
        list_y,
        avail_w,
        list_h,
        "DEVICES",
        theme::BLUE,
        false,
    );
    let msg_y = list_y + 42;
    if !frame.ble_enabled {
        components::text(
            canvas,
            MARGIN + 16,
            msg_y,
            "BLE disabled",
            TextProps::new(TextStyle::Muted),
        );
    } else if scanning {
        components::text(
            canvas,
            MARGIN + 16,
            msg_y,
            "Scanning BLE devices...",
            TextProps::new(TextStyle::Accent),
        );
    } else {
        #[cfg(feature = "drv-ble-s3")]
        {
            let (devs, count) = crate::drivers::ble_s3::devices();
            let connection = crate::drivers::ble_s3::connection_state();
            if count == 0 && !frame.ble_scanned {
                components::text(
                    canvas,
                    MARGIN + 16,
                    msg_y,
                    "Tap SCAN to search",
                    TextProps::new(TextStyle::Muted),
                );
            } else if count == 0 {
                components::text(
                    canvas,
                    MARGIN + 16,
                    msg_y,
                    "No BLE devices found",
                    TextProps::new(TextStyle::Muted),
                );
            } else {
                let mut hdr_cnt = FmtBuf::<16>::new();
                let _ = write!(hdr_cnt, "{} FOUND", count);
                canvas.text_right(MARGIN + avail_w - 16, list_y + 14, hdr_cnt.as_str(), 1, theme::BLUE);

                let rect = list_rect(width, canvas.height());
                components::scroll_list(
                    canvas,
                    rect,
                    count,
                    24,
                    2,
                    frame.ble_scroll,
                    frame.press_pos,
                    |canvas, row_rect, i, pressed| {
                        let d = devs[i];
                        draw_device_row(canvas, row_rect, d, connection, pressed, false);
                    },
                );
            }
        }
        #[cfg(feature = "chip-esp32p4")]
        {
            let (devs, count) = crate::drivers::ble::devices();
            if count == 0 {
                components::text(
                    canvas,
                    MARGIN + 16,
                    msg_y,
                    if frame.ble_scanned { "No BLE devices found" } else { "Tap SCAN to search" },
                    TextProps::new(TextStyle::Muted),
                );
            } else {
                let mut hdr_cnt = FmtBuf::<16>::new();
                let _ = write!(hdr_cnt, "{} FOUND", count);
                canvas.text_right(MARGIN + avail_w - 16, list_y + 14, hdr_cnt.as_str(), 1, theme::BLUE);

                let rect = list_rect(width, canvas.height());
                components::scroll_list(
                    canvas,
                    rect,
                    count,
                    24,
                    2,
                    frame.ble_scroll,
                    frame.press_pos,
                    |canvas, row_rect, i, pressed| {
                        let d = devs[i];
                        let name = core::str::from_utf8(&d.name[..d.name_len as usize])
                            .unwrap_or("<unnamed>");
                        let mut address = FmtBuf::<28>::new();
                        let _ = write!(
                            address,
                            "{:02X}:{:02X}:{:02X} {}dBm",
                            d.addr[3],
                            d.addr[4],
                            d.addr[5],
                            d.rssi
                        );
                        components::list_row(
                            canvas,
                            row_rect,
                            truncate(name, 20),
                            address.as_str(),
                            if d.rssi >= -65 { theme::GREEN } else { theme::BLUE },
                            pressed,
                        );
                    },
                );
            }
        }
        #[cfg(not(feature = "drv-ble-s3"))]
        #[cfg(not(feature = "chip-esp32p4"))]
        {
            if !frame.ble_scanned {
                components::text(
                    canvas,
                    MARGIN + 16,
                    msg_y,
                    "Tap SCAN to search",
                    TextProps::new(TextStyle::Muted),
                );
            } else {
                components::text(
                    canvas,
                    MARGIN + 16,
                    msg_y,
                    "No S3 BLE driver",
                    TextProps::new(TextStyle::Warning),
                );
            }
        }
    }
}

#[cfg(feature = "drv-ble-s3")]
fn draw_device_details(canvas: &mut Canvas, frame: &Frame, addr: [u8; 6]) {
    let width = canvas.width();
    let height = canvas.height();
    let compact = height < 240;
    let top = super::super::screens::top_bar_h(height) + if compact { 4 } else { 8 };
    let back = if compact {
        (MARGIN, top, 54, 22)
    } else {
        (MARGIN, top, 68, 28)
    };
    let disconnect = if compact {
        (width - MARGIN - 82, top, 82, 22)
    } else {
        (width - MARGIN - 104, top, 104, 28)
    };
    components::button(
        canvas,
        back,
        "BACK",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, back, 3),
    );
    canvas.text_center(
        width / 2,
        top + if compact { 7 } else { 10 },
        "BLE DEVICE",
        1,
        theme::accent(),
    );

    let connection = crate::drivers::ble_s3::connection_state();
    let connected = matches!(
        connection,
        crate::drivers::ble_s3::BleConnectionState::Connected { addr: target, .. }
            if target == addr
    );
    let disconnect_label = if connected { "DISCONNECT" } else { "CLOSED" };
    components::button(
        canvas,
        disconnect,
        disconnect_label,
        if connected {
            ButtonStyle::Danger
        } else {
            ButtonStyle::Secondary
        },
        connected && components::is_pressed(frame.press_pos, disconnect, 3),
    );

    let (devices, device_count) = crate::drivers::ble_s3::devices();
    let device = devices[..device_count]
        .iter()
        .find(|device| device.addr == addr)
        .copied();
    let info_y = top + if compact { 24 } else { 38 };
    if let Some(device) = device {
        canvas.text(
            MARGIN + 2,
            info_y,
            truncate(device.name_str(), if compact { 36 } else { 52 }),
            1,
            theme::text(),
        );
        let maker = manufacturer_label(&device);
        canvas.text(
            MARGIN + 2,
            info_y + 11,
            maker.as_str(),
            1,
            theme::text_dim(),
        );
        let mut address = FmtBuf::<48>::new();
        let _ = write!(
            address,
            "MAC {:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X} RSSI {} T:{}",
            addr[0],
            addr[1],
            addr[2],
            addr[3],
            addr[4],
            addr[5],
            device.rssi,
            address_type_label(device.addr_type)
        );
        canvas.text(
            MARGIN + 2,
            info_y + 22,
            truncate(address.as_str(), if compact { 50 } else { 72 }),
            1,
            theme::text_dim(),
        );
    } else {
        canvas.text(MARGIN + 2, info_y, "Device not in current scan list", 1, theme::text_dim());
    }

    let snapshot = crate::drivers::ble_s3::gatt_snapshot();
    let row_count = details_row_count();
    let mut gatt_status = FmtBuf::<48>::new();
    if compact {
        let _ = write!(
            gatt_status,
            "GATT {}S/{}C/{}D{}",
            snapshot.service_count,
            snapshot.characteristic_count,
            snapshot.descriptor_count,
            if snapshot.truncated { "*" } else { "" }
        );
    } else {
        let _ = write!(
            gatt_status,
            "GATT {} services / {} chars / {} descriptors{}",
            snapshot.service_count,
            snapshot.characteristic_count,
            snapshot.descriptor_count,
            if snapshot.truncated { " (limit)" } else { "" }
        );
    }
    let status_y = top + if compact { 54 } else { 76 };
    canvas.text(
        MARGIN + 2,
        status_y,
        truncate(gatt_status.as_str(), if compact { 48 } else { 72 }),
        1,
        if snapshot.complete {
            theme::GREEN
        } else {
            theme::BLUE
        },
    );

    let Some(list_rect) = details_list_rect(width, height) else {
        return;
    };
    if snapshot.addr != addr || (!snapshot.complete && row_count == 0) {
        canvas.text(
            list_rect.0 + 4,
            list_rect.1 + 4,
            "Discovering GATT database...",
            1,
            theme::text_dim(),
        );
    } else if row_count == 0 {
        canvas.text(
            list_rect.0 + 4,
            list_rect.1 + 4,
            "No GATT attributes found",
            1,
            theme::text_dim(),
        );
    } else {
        components::scroll_list(
            canvas,
            list_rect,
            row_count,
            20,
            2,
            frame.ble_scroll,
            frame.press_pos,
            |canvas, rect, index, pressed| draw_gatt_row(canvas, rect, index, snapshot, pressed),
        );
    }
}

#[cfg(feature = "drv-ble-s3")]
fn address_type_label(addr_type: u8) -> &'static str {
    match addr_type {
        0 => "public",
        1 => "random",
        2 => "public-id",
        3 => "random-id",
        0xFF => "anon",
        _ => "unknown",
    }
}

#[cfg(feature = "drv-ble-s3")]
fn draw_gatt_row(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    target: usize,
    snapshot: crate::drivers::ble_s3::BleGattSnapshot,
    pressed: bool,
) {
    let mut index = 0usize;
    for (service_index, service) in snapshot.services[..snapshot.service_count as usize]
        .iter()
        .enumerate()
    {
        if index == target {
            let uuid = gatt_uuid_label(service.uuid);
            let mut label = FmtBuf::<64>::new();
            let _ = write!(
                label,
                "SVC {} [{:04X}-{:04X}]",
                uuid.as_str(),
                service.start_handle,
                service.end_handle
            );
            draw_gatt_label(canvas, rect, label.as_str(), theme::accent(), pressed);
            return;
        }
        index += 1;

        for (characteristic_index, characteristic) in snapshot.characteristics
            [..snapshot.characteristic_count as usize]
            .iter()
            .enumerate()
            .filter(|(_, characteristic)| characteristic.service_index as usize == service_index)
        {
            if index == target {
                let uuid = gatt_uuid_label(characteristic.uuid);
                let properties = gatt_property_label(characteristic.properties);
                let mut label = FmtBuf::<64>::new();
                let _ = write!(
                    label,
                    "CHR {} h{:04X} {}",
                    uuid.as_str(),
                    characteristic.value_handle,
                    properties.as_str()
                );
                draw_gatt_label(canvas, rect, label.as_str(), theme::text(), pressed);
                return;
            }
            index += 1;

            for descriptor in snapshot.descriptors
                [..snapshot.descriptor_count as usize]
                .iter()
                .filter(|descriptor| descriptor.characteristic_index as usize == characteristic_index)
            {
                if index == target {
                    let uuid = gatt_uuid_label(descriptor.uuid);
                    let mut label = FmtBuf::<64>::new();
                    let _ = write!(
                        label,
                        "DSC {} h{:04X}",
                        uuid.as_str(),
                        descriptor.handle
                    );
                    draw_gatt_label(canvas, rect, label.as_str(), theme::text_dim(), pressed);
                    return;
                }
                index += 1;
            }
        }
    }
}

#[cfg(feature = "drv-ble-s3")]
fn draw_gatt_label(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    label: &str,
    color: theme::Color,
    pressed: bool,
) {
    components::list_row(canvas, rect, "", "", color, pressed);
    let max_chars = ((rect.2 - 16).max(0) / 6) as usize;
    canvas.text(
        rect.0 + 8,
        rect.1 + (rect.3 - 8) / 2,
        truncate(label, max_chars),
        1,
        color,
    );
}

#[cfg(feature = "drv-ble-s3")]
fn gatt_uuid_label(uuid: crate::drivers::ble_s3::BleGattUuid) -> FmtBuf<40> {
    let mut label = FmtBuf::<40>::new();
    if uuid.len == 2 {
        let _ = write!(label, "{:04X}", u16::from_le_bytes([uuid.bytes[0], uuid.bytes[1]]));
    } else if uuid.len == 16 {
        for index in (0..16).rev() {
            let _ = write!(label, "{:02X}", uuid.bytes[index]);
            if matches!(index, 12 | 10 | 8 | 6) {
                let _ = write!(label, "-");
            }
        }
    } else {
        let _ = write!(label, "UNKNOWN");
    }
    label
}

#[cfg(feature = "drv-ble-s3")]
fn gatt_property_label(properties: u8) -> FmtBuf<16> {
    let mut label = FmtBuf::<16>::new();
    for (bit, text) in [
        (0x01, "B"),
        (0x02, "R"),
        (0x04, "WNR"),
        (0x08, "W"),
        (0x10, "N"),
        (0x20, "I"),
        (0x40, "S"),
        (0x80, "E"),
    ] {
        if properties & bit != 0 {
            let _ = write!(label, "{}", text);
        }
    }
    if label.as_str().is_empty() {
        let _ = write!(label, "-");
    }
    label
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    #[cfg(feature = "drv-ble-s3")]
    if let Some(addr) = DETAIL_ADDR.with(|selected| *selected) {
        let compact = height < 240;
        let top = super::super::screens::top_bar_h(height) + if compact { 4 } else { 8 };
        let back = if compact {
            (MARGIN, top, 54, 22)
        } else {
            (MARGIN, top, 68, 28)
        };
        let disconnect = if compact {
            (width - MARGIN - 82, top, 82, 22)
        } else {
            (width - MARGIN - 104, top, 104, 28)
        };
        if in_rect(x, y, back) {
            DETAIL_ADDR.with(|selected| *selected = None);
            STATE.with(|state| state.ble_scroll = 0);
            mark_dirty();
        } else if in_rect(x, y, disconnect)
            && matches!(
                crate::drivers::ble_s3::connection_state(),
                crate::drivers::ble_s3::BleConnectionState::Connected {
                    addr: connected_addr,
                    ..
                } if connected_addr == addr
            )
        {
            if crate::drivers::ble_s3::request_disconnect() {
                show_toast("Disconnecting BLE device...");
            }
        }
        return;
    }

    let layout = geometry(width, height);
    if in_rect(x, y, layout.toggle) {
        let (on, disc) = STATE.with(|s| {
            s.ble_enabled = !s.ble_enabled;
            if !s.ble_enabled {
                s.ble_discoverable = false;
                s.ble_scanned = false;
            }
            (s.ble_enabled, s.ble_discoverable)
        });
        #[cfg(feature = "drv-ble-s3")]
        crate::drivers::ble_s3::set_enabled(on);
        #[cfg(feature = "chip-esp32p4")]
        {
            if on {
                match crate::drivers::ble::reset() {
                    Ok(()) => show_toast("Bluetooth ON (C6 HCI ready)"),
                    Err(reason) => show_toast(reason),
                }
            } else {
                crate::drivers::ble::set_enabled(false);
                show_toast("Bluetooth turned OFF");
            }
        }
        crate::kernel::config::set_ble(on, disc);
        #[cfg(not(feature = "chip-esp32p4"))]
        show_toast(if on { "Bluetooth ON" } else { "Bluetooth turned OFF" });
    } else if in_rect(x, y, layout.discoverable) {
        let (on, disc) = STATE.with(|s| {
            s.ble_enabled = true;
            s.ble_discoverable = !s.ble_discoverable;
            (s.ble_enabled, s.ble_discoverable)
        });
        #[cfg(feature = "drv-ble-s3")]
        crate::drivers::ble_s3::set_discoverable(disc);
        #[cfg(feature = "chip-esp32p4")]
        crate::drivers::ble::set_discoverable(disc);
        crate::kernel::config::set_ble(on, disc);
        show_toast(if disc {
            "Discoverable mode ON"
        } else {
            "Discoverable mode OFF"
        });
    } else if in_rect(x, y, layout.scan) {
        STATE.with(|s| {
            s.ble_enabled = true;
            s.ble_scanned = true;
            s.ble_scroll = 0;
        });
        #[cfg(feature = "drv-ble-s3")]
        {
            if crate::drivers::ble_s3::request_scan() {
                show_toast("Scanning BLE...");
            } else {
                show_toast("BLE driver not ready");
            }
        }
        #[cfg(feature = "chip-esp32p4")]
        {
            match crate::drivers::ble::request_scan(1500) {
                Ok(()) => show_toast("BLE scan complete"),
                Err(reason) => {
                    STATE.with(|s| s.ble_scanned = false);
                    show_toast(reason);
                }
            }
        }
        #[cfg(not(feature = "chip-esp32p4"))]
        #[cfg(not(feature = "drv-ble-s3"))]
        show_toast("No S3 BLE driver (esp-radio)");
    } else {
        #[cfg(feature = "drv-ble-s3")]
        {
            let (devs, count) = crate::drivers::ble_s3::devices();
            let scroll = STATE.with(|s| s.ble_scroll);
            if let Some(index) = components::scroll_list_hit(
                x,
                y,
                list_rect(width, height),
                count,
                24,
                2,
                scroll,
            ) {
                let device = devs[index];
                match crate::drivers::ble_s3::connection_state() {
                    crate::drivers::ble_s3::BleConnectionState::Connected { addr, .. }
                        if addr == device.addr =>
                    {
                        DETAIL_ADDR.with(|selected| *selected = Some(device.addr));
                        STATE.with(|state| state.ble_scroll = 0);
                        mark_dirty();
                    }
                    _ => {
                        if crate::drivers::ble_s3::request_connect(device.addr) {
                            show_toast("Connecting to BLE device...");
                        } else {
                            show_toast("BLE busy or device unavailable");
                        }
                    }
                }
            }
        }
    }
}

#[cfg(feature = "drv-ble-s3")]
pub fn details_list_rect(width: i32, height: i32) -> Option<(i32, i32, i32, i32)> {
    DETAIL_ADDR.with(|addr| {
        addr.map(|_| {
            let top = super::super::screens::top_bar_h(height) + if height < 240 { 4 } else { 8 };
            if height < 240 {
                (MARGIN, top + 72, width - 2 * MARGIN, height - FOOTER - top - 74)
            } else {
                (MARGIN, top + 112, width - 2 * MARGIN, height - FOOTER - top - 126)
            }
        })
    })
}

#[cfg(feature = "drv-ble-s3")]
pub fn details_row_count() -> usize {
    let snapshot = crate::drivers::ble_s3::gatt_snapshot();
    snapshot.service_count as usize
        + snapshot.characteristic_count as usize
        + snapshot.descriptor_count as usize
}

#[cfg(feature = "drv-ble-s3")]
fn manufacturer_label(device: &crate::drivers::ble_s3::BleDeviceEntry) -> FmtBuf<24> {
    let mut label = FmtBuf::<24>::new();
    if let Some(company_id) = device.manufacturer_id {
        if let Some(name) = crate::drivers::ble_s3::manufacturer_name(company_id) {
            let _ = write!(label, "MFR: {}", name);
        } else {
            let _ = write!(label, "MFR: {:04X}", company_id);
        }
    } else {
        let _ = write!(label, "MFR: unknown");
    }
    label
}

#[cfg(feature = "drv-ble-s3")]
fn draw_device_row(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    device: crate::drivers::ble_s3::BleDeviceEntry,
    connection: crate::drivers::ble_s3::BleConnectionState,
    pressed: bool,
    compact: bool,
) {
    let (status, color, selected) =
        connection_label(connection, device.addr, device.rssi, compact);
    components::list_row(
        canvas,
        rect,
        "",
        status.as_str(),
        color,
        pressed || selected,
    );

    let (x, y, w, _) = rect;
    let left_width = (w - Canvas::text_width(status.as_str(), 1) - 24).max(6);
    let max_chars = (left_width / 6) as usize;
    let maker = manufacturer_label(&device);
    canvas.text(
        x + 8,
        y + 1,
        truncate(device.name_str(), max_chars),
        1,
        theme::text(),
    );
    canvas.text(
        x + 8,
        y + 12,
        truncate(maker.as_str(), max_chars),
        1,
        theme::text_dim(),
    );
}

#[cfg(feature = "drv-ble-s3")]
fn connection_label(
    state: crate::drivers::ble_s3::BleConnectionState,
    addr: [u8; 6],
    rssi: i8,
    compact: bool,
) -> (FmtBuf<12>, super::super::theme::Color, bool) {
    use crate::drivers::ble_s3::BleConnectionState;

    let mut label = FmtBuf::<12>::new();
    match state {
        BleConnectionState::Connecting { addr: target } if target == addr => {
            let _ = write!(label, "CONNECT");
            (label, theme::BLUE, true)
        }
        BleConnectionState::Connected { addr: target, .. } if target == addr => {
            let _ = write!(label, "{}", if compact { "LINK" } else { "CONNECTED" });
            (label, theme::GREEN, true)
        }
        BleConnectionState::Disconnecting { addr: target, .. } if target == addr => {
            let _ = write!(label, "CLOSING");
            (label, theme::AMBER, true)
        }
        BleConnectionState::Failed { addr: target, .. } if target == addr => {
            let _ = write!(label, "FAILED");
            (label, theme::RED, false)
        }
        _ => {
            let _ = write!(label, "{} dBm", rssi);
            let color = if rssi >= -65 {
                theme::GREEN
            } else if rssi >= -82 {
                theme::AMBER
            } else {
                theme::text_dim()
            };
            (label, color, false)
        }
    }
}
