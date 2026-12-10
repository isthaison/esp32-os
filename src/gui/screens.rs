//! Shared GUI chrome (`top_bar`, `footer`, `toast`, `splash`) and [`Frame`] snapshot.
//!
//! Individual screen renderers and touch handlers live under `crate::gui::apps`.

use alloc::vec::Vec;
use core::fmt::Write;

use crate::board::BOARD;
use crate::kernel::executor::TaskInfo;
use crate::kernel::heap::Stats;

use super::Screen;
use super::apps;
use super::canvas::{Canvas, FmtBuf};
use super::components::{self, ButtonStyle};
use super::i18n::{self, Key};
use super::icons::{self, Icon};
use super::theme;

/// Number of heap-usage samples kept for the sparkline.
pub const HISTORY: usize = 48;

pub const MARGIN: i32 = 14;
pub const TOP_BAR: i32 = 34;
pub const FOOTER: i32 = 22;

#[inline]
pub fn top_bar_h(height: i32) -> i32 {
    if height < 240 { 24 } else { TOP_BAR }
}

/// Everything a screen needs to render one frame.
pub struct Frame {
    pub screen: Screen,
    pub width: usize,
    pub height: usize,
    pub now_ms: u64,
    pub heap: Stats,
    pub tasks: Vec<TaskInfo>,
    pub spawned: u64,
    pub alive: usize,
    pub history: [u8; HISTORY],
    pub history_len: usize,
    pub touch_ready: bool,
    pub press_pos: Option<(i32, i32)>,
    pub audio_vol: Option<u8>,
    pub toast_msg: [u8; 36],
    pub toast_len: usize,
    pub reboot_armed: bool,
    pub wifi_enabled: bool,
    pub wifi_scanned: bool,
    pub wifi_kb_open: bool,
    pub wifi_kb_mode: u8,
    pub wifi_selected_ssid: [u8; 32],
    pub wifi_selected_len: usize,
    pub wifi_pass: [u8; 32],
    pub wifi_pass_len: usize,
    pub wifi_scroll: i32,
    pub tasks_scroll: i32,
    pub ble_scroll: i32,
    pub apps_scroll: i32,
    pub settings_scroll: i32,
    pub switcher_scroll: i32,
    pub recent_apps: [Screen; 8],
    pub recent_len: usize,
    pub ble_enabled: bool,
    pub ble_discoverable: bool,
    pub ble_scanned: bool,
    pub control_shade: bool,
    pub brightness: u8,
}

/// Draw the current screen plus the persistent chrome (top bar, footer, toast).
pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    apps::alarm::poll_alarm(frame.now_ms);
    // Keep battery status fresh on battery-powered boards (e.g. LilyGO T-Display-S3).
    if (frame.now_ms / 1000) % 2 == 0 {
        let _ = crate::drivers::power::sample();
    }
    canvas.fill(theme::bg());
    apps::draw(canvas, frame);
    top_bar(canvas, frame);
    footer(canvas, frame);
    if frame.control_shade {
        draw_control_shade(canvas, frame);
    }
    apps::alarm::draw_ringing_overlay(canvas, frame);
    if frame.toast_len > 0 {
        if let Ok(msg) = core::str::from_utf8(&frame.toast_msg[..frame.toast_len]) {
            let max_w = (canvas.width() - 16).max(80);
            let tw = (Canvas::text_width(msg, 1) + 24).min(max_w);
            let tx = (canvas.width() - tw) / 2;
            let ty = top_bar_h(canvas.height()) + 4;
            canvas.round_rect(tx, ty, tw, 22, 11, theme::accent_dark());
            canvas.round_rect_stroke(tx, ty, tw, 22, 11, theme::accent());
            canvas.text_center(canvas.width() / 2, ty + 7, msg, 1, theme::text());
        }
    }
}

/// First frame shown before the backlight is switched on.
pub fn splash(canvas: &mut Canvas) {
    let cx = canvas.width() / 2;
    let cy = canvas.height() / 2;
    let compact = canvas.height() < 240;
    canvas.fill(theme::bg());
    if compact {
        icons::draw_os_logo(canvas, cx - 26, cy - 52, 52);
        canvas.text_center(cx, cy + 8, "esp32-os", 2, theme::text());
        canvas.text_center(cx, cy + 32, "starting...", 1, theme::text_dim());
    } else {
        icons::draw_os_logo(canvas, cx - 44, cy - 94, 88);
        canvas.text_center(cx, cy + 22, "esp32-os", 4, theme::text());
        canvas.text_center(cx, cy + 74, "starting the display ...", 1, theme::text_dim());
    }
}

fn top_bar(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let bar_h = top_bar_h(height);
    canvas.fill_rect(0, 0, width, bar_h, theme::chrome());

    // Left: iPhone-style live clock (HH:MM or hh:MM AM/PM)
    let mut clock = FmtBuf::<16>::new();
    match crate::kernel::time::wall_hms() {
        Some((h, m, _)) => crate::kernel::time::format_clock(&mut clock, h, m, None),
        None => {
            let seconds = frame.now_ms / 1000;
            let _ = write!(clock, "{:02}:{:02}", (seconds / 3600) % 24, (seconds / 60) % 60);
        }
    };
    let clk_scale = if width >= 420 && bar_h >= 30 { 2 } else { 1 };
    let clk_y = (bar_h - 8 * clk_scale) / 2;
    canvas.text(MARGIN, clk_y, clock.as_str(), clk_scale, theme::text());

    // Center: iPhone Dynamic Island status pill
    let island_w = if width >= 640 {
        164
    } else if width >= 400 {
        118
    } else {
        80
    };
    let ih = if bar_h >= 30 { 22 } else { 16 };
    let ix = (width - island_w) / 2;
    let iy = (bar_h - ih) / 2;
    let ringing = apps::alarm::is_ringing();
    let island_bg = if ringing {
        theme::RED
    } else {
        theme::rgb(8, 10, 14)
    };
    canvas.round_rect(ix, iy, island_w, ih, ih / 2, island_bg);
    canvas.round_rect_stroke(
        ix,
        iy,
        island_w,
        ih,
        ih / 2,
        if ringing { theme::rgb(255, 255, 255) } else { theme::border() },
    );

    let text_y = iy + (ih - 8) / 2;
    if ringing {
        canvas.text_center(width / 2, text_y, "ALARM", 1, theme::rgb(255, 255, 255));
    } else if width >= 640 {
        let mut lbl = FmtBuf::<24>::new();
        let _ = write!(lbl, "esp32-os | {}", BOARD.short_name);
        canvas.text_center(width / 2, text_y, lbl.as_str(), 1, theme::text_dim());
    } else {
        canvas.round_rect(ix + 7, iy + (ih - 6) / 2, 6, 6, 3, theme::accent());
        canvas.text_center(width / 2 + 4, text_y, "esp32-os", 1, theme::text_dim());
    }

    // Right: Wi-Fi, Bluetooth, and iPhone-style Battery Icon synced with drivers::power
    #[cfg(feature = "drv-wifi-s3")]
    let wifi_connected =
        crate::drivers::wifi_s3::connect_status() == crate::drivers::wifi_s3::ConnectStatus::Connected;
    #[cfg(not(feature = "drv-wifi-s3"))]
    let wifi_connected = false;

    let wifi_col = if wifi_connected {
        theme::GREEN
    } else if frame.wifi_enabled {
        theme::accent()
    } else {
        theme::text_faint()
    };
    let bt_col = if frame.ble_enabled {
        theme::BLUE
    } else {
        theme::text_faint()
    };

    let pst = crate::drivers::power::status();
    let bat_col = if pst.charging {
        theme::BLUE
    } else if pst.battery_pct >= 50 {
        theme::GREEN
    } else if pst.battery_pct >= 20 {
        theme::AMBER
    } else {
        theme::RED
    };

    // Draw battery icon (body + positive nub + proportional fill)
    let bat_w = 24;
    let bat_h = 12;
    let bat_x = width - MARGIN - bat_w - 2;
    let bat_y = (bar_h - bat_h) / 2;
    canvas.round_rect(bat_x, bat_y, bat_w, bat_h, 3, theme::surface_hi());
    canvas.round_rect_stroke(bat_x, bat_y, bat_w, bat_h, 3, bat_col);
    // Positive terminal nub on right
    canvas.fill_rect(bat_x + bat_w, bat_y + 3, 2, bat_h - 6, bat_col);
    // Proportional fill bar inside battery
    let fill_max = bat_w - 4;
    let fill_w = ((fill_max * pst.battery_pct.min(100) as i32) / 100).max(2);
    canvas.fill_rect(bat_x + 2, bat_y + 2, fill_w, bat_h - 4, bat_col);

    // Show % text to the left of battery icon
    let mut pct_txt = FmtBuf::<8>::new();
    if pst.charging {
        let _ = write!(pct_txt, "+{}%", pst.battery_pct);
    } else {
        let _ = write!(pct_txt, "{}%", pst.battery_pct);
    }
    let pct_x = bat_x - 4;
    canvas.text_right(pct_x, (bar_h - 8) / 2, pct_txt.as_str(), 1, bat_col);

    let pct_w = Canvas::text_width(pct_txt.as_str(), 1);
    let ico_y = (bar_h - 16) / 2;
    let bx = pct_x - pct_w - 20;
    if bx > ix + island_w + 18 {
        icons::draw(canvas, bx, ico_y, Icon::Bluetooth, 1, bt_col);
        let wx = bx - 20;
        if wx > ix + island_w + 4 {
            icons::draw(canvas, wx, ico_y, Icon::Wifi, 1, wifi_col);
        }
    } else if pct_x - pct_w - 18 > ix + island_w + 2 {
        icons::draw(canvas, pct_x - pct_w - 18, ico_y, Icon::Wifi, 1, wifi_col);
    }
}

pub fn footer_dot_step(width: i32) -> i32 {
    if width < 440 {
        10
    } else if width < 640 {
        12
    } else {
        16
    }
}

fn footer(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let y = canvas.height() - FOOTER;
    canvas.fill_rect(0, y, width, FOOTER, theme::bg());

    // Minimal iPhone Home Indicator pill centered at bottom
    let pill_w = (width / 3).clamp(96, 150);
    canvas.round_rect((width - pill_w) / 2, y + 11, pill_w, 5, 2, theme::text_dim());

    // Subtle page indicator dots on the right for wide screens (>= 640px)
    if width >= 640 {
        let step = footer_dot_step(width);
        let mut dot = width - MARGIN - Screen::ALL.len() as i32 * step;
        for screen in Screen::ALL {
            if screen == frame.screen {
                canvas.round_rect(dot, y + 11, 10, 4, 2, theme::accent());
            } else {
                canvas.round_rect(dot + 3, y + 11, 4, 4, 2, theme::text_faint());
            }
            dot += step;
        }
    }
}

pub struct ShadeLayout {
    pub panel: (i32, i32, i32, i32),
    pub wifi: (i32, i32, i32, i32),
    pub ble: (i32, i32, i32, i32),
    pub vol_slider: (i32, i32, i32, i32),
    pub vol_down: (i32, i32, i32, i32),
    pub vol_up: (i32, i32, i32, i32),
    pub beep: (i32, i32, i32, i32),
    pub bright_slider: (i32, i32, i32, i32),
    pub bright_down: (i32, i32, i32, i32),
    pub bright_up: (i32, i32, i32, i32),
    pub settings: (i32, i32, i32, i32),
    pub close: (i32, i32, i32, i32),
}

pub fn shade_geometry(width: i32, height: i32) -> ShadeLayout {
    if height < 240 {
        let pw = (width - 16).max(200);
        let px = (width - pw) / 2;
        let py = 6;
        let ph = (height - 12).clamp(130, 160);
        let lw = (pw - 24) / 2;
        let rx = px + 10 + lw + 6;
        let rw = pw - 16 - lw - 6;
        return ShadeLayout {
            panel: (px, py, pw, ph),
            wifi: (px + 8, py + 28, (lw - 4) / 2, 24),
            ble: (px + 12 + (lw - 4) / 2, py + 28, (lw - 4) / 2, 24),
            vol_slider: (px + 8, py + 58, lw, 18),
            vol_down: (px + 8, py + 82, (lw - 8) / 3, 24),
            vol_up: (px + 12 + (lw - 8) / 3, py + 82, (lw - 8) / 3, 24),
            beep: (px + 16 + 2 * ((lw - 8) / 3), py + 82, (lw - 8) / 3, 24),
            bright_slider: (rx, py + 28, rw, 18),
            bright_down: (rx, py + 52, (rw - 6) / 2, 24),
            bright_up: (rx + (rw - 6) / 2 + 6, py + 52, (rw - 6) / 2, 24),
            settings: (rx, py + 82, (rw - 6) / 2, 24),
            close: (rx + (rw - 6) / 2 + 6, py + 82, (rw - 6) / 2, 24),
        };
    }

    let pw = (width - 2 * MARGIN).min(440);
    let px = (width - pw) / 2;
    let py = 14;
    let ph = (height - 28).min(276);
    let w2 = (pw - 36) / 2;
    let w3 = (pw - 44) / 3;
    let row_h = if ph >= 260 { 34 } else { 28 };
    ShadeLayout {
        panel: (px, py, pw, ph),
        wifi: (px + 14, py + 40, w2, row_h),
        ble: (px + 14 + w2 + 8, py + 40, w2, row_h),
        vol_slider: (px + 14, py + 46 + row_h, pw - 28, 22),
        vol_down: (px + 14, py + 72 + row_h, w3, row_h),
        vol_up: (px + 14 + w3 + 8, py + 72 + row_h, w3, row_h),
        beep: (px + 14 + 2 * (w3 + 8), py + 72 + row_h, w3, row_h),
        bright_slider: (px + 14, py + 78 + 2 * row_h, pw - 28, 22),
        bright_down: (px + 14, py + 104 + 2 * row_h, w2, row_h),
        bright_up: (px + 14 + w2 + 8, py + 104 + 2 * row_h, w2, row_h),
        settings: (px + 14, py + 114 + 3 * row_h, w2, row_h),
        close: (px + 14 + w2 + 8, py + 114 + 3 * row_h, w2, row_h),
    }
}

fn draw_control_shade(canvas: &mut Canvas, frame: &Frame) {
    let layout = shade_geometry(canvas.width(), canvas.height());
    let (px, py, pw, ph) = layout.panel;
    let compact = canvas.height() < 240;
    canvas.round_rect(px, py, pw, ph, 16, theme::chrome());
    canvas.round_rect_stroke(px, py, pw, ph, 16, theme::accent());

    canvas.text(px + 12, py + if compact { 8 } else { 14 }, "Control Center", if compact { 1 } else { 2 }, theme::text());
    let mut vol_str = FmtBuf::<24>::new();
    let vol = frame.audio_vol.unwrap_or(0);
    let _ = write!(vol_str, "VOL {}% | BRI {}%", vol, frame.brightness);
    canvas.text_right(px + pw - 12, py + if compact { 8 } else { 18 }, vol_str.as_str(), 1, theme::GREEN);

    components::button(
        canvas,
        layout.wifi,
        if frame.wifi_enabled { i18n::tr(Key::WifiOn) } else { i18n::tr(Key::WifiOff) },
        ButtonStyle::Toggle(frame.wifi_enabled),
        components::is_pressed(frame.press_pos, layout.wifi, 3),
    );
    components::button(
        canvas,
        layout.ble,
        if frame.ble_enabled { i18n::tr(Key::BleOn) } else { i18n::tr(Key::BleOff) },
        ButtonStyle::Toggle(frame.ble_enabled),
        components::is_pressed(frame.press_pos, layout.ble, 3),
    );

    components::slider(
        canvas,
        layout.vol_slider,
        vol as u32,
        0,
        100,
        theme::BLUE,
        components::is_pressed(frame.press_pos, layout.vol_slider, 10),
    );

    components::button(
        canvas,
        layout.vol_down,
        "VOL -10%",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.vol_down, 3),
    );
    components::button(
        canvas,
        layout.vol_up,
        "VOL +10%",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.vol_up, 3),
    );
    components::button(
        canvas,
        layout.beep,
        "BEEP",
        ButtonStyle::Primary,
        components::is_pressed(frame.press_pos, layout.beep, 3),
    );

    components::slider(
        canvas,
        layout.bright_slider,
        frame.brightness as u32,
        10,
        100,
        theme::AMBER,
        components::is_pressed(frame.press_pos, layout.bright_slider, 10),
    );
    components::button(
        canvas,
        layout.bright_down,
        "BRI -20%",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.bright_down, 3),
    );
    components::button(
        canvas,
        layout.bright_up,
        "BRI +20%",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.bright_up, 3),
    );

    components::button(
        canvas,
        layout.settings,
        i18n::tr(Key::AllControls),
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.settings, 3),
    );
    components::button(
        canvas,
        layout.close,
        i18n::tr(Key::Close),
        ButtonStyle::Danger,
        components::is_pressed(frame.press_pos, layout.close, 3),
    );

    canvas.round_rect(px + (pw - 84) / 2, py + ph - 14, 84, 4, 2, theme::accent());
}
