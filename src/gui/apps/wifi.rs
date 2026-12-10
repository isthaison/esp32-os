//! Wi-Fi Settings app: scan networks, scroll AP list, and connect via on-screen keyboard.

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components::{self, ButtonStyle, TextInputProps, TextProps, TextStyle};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN, TOP_BAR};
use super::super::theme;
use super::super::{STATE, in_rect, show_toast};

pub struct Layout {
    pub toggle: (i32, i32, i32, i32),
    pub scan: (i32, i32, i32, i32),
    pub list_y: i32,
    pub list_h: i32,
    pub row_y0: i32,
    pub row_h: i32,
    pub row_step: i32,
    pub row_x: i32,
    pub row_w: i32,
}

pub fn geometry(width: i32, height: i32) -> Layout {
    let narrow = width < 640;
    let title_y = TOP_BAR + if narrow { 14 } else { 24 };
    let y0 = title_y + if narrow { 42 } else { 58 };
    let avail_w = width - 2 * MARGIN;
    let card_h = if narrow { 106 } else { 120 };
    let btn_y = y0 + if narrow { 56 } else { 66 };
    let btn_w = (avail_w - 40) / 2;
    let list_y = y0 + card_h + 12;
    let list_h = height - FOOTER - 14 - list_y;
    Layout {
        toggle: (MARGIN + 14, btn_y, btn_w, 36),
        scan: (MARGIN + 14 + btn_w + 12, btn_y, btn_w, 36),
        list_y,
        list_h,
        row_y0: list_y + 34,
        row_h: 22,
        row_step: 25,
        row_x: MARGIN + 12,
        row_w: avail_w - 24,
    }
}

pub fn list_rect(width: i32, height: i32) -> (i32, i32, i32, i32) {
    let layout = geometry(width, height);
    let view_h = (layout.list_y + layout.list_h - layout.row_y0 - 8).max(layout.row_h);
    (layout.row_x, layout.row_y0, layout.row_w, view_h)
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    if frame.wifi_kb_open {
        draw_keyboard(canvas, frame);
        return;
    }

    let width = canvas.width();
    let narrow = width < 640;
    let title_y = TOP_BAR + if narrow { 14 } else { 24 };
    components::screen_header(
        canvas,
        MARGIN,
        title_y,
        "Wi-Fi",
        "WLAN & networks",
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
        "WI-FI ADAPTER (STA)",
        theme::BLUE,
        false,
    );
    #[cfg(feature = "drv-wifi-s3")]
    let (s3_wifi_ready, conn_status, conn_ssid) = (
        crate::drivers::wifi_s3::is_ready(),
        crate::drivers::wifi_s3::connect_status(),
        crate::drivers::wifi_s3::connected_ssid(),
    );
    #[cfg(not(feature = "drv-wifi-s3"))]
    let (s3_wifi_ready, conn_status, conn_ssid) = (false, (), ([0u8; 32], 0usize));

    let (badge, badge_col) = if !frame.wifi_enabled {
        ("DISABLED", theme::TEXT_DIM)
    } else if cfg!(feature = "chip-esp32p4") {
        ("C6 READY", theme::GREEN)
    } else if s3_wifi_ready {
        #[cfg(feature = "drv-wifi-s3")]
        match conn_status {
            crate::drivers::wifi_s3::ConnectStatus::Connecting => ("CONNECTING", theme::AMBER),
            crate::drivers::wifi_s3::ConnectStatus::Connected => ("CONNECTED", theme::GREEN),
            crate::drivers::wifi_s3::ConnectStatus::Failed => ("CONN FAILED", theme::RED),
            crate::drivers::wifi_s3::ConnectStatus::Idle => ("S3 READY", theme::GREEN),
        }
        #[cfg(not(feature = "drv-wifi-s3"))]
        ("S3 READY", theme::GREEN)
    } else {
        ("NO DRIVER", theme::AMBER)
    };
    canvas.text_right(MARGIN + avail_w - 16, y0 + 14, badge, 1, badge_col);

    #[cfg(feature = "drv-wifi-s3")]
    let status_line = {
        let mut buf = FmtBuf::<44>::new();
        let target = core::str::from_utf8(&conn_ssid.0[..conn_ssid.1]).unwrap_or("");
        match conn_status {
            crate::drivers::wifi_s3::ConnectStatus::Connected if !target.is_empty() => {
                let _ = write!(buf, "Connected: {}", target);
            }
            crate::drivers::wifi_s3::ConnectStatus::Connecting if !target.is_empty() => {
                let _ = write!(buf, "Connecting to {}...", target);
            }
            crate::drivers::wifi_s3::ConnectStatus::Failed if !target.is_empty() => {
                let _ = write!(buf, "Failed: {} (tap AP to retry)", target);
            }
            _ => {
                let _ = write!(buf, "Tap SCAN AP, then tap a network to join");
            }
        }
        buf
    };
    #[cfg(not(feature = "drv-wifi-s3"))]
    let status_line = {
        let _ = (conn_ssid, conn_status);
        let mut buf = FmtBuf::<44>::new();
        let _ = write!(
            buf,
            "{}",
            if cfg!(feature = "chip-esp32p4") {
                "Backend: ESP32-C6 over SDIO"
            } else {
                "Backend: Wi-Fi driver unavailable"
            }
        );
        buf
    };
    canvas.text(MARGIN + 16, y0 + 36, status_line.as_str(), 1, theme::TEXT_DIM);

    let t_lbl = if frame.wifi_enabled { "WI-FI: ON" } else { "WI-FI: OFF" };
    components::button(
        canvas,
        layout.toggle,
        t_lbl,
        ButtonStyle::Toggle(frame.wifi_enabled),
        components::is_pressed(frame.press_pos, layout.toggle, 4),
    );
    components::button(
        canvas,
        layout.scan,
        "SCAN",
        ButtonStyle::Primary,
        components::is_pressed(frame.press_pos, layout.scan, 4),
    );
    icons::draw(canvas, layout.scan.0 + 14, layout.scan.1 + 10, Icon::Search, 1, theme::ACCENT);

    let list_y = layout.list_y;
    let list_h = layout.list_h;
    components::card(
        canvas,
        MARGIN,
        list_y,
        avail_w,
        list_h,
        "NETWORKS",
        theme::ACCENT,
        false,
    );
    let msg_y = layout.row_y0 + 4;
    if !frame.wifi_enabled {
        components::text(canvas, MARGIN + 16, msg_y, "Wi-Fi disabled", TextProps::new(TextStyle::Muted));
    } else {
        #[cfg(feature = "drv-wifi-s3")]
        {
            if crate::drivers::wifi_s3::is_scanning() {
                components::text(canvas, MARGIN + 16, msg_y, "Scanning...", TextProps::new(TextStyle::Accent));
            } else {
                let (aps, count) = crate::drivers::wifi_s3::aps();
                if count == 0 {
                    components::text(
                        canvas,
                        MARGIN + 16,
                        msg_y,
                        if frame.wifi_scanned { "No APs found" } else { "Tap SCAN" },
                        TextProps::new(TextStyle::Muted),
                    );
                } else {
                    let rect = list_rect(width, canvas.height());
                    let max_ssid = ((layout.row_w - 158) / 6).max(10) as usize;
                    let connected = core::str::from_utf8(&conn_ssid.0[..conn_ssid.1]).unwrap_or("");
                    let is_conn = conn_status == crate::drivers::wifi_s3::ConnectStatus::Connected;
                    components::scroll_list(
                        canvas,
                        rect,
                        count,
                        layout.row_h,
                        layout.row_step - layout.row_h,
                        frame.wifi_scroll,
                        frame.press_pos,
                        |canvas, row_rect, idx, pressed| {
                            let ap = &aps[idx];
                            let mut meta = FmtBuf::<24>::new();
                            let active = is_conn && !connected.is_empty() && ap.ssid_str() == connected;
                            if active {
                                let _ = write!(meta, "{:4}dBm OK", ap.rssi);
                            } else {
                                let _ = write!(meta, "ch{:2} {:4}dBm", ap.channel, ap.rssi);
                            }
                            components::list_row(
                                canvas,
                                row_rect,
                                truncate(ap.ssid_str(), max_ssid),
                                meta.as_str(),
                                if active { theme::GREEN } else { theme::ACCENT },
                                pressed,
                            );
                            if active {
                                icons::draw(canvas, row_rect.0 + row_rect.2 - 86, row_rect.1 + 3, Icon::Check, 1, theme::GREEN);
                            }
                        },
                    );
                }
            }
        }
        #[cfg(not(feature = "drv-wifi-s3"))]
        {
            if !frame.wifi_scanned {
                canvas.text(MARGIN + 16, msg_y, "Tap SCAN AP to search nearby networks.", 1, theme::TEXT_DIM);
            } else if cfg!(feature = "chip-esp32p4") {
                canvas.text(MARGIN + 16, msg_y, "Scan completed via C6 SDIO.", 1, theme::GREEN);
            } else {
                canvas.text(MARGIN + 16, msg_y, "No Wi-Fi driver linked for this board.", 1, theme::AMBER);
            }
        }
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let kb_state = STATE.with(|s| (s.wifi_kb_open, s.wifi_kb_mode));
    if kb_state.0 {
        kb_touch(x, y, width, height, kb_state.1);
        return;
    }

    let layout = geometry(width, height);
    if in_rect(x, y, layout.toggle) {
        let on = STATE.with(|s| {
            s.wifi_enabled = !s.wifi_enabled;
            if !s.wifi_enabled {
                s.wifi_scanned = false;
            }
            s.wifi_enabled
        });
        if on {
            #[cfg(feature = "chip-esp32p4")]
            {
                let _ = crate::drivers::wifi::start_sta();
                show_toast("Wi-Fi STA enabled (C6)");
            }
            #[cfg(feature = "drv-wifi-s3")]
            show_toast(if crate::drivers::wifi_s3::is_ready() {
                "Wi-Fi STA enabled"
            } else {
                "Wi-Fi driver unavailable"
            });
            #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
            show_toast("Wi-Fi ON (no radio driver)");
        } else {
            show_toast("Wi-Fi turned OFF");
        }
        return;
    }

    if in_rect(x, y, layout.scan) {
        STATE.with(|s| {
            s.wifi_enabled = true;
            s.wifi_scanned = true;
            s.wifi_scroll = 0;
        });
        #[cfg(feature = "chip-esp32p4")]
        {
            let _ = crate::drivers::wifi::start_sta();
            match crate::drivers::wifi::scan(4) {
                Ok(_) => show_toast("Wi-Fi scan complete"),
                Err(_) => show_toast("Wi-Fi scan failed"),
            }
        }
        #[cfg(feature = "drv-wifi-s3")]
        {
            if crate::drivers::wifi_s3::request_scan() {
                show_toast("Scanning Wi-Fi networks...");
            } else {
                show_toast("Wi-Fi driver not ready");
            }
        }
        #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
        show_toast("No Wi-Fi driver linked");
        return;
    }

    #[cfg(feature = "drv-wifi-s3")]
    if x >= layout.row_x
        && x < layout.row_x + layout.row_w
        && y >= layout.row_y0
        && y < layout.list_y + layout.list_h
    {
        let scroll = STATE.with(|s| s.wifi_scroll);
        let offset = y - layout.row_y0 + scroll;
        if offset >= 0 {
            let idx = (offset / layout.row_step) as usize;
            let row_rem = offset % layout.row_step;
            if row_rem <= layout.row_h {
                let (aps, count) = crate::drivers::wifi_s3::aps();
                if idx < count && aps[idx].ssid_len > 0 {
                    let ap = aps[idx];
                    STATE.with(|s| {
                        s.wifi_selected_ssid = ap.ssid;
                        s.wifi_selected_len = ap.ssid_len as usize;
                        s.wifi_pass = [0; 32];
                        s.wifi_pass_len = 0;
                        s.wifi_kb_mode = 0;
                        s.wifi_kb_open = true;
                    });
                }
            }
        }
    }
}

fn kb_rows(mode: u8) -> [&'static [&'static str]; 3] {
    match mode {
        1 => [
            &["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P"],
            &["A", "S", "D", "F", "G", "H", "J", "K", "L"],
            &["low", "Z", "X", "C", "V", "B", "N", "M", "DEL"],
        ],
        2 => [
            &["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"],
            &["!", "@", "#", "$", "%", "^", "&", "*", "(", ")"],
            &["_", "-", "+", "=", "/", ":", ";", "?", ".", ","],
        ],
        _ => [
            &["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
            &["a", "s", "d", "f", "g", "h", "j", "k", "l"],
            &["CAP", "z", "x", "c", "v", "b", "n", "m", "DEL"],
        ],
    }
}

fn kb_start_y() -> i32 {
    TOP_BAR + 88
}

fn kb_key_h(height: i32) -> i32 {
    ((height - FOOTER - 12 - kb_start_y() - 18) / 4).clamp(40, 56)
}

fn kb_row_step(height: i32) -> i32 {
    kb_key_h(height) + 6
}

fn kb_cancel_rect(width: i32) -> (i32, i32, i32, i32) {
    (width - MARGIN - 76, TOP_BAR + 10, 76, 26)
}

fn kb_row_key_rect(width: i32, height: i32, row: usize, col: usize, count: usize) -> (i32, i32, i32, i32) {
    let gap = 4;
    let avail = width - 2 * MARGIN;
    let key_w = (avail - gap * (count as i32 - 1)) / count as i32;
    let total_w = key_w * count as i32 + gap * (count as i32 - 1);
    let x0 = (width - total_w) / 2;
    let y = kb_start_y() + row as i32 * kb_row_step(height);
    (x0 + col as i32 * (key_w + gap), y, key_w, kb_key_h(height))
}

fn kb_bottom_row(width: i32, height: i32, mode: u8) -> [(i32, i32, i32, i32, &'static str); 4] {
    let y = kb_start_y() + 3 * kb_row_step(height);
    let h = kb_key_h(height);
    let avail = width - 2 * MARGIN;
    let gap = 6;
    let w_mode = 76;
    let w_join = 112;
    let w_dot = 46;
    let w_mid = (avail - w_mode - w_join - w_dot - 3 * gap).max(60);
    let x0 = MARGIN;
    let x1 = x0 + w_mode + gap;
    let x2 = x1 + w_mid + gap;
    let x3 = x2 + w_dot + gap;
    let mode_lbl = if mode == 2 { "abc" } else { "123" };
    let mid_lbl = if mode == 2 { "DEL" } else { "SPACE" };
    let dot_lbl = if mode == 1 { "-" } else { "." };
    [
        (x0, y, w_mode, h, mode_lbl),
        (x1, y, w_mid, h, mid_lbl),
        (x2, y, w_dot, h, dot_lbl),
        (x3, y, w_join, h, "JOIN"),
    ]
}

fn draw_keyboard(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let ssid = core::str::from_utf8(&frame.wifi_selected_ssid[..frame.wifi_selected_len])
        .unwrap_or("Network");

    let mut hdr = FmtBuf::<40>::new();
    let _ = write!(hdr, "Join: {}", ssid);
    icons::draw(canvas, MARGIN, TOP_BAR + 13, Icon::Lock, 1, theme::ACCENT);
    canvas.text(MARGIN + 22, TOP_BAR + 14, hdr.as_str(), 2, theme::TEXT);
    components::button(
        canvas,
        kb_cancel_rect(width),
        "CANCEL",
        ButtonStyle::Danger,
        components::is_pressed(frame.press_pos, kb_cancel_rect(width), 4),
    );

    let box_rect = (MARGIN, TOP_BAR + 44, width - 2 * MARGIN, 34);
    let pass = core::str::from_utf8(&frame.wifi_pass[..frame.wifi_pass_len]).unwrap_or("");
    components::text_input(
        canvas,
        box_rect,
        TextInputProps {
            value: pass,
            placeholder: "Password (empty = Open)",
            focused: true,
            masked: false,
            pressed: components::is_pressed(frame.press_pos, box_rect, 2),
            now_ms: frame.now_ms,
        },
    );

    let rows = kb_rows(frame.wifi_kb_mode);
    for (r_idx, row) in rows.iter().enumerate() {
        let count = row.len();
        for (c_idx, label) in row.iter().enumerate() {
            let rect = kb_row_key_rect(width, height, r_idx, c_idx, count);
            let style = if *label == "DEL" {
                ButtonStyle::Danger
            } else if *label == "CAP" || *label == "low" {
                ButtonStyle::Primary
            } else {
                ButtonStyle::Secondary
            };
            components::button(
                canvas,
                rect,
                label,
                style,
                components::is_pressed(frame.press_pos, rect, 2),
            );
        }
    }

    for (x, y, w, h, label) in kb_bottom_row(width, height, frame.wifi_kb_mode) {
        let style = if label == "JOIN" {
            ButtonStyle::Success
        } else if label == "DEL" {
            ButtonStyle::Danger
        } else {
            ButtonStyle::Secondary
        };
        components::button(
            canvas,
            (x, y, w, h),
            label,
            style,
            components::is_pressed(frame.press_pos, (x, y, w, h), 2),
        );
    }
}

fn push_pass_byte(b: u8) {
    STATE.with(|s| {
        if s.wifi_pass_len < s.wifi_pass.len() {
            s.wifi_pass[s.wifi_pass_len] = b;
            s.wifi_pass_len += 1;
        }
    });
}

fn handle_kb_label(label: &str) {
    match label {
        "CAP" => STATE.with(|s| s.wifi_kb_mode = 1),
        "low" | "abc" => STATE.with(|s| s.wifi_kb_mode = 0),
        "123" => STATE.with(|s| s.wifi_kb_mode = 2),
        "DEL" => STATE.with(|s| {
            if s.wifi_pass_len > 0 {
                s.wifi_pass_len -= 1;
                s.wifi_pass[s.wifi_pass_len] = 0;
            }
        }),
        "SPACE" => push_pass_byte(b' '),
        "JOIN" => {
            let (ssid_buf, slen, pass_buf, plen) = STATE.with(|s| {
                s.wifi_kb_open = false;
                (
                    s.wifi_selected_ssid,
                    s.wifi_selected_len,
                    s.wifi_pass,
                    s.wifi_pass_len,
                )
            });
            let ssid = core::str::from_utf8(&ssid_buf[..slen]).unwrap_or("");
            let pass = core::str::from_utf8(&pass_buf[..plen]).unwrap_or("");
            #[cfg(feature = "drv-wifi-s3")]
            {
                if crate::drivers::wifi_s3::request_connect(ssid, pass) {
                    show_toast("Connecting to Wi-Fi...");
                } else {
                    show_toast("Invalid SSID/password");
                }
            }
            #[cfg(not(feature = "drv-wifi-s3"))]
            {
                let _ = (ssid, pass);
                show_toast("No S3 Wi-Fi driver");
            }
        }
        other => {
            if let Some(&b) = other.as_bytes().first() {
                push_pass_byte(b);
            }
        }
    }
}

fn kb_touch(x: i32, y: i32, width: i32, height: i32, mode: u8) {
    if in_rect(x, y, kb_cancel_rect(width)) {
        STATE.with(|s| s.wifi_kb_open = false);
        return;
    }

    for (r_idx, row) in kb_rows(mode).iter().enumerate() {
        let count = row.len();
        for (c_idx, label) in row.iter().enumerate() {
            let rect = kb_row_key_rect(width, height, r_idx, c_idx, count);
            if in_rect(x, y, rect) {
                handle_kb_label(label);
                return;
            }
        }
    }

    for (kx, ky, kw, kh, label) in kb_bottom_row(width, height, mode) {
        if in_rect(x, y, (kx, ky, kw, kh)) {
            handle_kb_label(label);
            return;
        }
    }
}
