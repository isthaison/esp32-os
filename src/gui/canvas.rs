//! Immediate-mode drawing primitives on top of an RGB565 frame buffer.
//!
//! The canvas clips every operation to the screen, so screens never have to
//! worry about off-screen geometry. It is deliberately small: the GUI draws a
//! handful of cards and text, not arbitrary vector graphics.

use core::fmt;

use font8x8::{BASIC_FONTS, UnicodeFonts};

use super::theme::{self, Color, ThemeMode};

/// Width of a glyph cell, in pixels.
pub const GLYPH_W: i32 = 8;
/// Height of a glyph cell, in pixels.
#[allow(dead_code)]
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

    /// Filled rectangle with sub-pixel anti-aliased rounded corners.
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
            let (dx, edge_a) = corner_aa(row, h, r);
            if edge_a == 255 {
                self.fill_rect(x + dx, y + row, w - 2 * dx, 1, color);
            } else {
                let inner_w = w - 2 * (dx + 1);
                if inner_w > 0 {
                    self.fill_rect(x + dx + 1, y + row, inner_w, 1, color);
                }
                if edge_a > 0 {
                    self.pixel_alpha(x + dx, y + row, color, edge_a);
                    if w - 1 - dx > dx {
                        self.pixel_alpha(x + w - 1 - dx, y + row, color, edge_a);
                    }
                }
            }
        }
    }

    /// Blend a single pixel with `alpha` (`0..=255`).
    #[inline(always)]
    pub fn pixel_alpha(&mut self, x: i32, y: i32, color: Color, alpha: u8) {
        if x >= 0 && y >= 0 && x < self.width && y < self.height && alpha > 0 {
            let idx = (y * self.width + x) as usize;
            if alpha == 255 {
                self.buf[idx] = color.0;
            } else {
                self.buf[idx] = Self::blend565(self.buf[idx], color.0, alpha);
            }
        }
    }

    /// Fast SWAR RGB565 alpha-blend of `fg` over `bg` (`alpha` in `0..=255`).
    /// Blends R, G, and B simultaneously in 32-bit packed form (0x07E0_F81F).
    #[inline(always)]
    fn blend565(bg: u16, fg: u16, alpha: u8) -> u16 {
        let a = (alpha as u32 + 4) >> 3; // 0..=32 (5-bit weight)
        let bg32 = (bg as u32 | ((bg as u32) << 16)) & 0x07E0_F81F;
        let fg32 = (fg as u32 | ((fg as u32) << 16)) & 0x07E0_F81F;
        let res = (((fg32.wrapping_sub(bg32)).wrapping_mul(a) >> 5).wrapping_add(bg32)) & 0x07E0_F81F;
        (res | (res >> 16)) as u16
    }

    /// Interpolate between two RGB565 colors (`t` in `0..=255`).
    #[inline(always)]
    pub fn lerp_color(c0: Color, c1: Color, t: u8) -> Color {
        Color(Self::blend565(c0.0, c1.0, t))
    }

    /// Alpha-blended axis-aligned rectangle (for modern iOS scrims & frosted glass).
    pub fn fill_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color, alpha: u8) {
        if w <= 0 || h <= 0 || alpha == 0 {
            return;
        }
        if alpha == 255 {
            self.fill_rect(x, y, w, h, color);
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.width);
        let y1 = y.saturating_add(h).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let fg = color.0;
        // Fast 1-instruction 50% black scrim path (12x faster for full-screen Control Center backdrop)
        if fg == 0 && (112..=168).contains(&alpha) {
            for row in y0..y1 {
                let start = (row * self.width + x0) as usize;
                let end = (row * self.width + x1) as usize;
                for px in &mut self.buf[start..end] {
                    *px = (*px >> 1) & 0x7BEF;
                }
            }
            return;
        }
        // Hoist constant fg SWAR unpacking and 5-bit alpha weight outside the pixel loop.
        let a = (alpha as u32 + 4) >> 3;
        let inv = 32 - a;
        let fg_a = (((fg as u32 | ((fg as u32) << 16)) & 0x07E0_F81F) * a) & 0xFFFF_FFFF;
        let width = self.width as usize;
        for row in y0..y1 {
            let start = (row as usize) * width + (x0 as usize);
            let end = (row as usize) * width + (x1 as usize);
            for px in &mut self.buf[start..end] {
                let bg = *px as u32;
                let bg32 = (bg | (bg << 16)) & 0x07E0_F81F;
                let res = ((bg32 * inv + fg_a) >> 5) & 0x07E0_F81F;
                *px = (res | (res >> 16)) as u16;
            }
        }
    }

    /// Alpha-blended rounded rectangle with sub-pixel anti-aliased corners.
    pub fn round_rect_alpha(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        color: Color,
        alpha: u8,
    ) {
        if w <= 0 || h <= 0 || alpha == 0 {
            return;
        }
        let r = radius.min(w / 2).min(h / 2).max(0);
        for row in 0..h {
            if r > 0 {
                let (dx, edge_a) = corner_aa(row, h, r);
                if edge_a == 255 {
                    self.fill_rect_alpha(x + dx, y + row, w - 2 * dx, 1, color, alpha);
                } else {
                    let inner_w = w - 2 * (dx + 1);
                    if inner_w > 0 {
                        self.fill_rect_alpha(x + dx + 1, y + row, inner_w, 1, color, alpha);
                    }
                    let aa = ((edge_a as u32 * alpha as u32) >> 8) as u8;
                    if aa > 0 {
                        self.pixel_alpha(x + dx, y + row, color, aa);
                        if w - 1 - dx > dx {
                            self.pixel_alpha(x + w - 1 - dx, y + row, color, aa);
                        }
                    }
                }
            } else {
                self.fill_rect_alpha(x, y + row, w, 1, color, alpha);
            }
        }
    }

    /// WWDC 2025 Apple Liquid Glass floating surface:
    /// two-layer soft elevation shadow + uniform smoked translucent body +
    /// 45-degree diagonal specular lensing rim (bright top-left & bottom-right,
    /// zero Web 2.0 glossy bar).
    pub fn liquid_glass(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        tint: Color,
        alpha: u8,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = radius.min(w / 2).min(h / 2).max(0);
        // 1. Soft feathered bottom drop-shadow strips only (avoids 2x full-rect PSRAM overdraw!)
        let sh_x = x + (r / 2).max(2);
        let sh_w = (w - r.max(4)).max(0);
        if sh_w > 0 {
            self.fill_rect_alpha(sh_x, y + h, sh_w, 3, Color(0x0000), 54);
            self.fill_rect_alpha(sh_x + 2, y + h + 3, (sh_w - 4).max(0), 3, Color(0x0000), 24);
        }
        // 2. Uniform smoked translucent glass body (no plastic top-half sheen)
        self.round_rect_alpha(x, y, w, h, r, tint, alpha);
        // 3. Subtle 45-degree specular rim (cool-slate in Dark mode, pearl in Light mode;
        //    never harsh pure-white chalky borders).
        let is_light = theme::mode() == ThemeMode::Light;
        let rim_hi = if is_light {
            theme::rgb(255, 255, 255)
        } else {
            theme::rgb(176, 194, 224)
        };
        let rim_lo = if is_light {
            theme::rgb(174, 184, 200)
        } else {
            theme::rgb(148, 166, 196)
        };
        for row in 0..h {
            let (dx, edge_a) = if r > 0 { corner_aa(row, h, r) } else { (0, 255) };
            if row == 0 || row == h - 1 {
                let inner_x = x + dx + 1;
                let inner_w = w - 2 * (dx + 1);
                let rim_c = if row == 0 { rim_hi } else { rim_lo };
                if inner_w > 0 {
                    let segs: [u8; 4] = if row == 0 {
                        [62, 40, 24, 14]
                    } else {
                        [12, 20, 32, 46]
                    };
                    let seg_w = (inner_w / 4).max(1);
                    for (si, &sa) in segs.iter().enumerate() {
                        let sx = inner_x + si as i32 * seg_w;
                        let sw = if si == 3 {
                            (inner_x + inner_w) - sx
                        } else {
                            seg_w
                        };
                        if sw > 0 {
                            self.fill_rect_alpha(sx, y + row, sw, 1, rim_c, sa);
                        }
                    }
                }
                let left_a = if row == 0 { 62u32 } else { 12u32 };
                let right_a = if row == 0 { 14u32 } else { 46u32 };
                let laa = ((edge_a as u32 * left_a) >> 8) as u8;
                let raa = ((edge_a as u32 * right_a) >> 8) as u8;
                if laa > 0 {
                    self.pixel_alpha(x + dx, y + row, rim_c, laa);
                }
                if raa > 0 && w - 1 - dx > dx {
                    self.pixel_alpha(x + w - 1 - dx, y + row, rim_c, raa);
                }
            } else {
                let left_rim: u32 = if row < r {
                    48
                } else if row < h / 2 {
                    24
                } else {
                    10
                };
                let right_rim: u32 = if row >= h - r {
                    40
                } else if row >= h / 2 {
                    20
                } else {
                    10
                };
                let laa = ((edge_a as u32 * left_rim) >> 8) as u8;
                let raa = ((edge_a as u32 * right_rim) >> 8) as u8;
                if laa > 0 {
                    self.pixel_alpha(x + dx, y + row, rim_hi, laa);
                }
                if raa > 0 && w - 1 - dx > dx {
                    self.pixel_alpha(x + w - 1 - dx, y + row, rim_lo, raa);
                }
            }
        }
    }

    /// Quiet smoked-glass content surface (Content Layer rows/cards under floating Liquid Glass).
    pub fn smoked_card(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        tint: Color,
        alpha: u8,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = radius.min(w / 2).min(h / 2).max(0);
        // Subtle bottom contact shadow strip only (avoids full-rect PSRAM overdraw)
        let sh_x = x + (r / 2).max(2);
        let sh_w = (w - r.max(4)).max(0);
        if sh_w > 0 {
            self.fill_rect_alpha(sh_x, y + h, sh_w, 2, Color(0x0000), 22);
        }
        self.round_rect_alpha(x, y, w, h, r, tint, alpha);
        // Whisper-quiet top-only hairline (cool slate in Dark mode, soft gray in Light mode)
        // so cards blend smoothly without a chalky white outline.
        let rim = if theme::mode() == ThemeMode::Light {
            theme::rgb(184, 192, 206)
        } else {
            theme::rgb(132, 146, 172)
        };
        let top_rows = r.max(1).min(h);
        for row in 0..top_rows {
            let (dx, edge_a) = if r > 0 { corner_aa(row, h, r) } else { (0, 255) };
            let rim_a: u32 = if row == 0 {
                26
            } else {
                // Fade out smoothly around the upper corner arc
                ((18 * (top_rows - row)) / top_rows).max(0) as u32
            };
            if rim_a == 0 {
                continue;
            }
            if row == 0 {
                let inner_w = w - 2 * (dx + 1);
                if inner_w > 0 {
                    self.fill_rect_alpha(x + dx + 1, y, inner_w, 1, rim, rim_a as u8);
                }
            }
            let aa = ((edge_a as u32 * rim_a) >> 8) as u8;
            if aa > 0 {
                self.pixel_alpha(x + dx, y + row, rim, aa);
                if w - 1 - dx > dx {
                    self.pixel_alpha(x + w - 1 - dx, y + row, rim, aa);
                }
            }
        }
    }

    /// Vertical gradient rounded rectangle with sub-pixel anti-aliased corners.
    pub fn round_rect_gradient(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        top_col: Color,
        bot_col: Color,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = radius.min(w / 2).min(h / 2).max(0);
        let denom = (h - 1).max(1);
        for row in 0..h {
            let t = ((row * 255) / denom) as u8;
            let col = Self::lerp_color(top_col, bot_col, t);
            if r > 0 {
                let (dx, edge_a) = corner_aa(row, h, r);
                if edge_a == 255 {
                    self.fill_rect(x + dx, y + row, w - 2 * dx, 1, col);
                } else {
                    let inner_w = w - 2 * (dx + 1);
                    if inner_w > 0 {
                        self.fill_rect(x + dx + 1, y + row, inner_w, 1, col);
                    }
                    if edge_a > 0 {
                        self.pixel_alpha(x + dx, y + row, col, edge_a);
                        if w - 1 - dx > dx {
                            self.pixel_alpha(x + w - 1 - dx, y + row, col, edge_a);
                        }
                    }
                }
            } else {
                self.fill_rect(x, y + row, w, 1, col);
            }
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

    /// Anti-aliased filled circle using Q4 fixed-point coordinates (`16 = 1 px`).
    pub fn aa_circle(&mut self, cx_q4: i32, cy_q4: i32, r_q4: i32, color: Color) {
        if r_q4 <= 0 {
            return;
        }
        let x0 = ((cx_q4 - r_q4 - 16) >> 4).max(0);
        let y0 = ((cy_q4 - r_q4 - 16) >> 4).max(0);
        let x1 = ((cx_q4 + r_q4 + 31) >> 4).min(self.width);
        let y1 = ((cy_q4 + r_q4 + 31) >> 4).min(self.height);
        for py in y0..y1 {
            let dy = py * 16 + 8 - cy_q4;
            let dy2 = (dy * dy) as u32;
            for px in x0..x1 {
                let dx = px * 16 + 8 - cx_q4;
                let d = isqrt32((dx * dx) as u32 + dy2) as i32;
                let sd = d - r_q4;
                if sd <= -8 {
                    self.pixel(px, py, color);
                } else if sd < 8 {
                    let a = (((8 - sd) * 255) >> 4) as u8;
                    self.pixel_alpha(px, py, color, a);
                }
            }
        }
    }

    /// Anti-aliased hollow ring using Q4 fixed-point coordinates (`16 = 1 px`).
    pub fn aa_ring(&mut self, cx_q4: i32, cy_q4: i32, r_out_q4: i32, r_in_q4: i32, color: Color) {
        if r_out_q4 <= r_in_q4 || r_out_q4 <= 0 {
            return;
        }
        let x0 = ((cx_q4 - r_out_q4 - 16) >> 4).max(0);
        let y0 = ((cy_q4 - r_out_q4 - 16) >> 4).max(0);
        let x1 = ((cx_q4 + r_out_q4 + 31) >> 4).min(self.width);
        let y1 = ((cy_q4 + r_out_q4 + 31) >> 4).min(self.height);
        for py in y0..y1 {
            let dy = py * 16 + 8 - cy_q4;
            let dy2 = (dy * dy) as u32;
            for px in x0..x1 {
                let dx = px * 16 + 8 - cx_q4;
                let d = isqrt32((dx * dx) as u32 + dy2) as i32;
                let sd = (d - r_out_q4).max(r_in_q4 - d);
                if sd <= -8 {
                    self.pixel(px, py, color);
                } else if sd < 8 {
                    let a = (((8 - sd) * 255) >> 4) as u8;
                    self.pixel_alpha(px, py, color, a);
                }
            }
        }
    }

    /// Anti-aliased 90-degree top arc with rounded end-caps (Q4 fixed-point, `16 = 1 px`).
    /// Ideal for crisp SF-Symbols-style Wi-Fi signal waves.
    pub fn aa_arc_top(&mut self, cx_q4: i32, cy_q4: i32, r_mid_q4: i32, half_w_q4: i32, color: Color) {
        if r_mid_q4 <= 0 || half_w_q4 <= 0 {
            return;
        }
        let r_out = r_mid_q4 + half_w_q4;
        // Endpoints at +/-45 degrees around straight up: cos(45°) ≈ 181/256
        let cap_xy = (r_mid_q4 * 181) >> 8;
        let x0 = ((cx_q4 - cap_xy - half_w_q4 - 16) >> 4).max(0);
        let y0 = ((cy_q4 - r_out - 16) >> 4).max(0);
        let x1 = ((cx_q4 + cap_xy + half_w_q4 + 31) >> 4).min(self.width);
        let y1 = ((cy_q4 - cap_xy + half_w_q4 + 31) >> 4).min(self.height);
        for py in y0..y1 {
            let dy = py * 16 + 8 - cy_q4;
            for px in x0..x1 {
                let dx = px * 16 + 8 - cx_q4;
                let adx = dx.abs();
                let dist = if dy < 0 && adx <= -dy {
                    let d = isqrt32((dx * dx + dy * dy) as u32) as i32;
                    (d - r_mid_q4).abs()
                } else {
                    let ex = adx - cap_xy;
                    let ey = dy + cap_xy;
                    isqrt32((ex * ex + ey * ey) as u32) as i32
                };
                let sd = dist - half_w_q4;
                if sd <= -8 {
                    self.pixel(px, py, color);
                } else if sd < 8 {
                    let a = (((8 - sd) * 255) >> 4) as u8;
                    self.pixel_alpha(px, py, color, a);
                }
            }
        }
    }

    /// Anti-aliased capsule-capped line segment in Q4 fixed-point (`16 = 1 px`).
    /// Uses pure 32-bit integer arithmetic for speed and RV32/Xtensa portability.
    pub fn aa_line_thick(
        &mut self,
        x0_q4: i32,
        y0_q4: i32,
        x1_q4: i32,
        y1_q4: i32,
        half_w_q4: i32,
        color: Color,
    ) {
        if half_w_q4 <= 0 {
            return;
        }
        let pad = half_w_q4 + 24;
        let bx0 = ((x0_q4.min(x1_q4) - pad) >> 4).max(0);
        let by0 = ((y0_q4.min(y1_q4) - pad) >> 4).max(0);
        let bx1 = ((x0_q4.max(x1_q4) + pad + 15) >> 4).min(self.width);
        let by1 = ((y0_q4.max(y1_q4) + pad + 15) >> 4).min(self.height);
        let vx = x1_q4 - x0_q4;
        let vy = y1_q4 - y0_q4;
        // Scale down projection vectors if the segment exceeds ~64 px so dot*256 stays in i32.
        let shift: u32 = if vx.abs().max(vy.abs()) > 1024 { 2 } else { 0 };
        let svx = vx >> shift;
        let svy = vy >> shift;
        let len2 = svx * svx + svy * svy;
        for py in by0..by1 {
            let wy = py * 16 + 8 - y0_q4;
            let swy = wy >> shift;
            for px in bx0..bx1 {
                let wx = px * 16 + 8 - x0_q4;
                let (qx, qy) = if len2 == 0 {
                    (wx, wy)
                } else {
                    let swx = wx >> shift;
                    let dot = swx * svx + swy * svy;
                    let t_q8 = if dot <= 0 {
                        0
                    } else if dot >= len2 {
                        256
                    } else {
                        ((dot as u32) << 8) as i32 / len2
                    };
                    (wx - ((vx * t_q8) >> 8), wy - ((vy * t_q8) >> 8))
                };
                let d = isqrt32((qx * qx + qy * qy) as u32) as i32;
                let sd = d - half_w_q4;
                if sd <= -8 {
                    self.pixel(px, py, color);
                } else if sd < 8 {
                    let a = (((8 - sd) * 255) >> 4) as u8;
                    self.pixel_alpha(px, py, color, a);
                }
            }
        }
    }

    /// Anti-aliased filled triangle in Q4 fixed-point (`16 = 1 px`).
    /// Uses pure 32-bit integer arithmetic.
    #[allow(clippy::too_many_arguments)]
    pub fn aa_triangle(
        &mut self,
        x0_q4: i32,
        y0_q4: i32,
        x1_q4: i32,
        y1_q4: i32,
        x2_q4: i32,
        y2_q4: i32,
        color: Color,
    ) {
        let bx0 = ((x0_q4.min(x1_q4).min(x2_q4) - 16) >> 4).max(0);
        let by0 = ((y0_q4.min(y1_q4).min(y2_q4) - 16) >> 4).max(0);
        let bx1 = ((x0_q4.max(x1_q4).max(x2_q4) + 31) >> 4).min(self.width);
        let by1 = ((y0_q4.max(y1_q4).max(y2_q4) + 31) >> 4).min(self.height);
        let area = (x1_q4 - x0_q4) * (y2_q4 - y0_q4) - (y1_q4 - y0_q4) * (x2_q4 - x0_q4);
        if area == 0 {
            return;
        }
        let sign: i32 = if area > 0 { 1 } else { -1 };
        let edges = [
            (x0_q4, y0_q4, x1_q4 - x0_q4, y1_q4 - y0_q4),
            (x1_q4, y1_q4, x2_q4 - x1_q4, y2_q4 - y1_q4),
            (x2_q4, y2_q4, x0_q4 - x2_q4, y0_q4 - y2_q4),
        ];
        let lens = [
            (isqrt32((edges[0].2 * edges[0].2 + edges[0].3 * edges[0].3) as u32) as i32).max(1),
            (isqrt32((edges[1].2 * edges[1].2 + edges[1].3 * edges[1].3) as u32) as i32).max(1),
            (isqrt32((edges[2].2 * edges[2].2 + edges[2].3 * edges[2].3) as u32) as i32).max(1),
        ];
        for py in by0..by1 {
            let qy = py * 16 + 8;
            for px in bx0..bx1 {
                let qx = px * 16 + 8;
                let mut max_sd = i32::MIN;
                for i in 0..3 {
                    let (ex, ey, dx, dy) = edges[i];
                    let cross = sign * ((qx - ex) * dy - (qy - ey) * dx);
                    let sd = cross / lens[i];
                    if sd > max_sd {
                        max_sd = sd;
                    }
                }
                if max_sd <= -8 {
                    self.pixel(px, py, color);
                } else if max_sd < 8 {
                    let a = (((8 - max_sd) * 255) >> 4) as u8;
                    self.pixel_alpha(px, py, color, a);
                }
            }
        }
    }

    /// Vertical gradient rectangle.
    #[allow(dead_code)]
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
    #[allow(dead_code)]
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

    /// Blit a clipped RGB565 image buffer (used for Google Maps raster tiles).
    pub fn blit_rgb565(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: &[u16],
        clip: (i32, i32, i32, i32),
    ) {
        let (cx, cy, cw, ch) = clip;
        let x0 = x.max(cx).max(0);
        let y0 = y.max(cy).max(0);
        let x1 = (x + w).min(cx + cw).min(self.width);
        let y1 = (y + h).min(cy + ch).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let span = (x1 - x0) as usize;
        for py in y0..y1 {
            let sy = (py - y) as usize;
            let sx = (x0 - x) as usize;
            let src_off = sy * w as usize + sx;
            let dst_off = py as usize * self.width as usize + x0 as usize;
            if src_off + span <= src.len() && dst_off + span <= self.buf.len() {
                self.buf[dst_off..dst_off + span].copy_from_slice(&src[src_off..src_off + span]);
            }
        }
    }

    // ── Text ────────────────────────────────────────────────────────────────

    /// Look up an 8x8 bitmap for common UI Unicode symbols (`·`, `•`, `°`, `—`, `→`, `×`, `÷`) or ASCII.
    fn lookup_bitmap(base: char) -> [u8; 8] {
        match base {
            '·' => [0x00, 0x00, 0x00, 0x18, 0x18, 0x00, 0x00, 0x00],
            '•' => [0x00, 0x00, 0x18, 0x3C, 0x3C, 0x18, 0x00, 0x00],
            '°' => [0x18, 0x24, 0x24, 0x18, 0x00, 0x00, 0x00, 0x00],
            '—' | '–' => [0x00, 0x00, 0x00, 0x7E, 0x00, 0x00, 0x00, 0x00],
            '→' => [0x00, 0x10, 0x20, 0x7E, 0x20, 0x10, 0x00, 0x00],
            '←' => [0x00, 0x08, 0x04, 0x7E, 0x04, 0x08, 0x00, 0x00],
            '±' => [0x00, 0x18, 0x7E, 0x18, 0x00, 0x7E, 0x00, 0x00],
            '×' => [0x00, 0x42, 0x24, 0x18, 0x24, 0x42, 0x00, 0x00],
            '÷' => [0x00, 0x18, 0x00, 0x7E, 0x00, 0x18, 0x00, 0x00],
            '…' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x55, 0x00],
            _ => BASIC_FONTS.get(base).unwrap_or_else(|| {
                BASIC_FONTS
                    .get('?')
                    .unwrap_or([0xFF, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0xFF])
            }),
        }
    }

    /// Compute tight proportional `(left_trim, advance_w)` for an 8x8 glyph.
    fn proportional_metrics(ch: char) -> (i32, i32) {
        if ch == ' ' {
            return (0, 4);
        }
        if super::cjk_font::lookup_cjk(ch).is_some() {
            return (0, 12);
        }
        let (base, _, _) = decompose_vi(ch);
        let bitmap = Self::lookup_bitmap(base);
        let mut min_c = 8i32;
        let mut max_c = -1i32;
        for &bits in &bitmap {
            if bits == 0 {
                continue;
            }
            for col in 0..8i32 {
                if bits & (1u8 << col) != 0 {
                    if col < min_c {
                        min_c = col;
                    }
                    if col > max_c {
                        max_c = col;
                    }
                }
            }
        }
        if max_c < min_c {
            (0, 4)
        } else {
            (min_c, (max_c - min_c + 2).clamp(3, 8))
        }
    }

    /// Width in pixels of a single character at the given scale.
    pub fn text_width_char(ch: char, scale: i32) -> i32 {
        let s = scale.max(1);
        if s == 1 {
            if let Some(g) = super::font_prompt::lookup(super::font_prompt::SMALL_GLYPHS, ch) {
                return g.adv as i32;
            }
        } else if s == 2 {
            if let Some(g) = super::font_prompt::lookup(super::font_prompt::LARGE_GLYPHS, ch) {
                return g.adv as i32;
            }
        } else if let Some(g) = super::font_prompt::lookup(super::font_prompt::SMALL_GLYPHS, ch) {
            return (g.adv as i32) * s;
        }
        Self::proportional_metrics(ch).1 * s
    }

    /// Width in pixels of `text` at the given scale (Prompt geometric proportional spacing).
    pub fn text_width(text: &str, scale: i32) -> i32 {
        text.chars().map(|ch| Self::text_width_char(ch, scale)).sum()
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
        let s = scale.max(1);
        let mut cx = x;
        for ch in text.chars() {
            let adv_px = self.draw_glyph_px(cx, y, ch, s, color);
            cx += adv_px + tracking * s;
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

    /// Blit one 4-bit anti-aliased Prompt glyph (with CJK/8x8 fallback) and return pixel advance.
    fn draw_glyph_px(&mut self, x: i32, y: i32, ch: char, scale: i32, color: Color) -> i32 {
        let prompt_hit = if scale == 1 {
            super::font_prompt::lookup(super::font_prompt::SMALL_GLYPHS, ch)
                .map(|g| (g, super::font_prompt::SMALL_DATA, 1i32))
        } else if scale == 2 {
            super::font_prompt::lookup(super::font_prompt::LARGE_GLYPHS, ch)
                .map(|g| (g, super::font_prompt::LARGE_DATA, 1i32))
        } else {
            super::font_prompt::lookup(super::font_prompt::SMALL_GLYPHS, ch)
                .map(|g| (g, super::font_prompt::SMALL_DATA, scale))
        };

        if let Some((g, data, mult)) = prompt_hit {
            let gw = g.w as usize;
            let gh = g.h as usize;
            if gw > 0 && gh > 0 {
                let gx0 = x + (g.x_off as i32) * mult;
                let gy0 = y + (g.y_off as i32) * mult;
                let base = g.offset as usize;
                let mut pidx = 0usize;
                for row in 0..gh {
                    let py = gy0 + (row as i32) * mult;
                    if mult == 1 && (py < 0 || py >= self.height) {
                        pidx += gw;
                        continue;
                    }
                    for col in 0..gw {
                        let byte = data[base + (pidx >> 1)];
                        let nib = if (pidx & 1) == 0 { byte >> 4 } else { byte & 0x0F };
                        pidx += 1;
                        if nib == 0 {
                            continue;
                        }
                        let px = gx0 + (col as i32) * mult;
                        if mult == 1 {
                            if px < 0 || px >= self.width {
                                continue;
                            }
                            let idx = (py * self.width + px) as usize;
                            if nib == 15 {
                                self.buf[idx] = color.0;
                            } else {
                                let alpha = nib * 17; // 0..255
                                self.buf[idx] = Self::lerp_color(Color(self.buf[idx]), color, alpha).0;
                            }
                        } else if nib == 15 {
                            self.fill_rect(px, py, mult, mult, color);
                        } else {
                            self.fill_rect_alpha(px, py, mult, mult, color, nib * 17);
                        }
                    }
                }
            }
            return (g.adv as i32) * mult;
        }

        self.glyph(x, y, ch, scale, color) * scale
    }

    /// Fallback 8x8 / 12x12 CJK glyph renderer (returns unscaled width).
    fn glyph(&mut self, x: i32, y: i32, ch: char, scale: i32, color: Color) -> i32 {
        if let Some(cjk) = super::cjk_font::lookup_cjk(ch) {
            let cy = y - 2 * scale;
            for (row, &bits) in cjk.iter().enumerate() {
                for col in 0..12 {
                    if bits & (1u16 << col) != 0 {
                        self.fill_rect(x + col * scale, cy + row as i32 * scale, scale, scale, color);
                    }
                }
            }
            return 12;
        }

        let (base, shape, tone) = decompose_vi(ch);
        if ch == ' ' {
            return 4;
        }
        let bitmap = Self::lookup_bitmap(base);
        let (trim, adv) = Self::proportional_metrics(ch);

        if scale == 2 {
            // Smooth EPX / anti-aliased 2x upscaling (rounds jagged diagonals!)
            let bit = |r: i32, c: i32| -> bool {
                if !(0..8).contains(&r) || !(0..8).contains(&c) {
                    return false;
                }
                bitmap[r as usize] & (1u8 << c) != 0
            };
            for row in 0..8i32 {
                for col in trim..8i32 {
                    let px = x + (col - trim) * 2;
                    let py = y + row * 2;
                    if bit(row, col) {
                        self.fill_rect(px, py, 2, 2, color);
                    } else {
                        let u = bit(row - 1, col);
                        let d = bit(row + 1, col);
                        let l = bit(row, col - 1);
                        let r_on = bit(row, col + 1);
                        if u && l {
                            self.fill_rect_alpha(px, py, 1, 1, color, 165);
                        }
                        if u && r_on {
                            self.fill_rect_alpha(px + 1, py, 1, 1, color, 165);
                        }
                        if d && l {
                            self.fill_rect_alpha(px, py + 1, 1, 1, color, 165);
                        }
                        if d && r_on {
                            self.fill_rect_alpha(px + 1, py + 1, 1, 1, color, 165);
                        }
                    }
                }
            }
        } else {
            for (row, bits) in bitmap.iter().enumerate() {
                for col in trim..GLYPH_W {
                    if bits & (1u8 << col) != 0 {
                        self.fill_rect(x + (col - trim) * scale, y + row as i32 * scale, scale, scale, color);
                    }
                }
            }
        }

        // Vietnamese diacritic shapes: 1=stroke(đ/Đ), 2=circumflex(^), 3=breve(ă), 4=horn(ơ/ư)
        let dx = x - trim * scale;
        match shape {
            1 => {
                let by = if base == 'D' { y + 3 * scale } else { y + 2 * scale };
                self.fill_rect(dx + scale, by, 4 * scale, scale, color);
            }
            2 => {
                self.fill_rect(dx + 3 * scale, y - 2 * scale, 2 * scale, scale, color);
                self.fill_rect(dx + 2 * scale, y - scale, scale, scale, color);
                self.fill_rect(dx + 5 * scale, y - scale, scale, scale, color);
            }
            3 => {
                self.fill_rect(dx + 2 * scale, y - 2 * scale, scale, scale, color);
                self.fill_rect(dx + 5 * scale, y - 2 * scale, scale, scale, color);
                self.fill_rect(dx + 3 * scale, y - scale, 2 * scale, scale, color);
            }
            4 => {
                self.fill_rect(dx + 6 * scale, y, scale, 2 * scale, color);
                self.fill_rect(dx + 7 * scale, y - scale, scale, scale, color);
            }
            _ => {}
        }

        // Vietnamese tones: 1=acute(´), 2=grave(`), 3=hook(̉), 4=tilde(~), 5=dot(.)
        let ty = if shape >= 2 { y - 4 * scale } else { y - 2 * scale };
        match tone {
            1 => {
                self.fill_rect(dx + 5 * scale, ty, scale, scale, color);
                self.fill_rect(dx + 4 * scale, ty + scale, scale, scale, color);
            }
            2 => {
                self.fill_rect(dx + 2 * scale, ty, scale, scale, color);
                self.fill_rect(dx + 3 * scale, ty + scale, scale, scale, color);
            }
            3 => {
                self.fill_rect(dx + 3 * scale, ty, 2 * scale, scale, color);
                self.fill_rect(dx + 4 * scale, ty + scale, scale, scale, color);
            }
            4 => {
                self.fill_rect(dx + 2 * scale, ty + scale, 2 * scale, scale, color);
                self.fill_rect(dx + 4 * scale, ty, 2 * scale, scale, color);
            }
            5 => {
                self.fill_rect(dx + 3 * scale, y + 8 * scale, 2 * scale, scale, color);
            }
            _ => {}
        }

        adv
    }
}

/// Decompose a Vietnamese Unicode character into `(base_ascii, shape, tone)`.
fn decompose_vi(ch: char) -> (char, u8, u8) {
    match ch {
        'Đ' => ('D', 1, 0), 'đ' => ('d', 1, 0),
        'Á' => ('A', 0, 1), 'À' => ('A', 0, 2), 'Ả' => ('A', 0, 3), 'Ã' => ('A', 0, 4), 'Ạ' => ('A', 0, 5),
        'á' => ('a', 0, 1), 'à' => ('a', 0, 2), 'ả' => ('a', 0, 3), 'ã' => ('a', 0, 4), 'ạ' => ('a', 0, 5),
        'Ă' => ('A', 3, 0), 'Ắ' => ('A', 3, 1), 'Ằ' => ('A', 3, 2), 'Ẳ' => ('A', 3, 3), 'Ẵ' => ('A', 3, 4), 'Ặ' => ('A', 3, 5),
        'ă' => ('a', 3, 0), 'ắ' => ('a', 3, 1), 'ằ' => ('a', 3, 2), 'ẳ' => ('a', 3, 3), 'ẵ' => ('a', 3, 4), 'ặ' => ('a', 3, 5),
        'Â' => ('A', 2, 0), 'Ấ' => ('A', 2, 1), 'Ầ' => ('A', 2, 2), 'Ẩ' => ('A', 2, 3), 'Ẫ' => ('A', 2, 4), 'Ậ' => ('A', 2, 5),
        'â' => ('a', 2, 0), 'ấ' => ('a', 2, 1), 'ầ' => ('a', 2, 2), 'ẩ' => ('a', 2, 3), 'ẫ' => ('a', 2, 4), 'ậ' => ('a', 2, 5),
        'É' => ('E', 0, 1), 'È' => ('E', 0, 2), 'Ẻ' => ('E', 0, 3), 'Ẽ' => ('E', 0, 4), 'Ẹ' => ('E', 0, 5),
        'é' => ('e', 0, 1), 'è' => ('e', 0, 2), 'ẻ' => ('e', 0, 3), 'ẽ' => ('e', 0, 4), 'ẹ' => ('e', 0, 5),
        'Ê' => ('E', 2, 0), 'Ế' => ('E', 2, 1), 'Ề' => ('E', 2, 2), 'Ể' => ('E', 2, 3), 'Ễ' => ('E', 2, 4), 'Ệ' => ('E', 2, 5),
        'ê' => ('e', 2, 0), 'ế' => ('e', 2, 1), 'ề' => ('e', 2, 2), 'ể' => ('e', 2, 3), 'ễ' => ('e', 2, 4), 'ệ' => ('e', 2, 5),
        'Í' => ('I', 0, 1), 'Ì' => ('I', 0, 2), 'Ỉ' => ('I', 0, 3), 'Ĩ' => ('I', 0, 4), 'Ị' => ('I', 0, 5),
        'í' => ('i', 0, 1), 'ì' => ('i', 0, 2), 'ỉ' => ('i', 0, 3), 'ĩ' => ('i', 0, 4), 'ị' => ('i', 0, 5),
        'Ó' => ('O', 0, 1), 'Ò' => ('O', 0, 2), 'Ỏ' => ('O', 0, 3), 'Õ' => ('O', 0, 4), 'Ọ' => ('O', 0, 5),
        'ó' => ('o', 0, 1), 'ò' => ('o', 0, 2), 'ỏ' => ('o', 0, 3), 'õ' => ('o', 0, 4), 'ọ' => ('o', 0, 5),
        'Ô' => ('O', 2, 0), 'Ố' => ('O', 2, 1), 'Ồ' => ('O', 2, 2), 'Ổ' => ('O', 2, 3), 'Ỗ' => ('O', 2, 4), 'Ộ' => ('O', 2, 5),
        'ô' => ('o', 2, 0), 'ố' => ('o', 2, 1), 'ồ' => ('o', 2, 2), 'ổ' => ('o', 2, 3), 'ỗ' => ('o', 2, 4), 'ộ' => ('o', 2, 5),
        'Ơ' => ('O', 4, 0), 'Ớ' => ('O', 4, 1), 'Ờ' => ('O', 4, 2), 'Ở' => ('O', 4, 3), 'Ỡ' => ('O', 4, 4), 'Ợ' => ('O', 4, 5),
        'ơ' => ('o', 4, 0), 'ớ' => ('o', 4, 1), 'ờ' => ('o', 4, 2), 'ở' => ('o', 4, 3), 'ỡ' => ('o', 4, 4), 'ợ' => ('o', 4, 5),
        'Ú' => ('U', 0, 1), 'Ù' => ('U', 0, 2), 'Ủ' => ('U', 0, 3), 'Ũ' => ('U', 0, 4), 'Ụ' => ('U', 0, 5),
        'ú' => ('u', 0, 1), 'ù' => ('u', 0, 2), 'ủ' => ('u', 0, 3), 'ũ' => ('u', 0, 4), 'ụ' => ('u', 0, 5),
        'Ư' => ('U', 4, 0), 'Ứ' => ('U', 4, 1), 'Ừ' => ('U', 4, 2), 'Ử' => ('U', 4, 3), 'Ữ' => ('U', 4, 4), 'Ự' => ('U', 4, 5),
        'ư' => ('u', 4, 0), 'ứ' => ('u', 4, 1), 'ừ' => ('u', 4, 2), 'ử' => ('u', 4, 3), 'ữ' => ('u', 4, 4), 'ự' => ('u', 4, 5),
        'Ý' => ('Y', 0, 1), 'Ỳ' => ('Y', 0, 2), 'Ỷ' => ('Y', 0, 3), 'Ỹ' => ('Y', 0, 4), 'Ỵ' => ('Y', 0, 5),
        'ý' => ('y', 0, 1), 'ỳ' => ('y', 0, 2), 'ỷ' => ('y', 0, 3), 'ỹ' => ('y', 0, 4), 'ỵ' => ('y', 0, 5),
        _ => (ch, 0, 0),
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

/// Shorten `text` so its proportional rendered width fits within `max_px` pixels.
pub fn truncate_px(text: &str, max_px: i32, scale: i32) -> &str {
    if max_px <= 0 {
        return "";
    }
    let s = scale.max(1);
    let mut w = 0i32;
    for (idx, ch) in text.char_indices() {
        let cw = Canvas::text_width_char(ch, s);
        if w + cw > max_px {
            return &text[..idx];
        }
        w += cw;
    }
    text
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

/// Fast pure-`u32` integer square root (no `i64` division).
fn isqrt32(n: u32) -> u32 {
    if n < 2 {
        return n;
    }
    let mut x = 1u32 << ((32 - n.leading_zeros() + 1) / 2);
    loop {
        let y = (x + n / x) >> 1;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Sub-pixel anti-aliased corner inset `(inset_px, edge_alpha)` for rounded rectangles.
fn corner_aa(row: i32, h: i32, r: i32) -> (i32, u8) {
    if r <= 0 {
        return (0, 255);
    }
    let dy_2 = if row < r {
        2 * r - 1 - 2 * row
    } else if row >= h - r {
        2 * (row - (h - r)) + 1
    } else {
        return (0, 255);
    };
    // Scale radius into fixed-point (avoid u32 overflow if r > 120)
    let r_clamped = r.min(120) as u32;
    let dy_scaled = ((dy_2.max(0) as u32) * r_clamped) / (r as u32);
    let r_fp = r_clamped * 256;
    let dy_fp = dy_scaled * 128;
    if dy_fp >= r_fp {
        return (r, 0);
    }
    let chord = isqrt32(r_fp * r_fp - dy_fp * dy_fp);
    let dx_fp = ((r_fp - chord) * (r as u32)) / r_clamped;
    let inset = (dx_fp >> 8) as i32;
    let frac = (dx_fp & 0xFF) as u8;
    (inset, 255 - frac)
}
