//! Camera capability provider (`cam:*`, `V|cam`, `{cam}`).

use core::fmt::Write;

use crate::drivers::camera::{self, CameraFilter};

use super::AppProvider;
use super::super::canvas::{Canvas, FmtBuf};
use super::super::theme;

pub struct CameraProvider;

impl AppProvider for CameraProvider {
    fn namespace(&self) -> &'static str {
        "cam"
    }

    fn resolve_var(&self, tag: &str, out: &mut FmtBuf<96>) -> bool {
        if tag != "cam" {
            return false;
        }
        let info = camera::info();
        let f = match info.filter {
            CameraFilter::Normal => "Normal",
            CameraFilter::Mono => "Mono",
            CameraFilter::Warm => "Warm",
            CameraFilter::Cool => "Cool",
        };
        let _ = write!(
            out,
            "{} | {} | {} | EV{:+} | #{}",
            info.sensor_name,
            f,
            if info.zoom_2x { "2x" } else { "1x" },
            info.exposure,
            info.photos_taken
        );
        true
    }

    fn draw_view(&self, canvas: &mut Canvas, rect: (i32, i32, i32, i32), now_ms: u64) -> bool {
        let info = camera::info();
        let (vx, vy, vw, vh) = rect;

        #[cfg(feature = "drv-camera-p4")]
        if info.hw_ready {
            if let Ok(raw) = crate::drivers::cam_csi::capture_raw8() {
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
                                let l = (r + g + b) / 3;
                                r = l;
                                g = l;
                                b = l;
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
                canvas.round_rect_stroke(vx, vy, vw, vh, 10, theme::border());
                return true;
            }
        }

        // Synthetic live viewfinder fallback for boards without CSI hardware
        let ev_shift = (info.exposure as i32) * 18;
        let bands = 10;
        let band_h = (vh / bands).max(1);
        let phase = ((now_ms / 180) % 24) as i32;
        for b in 0..bands {
            let r = (24 + b * 6 + ev_shift).clamp(0, 255) as u8;
            let g = (34 + b * 8 + ev_shift).clamp(0, 255) as u8;
            let bl = (52 + b * 10 + ev_shift).clamp(0, 255) as u8;
            let y0 = vy + b * band_h;
            let bh = if b == bands - 1 { vy + vh - y0 } else { band_h };
            canvas.fill_rect(vx + 2, y0, vw - 4, bh, theme::rgb(r, g, bl));
        }
        let scan_y = vy + 16 + ((phase * (vh - 32).max(1)) / 24);
        canvas.hline(vx + 10, scan_y, vw - 20, theme::accent());
        canvas.round_rect_stroke(vx, vy, vw, vh, 10, theme::border());
        true
    }

    fn handle_action(&self, cmd: &str) -> Option<&'static str> {
        match cmd {
            "capture" => {
                let _ = camera::capture_photo();
                Some("Photo captured")
            }
            "filter" => {
                let _ = camera::cycle_filter();
                Some("Camera filter cycled")
            }
            "zoom" => {
                let z = camera::toggle_zoom();
                Some(if z { "Zoom 2x" } else { "Zoom 1x" })
            }
            "ev+" => {
                let _ = camera::adjust_exposure(1);
                Some("Exposure +")
            }
            "ev-" => {
                let _ = camera::adjust_exposure(-1);
                Some("Exposure -")
            }
            _ => None,
        }
    }
}
