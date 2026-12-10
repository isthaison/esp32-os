//! About OS app: build info, kernel features & hardware target summary.

use core::fmt::Write;

use crate::board::BOARD;
use crate::kernel::{NAME, VERSION};

use super::super::canvas::{Canvas, FmtBuf};
use super::super::components::{self, TextProps, TextStyle};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, MARGIN};
use super::super::theme;

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 6;
        let card_h = (height - super::super::screens::FOOTER - top - 4).max(90);
        let lw = (width - 2 * MARGIN - 8) * 42 / 100;
        let rx = MARGIN + lw + 8;
        let rw = width - 2 * MARGIN - lw - 8;

        components::card(canvas, MARGIN, top, lw, card_h, "ESP32-OS", theme::accent(), false);
        icons::draw_os_logo(canvas, MARGIN + (lw - 42) / 2, top + 28, 42);
        let version = alloc::format!("v{}", VERSION);
        canvas.text_center(MARGIN + lw / 2, top + 76, &version, 1, theme::accent());
        canvas.text_center(MARGIN + lw / 2, top + 92, BOARD.short_name, 1, theme::text_dim());

        components::card(canvas, rx, top, rw, card_h, "BUILD", theme::BLUE, false);
        build_panel(canvas, rx, top, rw, card_h, frame);
        return;
    }

    let compact = height < 560;
    let top = super::super::screens::top_bar_h(height) + if compact { 16 } else { 34 };
    let logo_sz = if compact { 92 } else { 116 };

    icons::draw_os_logo(canvas, MARGIN, top, logo_sz);

    let text_x = MARGIN + logo_sz + 24;
    canvas.text(text_x, top + 2, NAME, if compact { 4 } else { 5 }, theme::text());
    components::text(
        canvas,
        text_x + 2,
        top + if compact { 40 } else { 56 },
        "Bare-metal ESP32 kernel",
        TextProps::new(TextStyle::Muted),
    );
    icons::draw(canvas, text_x + 2, top + if compact { 54 } else { 72 }, Icon::Chip, 1, theme::accent());
    components::text(
        canvas,
        text_x + 22,
        top + if compact { 58 } else { 76 },
        "ESP32-S3 / ESP32-P4",
        TextProps::new(TextStyle::Caption),
    );

    let version = alloc::format!("v{}", VERSION);
    let pill_y = top + if compact { 70 } else { 92 };
    components::pill_chip(canvas, text_x + 2, pill_y, &version, theme::accent(), theme::accent_dark());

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
            components::pill_chip(canvas, fx, fy, feature, theme::accent(), theme::accent_dark());
        }
        fx += pill + 8;
    }

    let tip_y = cards_y + cards_h + 12;
    let tip_h = if compact { 46 } else { 58 };
    canvas.round_rect(MARGIN, tip_y, width - 2 * MARGIN, tip_h, 12, theme::surface());
    canvas.round_rect_stroke(MARGIN, tip_y, width - 2 * MARGIN, tip_h, 12, theme::border());
    canvas.round_rect(MARGIN + 16, tip_y + (tip_h - 18) / 2, 6, 18, 3, theme::accent());
    canvas.text(
        MARGIN + 34,
        tip_y + if compact { 10 } else { 16 },
        "Swipe L/R to switch screens. Swipe up from bottom for Apps.",
        1,
        theme::text_dim(),
    );
    canvas.text(
        MARGIN + 34,
        tip_y + if compact { 26 } else { 32 },
        "The CONSOLE panel mirrors the serial shell in real time.",
        1,
        theme::text_faint(),
    );
}

fn build_panel(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, frame: &Frame) {
    let compact = canvas.height() < 240;
    let step = if compact {
        16
    } else if canvas.height() < 560 {
        22
    } else {
        25
    };
    let mut row = y + if compact { 30 } else { 42 };
    let bottom = y + h - 6;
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
    if row + 8 <= bottom {
        components::info_row(canvas, x, w, row, "TARGET", target);
        row += step;
    }
    if row + 8 <= bottom {
        components::info_row(canvas, x, w, row, "PROFILE", profile);
        row += step;
    }
    if row + 8 <= bottom {
        components::info_row(canvas, x, w, row, "HAL", "esp-hal 1.2.3");
        row += step;
    }
    if row + 8 <= bottom {
        components::info_row(canvas, x, w, row, "DISPLAY", disp_buf.as_str());
        row += step;
    }
    if row + 8 <= bottom {
        components::info_row(canvas, x, w, row, "CONSOLE", BOARD.console.as_str());
        row += step;
    }

    let seconds = frame.now_ms / 1000;
    let mut uptime = FmtBuf::<16>::new();
    let _ = write!(
        uptime,
        "{:02}:{:02}:{:02}",
        (seconds / 3600) % 24,
        (seconds / 60) % 60,
        seconds % 60
    );
    if row + 8 <= bottom {
        components::info_row(canvas, x, w, row, "UPTIME", uptime.as_str());
    }
}
