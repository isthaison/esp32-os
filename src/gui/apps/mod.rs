//! Minimal Core OS Shell & Runtime screens driven by a single declarative [`APP_TABLE`].
//!
//! Only the 6 strictly irreducible Core OS screens stay in firmware:
//! `Wifi`, `Bluetooth`, `Apps` (SpringBoard), `Switcher`, `AppHost` (React Native
//! runtime), and `Store`. Every user app and Settings/System screen (`settings`,
//! `sysmon`, `tasks`, `about`, `theme`, `language`, `time`, `power`, `camera`,
//! `dimmer`, `notes`, `calc`, `alarm`, `counter`, `piano`, `switches`, `pomodoro`)
//! is authored in React Native (`apps/*/App.tsx`) and installed dynamically into Flash `/apps`.

pub mod app_host;
pub mod bluetooth;
pub mod launcher;
pub mod store;
pub mod switcher;
pub mod wifi;

use core::fmt::Write;

use crate::kernel::heap::Stats;

use super::Screen;
use super::canvas::{Canvas, FmtBuf};
use super::icons::Icon;
use super::screens::Frame;
use super::theme::{self, Color};

/// Functional category for built-in Core OS screens.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum AppCategory {
    Shell,
    Radio,
    Store,
}

/// Uniform touch dispatch context passed to every built-in screen handler.
pub struct TouchCtx<'a> {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub apps_scroll: i32,
    #[allow(dead_code)]
    pub settings_scroll: i32,
    pub switcher_scroll: i32,
    pub recent_apps: &'a [Screen],
}

/// Declarative descriptor for a built-in Core OS screen (single source of truth).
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

fn touch_wifi(c: &TouchCtx<'_>) { wifi::on_touch(c.x, c.y, c.width, c.height); }
fn touch_bluetooth(c: &TouchCtx<'_>) { bluetooth::on_touch(c.x, c.y, c.width, c.height); }
fn touch_launcher(c: &TouchCtx<'_>) { launcher::on_touch(c.x, c.y, c.width, c.height, c.apps_scroll); }
fn touch_switcher(c: &TouchCtx<'_>) { switcher::on_touch(c.x, c.y, c.width, c.height, c.recent_apps, c.switcher_scroll); }
fn touch_app_host(c: &TouchCtx<'_>) { app_host::on_touch(c.x, c.y, c.width, c.height); }
fn touch_store(c: &TouchCtx<'_>) { store::on_touch(c.x, c.y, c.width, c.height); }

/// Central data-driven registry of the 6 Core OS screens (ordered by `Screen::index()`).
pub const APP_TABLE: [AppDescriptor; 6] = [
    AppDescriptor {
        screen: Screen::Wifi,
        id: "wifi",
        title: "Wi-Fi",
        icon: Icon::Wifi,
        color: theme::rgb(10, 132, 255),
        category: AppCategory::Radio,
        is_scrollable: true,
        show_on_home: false, // Pinned in Dock
        parent: Screen::Apps,
        draw: wifi::draw,
        on_touch: touch_wifi,
    },
    AppDescriptor {
        screen: Screen::Bluetooth,
        id: "bluetooth",
        title: "Bluetooth",
        icon: Icon::Bluetooth,
        color: theme::rgb(0, 122, 255),
        category: AppCategory::Radio,
        is_scrollable: true,
        show_on_home: false, // Pinned in Dock
        parent: Screen::Apps,
        draw: bluetooth::draw,
        on_touch: touch_bluetooth,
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
        is_scrollable: true,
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
        show_on_home: false, // Pinned in Dock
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
        "bt" | "ble" => Some(Screen::Bluetooth),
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

#[allow(dead_code)]
pub fn heap_percent(stats: &Stats) -> u32 {
    if stats.total == 0 {
        0
    } else {
        (stats.used * 100 / stats.total) as u32
    }
}

/// Format a byte count as KiB with one decimal (no allocation).
#[allow(dead_code)]
pub fn kib(buffer: &mut FmtBuf<24>, bytes: usize) {
    let tenths = (bytes as u64 * 10 + 512) / 1024;
    let _ = write!(buffer, "{}.{} KiB", tenths / 10, tenths % 10);
}
