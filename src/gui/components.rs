//! Reusable immediate-mode UI components with `onpress` tactile feedback.

use core::fmt::Write;

use super::canvas::{Canvas, FmtBuf, tail_px, truncate, truncate_px};
use super::theme::{self, Color};

/// Normalized UI interaction event delivered to screens and widgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum UiEvent {
    Tap { x: i32, y: i32 },
    Drag { start_x: i32, start_y: i32, x: i32, y: i32 },
    Key(KeyboardEvent),
    Back,
}

/// Reusable editable text buffer that handles [`KeyboardEvent`] uniformly.
#[allow(dead_code)]
pub struct TextInputState<const N: usize> {
    buf: [u8; N],
    pub len: usize,
    pub kb_mode: u8,
}

#[allow(dead_code)]
impl<const N: usize> TextInputState<N> {
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
            kb_mode: 0,
        }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn push_char(&mut self, b: u8) -> bool {
        if self.len < N && (0x20..=0x7E).contains(&b) {
            self.buf[self.len] = b;
            self.len += 1;
            true
        } else {
            false
        }
    }

    pub fn backspace(&mut self) -> bool {
        if self.len > 0 {
            self.len -= 1;
            true
        } else {
            false
        }
    }

    /// Apply a [`KeyboardEvent`]. Returns `Some(true)` on Submit, `Some(false)` on edit/mode change.
    pub fn handle_key(&mut self, ev: KeyboardEvent) -> Option<bool> {
        match ev {
            KeyboardEvent::Char(b) => {
                self.push_char(b);
                Some(false)
            }
            KeyboardEvent::Backspace => {
                self.backspace();
                Some(false)
            }
            KeyboardEvent::Mode(m) => {
                self.kb_mode = m;
                Some(false)
            }
            KeyboardEvent::Submit => Some(true),
        }
    }
}

/// Check if `(x, y)` falls inside `rect` (with `pad` px margin).
pub fn hit_rect(x: i32, y: i32, rect: (i32, i32, i32, i32), pad: i32) -> bool {
    x >= rect.0 - pad
        && x < rect.0 + rect.2 + pad
        && y >= rect.1 - pad
        && y < rect.1 + rect.3 + pad
}

/// Check if an optional live touch position falls inside `rect` (with `pad` px margin).
pub fn is_pressed(press_pos: Option<(i32, i32)>, rect: (i32, i32, i32, i32), pad: i32) -> bool {
    let Some((px, py)) = press_pos else {
        return false;
    };
    hit_rect(px, py, rect, pad)
}

#[derive(Clone, Copy)]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Success,
    Danger,
    Toggle(bool),
}

/// Interactive button with `onpress` highlight and 1 px tactile press offset.
pub fn button(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    label: &str,
    style: ButtonStyle,
    pressed: bool,
) {
    let (x, y, w, h) = rect;
    if w <= 0 || h <= 0 {
        return;
    }
    let p = theme::current();
    let white = theme::rgb(255, 255, 255);
    let (fill, fg) = match style {
        ButtonStyle::Primary => {
            if pressed {
                (Canvas::lerp_color(p.accent, white, 50), white)
            } else {
                (p.accent, white)
            }
        }
        ButtonStyle::Secondary => {
            if pressed {
                (p.border, p.text)
            } else {
                (p.surface_hi, p.text)
            }
        }
        ButtonStyle::Success => {
            if pressed {
                (Canvas::lerp_color(theme::GREEN, white, 50), white)
            } else {
                (theme::GREEN, white)
            }
        }
        ButtonStyle::Danger => {
            if pressed {
                (Canvas::lerp_color(theme::RED, white, 50), white)
            } else {
                (theme::RED, white)
            }
        }
        ButtonStyle::Toggle(on) => {
            if pressed {
                (Canvas::lerp_color(p.accent, white, 50), white)
            } else if on {
                (p.accent, white)
            } else {
                (p.surface_hi, p.text)
            }
        }
    };

    // Tactile Slate Capsule geometry (r = h / 2):
    // Secondary uses surface_hi + border hairline; Primary/Danger/Success use vibrant solid pills.
    let rad = (h / 2).max(8);
    if matches!(style, ButtonStyle::Secondary) || matches!(style, ButtonStyle::Toggle(false)) {
        let btn_tint = if pressed { p.border } else { p.surface_hi };
        canvas.liquid_glass(x, y, w, h, rad, btn_tint, 255);
    } else {
        canvas.liquid_glass(x, y, w, h, rad, fill, 255);
    }
    let dy = if pressed { 1 } else { 0 };
    let label = truncate_px(label, (w - 12).max(8), 1);
    canvas.text_center(x + w / 2, y + (h - 8) / 2 + dy, label, 1, fg);
}

/// Selectable pill chip for tabs, filters, and segmented controls.
pub fn chip(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    label: &str,
    selected: bool,
    pressed: bool,
) {
    let style = if selected {
        ButtonStyle::Primary
    } else {
        ButtonStyle::Secondary
    };
    button(canvas, rect, label, style, pressed);
}

/// Standardized iOS/Ubuntu-style pill toggle switch.
#[allow(dead_code)]
pub fn toggle_switch(canvas: &mut Canvas, rect: (i32, i32, i32, i32), on: bool, pressed: bool) {
    let (x, y, w, h) = rect;
    if w < 20 || h < 12 {
        return;
    }
    let p = theme::current();
    let track_fill = if on { p.accent } else { p.surface_hi };
    let border = if pressed {
        p.text
    } else if on {
        p.accent
    } else {
        p.border
    };
    let radius = h / 2;
    canvas.round_rect(x, y, w, h, radius, track_fill);
    canvas.round_rect_stroke(x, y, w, h, radius, border);
    let knob = (h - 6).max(6);
    let kx = if on { x + w - knob - 3 } else { x + 3 };
    let ky = y + (h - knob) / 2;
    canvas.round_rect(kx, ky, knob, knob, knob / 2, p.text);
}

/// Standardized single-line text input field with focus ring, placeholder, and optional masking.
#[allow(dead_code)]
pub fn text_field(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    value: &str,
    placeholder: &str,
    focused: bool,
    masked: bool,
) {
    let (x, y, w, h) = rect;
    if w <= 8 || h <= 8 {
        return;
    }
    let p = theme::current();
    canvas.smoked_card(x, y, w, h, 14, p.surface, 255);
    if focused {
        canvas.round_rect_stroke(x, y, w, h, 14, p.accent);
        canvas.round_rect_stroke(x + 1, y + 1, w - 2, h - 2, 13, p.accent);
    }
    let ty = y + (h - 8) / 2;
    let max_px = (w - 28).max(8);
    let shown: &str;
    let mut dots = FmtBuf::<48>::new();
    if value.is_empty() {
        let ph = truncate_px(placeholder, max_px, 1);
        canvas.text(x + 14, ty, ph, 1, p.text_faint);
        shown = "";
    } else if masked {
        let dot_w = Canvas::text_width("*", 1).max(4);
        let max_dots = ((max_px / dot_w) as usize).min(48);
        for _ in 0..value.chars().count().min(max_dots) {
            let _ = dots.write_char('*');
        }
        shown = dots.as_str();
        canvas.text(x + 14, ty, shown, 1, p.text);
    } else {
        shown = if focused {
            tail_px(value, max_px, 1)
        } else {
            truncate_px(value, max_px, 1)
        };
        canvas.text(x + 14, ty, shown, 1, p.text);
    }
    if focused {
        let cx = x + 14 + Canvas::text_width(shown, 1) + 1;
        if cx + 2 < x + w - 4 {
            canvas.fill_rect(cx, ty - 1, 2, 10, p.accent);
        }
    }
}

/// Flat matte surface card with `onpress` highlight (Tactile Slate r = 16).
pub fn card(
    canvas: &mut Canvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    title: &str,
    accent: Color,
    pressed: bool,
) {
    let p = theme::current();
    let tint = if pressed { p.surface_hi } else { p.surface };
    canvas.smoked_card(x, y, w, h, 16, tint, 255);
    canvas.text_tracked(
        x + 14,
        y + 12,
        truncate_px(title, (w - 28).max(8), 1),
        1,
        accent,
        1,
    );
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum TextStyle {
    Title,
    Body,
    Muted,
    Caption,
    Accent,
    Success,
    Warning,
    Danger,
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

pub struct TextProps {
    pub style: TextStyle,
    pub align: TextAlign,
    pub scale: i32,
    pub max_chars: Option<usize>,
}

impl TextProps {
    pub const fn new(style: TextStyle) -> Self {
        Self {
            style,
            align: TextAlign::Left,
            scale: 1,
            max_chars: None,
        }
    }
}

/// Reusable styled text component with alignment, scaling and truncation.
pub fn text(canvas: &mut Canvas, x: i32, y: i32, content: &str, props: TextProps) {
    let p = theme::current();
    let color = match props.style {
        TextStyle::Title | TextStyle::Body => p.text,
        TextStyle::Muted => p.text_dim,
        TextStyle::Caption => p.text_faint,
        TextStyle::Accent => p.accent,
        TextStyle::Success => theme::GREEN,
        TextStyle::Warning => theme::AMBER,
        TextStyle::Danger => theme::RED,
    };
    let s = props.scale.max(1);
    let slice = match props.max_chars {
        Some(n) => truncate(content, n),
        None => content,
    };
    match props.align {
        TextAlign::Left => {
            canvas.text(x, y, slice, s, color);
        }
        TextAlign::Center => {
            canvas.text_center(x, y, slice, s, color);
        }
        TextAlign::Right => {
            canvas.text_right(x, y, slice, s, color);
        }
    }
}

/// Consistent page title + subtitle header for secondary OS screens.
pub fn screen_header(canvas: &mut Canvas, x: i32, y: i32, title: &str, subtitle: &str) {
    let narrow = canvas.width() < 640;
    text(
        canvas,
        x,
        y,
        title,
        TextProps {
            scale: if narrow { 2 } else { 3 },
            ..TextProps::new(TextStyle::Title)
        },
    );
    text(
        canvas,
        x,
        y + if narrow { 24 } else { 34 },
        subtitle,
        TextProps::new(TextStyle::Muted),
    );
}

/// Interactive list row (e.g. Wi-Fi AP, Task item) with `onpress` highlight.
pub fn list_row(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    left: &str,
    right: &str,
    right_color: Color,
    pressed: bool,
) {
    let (x, y, w, h) = rect;
    let p = theme::current();
    let fg = if pressed { theme::rgb(255, 255, 255) } else { p.text };
    let r_col = if pressed { theme::rgb(255, 255, 255) } else { right_color };
    if pressed {
        canvas.smoked_card(x, y, w, h, 14, p.accent, 255);
    } else {
        canvas.smoked_card(x, y, w, h, 14, p.surface, 255);
    }
    let rw = Canvas::text_width(right, 1).min((w / 2).max(24));
    let right_fit = truncate_px(right, rw, 1);
    let left_max = (w - 28 - rw - 8).max(24);
    let left_fit = truncate_px(left, left_max, 1);
    canvas.text(x + 14, y + (h - 8) / 2, left_fit, 1, fg);
    canvas.text_right(x + w - 14, y + (h - 8) / 2, right_fit, 1, r_col);
}

/// Rounded horizontal progress bar (`0..=100`).
pub fn progress_bar(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, pct: u8, color: Color) {
    canvas.round_rect(x, y, w, h, h / 2, theme::surface_hi());
    if pct > 0 {
        let fill_w = (w * pct.min(100) as i32 / 100).max(h.min(w));
        canvas.round_rect(x, y, fill_w, h, h / 2, color);
    }
}

/// Interactive iOS 18 horizontal slider with thin rounded track, active fill, and white circular knob.
pub fn slider(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    value: u32,
    min: u32,
    max: u32,
    accent: Color,
    active: bool,
) {
    let (x, y, w, h) = rect;
    let p = theme::current();
    let span = max.saturating_sub(min).max(1);
    let clamped = value.clamp(min, max) - min;

    if h >= 40 {
        // Chunky iOS 18 Control Center glass pill slider (easy 1-finger drag target)
        let rad = (h / 2).clamp(14, 22);
        canvas.round_rect(x, y, w, h, rad, p.surface_hi);
        let fill_w = (clamped.saturating_mul(w as u32) / span) as i32;
        let fill_w = fill_w.clamp(rad * 2, w);
        canvas.round_rect(x, y, fill_w, h, rad, accent);
        // Subtle vertical white grip pill near the leading edge of the fill
        let grip_x = (x + fill_w - 14).max(x + rad);
        canvas.round_rect(grip_x, y + (h - 18) / 2, 4, 18, 2, theme::rgb(255, 255, 255));
        if active {
            canvas.round_rect_stroke(x, y, w, h, rad, p.text);
        }
        return;
    }

    let track_h = 6;
    let track_y = y + (h - track_h) / 2;
    let knob_w = 34.min(w / 4).max(22);
    let knob_h = 20.min(h.max(16));
    let usable = (w - knob_w).max(1) as u32;
    let knob_x = x + (clamped.saturating_mul(usable) / span) as i32;
    let knob_y = y + (h - knob_h) / 2;

    canvas.round_rect(x, track_y, w, track_h, track_h / 2, p.surface_hi);
    let fill_w = (knob_x - x + knob_w / 2).clamp(track_h, w);
    canvas.round_rect(x, track_y, fill_w, track_h, track_h / 2, accent);

    // Tactile Slate high-contrast capsule thumb
    let thumb_tint = if active {
        accent
    } else if theme::mode() == theme::ThemeMode::Light {
        theme::rgb(255, 255, 255)
    } else {
        theme::rgb(236, 240, 248)
    };
    canvas.round_rect(knob_x, knob_y, knob_w, knob_h, knob_h / 2, thumb_tint);
    if !active {
        canvas.round_rect_stroke(knob_x, knob_y, knob_w, knob_h, knob_h / 2, p.border);
    }
}

/// Map a touch X coordinate inside `rect` to `[min, max]`, aligned with `slider()` geometry.
pub fn slider_value(x: i32, rect: (i32, i32, i32, i32), min: u32, max: u32) -> u32 {
    let (rx, _, rw, rh) = rect;
    let knob_w = if rh >= 40 {
        24
    } else {
        34.min(rw / 4).max(22)
    };
    let usable = (rw - knob_w).max(1);
    let rel = (x - (rx + knob_w / 2)).clamp(0, usable) as u32;
    let usable_u = usable as u32;
    let span = max.saturating_sub(min);
    min + (rel.saturating_mul(span).saturating_add(usable_u / 2)) / usable_u
}

/// Hit-test a slider rect with generous touch margin without overlapping neighbors.
pub fn slider_hit(x: i32, y: i32, rect: (i32, i32, i32, i32)) -> bool {
    const PAD_X: i32 = 16;
    const PAD_Y: i32 = 6;
    x >= rect.0 - PAD_X
        && x < rect.0 + rect.2 + PAD_X
        && y >= rect.1 - PAD_Y
        && y < rect.1 + rect.3 + PAD_Y
}

/// Key-value row inside a card.
pub fn info_row(canvas: &mut Canvas, x: i32, w: i32, y: i32, label: &str, value: &str) {
    let p = theme::current();
    canvas.text_tracked(x + 18, y, label, 1, p.text_faint, 1);
    canvas.text_right(x + w - 18, y, value, 1, p.text);
}

/// Compact pill badge (status chip).
pub fn pill_chip(canvas: &mut Canvas, x: i32, y: i32, text_str: &str, fg: Color, bg: Color) {
    let w = Canvas::text_width(text_str, 1) + 20;
    canvas.round_rect(x, y, w, 22, 11, bg);
    canvas.text(x + 10, y + 7, text_str, 1, fg);
}

pub struct TextInputProps<'a> {
    pub value: &'a str,
    pub placeholder: &'a str,
    pub focused: bool,
    pub masked: bool,
    pub pressed: bool,
    pub now_ms: u64,
}

/// Single-line text input box with placeholder, focus border, tail-scroll, masking and blinking cursor.
pub fn text_input(canvas: &mut Canvas, rect: (i32, i32, i32, i32), props: TextInputProps<'_>) {
    let (x, y, w, h) = rect;
    let p = theme::current();
    let fill = if props.pressed { p.surface_hi } else { p.surface };
    let border = if props.focused { p.accent } else { p.border };

    canvas.round_rect(x, y, w, h, 8, fill);
    canvas.round_rect_stroke(x, y, w, h, 8, border);

    let cursor_on = props.focused && ((props.now_ms / 500) % 2 == 0);
    if props.value.is_empty() {
        if cursor_on {
            canvas.fill_rect(x + 10, y + 8, 2, h - 16, p.accent);
            canvas.text(x + 16, y + (h - 8) / 2, props.placeholder, 1, p.text_faint);
        } else {
            canvas.text(x + 10, y + (h - 8) / 2, props.placeholder, 1, p.text_faint);
        }
        return;
    }

    let scale = 2;
    let max_chars = ((w - 24) / (8 * scale)).max(4) as usize;
    let mut disp = FmtBuf::<48>::new();
    let chars_count = props.value.chars().count();
    let skip = chars_count.saturating_sub(max_chars.saturating_sub(1));
    for ch in props.value.chars().skip(skip) {
        let _ = disp.write_char(if props.masked { '*' } else { ch });
    }
    if cursor_on {
        let _ = disp.write_char('_');
    }
    canvas.text(x + 10, y + (h - 16) / 2, disp.as_str(), scale, p.text);
}

pub struct ScrollMetrics {
    pub max_scroll: i32,
    pub row_step: i32,
}

/// Compute scroll bounds for a uniform-height list inside `view_h`.
pub fn scroll_list_metrics(view_h: i32, item_count: usize, row_h: i32, gap: i32) -> ScrollMetrics {
    let row_step = row_h + gap;
    let total_h = if item_count == 0 {
        0
    } else {
        item_count as i32 * row_step - gap
    };
    ScrollMetrics {
        max_scroll: (total_h - view_h).max(0),
        row_step,
    }
}

/// Render a vertically scrollable list with automatic scrollbar thumb when content overflows.
#[allow(clippy::too_many_arguments)]
pub fn scroll_list<F>(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    item_count: usize,
    row_h: i32,
    gap: i32,
    scroll_px: i32,
    press_pos: Option<(i32, i32)>,
    mut draw_item: F,
) where
    F: FnMut(&mut Canvas, (i32, i32, i32, i32), usize, bool),
{
    let (x, y, w, h) = rect;
    if w <= 0 || h <= 0 || item_count == 0 {
        return;
    }

    let metrics = scroll_list_metrics(h, item_count, row_h, gap);
    let scroll = scroll_px.clamp(0, metrics.max_scroll);
    let item_w = if metrics.max_scroll > 0 { w - 8 } else { w };

    canvas.with_clip((x, y, item_w, h), |canvas| {
        for idx in 0..item_count {
            let ry = y + idx as i32 * metrics.row_step - scroll;
            if ry + row_h <= y || ry >= y + h {
                continue;
            }
            let item_rect = (x, ry, item_w, row_h);
            let pressed = is_pressed(press_pos, item_rect, 2);
            draw_item(canvas, item_rect, idx, pressed);
        }
    });

    if metrics.max_scroll > 0 {
        let track_x = x + w - 4;
        canvas.round_rect(track_x, y, 4, h, 2, theme::surface_hi());
        let total_h = item_count as i32 * metrics.row_step - gap;
        let thumb_h = (h * h / total_h.max(1)).clamp(16, h);
        let thumb_y = y + (h - thumb_h) * scroll / metrics.max_scroll;
        canvas.round_rect(track_x, thumb_y, 4, thumb_h, 2, theme::accent());
    }
}

/// Hit-test a touch `(tx, ty)` inside a `scroll_list` and return the tapped item index.
pub fn scroll_list_hit(
    tx: i32,
    ty: i32,
    rect: (i32, i32, i32, i32),
    item_count: usize,
    row_h: i32,
    gap: i32,
    scroll_px: i32,
) -> Option<usize> {
    let (x, y, w, h) = rect;
    if tx < x || tx >= x + w || ty < y || ty >= y + h || item_count == 0 {
        return None;
    }
    let metrics = scroll_list_metrics(h, item_count, row_h, gap);
    let scroll = scroll_px.clamp(0, metrics.max_scroll);
    let rel_y = ty - y + scroll;
    let idx = (rel_y / metrics.row_step) as usize;
    if idx < item_count && (rel_y % metrics.row_step) <= row_h {
        Some(idx)
    } else {
        None
    }
}

// ── Reusable On-Screen Keyboard Component ───────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardEvent {
    Char(u8),
    Backspace,
    Mode(u8),
    Submit,
}

fn kb_rows(mode: u8) -> [&'static [&'static str]; 3] {
    match mode {
        1 => [
            &["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P"],
            &["A", "S", "D", "F", "G", "H", "J", "K", "L"],
            &["low", "Z", "X", "C", "V", "B", "N", "M", "DEL"],
        ],
        2 => [
            &["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"],
            &["!", "@", "#", "$", "%", "^", "&", "*", "(", ")"],
            &["_", "-", "+", "=", "/", ":", ";", "?", ".", ","],
        ],
        _ => [
            &["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
            &["a", "s", "d", "f", "g", "h", "j", "k", "l"],
            &["CAP", "z", "x", "c", "v", "b", "n", "m", "DEL"],
        ],
    }
}

fn kb_key_gap(top_y: i32, bottom_y: i32) -> i32 {
    if bottom_y - top_y < 100 { 3 } else { 6 }
}

fn kb_key_h(top_y: i32, bottom_y: i32) -> i32 {
    let gap = kb_key_gap(top_y, bottom_y);
    ((bottom_y - top_y - 3 * gap) / 4).clamp(12, 56)
}

fn kb_row_step(top_y: i32, bottom_y: i32) -> i32 {
    kb_key_h(top_y, bottom_y) + kb_key_gap(top_y, bottom_y)
}

fn kb_row_key_rect(
    width: i32,
    top_y: i32,
    bottom_y: i32,
    margin: i32,
    row: usize,
    col: usize,
    count: usize,
) -> (i32, i32, i32, i32) {
    let gap = 4;
    let avail = width - 2 * margin;
    let key_w = (avail - gap * (count as i32 - 1)) / count as i32;
    let total_w = key_w * count as i32 + gap * (count as i32 - 1);
    let x0 = (width - total_w) / 2;
    let y = top_y + row as i32 * kb_row_step(top_y, bottom_y);
    (x0 + col as i32 * (key_w + gap), y, key_w, kb_key_h(top_y, bottom_y))
}

fn kb_bottom_row(
    width: i32,
    top_y: i32,
    bottom_y: i32,
    margin: i32,
    mode: u8,
    submit_label: &'static str,
) -> [(i32, i32, i32, i32, &'static str); 4] {
    let y = top_y + 3 * kb_row_step(top_y, bottom_y);
    let h = kb_key_h(top_y, bottom_y);
    let avail = width - 2 * margin;
    let gap = 6;
    // Scale the fixed-width keys down on narrow (320px) panels so the row never overflows.
    let unit = avail.max(1);
    let w_mode = (unit * 24 / 100).clamp(44, 76);
    let w_submit = (unit * 34 / 100).clamp(60, 112);
    let w_dot = (unit * 15 / 100).clamp(32, 46);
    let x0 = margin;
    let x1 = x0 + w_mode + gap;
    // Right-align the submit key so the row stays flush with the margin.
    let x3 = x0 + avail - w_submit;
    let dot_x = x3 - gap - w_dot;
    let w_mid = (dot_x - gap - x1).max(24);
    let mode_lbl = if mode == 2 { "abc" } else { "123" };
    let mid_lbl = if mode == 2 { "DEL" } else { "SPACE" };
    let dot_lbl = if mode == 1 { "-" } else { "." };
    [
        (x0, y, w_mode, h, mode_lbl),
        (x1, y, w_mid, h, mid_lbl),
        (dot_x, y, w_dot, h, dot_lbl),
        (x3, y, w_submit, h, submit_label),
    ]
}

/// Render a reusable 4-row QWERTY/symbols on-screen keyboard inside `(top_y..bottom_y)`.
#[allow(clippy::too_many_arguments)]
pub fn keyboard(
    canvas: &mut Canvas,
    width: i32,
    top_y: i32,
    bottom_y: i32,
    margin: i32,
    mode: u8,
    submit_label: &'static str,
    press_pos: Option<(i32, i32)>,
) {
    let rows = kb_rows(mode);
    for (r_idx, row) in rows.iter().enumerate() {
        let count = row.len();
        for (c_idx, label) in row.iter().enumerate() {
            let rect = kb_row_key_rect(width, top_y, bottom_y, margin, r_idx, c_idx, count);
            let style = if *label == "DEL" {
                ButtonStyle::Danger
            } else if *label == "CAP" || *label == "low" {
                ButtonStyle::Primary
            } else {
                ButtonStyle::Secondary
            };
            button(canvas, rect, label, style, is_pressed(press_pos, rect, 2));
        }
    }

    for (x, y, w, h, label) in kb_bottom_row(width, top_y, bottom_y, margin, mode, submit_label) {
        let style = if label == submit_label {
            ButtonStyle::Success
        } else if label == "DEL" {
            ButtonStyle::Danger
        } else {
            ButtonStyle::Secondary
        };
        button(canvas, (x, y, w, h), label, style, is_pressed(press_pos, (x, y, w, h), 2));
    }
}

/// Hit-test a tap on the reusable keyboard and return the corresponding [`KeyboardEvent`].
#[allow(clippy::too_many_arguments)]
pub fn keyboard_touch(
    x: i32,
    y: i32,
    width: i32,
    top_y: i32,
    bottom_y: i32,
    margin: i32,
    mode: u8,
    submit_label: &'static str,
) -> Option<KeyboardEvent> {
    let map_label = |label: &str| -> KeyboardEvent {
        match label {
            "CAP" => KeyboardEvent::Mode(1),
            "low" | "abc" => KeyboardEvent::Mode(0),
            "123" => KeyboardEvent::Mode(2),
            "DEL" => KeyboardEvent::Backspace,
            "SPACE" => KeyboardEvent::Char(b' '),
            l if l == submit_label => KeyboardEvent::Submit,
            other => KeyboardEvent::Char(other.as_bytes().first().copied().unwrap_or(b' ')),
        }
    };

    for (r_idx, row) in kb_rows(mode).iter().enumerate() {
        let count = row.len();
        for (c_idx, label) in row.iter().enumerate() {
            let rect = kb_row_key_rect(width, top_y, bottom_y, margin, r_idx, c_idx, count);
            if x >= rect.0 - 2 && x < rect.0 + rect.2 + 2 && y >= rect.1 - 2 && y < rect.1 + rect.3 + 2 {
                return Some(map_label(label));
            }
        }
    }

    for (kx, ky, kw, kh, label) in kb_bottom_row(width, top_y, bottom_y, margin, mode, submit_label) {
        if x >= kx - 2 && x < kx + kw + 2 && y >= ky - 2 && y < ky + kh + 2 {
            return Some(map_label(label));
        }
    }

    None
}
