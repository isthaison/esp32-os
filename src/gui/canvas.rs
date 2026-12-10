//! Immediate-mode drawing primitives on top of an RGB565 frame buffer.
//!
//! The canvas clips every operation to the screen, so screens never have to
//! worry about off-screen geometry. It is deliberately small: the GUI draws a
//! handful of cards and text, not arbitrary vector graphics.

use core::fmt;

use font8x8::{BASIC_FONTS, UnicodeFonts};

use super::theme::Color;

/// Width of a glyph cell, in pixels.
pub const GLYPH_W: i32 = 8;
/// Height of a glyph cell, in pixels.
pub const GLYPH_H: i32 = 8;

/// A drawing surface over one frame buffer.
pub struct Canvas<'a> {
    buf: &'a mut [u16],
    width: i32,
    height: i32,
}

impl<'a> Canvas<'a> {
    pub fn new(buf: &'a mut [u16], width: usize, height: usize) -> Self {
        Self {
            buf,
            width: width as i32,
            height: height as i32,
        }
    }

    #[inline]
    pub fn width(&self) -> i32 {
        self.width
    }

    #[inline]
    pub fn height(&self) -> i32 {
        self.height
    }

    /// Set a single pixel, ignoring out-of-bounds coordinates.
    #[inline]
    pub fn pixel(&mut self, x: i32, y: i32, color: Color) {
        if x >= 0 && y >= 0 && x < self.width && y < self.height {
            self.buf[(y * self.width + x) as usize] = color.0;
        }
    }

    /// Fill the whole surface.
    pub fn fill(&mut self, color: Color) {
        self.buf.fill(color.0);
    }

    /// Fill an axis-aligned rectangle (clipped).
    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.width);
        let y1 = y.saturating_add(h).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let row_len = (x1 - x0) as usize;
        for row in y0..y1 {
            let start = (row * self.width + x0) as usize;
            self.buf[start..start + row_len].fill(color.0);
        }
    }

    /// One-pixel horizontal line.
    pub fn hline(&mut self, x: i32, y: i32, w: i32, color: Color) {
        self.fill_rect(x, y, w, 1, color);
    }

    /// One-pixel vertical line.
    pub fn vline(&mut self, x: i32, y: i32, h: i32, color: Color) {
        self.fill_rect(x, y, 1, h, color);
    }

    /// One-pixel rectangle outline.
    pub fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.hline(x, y, w, color);
        self.hline(x, y + h - 1, w, color);
        self.vline(x, y, h, color);
        self.vline(x + w - 1, y, h, color);
    }

    /// Filled rectangle with rounded corners.
    pub fn round_rect(&mut self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = radius.min(w / 2).min(h / 2).max(0);
        if r == 0 {
            self.fill_rect(x, y, w, h, color);
            return;
        }

        for row in 0..h {
            let dx = corner_inset(row, h, r);
            self.fill_rect(x + dx, y + row, w - 2 * dx, 1, color);
        }
    }

    /// Gap-free one-pixel outline with rounded corners.
    pub fn round_rect_stroke(&mut self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = radius.min(w / 2).min(h / 2).max(0);
        if r == 0 {
            self.stroke_rect(x, y, w, h, color);
            return;
        }

        for row in 0..h {
            let dx = corner_inset(row, h, r);
            if row < r {
                let next_dx = corner_inset(row + 1, h, r);
                let span = (dx - next_dx).max(1);
                self.hline(x + dx - span + 1, y + row, span, color);
                self.hline(x + w - 1 - dx, y + row, span, color);
            } else if row >= h - r {
                let prev_dx = corner_inset(row - 1, h, r);
                let span = (dx - prev_dx).max(1);
                self.hline(x + dx - span + 1, y + row, span, color);
                self.hline(x + w - 1 - dx, y + row, span, color);
            } else {
                self.pixel(x, y + row, color);
                self.pixel(x + w - 1, y + row, color);
            }
        }

        // Top and bottom edges between the corner arcs.
        self.hline(x + r, y, w - 2 * r, color);
        self.hline(x + r, y + h - 1, w - 2 * r, color);
    }

    /// Vertical gradient rectangle.
    pub fn v_gradient(&mut self, x: i32, y: i32, w: i32, h: i32, top: Color, bottom: Color) {
        if h <= 0 {
            return;
        }
        for row in 0..h {
            let t = if h > 1 {
                (row as u32 * 255 / (h as u32 - 1)) as u16
            } else {
                0
            };
            self.fill_rect(x, y + row, w, 1, top.lerp(bottom, t));
        }
    }

    /// A horizontal progress bar with a rounded track and fill.
    pub fn progress(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        percent: u32,
        track: Color,
        fill: Color,
    ) {
        let radius = h / 2;
        self.round_rect(x, y, w, h, radius, track);
        let pct = percent.min(100) as i32;
        if pct > 0 {
            let filled = (w * pct / 100).max(h);
            self.round_rect(x, y, filled, h, radius, fill);
        }
    }

    /// A bar chart of `samples` (each 0..=100) filling the given area.
    pub fn sparkline(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        samples: &[u8],
        color: Color,
        baseline: Color,
    ) {
        if samples.is_empty() || w <= 0 || h <= 0 {
            return;
        }
        self.hline(x, y + h - 1, w, baseline);
        let step = (w / samples.len() as i32).max(1);
        for (i, sample) in samples.iter().enumerate() {
            let sx = x + i as i32 * step;
            if sx >= x + w {
                break;
            }
            let bar = (h as i32 * (*sample as i32).min(100) / 100).max(1);
            self.fill_rect(sx, y + h - bar, (step - 1).max(1), bar, color);
        }
    }

    // ── Text ────────────────────────────────────────────────────────────────

    /// Width in pixels of `text` at the given scale (no character tracking).
    pub fn text_width(text: &str, scale: i32) -> i32 {
        text.chars().count() as i32 * GLYPH_W * scale
    }

    /// Draw text at `(x, y)`; returns the x coordinate just past the text.
    pub fn text(&mut self, x: i32, y: i32, text: &str, scale: i32, color: Color) -> i32 {
        self.text_tracked(x, y, text, scale, color, 0)
    }

    /// Draw text with `tracking` extra pixels between characters (letter
    /// spacing, useful for small uppercase labels).
    pub fn text_tracked(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        scale: i32,
        color: Color,
        tracking: i32,
    ) -> i32 {
        let mut cx = x;
        for ch in text.chars() {
            self.glyph(cx, y, ch, scale, color);
            cx += (GLYPH_W + tracking) * scale;
        }
        cx
    }

    /// Draw text right-aligned to `right`.
    pub fn text_right(&mut self, right: i32, y: i32, text: &str, scale: i32, color: Color) -> i32 {
        self.text(right - Self::text_width(text, scale), y, text, scale, color)
    }

    /// Draw text horizontally centred around `center`.
    pub fn text_center(
        &mut self,
        center: i32,
        y: i32,
        text: &str,
        scale: i32,
        color: Color,
    ) -> i32 {
        self.text(
            center - Self::text_width(text, scale) / 2,
            y,
            text,
            scale,
            color,
        )
    }

    /// Blit one glyph, scaling each font pixel into a `scale`x`scale` square.
    fn glyph(&mut self, x: i32, y: i32, ch: char, scale: i32, color: Color) {
        let bitmap = BASIC_FONTS.get(ch).unwrap_or_else(|| {
            BASIC_FONTS
                .get('?')
                .unwrap_or([0xFF, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0xFF])
        });

        for (row, bits) in bitmap.iter().enumerate() {
            for col in 0..GLYPH_W {
                if bits & (1u8 << col) != 0 {
                    self.fill_rect(x + col * scale, y + row as i32 * scale, scale, scale, color);
                }
            }
        }
    }
}

/// Integer square root for small values (used by the rounded-corner maths).
fn isqrt(value: i64) -> i64 {
    if value <= 0 {
        return 0;
    }
    let mut root = 0i64;
    while (root + 1) * (root + 1) <= value {
        root += 1;
    }
    root
}

/// A fixed-capacity string buffer, so screens can format numbers without
/// touching the kernel heap every frame.
pub struct FmtBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> FmtBuf<N> {
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    pub fn reset(&mut self) {
        self.len = 0;
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> Default for FmtBuf<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> fmt::Write for FmtBuf<N> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let bytes = text.as_bytes();
        let room = N.saturating_sub(self.len);
        let take = bytes.len().min(room);
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        Ok(())
    }
}

/// Shorten `text` to at most `max_chars` characters, appending an ellipsis
/// (plain `~`, since the bitmap font has no Unicode glyphs).
pub fn truncate(text: &str, max_chars: usize) -> &str {
    match text.char_indices().nth(max_chars) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}

fn corner_inset(row: i32, h: i32, r: i32) -> i32 {
    let dy = if row < r {
        r - row
    } else if row >= h - r {
        row - (h - r) + 1
    } else {
        0
    };
    if dy > 0 {
        r - isqrt((r * r - dy * dy) as i64) as i32
    } else {
        0
    }
}
