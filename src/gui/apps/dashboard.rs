//! Responsive System Dashboard: adapts cleanly across 320x240, 480x320, 480x480, 800x480, and 1024x600.

use core::fmt::Write;

use crate::board::BOARD;
use crate::kernel::time;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components;
use super::super::log;
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::{Screen, set_screen};
use super::{heap_percent, kib};

struct Layout {
    clock_net: (i32, i32, i32, i32),
    memory: (i32, i32, i32, i32),
    scheduler: (i32, i32, i32, i32),
    devices: (i32, i32, i32, i32),
    console: Option<(i32, i32, i32, i32)>,
}

fn geometry(width: i32, height: i32) -> Layout {
    let compact = height < 240;
    let top = super::super::screens::top_bar_h(height) + if compact { 4 } else { 8 };
    let gap = if width < 400 { 6 } else { 8 };
    let avail_w = (width - 2 * MARGIN).max(160);
    let avail_h = (height - FOOTER - top - if compact { 4 } else { 6 }).max(60);

    // Wide displays (>= 640px, e.g. 800x480, 1024x600): 4 cards across top + full-width console below.
    if width >= 640 {
        let card_w = (avail_w - 3 * gap) / 4;
        let show_console = avail_h >= 240;
        let card_h = if show_console {
            (avail_h * 52 / 100).clamp(140, 210)
        } else {
            avail_h
        };
        let c0 = (MARGIN, top, card_w, card_h);
        let c1 = (MARGIN + card_w + gap, top, card_w, card_h);
        let c2 = (MARGIN + 2 * (card_w + gap), top, card_w, card_h);
        let c3 = (MARGIN + 3 * (card_w + gap), top, avail_w - 3 * (card_w + gap), card_h);
        let console = if show_console {
            let cy = top + card_h + gap;
            let ch = (avail_h - card_h - gap).max(70);
            Some((MARGIN, cy, avail_w, ch))
        } else {
            None
        };
        return Layout {
            clock_net: c0,
            memory: c1,
            scheduler: c2,
            devices: c3,
            console,
        };
    }

    // Medium / Square / Compact displays (< 640px, e.g. 480x480, 480x320, 320x240):
    // 2x2 widget grid + optional console below when height allows.
    let card_w = (avail_w - gap) / 2;
    let right_w = avail_w - card_w - gap;
    let show_console = !compact && avail_h >= 300;
    let card_h = if show_console {
        (avail_h * 34 / 100).clamp(96, 146)
    } else {
        (avail_h - gap) / 2
    };
    let row2_y = top + card_h + gap;
    let row2_h = if show_console {
        card_h
    } else {
        (avail_h - card_h - gap).max(40)
    };

    let console = if show_console {
        let cy = row2_y + row2_h + gap;
        let ch = (top + avail_h - cy).max(64);
        Some((MARGIN, cy, avail_w, ch))
    } else {
        None
    };

    Layout {
        clock_net: (MARGIN, top, card_w, card_h),
        memory: (MARGIN + card_w + gap, top, right_w, card_h),
        scheduler: (MARGIN, row2_y, card_w, row2_h),
        devices: (MARGIN + card_w + gap, row2_y, right_w, row2_h),
        console,
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let l = geometry(canvas.width(), canvas.height());
    clock_net_card(canvas, l.clock_net, frame);
    memory_card(canvas, l.memory, frame);
    scheduler_card(canvas, l.scheduler, frame);
    devices_card(canvas, l.devices, frame);
    if let Some(c) = l.console {
        console_card(canvas, c, frame);
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let l = geometry(width, height);
    if super::super::in_rect(x, y, l.clock_net) {
        if crate::kernel::pkg::launch("time").is_ok() {
            set_screen(Screen::AppHost);
        } else {
            set_screen(Screen::Settings);
        }
    } else if super::super::in_rect(x, y, l.memory) || super::super::in_rect(x, y, l.scheduler) {
        set_screen(Screen::Tasks);
    } else if super::super::in_rect(x, y, l.devices) {
        if crate::kernel::pkg::launch("dimmer").is_ok() {
            set_screen(Screen::AppHost);
        } else {
            set_screen(Screen::Settings);
        }
    } else if let Some(c) = l.console {
        if super::super::in_rect(x, y, c) {
            if crate::kernel::pkg::launch("about").is_ok() {
                set_screen(Screen::AppHost);
            } else {
                set_screen(Screen::Settings);
            }
        }
    }
}

fn clock_net_card(canvas: &mut Canvas, rect: (i32, i32, i32, i32), frame: &Frame) {
    let (x, y, w, h) = rect;
    let compact = h < 70;
    components::card(
        canvas,
        x,
        y,
        w,
        h,
        "SYSTEM & TIME",
        theme::accent(),
        components::is_pressed(frame.press_pos, rect, 4),
    );

    let max_y = y + h - if compact { 6 } else { 10 };
    let mut row = y + if compact { 28 } else { 32 };

    // Live clock big readout
    let mut clk = FmtBuf::<20>::new();
    match time::wall_hms() {
        Some((hh, mm, ss)) => {
            if w >= 190 && time::use_24h() {
                time::format_clock(&mut clk, hh, mm, Some(ss));
            } else {
                time::format_clock(&mut clk, hh, mm, None);
            }
        }
        None => {
            let s = frame.now_ms / 1000;
            let _ = write!(clk, "{:02}:{:02}:{:02}", (s / 3600) % 24, (s / 60) % 60, s % 60);
        }
    }
    let scale = if w >= 180 && h >= 120 { 2 } else { 1 };
    canvas.text(x + 12, row, clk.as_str(), scale, theme::text());
    row += if scale == 2 { 22 } else if compact { 10 } else { 14 };

    let mut date_buf = FmtBuf::<28>::new();
    if let Some(dt) = time::wall_datetime() {
        time::format_date(&mut date_buf, &dt);
    } else {
        let _ = write!(
            date_buf,
            "UTC{:+} | {}",
            time::tz_offset_hours(),
            if time::use_24h() { "24H" } else { "12H" }
        );
    }
    if row + 10 <= max_y {
        canvas.text(x + 12, row, date_buf.as_str(), 1, theme::accent());
        row += 16;
    }

    if row + 12 <= max_y {
        let mut ip_buf = FmtBuf::<24>::new();
        #[cfg(feature = "drv-wifi-s3")]
        {
            if let Some(ip) = crate::drivers::net_s3::ip_addr() {
                let _ = write!(ip_buf, "{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]);
            } else {
                let _ = write!(ip_buf, "Offline");
            }
        }
        #[cfg(not(feature = "drv-wifi-s3"))]
        {
            let _ = write!(ip_buf, "Offline");
        }
        components::info_row(canvas, x, w, row, "IP", ip_buf.as_str());
        row += 16;
    }

    if row + 12 <= max_y {
        components::info_row(canvas, x, w, row, "CHIP", truncate(BOARD.chip, 12));
        row += 16;
    }

    if row + 12 <= max_y {
        let mut t_buf = FmtBuf::<16>::new();
        let _ = write!(t_buf, "{}/{}", frame.alive, frame.tasks.len());
        components::info_row(canvas, x, w, row, "TASKS", t_buf.as_str());
    }
}

fn memory_card(canvas: &mut Canvas, rect: (i32, i32, i32, i32), frame: &Frame) {
    let (x, y, w, h) = rect;
    let compact = h < 70;
    components::card(
        canvas,
        x,
        y,
        w,
        h,
        "MEMORY",
        theme::BLUE,
        components::is_pressed(frame.press_pos, rect, 4),
    );

    let max_y = y + h - 10;
    let percent = heap_percent(&frame.heap);
    let mut buf = FmtBuf::<24>::new();
    let _ = write!(buf, "{}%", percent);
    let pct_scale = if h >= 130 && w >= 170 {
        3
    } else if compact {
        1
    } else {
        2
    };
    canvas.text(
        x + 12,
        y + if compact { 29 } else { 32 },
        buf.as_str(),
        pct_scale,
        theme::level_color(percent),
    );
    canvas.text_right(
        x + w - 12,
        y + if compact { 29 } else { 38 },
        "SRAM",
        1,
        theme::text_faint(),
    );

    if compact {
        components::progress_bar(
            canvas,
            x + 12,
            y + 40,
            w - 24,
            5,
            percent.min(100) as u8,
            theme::level_color(percent),
        );
        return;
    }

    let bar_y = y + if pct_scale == 3 { 64 } else { 54 };
    if bar_y + 10 <= max_y {
        components::progress_bar(
            canvas,
            x + 12,
            bar_y,
            w - 24,
            8,
            percent.min(100) as u8,
            theme::level_color(percent),
        );
    }

    let mut row = bar_y + 16;
    if row + 12 <= max_y {
        buf.reset();
        kib(&mut buf, frame.heap.used);
        components::info_row(canvas, x, w, row, "USED", buf.as_str());
        row += 15;
    }
    if row + 12 <= max_y {
        buf.reset();
        kib(&mut buf, frame.heap.free);
        components::info_row(canvas, x, w, row, "FREE", buf.as_str());
        row += 15;
    }

    // Sparkline only when there is enough vertical room inside the card
    let spark_h = (max_y - row - 4).min(26);
    if spark_h >= 14 {
        let samples = &frame.history[..frame.history_len];
        canvas.sparkline(
            x + 12,
            row + 2,
            w - 24,
            spark_h,
            samples,
            theme::BLUE.shade(180),
            theme::divider(),
        );
    }
}

fn scheduler_card(canvas: &mut Canvas, rect: (i32, i32, i32, i32), frame: &Frame) {
    let (x, y, w, h) = rect;
    let compact = h < 70;
    components::card(
        canvas,
        x,
        y,
        w,
        h,
        "SCHEDULER",
        theme::VIOLET,
        components::is_pressed(frame.press_pos, rect, 4),
    );

    if compact {
        if let Some(task) = frame.tasks.first() {
            let row = y + 32;
            canvas.round_rect(x + 12, row + 2, 5, 5, 2, theme::state_color(task.state));
            canvas.text(
                x + 22,
                row,
                truncate(task.name, ((w - 64) / 6).max(4) as usize),
                1,
                theme::text(),
            );
            canvas.text_right(x + w - 12, row, truncate(task.state, 4), 1, theme::text_dim());
        } else {
            canvas.text(x + 12, y + 32, "No tasks", 1, theme::text_dim());
        }
        return;
    }

    let max_y = y + h - 20;
    let mut row = y + 32;
    let name_chars = ((w - 84) / 6).clamp(6, 14) as usize;

    for task in frame.tasks.iter() {
        if row + 12 > max_y {
            break;
        }
        canvas.round_rect(x + 12, row + 2, 5, 5, 2, theme::state_color(task.state));
        canvas.text(x + 22, row, truncate(task.name, name_chars), 1, theme::text());

        let mut polls = FmtBuf::<12>::new();
        let _ = write!(polls, "{}", task.polls);
        canvas.text_right(x + w - 12, row, polls.as_str(), 1, theme::text_dim());
        row += 16;
    }

    let mut summary = FmtBuf::<28>::new();
    let _ = write!(summary, "{} alive | {} total", frame.alive, frame.tasks.len());
    canvas.text(x + 12, y + h - 16, summary.as_str(), 1, theme::text_faint());
}

fn devices_card(canvas: &mut Canvas, rect: (i32, i32, i32, i32), frame: &Frame) {
    let (x, y, w, h) = rect;
    let compact = h < 70;
    components::card(
        canvas,
        x,
        y,
        w,
        h,
        "DEVICES",
        theme::GREEN,
        components::is_pressed(frame.press_pos, rect, 4),
    );

    #[cfg(feature = "drv-wifi-s3")]
    let wifi_txt = if crate::drivers::wifi_s3::connect_status()
        == crate::drivers::wifi_s3::ConnectStatus::Connected
    {
        "ONLINE"
    } else if frame.wifi_enabled {
        "ON"
    } else {
        "OFF"
    };
    #[cfg(not(feature = "drv-wifi-s3"))]
    let wifi_txt = "OFF";

    let mut bri = FmtBuf::<8>::new();
    let _ = write!(bri, "{}%", frame.brightness);

    let mut vol = FmtBuf::<8>::new();
    if let Some(v) = frame.audio_vol {
        let _ = write!(vol, "{}%", v);
    } else {
        let _ = write!(vol, "OFF");
    }

    #[cfg(feature = "drv-audio-es7210")]
    let mic_txt = if crate::drivers::es7210::is_ready() {
        "READY"
    } else {
        "OFF"
    };
    #[cfg(not(feature = "drv-audio-es7210"))]
    let mic_txt = "OFF";

    if compact {
        let mut network = FmtBuf::<28>::new();
        let _ = write!(
            network,
            "Wi {} BLE {}",
            wifi_txt,
            if frame.ble_enabled { "ON" } else { "OFF" }
        );
        let mut local = FmtBuf::<28>::new();
        let _ = write!(
            local,
            "Touch {} Light {}%",
            if frame.touch_ready { "OK" } else { "--" },
            frame.brightness
        );
        let max_chars = ((w - 24) / 6).max(8) as usize;
        canvas.text(x + 12, y + 31, truncate(network.as_str(), max_chars), 1, theme::text());
        canvas.text(x + 12, y + 41, truncate(local.as_str(), max_chars), 1, theme::text_dim());
        return;
    }

    let rows: [(&str, &str); 6] = [
        ("TOUCH", if frame.touch_ready { "READY" } else { "NONE" }),
        ("WI-FI", wifi_txt),
        ("BLE", if frame.ble_enabled { "READY" } else { "OFF" }),
        ("AUDIO", vol.as_str()),
        ("LIGHT", bri.as_str()),
        ("MIC", mic_txt),
    ];

    let max_y = y + h - 10;
    let mut row = y + 32;
    let step = if h >= 140 { 20 } else { 16 };
    for (k, v) in rows {
        if row + 10 > max_y {
            break;
        }
        components::info_row(canvas, x, w, row, k, v);
        row += step;
    }
}

fn console_card(canvas: &mut Canvas, rect: (i32, i32, i32, i32), frame: &Frame) {
    let (x, y, w, h) = rect;
    components::card(
        canvas,
        x,
        y,
        w,
        h,
        "CONSOLE",
        theme::AMBER,
        components::is_pressed(frame.press_pos, rect, 4),
    );

    let line_h = 13;
    let top_y = y + 30;
    let max_lines = ((h - 38) / line_h).max(1) as usize;
    let max_chars = ((w - 28) / 6).max(20) as usize;

    log::with_recent(max_lines, |lines| {
        let mut row = top_y;
        for line in lines {
            if row + 10 > y + h - 6 {
                break;
            }
            if let Ok(text) = core::str::from_utf8(line) {
                canvas.text(x + 12, row, truncate(text, max_chars), 1, theme::text_dim());
            }
            row += line_h;
        }
    });
}
