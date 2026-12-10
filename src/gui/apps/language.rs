//! Dedicated Language Settings app: English, Vietnamese, Simplified Chinese.

use super::super::canvas::Canvas;
use super::super::components::{self, ButtonStyle, TextProps, TextStyle};
use super::super::i18n::{self, Key, Language};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::{in_rect, mark_dirty, show_toast};

pub struct Layout {
    pub rows: [(i32, i32, i32, i32); 3],
}

pub fn geometry(width: i32, height: i32) -> Layout {
    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 6;
        let avail_h = (height - FOOTER - top - 4).max(70);
        let avail_w = width - 2 * MARGIN;
        let gap = 8;
        let cw = (avail_w - 2 * gap) / 3;
        return Layout {
            rows: [
                (MARGIN, top + 26, cw, avail_h - 32),
                (MARGIN + cw + gap, top + 26, cw, avail_h - 32),
                (MARGIN + 2 * (cw + gap), top + 26, cw, avail_h - 32),
            ],
        };
    }

    let narrow = width < 640;
    let title_y = super::super::screens::top_bar_h(height) + if narrow { 12 } else { 24 };
    let y0 = title_y + if narrow { 42 } else { 62 };
    let avail_w = width - 2 * MARGIN;
    let card_h = (height - FOOTER - 10 - y0).max(150);
    let gap = 8;
    let row_h = ((card_h - 46 - 2 * gap) / 3).clamp(36, 72);

    Layout {
        rows: [
            (MARGIN + 14, y0 + 36, avail_w - 28, row_h),
            (MARGIN + 14, y0 + 36 + row_h + gap, avail_w - 28, row_h),
            (MARGIN + 14, y0 + 36 + 2 * (row_h + gap), avail_w - 28, row_h),
        ],
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let layout = geometry(width, height);
    let cur = i18n::lang();

    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 6;
        canvas.text(MARGIN, top + 4, i18n::tr(Key::LangHeader), 1, theme::text());
        let items = [
            (Language::En, "EN", "English"),
            (Language::Vi, "VI", "Tieng Viet"),
            (Language::Zh, "ZH", "中文"),
        ];
        for (idx, (lang_val, code, label)) in items.iter().enumerate() {
            let rect = layout.rows[idx];
            let active = cur == *lang_val;
            let pressed = components::is_pressed(frame.press_pos, rect, 4);
            components::button(canvas, rect, "", ButtonStyle::Toggle(active), pressed);
            canvas.text_center(rect.0 + rect.2 / 2, rect.1 + 14, code, 2, if active { theme::accent() } else { theme::text() });
            canvas.text_center(rect.0 + rect.2 / 2, rect.1 + 42, label, 1, theme::text_dim());
        }
        return;
    }

    let narrow = width < 640;
    let title_y = super::super::screens::top_bar_h(height) + if narrow { 12 } else { 24 };
    components::screen_header(
        canvas,
        MARGIN,
        title_y,
        i18n::tr(Key::LangHeader),
        "English / Tiếng Việt / 中文",
    );

    let avail_w = width - 2 * MARGIN;
    let y0 = title_y + if narrow { 42 } else { 62 };
    let card_h = (height - FOOTER - 10 - y0).max(150);

    components::card(
        canvas,
        MARGIN,
        y0,
        avail_w,
        card_h,
        i18n::tr(Key::LangHeader),
        theme::GREEN,
        false,
    );
    icons::draw(canvas, MARGIN + avail_w - 34, y0 + 12, Icon::Globe, 1, theme::GREEN);

    let items = [
        (Language::En, "ENGLISH", "English (US) - System default"),
        (Language::Vi, "TIẾNG VIỆT", "Tiếng Việt - Hỗ trợ đầy đủ dấu"),
        (Language::Zh, "中文", "简体中文 - 系统语言"),
    ];

    for (idx, (lang_val, title, desc)) in items.iter().enumerate() {
        let rect = layout.rows[idx];
        let active = cur == *lang_val;
        let pressed = components::is_pressed(frame.press_pos, rect, 4);
        components::button(canvas, rect, "", ButtonStyle::Toggle(active), pressed);

        icons::badge(
            canvas,
            rect.0 + 12,
            rect.1 + (rect.3 - 28) / 2,
            28,
            Icon::Globe,
            if active { theme::GREEN } else { theme::text_dim() },
            theme::surface_hi(),
        );
        canvas.text(
            rect.0 + 50,
            rect.1 + 14,
            title,
            2,
            if active { theme::accent() } else { theme::text() },
        );
        components::text(
            canvas,
            rect.0 + 50,
            rect.1 + 38,
            desc,
            TextProps::new(TextStyle::Muted),
        );
        if active {
            icons::draw(
                canvas,
                rect.0 + rect.2 - 28,
                rect.1 + (rect.3 - 16) / 2,
                Icon::Check,
                1,
                theme::GREEN,
            );
        }
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let layout = geometry(width, height);
    let langs = [
        (Language::En, "English"),
        (Language::Vi, "Tiếng Việt"),
        (Language::Zh, "中文"),
    ];
    for (idx, (lang_val, toast)) in langs.iter().enumerate() {
        if in_rect(x, y, layout.rows[idx]) {
            i18n::set_lang(*lang_val);
            crate::kernel::config::set_lang(idx as u8);
            mark_dirty();
            show_toast(toast);
            return;
        }
    }
}
