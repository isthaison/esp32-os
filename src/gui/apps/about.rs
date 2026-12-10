//! About OS app: build info, kernel features & hardware target summary.

use core::fmt::Write;

use crate::board::BOARD;
use crate::kernel::{NAME, VERSION};

use super::super::canvas::{Canvas, FmtBuf};
use super::super::components::{self, TextProps, TextStyle};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, MARGIN, TOP_BAR};
use super::super::theme;

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let compact = canvas.height() < 560;
    let top = TOP_BAR + if compact { 16 } else { 34 };
    let width = canvas.width();
    let logo_sz = if compact { 92 } else { 116 };

    canvas.round_rect(MARGIN, top, logo_sz, logo_sz, 22, theme::ACCENT);
    canvas.text(
        MARGIN + if compact { 22 } else { 30 },
        top + if compact { 20 } else { 30 },
        "E",
        if compact { 6 } else { 7 },
        theme::CHROME,
    );

    let text_x = MARGIN + logo_sz + 24;
    canvas.text(text_x, top + 2, NAME, if compact { 4 } else { 5 }, theme::TEXT);
    components::text(
        canvas,
        text_x + 2,
        top + if compact { 40 } else { 56 },
        "Bare-metal ESP32 kernel",
        TextProps::new(TextStyle::Muted),
    );
    icons::draw(canvas, text_x + 2, top + if compact { 54 } else { 72 }, Icon::Chip, 1, theme::ACCENT);
    components::text(
        canvas,
        text_x + 22,
        top + if compact { 58 } else { 76 },
        "ESP32-S3 / ESP32-P4",
        TextProps::new(TextStyle::Caption),
    );

    let version = alloc::format!("v{}", VERSION);
    let pill_y = top + if compact { 70 } else { 92 };
    components::pill_chip(canvas, text_x + 2, pill_y, &version, theme::ACCENT, theme::ACCENT_DARK);

    let cards_y = top + logo_sz + if compact { 16 } else { 30 };
    let cards_h = if compact { 184 } else { 210 };
    let card_w = (width - 2 * MARGIN - 16) / 2;
    components::card(canvas, MARGIN, cards_y, card_w, cards_h, "BUILD", theme::BLUE, false);
    components::card(
        canvas,
        MARGIN + card_w + 16,
        cards_y,
        width - 2 * MARGIN - card_w - 16,
        cards_h,
        "WHAT IS INSIDE",
        theme::VIOLET,
        false,
    );

    build_panel(canvas, MARGIN, cards_y, card_w, cards_h, frame);

    let display_feat = if cfg!(feature = "chip-esp32p4") {
        "MIPI-DSI display"
    } else {
        "RGB565 LCD_CAM"
    };
    let features = [
        "no_std kernel",
        "cooperative scheduler",
        "touch controls",
        "app launcher",
        "async timers",
        "kernel heap",
        "UART shell",
        display_feat,
        "PSRAM framebuffers",
        "multi-chip build",
        "panic handler",
        "shell commands",
    ];
    let mut fx = MARGIN + card_w + 34;
    let limit = width - MARGIN - 18;
    let mut fy = cards_y + 42;
    for feature in features {
        let pill = Canvas::text_width(feature, 1) + 20;
        if fx + pill > limit {
            fx = MARGIN + card_w + 34;
            fy += if compact { 26 } else { 30 };
        }
        if fy + 22 <= cards_y + cards_h - 8 {
            components::pill_chip(canvas, fx, fy, feature, theme::ACCENT, theme::ACCENT_DARK);
        }
        fx += pill + 8;
    }

    let tip_y = cards_y + cards_h + 12;
    let tip_h = if compact { 46 } else { 58 };
    canvas.round_rect(MARGIN, tip_y, width - 2 * MARGIN, tip_h, 12, theme::SURFACE);
    canvas.round_rect_stroke(MARGIN, tip_y, width - 2 * MARGIN, tip_h, 12, theme::BORDER);
    canvas.round_rect(MARGIN + 16, tip_y + (tip_h - 18) / 2, 6, 18, 3, theme::ACCENT);
    canvas.text(
        MARGIN + 34,
        tip_y + if compact { 10 } else { 16 },
        "Swipe L/R to switch screens. Swipe up from bottom for Apps.",
        1,
        theme::TEXT_DIM,
    );
    canvas.text(
        MARGIN + 34,
        tip_y + if compact { 26 } else { 32 },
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
        "dev"
    } else {
        "release"
    };
    let mut disp_buf = FmtBuf::<24>::new();
    let _ = write!(
        disp_buf,
        "{}x{} {}",
        frame.width,
        frame.height,
        if cfg!(feature = "chip-esp32p4") {
            "MIPI-DSI"
        } else {
            "RGB565"
        }
    );
    let step = if canvas.height() < 560 { 22 } else { 25 };
    components::info_row(canvas, x, w, row, "TARGET", target);
    row += step;
    components::info_row(canvas, x, w, row, "PROFILE", profile);
    row += step;
    components::info_row(canvas, x, w, row, "HAL", "esp-hal 1.2.3");
    row += step;
    components::info_row(canvas, x, w, row, "DISPLAY", disp_buf.as_str());
    row += step;
    components::info_row(canvas, x, w, row, "CONSOLE", BOARD.console.as_str());
    row += step;

    let seconds = frame.now_ms / 1000;
    let mut uptime = FmtBuf::<16>::new();
    let _ = write!(
        uptime,
        "{:02}:{:02}:{:02}",
        (seconds / 3600) % 24,
        (seconds / 60) % 60,
        seconds % 60
    );
    components::info_row(canvas, x, w, row, "UPTIME", uptime.as_str());
}
