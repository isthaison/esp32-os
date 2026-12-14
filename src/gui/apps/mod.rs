//! Modular GUI applications.
//!
//! Each OS screen lives in its own module with both `draw` and `on_touch`
//! handlers so new apps can be added without growing a monolith.

pub mod about;
pub mod alarm;
pub mod app_host;
pub mod bluetooth;
pub mod camera;
pub mod control;
pub mod dashboard;
pub mod language;
pub mod launcher;
pub mod maps;
pub mod power;
pub mod settings;
pub mod store;
pub mod switcher;
pub mod tasks;
pub mod theme_app;
pub mod time_settings;
pub mod touch_test;
pub mod wifi;

use super::Screen;
use super::canvas::{Canvas, FmtBuf};
use super::screens::Frame;
use crate::kernel::heap::Stats;
use core::fmt::Write;

/// Declarative metadata for a GUI application (Ubuntu `.desktop`-style registry).
#[derive(Clone, Copy)]
pub struct AppMeta {
    pub screen: Screen,
    pub id: &'static str,
    pub is_scrollable: bool,
    pub parent: Screen,
}

/// Central registry of all GUI screens and their navigation/scroll behavior.
pub const APP_TABLE: [AppMeta; 19] = [
    AppMeta { screen: Screen::Dashboard, id: "dashboard", is_scrollable: false, parent: Screen::Apps },
    AppMeta { screen: Screen::Tasks, id: "tasks", is_scrollable: true, parent: Screen::Settings },
    AppMeta { screen: Screen::Control, id: "control", is_scrollable: false, parent: Screen::Settings },
    AppMeta { screen: Screen::Wifi, id: "wifi", is_scrollable: true, parent: Screen::Settings },
    AppMeta { screen: Screen::Bluetooth, id: "bluetooth", is_scrollable: true, parent: Screen::Settings },
    AppMeta { screen: Screen::Theme, id: "theme", is_scrollable: false, parent: Screen::Settings },
    AppMeta { screen: Screen::Language, id: "language", is_scrollable: false, parent: Screen::Settings },
    AppMeta { screen: Screen::Maps, id: "maps", is_scrollable: false, parent: Screen::Apps },
    AppMeta { screen: Screen::Camera, id: "camera", is_scrollable: false, parent: Screen::Apps },
    AppMeta { screen: Screen::Power, id: "power", is_scrollable: false, parent: Screen::Apps },
    AppMeta { screen: Screen::Alarm, id: "alarm", is_scrollable: false, parent: Screen::Apps },
    AppMeta { screen: Screen::Settings, id: "settings", is_scrollable: false, parent: Screen::Apps },
    AppMeta { screen: Screen::TimeSettings, id: "time", is_scrollable: false, parent: Screen::Settings },
    AppMeta { screen: Screen::About, id: "about", is_scrollable: true, parent: Screen::Settings },
    AppMeta { screen: Screen::TouchTest, id: "touch", is_scrollable: true, parent: Screen::Apps },
    AppMeta { screen: Screen::Apps, id: "apps", is_scrollable: true, parent: Screen::Apps },
    AppMeta { screen: Screen::Switcher, id: "switcher", is_scrollable: true, parent: Screen::Apps },
    AppMeta { screen: Screen::AppHost, id: "apphost", is_scrollable: false, parent: Screen::Apps },
    AppMeta { screen: Screen::Store, id: "store", is_scrollable: false, parent: Screen::Apps },
];

/// Look up metadata for `screen` from [`APP_TABLE`].
pub const fn meta(screen: Screen) -> AppMeta {
    APP_TABLE[screen.index()]
}

/// Dispatch rendering for the active screen.
pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    match frame.screen {
        Screen::Dashboard => dashboard::draw(canvas, frame),
        Screen::Tasks => tasks::draw(canvas, frame),
        Screen::Control => control::draw(canvas, frame),
        Screen::Wifi => wifi::draw(canvas, frame),
        Screen::Bluetooth => bluetooth::draw(canvas, frame),
        Screen::Theme => theme_app::draw(canvas, frame),
        Screen::Language => language::draw(canvas, frame),
        Screen::Maps => maps::draw(canvas, frame),
        Screen::Camera => camera::draw(canvas, frame),
        Screen::Power => power::draw(canvas, frame),
        Screen::Alarm => alarm::draw(canvas, frame),
        Screen::Settings => settings::draw(canvas, frame),
        Screen::TimeSettings => time_settings::draw(canvas, frame),
        Screen::About => about::draw(canvas, frame),
        Screen::TouchTest => touch_test::draw(canvas, frame),
        Screen::Apps => launcher::draw(canvas, frame),
        Screen::Switcher => switcher::draw(canvas, frame),
        Screen::AppHost => app_host::draw(canvas, frame),
        Screen::Store => store::draw(canvas, frame),
    }
}

pub fn heap_percent(stats: &Stats) -> u32 {
    if stats.total == 0 {
        0
    } else {
        (stats.used * 100 / stats.total) as u32
    }
}

/// Format a byte count as KiB with one decimal (no allocation).
pub fn kib(buffer: &mut FmtBuf<24>, bytes: usize) {
    let tenths = (bytes as u64 * 10 + 512) / 1024;
    let _ = write!(buffer, "{}.{} KiB", tenths / 10, tenths % 10);
}
