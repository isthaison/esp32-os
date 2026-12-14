//! iPhone-style Camera Application with MIPI-CSI sensor support (ESP32-P4-Function-EV)
//! and responsive viewfinder for all screen sizes (320x170 up to 1024x600).

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf};
use super::super::components::{self, ButtonStyle};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::{mark_dirty, show_toast};
use crate::drivers::camera::{self, CameraFilter};
use crate::kernel::sync::Mutex;

struct CamUi {
    show_grid: bool,
    flash_until_ms: u64,
}

static CAM_UI: Mutex<CamUi> = Mutex::new(CamUi {
    show_grid: true,
    flash_until_ms: 0,
});

struct Layout {
    viewfinder: (i32, i32, i32, i32),
    shutter: (i32, i32, i32, i32),
    filter_btn: (i32, i32, i32, i32),
    zoom_btn: (i32, i32, i32, i32),
    grid_btn: (i32, i32, i32, i32),
    ev_minus: (i32, i32, i32, i32),
    ev_plus: (i32, i32, i32, i32),
}

fn geometry(width: i32, height: i32) -> Layout {
    let compact = height < 240;
    let top = super::super::screens::top_bar_h(height) + if compact { 4 } else { 6 };
    let avail_h = (height - FOOTER - top - 4).max(90);

    // Compact wide screens (e.g. LilyGO T-Display-S3 320x170): controls on the right side!
    if compact {
        let ctrl_w = 88;
        let vf_w = (width - 2 * MARGIN - ctrl_w - 6).max(120);
        let cx = MARGIN + vf_w + 6;
        let sh_d = 40;
        return Layout {
            viewfinder: (MARGIN, top, vf_w, avail_h),
            shutter: (cx + (ctrl_w - sh_d) / 2, top + (avail_h - sh_d) / 2, sh_d, sh_d),
            filter_btn: (cx, top, ctrl_w, 22),
            zoom_btn: (cx, top + avail_h - 22, 42, 22),
            grid_btn: (cx + 46, top + avail_h - 22, 42, 22),
            ev_minus: (0, 0, 0, 0),
            ev_plus: (0, 0, 0, 0),
        };
    }

    let ctrl_h = if avail_h >= 340 { 74 } else { 58 };
    let vf_h = (avail_h - ctrl_h - 6).max(80);
    let cy = top + vf_h + 6;
    let sh_d = if ctrl_h >= 70 { 56 } else { 44 };
    let btn_h = 30;
    let by = cy + (ctrl_h - btn_h) / 2;

    Layout {
        viewfinder: (MARGIN, top, width - 2 * MARGIN, vf_h),
        shutter: ((width - sh_d) / 2, cy + (ctrl_h - sh_d) / 2, sh_d, sh_d),
        filter_btn: (MARGIN, by, 60, btn_h),
        zoom_btn: (MARGIN + 66, by, 44, btn_h),
        grid_btn: (width - MARGIN - 54, by, 54, btn_h),
        ev_minus: (width - MARGIN - 118, by, 28, btn_h),
        ev_plus: (width - MARGIN - 86, by, 28, btn_h),
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let w = canvas.width();
    let h = canvas.height();
    let l = geometry(w, h);
    let info = camera::info();
    let (show_grid, flashing) = CAM_UI.with(|u| (u.show_grid, frame.now_ms < u.flash_until_ms));

    // 1. Live Viewfinder Canvas
    let (vx, vy, vw, vh) = l.viewfinder;
    if flashing {
        canvas.round_rect(vx, vy, vw, vh, 12, theme::rgb(255, 255, 255));
    } else {
        draw_viewfinder_preview(canvas, (vx, vy, vw, vh), &info, frame.now_ms);
    }
    canvas.round_rect_stroke(vx, vy, vw, vh, 12, theme::border());

    // Rule-of-thirds grid overlay
    if show_grid && !flashing {
        let gcol = theme::rgb(90, 100, 115);
        canvas.hline(vx + 4, vy + vh / 3, vw - 8, gcol);
        canvas.hline(vx + 4, vy + 2 * vh / 3, vw - 8, gcol);
        canvas.vline(vx + vw / 3, vy + 4, vh - 8, gcol);
        canvas.vline(vx + 2 * vw / 3, vy + 4, vh - 8, gcol);
        // Center autofocus bracket
        let cx = vx + vw / 2;
        let cy = vy + vh / 2;
        canvas.round_rect_stroke(cx - 22, cy - 22, 44, 44, 6, theme::AMBER);
    }

    // Top-left sensor status pill inside viewfinder
    let mut badge = FmtBuf::<36>::new();
    if info.hw_ready {
        let _ = write!(badge, "{} ({:#04x})", info.sensor_name, info.i2c_addr);
    } else {
        let _ = write!(badge, "{} | {}x{}", info.sensor_name, info.width, info.height);
    }
    let bw = (Canvas::text_width(badge.as_str(), 1) + 14).min(vw - 16);
    canvas.round_rect(vx + 8, vy + 8, bw, 18, 9, theme::rgb(12, 16, 22));
    canvas.text(
        vx + 15,
        vy + 13,
        badge.as_str(),
        1,
        if info.hw_ready { theme::GREEN } else { theme::AMBER },
    );

    // Top-right photo counter + EV badge
    let mut right_lbl = FmtBuf::<24>::new();
    let _ = write!(
        right_lbl,
        "EV{:+} | {} shot",
        info.exposure, info.photos_taken
    );
    let rw = Canvas::text_width(right_lbl.as_str(), 1) + 14;
    if vw > bw + rw + 20 {
        canvas.round_rect(vx + vw - rw - 8, vy + 8, rw, 18, 9, theme::rgb(12, 16, 22));
        canvas.text(vx + vw - rw - 1, vy + 13, right_lbl.as_str(), 1, theme::text());
    }

    // 2. iPhone-style Circular Shutter Button
    let (sx, sy, sw, sh) = l.shutter;
    let sh_pressed = components::is_pressed(frame.press_pos, l.shutter, 4);
    canvas.round_rect(sx, sy, sw, sh, sw / 2, theme::rgb(255, 255, 255));
    canvas.round_rect(
        sx + 4,
        sy + 4,
        sw - 8,
        sh - 8,
        (sw - 8) / 2,
        theme::bg(),
    );
    canvas.round_rect(
        sx + 7,
        sy + 7,
        sw - 14,
        sh - 14,
        (sw - 14) / 2,
        if sh_pressed { theme::RED } else { theme::rgb(245, 245, 245) },
    );

    // 3. Controls (Filter, Zoom, EV, Grid)
    components::button(
        canvas,
        l.filter_btn,
        info.filter.label(),
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, l.filter_btn, 3),
    );
    components::button(
        canvas,
        l.zoom_btn,
        if info.zoom_2x { "2x" } else { "1x" },
        ButtonStyle::Toggle(info.zoom_2x),
        components::is_pressed(frame.press_pos, l.zoom_btn, 3),
    );
    components::button(
        canvas,
        l.grid_btn,
        "GRID",
        ButtonStyle::Toggle(show_grid),
        components::is_pressed(frame.press_pos, l.grid_btn, 3),
    );
    if l.ev_minus.2 > 0 {
        components::button(
            canvas,
            l.ev_minus,
            "-",
            ButtonStyle::Secondary,
            components::is_pressed(frame.press_pos, l.ev_minus, 3),
        );
        components::button(
            canvas,
            l.ev_plus,
            "+",
            ButtonStyle::Secondary,
            components::is_pressed(frame.press_pos, l.ev_plus, 3),
        );
    }
}

fn draw_viewfinder_preview(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    info: &camera::CameraInfo,
    now_ms: u64,
) {
    #[cfg(feature = "drv-camera-p4")]
    if info.hw_ready {
        if let Ok(raw) = crate::drivers::cam_csi::capture_raw8() {
            draw_raw8_viewfinder(canvas, rect, raw, info);
            return;
        }
    }

    let (vx, vy, vw, vh) = rect;
    let ev_shift = (info.exposure as i32) * 18;
    let bands = 12;
    let band_h = (vh / bands).max(1);
    let phase = ((now_ms / 180) % 24) as i32;

    for b in 0..bands {
        let mut r = 24 + b * 6 + ev_shift;
        let mut g = 34 + b * 8 + ev_shift;
        let mut bl = 52 + b * 10 + ev_shift;
        if info.zoom_2x {
            r += 12;
            g += 8;
        }
        match info.filter {
            CameraFilter::Normal => {}
            CameraFilter::Mono => {
                let luma = (r + g + bl) / 3;
                r = luma;
                g = luma;
                bl = luma;
            }
            CameraFilter::Warm => {
                r += 28;
                g += 10;
                bl -= 16;
            }
            CameraFilter::Cool => {
                r -= 14;
                bl += 28;
            }
        }
        let col = theme::rgb(
            r.clamp(0, 255) as u8,
            g.clamp(0, 255) as u8,
            bl.clamp(0, 255) as u8,
        );
        let y0 = vy + b * band_h;
        let bh = if b == bands - 1 { vy + vh - y0 } else { band_h };
        canvas.fill_rect(vx + 2, y0, vw - 4, bh, col);
    }

    // Subtle live scanning horizon indicator
    let scan_y = vy + 28 + ((phase * (vh - 48).max(1)) / 24);
    canvas.hline(vx + 12, scan_y, vw - 24, theme::accent());
}

#[cfg(feature = "drv-camera-p4")]
fn draw_raw8_viewfinder(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    raw: &[u8],
    info: &camera::CameraInfo,
) {
    let (vx, vy, vw, vh) = rect;
    let dst_w = (vw - 4).max(1) as usize;
    let dst_h = (vh - 4).max(1) as usize;
    let src_w = crate::drivers::cam_csi::WIDTH as usize;
    let src_h = crate::drivers::cam_csi::HEIGHT as usize;
    let ev_shift = (info.exposure as i32) * 18;

    let (x_off, y_off, span_w, span_h) = if info.zoom_2x {
        (src_w / 4, src_h / 4, src_w / 2, src_h / 2)
    } else {
        (0, 0, src_w, src_h)
    };

    for dy in (0..dst_h).step_by(2) {
        let sy = (y_off + (dy * span_h) / dst_h).min(src_h - 2) & !1;
        let row0 = sy * src_w;
        let row1 = (sy + 1) * src_w;
        let bh = if dy + 1 < dst_h { 2 } else { 1 };
        for dx in (0..dst_w).step_by(2) {
            let sx = (x_off + (dx * span_w) / dst_w).min(src_w - 2) & !1;
            // SC2336 Bayer BGGR 2x2 block: [B, G; G, R]
            let b0 = raw[row0 + sx] as i32;
            let g0 = raw[row0 + sx + 1] as i32;
            let g1 = raw[row1 + sx] as i32;
            let r0 = raw[row1 + sx + 1] as i32;

            let mut r = r0 + ev_shift;
            let mut g = ((g0 + g1) >> 1) + ev_shift;
            let mut b = b0 + ev_shift;

            match info.filter {
                CameraFilter::Normal => {}
                CameraFilter::Mono => {
                    let luma = (r + g + b) / 3;
                    r = luma;
                    g = luma;
                    b = luma;
                }
                CameraFilter::Warm => {
                    r += 24;
                    g += 8;
                    b -= 12;
                }
                CameraFilter::Cool => {
                    r -= 12;
                    b += 24;
                }
            }
            let col = theme::rgb(
                r.clamp(0, 255) as u8,
                g.clamp(0, 255) as u8,
                b.clamp(0, 255) as u8,
            );
            let bw = if dx + 1 < dst_w { 2 } else { 1 };
            canvas.fill_rect(vx + 2 + dx as i32, vy + 2 + dy as i32, bw, bh, col);
        }
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let l = geometry(width, height);

    if in_rect(x, y, l.shutter) {
        let count = camera::capture_photo();
        CAM_UI.with(|u| u.flash_until_ms = crate::kernel::time::millis() + 180);
        #[cfg(feature = "drv-audio-es8311")]
        {
            let _ = crate::drivers::audio::play_tone(1200, 45);
        }
        let mut msg = FmtBuf::<28>::new();
        let _ = write!(msg, "Photo #{} captured", count);
        show_toast(msg.as_str());
        mark_dirty();
        return;
    }

    if in_rect(x, y, l.filter_btn) {
        let f = camera::cycle_filter();
        let mut msg = FmtBuf::<24>::new();
        let _ = write!(msg, "Filter: {}", f.label());
        show_toast(msg.as_str());
        mark_dirty();
        return;
    }

    if in_rect(x, y, l.zoom_btn) {
        let z = camera::toggle_zoom();
        show_toast(if z { "Zoom 2x" } else { "Zoom 1x" });
        mark_dirty();
        return;
    }

    if in_rect(x, y, l.grid_btn) {
        CAM_UI.with(|u| u.show_grid = !u.show_grid);
        mark_dirty();
        return;
    }

    if l.ev_minus.2 > 0 && in_rect(x, y, l.ev_minus) {
        let ev = camera::adjust_exposure(-1);
        let mut msg = FmtBuf::<16>::new();
        let _ = write!(msg, "EV {:+}", ev);
        show_toast(msg.as_str());
        mark_dirty();
        return;
    }

    if l.ev_plus.2 > 0 && in_rect(x, y, l.ev_plus) {
        let ev = camera::adjust_exposure(1);
        let mut msg = FmtBuf::<16>::new();
        let _ = write!(msg, "EV {:+}", ev);
        show_toast(msg.as_str());
        mark_dirty();
    }
}

fn in_rect(x: i32, y: i32, r: (i32, i32, i32, i32)) -> bool {
    x >= r.0 - 4 && x < r.0 + r.2 + 4 && y >= r.1 - 4 && y < r.1 + r.3 + 4
}
