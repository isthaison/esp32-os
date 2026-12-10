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

pub const MARGIN: i32 = 20;
pub const TOP_BAR: i32 = 64;
pub const FOOTER: i32 = 40;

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
    pub ble_enabled: bool,
    pub ble_discoverable: bool,
    pub ble_scanned: bool,
    pub control_shade: bool,
    pub brightness: u8,
}

/// Draw the current screen plus the persistent chrome (top bar, footer, toast).
pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    canvas.fill(theme::bg());
    apps::draw(canvas, frame);
    top_bar(canvas, frame);
    footer(canvas, frame);
    if frame.control_shade {
        draw_control_shade(canvas, frame);
    }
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
    canvas.hline(0, TOP_BAR - 1, width, theme::border());

    let span = width as u64 + 200;
    let phase = (frame.now_ms / 12 % span) as i32 - 100;
    canvas.hline(phase, 0, 110, theme::accent());
    canvas.hline(phase + 8, 0, 56, theme::accent_dark());

    icons::draw_os_logo(canvas, MARGIN, 18, 32);

    canvas.text(MARGIN + 44, 18, "esp32-os", 2, theme::text());
    canvas.text(MARGIN + 44, 40, BOARD.short_name, 1, theme::text_dim());

    if width >= 640 {
        canvas.text_center(width / 2, 20, BOARD.chip, 1, theme::text_dim());
        let panel_desc = if cfg!(feature = "chip-esp32p4") {
            "MIPI-DSI 2-lane"
        } else {
            "RGB565 LCD_CAM"
        };
        canvas.text_center(width / 2, 34, panel_desc, 1, theme::text_faint());
    }

    // Status icons: Wi-Fi signal bars & Bluetooth indicator.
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
    let wx = width - MARGIN - 246;
    icons::draw(canvas, wx, 22, Icon::Wifi, 1, wifi_col);

    let bt_col = if frame.ble_enabled {
        theme::BLUE
    } else {
        theme::text_faint()
    };
    let bx = width - MARGIN - 216;
    canvas.round_rect(bx, 18, 22, 22, 6, theme::surface_hi());
    canvas.round_rect_stroke(bx, 18, 22, 22, 6, bt_col);
    icons::draw(canvas, bx + 3, 21, Icon::Bluetooth, 1, bt_col);

    let percent = apps::heap_percent(&frame.heap);
    let mut value = FmtBuf::<8>::new();
    let _ = write!(value, "{}%", percent);
    canvas.text_right(
        width - MARGIN - 134,
        14,
        value.as_str(),
        2,
        theme::level_color(percent),
    );
    canvas.text_right(width - MARGIN - 134, 38, "HEAP", 1, theme::text_faint());

    let mut clock = FmtBuf::<16>::new();
    let (h, m, s, lbl, lbl_col) = match crate::kernel::time::wall_hms() {
        Some((h, m, s)) => (h, m, s, "TIME", theme::accent()),
        None => {
            let seconds = frame.now_ms / 1000;
            (
                ((seconds / 3600) % 24) as u8,
                ((seconds / 60) % 60) as u8,
                (seconds % 60) as u8,
                "UPTIME",
                theme::text_faint(),
            )
        }
    };
    let _ = write!(clock, "{:02}:{:02}:{:02}", h, m, s);
    canvas.text_right(width - MARGIN, 14, clock.as_str(), 2, theme::text());
    canvas.text_right(width - MARGIN, 38, lbl, 1, lbl_col);
}

fn footer(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let y = canvas.height() - FOOTER;
    canvas.fill_rect(0, y, width, FOOTER, theme::chrome());
    canvas.hline(0, y, width, theme::border());

    let key = theme::accent();
    let hint = theme::text_dim();

    let mut x = MARGIN;
    canvas.round_rect(x, y + 10, 44, 18, 5, theme::surface_hi());
    canvas.text(x + 4, y + 14, "SWIPE", 1, key);
    x += 52;
    if width < 640 {
        canvas.text(x, y + 14, "L/R | UP: APPS | DN: CTRL", 1, hint);
    } else {
        canvas.text(x, y + 14, "L/R pages | up: apps | down: ctrl", 1, hint);
    }

    let pill_w = 104;
    canvas.round_rect((width - pill_w) / 2, y + 32, pill_w, 4, 2, theme::text_dim());

    let mut dot = width - MARGIN - Screen::ALL.len() as i32 * 20;
    for screen in Screen::ALL {
        if screen == frame.screen {
            canvas.round_rect(dot, y + 14, 16, 6, 3, theme::accent());
        } else {
            canvas.round_rect(dot + 3, y + 15, 10, 4, 2, theme::text_faint());
        }
        dot += 20;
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
