//! GUI App Store & Package Manager: browse catalog, install, open, and uninstall `/apps` packages.

use core::fmt::Write;

use crate::kernel::pkg;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components::{self, ButtonStyle, TextAlign, TextProps, TextStyle};
use super::super::screens::{FOOTER, Frame, MARGIN, top_bar_h};
use super::super::{Screen, set_screen, show_toast, theme};

fn row_geometry(width: i32, height: i32) -> (i32, i32, i32) {
    let compact = height < 240;
    let start_y = top_bar_h(height) + if compact { 32 } else { 76 };
    let row_h = if compact { 30 } else { 52 };
    let gap = if compact { 4 } else { 8 };
    (start_y, row_h, gap)
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let compact = height < 240;
    let narrow = width < 640;

    let title_y = top_bar_h(height) + if compact { 4 } else { 20 };
    if compact {
        canvas.text(MARGIN, title_y + 4, "App Store", 1, theme::text());
    } else {
        components::screen_header(
            canvas,
            MARGIN,
            title_y,
            "App Store",
            "Install, launch, and remove Flash /apps packages",
        );
    }

    let mut badge = FmtBuf::<20>::new();
    let _ = write!(badge, "{}/{} apps", pkg::count(), pkg::MAX_PACKAGES);
    let bw = Canvas::text_width(badge.as_str(), 1) + 18;
    canvas.round_rect(width - MARGIN - bw, title_y + 3, bw, 20, 10, theme::surface_hi());
    canvas.text(width - MARGIN - bw + 9, title_y + 9, badge.as_str(), 1, theme::GREEN);

    let (start_y, row_h, gap) = row_geometry(width, height);
    let row_w = width - 2 * MARGIN;

    for (idx, item) in pkg::CATALOG.iter().enumerate() {
        let ry = start_y + (idx as i32) * (row_h + gap);
        if ry + row_h > height - FOOTER - 22 {
            break;
        }
        let installed = pkg::is_installed(item.id);
        canvas.round_rect(MARGIN, ry, row_w, row_h, 10, theme::surface());
        canvas.round_rect_stroke(
            MARGIN,
            ry,
            row_w,
            row_h,
            10,
            if installed { theme::accent() } else { theme::border() },
        );

        // Color badge dot
        let dot_s = if compact { 14 } else { 26 };
        let dot_y = ry + (row_h - dot_s) / 2;
        canvas.round_rect(MARGIN + 10, dot_y, dot_s, dot_s, 6, theme::Color(item.color));

        let tx = MARGIN + 10 + dot_s + 10;
        if compact {
            canvas.text(tx, ry + (row_h - 8) / 2, truncate(item.title, 12), 1, theme::text());
        } else {
            canvas.text(tx, ry + 11, item.title, 1, theme::text());
            if !narrow {
                canvas.text(tx, ry + 28, truncate(item.desc, 42), 1, theme::text_dim());
            } else {
                canvas.text(tx, ry + 28, truncate(item.desc, 22), 1, theme::text_dim());
            }
        }

        let bh = if compact { 22 } else { 28 };
        let by = ry + (row_h - bh) / 2;
        if installed {
            let rm_w = if narrow { 56 } else { 72 };
            let op_w = if narrow { 52 } else { 64 };
            let rm_rect = (MARGIN + row_w - rm_w - 8, by, rm_w, bh);
            let op_rect = (rm_rect.0 - op_w - 6, by, op_w, bh);
            components::button(
                canvas,
                op_rect,
                "OPEN",
                ButtonStyle::Success,
                components::is_pressed(frame.press_pos, op_rect, 4),
            );
            components::button(
                canvas,
                rm_rect,
                "REMOVE",
                ButtonStyle::Danger,
                components::is_pressed(frame.press_pos, rm_rect, 4),
            );
        } else {
            let inst_w = if narrow { 72 } else { 88 };
            let inst_rect = (MARGIN + row_w - inst_w - 8, by, inst_w, bh);
            components::button(
                canvas,
                inst_rect,
                "INSTALL",
                ButtonStyle::Primary,
                components::is_pressed(frame.press_pos, inst_rect, 4),
            );
        }
    }

    if !compact {
        components::text(
            canvas,
            MARGIN,
            height - FOOTER - 20,
            "Tip: run 'pkg fetch <id> <title> <host> <port> <path>' over Wi-Fi to install remote apps",
            TextProps {
                align: TextAlign::Left,
                ..TextProps::new(TextStyle::Caption)
            },
        );
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let compact = height < 240;
    let narrow = width < 640;
    let (start_y, row_h, gap) = row_geometry(width, height);
    let row_w = width - 2 * MARGIN;
    let bh = if compact { 22 } else { 28 };

    for (idx, item) in pkg::CATALOG.iter().enumerate() {
        let ry = start_y + (idx as i32) * (row_h + gap);
        if ry + row_h > height - FOOTER - 22 {
            break;
        }
        let by = ry + (row_h - bh) / 2;
        if pkg::is_installed(item.id) {
            let rm_w = if narrow { 56 } else { 72 };
            let op_w = if narrow { 52 } else { 64 };
            let rm_rect = (MARGIN + row_w - rm_w - 8, by, rm_w, bh);
            let op_rect = (rm_rect.0 - op_w - 6, by, op_w, bh);
            if components::hit_rect(x, y, op_rect, 4) {
                if pkg::launch(item.id).is_ok() {
                    set_screen(Screen::AppHost);
                }
                return;
            }
            if components::hit_rect(x, y, rm_rect, 4) {
                if pkg::remove(item.id).is_ok() {
                    show_toast("App removed");
                }
                return;
            }
        } else {
            let inst_w = if narrow { 72 } else { 88 };
            let inst_rect = (MARGIN + row_w - inst_w - 8, by, inst_w, bh);
            if components::hit_rect(x, y, inst_rect, 4) {
                match pkg::install(item.id, item.title, item.color, item.code) {
                    Ok(()) => show_toast("App installed"),
                    Err(e) => show_toast(e),
                }
                return;
            }
        }
    }
}
