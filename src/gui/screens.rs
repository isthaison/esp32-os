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
            let tw = Canvas::text_width(msg, 1) + 24;
            let tx = (canvas.width() - tw) / 2;
            let ty = TOP_BAR + 8;
            canvas.round_rect(tx, ty, tw, 24, 12, theme::accent_dark());
            canvas.round_rect_stroke(tx, ty, tw, 24, 12, theme::accent());
            canvas.text(tx + 12, ty + 8, msg, 1, theme::text());
        }
    }
}

/// First frame shown before the backlight is switched on.
pub fn splash(canvas: &mut Canvas) {
    let cx = canvas.width() / 2;
    let cy = canvas.height() / 2;
    canvas.fill(theme::bg());
    icons::draw_os_logo(canvas, cx - 44, cy - 94, 88);
    canvas.text_center(cx, cy + 22, "esp32-os", 4, theme::text());
    canvas.text_center(cx, cy + 74, "starting the display ...", 1, theme::text_dim());
}

fn top_bar(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    canvas.fill_rect(0, 0, width, TOP_BAR, theme::chrome());

    // Left: iPhone-style live clock (HH:MM or hh:MM AM/PM)
    let mut clock = FmtBuf::<16>::new();
    match crate::kernel::time::wall_hms() {
        Some((h, m, _)) => crate::kernel::time::format_clock(&mut clock, h, m, None),
        None => {
            let seconds = frame.now_ms / 1000;
            let _ = write!(clock, "{:02}:{:02}", (seconds / 3600) % 24, (seconds / 60) % 60);
        }
    };
    let clk_scale = if width >= 420 { 2 } else { 1 };
    let clk_y = if clk_scale == 2 { 10 } else { 13 };
    canvas.text(MARGIN, clk_y, clock.as_str(), clk_scale, theme::text());

    // Center: iPhone Dynamic Island status pill
    let island_w = if width >= 640 {
        164
    } else if width >= 400 {
        118
    } else {
        86
    };
    let ix = (width - island_w) / 2;
    let iy = 6;
    let ih = 22;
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

    if ringing {
        canvas.text_center(width / 2, iy + 7, "ALARM", 1, theme::rgb(255, 255, 255));
    } else if width >= 640 {
        let mut lbl = FmtBuf::<24>::new();
        let _ = write!(lbl, "esp32-os | {}", BOARD.short_name);
        canvas.text_center(width / 2, iy + 7, lbl.as_str(), 1, theme::text_dim());
    } else {
        canvas.round_rect(ix + 9, iy + 8, 6, 6, 3, theme::accent());
        canvas.text_center(width / 2 + 4, iy + 7, "esp32-os", 1, theme::text_dim());
    }

    // Right: Wi-Fi, Bluetooth, and iOS-style RAM pill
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

    let percent = apps::heap_percent(&frame.heap);
    let mut ram_txt = FmtBuf::<8>::new();
    let _ = write!(ram_txt, "{}%", percent);
    let cap_w = 38;
    let cap_x = width - MARGIN - cap_w;
    canvas.round_rect(cap_x, 8, cap_w, 18, 6, theme::surface_hi());
    canvas.round_rect_stroke(cap_x, 8, cap_w, 18, 6, theme::level_color(percent));
    canvas.text_center(cap_x + cap_w / 2, 13, ram_txt.as_str(), 1, theme::level_color(percent));

    let bx = cap_x - 22;
    icons::draw(canvas, bx, 9, Icon::Bluetooth, 1, bt_col);
    let wx = bx - 22;
    icons::draw(canvas, wx, 9, Icon::Wifi, 1, wifi_col);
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

pub fn shade_geometry(width: i32) -> ShadeLayout {
    let pw = (width - 2 * MARGIN).min(440);
    let px = (width - pw) / 2;
    let py = 14;
    let ph = 306;
    let w2 = (pw - 36) / 2;
    let w3 = (pw - 44) / 3;
    ShadeLayout {
        panel: (px, py, pw, ph),
        wifi: (px + 14, py + 42, w2, 34),
        ble: (px + 14 + w2 + 8, py + 42, w2, 34),
        vol_slider: (px + 14, py + 82, pw - 28, 22),
        vol_down: (px + 14, py + 108, w3, 34),
        vol_up: (px + 14 + w3 + 8, py + 108, w3, 34),
        beep: (px + 14 + 2 * (w3 + 8), py + 108, w3, 34),
        bright_slider: (px + 14, py + 148, pw - 28, 22),
        bright_down: (px + 14, py + 174, w2, 34),
        bright_up: (px + 14 + w2 + 8, py + 174, w2, 34),
        settings: (px + 14, py + 220, w2, 34),
        close: (px + 14 + w2 + 8, py + 220, w2, 34),
    }
}

fn draw_control_shade(canvas: &mut Canvas, frame: &Frame) {
    let layout = shade_geometry(canvas.width());
    let (px, py, pw, ph) = layout.panel;
    canvas.round_rect(px, py, pw, ph, 18, theme::chrome());
    canvas.round_rect_stroke(px, py, pw, ph, 18, theme::accent());

    canvas.text(px + 16, py + 16, "Control Center", 2, theme::text());
    let mut vol_str = FmtBuf::<24>::new();
    let vol = frame.audio_vol.unwrap_or(0);
    let _ = write!(vol_str, "VOL {}% | BRI {}%", vol, frame.brightness);
    canvas.text_right(px + pw - 16, py + 20, vol_str.as_str(), 1, theme::GREEN);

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
