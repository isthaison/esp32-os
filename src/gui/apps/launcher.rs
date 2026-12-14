//! iPhone-style SpringBoard Launcher driven 100% by [`super::APP_TABLE`] and Flash `/apps`.

use super::super::canvas::{Canvas, truncate};
use super::super::components;
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme::{self, Color};
use super::super::{Screen, set_screen};

#[derive(Clone, Copy)]
enum DockItem {
    Core(Screen),
    Pkg { id: &'static str, icon: Icon, color: Color },
}

/// Pinned 4 items in the bottom Dock: Wi-Fi, Bluetooth, Store, and React Native Settings.
const DOCK_ITEMS: [DockItem; 4] = [
    DockItem::Core(Screen::Wifi),
    DockItem::Core(Screen::Bluetooth),
    DockItem::Core(Screen::Store),
    DockItem::Pkg {
        id: "settings",
        icon: Icon::Control,
        color: theme::rgb(99, 99, 102),
    },
];

fn home_builtin_count() -> usize {
    super::APP_TABLE.iter().filter(|a| a.show_on_home).count()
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
    let total_count = home_builtin_count() + crate::kernel::pkg::count();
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

fn draw_squircle_icon(
    canvas: &mut Canvas,
    cx: i32,
    y: i32,
    size: i32,
    icon: Icon,
    bg: Color,
    label: Option<&str>,
    pressed: bool,
) {
    let x = cx - size / 2;
    let radius = (size / 4).clamp(10, 16);
    let fill = if pressed { theme::accent_dark() } else { bg };
    canvas.round_rect(x, y, size, size, radius, fill);
    if pressed {
        canvas.round_rect_stroke(x, y, size, size, radius, theme::rgb(255, 255, 255));
    }

    // Crisp 2x (32x32) white icon centered inside squircle
    let scale = if size >= 48 { 2 } else { 1 };
    let glyph = 16 * scale;
    let ix = x + (size - glyph) / 2;
    let iy = y + (size - glyph) / 2;
    if icon == Icon::OsLogo {
        icons::draw_os_logo(canvas, ix, iy, glyph);
    } else {
        icons::draw(canvas, ix, iy, icon, scale, theme::rgb(255, 255, 255));
    }

    if let Some(text) = label {
        canvas.text_center(cx, y + size + 6, truncate(text, 10), 1, theme::text());
    }
}

/// Resolve icon purely from the app's own `ICON|<name>` declaration (zero hardcoded app IDs).
fn pkg_icon(id: &str) -> Icon {
    match crate::kernel::pkg::icon_hint(id) {
        Some("camera") => Icon::Camera,
        Some("volume") => Icon::Volume,
        Some("bell") => Icon::Bell,
        Some("brightness") => Icon::Brightness,
        Some("globe") => Icon::Globe,
        Some("power") => Icon::Power,
        Some("control") => Icon::Control,
        Some("map") => Icon::Map,
        Some("search") => Icon::Search,
        Some("oslogo") => Icon::OsLogo,
        Some("dashboard") => Icon::Dashboard,
        Some("wifi") => Icon::Wifi,
        Some("bluetooth") => Icon::Bluetooth,
        _ => Icon::Tasks,
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let layout = geometry(canvas.width(), canvas.height());
    let (vx, vy, vw, vh) = layout.viewport;
    let scroll = frame.apps_scroll.clamp(0, layout.max_scroll);

    // 1. Scrollable SpringBoard Grid: Core OS apps from APP_TABLE + installed Flash `/apps`
    let mut index = 0usize;
    for desc in super::APP_TABLE.iter().filter(|a| a.show_on_home) {
        let col = (index % layout.cols) as i32;
        let row = (index / layout.cols) as i32;
        index += 1;
        let cx = vx + col * layout.cell_w + layout.cell_w / 2;
        let y = vy + row * layout.cell_h - scroll;

        if y < vy || y + layout.cell_h > vy + vh {
            continue;
        }
        let icon_rect = (cx - layout.icon_size / 2, y, layout.icon_size, layout.icon_size);
        let pressed = components::is_pressed(frame.press_pos, icon_rect, 6);
        draw_squircle_icon(
            canvas,
            cx,
            y,
            layout.icon_size,
            desc.icon,
            desc.color,
            Some(desc.title),
            pressed,
        );
    }

    let pkgs = crate::kernel::pkg::list();
    for entry in pkgs.iter().flatten() {
        let col = (index % layout.cols) as i32;
        let row = (index / layout.cols) as i32;
        index += 1;
        let cx = vx + col * layout.cell_w + layout.cell_w / 2;
        let y = vy + row * layout.cell_h - scroll;

        if y < vy || y + layout.cell_h > vy + vh {
            continue;
        }
        let icon_rect = (cx - layout.icon_size / 2, y, layout.icon_size, layout.icon_size);
        let pressed = components::is_pressed(frame.press_pos, icon_rect, 6);
        draw_squircle_icon(
            canvas,
            cx,
            y,
            layout.icon_size,
            pkg_icon(entry.id_str()),
            Color(entry.color),
            Some(entry.title_str()),
            pressed,
        );
    }

    // Scrollbar thumb when grid overflows
    if layout.max_scroll > 0 {
        let track_x = vx + vw - 4;
        canvas.round_rect(track_x, vy, 4, vh, 2, theme::surface_hi());
        let rows = (index + layout.cols - 1) / layout.cols;
        let total_h = rows as i32 * layout.cell_h;
        let thumb_h = (vh * vh / total_h.max(1)).clamp(20, vh);
        let thumb_y = vy + (vh - thumb_h) * scroll / layout.max_scroll;
        canvas.round_rect(track_x, thumb_y, 4, thumb_h, 2, theme::accent());
    }

    // 2. Floating Bottom Dock (metadata pulled directly from APP_TABLE)
    let (dx, dy, dw, dh) = layout.dock_rect;
    canvas.round_rect(dx, dy, dw, dh, 22, theme::surface_hi());
    canvas.round_rect_stroke(dx, dy, dw, dh, 22, theme::border());

    let slot_w = dw / DOCK_ITEMS.len() as i32;
    let icon_y = dy + (dh - layout.dock_icon_size) / 2;
    for (i, item) in DOCK_ITEMS.iter().enumerate() {
        let (icon, color) = match *item {
            DockItem::Core(screen) => {
                let d = super::meta(screen);
                (d.icon, d.color)
            }
            DockItem::Pkg { icon, color, .. } => (icon, color),
        };
        let cx = dx + i as i32 * slot_w + slot_w / 2;
        let icon_rect = (
            cx - layout.dock_icon_size / 2,
            icon_y,
            layout.dock_icon_size,
            layout.dock_icon_size,
        );
        let pressed = components::is_pressed(frame.press_pos, icon_rect, 6);
        draw_squircle_icon(
            canvas,
            cx,
            icon_y,
            layout.dock_icon_size,
            icon,
            color,
            None,
            pressed,
        );
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32, scroll_px: i32) {
    let layout = geometry(width, height);

    // 1. Check Floating Bottom Dock first
    let (dx, dy, dw, dh) = layout.dock_rect;
    if x >= dx && x < dx + dw && y >= dy && y < dy + dh {
        let slot_w = (dw / DOCK_ITEMS.len() as i32).max(1);
        let idx = ((x - dx) / slot_w) as usize;
        if let Some(item) = DOCK_ITEMS.get(idx) {
            match *item {
                DockItem::Core(screen) => set_screen(screen),
                DockItem::Pkg { id, .. } => {
                    if crate::kernel::pkg::launch(id).is_ok() {
                        set_screen(Screen::AppHost);
                    } else {
                        super::super::show_toast("Install 'settings' from Store");
                        set_screen(Screen::Store);
                    }
                }
            }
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
    let builtin_count = home_builtin_count();
    if idx < builtin_count {
        if let Some(desc) = super::APP_TABLE.iter().filter(|a| a.show_on_home).nth(idx) {
            set_screen(desc.screen);
        }
    } else {
        let target_pkg = idx - builtin_count;
        let pkgs = crate::kernel::pkg::list();
        if let Some(entry) = pkgs.iter().flatten().nth(target_pkg) {
            match crate::kernel::pkg::launch(entry.id_str()) {
                Ok(_) => set_screen(Screen::AppHost),
                Err(err) => super::super::show_toast(err),
            }
        }
    }
}
