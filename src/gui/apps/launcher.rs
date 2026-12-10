//! Applications launcher grid.

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components;
use super::super::i18n::{self, Key};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN, TOP_BAR};
use super::super::theme;
use super::super::{MAX_APP_COUNTERS, Screen, set_screen, spawn_counter_app, stop_counter_app};

pub struct Layout {
    pub cols: usize,
    pub tile_w: i32,
    pub tile_h: i32,
    xs_buf: [i32; 3],
    ys_buf: [i32; 6],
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
    let gap = 6;
    if width < 640 {
        let cols = 2;
        let rows = 6;
        let tile_w = (width - 2 * MARGIN - gap) / 2;
        let tile_h = 46;
        let y0 = TOP_BAR + 52;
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
                y0 + 4 * (tile_h + gap),
                y0 + 5 * (tile_h + gap),
            ],
        };
    }

    let tile_w = (width - 2 * MARGIN - 2 * gap) / 3;
    let (tile_h, y0) = if height >= 560 {
        (80, 144)
    } else {
        (68, 136)
    };
    Layout {
        cols: 3,
        rows: 4,
        tile_w,
        tile_h,
        xs_buf: [MARGIN, MARGIN + tile_w + gap, MARGIN + 2 * (tile_w + gap)],
        ys_buf: [
            y0,
            y0 + tile_h + gap,
            y0 + 2 * (tile_h + gap),
            y0 + 3 * (tile_h + gap),
            0,
            0,
        ],
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let title_y = TOP_BAR + if canvas.height() >= 560 { 26 } else { 14 };
    components::screen_header(
        canvas,
        MARGIN,
        title_y,
        i18n::tr(Key::AppsTitle),
        i18n::tr(Key::AppsSub),
    );

    let running = frame
        .tasks
        .iter()
        .filter(|task| task.name == "app-counter" && task.state != "finished")
        .count();
    let cards = [
        (i18n::tr(Key::TileSystem), "Status & RAM", theme::BLUE, Icon::Dashboard),
        (i18n::tr(Key::TileTasks), "Tasks & CPU", theme::VIOLET, Icon::Tasks),
        (i18n::tr(Key::TileControl), "Audio & light", theme::AMBER, Icon::Control),
        (i18n::tr(Key::TileWifi), "WLAN & APs", theme::BLUE, Icon::Wifi),
        (i18n::tr(Key::TileBt), "BLE devices", theme::VIOLET, Icon::Bluetooth),
        (i18n::tr(Key::TileTheme), "Dark & color", theme::AMBER, Icon::Brightness),
        (i18n::tr(Key::LangHeader), "EN / VI / ZH", theme::GREEN, Icon::Globe),
        (i18n::tr(Key::TileMaps), "Google Maps", theme::GREEN, Icon::Map),
        (i18n::tr(Key::TileStartCnt), "New counter", theme::GREEN, Icon::Play),
        (i18n::tr(Key::TileStopCnt), "Kill counter", theme::RED, Icon::Stop),
        (i18n::tr(Key::TileAbout), "Build & chip", theme::accent(), Icon::OsLogo),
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
            y + 28,
            24,
            *icon,
            *accent,
            theme::surface_hi(),
        );
        canvas.text(
            x + 42,
            y + 34,
            truncate(description, ((layout.tile_w - 50) / 6).max(10) as usize),
            1,
            theme::text_dim(),
        );
        if index == 8 {
            let mut count = FmtBuf::<24>::new();
            let _ = write!(count, "{} / {} running", running, MAX_APP_COUNTERS);
            canvas.text(x + 42, y + layout.tile_h - 12, count.as_str(), 1, theme::GREEN);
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
        5 => set_screen(Screen::Theme),
        6 => set_screen(Screen::Language),
        7 => set_screen(Screen::Maps),
        8 => spawn_counter_app(),
        9 => stop_counter_app(),
        10 => set_screen(Screen::About),
        _ => {}
    }
}
