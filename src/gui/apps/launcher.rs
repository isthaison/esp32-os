//! Applications launcher grid.

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components;
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN, TOP_BAR};
use super::super::theme;
use super::super::{MAX_APP_COUNTERS, Screen, set_screen, spawn_counter_app, stop_counter_app};

pub struct Layout {
    pub cols: usize,
    pub tile_w: i32,
    pub tile_h: i32,
    xs_buf: [i32; 3],
    ys_buf: [i32; 4],
    rows: usize,
}

impl Layout {
    pub fn xs(&self) -> &[i32] {
        &self.xs_buf[..self.cols]
    }
    pub fn ys(&self) -> &[i32] {
        &self.ys_buf[..self.rows]
    }
}

pub fn geometry(width: i32, height: i32) -> Layout {
    let gap = 10;
    if width < 640 {
        let cols = 2;
        let rows = 4;
        let tile_w = (width - 2 * MARGIN - gap) / 2;
        let tile_h = 68;
        let y0 = TOP_BAR + 60;
        return Layout {
            cols,
            rows,
            tile_w,
            tile_h,
            xs_buf: [MARGIN, MARGIN + tile_w + gap, 0],
            ys_buf: [
                y0,
                y0 + tile_h + gap,
                y0 + 2 * (tile_h + gap),
                y0 + 3 * (tile_h + gap),
            ],
        };
    }

    let tile_w = (width - 2 * MARGIN - 2 * gap) / 3;
    let (tile_h, y0) = if height >= 560 {
        (108, 152)
    } else {
        (92, 144)
    };
    Layout {
        cols: 3,
        rows: 3,
        tile_w,
        tile_h,
        xs_buf: [MARGIN, MARGIN + tile_w + gap, MARGIN + 2 * (tile_w + gap)],
        ys_buf: [y0, y0 + tile_h + gap, y0 + 2 * (tile_h + gap), 0],
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let title_y = TOP_BAR + if canvas.height() >= 560 { 26 } else { 14 };
    components::screen_header(
        canvas,
        MARGIN,
        title_y,
        "Applications",
        "Apps & quick actions",
    );

    let running = frame
        .tasks
        .iter()
        .filter(|task| task.name == "app-counter" && task.state != "finished")
        .count();
    let cards = [
        ("SYSTEM", "Status & RAM", theme::BLUE, Icon::Dashboard),
        ("TASKS", "Tasks & CPU", theme::VIOLET, Icon::Tasks),
        ("CONTROL", "Audio & light", theme::AMBER, Icon::Control),
        ("WI-FI", "WLAN & APs", theme::BLUE, Icon::Wifi),
        ("BLUETOOTH", "BLE devices", theme::VIOLET, Icon::Bluetooth),
        ("START CNT", "New counter", theme::GREEN, Icon::Play),
        ("STOP CNT", "Kill counter", theme::RED, Icon::Stop),
        ("ABOUT OS", "Build & chip", theme::ACCENT, Icon::Info),
    ];

    let layout = geometry(canvas.width(), canvas.height());
    let xs = layout.xs();
    let ys = layout.ys();
    for (index, (title, description, accent, icon)) in cards.iter().enumerate() {
        let x = xs[index % layout.cols];
        let y = ys[index / layout.cols];
        let pressed = components::is_pressed(frame.press_pos, (x, y, layout.tile_w, layout.tile_h), 5);
        components::card(canvas, x, y, layout.tile_w, layout.tile_h, title, *accent, pressed);
        icons::badge(
            canvas,
            x + 12,
            y + 32,
            26,
            *icon,
            *accent,
            theme::SURFACE_HI,
        );
        canvas.text(
            x + 44,
            y + 38,
            truncate(description, ((layout.tile_w - 54) / 6).max(10) as usize),
            1,
            theme::TEXT_DIM,
        );
        if index == 5 {
            let mut count = FmtBuf::<24>::new();
            let _ = write!(count, "{} / {} running", running, MAX_APP_COUNTERS);
            canvas.text(x + 44, y + layout.tile_h - 15, count.as_str(), 1, theme::GREEN);
        }
    }

    let _ = FOOTER;
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    const PAD: i32 = 5;
    let layout = geometry(width, height);

    let column = layout
        .xs()
        .iter()
        .position(|left| x >= *left - PAD && x < *left + layout.tile_w + PAD);
    let row = layout
        .ys()
        .iter()
        .position(|top| y >= *top - PAD && y < *top + layout.tile_h + PAD);
    let (Some(column), Some(row)) = (column, row) else {
        return;
    };
    let index = row * layout.cols + column;

    match index {
        0 => set_screen(Screen::Dashboard),
        1 => set_screen(Screen::Tasks),
        2 => set_screen(Screen::Control),
        3 => set_screen(Screen::Wifi),
        4 => set_screen(Screen::Bluetooth),
        5 => spawn_counter_app(),
        6 => stop_counter_app(),
        7 => set_screen(Screen::About),
        _ => {}
    }
}
