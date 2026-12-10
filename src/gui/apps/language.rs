//! Dedicated Language Settings app: English, Vietnamese, Simplified Chinese.

use super::super::canvas::Canvas;
use super::super::components::{self, ButtonStyle, TextProps, TextStyle};
use super::super::i18n::{self, Key, Language};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER, MARGIN, TOP_BAR};
use super::super::theme;
use super::super::{in_rect, mark_dirty, show_toast};

pub struct Layout {
    pub rows: [(i32, i32, i32, i32); 3],
}

pub fn geometry(width: i32, _height: i32) -> Layout {
    let narrow = width < 640;
    let title_y = TOP_BAR + if narrow { 14 } else { 24 };
    let y0 = title_y + if narrow { 46 } else { 62 };
    let avail_w = width - 2 * MARGIN;
    let row_h = if narrow { 64 } else { 72 };
    let gap = 12;

    Layout {
        rows: [
            (MARGIN + 14, y0 + 40, avail_w - 28, row_h),
            (MARGIN + 14, y0 + 40 + row_h + gap, avail_w - 28, row_h),
            (MARGIN + 14, y0 + 40 + 2 * (row_h + gap), avail_w - 28, row_h),
        ],
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let narrow = width < 640;
    let title_y = TOP_BAR + if narrow { 14 } else { 24 };
    components::screen_header(
        canvas,
        MARGIN,
        title_y,
        i18n::tr(Key::LangHeader),
        "English / Tiếng Việt / 中文",
    );

    let avail_w = width - 2 * MARGIN;
    let y0 = title_y + if narrow { 46 } else { 62 };
    let card_h = (canvas.height() - FOOTER - 14 - y0).max(240);
    let layout = geometry(width, canvas.height());
    let cur = i18n::lang();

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
