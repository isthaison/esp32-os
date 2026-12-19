//! Camera OS service (`cam:*`, `V|cam`, `{cam}`).

use core::fmt::Write;

use crate::drivers::camera::{self, CameraFilter};

use super::OsService;

pub struct CameraService;

impl OsService for CameraService {
    fn name(&self) -> &'static str {
        "cam"
    }

    fn kind(&self) -> &'static str {
        "media"
    }

    fn detail(&self) -> &'static str {
        "MIPI-CSI / synthetic camera"
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "cam" => {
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
            "cam_sensor" => {
                let info = camera::info();
                let _ = write!(out, "{} ({}x{})", info.sensor_name, info.width, info.height);
                true
            }
            "cam_last" => {
                let info = camera::info();
                let (saved, bytes) = camera::photo_status();
                if saved {
                    let _ = write!(out, "#{} · {} ({}B)", info.photos_taken, camera::PHOTO_FILE, bytes);
                } else {
                    let _ = out.write_str("No saved photo");
                }
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        match cmd {
            "capture" | "snap" => super::dirty_result(
                camera::capture_photo().map(|_| ()),
                "Saved /home/photo.ppm",
            ),
            "clear" => super::dirty_result(camera::clear_photo(), "Photo deleted"),
            "filter" => {
                let _ = camera::cycle_filter();
                super::mark_ui_dirty();
                Some("Camera filter cycled")
            }
            "zoom" => {
                let z = camera::toggle_zoom();
                super::mark_ui_dirty();
                Some(if z { "Zoom 2x" } else { "Zoom 1x" })
            }
            "ev+" => {
                let _ = camera::adjust_exposure(1);
                super::mark_ui_dirty();
                Some("Exposure +")
            }
            "ev-" => {
                let _ = camera::adjust_exposure(-1);
                super::mark_ui_dirty();
                Some("Exposure -")
            }
            _ => None,
        }
    }
}

/// Render a 2D pixel block helper inside `rect` via scanline `blit_rgb565` with rounded framing.
#[cfg(feature = "has-display")]
fn draw_scaled_grid(
    canvas: &mut crate::gui::canvas::Canvas,
    rect: (i32, i32, i32, i32),
    src_w: usize,
    src_h: usize,
    mut pixel_at: impl FnMut(usize, usize) -> crate::gui::theme::Color,
) {
    use crate::gui::theme;
    let (vx, vy, vw, vh) = rect;
    let dst_w = (vw - 4).max(1) as usize;
    let dst_h = (vh - 4).max(1) as usize;
    let mut rows = alloc::vec![0u16; dst_w * 2];
    for dy in (0..dst_h).step_by(2) {
        let sy = (dy * src_h) / dst_h;
        let bh = if dy + 1 < dst_h { 2 } else { 1 };
        for dx in (0..dst_w).step_by(2) {
            let sx = (dx * src_w) / dst_w;
            let px = pixel_at(sx, sy).0;
            rows[dx] = px;
            if dx + 1 < dst_w {
                rows[dx + 1] = px;
            }
        }
        if bh == 2 {
            rows.copy_within(0..dst_w, dst_w);
        }
        canvas.blit_rgb565(
            vx + 2,
            vy + 2 + dy as i32,
            dst_w as i32,
            bh as i32,
            &rows[..dst_w * bh],
            rect,
        );
    }
    canvas.round_rect_stroke(vx, vy, vw, vh, 14, theme::surface_hi());
}

/// Native viewfinder surface renderer for React Native `<NativeView provider="cam" />`.
#[cfg(feature = "has-display")]
pub fn draw_view(
    canvas: &mut crate::gui::canvas::Canvas,
    rect: (i32, i32, i32, i32),
    now_ms: u64,
) -> bool {
    use crate::gui::theme;

    let info = camera::info();
    let (vx, vy, vw, vh) = rect;

    #[cfg(feature = "drv-camera-p4")]
    if info.hw_ready {
        if let Ok(raw) = crate::drivers::cam_csi::capture_raw8() {
            let dst_w = (vw - 4).max(1) as usize;
            let dst_h = (vh - 4).max(1) as usize;
            let src_w = crate::drivers::cam_csi::WIDTH as usize;
            let src_h = crate::drivers::cam_csi::HEIGHT as usize;
            draw_scaled_grid(canvas, rect, dst_w, dst_h, |dx, dy| {
                let (r, g, b) = camera::sample_bayer_rgb(&raw, src_w, src_h, dx, dy, dst_w, dst_h, info);
                theme::rgb(r, g, b)
            });
            return true;
        }
    }

    let phase = ((now_ms / 180) % 24) as i32;
    let dst_w = (vw - 4).max(1) as usize;
    let dst_h = (vh - 4).max(1) as usize;
    let bands = 10;
    let band_h = (dst_h / bands).max(1);
    for b in 0..bands {
        let mid_y = b * band_h + band_h / 2;
        let (r, g, bl) = camera::synthetic_rgb(dst_w / 2, mid_y, dst_w, dst_h, phase, info);
        let y0 = vy + 2 + (b * band_h) as i32;
        let bh = if b == bands - 1 { (vy + vh - 2) - y0 } else { band_h as i32 };
        if bh > 0 {
            canvas.fill_rect(vx + 2, y0, vw - 4, bh, theme::rgb(r, g, bl));
        }
    }
    let scan_y = vy + 16 + ((phase * (vh - 32).max(1)) / 24);
    canvas.hline(vx + 10, scan_y, vw - 20, theme::accent());
    canvas.round_rect_stroke(vx, vy, vw, vh, 14, theme::surface_hi());
    true
}

/// Native saved photo viewer for React Native `<NativeView provider="photo" />`.
#[cfg(feature = "has-display")]
pub fn draw_photo_view(
    canvas: &mut crate::gui::canvas::Canvas,
    rect: (i32, i32, i32, i32),
) -> bool {
    use crate::gui::theme;
    let (vx, vy, vw, vh) = rect;
    camera::with_photo(|pixels_opt| match pixels_opt {
        Some(pixels) => {
            draw_scaled_grid(canvas, rect, camera::PHOTO_W, camera::PHOTO_H, |sx, sy| {
                theme::Color(pixels[sy * camera::PHOTO_W + sx])
            });
            true
        }
        None => {
            canvas.round_rect(vx, vy, vw, vh, 14, theme::surface());
            canvas.text_center(vx + vw / 2, vy + vh / 2 - 10, "No Saved Photo", 1, theme::text());
            canvas.text_center(
                vx + vw / 2,
                vy + vh / 2 + 6,
                "Tap Capture to save /home/photo.ppm",
                1,
                theme::text_dim(),
            );
            true
        }
    })
}
