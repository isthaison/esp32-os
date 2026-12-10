//! Task Manager app: inspect running cooperative tasks, spawn/stop counters, and scroll.

use core::fmt::Write;

use crate::kernel::executor;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components::{self, ButtonStyle, TextAlign, TextProps, TextStyle};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::{STATE, in_rect, show_toast, spawn_counter_app};

pub fn list_rect(width: i32, height: i32) -> (i32, i32, i32, i32) {
    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 28;
        let h = (height - FOOTER - top - 6).max(44);
        return (MARGIN + 6, top, width - 2 * MARGIN - 12, h);
    }
    let narrow = width < 640;
    let title_y = super::super::screens::top_bar_h(height) + if narrow { 14 } else { 26 };
    let panel_y = title_y + if narrow { 42 } else { 62 };
    let panel_h = height - FOOTER - 12 - panel_y;
    let panel_w = width - 2 * MARGIN;
    (MARGIN + 12, panel_y + 52, panel_w - 24, (panel_h - 80).max(22))
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let compact = height < 240;
    let narrow = width < 640;
    let title_y = super::super::screens::top_bar_h(height) + if compact { 4 } else if narrow { 14 } else { 26 };
    if compact {
        canvas.text(MARGIN, title_y + 4, "Tasks", 1, theme::text());
    } else {
        components::screen_header(
            canvas,
            MARGIN,
            title_y,
            "Tasks",
            if narrow { "Tap counter to stop" } else { "Cooperative tasks | tap counter to stop" },
        );
    }

    let spawn_w = 82;
    let spawn_x = canvas.width() - MARGIN - spawn_w;
    let spawn_rect = (spawn_x, title_y + 2, spawn_w, 22);
    components::button(
        canvas,
        spawn_rect,
        "+ SPAWN",
        ButtonStyle::Primary,
        components::is_pressed(frame.press_pos, spawn_rect, 4),
    );

    let mut badge = FmtBuf::<16>::new();
    let _ = write!(badge, "{} alive", frame.alive);
    let badge_w = Canvas::text_width(badge.as_str(), 1) + 18;
    let badge_x = spawn_x - badge_w - 8;
    canvas.round_rect(badge_x, title_y + 3, badge_w, 20, 10, theme::surface_hi());
    canvas.text(badge_x + 9, title_y + 9, badge.as_str(), 1, theme::GREEN);

    let panel_y = title_y + if compact { 24 } else if narrow { 42 } else { 62 };
    let panel_h = (height - FOOTER - if compact { 4 } else { 12 } - panel_y).max(60);
    let panel_w = width - 2 * MARGIN;
    if !compact {
        components::card(
            canvas,
            MARGIN,
            panel_y,
            panel_w,
            panel_h,
            "RUNNING TASKS",
            theme::accent(),
            false,
        );
        if !narrow {
            canvas.text_right(
                MARGIN + panel_w - 24,
                panel_y + 14,
                "tap app-counter row to stop",
                1,
                theme::text_faint(),
            );
        }
    }

    let state_x = if width < 360 {
        MARGIN + 150
    } else if panel_w < 500 {
        MARGIN + 224
    } else {
        MARGIN + 380
    };
    let name_max = if width < 360 { 11 } else if panel_w < 500 { 16 } else { 32 };

    if !compact {
        let header_y = panel_y + 38;
        canvas.text(MARGIN + 20, header_y, "ID", 1, theme::text_faint());
        canvas.text(MARGIN + 72, header_y, "NAME", 1, theme::text_faint());
        canvas.text(state_x, header_y, "STATE", 1, theme::text_faint());
        canvas.text_right(MARGIN + panel_w - 18, header_y, "POLLS", 1, theme::text_faint());
    }

    let rect = list_rect(canvas.width(), canvas.height());
    let tasks_slice = &frame.tasks;
    components::scroll_list(
        canvas,
        rect,
        tasks_slice.len(),
        22,
        3,
        frame.tasks_scroll,
        frame.press_pos,
        |canvas, row_rect, index, pressed| {
            let task = &tasks_slice[index];
            let stoppable = task.name == "app-counter" && task.state != "finished";
            if stoppable && pressed {
                canvas.round_rect(row_rect.0, row_rect.1, row_rect.2, row_rect.3, 6, theme::accent_dark());
                canvas.round_rect_stroke(row_rect.0, row_rect.1, row_rect.2, row_rect.3, 6, theme::RED);
            } else if index % 2 == 0 {
                canvas.round_rect(row_rect.0, row_rect.1, row_rect.2, row_rect.3, 6, theme::surface_hi());
            }

            let ry = row_rect.1 + 7;
            let color = theme::state_color(task.state);
            let mut id = FmtBuf::<8>::new();
            let _ = write!(id, "{}", task.id);
            canvas.text_right(row_rect.0 + 36, ry, id.as_str(), 1, theme::text_dim());
            canvas.round_rect(row_rect.0 + 46, ry + 3, 5, 5, 2, color);
            canvas.text(row_rect.0 + 60, ry, truncate(task.name, name_max), 1, theme::text());
            canvas.text(state_x, ry, task.state, 1, color);

            let mut polls = FmtBuf::<12>::new();
            let _ = write!(polls, "{}", task.polls);
            canvas.text_right(row_rect.0 + row_rect.2 - 6, ry, polls.as_str(), 1, theme::text_dim());
        },
    );

    if !compact {
        let mut summary = FmtBuf::<48>::new();
        let _ = write!(
            summary,
            "{} tasks tracked | {} alive | {} spawned since boot",
            frame.tasks.len(),
            frame.alive,
            frame.spawned
        );
        components::text(
            canvas,
            MARGIN + 24,
            panel_y + panel_h - 22,
            summary.as_str(),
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
    let title_y = super::super::screens::top_bar_h(height) + if compact { 4 } else if narrow { 14 } else { 26 };
    let spawn_rect = (width - MARGIN - 82, title_y + 2, 82, 22);
    if in_rect(x, y, spawn_rect) {
        spawn_counter_app();
        return;
    }

    let rect = list_rect(width, height);
    if !in_rect(x, y, rect) {
        return;
    }

    const ROW_STEP: i32 = 25;
    let scroll = STATE.with(|s| s.tasks_scroll);
    let offset = y - rect.1 + scroll;
    if offset < 0 {
        return;
    }
    let row = (offset / ROW_STEP) as usize;
    if offset % ROW_STEP <= 22 {
        if let Some(task) = executor::EXECUTOR.task_info().into_iter().nth(row) {
            if task.name == "app-counter" && task.state != "finished" {
                executor::EXECUTOR.kill(task.id);
                show_toast("Stopped counter task");
            }
        }
    }
}
