//! Wi-Fi Settings app: scan networks, scroll AP list, and connect via on-screen keyboard.

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components::{self, ButtonStyle, KeyboardEvent, TextInputProps, TextProps, TextStyle};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::{STATE, in_rect, show_toast};

const COMPACT_CONTROL_W: i32 = 88;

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
    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 4;
        let avail_h = (height - FOOTER - top - 4).max(90);
        let lw = COMPACT_CONTROL_W;
        let rx = MARGIN + lw + 6;
        let rw = (width - rx - MARGIN).max(120);
        let bh = ((avail_h - 14) / 2).clamp(28, 40);
        return Layout {
            toggle: (MARGIN + 4, top + 6, lw - 8, bh),
            scan: (MARGIN + 4, top + 12 + bh, lw - 8, bh),
            list_y: top,
            list_h: avail_h,
            row_y0: top + 24,
            row_h: 22,
            row_step: 25,
            row_x: rx + 6,
            row_w: rw - 12,
        };
    }

    let narrow = width < 640;
    let title_y = super::super::screens::top_bar_h(height) + if narrow { 14 } else { 24 };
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
    if frame.wifi_details_open {
        draw_connection_details(canvas, frame);
        return;
    }

    let width = canvas.width();
    let height = canvas.height();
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
            theme::BLUE,
            false,
        );
        components::card(canvas, rx, top, rw, avail_h, "WI-FI APS", theme::accent(), false);
        components::button(
            canvas,
            layout.toggle,
            if frame.wifi_enabled {
                "WI-FI: ON"
            } else {
                "WI-FI: OFF"
            },
            ButtonStyle::Toggle(frame.wifi_enabled),
            components::is_pressed(frame.press_pos, layout.toggle, 3),
        );
        #[cfg(feature = "drv-wifi-s3")]
        let scanning = crate::drivers::wifi_s3::is_scanning();
        #[cfg(not(feature = "drv-wifi-s3"))]
        let scanning = false;
        components::button(
            canvas,
            layout.scan,
            if scanning { "SCANNING" } else { "SCAN AP" },
            ButtonStyle::Primary,
            components::is_pressed(frame.press_pos, layout.scan, 3),
        );
        let lr = list_rect(width, height);
        #[cfg(feature = "drv-wifi-s3")]
        {
            let (aps, count) = crate::drivers::wifi_s3::aps();
            let mut summary = FmtBuf::<16>::new();
            if scanning {
                let _ = write!(summary, "SCANNING");
            } else if count > 0 {
                let _ = write!(summary, "{} APs", count);
            } else {
                let _ = write!(summary, "READY");
            }
            canvas.text_right(rx + rw - 8, top + 14, summary.as_str(), 1, theme::BLUE);
            if count == 0 {
                let message = if !frame.wifi_enabled {
                    "Wi-Fi disabled"
                } else if scanning {
                    "Scanning..."
                } else if frame.wifi_scanned {
                    "No APs found"
                } else {
                    "Tap SCAN AP"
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
                let connection = crate::drivers::wifi_s3::connection_info();
                components::scroll_list(
                    canvas,
                    lr,
                    count,
                    layout.row_h,
                    layout.row_step - layout.row_h,
                    frame.wifi_scroll,
                    frame.press_pos,
                    |canvas, row_rect, idx, pressed| {
                        let ap = &aps[idx];
                        let mut meta = FmtBuf::<24>::new();
                        let active = crate::drivers::wifi_s3::connect_status()
                            == crate::drivers::wifi_s3::ConnectStatus::Connected
                            && connection.is_some_and(|info| ap.bssid == info.bssid);
                        let _ = write!(meta, "C{} {}dB", ap.channel, ap.rssi);
                        let max_ssid = ((row_rect.2
                            - Canvas::text_width(meta.as_str(), 1)
                            - 24)
                            / 6)
                            .max(8) as usize;
                        let signal_color = if active || ap.rssi >= -65 {
                            theme::GREEN
                        } else if ap.rssi >= -82 {
                            theme::AMBER
                        } else {
                            theme::text_dim()
                        };
                        components::list_row(
                            canvas,
                            row_rect,
                            truncate(ap.ssid_str(), max_ssid),
                            meta.as_str(),
                            signal_color,
                            pressed || active,
                        );
                    },
                );
            }
        }
        return;
    }

    let narrow = width < 640;
    let title_y = super::super::screens::top_bar_h(height) + if narrow { 14 } else { 24 };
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

    let p = theme::current();
    let (badge, badge_col) = if !frame.wifi_enabled {
        ("DISABLED", p.text_dim)
    } else if cfg!(feature = "chip-esp32p4") {
        ("C6 READY", theme::GREEN)
    } else if s3_wifi_ready {
        #[cfg(feature = "drv-wifi-s3")]
        match conn_status {
            crate::drivers::wifi_s3::ConnectStatus::Connecting => ("CONNECTING", theme::AMBER),
            crate::drivers::wifi_s3::ConnectStatus::Connected => ("CONNECTED", theme::GREEN),
            crate::drivers::wifi_s3::ConnectStatus::Disconnecting => {
                ("DISCONNECTING", theme::AMBER)
            }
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
            crate::drivers::wifi_s3::ConnectStatus::Disconnecting if !target.is_empty() => {
                let _ = write!(buf, "Disconnecting from {}...", target);
            }
            crate::drivers::wifi_s3::ConnectStatus::Failed if !target.is_empty() => {
                let _ = write!(buf, "Failed: {} (tap AP to retry)", target);
            }
            _ => {
                let _ = write!(buf, "Tap SCAN, then tap a network");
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
    canvas.text(MARGIN + 16, y0 + 36, status_line.as_str(), 1, p.text_dim);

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
    icons::draw(canvas, layout.scan.0 + 14, layout.scan.1 + 10, Icon::Search, 1, p.accent);

    let list_y = layout.list_y;
    let list_h = layout.list_h;
    components::card(
        canvas,
        MARGIN,
        list_y,
        avail_w,
        list_h,
        "NETWORKS",
        p.accent,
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
                            let active = is_conn
                                && crate::drivers::wifi_s3::connection_info()
                                    .is_some_and(|info| ap.bssid == info.bssid)
                                && !connected.is_empty();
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
                                if active { theme::GREEN } else { p.accent },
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
        #[cfg(all(feature = "chip-esp32p4", not(feature = "drv-wifi-s3")))]
        {
            if crate::drivers::wifi::is_scanning() {
                components::text(canvas, MARGIN + 16, msg_y, "Scanning...", TextProps::new(TextStyle::Accent));
            } else {
                let (aps, count) = crate::drivers::wifi::aps();
                if count == 0 {
                    components::text(
                        canvas,
                        MARGIN + 16,
                        msg_y,
                        if frame.wifi_scanned { "No APs found" } else { "Tap SCAN AP" },
                        TextProps::new(TextStyle::Muted),
                    );
                } else {
                    let rect = list_rect(width, canvas.height());
                    let max_ssid = ((layout.row_w - 158) / 6).max(10) as usize;
                    let is_conn = crate::drivers::wifi::connect_status()
                        == crate::drivers::wifi::ConnectStatus::Connected;
                    let conn_info = crate::drivers::wifi::connection_info();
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
                            let active = is_conn
                                && conn_info.is_some_and(|info| ap.bssid == info.bssid);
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
                                if active { theme::GREEN } else { p.accent },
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
        #[cfg(not(any(feature = "drv-wifi-s3", feature = "chip-esp32p4")))]
        {
            canvas.text(MARGIN + 16, msg_y, "No Wi-Fi driver linked for this board.", 1, theme::AMBER);
        }
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let kb_state = STATE.with(|s| (s.wifi_kb_open, s.wifi_kb_mode));
    if kb_state.0 {
        kb_touch(x, y, width, height, kb_state.1);
        return;
    }
    if STATE.with(|s| s.wifi_details_open) {
        let (back, disconnect) = details_buttons(width, height);
        if in_rect(x, y, back) {
            STATE.with(|s| s.wifi_details_open = false);
        } else if in_rect(x, y, disconnect) {
            #[cfg(feature = "drv-wifi-s3")]
            if crate::drivers::wifi_s3::request_disconnect() {
                STATE.with(|s| s.wifi_details_open = false);
                show_toast("Disconnecting from Wi-Fi...");
            } else {
                show_toast("Wi-Fi is not connected");
            }
            #[cfg(not(feature = "drv-wifi-s3"))]
            show_toast("Wi-Fi disconnect is unavailable");
        }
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
        crate::kernel::config::set_wifi_enabled(on);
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
            match crate::drivers::wifi::scan(crate::drivers::wifi::MAX_APS as u32) {
                Ok(_) => show_toast("Wi-Fi scan complete"),
                Err(reason) => {
                    STATE.with(|s| s.wifi_scanned = false);
                    show_toast(reason);
                }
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

    #[cfg(feature = "chip-esp32p4")]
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
                let (aps, count) = crate::drivers::wifi::aps();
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
                    let active = crate::drivers::wifi_s3::connect_status()
                        == crate::drivers::wifi_s3::ConnectStatus::Connected
                        && crate::drivers::wifi_s3::connection_info()
                            .is_some_and(|info| ap.bssid == info.bssid);
                    if active {
                        STATE.with(|s| s.wifi_details_open = true);
                        return;
                    }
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

fn details_buttons(width: i32, height: i32) -> ((i32, i32, i32, i32), (i32, i32, i32, i32)) {
    let compact = height < 240;
    let button_h = if compact { 20 } else { 30 };
    let gap = if compact { 8 } else { 12 };
    let button_w = (width - 2 * MARGIN - gap) / 2;
    let y = height - FOOTER - button_h - if compact { 4 } else { 12 };
    (
        (MARGIN, y, button_w, button_h),
        (MARGIN + button_w + gap, y, button_w, button_h),
    )
}

fn draw_connection_details(canvas: &mut Canvas, _frame: &Frame) {
    #[cfg(not(feature = "drv-wifi-s3"))]
    let _ = (canvas, _frame);

    #[cfg(feature = "drv-wifi-s3")]
    {
        let frame = _frame;
        let width = canvas.width();
        let height = canvas.height();
        let compact = height < 240;
        let top = super::super::screens::top_bar_h(height);
        let title_y = top + if compact { 4 } else { 14 };
        let (back, disconnect) = details_buttons(width, height);
        let panel_y = title_y + if compact { 16 } else { 26 };
        let panel_bottom = back.1 - if compact { 4 } else { 8 };
        let panel_h = (panel_bottom - panel_y).max(44);
        canvas.round_rect(
            MARGIN,
            panel_y,
            width - 2 * MARGIN,
            panel_h,
            12,
            theme::surface(),
        );
        canvas.round_rect_stroke(
            MARGIN,
            panel_y,
            width - 2 * MARGIN,
            panel_h,
            12,
            theme::accent(),
        );
        canvas.text(
            MARGIN + 12,
            title_y + 2,
            "Wi-Fi details",
            if compact { 1 } else { 2 },
            theme::accent(),
        );

        let row_h = if compact { 11 } else { 18 };
        let row_x = MARGIN + 12;
        let row_y = panel_y + if compact { 6 } else { 12 };
        let value_x = row_x + if compact { 62 } else { 105 };
        let max_chars = ((width - MARGIN - value_x - 8) / 6).max(8) as usize;
        if let Some(info) = crate::drivers::wifi_s3::connection_info() {
            let ssid = core::str::from_utf8(&info.ssid[..info.ssid_len as usize]).unwrap_or("");
            let mut bssid = FmtBuf::<20>::new();
            let _ = write!(
                bssid,
                "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                info.bssid[0],
                info.bssid[1],
                info.bssid[2],
                info.bssid[3],
                info.bssid[4],
                info.bssid[5]
            );
            let mut channel = FmtBuf::<12>::new();
            let _ = write!(channel, "{}", info.channel);
            let mut rssi = FmtBuf::<12>::new();
            match info.rssi {
                Some(value) => {
                    let _ = write!(rssi, "{} dBm", value);
                }
                None => {
                    let _ = write!(rssi, "Unknown");
                }
            }
            let mut auth = FmtBuf::<24>::new();
            let _ = write!(auth, "{:?}", info.auth);
            let mut ip = FmtBuf::<20>::new();
            match crate::drivers::net_s3::ip_addr() {
                Some(address) => {
                    let _ = write!(
                        ip,
                        "{}.{}.{}.{}",
                        address[0], address[1], address[2], address[3]
                    );
                }
                None => {
                    let _ = write!(ip, "DHCP pending");
                }
            }
            draw_detail_row(
                canvas,
                row_x,
                row_y,
                "SSID",
                truncate(ssid, max_chars),
                compact,
            );
            draw_detail_row(
                canvas,
                row_x,
                row_y + row_h,
                "BSSID",
                bssid.as_str(),
                compact,
            );
            draw_detail_row(
                canvas,
                row_x,
                row_y + 2 * row_h,
                "Channel",
                channel.as_str(),
                compact,
            );
            draw_detail_row(
                canvas,
                row_x,
                row_y + 3 * row_h,
                "Signal",
                rssi.as_str(),
                compact,
            );
            draw_detail_row(
                canvas,
                row_x,
                row_y + 4 * row_h,
                "Security",
                truncate(auth.as_str(), max_chars),
                compact,
            );
            draw_detail_row(canvas, row_x, row_y + 5 * row_h, "IP", ip.as_str(), compact);
        } else {
            canvas.text(
                row_x,
                row_y,
                "Connection details unavailable",
                1,
                theme::text_dim(),
            );
        }
        components::button(
            canvas,
            back,
            "BACK",
            ButtonStyle::Secondary,
            components::is_pressed(frame.press_pos, back, 3),
        );
        components::button(
            canvas,
            disconnect,
            "DISCONNECT",
            ButtonStyle::Danger,
            components::is_pressed(frame.press_pos, disconnect, 3),
        );
    }
}

#[cfg(feature = "drv-wifi-s3")]
fn draw_detail_row(canvas: &mut Canvas, x: i32, y: i32, label: &str, value: &str, compact: bool) {
    canvas.text(x, y, label, 1, theme::text_dim());
    canvas.text(
        x + if compact { 62 } else { 105 },
        y,
        value,
        1,
        theme::text(),
    );
}

fn kb_cancel_rect(width: i32, height: i32) -> (i32, i32, i32, i32) {
    let compact = height < 240;
    let top = super::super::screens::top_bar_h(height) + if compact { 2 } else { 10 };
    let w = if compact { 58 } else { 76 };
    let h = if compact { 20 } else { 26 };
    (width - MARGIN - w, top, w, h)
}

fn draw_keyboard(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let p = theme::current();
    let compact = height < 240;
    let top = super::super::screens::top_bar_h(height);
    let ssid = core::str::from_utf8(&frame.wifi_selected_ssid[..frame.wifi_selected_len])
        .unwrap_or("Network");

    let mut hdr = FmtBuf::<40>::new();
    let _ = write!(hdr, "Join: {}", ssid);
    icons::draw(canvas, MARGIN, top + if compact { 4 } else { 13 }, Icon::Lock, 1, p.accent);
    canvas.text(
        MARGIN + 22,
        top + if compact { 4 } else { 14 },
        truncate(hdr.as_str(), ((width - 2 * MARGIN - 80) / (if compact { 6 } else { 12 })).max(8) as usize),
        if compact { 1 } else { 2 },
        p.text,
    );
    components::button(
        canvas,
        kb_cancel_rect(width, height),
        "CANCEL",
        ButtonStyle::Danger,
        components::is_pressed(frame.press_pos, kb_cancel_rect(width, height), 4),
    );

    let (kb_top, kb_bottom) = if compact {
        (top + 26, height - FOOTER - 2)
    } else {
        let box_rect = (MARGIN, top + 44, width - 2 * MARGIN, 34);
        let pass = core::str::from_utf8(&frame.wifi_pass[..frame.wifi_pass_len]).unwrap_or("");
        components::text_input(
            canvas,
            box_rect,
            TextInputProps {
                value: pass,
                placeholder: "Password (or type via UART kbd)",
                focused: true,
                masked: false,
                pressed: components::is_pressed(frame.press_pos, box_rect, 2),
                now_ms: frame.now_ms,
            },
        );
        (top + 88, height - FOOTER - 12)
    };

    components::keyboard(
        canvas,
        width,
        kb_top,
        kb_bottom,
        MARGIN,
        frame.wifi_kb_mode,
        "JOIN",
        frame.press_pos,
    );
}

pub fn on_keyboard_event(ev: KeyboardEvent) {
    match ev {
        KeyboardEvent::Mode(m) => STATE.with(|s| s.wifi_kb_mode = m),
        KeyboardEvent::Backspace => STATE.with(|s| {
            if s.wifi_pass_len > 0 {
                s.wifi_pass_len -= 1;
                s.wifi_pass[s.wifi_pass_len] = 0;
            }
        }),
        KeyboardEvent::Char(b) => STATE.with(|s| {
            if s.wifi_pass_len < s.wifi_pass.len() {
                s.wifi_pass[s.wifi_pass_len] = b;
                s.wifi_pass_len += 1;
            }
        }),
        KeyboardEvent::Submit => {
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
            #[cfg(all(feature = "chip-esp32p4", not(feature = "drv-wifi-s3")))]
            {
                crate::kernel::config::set_wifi_credentials(ssid, pass);
                match crate::drivers::wifi::connect(ssid, pass) {
                    Ok(()) => show_toast("Connected to Wi-Fi!"),
                    Err(e) => show_toast(e),
                }
            }
            #[cfg(not(any(feature = "drv-wifi-s3", feature = "chip-esp32p4")))]
            {
                let _ = (ssid, pass);
                show_toast("No Wi-Fi driver linked");
            }
        }
    }
}

fn kb_touch(x: i32, y: i32, width: i32, height: i32, mode: u8) {
    if in_rect(x, y, kb_cancel_rect(width, height)) {
        STATE.with(|s| s.wifi_kb_open = false);
        return;
    }

    let compact = height < 240;
    let top = super::super::screens::top_bar_h(height);
    let kb_top = if compact { top + 26 } else { top + 88 };
    if let Some(ev) = components::keyboard_touch(
        x,
        y,
        width,
        kb_top,
        height - FOOTER - if compact { 2 } else { 12 },
        MARGIN,
        mode,
        "JOIN",
    ) {
        on_keyboard_event(ev);
    }
}
