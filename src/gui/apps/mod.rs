//! Modular GUI applications driven by a single declarative [`APP_TABLE`].
//!
//! All built-in screens register their `draw` and `on_touch` entry points,
//! icon, color, category, parent, and home-visibility in [`APP_TABLE`] so the
//! compositor, launcher, switcher, and shell never maintain manual `match`
//! dispatch lists.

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

use core::fmt::Write;

use crate::kernel::heap::Stats;

use super::Screen;
use super::canvas::{Canvas, FmtBuf};
use super::icons::Icon;
use super::screens::Frame;
use super::theme::{self, Color};

/// Functional category for built-in applications (Ubuntu-style grouping).
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum AppCategory {
    Shell,
    System,
    Settings,
    Utility,
    Store,
}

/// Uniform touch dispatch context passed to every built-in screen handler.
pub struct TouchCtx<'a> {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub apps_scroll: i32,
    pub settings_scroll: i32,
    pub switcher_scroll: i32,
    pub recent_apps: &'a [Screen],
}

/// Declarative descriptor for a built-in OS screen (single source of truth).
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct AppDescriptor {
    pub screen: Screen,
    pub id: &'static str,
    pub title: &'static str,
    pub icon: Icon,
    pub color: Color,
    pub category: AppCategory,
    pub is_scrollable: bool,
    /// When `true`, shown on the SpringBoard Home grid alongside installed `/apps`.
    pub show_on_home: bool,
    pub parent: Screen,
    pub draw: fn(&mut Canvas, &Frame),
    pub on_touch: fn(&TouchCtx<'_>),
}

fn touch_noop(_ctx: &TouchCtx<'_>) {}
fn touch_dashboard(c: &TouchCtx<'_>) { dashboard::on_touch(c.x, c.y, c.width, c.height); }
fn touch_tasks(c: &TouchCtx<'_>) { tasks::on_touch(c.x, c.y, c.width, c.height); }
fn touch_control(c: &TouchCtx<'_>) { control::on_touch(c.x, c.y, c.width, c.height); }
fn touch_wifi(c: &TouchCtx<'_>) { wifi::on_touch(c.x, c.y, c.width, c.height); }
fn touch_bluetooth(c: &TouchCtx<'_>) { bluetooth::on_touch(c.x, c.y, c.width, c.height); }
fn touch_theme(c: &TouchCtx<'_>) { theme_app::on_touch(c.x, c.y, c.width, c.height); }
fn touch_language(c: &TouchCtx<'_>) { language::on_touch(c.x, c.y, c.width, c.height); }
fn touch_maps(c: &TouchCtx<'_>) { maps::on_touch(c.x, c.y, c.width, c.height); }
fn touch_camera(c: &TouchCtx<'_>) { camera::on_touch(c.x, c.y, c.width, c.height); }
fn touch_power(c: &TouchCtx<'_>) { power::on_touch(c.x, c.y, c.width, c.height); }
fn touch_alarm(c: &TouchCtx<'_>) { alarm::on_touch(c.x, c.y, c.width, c.height); }
fn touch_settings(c: &TouchCtx<'_>) { settings::on_touch(c.x, c.y, c.width, c.height, c.settings_scroll); }
fn touch_time(c: &TouchCtx<'_>) { time_settings::on_touch(c.x, c.y, c.width, c.height); }
fn touch_test_hit(c: &TouchCtx<'_>) { touch_test::on_touch(c.x, c.y, c.width, c.height); }
fn touch_launcher(c: &TouchCtx<'_>) { launcher::on_touch(c.x, c.y, c.width, c.height, c.apps_scroll); }
fn touch_switcher(c: &TouchCtx<'_>) { switcher::on_touch(c.x, c.y, c.width, c.height, c.recent_apps, c.switcher_scroll); }
fn touch_app_host(c: &TouchCtx<'_>) { app_host::on_touch(c.x, c.y, c.width, c.height); }
fn touch_store(c: &TouchCtx<'_>) { store::on_touch(c.x, c.y, c.width, c.height); }

/// Central data-driven registry of all built-in OS screens (ordered by `Screen::index()`).
///
/// Only essential Core OS apps (`show_on_home: true`) appear on SpringBoard by
/// default; user apps are downloaded and installed dynamically into Flash `/apps`.
pub const APP_TABLE: [AppDescriptor; 19] = [
    AppDescriptor {
        screen: Screen::Dashboard,
        id: "dashboard",
        title: "System",
        icon: Icon::Dashboard,
        color: theme::rgb(10, 132, 255),
        category: AppCategory::System,
        is_scrollable: false,
        show_on_home: false, // Pinned in Dock
        parent: Screen::Apps,
        draw: dashboard::draw,
        on_touch: touch_dashboard,
    },
    AppDescriptor {
        screen: Screen::Tasks,
        id: "tasks",
        title: "Tasks",
        icon: Icon::Tasks,
        color: theme::rgb(94, 92, 230),
        category: AppCategory::System,
        is_scrollable: true,
        show_on_home: false, // Pinned in Dock
        parent: Screen::Settings,
        draw: tasks::draw,
        on_touch: touch_tasks,
    },
    AppDescriptor {
        screen: Screen::Control,
        id: "control",
        title: "Audio",
        icon: Icon::Volume,
        color: theme::rgb(255, 55, 95),
        category: AppCategory::Settings,
        is_scrollable: false,
        show_on_home: false, // Pinned in Dock
        parent: Screen::Settings,
        draw: control::draw,
        on_touch: touch_control,
    },
    AppDescriptor {
        screen: Screen::Wifi,
        id: "wifi",
        title: "Wi-Fi",
        icon: Icon::Wifi,
        color: theme::rgb(10, 132, 255),
        category: AppCategory::Settings,
        is_scrollable: true,
        show_on_home: true,
        parent: Screen::Settings,
        draw: wifi::draw,
        on_touch: touch_wifi,
    },
    AppDescriptor {
        screen: Screen::Bluetooth,
        id: "bluetooth",
        title: "Bluetooth",
        icon: Icon::Bluetooth,
        color: theme::rgb(0, 122, 255),
        category: AppCategory::Settings,
        is_scrollable: true,
        show_on_home: true,
        parent: Screen::Settings,
        draw: bluetooth::draw,
        on_touch: touch_bluetooth,
    },
    AppDescriptor {
        screen: Screen::Theme,
        id: "theme",
        title: "Theme",
        icon: Icon::Brightness,
        color: theme::rgb(191, 90, 242),
        category: AppCategory::Settings,
        is_scrollable: false,
        show_on_home: false, // Accessed via Settings
        parent: Screen::Settings,
        draw: theme_app::draw,
        on_touch: touch_theme,
    },
    AppDescriptor {
        screen: Screen::Language,
        id: "language",
        title: "Language",
        icon: Icon::Globe,
        color: theme::rgb(48, 176, 199),
        category: AppCategory::Settings,
        is_scrollable: false,
        show_on_home: false, // Accessed via Settings
        parent: Screen::Settings,
        draw: language::draw,
        on_touch: touch_language,
    },
    AppDescriptor {
        screen: Screen::Maps,
        id: "maps",
        title: "Maps",
        icon: Icon::Map,
        color: theme::rgb(48, 209, 88),
        category: AppCategory::Utility,
        is_scrollable: false,
        show_on_home: false, // Optional / Pinned in Dock
        parent: Screen::Apps,
        draw: maps::draw,
        on_touch: touch_maps,
    },
    AppDescriptor {
        screen: Screen::Camera,
        id: "camera",
        title: "Camera",
        icon: Icon::Camera,
        color: theme::rgb(58, 58, 60),
        category: AppCategory::Utility,
        is_scrollable: false,
        show_on_home: true,
        parent: Screen::Apps,
        draw: camera::draw,
        on_touch: touch_camera,
    },
    AppDescriptor {
        screen: Screen::Power,
        id: "power",
        title: "Power",
        icon: Icon::Power,
        color: theme::rgb(48, 209, 88),
        category: AppCategory::System,
        is_scrollable: false,
        show_on_home: false, // Accessed via Settings / System
        parent: Screen::Apps,
        draw: power::draw,
        on_touch: touch_power,
    },
    AppDescriptor {
        screen: Screen::Alarm,
        id: "alarm",
        title: "Alarm",
        icon: Icon::Bell,
        color: theme::rgb(255, 159, 10),
        category: AppCategory::Utility,
        is_scrollable: false,
        show_on_home: false,
        parent: Screen::Apps,
        draw: alarm::draw,
        on_touch: touch_alarm,
    },
    AppDescriptor {
        screen: Screen::Settings,
        id: "settings",
        title: "Settings",
        icon: Icon::Control,
        color: theme::rgb(99, 99, 102),
        category: AppCategory::Settings,
        is_scrollable: false,
        show_on_home: false, // Pinned in Dock
        parent: Screen::Apps,
        draw: settings::draw,
        on_touch: touch_settings,
    },
    AppDescriptor {
        screen: Screen::TimeSettings,
        id: "time",
        title: "Time",
        icon: Icon::Bell,
        color: theme::rgb(255, 69, 58),
        category: AppCategory::Settings,
        is_scrollable: false,
        show_on_home: false, // Accessed via Settings
        parent: Screen::Settings,
        draw: time_settings::draw,
        on_touch: touch_time,
    },
    AppDescriptor {
        screen: Screen::About,
        id: "about",
        title: "About",
        icon: Icon::OsLogo,
        color: theme::rgb(44, 44, 46),
        category: AppCategory::System,
        is_scrollable: true,
        show_on_home: false, // Accessed via Settings
        parent: Screen::Settings,
        draw: about::draw,
        on_touch: touch_noop,
    },
    AppDescriptor {
        screen: Screen::TouchTest,
        id: "touch",
        title: "Touch",
        icon: Icon::Search,
        color: theme::rgb(255, 149, 0),
        category: AppCategory::Utility,
        is_scrollable: true,
        show_on_home: false, // Diagnostic tool via shell `ui touch`
        parent: Screen::Apps,
        draw: touch_test::draw,
        on_touch: touch_test_hit,
    },
    AppDescriptor {
        screen: Screen::Apps,
        id: "apps",
        title: "Home",
        icon: Icon::Dashboard,
        color: theme::rgb(10, 132, 255),
        category: AppCategory::Shell,
        is_scrollable: true,
        show_on_home: false,
        parent: Screen::Apps,
        draw: launcher::draw,
        on_touch: touch_launcher,
    },
    AppDescriptor {
        screen: Screen::Switcher,
        id: "switcher",
        title: "Switcher",
        icon: Icon::Dashboard,
        color: theme::rgb(10, 132, 255),
        category: AppCategory::Shell,
        is_scrollable: true,
        show_on_home: false,
        parent: Screen::Apps,
        draw: switcher::draw,
        on_touch: touch_switcher,
    },
    AppDescriptor {
        screen: Screen::AppHost,
        id: "apphost",
        title: "App",
        icon: Icon::Tasks,
        color: theme::rgb(48, 176, 199),
        category: AppCategory::Store,
        is_scrollable: false,
        show_on_home: false,
        parent: Screen::Apps,
        draw: app_host::draw,
        on_touch: touch_app_host,
    },
    AppDescriptor {
        screen: Screen::Store,
        id: "store",
        title: "Store",
        icon: Icon::OsLogo,
        color: theme::rgb(10, 132, 255),
        category: AppCategory::Store,
        is_scrollable: false,
        show_on_home: true, // Core App Store always on Home
        parent: Screen::Apps,
        draw: store::draw,
        on_touch: touch_store,
    },
];

/// Look up descriptor for `screen` from [`APP_TABLE`].
pub const fn meta(screen: Screen) -> AppDescriptor {
    APP_TABLE[screen.index()]
}

/// Look up a built-in screen by its `id` or 1-based index string.
pub fn find_by_arg(text: &str) -> Option<Screen> {
    if let Ok(num) = text.parse::<usize>() {
        if num >= 1 && num <= APP_TABLE.len() {
            return Some(APP_TABLE[num - 1].screen);
        }
    }
    for entry in &APP_TABLE {
        if entry.id == text {
            return Some(entry.screen);
        }
    }
    match text {
        "home" | "launcher" => Some(Screen::Apps),
        "dash" => Some(Screen::Dashboard),
        "ps" => Some(Screen::Tasks),
        "ctrl" => Some(Screen::Control),
        "bt" | "ble" => Some(Screen::Bluetooth),
        "lang" => Some(Screen::Language),
        "cam" => Some(Screen::Camera),
        "pkg" | "appstore" => Some(Screen::Store),
        _ => None,
    }
}

/// Dispatch rendering for the active screen via [`APP_TABLE`] (zero manual match).
pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    (APP_TABLE[frame.screen.index()].draw)(canvas, frame);
}

/// Dispatch touch events for the active screen via [`APP_TABLE`] (zero manual match).
pub fn on_touch(screen: Screen, ctx: &TouchCtx<'_>) {
    (APP_TABLE[screen.index()].on_touch)(ctx);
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
