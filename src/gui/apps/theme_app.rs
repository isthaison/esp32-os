//! Theme & Language Settings app: Dark/Light mode, Accent presets & EN/VI/ZH language.

use super::super::canvas::Canvas;
use super::super::components::{self, ButtonStyle};
use super::super::i18n::{self, Key, Language};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN, TOP_BAR};
use super::super::theme::{self, AccentPreset, ThemeMode};
use super::super::{in_rect, mark_dirty, show_toast};

pub struct Layout {
    pub dark: (i32, i32, i32, i32),
    pub light: (i32, i32, i32, i32),
    pub accents: [(i32, i32, i32, i32); 5],
    pub langs: [(i32, i32, i32, i32); 3],
}

pub fn geometry(width: i32, _height: i32) -> Layout {
    let narrow = width < 640;
    let title_y = TOP_BAR + if narrow { 12 } else { 20 };
    let y0 = title_y + if narrow { 38 } else { 52 };
    let avail_w = width - 2 * MARGIN;
    let card_h = if narrow { 82 } else { 94 };
    let mode_btn_y = y0 + 36;
    let w2 = (avail_w - 38) / 2;

    let acc_y = y0 + card_h + 10;
    let acc_btn_y = acc_y + 36;
    let gap = 8;
    let w5 = (avail_w - 28 - 4 * gap) / 5;

    let lang_y = acc_y + card_h + 10;
    let lang_btn_y = lang_y + 38;
    let w3 = (avail_w - 28 - 2 * gap) / 3;

    Layout {
        dark: (MARGIN + 14, mode_btn_y, w2, 34),
        light: (MARGIN + 14 + w2 + 10, mode_btn_y, w2, 34),
        accents: [
            (MARGIN + 14, acc_btn_y, w5, 34),
            (MARGIN + 14 + (w5 + gap), acc_btn_y, w5, 34),
            (MARGIN + 14 + 2 * (w5 + gap), acc_btn_y, w5, 34),
            (MARGIN + 14 + 3 * (w5 + gap), acc_btn_y, w5, 34),
            (MARGIN + 14 + 4 * (w5 + gap), acc_btn_y, w5, 34),
        ],
        langs: [
            (MARGIN + 14, lang_btn_y, w3, 36),
            (MARGIN + 14 + (w3 + gap), lang_btn_y, w3, 36),
            (MARGIN + 14 + 2 * (w3 + gap), lang_btn_y, w3, 36),
        ],
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let narrow = width < 640;
    let title_y = TOP_BAR + if narrow { 12 } else { 20 };
    components::screen_header(
        canvas,
        MARGIN,
        title_y,
        i18n::tr(Key::ThemeTitle),
        i18n::tr(Key::ThemeSub),
    );

    let p = theme::current();
    let avail_w = width - 2 * MARGIN;
    let y0 = title_y + if narrow { 38 } else { 52 };
    let card_h = if narrow { 82 } else { 94 };
    let layout = geometry(width, canvas.height());
    let is_dark = theme::mode() == ThemeMode::Dark;

    components::card(
        canvas,
        MARGIN,
        y0,
        avail_w,
        card_h,
        i18n::tr(Key::ModeHeader),
        p.accent,
        false,
    );
    icons::draw(
        canvas,
        MARGIN + avail_w - 34,
        y0 + 12,
        Icon::Brightness,
        1,
        if is_dark { p.accent } else { theme::AMBER },
    );

    components::button(
        canvas,
        layout.dark,
        i18n::tr(Key::DarkMode),
        ButtonStyle::Toggle(is_dark),
        components::is_pressed(frame.press_pos, layout.dark, 4),
    );
    components::button(
        canvas,
        layout.light,
        i18n::tr(Key::LightMode),
        ButtonStyle::Toggle(!is_dark),
        components::is_pressed(frame.press_pos, layout.light, 4),
    );

    let acc_y = y0 + card_h + 10;
    components::card(
        canvas,
        MARGIN,
        acc_y,
        avail_w,
        card_h,
        i18n::tr(Key::AccentHeader),
        theme::BLUE,
        false,
    );

    let presets = [
        (AccentPreset::Teal, "TEAL"),
        (AccentPreset::Blue, "BLUE"),
        (AccentPreset::Violet, "VIO"),
        (AccentPreset::Green, "GRN"),
        (AccentPreset::Amber, "AMB"),
    ];
    let active = theme::accent_preset();
    for (idx, (preset, label)) in presets.iter().enumerate() {
        let rect = layout.accents[idx];
        components::button(
            canvas,
            rect,
            label,
            ButtonStyle::Toggle(active == *preset),
            components::is_pressed(frame.press_pos, rect, 3),
        );
    }

    let lang_y = acc_y + card_h + 10;
    let lang_h = (canvas.height() - FOOTER - 12 - lang_y).max(88);
    components::card(
        canvas,
        MARGIN,
        lang_y,
        avail_w,
        lang_h,
        i18n::tr(Key::LangHeader),
        theme::GREEN,
        false,
    );

    let cur_lang = i18n::lang();
    let langs = [
        (Language::En, i18n::tr(Key::LangEn)),
        (Language::Vi, i18n::tr(Key::LangVi)),
        (Language::Zh, i18n::tr(Key::LangZh)),
    ];
    for (idx, (lang_val, label)) in langs.iter().enumerate() {
        let rect = layout.langs[idx];
        components::button(
            canvas,
            rect,
            label,
            ButtonStyle::Toggle(cur_lang == *lang_val),
            components::is_pressed(frame.press_pos, rect, 3),
        );
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let layout = geometry(width, height);
    if in_rect(x, y, layout.dark) {
        theme::set_mode(ThemeMode::Dark);
        crate::kernel::config::set_theme(0, theme::accent_preset() as u8);
        mark_dirty();
        show_toast("Dark mode");
        return;
    }
    if in_rect(x, y, layout.light) {
        theme::set_mode(ThemeMode::Light);
        crate::kernel::config::set_theme(1, theme::accent_preset() as u8);
        mark_dirty();
        show_toast("Light mode");
        return;
    }

    let presets = [
        (AccentPreset::Teal, "Accent: Teal"),
        (AccentPreset::Blue, "Accent: Blue"),
        (AccentPreset::Violet, "Accent: Violet"),
        (AccentPreset::Green, "Accent: Green"),
        (AccentPreset::Amber, "Accent: Amber"),
    ];
    for (idx, (preset, msg)) in presets.iter().enumerate() {
        if in_rect(x, y, layout.accents[idx]) {
            theme::set_accent(*preset);
            crate::kernel::config::set_theme(
                if theme::mode() == ThemeMode::Light { 1 } else { 0 },
                idx as u8,
            );
            mark_dirty();
            show_toast(msg);
            return;
        }
    }

    let langs = [
        (Language::En, "English"),
        (Language::Vi, "Tiếng Việt"),
        (Language::Zh, "中文"),
    ];
    for (idx, (lang_val, msg)) in langs.iter().enumerate() {
        if in_rect(x, y, layout.langs[idx]) {
            i18n::set_lang(*lang_val);
            crate::kernel::config::set_lang(idx as u8);
            mark_dirty();
            show_toast(msg);
            return;
        }
    }
}
