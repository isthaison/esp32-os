//! Shared GUI chrome (`top_bar`, `footer`, `toast`, `splash`) and [`Frame`] snapshot.
//!
//! Individual screen renderers and touch handlers live under `crate::gui::apps`.

use alloc::vec::Vec;
use core::fmt::Write;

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
    pub ble_enabled: bool,
    pub control_shade: bool,
    pub brightness: u8,
    /// Control Center slide animation progress (`0` = hidden, `256` = open, up to `267` spring settle).
    pub shade_anim: i32,
    /// Toast pill drop-in / slide-out progress (`0` = hidden, `256` = resting).
    pub toast_anim: i32,
    /// Active screen/navigation transition offset `(dx, dy)` in pixels.
    pub trans_offset: (i32, i32),
    /// Whether the OS Lock / PIN Login Screen is currently active.
    pub locked: bool,
    /// Number of entered PIN digits (0..=4).
    pub pin_len: u8,
    /// Whether a wrong-PIN error banner is currently visible.
    pub pin_error: bool,
    /// Whether the Notification Center shade is currently open.
    pub notif_shade: bool,
    /// Number of unread OS notifications (for top-bar badge).
    pub notif_unread: u8,
    /// Notification Center slide animation progress (`0` = hidden, `256` = open, up to `267` spring settle).
    pub notif_anim: i32,
    /// Lock Screen curtain progress (`0` = unlocked/hidden, `256` = fully covering screen).
    pub lock_anim: i32,
    /// Horizontal shake pixel offset (`-14..=+14`) when an incorrect PIN is entered.
    pub pin_shake_dx: i32,
}

/// Draw the current screen plus the persistent chrome (top bar, footer, toast).
pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    // Keep battery status fresh on battery-powered boards (e.g. LilyGO T-Display-S3).
    if (frame.now_ms / 1000) % 2 == 0 {
        let _ = crate::drivers::power::sample();
    }
    if frame.lock_anim >= 256 {
        draw_lock_screen(canvas, frame, 0);
        return;
    }
    // Home screen paints its own full-screen edge-to-edge wallpaper; other apps get a subtle
    // ambient gradient backdrop so translucent Liquid Glass cards & pills visibly refract color.
    if !is_home_screen() {
        draw_app_backdrop(canvas);
    }
    apps::draw(canvas, frame);
    top_bar(canvas, frame);
    footer(canvas, frame);
    if frame.notif_anim > 0 {
        draw_notif_shade(canvas, frame);
    } else if frame.shade_anim > 0 {
        draw_control_shade(canvas, frame);
    }
    if frame.toast_len > 0 && frame.toast_anim > 0 {
        if let Ok(msg) = core::str::from_utf8(&frame.toast_msg[..frame.toast_len]) {
            let max_w = (canvas.width() - 16).max(80);
            let tw = (Canvas::text_width(msg, 1) + 24).min(max_w);
            let tx = (canvas.width() - tw) / 2;
            let target_y = top_bar_h(canvas.height()) + 6;
            let ty = super::anim::lerp_i32(-34, target_y, frame.toast_anim);
            let alpha = ((238 * frame.toast_anim.clamp(0, 256)) >> 8) as u8;
            canvas.liquid_glass(tx, ty, tw, 28, 14, theme::surface(), alpha.max(60));
            canvas.text_center(canvas.width() / 2, ty + 10, msg, 1, theme::text());
        }
    }
    if frame.lock_anim > 0 {
        let y_off = super::anim::lerp_i32(-canvas.height(), 0, frame.lock_anim);
        draw_lock_screen(canvas, frame, y_off);
    }
    if crate::services::locale::is_alarm_ringing() {
        draw_alarm_overlay(canvas, frame);
    }
}

/// First frame shown before the backlight is switched on.
pub fn splash(canvas: &mut Canvas) {
    let cx = canvas.width() / 2;
    let cy = canvas.height() / 2;
    let compact = canvas.height() < 240;
    // Home screen paints its own full-screen edge-to-edge wallpaper; other apps get a subtle
    // ambient gradient backdrop so translucent Liquid Glass cards & pills visibly refract color.
    if !is_home_screen() {
        draw_app_backdrop(canvas);
    }
    if compact {
        icons::draw_os_logo(canvas, cx - 26, cy - 52, 52);
        let wordmark_w = Canvas::text_width("esp32-os", 2);
        icons::draw_os_wordmark(canvas, cx - wordmark_w / 2, cy + 8, 2);
        canvas.text_center(cx, cy + 32, "starting...", 1, theme::text_dim());
    } else {
        icons::draw_os_logo(canvas, cx - 44, cy - 94, 88);
        let wordmark_w = Canvas::text_width("esp32-os", 4);
        icons::draw_os_wordmark(canvas, cx - wordmark_w / 2, cy + 22, 4);
        canvas.text_center(cx, cy + 74, "starting the display ...", 1, theme::text_dim());
    }
}

fn is_home_screen() -> bool {
    let (buf, len) = crate::kernel::pkg::active_id();
    core::str::from_utf8(&buf[..len]).ok() == Some("launcher")
}

fn draw_app_backdrop(canvas: &mut Canvas) {
    let w = canvas.width();
    let h = canvas.height().max(1);
    let is_light = theme::mode() == theme::ThemeMode::Light;
    let (c_top, c_mid, c_bot) = if is_light {
        (
            theme::rgb(220, 234, 252),
            theme::rgb(240, 242, 250),
            theme::rgb(224, 240, 248),
        )
    } else {
        (
            theme::rgb(8, 18, 44),
            theme::rgb(18, 22, 48),
            theme::rgb(10, 32, 54),
        )
    };
    let half = (h / 2).max(1);
    for row in 0..h {
        let col = if row < half {
            let t = ((row * 255) / half) as u8;
            Canvas::lerp_color(c_top, c_mid, t)
        } else {
            let t = (((row - half) * 255) / (h - half).max(1)) as u8;
            Canvas::lerp_color(c_mid, c_bot, t)
        };
        canvas.fill_rect(0, row, w, 1, col);
    }
    // Soft luminous accent glow behind top glass controls
    let orb_w = (w * 2 / 5).max(120);
    let orb_h = (h / 3).max(80);
    canvas.round_rect_alpha(
        w / 6,
        -orb_h / 3,
        orb_w,
        orb_h,
        orb_h / 2,
        theme::accent(),
        if is_light { 26 } else { 34 },
    );
}

fn top_bar(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let bar_h = top_bar_h(height);
    let on_home = is_home_screen();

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
    let clk_col = if on_home { theme::rgb(255, 255, 255) } else { theme::text() };
    canvas.text(MARGIN, clk_y, clock.as_str(), clk_scale, clk_col);

    // Unread Notification Center badge pill & optional DND indicator right next to the clock
    let clk_w = Canvas::text_width(clock.as_str(), clk_scale);
    let mut badge_x = MARGIN + clk_w + 8;
    let bh = if bar_h >= 30 { 20 } else { 16 };
    let by = (bar_h - bh) / 2;
    if frame.notif_unread > 0 {
        let mut nbuf = FmtBuf::<8>::new();
        let _ = write!(nbuf, "{}", frame.notif_unread);
        let bw = (Canvas::text_width(nbuf.as_str(), 1) + 14).max(22);
        canvas.round_rect(badge_x, by, bw, bh, bh / 2, theme::RED);
        canvas.text_center(badge_x + bw / 2, by + (bh - 8) / 2, nbuf.as_str(), 1, theme::rgb(255, 255, 255));
        badge_x += bw + 6;
    }
    if crate::services::notify::is_dnd() {
        let dw = 36;
        canvas.round_rect(badge_x, by, dw, bh, bh / 2, theme::rgb(138, 92, 246));
        canvas.text_center(badge_x + dw / 2, by + (bh - 8) / 2, "DND", 1, theme::rgb(255, 255, 255));
    }

    // Right: Wi-Fi, Bluetooth, and iOS Battery Icon synced with drivers::power
    #[cfg(feature = "chip-esp32p4")]
    let wifi_connected =
        crate::drivers::wifi::connect_status() == crate::drivers::wifi::ConnectStatus::Connected;
    #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
    let wifi_connected =
        crate::drivers::wifi_s3::connect_status() == crate::drivers::wifi_s3::ConnectStatus::Connected;
    #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
    let wifi_connected = false;

    let white = theme::rgb(255, 255, 255);
    let wifi_col = if on_home {
        if wifi_connected || frame.wifi_enabled { white } else { theme::rgb(200, 215, 240) }
    } else if wifi_connected {
        theme::GREEN
    } else if frame.wifi_enabled {
        theme::accent()
    } else {
        theme::text_faint()
    };
    let bt_col = if on_home {
        if frame.ble_enabled { white } else { theme::rgb(200, 215, 240) }
    } else if frame.ble_enabled {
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
    let bat_chrome = if on_home { white } else { bat_col };

    // Draw battery icon (body + positive nub + proportional fill)
    let bat_w = 24;
    let bat_h = 12;
    let bat_x = width - MARGIN - bat_w - 2;
    let bat_y = (bar_h - bat_h) / 2;
    if on_home {
        canvas.round_rect_alpha(bat_x, bat_y, bat_w, bat_h, 3, white, 50);
    } else {
        canvas.round_rect(bat_x, bat_y, bat_w, bat_h, 3, theme::surface_hi());
    }
    canvas.round_rect_stroke(bat_x, bat_y, bat_w, bat_h, 3, bat_chrome);
    canvas.fill_rect(bat_x + bat_w, bat_y + 3, 2, bat_h - 6, bat_chrome);
    let fill_max = bat_w - 4;
    let fill_w = ((fill_max * pst.battery_pct.min(100) as i32) / 100).max(2);
    canvas.fill_rect(bat_x + 2, bat_y + 2, fill_w, bat_h - 4, if on_home && pst.battery_pct >= 20 { white } else { bat_col });

    // Show % text to the left of battery icon
    let mut pct_txt = FmtBuf::<8>::new();
    if pst.charging {
        let _ = write!(pct_txt, "+{}%", pst.battery_pct);
    } else {
        let _ = write!(pct_txt, "{}%", pst.battery_pct);
    }
    let pct_x = bat_x - 4;
    canvas.text_right(pct_x, (bar_h - 8) / 2, pct_txt.as_str(), 1, bat_chrome);

    let pct_w = Canvas::text_width(pct_txt.as_str(), 1);
    let ico_y = (bar_h - 16) / 2;
    let bx = pct_x - pct_w - 20;
    icons::draw(canvas, bx, ico_y, Icon::Bluetooth, 1, bt_col);
    let wx = bx - 22;
    icons::draw(canvas, wx, ico_y, Icon::Wifi, 1, wifi_col);
    if crate::services::locale::is_alarm_armed() {
        let ax = wx - 22;
        let bell_col = if on_home { white } else { theme::AMBER };
        icons::draw(canvas, ax, ico_y, Icon::Bell, 1, bell_col);
    }
}

fn footer(canvas: &mut Canvas, _frame: &Frame) {
    let width = canvas.width();
    let y = canvas.height() - FOOTER;
    let on_home = is_home_screen();
    if !on_home {
        canvas.fill_rect(0, y, width, FOOTER, theme::bg());
    }

    // Minimal iPhone Home Indicator pill centered at bottom
    let pill_w = (width / 3).clamp(108, 160);
    let pill_col = if on_home || theme::mode() == theme::ThemeMode::Dark {
        theme::rgb(255, 255, 255)
    } else {
        theme::rgb(60, 60, 67)
    };
    canvas.round_rect((width - pill_w) / 2, y + 10, pill_w, 5, 2, pill_col);
}

pub struct ShadeLayout {
    pub panel: (i32, i32, i32, i32),
    pub wifi: (i32, i32, i32, i32),
    pub ble: (i32, i32, i32, i32),
    pub vol_slider: (i32, i32, i32, i32),
    pub dnd: (i32, i32, i32, i32),
    pub bright_slider: (i32, i32, i32, i32),
    pub theme_btn: (i32, i32, i32, i32),
    pub lock_btn: (i32, i32, i32, i32),
    pub settings: (i32, i32, i32, i32),
    pub close: (i32, i32, i32, i32),
}

pub fn shade_geometry(width: i32, height: i32) -> ShadeLayout {
    if height < 240 {
        let pw = (width - 16).max(200);
        let px = (width - pw) / 2;
        let py = 6;
        let ph = (height - 12).clamp(130, 160);
        let q_w = (pw - 32) / 4;
        let button_w = (pw - 32) / 3;
        return ShadeLayout {
            panel: (px, py, pw, ph),
            wifi: (px + 8, py + 28, q_w, 24),
            ble: (px + 13 + q_w, py + 28, q_w, 24),
            dnd: (px + 18 + 2 * q_w, py + 28, q_w, 24),
            theme_btn: (px + 23 + 3 * q_w, py + 28, q_w, 24),
            vol_slider: (px + 8, py + 58, pw - 16, 18),
            bright_slider: (px + 8, py + 82, pw - 16, 18),
            lock_btn: (px + 8, py + 106, button_w, 24),
            settings: (px + 16 + button_w, py + 106, button_w, 24),
            close: (px + 24 + 2 * button_w, py + 106, button_w, 24),
        };
    }

    let pw = (width - 2 * MARGIN).min(500);
    let px = (width - pw) / 2;
    let py = top_bar_h(height) + 12;
    let ph = (height - py - FOOTER - 14).min(368);
    let orb = 56;
    let gap = (pw - 32 - orb * 4) / 3;
    let oy = py + 48;
    let s1_y = oy + orb + 30;
    let s2_y = s1_y + 66;
    let foot_y = py + ph - 44;
    let btn_w = (pw - 32 - 16) / 3;
    ShadeLayout {
        panel: (px, py, pw, ph),
        wifi: (px + 16, oy, orb, orb),
        ble: (px + 16 + orb + gap, oy, orb, orb),
        dnd: (px + 16 + 2 * (orb + gap), oy, orb, orb),
        theme_btn: (px + 16 + 3 * (orb + gap), oy, orb, orb),
        vol_slider: (px + 16, s1_y, pw - 32, 48),
        bright_slider: (px + 16, s2_y, pw - 32, 48),
        lock_btn: (px + 16, foot_y, btn_w, 32),
        settings: (px + 16 + btn_w + 8, foot_y, btn_w, 32),
        close: (px + 16 + 2 * (btn_w + 8), foot_y, btn_w, 32),
    }
}

fn draw_ios_orb(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    icon: Icon,
    label: &str,
    active: bool,
    active_col: theme::Color,
    pressed: bool,
) {
    let (rx, ry, rw, rh) = rect;
    // Tactile iOS press-in micro-scale (2px inset while finger holds orb)
    let (x, y, w, h) = if pressed {
        (rx + 2, ry + 2, (rw - 4).max(16), (rh - 4).max(16))
    } else {
        (rx, ry, rw, rh)
    };
    let r = (w.min(h) / 2).max(10);
    let fill = if pressed {
        theme::accent()
    } else if active {
        active_col
    } else {
        theme::surface_hi()
    };
    let fg = if active || pressed {
        theme::rgb(255, 255, 255)
    } else {
        theme::text()
    };
    canvas.round_rect(x, y, w, h, r, fill);
    let iscale = if w >= 48 { 2 } else { 1 };
    let g = 16 * iscale;
    icons::draw(canvas, x + (w - g) / 2, y + (h - g) / 2, icon, iscale, fg);
    if h >= 44 {
        canvas.text_center(x + w / 2, y + h + 5, label, 1, theme::text_dim());
    }
}

#[inline]
fn shift_rect(r: (i32, i32, i32, i32), dy: i32) -> (i32, i32, i32, i32) {
    (r.0, r.1 + dy, r.2, r.3)
}

fn draw_control_shade(canvas: &mut Canvas, frame: &Frame) {
    let cw = canvas.width();
    let ch = canvas.height();
    let k = frame.shade_anim;
    let k_clamped = k.clamp(0, super::anim::ONE);
    // Smoothly fade the iOS frosted dark backdrop scrim in sync with the sheet slide
    let scrim_alpha = ((150 * k_clamped) >> 8) as u8;
    if scrim_alpha > 4 {
        canvas.fill_rect_alpha(0, 0, cw, ch, theme::rgb(0, 0, 0), scrim_alpha);
    }

    let base = shade_geometry(cw, ch);
    let slide_dy = super::anim::lerp_i32(-(base.panel.1 + base.panel.3 + 20), 0, k);
    let layout = ShadeLayout {
        panel: shift_rect(base.panel, slide_dy),
        wifi: shift_rect(base.wifi, slide_dy),
        ble: shift_rect(base.ble, slide_dy),
        vol_slider: shift_rect(base.vol_slider, slide_dy),
        dnd: shift_rect(base.dnd, slide_dy),
        bright_slider: shift_rect(base.bright_slider, slide_dy),
        theme_btn: shift_rect(base.theme_btn, slide_dy),
        lock_btn: shift_rect(base.lock_btn, slide_dy),
        settings: shift_rect(base.settings, slide_dy),
        close: shift_rect(base.close, slide_dy),
    };
    let (px, py, pw, ph) = layout.panel;
    let compact = ch < 240;
    // WWDC 2025 Liquid Glass floating sheet (shadow + translucent tint + specular rim)
    canvas.liquid_glass(px, py, pw, ph, 28, theme::surface(), 224);

    canvas.text(px + 20, py + if compact { 8 } else { 14 }, "Control Center", if compact { 1 } else { 2 }, theme::text());
    let mut vol_str = FmtBuf::<24>::new();
    let vol = frame.audio_vol.unwrap_or(0);
    let _ = write!(vol_str, "{}% | {}%", vol, frame.brightness);
    canvas.text_right(px + pw - 18, py + if compact { 8 } else { 18 }, vol_str.as_str(), 1, theme::text_dim());

    // Authentic iOS 18 circular control orbs
    draw_ios_orb(
        canvas,
        layout.wifi,
        Icon::Wifi,
        "Wi-Fi",
        frame.wifi_enabled,
        theme::BLUE,
        components::is_pressed(frame.press_pos, layout.wifi, 4),
    );
    draw_ios_orb(
        canvas,
        layout.ble,
        Icon::Bluetooth,
        "BLE",
        frame.ble_enabled,
        theme::BLUE,
        components::is_pressed(frame.press_pos, layout.ble, 4),
    );
    let dnd_on = crate::services::notify::is_dnd();
    let is_light = matches!(theme::mode(), theme::ThemeMode::Light);
    draw_ios_orb(
        canvas,
        layout.dnd,
        Icon::Bell,
        if dnd_on { "DND On" } else { "Focus" },
        dnd_on,
        theme::rgb(138, 92, 246),
        components::is_pressed(frame.press_pos, layout.dnd, 4),
    );
    draw_ios_orb(
        canvas,
        layout.theme_btn,
        Icon::Brightness,
        if is_light { "Light" } else { "Dark" },
        is_light,
        theme::AMBER,
        components::is_pressed(frame.press_pos, layout.theme_btn, 4),
    );

    // Authentic iOS 18 chunky 48px pill sliders with inline icons & percentage readout
    components::slider(
        canvas,
        layout.vol_slider,
        vol as u32,
        0,
        100,
        theme::BLUE,
        components::is_pressed(frame.press_pos, layout.vol_slider, 6),
    );
    icons::draw(
        canvas,
        layout.vol_slider.0 + 14,
        layout.vol_slider.1 + (layout.vol_slider.3 - 16) / 2,
        Icon::Volume,
        1,
        theme::rgb(255, 255, 255),
    );
    let mut v_lbl = FmtBuf::<16>::new();
    let _ = write!(v_lbl, "{}%", vol);
    canvas.text_right(
        layout.vol_slider.0 + layout.vol_slider.2 - 14,
        layout.vol_slider.1 + (layout.vol_slider.3 - 8) / 2,
        v_lbl.as_str(),
        1,
        theme::text(),
    );

    components::slider(
        canvas,
        layout.bright_slider,
        frame.brightness as u32,
        10,
        100,
        theme::AMBER,
        components::is_pressed(frame.press_pos, layout.bright_slider, 6),
    );
    icons::draw(
        canvas,
        layout.bright_slider.0 + 14,
        layout.bright_slider.1 + (layout.bright_slider.3 - 16) / 2,
        Icon::Brightness,
        1,
        theme::rgb(255, 255, 255),
    );
    let mut b_lbl = FmtBuf::<16>::new();
    let _ = write!(b_lbl, "{}%", frame.brightness);
    canvas.text_right(
        layout.bright_slider.0 + layout.bright_slider.2 - 14,
        layout.bright_slider.1 + (layout.bright_slider.3 - 8) / 2,
        b_lbl.as_str(),
        1,
        theme::text(),
    );

    components::button(
        canvas,
        layout.lock_btn,
        "Lock",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.lock_btn, 3),
    );
    components::button(
        canvas,
        layout.settings,
        "Settings",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.settings, 3),
    );
    components::button(
        canvas,
        layout.close,
        i18n::tr(Key::Close),
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.close, 3),
    );
}

#[derive(Clone, Copy)]
pub struct NotifLayout {
    pub panel: (i32, i32, i32, i32),
    pub clear_btn: (i32, i32, i32, i32),
    pub lock_btn: (i32, i32, i32, i32),
    pub close_btn: (i32, i32, i32, i32),
}

pub fn notif_geometry(width: i32, height: i32) -> NotifLayout {
    let compact = height < 240;
    let pw = if width >= 700 { 440 } else { (width - 16).max(260) };
    let ph = (height - if compact { 16 } else { 56 }).min(if compact { 200 } else { 420 });
    let px = (width - pw) / 2;
    let py = if compact { 8 } else { top_bar_h(height) + 8 };
    let btn_h = if compact { 24 } else { 32 };
    let clear_btn = (px + pw - 166, py + if compact { 6 } else { 10 }, 74, btn_h);
    let lock_btn = (px + pw - 86, py + if compact { 6 } else { 10 }, 74, btn_h);
    let close_btn = (px + 14, py + ph - btn_h - 10, pw - 28, btn_h);
    NotifLayout {
        panel: (px, py, pw, ph),
        clear_btn,
        lock_btn,
        close_btn,
    }
}

/// Return the notification index under `(x, y)` inside Notification Center, if any.
pub fn notif_card_index_at(x: i32, y: i32, width: i32, height: i32) -> Option<usize> {
    let layout = notif_geometry(width, height);
    let (px, py, pw, _) = layout.panel;
    if x < px + 14 || x > px + pw - 14 {
        return None;
    }
    let compact = height < 240;
    let list_top = py + if compact { 36 } else { 54 };
    let list_bottom = layout.close_btn.1 - 8;
    if y < list_top || y >= list_bottom {
        return None;
    }
    let card_h = if compact { 34 } else { 52 };
    let gap = if compact { 6 } else { 8 };
    let step = card_h + gap;
    let rel = y - list_top;
    if rel % step >= card_h {
        return None;
    }
    Some((rel / step) as usize)
}

fn draw_notif_shade(canvas: &mut Canvas, frame: &Frame) {
    let cw = canvas.width();
    let ch = canvas.height();
    let k = frame.notif_anim;
    let scrim_alpha = ((115 * k.clamp(0, 256)) >> 8) as u8;
    if scrim_alpha > 0 {
        canvas.fill_rect_alpha(0, 0, cw, ch, theme::rgb(0, 0, 0), scrim_alpha);
    }

    let base = notif_geometry(cw, ch);
    let slide_dy = super::anim::lerp_i32(-(base.panel.1 + base.panel.3 + 20), 0, k);
    let layout = NotifLayout {
        panel: shift_rect(base.panel, slide_dy),
        clear_btn: shift_rect(base.clear_btn, slide_dy),
        lock_btn: shift_rect(base.lock_btn, slide_dy),
        close_btn: shift_rect(base.close_btn, slide_dy),
    };
    let (px, py, pw, ph) = layout.panel;
    let compact = ch < 240;
    canvas.liquid_glass(px, py, pw, ph, 24, theme::surface(), 234);

    canvas.text(
        px + 16,
        py + if compact { 10 } else { 16 },
        "Notifications",
        if compact { 1 } else { 2 },
        theme::text(),
    );
    components::button(
        canvas,
        layout.clear_btn,
        "Clear",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.clear_btn, 3),
    );
    components::button(
        canvas,
        layout.lock_btn,
        "Lock",
        ButtonStyle::Primary,
        components::is_pressed(frame.press_pos, layout.lock_btn, 3),
    );

    let (items, count) = crate::services::notify::snapshot();
    let list_top = py + if compact { 36 } else { 54 };
    let list_bottom = layout.close_btn.1 - 8;
    let card_h = if compact { 34 } else { 52 };
    let gap = if compact { 6 } else { 8 };

    if count == 0 {
        canvas.text_center(
            px + pw / 2,
            (list_top + list_bottom) / 2 - 4,
            "No notifications",
            1,
            theme::text_dim(),
        );
    } else {
        let mut cy = list_top;
        for item in &items[..count] {
            if cy + card_h > list_bottom {
                break;
            }
            canvas.round_rect(px + 14, cy, pw - 28, card_h, 14, theme::surface_hi());
            canvas.text(px + 24, cy + if compact { 6 } else { 10 }, item.title_str(), 1, theme::accent());
            canvas.text_right(
                px + pw - 24,
                cy + if compact { 6 } else { 10 },
                item.time_str(),
                1,
                theme::text_faint(),
            );
            let max_ch = ((pw - 48) / 8).max(16) as usize;
            canvas.text(
                px + 24,
                cy + if compact { 19 } else { 28 },
                super::canvas::truncate(item.body_str(), max_ch),
                1,
                theme::text(),
            );
            cy += card_h + gap;
        }
    }

    components::button(
        canvas,
        layout.close_btn,
        i18n::tr(Key::Close),
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.close_btn, 3),
    );
}

#[derive(Clone, Copy)]
pub struct LockLayout {
    pub keys: [(i32, i32, i32, i32); 12],
}

pub fn lock_geometry(width: i32, height: i32) -> LockLayout {
    let compact = height < 240;
    let wide = width >= 640 && height >= 360;
    let pad_w = if compact { 180 } else if wide { 280 } else { (width - 48).min(270) };
    let key_gap = if compact { 6 } else { 10 };
    let key_w = (pad_w - key_gap * 2) / 3;
    let key_h = if compact { 26 } else { 52 };
    let pad_x = if wide {
        width / 2 + 24
    } else {
        (width - pad_w) / 2
    };
    let pad_y = if compact {
        62
    } else if wide {
        (height - (key_h * 4 + key_gap * 3)) / 2 + 24
    } else {
        (height - (key_h * 4 + key_gap * 3) - 18).max(150)
    };
    let mut keys = [(0, 0, 0, 0); 12];
    for i in 0..12 {
        let col = (i % 3) as i32;
        let row = (i / 3) as i32;
        keys[i] = (
            pad_x + col * (key_w + key_gap),
            pad_y + row * (key_h + key_gap),
            key_w,
            key_h,
        );
    }
    LockLayout { keys }
}

fn draw_lock_screen(canvas: &mut Canvas, frame: &Frame, y_off: i32) {
    let cw = canvas.width();
    let ch = canvas.height();
    let compact = ch < 240;
    let wide = cw >= 640 && ch >= 360;

    // Rich full-screen aurora gradient backdrop (slides up smoothly on unlock)
    let is_light = theme::mode() == theme::ThemeMode::Light;
    let (c_top, c_mid, c_bot) = if is_light {
        (theme::rgb(52, 118, 232), theme::rgb(122, 98, 224), theme::rgb(78, 168, 224))
    } else {
        (theme::rgb(8, 16, 46), theme::rgb(34, 18, 76), theme::rgb(10, 44, 78))
    };
    let half = (ch / 2).max(1);
    for row in 0..ch {
        let dy = row + y_off;
        if dy < 0 || dy >= ch {
            continue;
        }
        let col = if row < half {
            Canvas::lerp_color(c_top, c_mid, ((row * 255) / half) as u8)
        } else {
            Canvas::lerp_color(c_mid, c_bot, (((row - half) * 255) / (ch - half).max(1)) as u8)
        };
        canvas.fill_rect(0, dy, cw, 1, col);
    }

    let white = theme::rgb(255, 255, 255);
    let dim_white = theme::rgb(210, 225, 248);

    // Live clock & date
    let mut clk = FmtBuf::<16>::new();
    match crate::kernel::time::wall_hms() {
        Some((h, m, _)) => crate::kernel::time::format_clock(&mut clk, h, m, None),
        None => {
            let s = frame.now_ms / 1000;
            let _ = write!(clk, "{:02}:{:02}", (s / 3600) % 24, (s / 60) % 60);
        }
    }
    let mut dstr = FmtBuf::<24>::new();
    if let Some(dt) = crate::kernel::time::wall_datetime() {
        crate::kernel::time::format_date(&mut dstr, &dt);
    } else {
        let _ = write!(dstr, "ESP32-OS Locked");
    }

    let left_cx = if wide { cw / 4 + 12 } else { cw / 2 };
    let clk_y = (if compact { 8 } else if wide { 76 } else { 28 }) + y_off;
    canvas.text_center(left_cx, clk_y, dstr.as_str(), 1, dim_white);
    canvas.text_center(
        left_cx,
        clk_y + if compact { 12 } else { 22 },
        clk.as_str(),
        if compact { 2 } else { 4 },
        white,
    );

    // On wide displays, show up to 3 frosted notification preview cards on the left half
    if wide {
        let (items, count) = crate::services::notify::snapshot();
        let card_w = (cw / 2 - 48).min(360);
        let card_x = left_cx - card_w / 2;
        let mut cy = clk_y + 84;
        for item in &items[..count.min(3)] {
            canvas.liquid_glass(card_x, cy, card_w, 58, 16, theme::surface(), 210);
            canvas.text(card_x + 14, cy + 10, item.title_str(), 1, theme::accent());
            canvas.text_right(card_x + card_w - 14, cy + 10, item.time_str(), 1, theme::text_faint());
            let max_ch = ((card_w - 28) / 8).max(16) as usize;
            canvas.text(
                card_x + 14,
                cy + 30,
                super::canvas::truncate(item.body_str(), max_ch),
                1,
                theme::text(),
            );
            cy += 68;
        }
        if count == 0 {
            canvas.text_center(left_cx, cy + 14, "No notifications", 1, dim_white);
        }
    }

    // PIN Login Header & 4-dot indicator above keypad (with horizontal shake on wrong PIN)
    let layout = lock_geometry(cw, ch);
    let pad_x = layout.keys[0].0;
    let pad_w = layout.keys[2].0 + layout.keys[2].2 - pad_x;
    let pad_cx = pad_x + pad_w / 2 + frame.pin_shake_dx;
    let hdr_y = layout.keys[0].1 - if compact { 24 } else { 54 } + y_off;

    let prompt = if frame.pin_error {
        "Wrong PIN - Try Again"
    } else {
        "Enter Passcode"
    };
    canvas.text_center(
        pad_cx,
        hdr_y,
        prompt,
        1,
        if frame.pin_error { theme::RED } else { white },
    );

    // 4 PIN dots
    let dot_r = if compact { 4 } else { 7 };
    let dot_step = if compact { 18 } else { 28 };
    let dot_y = hdr_y + if compact { 14 } else { 28 };
    let dot_x0 = pad_cx - (dot_step * 3) / 2;
    for i in 0..4 {
        let cx = dot_x0 + i * dot_step;
        let dot_col = if (i as u8) < frame.pin_len { white } else { theme::rgb(80, 100, 145) };
        canvas.round_rect(cx - dot_r, dot_y - dot_r, dot_r * 2, dot_r * 2, dot_r, dot_col);
    }

    // 3x4 Liquid Glass Keypad
    const LABELS: [&str; 12] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "CLR", "0", "DEL"];
    for (idx, &raw_rect) in layout.keys.iter().enumerate() {
        let rect = shift_rect(raw_rect, y_off);
        let pressed = y_off == 0 && components::is_pressed(frame.press_pos, rect, 2);
        let tint = if pressed { theme::surface_hi() } else { theme::surface() };
        let rad = (rect.3 / 2).min(20);
        canvas.liquid_glass(rect.0, rect.1, rect.2, rect.3, rad, tint, if pressed { 245 } else { 215 });
        let scale = if compact || idx == 9 || idx == 11 { 1 } else { 2 };
        canvas.text_center(
            rect.0 + rect.2 / 2,
            rect.1 + (rect.3 - 8 * scale) / 2,
            LABELS[idx],
            scale,
            theme::text(),
        );
    }

    if !compact {
        let cfg = crate::kernel::config::current();
        let hint = if cfg.pin == [1, 2, 3, 4] {
            "Default PIN: 1234"
        } else {
            "Enter 4-digit PIN"
        };
        canvas.text_center(pad_x + pad_w / 2, layout.keys[11].1 + layout.keys[11].3 + 12 + y_off, hint, 1, dim_white);
    }
}

#[derive(Clone, Copy)]
pub struct AlarmOverlayLayout {
    pub card: (i32, i32, i32, i32),
    pub snooze_btn: (i32, i32, i32, i32),
    pub dismiss_btn: (i32, i32, i32, i32),
}

pub fn alarm_overlay_geometry(width: i32, height: i32) -> AlarmOverlayLayout {
    let compact = height < 240;
    let cw = if compact { (width - 24).min(280) } else { (width - 48).min(420) };
    let ch = if compact { (height - 20).min(150) } else { 260 };
    let cx = (width - cw) / 2;
    let cy = (height - ch) / 2;
    let btn_h = if compact { 32 } else { 48 };
    let gap = 12;
    let bw = (cw - 32 - gap) / 2;
    let by = cy + ch - btn_h - if compact { 12 } else { 20 };
    AlarmOverlayLayout {
        card: (cx, cy, cw, ch),
        snooze_btn: (cx + 16, by, bw, btn_h),
        dismiss_btn: (cx + 16 + bw + gap, by, bw, btn_h),
    }
}

fn draw_alarm_overlay(canvas: &mut Canvas, frame: &Frame) {
    let cw = canvas.width();
    let ch = canvas.height();
    let compact = ch < 240;
    canvas.fill_rect_alpha(0, 0, cw, ch, theme::rgb(4, 8, 16), 210);

    let layout = alarm_overlay_geometry(cw, ch);
    let (x, y, w, h) = layout.card;
    let pulse = ((frame.now_ms / 500) & 1) == 0;
    let rim = if pulse { theme::AMBER } else { theme::RED };
    canvas.liquid_glass(x, y, w, h, 28, theme::surface(), 242);
    canvas.round_rect_stroke(x, y, w, h, 28, rim);

    let cx = x + w / 2;
    let icon_scale = if compact { 1 } else { 2 };
    let g = 16 * icon_scale;
    let iy = y + if compact { 12 } else { 24 };
    icons::draw(canvas, cx - g / 2, iy, Icon::Bell, icon_scale, rim);

    let mut clk = FmtBuf::<12>::new();
    if let Some((hh, mm, _)) = crate::kernel::time::wall_hms() {
        let mut tmp = alloc::string::String::new();
        crate::kernel::time::format_clock(&mut tmp, hh, mm, None);
        let _ = clk.write_str(&tmp);
    } else {
        let cfg = crate::kernel::config::current();
        let _ = write!(clk, "{:02}:{:02}", cfg.alarm_hour, cfg.alarm_min);
    }

    canvas.text_center(cx, iy + g + if compact { 6 } else { 14 }, "ALARM", 1, rim);
    let clk_scale = if compact { 2 } else { 4 };
    canvas.text_center(
        cx,
        iy + g + if compact { 20 } else { 36 },
        clk.as_str(),
        clk_scale,
        theme::text(),
    );
    if !compact {
        canvas.text_center(cx, iy + g + 78, "Wake up! Tap Snooze or Dismiss", 1, theme::text_dim());
    }

    components::button(
        canvas,
        layout.snooze_btn,
        "Snooze 5m",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.snooze_btn, 4),
    );
    components::button(
        canvas,
        layout.dismiss_btn,
        "Dismiss",
        ButtonStyle::Danger,
        components::is_pressed(frame.press_pos, layout.dismiss_btn, 4),
    );
}
