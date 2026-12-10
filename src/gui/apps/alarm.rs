//! Clock, Timezone, 12h/24h Format, and Alarm application.

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components::{self, ButtonStyle};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::{mark_dirty, show_toast};
use crate::kernel::{config, sync::Mutex, time};

struct AlarmRuntime {
    ringing: bool,
    last_trigger_hm: Option<(u8, u8)>,
    last_beep_ms: u64,
    snooze_hm: Option<(u8, u8)>,
}

impl AlarmRuntime {
    const fn new() -> Self {
        Self {
            ringing: false,
            last_trigger_hm: None,
            last_beep_ms: 0,
            snooze_hm: None,
        }
    }
}

static ALARM: Mutex<AlarmRuntime> = Mutex::new(AlarmRuntime::new());

pub fn is_ringing() -> bool {
    ALARM.with(|a| a.ringing)
}

pub fn stop_ringing() {
    ALARM.with(|a| {
        a.ringing = false;
        a.snooze_hm = None;
    });
}

/// Trigger a test ring or real alarm check each GUI tick.
pub fn poll_alarm(now_ms: u64) {
    let cfg = config::current();
    let mut should_beep = false;

    ALARM.with(|a| {
        if let Some((h, m, s)) = time::wall_hms() {
            let match_main = cfg.alarm_enabled != 0 && h == cfg.alarm_hour && m == cfg.alarm_min && s <= 2;
            let match_snooze = a.snooze_hm == Some((h, m)) && s <= 2;
            if (match_main || match_snooze) && a.last_trigger_hm != Some((h, m)) {
                a.ringing = true;
                a.last_trigger_hm = Some((h, m));
                a.snooze_hm = None;
                a.last_beep_ms = 0;
                mark_dirty();
            } else if a.last_trigger_hm.is_some() && a.last_trigger_hm != Some((h, m)) {
                a.last_trigger_hm = None;
            }
        }
        if a.ringing && now_ms.saturating_sub(a.last_beep_ms) >= 900 {
            a.last_beep_ms = now_ms;
            should_beep = true;
        }
    });

    if should_beep {
        #[cfg(feature = "drv-audio-es8311")]
        {
            let _ = crate::drivers::audio::play_tone(880, 180);
        }
    }
}

/// Draw global ringing banner on top of any screen when the alarm is ringing.
pub fn draw_ringing_overlay(canvas: &mut Canvas, frame: &Frame) {
    if !is_ringing() {
        return;
    }
    let w = canvas.width();
    let h = canvas.height();
    let compact = h < 240;
    let ox = MARGIN + 8;
    let oy = super::super::screens::top_bar_h(h) + if compact { 8 } else { 18 };
    let ow = w - 2 * ox;
    let oh = if compact { 72 } else { 92 };

    canvas.round_rect(ox, oy, ow, oh, 12, theme::RED);
    canvas.round_rect_stroke(ox, oy, ow, oh, 12, theme::rgb(255, 255, 255));

    let mut hdr = FmtBuf::<32>::new();
    let _ = write!(hdr, "ALARM RINGING  ");
    if let Some((hh, mm, _)) = time::wall_hms() {
        time::format_clock(&mut hdr, hh, mm, None);
    }
    canvas.text_center(w / 2, oy + if compact { 8 } else { 14 }, hdr.as_str(), if compact { 1 } else { 2 }, theme::rgb(255, 255, 255));

    let btn_w = (ow - 36) / 2;
    let btn_h = if compact { 26 } else { 32 };
    let btn_y = oy + oh - btn_h - 10;
    let snooze_r = (ox + 12, btn_y, btn_w, btn_h);
    let stop_r = (ox + 24 + btn_w, btn_y, btn_w, btn_h);
    components::button(
        canvas,
        snooze_r,
        "SNOOZE +5m",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, snooze_r, 4),
    );
    components::button(
        canvas,
        stop_r,
        "STOP ALARM",
        ButtonStyle::Primary,
        components::is_pressed(frame.press_pos, stop_r, 4),
    );
}

/// Handle touch on the global ringing overlay. Returns `true` if consumed.
pub fn on_overlay_touch(x: i32, y: i32, width: i32, height: i32) -> bool {
    if !is_ringing() {
        return false;
    }
    let compact = height < 240;
    let ox = MARGIN + 8;
    let oy = super::super::screens::top_bar_h(height) + if compact { 8 } else { 18 };
    let ow = width - 2 * ox;
    let oh = if compact { 72 } else { 92 };
    let btn_w = (ow - 36) / 2;
    let btn_h = if compact { 26 } else { 32 };
    let btn_y = oy + oh - btn_h - 10;
    let snooze_r = (ox + 12, btn_y, btn_w, btn_h);
    let stop_r = (ox + 24 + btn_w, btn_y, btn_w, btn_h);

    if in_rect(x, y, snooze_r) {
        let next = time::wall_hms().map(|(h, m, _)| {
            let total = (h as u16 * 60 + m as u16 + 5) % (24 * 60);
            ((total / 60) as u8, (total % 60) as u8)
        });
        ALARM.with(|a| {
            a.ringing = false;
            a.snooze_hm = next;
        });
        show_toast("Alarm snoozed +5m");
        mark_dirty();
        return true;
    }
    if in_rect(x, y, stop_r) {
        ALARM.with(|a| {
            a.ringing = false;
            a.snooze_hm = None;
        });
        show_toast("Alarm stopped");
        mark_dirty();
        return true;
    }
    in_rect(x, y, (ox, oy, ow, oh))
}

struct Layout {
    clock_card: (i32, i32, i32, i32),
    sync_btn: (i32, i32, i32, i32),
    tz_card: (i32, i32, i32, i32),
    tz_minus: (i32, i32, i32, i32),
    tz_plus: (i32, i32, i32, i32),
    fmt_btn: (i32, i32, i32, i32),
    alarm_card: (i32, i32, i32, i32),
    alarm_toggle: (i32, i32, i32, i32),
    hr_minus: (i32, i32, i32, i32),
    hr_plus: (i32, i32, i32, i32),
    min_minus: (i32, i32, i32, i32),
    min_plus: (i32, i32, i32, i32),
    test_btn: (i32, i32, i32, i32),
}

fn geometry(width: i32, height: i32) -> Layout {
    let top_h = super::super::screens::top_bar_h(height);
    let y0 = top_h + if height < 240 { 4 } else { 8 };
    let avail_h = (height - FOOTER - y0 - 4).max(96);

    // Compact wide screens (e.g. LilyGO T-Display-S3 320x170): 2-column horizontal layout!
    if height < 240 {
        let gap = 6;
        let lw = (width - 2 * MARGIN - gap) / 2;
        let rw = width - 2 * MARGIN - gap - lw;
        let lx = MARGIN;
        let rx = MARGIN + lw + gap;
        return Layout {
            clock_card: (lx, y0, lw, avail_h),
            // Full-width SYNC button, then a timezone/format row beneath it.
            sync_btn: (lx + 6, y0 + avail_h - 50, lw - 12, 20),
            tz_card: (0, 0, 0, 0),
            tz_minus: (lx + 6, y0 + avail_h - 24, 22, 20),
            tz_plus: (lx + 34, y0 + avail_h - 24, 22, 20),
            fmt_btn: (lx + lw - 34, y0 + avail_h - 24, 30, 20),
            alarm_card: (rx, y0, rw, avail_h),
            alarm_toggle: (rx + rw - 44, y0 + 4, 38, 20),
            // Two rows (hour / minute) so the +/- pairs never overlap.
            hr_minus: (rx + 8, y0 + 34, 26, 22),
            hr_plus: (rx + rw - 34, y0 + 34, 26, 22),
            min_minus: (rx + 8, y0 + 66, 26, 22),
            min_plus: (rx + rw - 34, y0 + 66, 26, 22),
            test_btn: (rx + 6, y0 + avail_h - 24, rw - 12, 20),
        };
    }

    // Wide screens (>= 640px, e.g. 800x480 or 1024x600): 2-column side-by-side layout!
    if width >= 640 {
        let gap = 10;
        let col_w = (width - 2 * MARGIN - gap) / 2;
        let lx = MARGIN;
        let rx = MARGIN + col_w + gap;
        let h1 = (avail_h * 46 / 100).clamp(96, 240);
        let h2 = (avail_h - h1 - 8).clamp(90, 260);
        let y2 = y0 + h1 + 8;
        let m1 = y0 + avail_h / 3 - 17;
        let m2 = y0 + 2 * avail_h / 3 - 17;

        return Layout {
            clock_card: (lx, y0, col_w, h1),
            sync_btn: (lx + col_w - 92, y0 + h1 - 42, 80, 32),
            tz_card: (lx, y2, col_w, h2),
            tz_minus: (lx + 12, y2 + h2 - 44, 42, 34),
            tz_plus: (lx + 128, y2 + h2 - 44, 42, 34),
            fmt_btn: (lx + col_w - 108, y2 + h2 - 44, 96, 34),
            alarm_card: (rx, y0, col_w, avail_h),
            alarm_toggle: (rx + col_w - 92, y0 + 12, 80, 30),
            hr_minus: (rx + 20, m1, 48, 34),
            hr_plus: (rx + col_w - 68, m1, 48, 34),
            min_minus: (rx + 20, m2, 48, 34),
            min_plus: (rx + col_w - 68, m2, 48, 34),
            test_btn: (rx + 20, y0 + avail_h - 52, 150, 34),
        };
    }

    // Narrow / Square screens (< 640px, e.g. 480x480, 480x320, 320x240): adaptive vertical stack.
    let cw = (width - 2 * MARGIN).max(200);
    let gap = 6;
    let h1 = (avail_h * 27 / 100).clamp(64, 96);
    let h2 = (avail_h * 27 / 100).clamp(64, 96);
    let h3 = (avail_h - h1 - h2 - 2 * gap).clamp(92, 160);
    let y1 = y0;
    let y2 = y1 + h1 + gap;
    let y3 = y2 + h2 + gap;
    let btn_h = if h3 >= 130 { 32 } else { 26 };

    Layout {
        clock_card: (MARGIN, y1, cw, h1),
        sync_btn: (MARGIN + cw - 86, y1 + (h1 - btn_h - 6).max(24), 76, btn_h),
        tz_card: (MARGIN, y2, cw, h2),
        tz_minus: (MARGIN + 10, y2 + (h2 - btn_h - 8).max(26), 40, btn_h),
        tz_plus: (MARGIN + 126, y2 + (h2 - btn_h - 8).max(26), 40, btn_h),
        fmt_btn: (MARGIN + cw - 104, y2 + (h2 - btn_h - 8).max(26), 94, btn_h),
        alarm_card: (MARGIN, y3, cw, h3),
        alarm_toggle: (MARGIN + cw - 82, y3 + 8, 72, btn_h.min(28)),
        hr_minus: (MARGIN + 10, y3 + (h3 / 2 - 14).max(38), 40, btn_h),
        hr_plus: (MARGIN + 116, y3 + (h3 / 2 - 14).max(38), 40, btn_h),
        min_minus: (MARGIN + 174.min(cw - 140), y3 + (h3 / 2 - 14).max(38), 40, btn_h),
        min_plus: (MARGIN + (174.min(cw - 140) + 106), y3 + (h3 / 2 - 14).max(38), 40, btn_h),
        test_btn: (MARGIN + 10, y3 + h3 - btn_h - 8, 104, btn_h),
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let height = canvas.height();
    let l = geometry(canvas.width(), height);
    let compact = height < 240;
    let cfg = config::current();
    let tz = time::tz_offset_hours();
    let use_24h = time::use_24h();

    // 1. Live Server Clock Card
    let (cx, cy, cw, ch) = l.clock_card;
    let clock_title = if compact { "CLOCK" } else { "CLOCK & SERVER TIME" };
    components::card(canvas, cx, cy, cw, ch, clock_title, theme::BLUE, false);

    let mut clk = FmtBuf::<24>::new();
    let synced = match time::wall_hms() {
        Some((h, m, s)) => {
            time::format_clock(&mut clk, h, m, Some(s));
            true
        }
        None => {
            let secs = frame.now_ms / 1000;
            time::format_clock(
                &mut clk,
                ((secs / 3600) % 24) as u8,
                ((secs / 60) % 60) as u8,
                Some((secs % 60) as u8),
            );
            false
        }
    };
    let clk_scale = if cw >= 210 && ch >= 100 { 3 } else { 2 };
    canvas.text(cx + 14, cy + 30, clk.as_str(), clk_scale, theme::text());

    let mut sub = FmtBuf::<44>::new();
    if let Some(dt) = time::wall_datetime() {
        time::format_date(&mut sub, &dt);
        let _ = write!(sub, " | UTC{:+}", tz);
    } else {
        let _ = write!(
            sub,
            "Waiting Wi-Fi | UTC{:+} | {}",
            tz,
            if use_24h { "24H" } else { "12H" }
        );
    }
    let sub_y = if compact { cy + 52 } else { cy + 70 };
    let sub_max = ((cw - 20) / 6).max(8) as usize;
    canvas.text(
        cx + 14,
        sub_y,
        truncate(sub.as_str(), sub_max),
        1,
        if synced { theme::GREEN } else { theme::AMBER },
    );

    components::button(
        canvas,
        l.sync_btn,
        "SYNC",
        ButtonStyle::Primary,
        components::is_pressed(frame.press_pos, l.sync_btn, 4),
    );

    // 2. Timezone & 12h/24h Format Card (skip separate card wrapper on compact 320x170)
    let (tx, ty, tw, th) = l.tz_card;
    if tw > 0 {
        components::card(canvas, tx, ty, tw, th, "TIMEZONE & FORMAT", theme::accent(), false);
    }

    components::button(
        canvas,
        l.tz_minus,
        "-",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, l.tz_minus, 4),
    );
    let show_tz_label = tw > 0 || compact;
    if show_tz_label {
        let tz_mid_x = if compact {
            (l.tz_plus.0 + l.tz_plus.2 + l.fmt_btn.0) / 2
        } else {
            (l.tz_minus.0 + l.tz_minus.2 + l.tz_plus.0) / 2
        };
        let tz_mid_y = if compact {
            l.tz_minus.1 + (l.tz_minus.3 - 8) / 2
        } else {
            l.tz_minus.1 + (l.tz_minus.3 - 14) / 2
        };
        let tz_scale = if compact { 1 } else { 2 };
        let mut tz_lbl = FmtBuf::<16>::new();
        let _ = write!(tz_lbl, "UTC{:+}", tz);
        canvas.text_center(tz_mid_x, tz_mid_y, tz_lbl.as_str(), tz_scale, theme::text());
    }
    components::button(
        canvas,
        l.tz_plus,
        "+",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, l.tz_plus, 4),
    );

    components::button(
        canvas,
        l.fmt_btn,
        if tw == 0 {
            if use_24h { "24" } else { "12" }
        } else if use_24h {
            "MODE: 24H"
        } else {
            "MODE: 12H"
        },
        ButtonStyle::Toggle(use_24h),
        components::is_pressed(frame.press_pos, l.fmt_btn, 4),
    );

    // 3. Alarm Card
    let (ax, ay, aw, ah) = l.alarm_card;
    let alarm_on = cfg.alarm_enabled != 0;
    components::card(
        canvas,
        ax,
        ay,
        aw,
        ah,
        "ALARM",
        if alarm_on { theme::GREEN } else { theme::text_faint() },
        false,
    );

    components::button(
        canvas,
        l.alarm_toggle,
        if alarm_on { "ON" } else { "OFF" },
        ButtonStyle::Toggle(alarm_on),
        components::is_pressed(frame.press_pos, l.alarm_toggle, 4),
    );

    if !compact {
        let mut al_lbl = FmtBuf::<24>::new();
        time::format_clock(&mut al_lbl, cfg.alarm_hour, cfg.alarm_min, None);
        canvas.text(ax + 14, ay + 34, al_lbl.as_str(), 2, if alarm_on { theme::GREEN } else { theme::text_dim() });
    }

    components::button(
        canvas,
        l.hr_minus,
        "-H",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, l.hr_minus, 4),
    );
    let hr_mid_x = (l.hr_minus.0 + l.hr_minus.2 + l.hr_plus.0) / 2;
    let hr_mid_y = l.hr_minus.1 + (l.hr_minus.3 - 14) / 2;
    let mut h_txt = FmtBuf::<8>::new();
    let _ = write!(h_txt, "{:02}h", cfg.alarm_hour);
    canvas.text_center(hr_mid_x, hr_mid_y, h_txt.as_str(), 2, theme::text());
    components::button(
        canvas,
        l.hr_plus,
        "+H",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, l.hr_plus, 4),
    );

    components::button(
        canvas,
        l.min_minus,
        "-M",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, l.min_minus, 4),
    );
    let min_mid_x = (l.min_minus.0 + l.min_minus.2 + l.min_plus.0) / 2;
    let min_mid_y = l.min_minus.1 + (l.min_minus.3 - 14) / 2;
    let mut m_txt = FmtBuf::<8>::new();
    let _ = write!(m_txt, "{:02}m", cfg.alarm_min);
    canvas.text_center(min_mid_x, min_mid_y, m_txt.as_str(), 2, theme::text());
    components::button(
        canvas,
        l.min_plus,
        "+M",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, l.min_plus, 4),
    );

    components::button(
        canvas,
        l.test_btn,
        if is_ringing() { "STOP RING" } else { "TEST ALARM" },
        if is_ringing() { ButtonStyle::Danger } else { ButtonStyle::Secondary },
        components::is_pressed(frame.press_pos, l.test_btn, 4),
    );

    let status = if is_ringing() {
        "Ringing now!"
    } else if alarm_on {
        "Armed & saved to Flash"
    } else {
        "Tap ON to arm alarm"
    };
    let status_x = l.test_btn.0 + l.test_btn.2 + 12;
    let status_w = Canvas::text_width(status, 1);
    if status_x + status_w <= canvas.width() - 6 {
        canvas.text(status_x, l.test_btn.1 + (l.test_btn.3 - 8) / 2, status, 1, theme::text_dim());
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let l = geometry(width, height);
    let cfg = config::current();

    if in_rect(x, y, l.sync_btn) {
        #[cfg(feature = "drv-wifi-s3")]
        {
            if crate::drivers::net_s3::request_time_sync() {
                show_toast("Syncing server time...");
            } else {
                show_toast("Connect Wi-Fi first");
            }
        }
        return;
    }

    if in_rect(x, y, l.tz_minus) {
        let tz = (time::tz_offset_hours() - 1).clamp(-12, 14);
        config::set_clock_prefs(tz, time::use_24h());
        let mut msg = FmtBuf::<24>::new();
        let _ = write!(msg, "Timezone UTC{:+}", tz);
        show_toast(msg.as_str());
        mark_dirty();
        return;
    }

    if in_rect(x, y, l.tz_plus) {
        let tz = (time::tz_offset_hours() + 1).clamp(-12, 14);
        config::set_clock_prefs(tz, time::use_24h());
        let mut msg = FmtBuf::<24>::new();
        let _ = write!(msg, "Timezone UTC{:+}", tz);
        show_toast(msg.as_str());
        mark_dirty();
        return;
    }

    if in_rect(x, y, l.fmt_btn) {
        let next_24h = !time::use_24h();
        config::set_clock_prefs(time::tz_offset_hours(), next_24h);
        show_toast(if next_24h { "24-hour mode" } else { "12-hour AM/PM mode" });
        mark_dirty();
        return;
    }

    if in_rect(x, y, l.alarm_toggle) {
        let next_on = cfg.alarm_enabled == 0;
        config::set_alarm(next_on, cfg.alarm_hour, cfg.alarm_min);
        show_toast(if next_on { "Alarm ON" } else { "Alarm OFF" });
        mark_dirty();
        return;
    }

    if in_rect(x, y, l.hr_minus) {
        let h = (cfg.alarm_hour + 23) % 24;
        config::set_alarm(cfg.alarm_enabled != 0, h, cfg.alarm_min);
        mark_dirty();
        return;
    }

    if in_rect(x, y, l.hr_plus) {
        let h = (cfg.alarm_hour + 1) % 24;
        config::set_alarm(cfg.alarm_enabled != 0, h, cfg.alarm_min);
        mark_dirty();
        return;
    }

    if in_rect(x, y, l.min_minus) {
        let m = (cfg.alarm_min + 59) % 60;
        config::set_alarm(cfg.alarm_enabled != 0, cfg.alarm_hour, m);
        mark_dirty();
        return;
    }

    if in_rect(x, y, l.min_plus) {
        let m = (cfg.alarm_min + 1) % 60;
        config::set_alarm(cfg.alarm_enabled != 0, cfg.alarm_hour, m);
        mark_dirty();
        return;
    }

    if in_rect(x, y, l.test_btn) {
        let now_ring = ALARM.with(|a| {
            a.ringing = !a.ringing;
            a.last_beep_ms = 0;
            a.ringing
        });
        show_toast(if now_ring { "Alarm ringing!" } else { "Alarm stopped" });
        mark_dirty();
    }
}

fn in_rect(x: i32, y: i32, r: (i32, i32, i32, i32)) -> bool {
    x >= r.0 - 4 && x < r.0 + r.2 + 4 && y >= r.1 - 4 && y < r.1 + r.3 + 4
}
