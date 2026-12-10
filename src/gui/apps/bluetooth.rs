//! Bluetooth Settings app: BLE toggle, discoverable mode & device scan.

use super::super::canvas::Canvas;
use super::super::components::{self, ButtonStyle, TextProps, TextStyle};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN, TOP_BAR};
use super::super::theme;
use super::super::{STATE, in_rect, show_toast};

pub struct Layout {
    pub toggle: (i32, i32, i32, i32),
    pub discoverable: (i32, i32, i32, i32),
    pub scan: (i32, i32, i32, i32),
}

pub fn geometry(width: i32, _height: i32) -> Layout {
    let narrow = width < 640;
    let title_y = TOP_BAR + if narrow { 14 } else { 24 };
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

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let narrow = width < 640;
    let title_y = TOP_BAR + if narrow { 14 } else { 24 };
    components::screen_header(
        canvas,
        MARGIN,
        title_y,
        "Bluetooth",
        "BLE & devices",
    );

    let avail_w = width - 2 * MARGIN;
    let y0 = title_y + if narrow { 42 } else { 58 };
    let card_h = if narrow { 106 } else { 120 };
    let layout = geometry(width, canvas.height());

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
        ("DISABLED", theme::TEXT_DIM)
    } else if cfg!(feature = "chip-esp32p4") {
        ("C6 READY", theme::GREEN)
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
        if frame.ble_enabled { theme::BLUE } else { theme::TEXT_FAINT },
        theme::SURFACE_HI,
    );
    components::text(
        canvas,
        MARGIN + 46,
        y0 + 38,
        "ESP32-OS",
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
        if frame.ble_discoverable { "DISC: ON" } else { "DISC: OFF" },
        ButtonStyle::Toggle(frame.ble_discoverable),
        components::is_pressed(frame.press_pos, layout.discoverable, 4),
    );
    components::button(
        canvas,
        layout.scan,
        "SCAN",
        ButtonStyle::Primary,
        components::is_pressed(frame.press_pos, layout.scan, 4),
    );
    icons::draw(canvas, layout.scan.0 + 10, layout.scan.1 + 10, Icon::Search, 1, theme::ACCENT);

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
        components::text(canvas, MARGIN + 16, msg_y, "BLE disabled", TextProps::new(TextStyle::Muted));
    } else if !frame.ble_scanned {
        components::text(canvas, MARGIN + 16, msg_y, "Tap SCAN to search", TextProps::new(TextStyle::Muted));
    } else {
        components::text(canvas, MARGIN + 16, msg_y, "No S3 BLE driver", TextProps::new(TextStyle::Warning));
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let layout = geometry(width, height);
    if in_rect(x, y, layout.toggle) {
        let on = STATE.with(|s| {
            s.ble_enabled = !s.ble_enabled;
            if !s.ble_enabled {
                s.ble_discoverable = false;
                s.ble_scanned = false;
            }
            s.ble_enabled
        });
        show_toast(if on {
            "Bluetooth ON (no S3 radio)"
        } else {
            "Bluetooth turned OFF"
        });
    } else if in_rect(x, y, layout.discoverable) {
        let disc = STATE.with(|s| {
            s.ble_enabled = true;
            s.ble_discoverable = !s.ble_discoverable;
            s.ble_discoverable
        });
        show_toast(if disc {
            "Discoverable mode ON"
        } else {
            "Discoverable mode OFF"
        });
    } else if in_rect(x, y, layout.scan) {
        STATE.with(|s| {
            s.ble_enabled = true;
            s.ble_scanned = true;
        });
        show_toast("No S3 BLE driver (esp-radio)");
    }
}
