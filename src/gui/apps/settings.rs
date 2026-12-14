//! System Settings hub displaying a scrollable list of all OS settings pages.

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf};
use super::super::components;
use super::super::i18n;
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::{Screen, set_screen, show_toast};
use crate::kernel::{config, pkg, time};

pub const ITEM_COUNT: usize = 9;

enum SettingsTarget {
    Core(Screen),
    Pkg(&'static str),
}

const ITEMS: [(&str, Icon, SettingsTarget); ITEM_COUNT] = [
    ("Wi-Fi", Icon::Wifi, SettingsTarget::Core(Screen::Wifi)),
    ("Bluetooth", Icon::Bluetooth, SettingsTarget::Core(Screen::Bluetooth)),
    ("Battery & Power", Icon::Power, SettingsTarget::Pkg("power")),
    ("Date & Time", Icon::Bell, SettingsTarget::Pkg("time")),
    ("Display & Audio", Icon::Control, SettingsTarget::Core(Screen::Control)),
    ("Theme & Colors", Icon::Brightness, SettingsTarget::Pkg("theme")),
    ("Language", Icon::Globe, SettingsTarget::Pkg("language")),
    ("System & Tasks", Icon::Tasks, SettingsTarget::Core(Screen::Tasks)),
    ("About ESP32-OS", Icon::OsLogo, SettingsTarget::Pkg("about")),
];

pub fn list_rect(width: i32, height: i32) -> (i32, i32, i32, i32) {
    let top = super::super::screens::top_bar_h(height);
    let header_h = if height >= 560 {
        66
    } else if height >= 420 {
        52
    } else if height >= 240 {
        42
    } else {
        22
    };
    let y = top + header_h;
    let w = (width - 2 * MARGIN).max(160);
    let h = (height - FOOTER - y - 4).max(60);
    (MARGIN, y, w, h)
}

pub fn row_height(height: i32) -> i32 {
    if height >= 560 {
        48
    } else if height >= 420 {
        40
    } else if height >= 240 {
        34
    } else {
        28
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    if height < 240 {
        canvas.text(MARGIN, 28, "Settings", 1, theme::text());
    } else {
        let title_y = super::super::screens::top_bar_h(height) + if height >= 560 { 18 } else { 8 };
        components::screen_header(
            canvas,
            MARGIN,
            title_y,
            "Settings",
            "System preferences & tools",
        );
    }

    let rect = list_rect(width, height);
    let rh = row_height(height);
    let cfg = config::current();

    components::scroll_list(
        canvas,
        rect,
        ITEM_COUNT,
        rh,
        6,
        frame.settings_scroll,
        frame.press_pos,
        |canvas, item_rect, idx, pressed| {
            let (ix, iy, iw, ih) = item_rect;
            let (title, icon, _) = ITEMS[idx];
            let p = theme::current();
            let fill = if pressed { p.accent_dark } else { p.surface };
            canvas.round_rect(ix, iy, iw, ih, 8, fill);
            canvas.round_rect_stroke(
                ix,
                iy,
                iw,
                ih,
                8,
                if pressed { p.accent } else { p.border },
            );

            let accent = match idx {
                0 => theme::BLUE,
                1 => theme::VIOLET,
                2 => theme::RED,
                3 => theme::AMBER,
                4 => theme::accent(),
                5 => theme::GREEN,
                6 => theme::BLUE,
                _ => theme::accent(),
            };

            icons::badge(canvas, ix + 8, iy + (ih - 24) / 2, 24, icon, accent, p.surface_hi);
            canvas.text(ix + 40, iy + (ih - 8) / 2, title, 1, p.text);

            let mut right = FmtBuf::<24>::new();
            let right_col = match idx {
                0 => {
                    #[cfg(feature = "drv-wifi-s3")]
                    {
                        if crate::drivers::wifi_s3::connect_status()
                            == crate::drivers::wifi_s3::ConnectStatus::Connected
                        {
                            let _ = write!(right, "Connected >");
                            theme::GREEN
                        } else if frame.wifi_enabled {
                            let _ = write!(right, "On >");
                            theme::accent()
                        } else {
                            let _ = write!(right, "Off >");
                            theme::text_faint()
                        }
                    }
                    #[cfg(not(feature = "drv-wifi-s3"))]
                    {
                        let _ = write!(right, "Off >");
                        theme::text_faint()
                    }
                }
                1 => {
                    let _ = write!(right, "{} >", if frame.ble_enabled { "On" } else { "Off" });
                    if frame.ble_enabled { theme::BLUE } else { theme::text_faint() }
                }
                2 => {
                    let st = crate::drivers::power::status();
                    let _ = write!(right, "{}% >", st.battery_pct);
                    if st.charging { theme::BLUE } else { theme::GREEN }
                }
                3 => {
                    let _ = write!(
                        right,
                        "UTC{:+} {} >",
                        time::tz_offset_hours(),
                        if time::use_24h() { "24H" } else { "12H" }
                    );
                    theme::accent()
                }
                4 => {
                    let _ = write!(right, "{}% >", frame.brightness);
                    theme::AMBER
                }
                5 => {
                    let _ = write!(right, "{} >", if cfg.theme_mode == 0 { "Dark" } else { "Light" });
                    theme::text_dim()
                }
                6 => {
                    let code = match i18n::lang() {
                        i18n::Language::En => "EN",
                        i18n::Language::Vi => "VI",
                        i18n::Language::Zh => "ZH",
                    };
                    let _ = write!(right, "{} >", code);
                    theme::GREEN
                }
                7 => {
                    let _ = write!(right, "{} tasks >", frame.tasks.len());
                    theme::text_dim()
                }
                _ => {
                    let _ = write!(right, "v0.1.0 >");
                    theme::text_dim()
                }
            };
            canvas.text_right(ix + iw - 10, iy + (ih - 8) / 2, right.as_str(), 1, right_col);
        },
    );
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32, scroll_px: i32) {
    let rect = list_rect(width, height);
    let rh = row_height(height);
    if let Some(idx) = components::scroll_list_hit(x, y, rect, ITEM_COUNT, rh, 6, scroll_px) {
        match ITEMS[idx].2 {
            SettingsTarget::Core(scr) => set_screen(scr),
            SettingsTarget::Pkg(id) => {
                if pkg::launch(id).is_ok() {
                    set_screen(Screen::AppHost);
                } else {
                    show_toast("Install module from Store");
                    set_screen(Screen::Store);
                }
            }
        }
    }
}
