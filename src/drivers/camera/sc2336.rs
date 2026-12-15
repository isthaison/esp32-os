//! MIPI-CSI Camera Sensor Driver (SC2336 / OV5647 on ESP32-P4-Function-EV-Board).
//!
//! Probes the shared I2C0 SCCB bus (GPIO7/GPIO8 on P4-Function-EV) for the onboard
//! SC2336 (0x30) or OV5647 (0x36) MIPI-CSI 2-lane camera sensor, verifies its
//! 16-bit chip ID, and provides live RGB565 preview rendering & exposure controls.

use alloc::vec;
use alloc::vec::Vec;

use crate::kernel::storage;
use crate::kernel::sync::Mutex;

/// Snapshot dimensions for `/home/photo.ppm` (`40x30` RGB888 P6 = 3612 B < 4096 B EspFS max).
pub const PHOTO_FILE: &str = "photo.ppm";
pub const PHOTO_W: usize = 40;
pub const PHOTO_H: usize = 30;
const PPM_HEADER: &[u8] = b"P6\n40 30\n255\n";
const PPM_TOTAL_BYTES: usize = PPM_HEADER.len() + PHOTO_W * PHOTO_H * 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CameraFilter {
    Normal,
    Mono,
    Warm,
    Cool,
}

impl CameraFilter {
    pub fn next(self) -> Self {
        match self {
            Self::Normal => Self::Mono,
            Self::Mono => Self::Warm,
            Self::Warm => Self::Cool,
            Self::Cool => Self::Normal,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "NORM",
            Self::Mono => "MONO",
            Self::Warm => "WARM",
            Self::Cool => "COOL",
        }
    }
}

#[derive(Clone, Copy)]
pub struct CameraInfo {
    pub sensor_name: &'static str,
    pub i2c_addr: u8,
    #[allow(dead_code)]
    pub chip_id: u16,
    pub hw_ready: bool,
    pub width: u16,
    pub height: u16,
    pub exposure: i8, // -2 .. +2 EV
    pub zoom_2x: bool,
    pub filter: CameraFilter,
    pub photos_taken: u32,
}

impl CameraInfo {
    const fn default_sim() -> Self {
        Self {
            sensor_name: "Preview Sim",
            i2c_addr: 0,
            chip_id: 0,
            hw_ready: false,
            width: 640,
            height: 480,
            exposure: 0,
            zoom_2x: false,
            filter: CameraFilter::Normal,
            photos_taken: 0,
        }
    }
}

static CAM: Mutex<CameraInfo> = Mutex::new(CameraInfo::default_sim());

/// Probe the I2C0 SCCB bus for SC2336 (0x30) or OV5647 (0x36) on ESP32-P4-Function-EV.
#[cfg(feature = "drv-camera-p4")]
pub fn init() -> Result<CameraInfo, &'static str> {
    use crate::drivers::i2c_bus;
    use esp_hal::delay::Delay;

    // 1. Probe SmartSens SC2336 (standard 2MP MIPI-CSI sensor on ESP32-P4-Function-EV, addr 0x30).
    // Chip ID registers: 0x3107 (high = 0xCB), 0x3108 (low = 0x3A).
    if read_reg16_be(0x30, 0x3107) == Some(0xCB3A) {
        // Soft reset & basic wake-up (reg 0x0103 = 0x01, then reg 0x0100 = 0x01 streaming).
        let _ = i2c_bus::write(0x30, &[0x01, 0x03, 0x01]);
        Delay::new().delay_millis(10);
        let _ = i2c_bus::write(0x30, &[0x01, 0x00, 0x01]);
        let info = CameraInfo {
            sensor_name: "SC2336 MIPI-CSI",
            i2c_addr: 0x30,
            chip_id: 0xCB3A,
            hw_ready: true,
            width: 1024,
            height: 600,
            exposure: 0,
            zoom_2x: false,
            filter: CameraFilter::Normal,
            photos_taken: 0,
        };
        CAM.with(|c| *c = info);
        return Ok(info);
    }

    // 2. Probe OmniVision OV5647 (Raspberry Pi v1.3 / P4-EV alternate module, addr 0x36).
    // Chip ID registers: 0x300A (0x56), 0x300B (0x47).
    if read_reg16_be(0x36, 0x300A) == Some(0x5647) {
        let _ = i2c_bus::write(0x36, &[0x01, 0x00, 0x01]);
        let info = CameraInfo {
            sensor_name: "OV5647 MIPI-CSI",
            i2c_addr: 0x36,
            chip_id: 0x5647,
            hw_ready: true,
            width: 800,
            height: 640,
            exposure: 0,
            zoom_2x: false,
            filter: CameraFilter::Normal,
            photos_taken: 0,
        };
        CAM.with(|c| *c = info);
        return Ok(info);
    }

    Err("no SC2336/OV5647 sensor detected on I2C0")
}

#[cfg(feature = "drv-camera-p4")]
fn read_reg16_be(addr: u8, reg: u16) -> Option<u16> {
    use crate::drivers::i2c_bus;
    let hi_cmd = [(reg >> 8) as u8, (reg & 0xFF) as u8];
    let lo_reg = reg.wrapping_add(1);
    let lo_cmd = [(lo_reg >> 8) as u8, (lo_reg & 0xFF) as u8];
    let mut hi = [0u8; 1];
    let mut lo = [0u8; 1];
    i2c_bus::write_read(addr, &hi_cmd, &mut hi).ok()?;
    i2c_bus::write_read(addr, &lo_cmd, &mut lo).ok()?;
    Some(((hi[0] as u16) << 8) | (lo[0] as u16))
}

pub fn info() -> CameraInfo {
    CAM.with(|c| *c)
}

pub fn adjust_exposure(delta: i8) -> i8 {
    CAM.with(|c| {
        c.exposure = (c.exposure + delta).clamp(-2, 2);
        c.exposure
    })
}

pub fn toggle_zoom() -> bool {
    CAM.with(|c| {
        c.zoom_2x = !c.zoom_2x;
        c.zoom_2x
    })
}

pub fn cycle_filter() -> CameraFilter {
    CAM.with(|c| {
        c.filter = c.filter.next();
        c.filter
    })
}

struct PhotoCache {
    flash_checked: bool,
    has_photo: bool,
    bytes: usize,
    pixels: Vec<u16>,
}

static PHOTO_CACHE: Mutex<PhotoCache> = Mutex::new(PhotoCache {
    flash_checked: false,
    has_photo: false,
    bytes: 0,
    pixels: Vec::new(),
});

#[inline]
pub const fn rgb565_u16(r: u8, g: u8, b: u8) -> u16 {
    (((r as u16) & 0xF8) << 8) | (((g as u16) & 0xFC) << 3) | ((b as u16) >> 3)
}

/// Apply exposure shift and color filter to an RGB triplet (`Normal`, `Mono`, `Warm`, `Cool`).
pub fn grade_rgb(mut r: i32, mut g: i32, mut b: i32, exposure: i8, filter: CameraFilter) -> (u8, u8, u8) {
    let ev_shift = (exposure as i32) * 18;
    r += ev_shift;
    g += ev_shift;
    b += ev_shift;
    match filter {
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
    (
        r.clamp(0, 255) as u8,
        g.clamp(0, 255) as u8,
        b.clamp(0, 255) as u8,
    )
}

/// Sample one Bayer RAW8 quad from a MIPI-CSI frame with active 2x zoom crop & grading.
pub fn sample_bayer_rgb(
    raw: &[u8],
    src_w: usize,
    src_h: usize,
    dx: usize,
    dy: usize,
    dst_w: usize,
    dst_h: usize,
    cam: CameraInfo,
) -> (u8, u8, u8) {
    let (x_off, y_off, span_w, span_h) = if cam.zoom_2x {
        (src_w / 4, src_h / 4, src_w / 2, src_h / 2)
    } else {
        (0, 0, src_w, src_h)
    };
    let sx = (x_off + (dx * span_w) / dst_w.max(1)).min(src_w.saturating_sub(2)) & !1;
    let sy = (y_off + (dy * span_h) / dst_h.max(1)).min(src_h.saturating_sub(2)) & !1;
    let row0 = sy * src_w;
    let row1 = (sy + 1) * src_w;
    if row1 + sx + 1 >= raw.len() {
        return (0, 0, 0);
    }
    let b0 = raw[row0 + sx] as i32;
    let g0 = raw[row0 + sx + 1] as i32;
    let g1 = raw[row1 + sx] as i32;
    let r0 = raw[row1 + sx + 1] as i32;
    grade_rgb(r0, (g0 + g1) >> 1, b0, cam.exposure, cam.filter)
}

/// Render one graded synthetic camera pixel (used on boards without CSI hardware).
pub fn synthetic_rgb(x: usize, y: usize, w: usize, h: usize, phase: i32, cam: CameraInfo) -> (u8, u8, u8) {
    let nx = (x * 100) / w.max(1);
    let ny = (y * 100) / h.max(1);
    let zoom_boost = if cam.zoom_2x { 22 } else { 0 };
    let r = 26 + (ny as i32 * 70) / 100 + zoom_boost;
    let g = 38 + (nx as i32 * 85) / 100 + ((phase * 3) & 31);
    let b = 64 + ((nx + ny) as i32 * 90) / 200;
    grade_rgb(r, g, b, cam.exposure, cam.filter)
}

fn ensure_photo_loaded(cache: &mut PhotoCache) {
    if cache.flash_checked {
        return;
    }
    cache.flash_checked = true;
    let mut raw = vec![0u8; storage::MAX_FILE_SIZE];
    if let Ok(n) = storage::read(PHOTO_FILE, &mut raw) {
        if n >= PPM_TOTAL_BYTES && raw.starts_with(PPM_HEADER) {
            let body = &raw[PPM_HEADER.len()..PPM_TOTAL_BYTES];
            let mut px = Vec::with_capacity(PHOTO_W * PHOTO_H);
            for rgb in body.chunks_exact(3) {
                px.push(rgb565_u16(rgb[0], rgb[1], rgb[2]));
            }
            cache.pixels = px;
            cache.bytes = n;
            cache.has_photo = true;
        }
    }
}

/// Capture the active sensor (or preview) frame, grade it, and save `/home/photo.ppm`.
pub fn capture_photo() -> Result<(u32, usize), &'static str> {
    let info_snap = info();
    let mut ppm = Vec::with_capacity(PPM_TOTAL_BYTES);
    ppm.extend_from_slice(PPM_HEADER);
    let mut thumb = Vec::with_capacity(PHOTO_W * PHOTO_H);

    #[cfg(feature = "drv-camera-p4")]
    let hw_frame = if info_snap.hw_ready {
        crate::drivers::cam_csi::capture_raw8().ok()
    } else {
        None
    };

    let phase = ((info_snap.photos_taken as i32) * 5) % 24;
    for y in 0..PHOTO_H {
        for x in 0..PHOTO_W {
            #[cfg(feature = "drv-camera-p4")]
            let (r, g, b) = if let Some(ref raw) = hw_frame {
                sample_bayer_rgb(
                    raw,
                    crate::drivers::cam_csi::WIDTH as usize,
                    crate::drivers::cam_csi::HEIGHT as usize,
                    x,
                    y,
                    PHOTO_W,
                    PHOTO_H,
                    info_snap,
                )
            } else {
                synthetic_rgb(x, y, PHOTO_W, PHOTO_H, phase, info_snap)
            };
            #[cfg(not(feature = "drv-camera-p4"))]
            let (r, g, b) = synthetic_rgb(x, y, PHOTO_W, PHOTO_H, phase, info_snap);

            ppm.push(r);
            ppm.push(g);
            ppm.push(b);
            thumb.push(rgb565_u16(r, g, b));
        }
    }

    storage::write(PHOTO_FILE, &ppm)?;
    PHOTO_CACHE.with(|cache| {
        cache.flash_checked = true;
        cache.has_photo = true;
        cache.bytes = ppm.len();
        cache.pixels = thumb;
    });
    let count = CAM.with(|c| {
        c.photos_taken = c.photos_taken.saturating_add(1);
        c.photos_taken
    });
    Ok((count, ppm.len()))
}

/// Delete the saved `/home/photo.ppm` snapshot and clear the RAM thumbnail cache.
pub fn clear_photo() -> Result<(), &'static str> {
    PHOTO_CACHE.with(|cache| {
        cache.flash_checked = true;
        cache.has_photo = false;
        cache.bytes = 0;
        cache.pixels.clear();
    });
    storage::remove(PHOTO_FILE)
}

/// Return `(has_photo, byte_size)` without doing Flash I/O after first check.
pub fn photo_status() -> (bool, usize) {
    PHOTO_CACHE.with(|cache| {
        ensure_photo_loaded(cache);
        (cache.has_photo, cache.bytes)
    })
}

/// Access the cached `PHOTO_W x PHOTO_H` RGB565 thumbnail slice for `<NativeView provider="photo" />`.
pub fn with_photo<R>(f: impl FnOnce(Option<&[u16]>) -> R) -> R {
    PHOTO_CACHE.with(|cache| {
        ensure_photo_loaded(cache);
        if cache.has_photo && cache.pixels.len() == PHOTO_W * PHOTO_H {
            f(Some(&cache.pixels))
        } else {
            f(None)
        }
    })
}
