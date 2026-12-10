//! OS Date & Time Settings: server time sync, manual clock set, timezone, and 12h/24h format.

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components::{self, ButtonStyle};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::{Screen, mark_dirty, set_screen, show_toast};
use crate::kernel::{config, time};

struct Layout {
    back_btn: (i32, i32, i32, i32),
    sync_card: (i32, i32, i32, i32),
    sync_btn: (i32, i32, i32, i32),
    manual_card: (i32, i32, i32, i32),
    hr_minus: (i32, i32, i32, i32),
    hr_plus: (i32, i32, i32, i32),
    min_minus: (i32, i32, i32, i32),
    min_plus: (i32, i32, i32, i32),
    tz_card: (i32, i32, i32, i32),
    tz_minus: (i32, i32, i32, i32),
    tz_plus: (i32, i32, i32, i32),
    fmt_btn: (i32, i32, i32, i32),
}

fn geometry(width: i32, height: i32) -> Layout {
    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 4;
        let avail_h = (height - FOOTER - top - 4).max(96);
        let gap = 6;
        let lw = (width - 2 * MARGIN - gap) / 2;
        let rx = MARGIN + lw + gap;
        let rw = width - 2 * MARGIN - gap - lw;
        return Layout {
            // Compact screens omit the back button; swipe-back/gesture returns to Settings.
            back_btn: (0, 0, 0, 0),
            sync_card: (MARGIN, top, lw, avail_h),
            // Full-width SYNC button, then a timezone/format row beneath it.
            sync_btn: (MARGIN + 6, top + avail_h - 50, lw - 12, 20),
            tz_card: (0, 0, 0, 0),
            tz_minus: (MARGIN + 6, top + avail_h - 24, 22, 20),
            tz_plus: (MARGIN + 34, top + avail_h - 24, 22, 20),
            fmt_btn: (MARGIN + lw - 34, top + avail_h - 24, 30, 20),
            manual_card: (rx, top, rw, avail_h),
            // Two rows (hour / minute) so the +/- pairs never overlap.
            hr_minus: (rx + 8, top + 48, 26, 22),
            hr_plus: (rx + rw - 34, top + 48, 26, 22),
            min_minus: (rx + 8, top + 82, 26, 22),
            min_plus: (rx + rw - 34, top + 82, 26, 22),
        };
    }

    let header_h = if height >= 560 { 54 } else { 44 };
    let bar = super::super::screens::top_bar_h(height);
    let y0 = bar + header_h;
    let avail_h = (height - FOOTER - y0 - 8).max(160);
    let back_btn = (width - MARGIN - 96, bar + 8, 96, 28);

    if width >= 640 {
        let gap = 10;
        let col_w = (width - 2 * MARGIN - gap) / 2;
        let lx = MARGIN;
        let rx = MARGIN + col_w + gap;
        let h1 = (avail_h * 46 / 100).clamp(84, 220);
        let h2 = (avail_h - h1 - 8).clamp(84, 240);
        let y2 = y0 + h1 + 8;
        // Centre the hour/minute controls vertically and spread them across the card.
        let mrow = y0 + (avail_h - 34) / 2;
        let half = col_w / 2;

        return Layout {
            back_btn,
            sync_card: (lx, y0, col_w, h1),
            sync_btn: (lx + col_w - 108, y0 + h1 - 40, 96, 32),
            tz_card: (lx, y2, col_w, h2),
            tz_minus: (lx + 12, y2 + h2 - 42, 42, 32),
            tz_plus: (lx + 128, y2 + h2 - 42, 42, 32),
            fmt_btn: (lx + col_w - 108, y2 + h2 - 42, 96, 32),
            manual_card: (rx, y0, col_w, avail_h),
            hr_minus: (rx + 20, mrow, 48, 34),
            hr_plus: (rx + 140, mrow, 48, 34),
            min_minus: (rx + 20 + half, mrow, 48, 34),
            min_plus: (rx + 140 + half, mrow, 48, 34),
        };
    }

    let cw = (width - 2 * MARGIN).max(200);
    let gap = 6;
    let h1 = (avail_h * 32 / 100).clamp(64, 100);
    let h2 = (avail_h * 34 / 100).clamp(64, 108);
    let h3 = (avail_h - h1 - h2 - 2 * gap).clamp(64, 108);
    let y1 = y0;
    let y2 = y1 + h1 + gap;
    let y3 = y2 + h2 + gap;
    let btn_h = if h2 >= 88 { 32 } else { 26 };

    Layout {
        back_btn,
        sync_card: (MARGIN, y1, cw, h1),
        sync_btn: (MARGIN + cw - 98, y1 + (h1 - btn_h - 6).max(24), 88, btn_h),
        manual_card: (MARGIN, y2, cw, h2),
        hr_minus: (MARGIN + 10, y2 + (h2 - btn_h - 8).max(28), 40, btn_h),
        hr_plus: (MARGIN + 114, y2 + (h2 - btn_h - 8).max(28), 40, btn_h),
        min_minus: (MARGIN + 172.min(cw - 140), y2 + (h2 - btn_h - 8).max(28), 40, btn_h),
        min_plus: (MARGIN + (172.min(cw - 140) + 104), y2 + (h2 - btn_h - 8).max(28), 40, btn_h),
        tz_card: (MARGIN, y3, cw, h3),
        tz_minus: (MARGIN + 10, y3 + (h3 - btn_h - 8).max(28), 40, btn_h),
        tz_plus: (MARGIN + 124, y3 + (h3 - btn_h - 8).max(28), 40, btn_h),
        fmt_btn: (MARGIN + cw - 104, y3 + (h3 - btn_h - 8).max(28), 94, btn_h),
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let w = canvas.width();
    let h = canvas.height();
    let l = geometry(w, h);

    if h >= 240 {
        components::screen_header(canvas, MARGIN, super::super::screens::top_bar_h(h) + 8, "Date & Time", "Server sync, TZ & 12/24H");
    }
    if l.back_btn.2 > 0 {
        components::button(
            canvas,
            l.back_btn,
            "< Settings",
            ButtonStyle::Secondary,
            components::is_pressed(frame.press_pos, l.back_btn, 4),
        );
    }

    let tz = time::tz_offset_hours();
    let use_24h = time::use_24h();
    let (cur_h, cur_m, cur_s, synced) = match time::wall_hms() {
        Some((hh, mm, ss)) => (hh, mm, ss, true),
        None => {
            let secs = frame.now_ms / 1000;
            (
                ((secs / 3600) % 24) as u8,
                ((secs / 60) % 60) as u8,
                (secs % 60) as u8,
                false,
            )
        }
    };

    // 1. Live Clock & Server Sync Card
    let (sx, sy, sw, sh) = l.sync_card;
    components::card(canvas, sx, sy, sw, sh, "SERVER TIME SYNC", theme::BLUE, false);

    let mut clk = FmtBuf::<24>::new();
    time::format_clock(&mut clk, cur_h, cur_m, Some(cur_s));
    let clk_scale = if sw >= 210 && sh >= 100 { 3 } else { 2 };
    canvas.text(sx + 12, sy + 28, clk.as_str(), clk_scale, theme::text());

    let mut sub = FmtBuf::<44>::new();
    if let Some(dt) = time::wall_datetime() {
        time::format_date(&mut sub, &dt);
        let _ = write!(sub, " | UTC{:+}", tz);
    } else {
        let _ = write!(sub, "Not synced | UTC{:+}", tz);
    }
    // On compact (2-column) cards keep the date above the sync button.
    let sub_y = if h < 240 { sy + 50 } else { sy + sh - 18 };
    let sub_max = ((sw - 20) / 6).max(8) as usize;
    canvas.text(
        sx + 12,
        sub_y,
        truncate(sub.as_str(), sub_max),
        1,
        if synced { theme::GREEN } else { theme::AMBER },
    );

    components::button(
        canvas,
        l.sync_btn,
        "SYNC NOW",
        ButtonStyle::Primary,
        components::is_pressed(frame.press_pos, l.sync_btn, 4),
    );

    // 2. Manual Time Set Card
    let (mx, my, mw, mh) = l.manual_card;
    let manual_title = if h < 240 { "ADJUST TIME" } else { "MANUAL TIME ADJUST" };
    components::card(canvas, mx, my, mw, mh, manual_title, theme::VIOLET, false);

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
    let _ = write!(h_txt, "{:02}h", cur_h);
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
    let _ = write!(m_txt, "{:02}m", cur_m);
    canvas.text_center(min_mid_x, min_mid_y, m_txt.as_str(), 2, theme::text());
    components::button(
        canvas,
        l.min_plus,
        "+M",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, l.min_plus, 4),
    );

    // 3. Timezone & 12h/24h Mode Card (compact inline controls when height < 240)
    let (tx, ty, tw, th) = l.tz_card;
    if tw > 0 {
        components::card(canvas, tx, ty, tw, th, "TIMEZONE & 12H / 24H", theme::accent(), false);
    }

    components::button(
        canvas,
        l.tz_minus,
        "-",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, l.tz_minus, 4),
    );
    let show_tz_label = tw > 0 || h < 240;
    if show_tz_label {
        let tz_mid_x = if h < 240 {
            (l.tz_plus.0 + l.tz_plus.2 + l.fmt_btn.0) / 2
        } else {
            (l.tz_minus.0 + l.tz_minus.2 + l.tz_plus.0) / 2
        };
        let tz_mid_y = if h < 240 {
            l.tz_minus.1 + (l.tz_minus.3 - 8) / 2
        } else {
            l.tz_minus.1 + (l.tz_minus.3 - 14) / 2
        };
        let tz_scale = if h < 240 { 1 } else { 2 };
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
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let l = geometry(width, height);

    if in_rect(x, y, l.back_btn) {
        set_screen(Screen::Settings);
        return;
    }

    if in_rect(x, y, l.sync_btn) {
        #[cfg(feature = "drv-wifi-s3")]
        {
            if crate::drivers::net_s3::request_time_sync() {
                show_toast("Syncing time from server...");
            } else {
                show_toast("Connect Wi-Fi first");
            }
        }
        return;
    }

    let (cur_h, cur_m, cur_s) = time::wall_hms().unwrap_or((12, 0, 0));

    if in_rect(x, y, l.hr_minus) {
        time::set_wall_hms((cur_h + 23) % 24, cur_m, cur_s);
        mark_dirty();
        return;
    }
    if in_rect(x, y, l.hr_plus) {
        time::set_wall_hms((cur_h + 1) % 24, cur_m, cur_s);
        mark_dirty();
        return;
    }
    if in_rect(x, y, l.min_minus) {
        if cur_m == 0 && cur_h == 0 {
            time::shift_days(-1);
        }
        time::set_wall_hms(cur_h, (cur_m + 59) % 60, 0);
        mark_dirty();
        return;
    }
    if in_rect(x, y, l.min_plus) {
        if cur_m == 59 && cur_h == 23 {
            time::shift_days(1);
        }
        time::set_wall_hms(cur_h, (cur_m + 1) % 60, 0);
        mark_dirty();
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
        let next = !time::use_24h();
        config::set_clock_prefs(time::tz_offset_hours(), next);
        show_toast(if next { "24-hour mode" } else { "12-hour AM/PM mode" });
        mark_dirty();
    }
}

fn in_rect(x: i32, y: i32, r: (i32, i32, i32, i32)) -> bool {
    x >= r.0 - 4 && x < r.0 + r.2 + 4 && y >= r.1 - 4 && y < r.1 + r.3 + 4
}
