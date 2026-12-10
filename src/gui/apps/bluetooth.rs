//! Bluetooth Settings app: BLE toggle, discoverable mode & device scan.

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components::{self, ButtonStyle, TextProps, TextStyle};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::{STATE, in_rect, show_toast};

pub struct Layout {
    pub toggle: (i32, i32, i32, i32),
    pub discoverable: (i32, i32, i32, i32),
    pub scan: (i32, i32, i32, i32),
}

pub fn geometry(width: i32, height: i32) -> Layout {
    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 4;
        let avail_h = (height - FOOTER - top - 4).max(90);
        let lw = 112;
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
        let rx = MARGIN + 118;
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
    let layout = geometry(width, height);
    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 4;
        let avail_h = (height - FOOTER - top - 4).max(90);
        let rx = MARGIN + 118;
        let rw = (width - rx - MARGIN).max(120);
        components::card(canvas, MARGIN, top, 112, avail_h, "", theme::VIOLET, false);
        components::card(canvas, rx, top, rw, avail_h, "BLE DEVICES", theme::BLUE, false);
        components::button(canvas, layout.toggle, if frame.ble_enabled { "BLE: ON" } else { "BLE: OFF" }, ButtonStyle::Toggle(frame.ble_enabled), components::is_pressed(frame.press_pos, layout.toggle, 3));
        components::button(canvas, layout.discoverable, if frame.ble_discoverable { "DISC: ON" } else { "DISC: OFF" }, ButtonStyle::Toggle(frame.ble_discoverable), components::is_pressed(frame.press_pos, layout.discoverable, 3));
        components::button(canvas, layout.scan, "SCAN BLE", ButtonStyle::Primary, components::is_pressed(frame.press_pos, layout.scan, 3));
        let lr = list_rect(width, height);
        #[cfg(feature = "drv-ble-s3")]
        {
            let (devs, count) = crate::drivers::ble_s3::devices();
            components::scroll_list(canvas, lr, count, 24, 2, frame.ble_scroll, frame.press_pos, |canvas, row_rect, idx, pressed| {
                let d = &devs[idx];
                let mut rssi = FmtBuf::<12>::new();
                let _ = write!(rssi, "{}dB", d.rssi);
                components::list_row(canvas, row_rect, truncate(d.name_str(), 18), rssi.as_str(), theme::BLUE, pressed);
            });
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
    #[cfg(not(feature = "drv-ble-s3"))]
    let ble_ready = false;

    #[cfg(feature = "drv-ble-s3")]
    let scanning = crate::drivers::ble_s3::is_scanning();
    #[cfg(not(feature = "drv-ble-s3"))]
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
    #[cfg(not(feature = "drv-ble-s3"))]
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
                    |canvas, row_rect, i, _pressed| {
                        let d = devs[i];
                        let mut left = FmtBuf::<32>::new();
                        if d.name_len > 0 {
                            let _ = write!(left, "{}", d.name_str());
                        } else {
                            let _ = write!(
                                left,
                                "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                                d.addr[0], d.addr[1], d.addr[2], d.addr[3], d.addr[4], d.addr[5]
                            );
                        }
                        let mut right = FmtBuf::<12>::new();
                        let _ = write!(right, "{} dBm", d.rssi);
                        let rssi_col = if d.rssi >= -65 {
                            theme::GREEN
                        } else if d.rssi >= -82 {
                            theme::AMBER
                        } else {
                            theme::text_dim()
                        };
                        components::list_row(
                            canvas,
                            row_rect,
                            truncate(left.as_str(), 22),
                            right.as_str(),
                            rssi_col,
                            false,
                        );
                    },
                );
            }
        }
        #[cfg(not(feature = "drv-ble-s3"))]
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

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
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
        crate::kernel::config::set_ble(on, disc);
        show_toast(if on {
            "Bluetooth ON"
        } else {
            "Bluetooth turned OFF"
        });
    } else if in_rect(x, y, layout.discoverable) {
        let (on, disc) = STATE.with(|s| {
            s.ble_enabled = true;
            s.ble_discoverable = !s.ble_discoverable;
            (s.ble_enabled, s.ble_discoverable)
        });
        #[cfg(feature = "drv-ble-s3")]
        crate::drivers::ble_s3::set_discoverable(disc);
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
        #[cfg(not(feature = "drv-ble-s3"))]
        show_toast("No S3 BLE driver (esp-radio)");
    }
}
