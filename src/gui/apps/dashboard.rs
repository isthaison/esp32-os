//! Dashboard app: system overview, memory sparkline, scheduler, devices & console mirror.

use core::fmt::Write;

use crate::board::BOARD;
use crate::kernel::time;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components;
use super::super::log;
use super::super::screens::{Frame, FOOTER, MARGIN, TOP_BAR};
use super::super::theme;
use super::super::{Screen, set_screen};
use super::{heap_percent, kib};

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let top = TOP_BAR + 12;
    let gap = 10;
    let avail_w = canvas.width() - 2 * MARGIN;

    if canvas.width() < 640 {
        let card_w = (avail_w - gap) / 2;
        let card_h = 112;
        system_card(canvas, MARGIN, top, card_w, card_h, frame);
        memory_card(canvas, MARGIN + card_w + gap, top, card_w, card_h, frame);
        scheduler_card(canvas, MARGIN, top + card_h + gap, card_w, card_h, frame);
        devices_card(
            canvas,
            MARGIN + card_w + gap,
            top + card_h + gap,
            card_w,
            card_h,
            frame,
        );
        let console_y = top + 2 * (card_h + gap);
        let console_h = (canvas.height() - FOOTER - 10 - console_y).max(80);
        console_card(canvas, MARGIN, console_y, avail_w, console_h, frame);
    } else {
        let card_w = (avail_w - 3 * 12) / 4;
        let card_h = if canvas.height() >= 560 { 196 } else { 158 };
        system_card(canvas, MARGIN, top, card_w, card_h, frame);
        memory_card(canvas, MARGIN + card_w + 12, top, card_w, card_h, frame);
        scheduler_card(canvas, MARGIN + 2 * (card_w + 12), top, card_w, card_h, frame);
        devices_card(canvas, MARGIN + 3 * (card_w + 12), top, card_w, card_h, frame);

        let console_y = top + card_h + 12;
        let console_h = canvas.height() - FOOTER - 12 - console_y;
        console_card(canvas, MARGIN, console_y, avail_w, console_h, frame);
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let top = TOP_BAR + 12;
    let avail_w = width - 40;
    if width < 640 {
        let card_w = (avail_w - 10) / 2;
        let card_h = 112;
        if super::super::in_rect(x, y, (20, top, card_w, card_h)) {
            set_screen(Screen::About);
        } else if super::super::in_rect(x, y, (20 + card_w + 10, top, card_w, card_h))
            || super::super::in_rect(x, y, (20, top + card_h + 10, card_w, card_h))
        {
            set_screen(Screen::Tasks);
        } else if super::super::in_rect(x, y, (20 + card_w + 10, top + card_h + 10, card_w, card_h))
        {
            set_screen(Screen::Control);
        }
    } else {
        let card_w = (avail_w - 36) / 4;
        let card_h = if height >= 560 { 196 } else { 158 };
        if super::super::in_rect(x, y, (20, top, card_w, card_h)) {
            set_screen(Screen::About);
        } else if super::super::in_rect(x, y, (20 + card_w + 12, top, card_w * 2 + 12, card_h)) {
            set_screen(Screen::Tasks);
        } else if super::super::in_rect(x, y, (20 + 3 * (card_w + 12), top, card_w, card_h)) {
            set_screen(Screen::Control);
        }
    }
}

fn system_card(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, frame: &Frame) {
    components::card(
        canvas,
        x,
        y,
        w,
        h,
        "SYSTEM",
        theme::accent(),
        components::is_pressed(frame.press_pos, (x, y, w, h), 4),
    );

    let mut buffer = FmtBuf::<24>::new();
    let mut row = y + 44;

    components::info_row(canvas, x, w, row, "CHIP", BOARD.chip);
    row += 24;
    components::info_row(canvas, x, w, row, "BOARD", BOARD.short_name);
    row += 24;
    components::info_row(canvas, x, w, row, "CONSOLE", BOARD.console.as_str());
    row += 24;

    let _ = write!(buffer, "{} Hz", time::TICK_HZ);
    components::info_row(canvas, x, w, row, "TICK", buffer.as_str());
    row += 24;

    buffer.reset();
    let _ = write!(buffer, "{} alive / {}", frame.alive, frame.tasks.len());
    components::info_row(canvas, x, w, row, "TASKS", buffer.as_str());
    row += 24;

    components::info_row(canvas, x, w, row, "PLANES", "1");
}

fn memory_card(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, frame: &Frame) {
    components::card(
        canvas,
        x,
        y,
        w,
        h,
        "MEMORY",
        theme::BLUE,
        components::is_pressed(frame.press_pos, (x, y, w, h), 4),
    );

    let percent = heap_percent(&frame.heap);
    let mut buffer = FmtBuf::<24>::new();
    let _ = write!(buffer, "{}%", percent);
    canvas.text(
        x + 18,
        y + 42,
        buffer.as_str(),
        3,
        theme::level_color(percent),
    );
    canvas.text_right(x + w - 18, y + 48, "heap in use", 1, theme::text_faint());

    components::progress_bar(
        canvas,
        x + 18,
        y + 92,
        w - 36,
        10,
        percent.min(100) as u8,
        theme::level_color(percent),
    );

    let mut row = y + 114;
    buffer.reset();
    kib(&mut buffer, frame.heap.used);
    components::info_row(canvas, x, w, row, "USED", buffer.as_str());
    row += 20;
    buffer.reset();
    kib(&mut buffer, frame.heap.free);
    components::info_row(canvas, x, w, row, "FREE", buffer.as_str());
    if h >= 190 {
        row += 20;
        buffer.reset();
        kib(&mut buffer, frame.heap.peak_used);
        components::info_row(canvas, x, w, row, "PEAK", buffer.as_str());
    }

    let samples = &frame.history[..frame.history_len];
    canvas.sparkline(
        x + 18,
        y + 158,
        w - 36,
        24,
        samples,
        theme::BLUE.shade(180),
        theme::divider(),
    );
}

fn scheduler_card(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, frame: &Frame) {
    components::card(
        canvas,
        x,
        y,
        w,
        h,
        "SCHEDULER",
        theme::VIOLET,
        components::is_pressed(frame.press_pos, (x, y, w, h), 4),
    );

    canvas.text(x + 44, y + 44, "ID", 1, theme::text_faint());
    canvas.text(x + 66, y + 44, "TASK", 1, theme::text_faint());
    canvas.text_right(x + w - 18, y + 44, "POLLS", 1, theme::text_faint());

    let mut row = y + 62;
    for task in frame.tasks.iter().take(5) {
        let mut id = FmtBuf::<8>::new();
        let _ = write!(id, "{}", task.id);
        canvas.text_right(x + 56, row, id.as_str(), 1, theme::text_dim());

        canvas.round_rect(x + 66, row + 3, 5, 5, 2, theme::state_color(task.state));
        canvas.text(x + 78, row, truncate(task.name, 12), 1, theme::text());

        let mut polls = FmtBuf::<12>::new();
        let _ = write!(polls, "{}", task.polls);
        canvas.text_right(x + w - 18, row, polls.as_str(), 1, theme::text_dim());

        row += 21;
    }

    let mut summary = FmtBuf::<32>::new();
    let _ = write!(summary, "{} spawned | {} total", frame.spawned, frame.tasks.len());
    canvas.text(x + 18, y + h - 24, summary.as_str(), 1, theme::text_faint());
}

fn devices_card(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, frame: &Frame) {
    components::card(
        canvas,
        x,
        y,
        w,
        h,
        "DEVICES",
        theme::BLUE,
        components::is_pressed(frame.press_pos, (x, y, w, h), 4),
    );
    let speaker = if frame.audio_vol.is_some() {
        "READY"
    } else {
        "NO DRIVER"
    };
    #[cfg(feature = "drv-audio-es7210")]
    let mic = if crate::drivers::es7210::is_ready() {
        "READY"
    } else {
        "NO DRIVER"
    };
    #[cfg(not(feature = "drv-audio-es7210"))]
    let mic = if frame.audio_vol.is_some() && cfg!(feature = "chip-esp32p4") {
        "READY"
    } else {
        "NO DRIVER"
    };
    let rows = [
        (
            "TOUCH",
            if frame.touch_ready {
                "READY"
            } else {
                "NO INPUT"
            },
        ),
        ("SPEAKER", speaker),
        ("MICROPHONE", mic),
        (
            "DISPLAY",
            if cfg!(feature = "has-display") {
                "READY"
            } else {
                "NONE"
            },
        ),
        (
            "IO EXP",
            if cfg!(any(feature = "drv-tca9554", feature = "drv-ch422g")) {
                "READY"
            } else {
                "NONE"
            },
        ),
        (
            "WI-FI",
            if cfg!(feature = "drv-wifi-s3") || cfg!(feature = "chip-esp32p4") {
                if frame.wifi_enabled {
                    "READY"
                } else {
                    "OFF"
                }
            } else if frame.wifi_enabled {
                "ON (NO DRV)"
            } else {
                "OFF"
            },
        ),
        (
            "BLUETOOTH",
            if frame.ble_enabled {
                if cfg!(feature = "chip-esp32p4") {
                    "READY"
                } else {
                    "ON (NO DRV)"
                }
            } else {
                "OFF"
            },
        ),
    ];

    let max_rows = ((h - 44) / 18).max(0) as usize;
    let mut row_y = y + 36;
    for (label, value) in rows.into_iter().take(max_rows) {
        canvas.text(x + 14, row_y, label, 1, theme::text_faint());
        let color = if value == "READY" {
            theme::GREEN
        } else {
            theme::AMBER
        };
        canvas.text_right(x + w - 12, row_y, value, 1, color);
        row_y += 18;
    }
}

fn console_card(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, frame: &Frame) {
    components::card(canvas, x, y, w, h, "CONSOLE", theme::GREEN, false);
    canvas.text_right(x + w - 18, y + 14, "serial mirror", 1, theme::text_faint());

    let line_height = 14;
    let visible = ((h - 48) / line_height) as usize;
    let max_chars = ((w - 36) / 8) as usize;

    log::with_recent(visible, |lines| {
        let mut line_y = y + 40;
        let mut end_x = x + 18;

        for (index, line) in lines.iter().enumerate() {
            let text = core::str::from_utf8(line).unwrap_or("<binary>");
            let newest = index + 1 == lines.len();
            let color = if newest { theme::text() } else { theme::text_dim() };
            end_x = canvas.text(x + 18, line_y, truncate(text, max_chars), 1, color);
            line_y += line_height;
        }

        if end_x < x + w - 24 && (frame.now_ms / 500) % 2 == 0 {
            canvas.fill_rect(end_x + 2, line_y - line_height + 1, 6, 8, theme::accent());
        }
    });
}
