//! iPhone-style Multitasking App Switcher: horizontal app cards, tap to resume, swipe up to close.

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components::{self, ButtonStyle};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme::{self, Color};
use super::super::{Screen, close_all_apps, close_app, set_screen};
use crate::kernel::time;

pub struct Layout {
    pub card_w: i32,
    pub card_h: i32,
    pub card_y: i32,
    pub gap: i32,
    pub home_btn: (i32, i32, i32, i32),
    pub clear_btn: (i32, i32, i32, i32),
}

pub fn geometry(width: i32, height: i32) -> Layout {
    let compact = height < 240;
    let top = super::super::screens::top_bar_h(height) + if compact { 20 } else { 36 };
    let btn_h = if compact { 22 } else { 34 };
    let btn_y = height - FOOTER - btn_h - if compact { 4 } else { 10 };
    let avail_h = (btn_y - top - if compact { 4 } else { 12 }).max(64);

    let card_w = if width >= 800 {
        220
    } else if width >= 460 {
        196
    } else {
        (width - 40).clamp(148, 360)
    };
    let card_h = avail_h.clamp(64, 290);
    let card_y = top + (avail_h - card_h) / 2;
    let gap = if compact { 10 } else { 14 };

    let btn_w = ((width - 2 * MARGIN - 12) / 2).min(160);
    let bx0 = (width - (btn_w * 2 + 12)) / 2;
    Layout {
        card_w,
        card_h,
        card_y,
        gap,
        home_btn: (bx0, btn_y, btn_w, btn_h),
        clear_btn: (bx0 + btn_w + 12, btn_y, btn_w, btn_h),
    }
}

pub fn max_scroll(width: i32, height: i32, count: usize) -> i32 {
    if count <= 1 {
        return 0;
    }
    let l = geometry(width, height);
    let step = l.card_w + l.gap;
    ((count as i32 - 1) * step).max(0)
}

fn app_meta(screen: Screen) -> (&'static str, Icon, Color) {
    match screen {
        Screen::Dashboard => ("System", Icon::Dashboard, theme::rgb(10, 132, 255)),
        Screen::Tasks => ("Tasks", Icon::Tasks, theme::rgb(94, 92, 230)),
        Screen::Control => ("Audio", Icon::Volume, theme::rgb(255, 55, 95)),
        Screen::Wifi => ("Wi-Fi", Icon::Wifi, theme::rgb(10, 132, 255)),
        Screen::Bluetooth => ("Bluetooth", Icon::Bluetooth, theme::rgb(0, 122, 255)),
        Screen::Theme => ("Theme", Icon::Brightness, theme::rgb(191, 90, 242)),
        Screen::Language => ("Language", Icon::Globe, theme::rgb(48, 176, 199)),
        Screen::Maps => ("Maps", Icon::Map, theme::rgb(48, 209, 88)),
        Screen::Camera => ("Camera", Icon::Camera, theme::rgb(58, 58, 60)),
        Screen::Power => ("Power", Icon::Power, theme::rgb(48, 209, 88)),
        Screen::Alarm => ("Alarm", Icon::Bell, theme::rgb(255, 159, 10)),
        Screen::Settings => ("Settings", Icon::Control, theme::rgb(99, 99, 102)),
        Screen::TimeSettings => ("Date & Time", Icon::Bell, theme::rgb(255, 69, 58)),
        Screen::About => ("About", Icon::OsLogo, theme::rgb(44, 44, 46)),
        Screen::TouchTest => ("Touch Test", Icon::Search, theme::rgb(255, 149, 0)),
        Screen::Apps | Screen::Switcher => ("Home", Icon::Dashboard, theme::accent()),
        Screen::AppHost => ("App", Icon::Tasks, theme::accent()),
        Screen::Store => ("App Store", Icon::OsLogo, theme::rgb(10, 132, 255)),
    }
}

fn card_x(width: i32, l: &Layout, idx: usize, scroll_x: i32) -> i32 {
    let center_x = (width - l.card_w) / 2;
    center_x + idx as i32 * (l.card_w + l.gap) - scroll_x
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let l = geometry(width, height);
    let count = frame.recent_len;

    // Header
    let mut hdr = FmtBuf::<36>::new();
    let _ = write!(hdr, "App Switcher ({})", count);
    let hdr_size = if width < 480 { 1 } else { 2 };
    canvas.text(MARGIN, super::super::screens::top_bar_h(height) + 10, hdr.as_str(), hdr_size, theme::text());
    if count > 1 && width < 480 {
        canvas.text_right(
            width - MARGIN,
            super::super::screens::top_bar_h(height) + 10,
            "Swipe L/R",
            1,
            theme::text_dim(),
        );
    } else if width >= 480 {
        canvas.text_right(
            width - MARGIN,
            super::super::screens::top_bar_h(height) + 14,
            "Swipe card UP to close",
            1,
            theme::text_dim(),
        );
    }

    if count == 0 {
        let cy = l.card_y + l.card_h / 2;
        canvas.text_center(width / 2, cy - 10, "No recent apps open", 2, theme::text_dim());
        canvas.text_center(
            width / 2,
            cy + 16,
            "Open apps from SpringBoard Home",
            1,
            theme::text_faint(),
        );
    } else {
        let max_s = max_scroll(width, height, count);
        let scroll = frame.switcher_scroll.clamp(0, max_s);

        for idx in 0..count {
            let screen = frame.recent_apps[idx];
            let cx = card_x(width, &l, idx, scroll);
            if cx + l.card_w < 0 || cx >= width {
                continue;
            }
            draw_app_card(canvas, cx, l.card_y, l.card_w, l.card_h, screen, frame);
        }
    }

    // Bottom buttons: Home & Close All
    components::button(
        canvas,
        l.home_btn,
        "Home",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, l.home_btn, 4),
    );
    components::button(
        canvas,
        l.clear_btn,
        "Close All",
        if count > 0 { ButtonStyle::Danger } else { ButtonStyle::Secondary },
        components::is_pressed(frame.press_pos, l.clear_btn, 4),
    );
}

fn draw_app_card(
    canvas: &mut Canvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    screen: Screen,
    frame: &Frame,
) {
    let (title, icon, accent) = app_meta(screen);
    let compact = h < 100;
    let pressed = components::is_pressed(frame.press_pos, (x, y, w, h), 3);
    let p = theme::current();

    // Card shell
    canvas.round_rect(x, y, w, h, 16, if pressed { p.surface_hi } else { p.surface });
    canvas.round_rect_stroke(x, y, w, h, 16, if pressed { accent } else { p.border });

    // Top bar inside card: icon + title + red close button (X)
    let icon_size = if compact { 20 } else { 26 };
    let header_inset = if compact { 6 } else { 10 };
    canvas.round_rect(x + header_inset, y + header_inset, icon_size, icon_size, 7, accent);
    if icon == Icon::OsLogo {
        icons::draw_os_logo(
            canvas,
            x + header_inset + (icon_size - 16) / 2,
            y + header_inset + (icon_size - 16) / 2,
            16,
        );
    } else {
        icons::draw(
            canvas,
            x + header_inset + (icon_size - 16) / 2,
            y + header_inset + (icon_size - 16) / 2,
            icon,
            1,
            theme::rgb(255, 255, 255),
        );
    }
    canvas.text(
        x + if compact { 32 } else { 44 },
        y + if compact { 12 } else { 19 },
        truncate(title, if compact { 10 } else { 12 }),
        1,
        p.text,
    );

    let close_size = if compact { 18 } else { 24 };
    let close_r = (
        x + w - close_size - if compact { 8 } else { 10 },
        y + if compact { 6 } else { 10 },
        close_size,
        close_size,
    );
    let close_p = components::is_pressed(frame.press_pos, close_r, 4);
    canvas.round_rect(
        close_r.0,
        close_r.1,
        close_r.2,
        close_r.3,
        close_size / 2,
        if close_p { theme::rgb(255, 110, 110) } else { theme::RED },
    );
    canvas.text_center(
        close_r.0 + close_size / 2,
        close_r.1 + (close_size - 8) / 2,
        "X",
        1,
        theme::rgb(255, 255, 255),
    );

    // Mini preview body
    let body_inset = if compact { 6 } else { 10 };
    let body_x = x + body_inset;
    let body_y = y + if compact { 32 } else { 44 };
    let body_w = w - 2 * body_inset;
    let body_h = (h - if compact { 38 } else { 72 }).max(if compact { 20 } else { 40 });
    canvas.round_rect(body_x, body_y, body_w, body_h, 10, p.bg);
    canvas.round_rect_stroke(body_x, body_y, body_w, body_h, 10, p.border);

    // Live contextual preview snippet per app
    let mid_x = body_x + body_w / 2;
    let mid_y = body_y + body_h / 2;
    match screen {
        Screen::Alarm | Screen::TimeSettings => {
            let mut clk = FmtBuf::<16>::new();
            if let Some((hh, mm, _)) = time::wall_hms() {
                time::format_clock(&mut clk, hh, mm, None);
            } else {
                let _ = write!(clk, "--:--");
            }
            canvas.text_center(mid_x, mid_y - if compact { 8 } else { 12 }, clk.as_str(), if compact { 1 } else { 2 }, p.text);
            let mut tz = FmtBuf::<16>::new();
            let _ = write!(tz, "UTC{:+}", time::tz_offset_hours());
            if compact {
                canvas.text_center(mid_x, mid_y + 6, tz.as_str(), 1, accent);
            } else {
                canvas.text_center(mid_x, mid_y + 12, tz.as_str(), 1, accent);
            }
        }
        Screen::Dashboard | Screen::Tasks => {
            let pct = super::heap_percent(&frame.heap);
            let mut txt = FmtBuf::<20>::new();
            let _ = write!(txt, "RAM {}%", pct);
            canvas.text_center(mid_x, mid_y - 16, txt.as_str(), 2, theme::level_color(pct));
            components::progress_bar(
                canvas,
                body_x + 14,
                mid_y + 8,
                body_w - 28,
                8,
                pct.min(100) as u8,
                theme::level_color(pct),
            );
        }
        Screen::Maps => {
            canvas.text_center(mid_x, mid_y - 12, "Google Maps", 1, theme::GREEN);
            canvas.text_center(mid_x, mid_y + 6, "WPS Live Active", 1, p.text_dim);
        }
        Screen::Wifi => {
            let mut ip_s = FmtBuf::<20>::new();
            #[cfg(feature = "drv-wifi-s3")]
            {
                if let Some(ip) = crate::drivers::net_s3::ip_addr() {
                    let _ = write!(ip_s, "{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]);
                } else {
                    let _ = write!(ip_s, "Disconnected");
                }
            }
            #[cfg(not(feature = "drv-wifi-s3"))]
            {
                let _ = write!(ip_s, "Wi-Fi");
            }
            canvas.text_center(mid_x, mid_y - 4, ip_s.as_str(), 1, theme::BLUE);
        }
        _ => {
            canvas.text_center(
                mid_x,
                mid_y - 8,
                title,
                if compact { 1 } else { 2 },
                accent,
            );
            canvas.text_center(
                mid_x,
                mid_y + if compact { 6 } else { 14 },
                "Background",
                1,
                p.text_faint,
            );
        }
    }

    if !compact {
        canvas.text_center(x + w / 2, y + h - 18, "Tap to open", 1, p.text_faint);
    }
}

/// Find which background app card is at `(x, y)` and whether the close button was hit.
fn hit_card(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    recent: &[Screen],
    scroll_x: i32,
) -> Option<(Screen, bool)> {
    let l = geometry(width, height);
    let max_s = max_scroll(width, height, recent.len());
    let scroll = scroll_x.clamp(0, max_s);

    for (idx, &screen) in recent.iter().enumerate() {
        let cx = card_x(width, &l, idx, scroll);
        if x >= cx && x < cx + l.card_w && y >= l.card_y && y < l.card_y + l.card_h {
            let close_r = (cx + l.card_w - 38, l.card_y + 6, 32, 32);
            let is_close = x >= close_r.0
                && x < close_r.0 + close_r.2
                && y >= close_r.1
                && y < close_r.1 + close_r.3;
            return Some((screen, is_close));
        }
    }
    None
}

/// Handle a vertical swipe UP on a card in the App Switcher -> closes that app from background!
pub fn try_swipe_close(
    start_x: i32,
    start_y: i32,
    width: i32,
    height: i32,
    recent: &[Screen],
    scroll_x: i32,
) -> bool {
    if let Some((screen, _)) = hit_card(start_x, start_y, width, height, recent, scroll_x) {
        close_app(screen);
        return true;
    }
    false
}

pub fn on_touch(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    recent: &[Screen],
    scroll_x: i32,
) {
    let l = geometry(width, height);
    if in_rect(x, y, l.home_btn) {
        set_screen(Screen::Apps);
        return;
    }
    if in_rect(x, y, l.clear_btn) {
        close_all_apps();
        return;
    }
    if let Some((screen, is_close)) = hit_card(x, y, width, height, recent, scroll_x) {
        if is_close {
            close_app(screen);
        } else {
            set_screen(screen);
        }
    }
}

fn in_rect(x: i32, y: i32, r: (i32, i32, i32, i32)) -> bool {
    x >= r.0 - 4 && x < r.0 + r.2 + 4 && y >= r.1 - 4 && y < r.1 + r.3 + 4
}
