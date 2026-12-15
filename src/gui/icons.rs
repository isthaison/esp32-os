//! Smooth anti-aliased vector icon set for ESP32-OS.
//!
//! Every icon is rendered in a normalized `16 × 16` coordinate space using
//! Q4 fixed-point signed-distance primitives (`aa_circle`, `aa_ring`,
//! `aa_arc_top`, `aa_line_thick`, `aa_triangle`, and `round_rect`), producing
//! crisp, jag-free curves and diagonals at every scale (`16×16`, `32×32`, ...).

use super::canvas::Canvas;
use super::theme::Color;

#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Icon {
    Dashboard,
    Tasks,
    Control,
    Wifi,
    Bluetooth,
    Play,
    Stop,
    Info,
    Volume,
    Brightness,
    Lock,
    Chip,
    Search,
    Camera,
    Power,
    Trash,
    Bell,
    Check,
    OsLogo,
    Map,
    Globe,
    Folder,
    Gear,
    Calc,
    Note,
}

/// Draw `icon` at `(x, y)` scaled by `scale` (`16 * scale` square) with sub-pixel AA.
pub fn draw(canvas: &mut Canvas, x: i32, y: i32, icon: Icon, scale: i32, color: Color) {
    let s = scale.max(1);
    let ox = x * 16;
    let oy = y * 16;
    // Helper closures mapping 1/16th-grid units (0..=256 == 0.0..=16.0) into Q4 screen coords.
    let qx = |u: i32| ox + u * s;
    let qy = |v: i32| oy + v * s;
    let qr = |r: i32| (r * s).max(8);

    match icon {
        Icon::Dashboard => {
            let cell = 6 * s;
            let gap = 2 * s;
            let rad = (s * 3 / 2).max(1);
            let x0 = x + s;
            let y0 = y + s;
            canvas.round_rect(x0, y0, cell, cell, rad, color);
            canvas.round_rect(x0 + cell + gap, y0, cell, cell, rad, color);
            canvas.round_rect(x0, y0 + cell + gap, cell, cell, rad, color);
            canvas.round_rect(x0 + cell + gap, y0 + cell + gap, cell, cell, rad, color);
        }
        Icon::Tasks => {
            for &row in &[48, 128, 208] {
                canvas.aa_circle(qx(36), qy(row), qr(16), color);
                canvas.aa_line_thick(qx(80), qy(row), qx(224), qy(row), qr(12), color);
            }
        }
        Icon::Control => {
            let rows = [(52, 88), (128, 176), (204, 108)];
            for &(ry, kx) in &rows {
                canvas.aa_line_thick(qx(28), qy(ry), qx(228), qy(ry), qr(10), color);
                canvas.aa_circle(qx(kx), qy(ry), qr(25), color);
            }
        }
        Icon::Wifi => {
            let cx = qx(128);
            let cy = qy(214);
            let hw = qr(13);
            canvas.aa_arc_top(cx, cy, qr(156), hw, color);
            canvas.aa_arc_top(cx, cy, qr(106), hw, color);
            canvas.aa_arc_top(cx, cy, qr(58), hw, color);
            canvas.aa_circle(cx, qy(206), qr(19), color);
        }
        Icon::Bluetooth => {
            let hw = qr(12);
            canvas.aa_line_thick(qx(128), qy(28), qx(128), qy(228), hw, color);
            canvas.aa_line_thick(qx(128), qy(28), qx(194), qy(82), hw, color);
            canvas.aa_line_thick(qx(194), qy(82), qx(62), qy(182), hw, color);
            canvas.aa_line_thick(qx(128), qy(228), qx(194), qy(174), hw, color);
            canvas.aa_line_thick(qx(194), qy(174), qx(62), qy(74), hw, color);
        }
        Icon::Play => {
            let x0 = qx(64);
            let y0 = qy(38);
            let x1 = qx(212);
            let y1 = qy(128);
            let x2 = qx(64);
            let y2 = qy(218);
            canvas.aa_triangle(x0, y0, x1, y1, x2, y2, color);
            let hw = qr(10);
            canvas.aa_line_thick(x0, y0, x1, y1, hw, color);
            canvas.aa_line_thick(x1, y1, x2, y2, hw, color);
            canvas.aa_line_thick(x2, y2, x0, y0, hw, color);
        }
        Icon::Stop => {
            canvas.round_rect(x + 3 * s, y + 3 * s, 10 * s, 10 * s, (2 * s).max(2), color);
        }
        Icon::Info => {
            canvas.aa_ring(qx(128), qy(128), qr(106), qr(84), color);
            canvas.aa_circle(qx(128), qy(78), qr(14), color);
            canvas.aa_line_thick(qx(128), qy(114), qx(128), qy(180), qr(13), color);
        }
        Icon::Volume => {
            // Rounded speaker body + smooth acoustic cone + 2 crisp wave strokes
            canvas.round_rect(x + 2 * s, y + 6 * s, 4 * s, 4 * s, s, color);
            canvas.aa_triangle(qx(52), qy(128), qx(132), qy(44), qx(132), qy(212), color);
            canvas.aa_line_thick(qx(132), qy(48), qx(132), qy(208), qr(9), color);
            // Right-side sound wave arcs (approximated with smooth 2-segment curves)
            let hw = qr(11);
            canvas.aa_line_thick(qx(168), qy(84), qx(182), qy(128), hw, color);
            canvas.aa_line_thick(qx(182), qy(128), qx(168), qy(172), hw, color);
            canvas.aa_line_thick(qx(202), qy(58), qx(222), qy(128), hw, color);
            canvas.aa_line_thick(qx(222), qy(128), qx(202), qy(198), hw, color);
        }
        Icon::Brightness => {
            let cx = qx(128);
            let cy = qy(128);
            canvas.aa_circle(cx, cy, qr(46), color);
            let hw = qr(11);
            // 8 radial sun rays (cardinal + 45-degree diagonals, cos45 ≈ 0.707)
            let dirs: [(i32, i32); 8] = [
                (0, -100),
                (71, -71),
                (100, 0),
                (71, 71),
                (0, 100),
                (-71, 71),
                (-100, 0),
                (-71, -71),
            ];
            for &(dx, dy) in &dirs {
                let x0 = cx + (dx * 76 * s) / 100;
                let y0 = cy + (dy * 76 * s) / 100;
                let x1 = cx + (dx * 106 * s) / 100;
                let y1 = cy + (dy * 106 * s) / 100;
                canvas.aa_line_thick(x0, y0, x1, y1, hw, color);
            }
        }
        Icon::Lock => {
            // Smooth U-shackle arch + rounded lock body
            let hw = qr(12);
            // Top arch built from smooth upper semicircle ring + side legs
            draw_upper_arch(canvas, qx(128), qy(94), qr(46), hw, color);
            canvas.aa_line_thick(qx(82), qy(94), qx(82), qy(126), hw, color);
            canvas.aa_line_thick(qx(174), qy(94), qx(174), qy(126), hw, color);
            canvas.round_rect(x + 3 * s, y + 7 * s, 10 * s, 7 * s, (2 * s).max(2), color);
        }
        Icon::Chip => {
            // Smooth MCU die with 3 pins per edge
            let pin_hw = qr(9);
            for &p in &[78, 128, 178] {
                canvas.aa_line_thick(qx(p), qy(24), qx(p), qy(52), pin_hw, color);
                canvas.aa_line_thick(qx(p), qy(204), qx(p), qy(232), pin_hw, color);
                canvas.aa_line_thick(qx(24), qy(p), qx(52), qy(p), pin_hw, color);
                canvas.aa_line_thick(qx(204), qy(p), qx(232), qy(p), pin_hw, color);
            }
            // Hollow chip frame using 4 smooth strokes + center core dot
            let fw = qr(11);
            canvas.aa_line_thick(qx(62), qy(62), qx(194), qy(62), fw, color);
            canvas.aa_line_thick(qx(194), qy(62), qx(194), qy(194), fw, color);
            canvas.aa_line_thick(qx(194), qy(194), qx(62), qy(194), fw, color);
            canvas.aa_line_thick(qx(62), qy(194), qx(62), qy(62), fw, color);
            canvas.round_rect(x + 6 * s, y + 6 * s, 4 * s, 4 * s, s, color);
        }
        Icon::Search => {
            canvas.aa_ring(qx(108), qy(108), qr(74), qr(52), color);
            canvas.aa_line_thick(qx(158), qy(158), qx(222), qy(222), qr(15), color);
        }
        Icon::Camera => {
            draw_camera(canvas, x, y, s, color);
        }
        Icon::Power => {
            draw_power_arc(canvas, qx(128), qy(138), qr(84), qr(13), color);
            canvas.aa_line_thick(qx(128), qy(28), qx(128), qy(120), qr(13), color);
        }
        Icon::Trash => {
            let hw = qr(11);
            // Lid + handle
            canvas.aa_line_thick(qx(42), qy(58), qx(214), qy(58), hw, color);
            canvas.aa_line_thick(qx(96), qy(34), qx(160), qy(34), qr(10), color);
            // Open bin walls + bottom
            canvas.aa_line_thick(qx(60), qy(68), qx(72), qy(218), hw, color);
            canvas.aa_line_thick(qx(196), qy(68), qx(184), qy(218), hw, color);
            canvas.aa_line_thick(qx(72), qy(218), qx(184), qy(218), hw, color);
            // Inner ribs
            canvas.aa_line_thick(qx(104), qy(94), qx(108), qy(188), qr(8), color);
            canvas.aa_line_thick(qx(152), qy(94), qx(148), qy(188), qr(8), color);
        }
        Icon::Bell => {
            canvas.aa_circle(qx(128), qy(38), qr(15), color);
            canvas.aa_circle(qx(128), qy(102), qr(58), color);
            canvas.round_rect(x + 4 * s, y + 6 * s, 8 * s, 6 * s, s, color);
            canvas.aa_line_thick(qx(40), qy(188), qx(216), qy(188), qr(14), color);
            canvas.aa_circle(qx(128), qy(220), qr(20), color);
        }
        Icon::Check => {
            let hw = qr(16);
            canvas.aa_line_thick(qx(42), qy(134), qx(102), qy(194), hw, color);
            canvas.aa_line_thick(qx(102), qy(194), qx(218), qy(68), hw, color);
        }
        Icon::OsLogo => {
            // Crisp rounded frame + stylized E bars
            let fw = qr(11);
            canvas.aa_line_thick(qx(36), qy(36), qx(220), qy(36), fw, color);
            canvas.aa_line_thick(qx(220), qy(36), qx(220), qy(220), fw, color);
            canvas.aa_line_thick(qx(220), qy(220), qx(36), qy(220), fw, color);
            canvas.aa_line_thick(qx(36), qy(220), qx(36), qy(36), fw, color);
            let bw = qr(11);
            canvas.aa_line_thick(qx(80), qy(80), qx(80), qy(176), bw, color);
            canvas.aa_line_thick(qx(80), qy(80), qx(172), qy(80), bw, color);
            canvas.aa_line_thick(qx(80), qy(128), qx(150), qy(128), bw, color);
            canvas.aa_line_thick(qx(80), qy(176), qx(172), qy(176), bw, color);
            canvas.aa_circle(qx(180), qy(128), qr(14), color);
        }
        Icon::Map => {
            // Smooth map pin (hollow ring head + pointed tail)
            canvas.aa_ring(qx(128), qy(94), qr(68), qr(32), color);
            canvas.aa_line_thick(qx(76), qy(134), qx(128), qy(224), qr(14), color);
            canvas.aa_line_thick(qx(180), qy(134), qx(128), qy(224), qr(14), color);
        }
        Icon::Globe => {
            canvas.aa_ring(qx(128), qy(128), qr(104), qr(84), color);
            let lw = qr(8);
            canvas.aa_line_thick(qx(36), qy(128), qx(220), qy(128), lw, color);
            canvas.aa_line_thick(qx(128), qy(36), qx(128), qy(220), lw, color);
            canvas.aa_line_thick(qx(56), qy(78), qx(200), qy(78), lw, color);
            canvas.aa_line_thick(qx(56), qy(178), qx(200), qy(178), lw, color);
        }
        Icon::Folder => {
            canvas.round_rect(x + 2 * s, y + 3 * s, 6 * s, 4 * s, (s * 3 / 2).max(1), color);
            canvas.round_rect(x + 2 * s, y + 5 * s, 12 * s, 9 * s, (2 * s).max(2), color);
        }
        Icon::Gear => {
            let cx = qx(128);
            let cy = qy(128);
            canvas.aa_ring(cx, cy, qr(82), qr(38), color);
            let hw = qr(15);
            let dirs: [(i32, i32); 8] = [
                (0, -100),
                (71, -71),
                (100, 0),
                (71, 71),
                (0, 100),
                (-71, 71),
                (-100, 0),
                (-71, -71),
            ];
            for &(dx, dy) in &dirs {
                let x0 = cx + (dx * 70 * s) / 100;
                let y0 = cy + (dy * 70 * s) / 100;
                let x1 = cx + (dx * 98 * s) / 100;
                let y1 = cy + (dy * 98 * s) / 100;
                canvas.aa_line_thick(x0, y0, x1, y1, hw, color);
            }
        }
        Icon::Calc => {
            // Smooth calculator outline + top display bar + 3×2 keypad dots
            let fw = qr(11);
            canvas.aa_line_thick(qx(46), qy(28), qx(210), qy(28), fw, color);
            canvas.aa_line_thick(qx(210), qy(28), qx(210), qy(228), fw, color);
            canvas.aa_line_thick(qx(210), qy(228), qx(46), qy(228), fw, color);
            canvas.aa_line_thick(qx(46), qy(228), qx(46), qy(28), fw, color);
            canvas.aa_line_thick(qx(76), qy(68), qx(180), qy(68), qr(12), color);
            for &ry in &[122, 162, 198] {
                for &rx in &[84, 128, 172] {
                    canvas.aa_circle(qx(rx), qy(ry), qr(12), color);
                }
            }
        }
        Icon::Note => {
            // Smooth notebook frame + 3 rounded writing lines
            let fw = qr(11);
            canvas.aa_line_thick(qx(44), qy(28), qx(212), qy(28), fw, color);
            canvas.aa_line_thick(qx(212), qy(28), qx(212), qy(228), fw, color);
            canvas.aa_line_thick(qx(212), qy(228), qx(44), qy(228), fw, color);
            canvas.aa_line_thick(qx(44), qy(228), qx(44), qy(28), fw, color);
            let lw = qr(10);
            canvas.aa_line_thick(qx(78), qy(84), qx(178), qy(84), lw, color);
            canvas.aa_line_thick(qx(78), qy(128), qx(178), qy(128), lw, color);
            canvas.aa_line_thick(qx(78), qy(172), qx(148), qy(172), lw, color);
        }
    }
}

/// Draw an anti-aliased upper semicircle arch (for `Icon::Lock` shackle).
fn draw_upper_arch(
    canvas: &mut Canvas,
    cx_q4: i32,
    cy_q4: i32,
    r_mid_q4: i32,
    half_w_q4: i32,
    color: Color,
) {
    let r_out = r_mid_q4 + half_w_q4;
    let x0 = ((cx_q4 - r_out - 16) >> 4).max(0);
    let y0 = ((cy_q4 - r_out - 16) >> 4).max(0);
    let x1 = ((cx_q4 + r_out + 31) >> 4).min(canvas.width());
    let y1 = ((cy_q4 + 16) >> 4).min(canvas.height());
    for py in y0..y1 {
        let dy = py * 16 + 8 - cy_q4;
        if dy > 0 {
            continue;
        }
        for px in x0..x1 {
            let dx = px * 16 + 8 - cx_q4;
            let d2 = (dx * dx + dy * dy) as u32;
            let d = isqrt_local(d2) as i32;
            let sd = (d - r_mid_q4).abs() - half_w_q4;
            if sd <= -8 {
                canvas.pixel(px, py, color);
            } else if sd < 8 {
                let a = (((8 - sd) * 255) >> 4) as u8;
                canvas.pixel_alpha(px, py, color, a);
            }
        }
    }
}

/// Draw an anti-aliased open-top power ring (gap of ~70° at the top, rounded caps).
fn draw_power_arc(
    canvas: &mut Canvas,
    cx_q4: i32,
    cy_q4: i32,
    r_mid_q4: i32,
    half_w_q4: i32,
    color: Color,
) {
    let r_out = r_mid_q4 + half_w_q4;
    // Gap half-angle ~37°: sin(37°) ≈ 154/256, cos(37°) ≈ 204/256
    let cap_x = (r_mid_q4 * 154) >> 8;
    let cap_y = -((r_mid_q4 * 204) >> 8);
    let x0 = ((cx_q4 - r_out - 16) >> 4).max(0);
    let y0 = ((cy_q4 - r_out - 16) >> 4).max(0);
    let x1 = ((cx_q4 + r_out + 31) >> 4).min(canvas.width());
    let y1 = ((cy_q4 + r_out + 31) >> 4).min(canvas.height());
    for py in y0..y1 {
        let dy = py * 16 + 8 - cy_q4;
        for px in x0..x1 {
            let dx = px * 16 + 8 - cx_q4;
            let adx = dx.abs();
            // Inside the top gap if dy < 0 and adx / (-dy) < 154 / 204
            let in_gap = dy < 0 && adx * 204 < (-dy) * 154;
            let dist = if !in_gap {
                let d2 = (dx * dx + dy * dy) as u32;
                (isqrt_local(d2) as i32 - r_mid_q4).abs()
            } else {
                let ex = adx - cap_x;
                let ey = dy - cap_y;
                isqrt_local((ex * ex + ey * ey) as u32) as i32
            };
            let sd = dist - half_w_q4;
            if sd <= -8 {
                canvas.pixel(px, py, color);
            } else if sd < 8 {
                let a = (((8 - sd) * 255) >> 4) as u8;
                canvas.pixel_alpha(px, py, color, a);
            }
        }
    }
}

#[inline(always)]
fn isqrt_local(n: u32) -> u32 {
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

fn draw_camera(canvas: &mut Canvas, x: i32, y: i32, scale: i32, color: Color) {
    let s = scale.max(1);
    let ox = x * 16;
    let oy = y * 16;
    canvas.round_rect(x + s, y + 5 * s, 14 * s, 10 * s, (3 * s).max(2), color);
    canvas.round_rect(x + 4 * s, y + 2 * s, 6 * s, 4 * s, (2 * s).max(1), color);
    canvas.aa_circle(ox + 128 * s, oy + 160 * s, 48 * s, super::theme::accent_dark());
    canvas.aa_circle(ox + 128 * s, oy + 160 * s, 22 * s, super::theme::accent());
    canvas.aa_circle(ox + 206 * s, oy + 112 * s, 14 * s, super::theme::accent());
}

/// Draw a rounded icon badge (`size x size`) with a centered icon inside.
pub fn badge(canvas: &mut Canvas, x: i32, y: i32, size: i32, icon: Icon, fg: Color, bg: Color) {
    let radius = (size / 4).max(4);
    canvas.round_rect(x, y, size, size, radius, bg);
    let scale = if size >= 36 { 2 } else { 1 };
    let icon_sz = 16 * scale;
    let ix = x + (size - icon_sz) / 2;
    let iy = y + (size - icon_sz) / 2;
    draw(canvas, ix, iy, icon, scale, fg);
}

pub fn draw_os_wordmark(canvas: &mut Canvas, x: i32, y: i32, scale: i32) {
    let scale = scale.max(1);
    let prefix_w = Canvas::text_width("esp32", scale);
    canvas.text(x, y, "esp32", scale, super::theme::text());
    canvas.text(x + prefix_w, y, "-os", scale, super::theme::accent());
}

/// Draw the scalable ESP32-OS chip mark.
pub fn draw_os_logo(canvas: &mut Canvas, x: i32, y: i32, size: i32) {
    let size = size.max(1);
    let fg = super::theme::text();
    let accent = super::theme::accent();
    let accent_dark = super::theme::accent_dark();
    let inset = (size / 16).max(1).min(size / 4);
    let radius = (size / 3).max(3);

    canvas.round_rect(x, y, size, size, radius, accent_dark);
    canvas.round_rect(
        x + inset,
        y + inset,
        size - 2 * inset,
        size - 2 * inset,
        radius.saturating_sub(inset),
        accent,
    );

    let die = (size * 52 / 100).max(8).min(size - 2 * inset);
    let dx = x + (size - die) / 2;
    let dy = y + (size - die) / 2;
    let die_r = (die / 4).max(2);

    let pin_len = (size / 12).max(1);
    let pin_th = (size / 16).max(1);
    for i in 0..3 {
        let offset = die * (i + 1) / 4 - pin_th / 2;
        canvas.fill_rect(dx + offset, dy - pin_len, pin_th, pin_len, fg);
        canvas.fill_rect(dx + offset, dy + die, pin_th, pin_len, fg);
        canvas.fill_rect(dx - pin_len, dy + offset, pin_len, pin_th, fg);
        canvas.fill_rect(dx + die, dy + offset, pin_len, pin_th, fg);
    }

    canvas.round_rect(dx, dy, die, die, die_r, fg);

    let pad = (die / 5).max(1);
    let bar_th = (die / 7).max(1);
    let inner_w = (die - 2 * pad).max(3);
    let inner_h = (die - 2 * pad).max(3);
    let ex = dx + pad;
    let ey = dy + pad;

    canvas.round_rect(ex, ey, bar_th, inner_h, bar_th / 2, accent);
    canvas.round_rect(ex, ey, inner_w, bar_th, bar_th / 2, accent);
    canvas.round_rect(
        ex,
        ey + (inner_h - bar_th) / 2,
        inner_w * 3 / 4,
        bar_th,
        bar_th / 2,
        accent,
    );
    canvas.round_rect(
        ex,
        ey + inner_h - bar_th,
        inner_w,
        bar_th,
        bar_th / 2,
        accent_dark,
    );
    let node = bar_th.max(1);
    canvas.round_rect(
        ex + inner_w - node,
        ey + (inner_h - node) / 2,
        node,
        node,
        node / 2,
        accent,
    );
}
