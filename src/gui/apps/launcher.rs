//! iPhone-style SpringBoard Launcher with squircle app icons, vertical scroll, and pinned Bottom Dock.

use super::super::canvas::{Canvas, truncate};
use super::super::components;
use super::super::i18n::{self, Key};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme::{self, Color};
use super::super::{Screen, set_screen, spawn_counter_app, stop_counter_app};

#[derive(Clone, Copy)]
enum AppAction {
    Open(Screen),
    StartCounter,
    StopCounter,
}

#[derive(Clone, Copy)]
struct AppIconSpec {
    label: &'static str,
    icon: Icon,
    bg: Color,
    action: AppAction,
}

/// Pinned 4 apps in the iPhone-style bottom Dock (always 1 tap away).
const DOCK_APPS: [AppIconSpec; 4] = [
    AppIconSpec {
        label: "System",
        icon: Icon::Dashboard,
        bg: theme::rgb(10, 132, 255), // iOS Blue
        action: AppAction::Open(Screen::Dashboard),
    },
    AppIconSpec {
        label: "Maps",
        icon: Icon::Map,
        bg: theme::rgb(48, 209, 88), // iOS Green
        action: AppAction::Open(Screen::Maps),
    },
    AppIconSpec {
        label: "Alarm",
        icon: Icon::Bell,
        bg: theme::rgb(255, 159, 10), // iOS Orange
        action: AppAction::Open(Screen::Alarm),
    },
    AppIconSpec {
        label: "Settings",
        icon: Icon::Control,
        bg: theme::rgb(99, 99, 102), // iOS Graphite
        action: AppAction::Open(Screen::Settings),
    },
];

/// Main SpringBoard app icon grid above the Dock.
pub const GRID_COUNT: usize = 14;

fn grid_apps() -> [AppIconSpec; GRID_COUNT] {
    [
        AppIconSpec {
            label: "Power",
            icon: Icon::Power,
            bg: theme::rgb(48, 209, 88), // iOS Battery Green
            action: AppAction::Open(Screen::Power),
        },
        AppIconSpec {
            label: "Camera",
            icon: Icon::Camera,
            bg: theme::rgb(58, 58, 60), // iOS Camera Slate
            action: AppAction::Open(Screen::Camera),
        },
        AppIconSpec {
            label: "Wi-Fi",
            icon: Icon::Wifi,
            bg: theme::rgb(10, 132, 255),
            action: AppAction::Open(Screen::Wifi),
        },
        AppIconSpec {
            label: "Bluetooth",
            icon: Icon::Bluetooth,
            bg: theme::rgb(0, 122, 255),
            action: AppAction::Open(Screen::Bluetooth),
        },
        AppIconSpec {
            label: "Time",
            icon: Icon::Bell,
            bg: theme::rgb(255, 69, 58), // iOS Red
            action: AppAction::Open(Screen::TimeSettings),
        },
        AppIconSpec {
            label: "Theme",
            icon: Icon::Brightness,
            bg: theme::rgb(191, 90, 242), // iOS Purple
            action: AppAction::Open(Screen::Theme),
        },
        AppIconSpec {
            label: "Language",
            icon: Icon::Globe,
            bg: theme::rgb(48, 176, 199), // iOS Teal
            action: AppAction::Open(Screen::Language),
        },
        AppIconSpec {
            label: "Audio",
            icon: Icon::Volume,
            bg: theme::rgb(255, 55, 95), // iOS Pink
            action: AppAction::Open(Screen::Control),
        },
        AppIconSpec {
            label: i18n::tr(Key::TileTasks),
            icon: Icon::Tasks,
            bg: theme::rgb(94, 92, 230), // iOS Indigo
            action: AppAction::Open(Screen::Tasks),
        },
        AppIconSpec {
            label: "About",
            icon: Icon::OsLogo,
            bg: theme::rgb(44, 44, 46), // Dark Slate
            action: AppAction::Open(Screen::About),
        },
        AppIconSpec {
            label: "Store",
            icon: Icon::OsLogo,
            bg: theme::rgb(10, 132, 255), // App Store Blue
            action: AppAction::Open(Screen::Store),
        },
        AppIconSpec {
            label: "Touch",
            icon: Icon::Search,
            bg: theme::rgb(255, 149, 0), // iOS Orange
            action: AppAction::Open(Screen::TouchTest),
        },
        AppIconSpec {
            label: "Counter+",
            icon: Icon::Play,
            bg: theme::rgb(52, 199, 89),
            action: AppAction::StartCounter,
        },
        AppIconSpec {
            label: "Counter-",
            icon: Icon::Stop,
            bg: theme::rgb(255, 69, 58),
            action: AppAction::StopCounter,
        },
    ]
}

pub struct Layout {
    pub cols: usize,
    pub icon_size: i32,
    pub cell_w: i32,
    pub cell_h: i32,
    pub viewport: (i32, i32, i32, i32),
    pub dock_rect: (i32, i32, i32, i32),
    pub dock_icon_size: i32,
    pub max_scroll: i32,
}

pub fn geometry(width: i32, height: i32) -> Layout {
    let compact = height < 240;
    let cols = if compact {
        5
    } else if width < 360 {
        3
    } else if width < 640 {
        4
    } else if width < 900 {
        5
    } else {
        6
    };

    let top_h = super::super::screens::top_bar_h(height);
    let dock_h = if compact {
        42
    } else if height >= 420 {
        76
    } else {
        58
    };
    let dock_icon_size = if compact {
        32
    } else if height >= 420 {
        54
    } else {
        42
    };
    let dock_w = (width - 2 * MARGIN).min(if compact { 260 } else { 440 });
    let dock_x = (width - dock_w) / 2;
    let dock_y = height - FOOTER - dock_h - if compact { 2 } else { 6 };

    let vp_x = MARGIN;
    let vp_y = top_h + if compact { 4 } else { 14 };
    let vp_w = (width - 2 * MARGIN).max(160);
    let vp_h = (dock_y - vp_y - if compact { 4 } else { 10 }).max(48);

    let icon_size = if compact {
        32
    } else if width < 360 {
        46
    } else if height >= 460 {
        58
    } else {
        48
    };
    let cell_h = icon_size + if compact { 16 } else { 26 };
    let total_count = GRID_COUNT + crate::kernel::pkg::count();
    let rows = (total_count + cols - 1) / cols;
    let total_h = rows as i32 * cell_h;
    let max_scroll = (total_h - vp_h).max(0);
    let usable_w = if max_scroll > 0 { vp_w - 8 } else { vp_w };
    let cell_w = (usable_w / cols as i32).max(icon_size + 6);

    Layout {
        cols,
        icon_size,
        cell_w,
        cell_h,
        viewport: (vp_x, vp_y, vp_w, vp_h),
        dock_rect: (dock_x, dock_y, dock_w, dock_h),
        dock_icon_size,
        max_scroll,
    }
}

pub fn list_rect(width: i32, height: i32) -> (i32, i32, i32, i32) {
    geometry(width, height).viewport
}

pub fn max_scroll(width: i32, height: i32) -> i32 {
    geometry(width, height).max_scroll
}

fn draw_squircle_app(
    canvas: &mut Canvas,
    cx: i32,
    y: i32,
    size: i32,
    spec: &AppIconSpec,
    show_label: bool,
    pressed: bool,
) {
    let x = cx - size / 2;
    let radius = (size / 4).clamp(10, 16);
    let fill = if pressed { theme::accent_dark() } else { spec.bg };
    canvas.round_rect(x, y, size, size, radius, fill);
    if pressed {
        canvas.round_rect_stroke(x, y, size, size, radius, theme::rgb(255, 255, 255));
    }

    // Crisp 2x (32x32) white icon centered inside squircle
    let scale = if size >= 48 { 2 } else { 1 };
    let glyph = 16 * scale;
    let ix = x + (size - glyph) / 2;
    let iy = y + (size - glyph) / 2;
    if spec.icon == Icon::OsLogo {
        icons::draw_os_logo(canvas, ix, iy, glyph);
    } else {
        icons::draw(canvas, ix, iy, spec.icon, scale, theme::rgb(255, 255, 255));
    }

    if show_label {
        canvas.text_center(
            cx,
            y + size + 6,
            truncate(spec.label, 10),
            1,
            theme::text(),
        );
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let layout = geometry(canvas.width(), canvas.height());
    let (vx, vy, vw, vh) = layout.viewport;
    let scroll = frame.apps_scroll.clamp(0, layout.max_scroll);
    let apps = grid_apps();

    // 1. Scrollable iOS SpringBoard App Grid (built-in + installed /apps packages)
    for (index, spec) in apps.iter().enumerate() {
        let col = (index % layout.cols) as i32;
        let row = (index / layout.cols) as i32;
        let cx = vx + col * layout.cell_w + layout.cell_w / 2;
        let y = vy + row * layout.cell_h - scroll;

        if y < vy || y + layout.cell_h > vy + vh {
            continue;
        }
        let icon_rect = (cx - layout.icon_size / 2, y, layout.icon_size, layout.icon_size);
        let pressed = components::is_pressed(frame.press_pos, icon_rect, 6);
        draw_squircle_app(canvas, cx, y, layout.icon_size, spec, true, pressed);
    }

    let pkgs = crate::kernel::pkg::list();
    let mut pkg_offset = 0usize;
    for entry in pkgs.iter().flatten() {
        let index = GRID_COUNT + pkg_offset;
        pkg_offset += 1;
        let col = (index % layout.cols) as i32;
        let row = (index / layout.cols) as i32;
        let cx = vx + col * layout.cell_w + layout.cell_w / 2;
        let y = vy + row * layout.cell_h - scroll;

        if y < vy || y + layout.cell_h > vy + vh {
            continue;
        }
        let icon_rect = (cx - layout.icon_size / 2, y, layout.icon_size, layout.icon_size);
        let pressed = components::is_pressed(frame.press_pos, icon_rect, 6);
        let spec = AppIconSpec {
            label: "App",
            icon: Icon::Tasks,
            bg: Color(entry.color),
            action: AppAction::Open(Screen::AppHost),
        };
        draw_squircle_app(canvas, cx, y, layout.icon_size, &spec, false, pressed);
        canvas.text_center(
            cx,
            y + layout.icon_size + 6,
            truncate(entry.title_str(), 10),
            1,
            theme::text(),
        );
    }

    // Scrollbar thumb when grid overflows
    if layout.max_scroll > 0 {
        let track_x = vx + vw - 4;
        canvas.round_rect(track_x, vy, 4, vh, 2, theme::surface_hi());
        let total_count = GRID_COUNT + pkg_offset;
        let rows = (total_count + layout.cols - 1) / layout.cols;
        let total_h = rows as i32 * layout.cell_h;
        let thumb_h = (vh * vh / total_h.max(1)).clamp(20, vh);
        let thumb_y = vy + (vh - thumb_h) * scroll / layout.max_scroll;
        canvas.round_rect(track_x, thumb_y, 4, thumb_h, 2, theme::accent());
    }

    // 2. Floating iPhone Bottom Dock (4 core apps pinned)
    let (dx, dy, dw, dh) = layout.dock_rect;
    canvas.round_rect(dx, dy, dw, dh, 22, theme::surface_hi());
    canvas.round_rect_stroke(dx, dy, dw, dh, 22, theme::border());

    let slot_w = dw / DOCK_APPS.len() as i32;
    let icon_y = dy + (dh - layout.dock_icon_size) / 2;
    for (i, spec) in DOCK_APPS.iter().enumerate() {
        let cx = dx + i as i32 * slot_w + slot_w / 2;
        let icon_rect = (
            cx - layout.dock_icon_size / 2,
            icon_y,
            layout.dock_icon_size,
            layout.dock_icon_size,
        );
        let pressed = components::is_pressed(frame.press_pos, icon_rect, 6);
        draw_squircle_app(canvas, cx, icon_y, layout.dock_icon_size, spec, false, pressed);
    }
}

fn dispatch(action: AppAction) {
    match action {
        AppAction::Open(s) => set_screen(s),
        AppAction::StartCounter => spawn_counter_app(),
        AppAction::StopCounter => stop_counter_app(),
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32, scroll_px: i32) {
    let layout = geometry(width, height);

    // 1. Check Floating Bottom Dock first
    let (dx, dy, dw, dh) = layout.dock_rect;
    if x >= dx && x < dx + dw && y >= dy && y < dy + dh {
        let slot_w = (dw / DOCK_APPS.len() as i32).max(1);
        let idx = ((x - dx) / slot_w) as usize;
        if let Some(spec) = DOCK_APPS.get(idx) {
            dispatch(spec.action);
        }
        return;
    }

    // 2. Check Scrollable SpringBoard Grid
    let (vx, vy, vw, vh) = layout.viewport;
    if x < vx || x >= vx + vw || y < vy || y >= vy + vh {
        return;
    }
    let scroll = scroll_px.clamp(0, layout.max_scroll);
    let col = ((x - vx) / layout.cell_w) as usize;
    let row = ((y - vy + scroll) / layout.cell_h) as usize;
    if col >= layout.cols {
        return;
    }
    let idx = row * layout.cols + col;
    let apps = grid_apps();
    if let Some(spec) = apps.get(idx) {
        dispatch(spec.action);
    } else if idx >= GRID_COUNT {
        let target_pkg = idx - GRID_COUNT;
        let pkgs = crate::kernel::pkg::list();
        if let Some(entry) = pkgs.iter().flatten().nth(target_pkg) {
            if crate::kernel::pkg::launch(entry.id_str()).is_ok() {
                set_screen(Screen::AppHost);
            }
        }
    }
}
