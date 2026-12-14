//! Pure React Native UI Runtime host (`APP_TABLE` has only `Screen::AppHost`).
//!
//! 100% of screens — including `launcher`, `switcher`, `wifi`, `bluetooth`,
//! `store`, `settings`, `sysmon`, `tasks`, `camera`, and every user app — are
//! rendered through React Native Fabric (`apps/*/App.tsx` -> `.eapp`) backed
//! by [`crate::services`].

pub mod app_host;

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

fn touch_app_host(c: &TouchCtx<'_>) { app_host::on_touch(c.x, c.y, c.width, c.height); }

/// Single-entry runtime descriptor: 100% of UI renders through React Native Fabric.
pub const APP_TABLE: [AppDescriptor; 1] = [
    AppDescriptor {
        screen: Screen::AppHost,
        id: "apphost",
        title: "React Native",
        icon: Icon::OsLogo,
        color: theme::rgb(10, 132, 255),
        category: AppCategory::Shell,
        is_scrollable: true,
        show_on_home: false,
        parent: Screen::AppHost,
        draw: app_host::draw,
        on_touch: touch_app_host,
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
    let target = match text {
        "home" | "apps" | "launcher" => "launcher",
        "bt" | "ble" => "bluetooth",
        "pkg" | "appstore" => "store",
        other => other,
    };
    if crate::kernel::pkg::launch(target).is_ok() {
        return Some(Screen::AppHost);
    }
    None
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
