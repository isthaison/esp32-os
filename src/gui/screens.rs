//! GUI screens: dashboard, app launcher, task list and about page.
//!
//! Every screen is a pure function of the [`Frame`] snapshot, so rendering is
//! deterministic and never touches hardware directly.

use alloc::vec::Vec;
use core::fmt::Write;

use crate::board::BOARD;
use crate::drivers::display::{HEIGHT, WIDTH};
use crate::kernel::executor::TaskInfo;
use crate::kernel::heap::Stats;
use crate::kernel::time;
use crate::kernel::{NAME, VERSION};

use super::Screen;
use super::canvas::{Canvas, FmtBuf, truncate};
use super::log;
use super::theme::{self, Color};

/// Number of heap-usage samples kept for the sparkline.
pub const HISTORY: usize = 48;

const MARGIN: i32 = 20;
const TOP_BAR: i32 = 64;
const FOOTER: i32 = 40;

/// Everything a screen needs to render one frame.
pub struct Frame {
    pub screen: Screen,
    pub now_ms: u64,
    pub heap: Stats,
    pub tasks: Vec<TaskInfo>,
    pub spawned: u64,
    pub alive: usize,
    pub history: [u8; HISTORY],
    pub history_len: usize,
    pub touch_ready: bool,
}

/// Draw the current screen plus the persistent chrome (top bar and footer).
pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    canvas.fill(theme::BG);
    match frame.screen {
        Screen::Dashboard => dashboard(canvas, frame),
        Screen::Tasks => tasks(canvas, frame),
        Screen::About => about(canvas, frame),
        Screen::Apps => app_launcher(canvas, frame),
    }
    top_bar(canvas, frame);
    footer(canvas, frame);
}

/// First frame shown before the backlight is switched on.
pub fn splash(canvas: &mut Canvas) {
    let cx = canvas.width() / 2;
    canvas.fill(theme::BG);
    canvas.round_rect(cx - 44, 206, 88, 88, 22, theme::ACCENT);
    canvas.text(cx - 26, 224, "E", 5, theme::CHROME);
    canvas.text_center(cx, 322, "esp32-os", 4, theme::TEXT);
    canvas.text_center(cx, 374, "starting the display ...", 1, theme::TEXT_DIM);
}

// ── Chrome ──────────────────────────────────────────────────────────────────

fn top_bar(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    canvas.fill_rect(0, 0, width, TOP_BAR, theme::CHROME);
    canvas.hline(0, TOP_BAR - 1, width, theme::BORDER);

    // A highlight slowly travelling along the top edge.
    let span = width as u64 + 200;
    let phase = (frame.now_ms / 12 % span) as i32 - 100;
    canvas.hline(phase, 0, 110, theme::ACCENT);
    canvas.hline(phase + 8, 0, 56, theme::ACCENT_DARK);

    // Logo tile with an "E" monogram.
    canvas.round_rect(MARGIN, 18, 32, 32, 9, theme::ACCENT);
    canvas.text(MARGIN + 8, 26, "E", 2, theme::CHROME);

    canvas.text(MARGIN + 44, 13, NAME, 2, theme::TEXT);
    canvas.text_tracked(
        MARGIN + 44,
        37,
        "BARE-METAL KERNEL",
        1,
        theme::TEXT_FAINT,
        1,
    );

    // Centre: chip and panel description.
    let mut centre = FmtBuf::<48>::new();
    let _ = write!(centre, "{} | {}x{}", BOARD.chip, WIDTH, HEIGHT);
    canvas.text_center(width / 2, 18, centre.as_str(), 1, theme::TEXT_DIM);
    canvas.text_center(
        width / 2,
        34,
        "MIPI-DSI panel | 60 Hz",
        1,
        theme::TEXT_FAINT,
    );

    // Right: heap percentage and uptime.
    let percent = heap_percent(&frame.heap);
    let mut value = FmtBuf::<8>::new();
    let _ = write!(value, "{}%", percent);
    canvas.text_right(
        width - MARGIN - 168,
        14,
        value.as_str(),
        2,
        theme::level_color(percent),
    );
    canvas.text_right(width - MARGIN - 168, 38, "HEAP", 1, theme::TEXT_FAINT);

    let seconds = frame.now_ms / 1000;
    let mut clock = FmtBuf::<16>::new();
    let _ = write!(
        clock,
        "{:02}:{:02}:{:02}",
        (seconds / 3600) % 24,
        (seconds / 60) % 60,
        seconds % 60
    );
    canvas.text_right(width - MARGIN, 14, clock.as_str(), 2, theme::TEXT);
    canvas.text_right(width - MARGIN, 38, "UPTIME", 1, theme::TEXT_FAINT);
}

fn footer(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let y = canvas.height() - FOOTER;
    canvas.fill_rect(0, y, width, FOOTER, theme::CHROME);
    canvas.hline(0, y, width, theme::BORDER);

    let key = theme::ACCENT;
    let hint = theme::TEXT_DIM;

    let mut x = MARGIN;
    canvas.round_rect(x, y + 11, 36, 18, 5, theme::SURFACE_HI);
    canvas.text(x + 3, y + 15, "NEXT", 1, key);
    x += 44;
    canvas.text(x, y + 15, "touch to switch", 1, hint);

    x += 104;
    canvas.text(x, y + 15, "ui 1-4", 1, key);
    x += 56;
    canvas.text(x, y + 15, "jump", 1, hint);

    x += 56;
    canvas.text(x, y + 15, "help", 1, key);
    x += 40;
    canvas.text(x, y + 15, "commands", 1, hint);

    // Screen indicator on the right.
    let mut dot = width - MARGIN - Screen::ALL.len() as i32 * 20;
    for screen in Screen::ALL {
        if screen == frame.screen {
            canvas.round_rect(dot, y + 16, 16, 6, 3, theme::ACCENT);
        } else {
            canvas.round_rect(dot + 3, y + 17, 10, 4, 2, theme::TEXT_FAINT);
        }
        dot += 20;
    }
}

// ── Dashboard ───────────────────────────────────────────────────────────────

fn dashboard(canvas: &mut Canvas, frame: &Frame) {
    let top = TOP_BAR + 16;
    let card_w = 235;
    system_card(canvas, MARGIN, top, card_w, 196, frame);
    memory_card(canvas, 269, top, card_w, 196, frame);
    scheduler_card(canvas, 518, top, card_w, 196, frame);
    devices_card(canvas, 767, top, card_w, 196, frame);
    console_card(canvas, MARGIN, top + 210, 984, 254, frame);
}

fn card(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, title: &str, accent: Color) {
    canvas.round_rect(x, y + 3, w, h, 14, theme::SHADOW);
    canvas.round_rect(x, y, w, h, 14, theme::SURFACE);
    canvas.round_rect_stroke(x, y, w, h, 14, theme::BORDER);
    canvas.round_rect(x + 16, y + 17, 6, 6, 3, accent);
    canvas.text_tracked(x + 30, y + 14, title, 1, theme::TEXT_DIM, 1);
}

fn info_row(canvas: &mut Canvas, x: i32, w: i32, y: i32, label: &str, value: &str) {
    canvas.text_tracked(x + 18, y, label, 1, theme::TEXT_FAINT, 1);
    canvas.text_right(x + w - 18, y, value, 1, theme::TEXT);
}

fn system_card(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, frame: &Frame) {
    card(canvas, x, y, w, h, "SYSTEM", theme::ACCENT);

    let mut buffer = FmtBuf::<24>::new();
    let mut row = y + 44;

    info_row(canvas, x, w, row, "CHIP", BOARD.chip);
    row += 24;
    info_row(canvas, x, w, row, "BOARD", BOARD.short_name);
    row += 24;
    info_row(canvas, x, w, row, "CONSOLE", BOARD.console.as_str());
    row += 24;

    let _ = write!(buffer, "{} Hz", time::TICK_HZ);
    info_row(canvas, x, w, row, "TICK", buffer.as_str());
    row += 24;

    buffer.reset();
    let _ = write!(buffer, "{} alive / {}", frame.alive, frame.tasks.len());
    info_row(canvas, x, w, row, "TASKS", buffer.as_str());
    row += 24;

    info_row(canvas, x, w, row, "PLANES", "1");
}

fn memory_card(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, frame: &Frame) {
    card(canvas, x, y, w, h, "MEMORY", theme::BLUE);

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
    canvas.text_right(x + w - 18, y + 48, "heap in use", 1, theme::TEXT_FAINT);

    canvas.progress(
        x + 18,
        y + 92,
        w - 36,
        10,
        percent,
        theme::SURFACE_HI,
        theme::level_color(percent),
    );

    let mut row = y + 114;
    buffer.reset();
    kib(&mut buffer, frame.heap.used);
    info_row(canvas, x, w, row, "USED", buffer.as_str());
    row += 20;
    buffer.reset();
    kib(&mut buffer, frame.heap.free);
    info_row(canvas, x, w, row, "FREE", buffer.as_str());

    // Heap usage history (last `HISTORY` samples).
    let samples = &frame.history[..frame.history_len];
    canvas.sparkline(
        x + 18,
        y + 158,
        w - 36,
        24,
        samples,
        theme::BLUE.shade(180),
        theme::DIVIDER,
    );
}

fn scheduler_card(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, frame: &Frame) {
    card(canvas, x, y, w, h, "SCHEDULER", theme::VIOLET);

    canvas.text(x + 44, y + 44, "ID", 1, theme::TEXT_FAINT);
    canvas.text(x + 66, y + 44, "TASK", 1, theme::TEXT_FAINT);
    canvas.text_right(x + w - 18, y + 44, "POLLS", 1, theme::TEXT_FAINT);

    let mut row = y + 62;
    for task in frame.tasks.iter().take(5) {
        let mut id = FmtBuf::<8>::new();
        let _ = write!(id, "{}", task.id);
        canvas.text_right(x + 52, row, id.as_str(), 1, theme::TEXT_FAINT);

        let color = theme::state_color(task.state);
        canvas.round_rect(x + 60, row + 3, 5, 5, 2, color);
        canvas.text(x + 72, row, truncate(task.name, 12), 1, color);

        let mut polls = FmtBuf::<12>::new();
        let _ = write!(polls, "{}", task.polls);
        canvas.text_right(x + w - 18, row, polls.as_str(), 1, theme::TEXT_DIM);

        row += 21;
    }

    let mut summary = FmtBuf::<32>::new();
    let _ = write!(
        summary,
        "{} spawned | {} total",
        frame.spawned,
        frame.tasks.len()
    );
    canvas.text(x + 18, y + h - 24, summary.as_str(), 1, theme::TEXT_FAINT);
}

fn devices_card(canvas: &mut Canvas, x: i32, y: i32, w: i32, _h: i32, frame: &Frame) {
    card(canvas, x, y, w, 196, "DEVICES", theme::BLUE);
    let rows = [
        ("WI-FI", "NO RUST DRIVER"),
        ("BLUETOOTH", "NO RUST DRIVER"),
        ("C6 LINK", "NO RUST DRIVER"),
        (
            "TOUCH",
            if frame.touch_ready {
                "READY"
            } else {
                "NO INPUT"
            },
        ),
        ("SPEAKER", "NO RUST DRIVER"),
        ("MICROPHONE", "NO RUST DRIVER"),
        ("SD CARD", "NO RUST DRIVER"),
        ("CAMERA", "NO RUST DRIVER"),
    ];

    let mut row_y = y + 40;
    for (label, value) in rows {
        canvas.text(x + 16, row_y, label, 1, theme::TEXT_FAINT);
        let color = if value == "READY" {
            theme::GREEN
        } else {
            theme::AMBER
        };
        canvas.text_right(x + w - 14, row_y, value, 1, color);
        row_y += 21;
    }
}

fn console_card(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, frame: &Frame) {
    card(canvas, x, y, w, h, "CONSOLE", theme::GREEN);
    canvas.text_right(x + w - 18, y + 14, "serial mirror", 1, theme::TEXT_FAINT);

    let line_height = 14;
    let visible = ((h - 48) / line_height) as usize;
    let max_chars = ((w - 36) / 8) as usize;

    log::with_recent(visible, |lines| {
        let mut line_y = y + 40;
        let mut end_x = x + 18;

        for (index, line) in lines.iter().enumerate() {
            let text = core::str::from_utf8(line).unwrap_or("<binary>");
            let newest = index + 1 == lines.len();
            let color = if newest { theme::TEXT } else { theme::TEXT_DIM };
            end_x = canvas.text(x + 18, line_y, truncate(text, max_chars), 1, color);
            line_y += line_height;
        }

        if end_x < x + w - 24 {
            // Blinking block cursor at the end of the live line.
            let blink_on = (frame.now_ms / 500) % 2 == 0;
            if blink_on {
                canvas.fill_rect(end_x + 2, line_y - line_height + 1, 6, 8, theme::ACCENT);
            }
        }
    });
}

// ── Tasks ───────────────────────────────────────────────────────────────────

fn tasks(canvas: &mut Canvas, frame: &Frame) {
    let title_y = TOP_BAR + 26;
    canvas.text(MARGIN, title_y, "Tasks", 3, theme::TEXT);
    canvas.text_tracked(
        MARGIN,
        title_y + 34,
        "COOPERATIVE TASKS YIELD AT AWAIT POINTS; TAP A COUNTER TO STOP IT",
        1,
        theme::TEXT_DIM,
        1,
    );

    let mut badge = FmtBuf::<16>::new();
    let _ = write!(badge, "{} alive", frame.alive);
    let badge_w = Canvas::text_width(badge.as_str(), 1) + 20;
    canvas.round_rect(
        canvas_width(canvas) - MARGIN - badge_w,
        title_y + 4,
        badge_w,
        20,
        10,
        theme::SURFACE_HI,
    );
    canvas.text(
        canvas_width(canvas) - MARGIN - badge_w + 10,
        title_y + 10,
        badge.as_str(),
        1,
        theme::GREEN,
    );

    let panel_y = title_y + 62;
    let panel_h = canvas.height() - FOOTER - 20 - panel_y;
    let panel_w = canvas.width() - 2 * MARGIN;
    card(
        canvas,
        MARGIN,
        panel_y,
        panel_w,
        panel_h,
        "RUNNING TASKS",
        theme::ACCENT,
    );
    canvas.text_right(
        MARGIN + panel_w - 24,
        panel_y + 14,
        "tap app-counter row to stop",
        1,
        theme::TEXT_FAINT,
    );

    // Header row.
    let header_y = panel_y + 42;
    canvas.text(MARGIN + 24, header_y, "ID", 1, theme::TEXT_FAINT);
    canvas.text(MARGIN + 80, header_y, "NAME", 1, theme::TEXT_FAINT);
    canvas.text(MARGIN + 380, header_y, "STATE", 1, theme::TEXT_FAINT);
    canvas.text_right(
        MARGIN + panel_w - 24,
        header_y,
        "POLLS",
        1,
        theme::TEXT_FAINT,
    );

    let rows = ((panel_h - 96) / 25) as usize;
    let mut row_y = panel_y + 60;

    for (index, task) in frame.tasks.iter().take(rows).enumerate() {
        if index % 2 == 0 {
            canvas.round_rect(
                MARGIN + 12,
                row_y - 5,
                panel_w - 24,
                22,
                6,
                theme::SURFACE_HI,
            );
        }

        let color = theme::state_color(task.state);

        let mut id = FmtBuf::<8>::new();
        let _ = write!(id, "{}", task.id);
        canvas.text_right(MARGIN + 52, row_y, id.as_str(), 1, theme::TEXT_DIM);

        canvas.round_rect(MARGIN + 66, row_y + 3, 5, 5, 2, color);
        canvas.text(MARGIN + 80, row_y, truncate(task.name, 32), 1, theme::TEXT);

        canvas.text(MARGIN + 380, row_y, task.state, 1, color);

        let mut polls = FmtBuf::<12>::new();
        let _ = write!(polls, "{}", task.polls);
        canvas.text_right(
            MARGIN + panel_w - 24,
            row_y,
            polls.as_str(),
            1,
            theme::TEXT_DIM,
        );

        row_y += 25;
    }

    let mut summary = FmtBuf::<48>::new();
    let _ = write!(
        summary,
        "{} tasks tracked | {} alive | {} spawned since boot",
        frame.tasks.len(),
        frame.alive,
        frame.spawned
    );
    canvas.text(
        MARGIN + 24,
        panel_y + panel_h - 26,
        summary.as_str(),
        1,
        theme::TEXT_FAINT,
    );
}

// ── App launcher ────────────────────────────────────────────────────────────

fn app_launcher(canvas: &mut Canvas, frame: &Frame) {
    let title_y = TOP_BAR + 26;
    canvas.text(MARGIN, title_y, "Applications", 3, theme::TEXT);
    canvas.text(
        MARGIN,
        title_y + 34,
        "Launch a view or run independent background tasks",
        1,
        theme::TEXT_DIM,
    );

    let running = frame
        .tasks
        .iter()
        .filter(|task| task.name == "app-counter" && task.state != "finished")
        .count();
    let cards = [
        (
            "SYSTEM MONITOR",
            "Heap, scheduler and device status",
            theme::BLUE,
        ),
        ("TASK MANAGER", "Inspect running tasks", theme::VIOLET),
        ("ABOUT", "Build and kernel information", theme::ACCENT),
        (
            "START COUNTER",
            "Run another background counter",
            theme::GREEN,
        ),
        ("STOP COUNTER", "Stop the newest app counter", theme::RED),
        (
            "DEVICE STATUS",
            "Wi-Fi, Bluetooth, audio, SD, camera",
            theme::AMBER,
        ),
    ];

    let xs = [MARGIN, 352, 684];
    let ys = [164, 310];
    for (index, (title, description, accent)) in cards.iter().enumerate() {
        let x = xs[index % 3];
        let y = ys[index / 3];
        card(canvas, x, y, 320, 128, title, *accent);
        canvas.text(x + 20, y + 52, description, 1, theme::TEXT_DIM);
        if index == 3 {
            let mut count = FmtBuf::<24>::new();
            let _ = write!(count, "{} / {} running", running, super::MAX_APP_COUNTERS);
            canvas.text(x + 20, y + 84, count.as_str(), 1, theme::GREEN);
        }
    }

    canvas.text(
        MARGIN,
        464,
        "Rust-only build: C6 radio, audio, SD card and camera drivers are not implemented.",
        1,
        theme::TEXT_FAINT,
    );
}

// ── About ───────────────────────────────────────────────────────────────────

fn about(canvas: &mut Canvas, frame: &Frame) {
    let top = TOP_BAR + 34;
    let width = canvas.width();

    canvas.round_rect(MARGIN, top, 116, 116, 26, theme::ACCENT);
    canvas.text(MARGIN + 30, top + 30, "E", 7, theme::CHROME);

    canvas.text(MARGIN + 144, top + 4, NAME, 5, theme::TEXT);
    canvas.text(
        MARGIN + 146,
        top + 56,
        "A bare-metal operating system kernel",
        1,
        theme::TEXT_DIM,
    );
    canvas.text(
        MARGIN + 146,
        top + 72,
        "for the ESP32-S3 and ESP32-P4",
        1,
        theme::TEXT_DIM,
    );

    let version = alloc::format!("v{}", VERSION);
    let pill_w = Canvas::text_width(&version, 1) + 20;
    canvas.round_rect(MARGIN + 146, top + 92, pill_w, 22, 11, theme::ACCENT_DARK);
    canvas.text(MARGIN + 156, top + 99, &version, 1, theme::ACCENT);

    let cards_y = top + 146;
    let card_w = (width - 2 * MARGIN - 16) / 2;
    card(canvas, MARGIN, cards_y, card_w, 210, "BUILD", theme::BLUE);
    card(
        canvas,
        MARGIN + card_w + 16,
        cards_y,
        width - 2 * MARGIN - card_w - 16,
        210,
        "WHAT IS INSIDE",
        theme::VIOLET,
    );

    build_panel(canvas, MARGIN, cards_y, card_w, 210, frame);

    let features = [
        "no_std kernel",
        "cooperative scheduler",
        "touch controls",
        "app launcher",
        "async timers",
        "kernel heap",
        "UART shell",
        "MIPI-DSI display",
        "PSRAM framebuffers",
        "multi-chip build",
        "panic handler",
        "shell commands",
    ];
    let mut fx = MARGIN + card_w + 34;
    let limit = width - MARGIN - 18;
    let mut fy = cards_y + 46;
    for feature in features {
        let pill = Canvas::text_width(feature, 1) + 20;
        if fx + pill > limit {
            fx = MARGIN + card_w + 34;
            fy += 30;
        }
        pill_chip(canvas, fx, fy, feature);
        fx += pill + 8;
    }

    let tip_y = cards_y + 226;
    canvas.round_rect(MARGIN, tip_y, width - 2 * MARGIN, 58, 12, theme::SURFACE);
    canvas.round_rect_stroke(MARGIN, tip_y, width - 2 * MARGIN, 58, 12, theme::BORDER);
    canvas.round_rect(MARGIN + 16, tip_y + 20, 6, 18, 3, theme::ACCENT);
    canvas.text(
        MARGIN + 34,
        tip_y + 16,
        "Touch the footer to switch screens. Over serial, use 'ui next', 'ui 4', 'ui off'.",
        1,
        theme::TEXT_DIM,
    );
    canvas.text(
        MARGIN + 34,
        tip_y + 32,
        "The CONSOLE panel mirrors the serial shell in real time.",
        1,
        theme::TEXT_FAINT,
    );
}

fn build_panel(canvas: &mut Canvas, x: i32, y: i32, w: i32, _h: i32, frame: &Frame) {
    let mut row = y + 42;
    let target = if cfg!(feature = "chip-esp32p4") {
        "riscv32imafc"
    } else {
        "xtensa-esp32s3"
    };
    let profile = if cfg!(debug_assertions) {
        "debug (dev)"
    } else {
        "release"
    };

    info_row(canvas, x, w, row, "TARGET", target);
    row += 25;
    info_row(canvas, x, w, row, "PROFILE", profile);
    row += 25;
    info_row(canvas, x, w, row, "HAL", "esp-hal 1.2.3");
    row += 25;
    info_row(canvas, x, w, row, "DISPLAY", "1024x600 MIPI-DSI");
    row += 25;
    info_row(canvas, x, w, row, "CONSOLE", BOARD.console.as_str());
    row += 25;

    let seconds = frame.now_ms / 1000;
    let mut uptime = FmtBuf::<16>::new();
    let _ = write!(
        uptime,
        "{:02}:{:02}:{:02}",
        (seconds / 3600) % 24,
        (seconds / 60) % 60,
        seconds % 60
    );
    info_row(canvas, x, w, row, "UPTIME", uptime.as_str());
}

fn pill_chip(canvas: &mut Canvas, x: i32, y: i32, text: &str) {
    let w = Canvas::text_width(text, 1) + 20;
    canvas.round_rect(x, y, w, 22, 11, theme::ACCENT_DARK);
    canvas.text(x + 10, y + 7, text, 1, theme::ACCENT);
}

// ── Helpers ─────────────────────────────────────────────────────────────────

fn canvas_width(canvas: &Canvas) -> i32 {
    canvas.width()
}

fn heap_percent(stats: &Stats) -> u32 {
    if stats.total == 0 {
        0
    } else {
        (stats.used * 100 / stats.total) as u32
    }
}

/// Format a byte count as KiB with one decimal (no allocation).
fn kib(buffer: &mut FmtBuf<24>, bytes: usize) {
    let tenths = (bytes as u64 * 10 + 512) / 1024;
    let _ = write!(buffer, "{}.{} KiB", tenths / 10, tenths % 10);
}
