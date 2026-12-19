//! Google Maps OS service (`map:*`, `{map_place}`, `{map_coords}`, `{map_zoom}`,
//! `{map_layer}`, `{map_route}`, `{map_dist}`, `{map_eta}`, `{map_tile}`, `{map_search}`)
//! and native live Google Maps tile + vector renderer (`<NativeView provider="map" />`).
//!
//! - **Online Place Search**: When Ethernet or Wi-Fi is online, `map:go:<query>` and
//!   `map:route:<query>` query OpenStreetMap Nominatim over HTTPS TLS 1.3 to geocode
//!   any real-world address, street, POI, or city worldwide. Falls back to quick presets
//!   when offline.
//! - **Live Google Maps Tiles**: Fetches real 256x256 PNG tiles from
//!   `mt1.google.com/vt/lyrs=m|r|h&hl=vi&x=...&y=...&z=...`, decodes in PSRAM via
//!   `miniz_oxide`, caches up to 6 tiles (LRU), and blits with exact Web Mercator
//!   alignment over an instant 60 FPS offline vector backdrop.

use core::fmt::Write;
#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
use core::sync::atomic::{AtomicBool, Ordering};

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
use alloc::string::String;
#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
use alloc::vec::Vec;

use crate::kernel::app_vm;
use crate::kernel::sync::Mutex;

use super::OsService;

const MAX_PLACE_NAME: usize = 48;

#[derive(Clone, Copy)]
struct PresetPlace {
    key: &'static str,
    name: &'static str,
    lat_e5: i32,
    lon_e5: i32,
}

/// Offline fallback presets used when the board has no Ethernet/Wi-Fi link.
const PRESETS: &[PresetPlace] = &[
    PresetPlace { key: "hanoi", name: "Hoan Kiem, Hanoi", lat_e5: 2_102_850, lon_e5: 10_585_420 },
    PresetPlace { key: "saigon", name: "Ben Thanh, HCMC", lat_e5: 1_077_250, lon_e5: 10_669_800 },
    PresetPlace { key: "danang", name: "Dragon Bridge, Da Nang", lat_e5: 1_606_110, lon_e5: 10_822_750 },
    PresetPlace { key: "hue", name: "Imperial City, Hue", lat_e5: 1_646_980, lon_e5: 10_757_840 },
    PresetPlace { key: "hoian", name: "Hoi An Ancient Town", lat_e5: 1_588_010, lon_e5: 10_833_800 },
    PresetPlace { key: "nhatrang", name: "Tran Phu, Nha Trang", lat_e5: 1_223_880, lon_e5: 10_919_670 },
    PresetPlace { key: "phuquoc", name: "Duong Dong, Phu Quoc", lat_e5: 1_021_870, lon_e5: 10_395_850 },
    PresetPlace { key: "dalat", name: "Xuan Huong, Da Lat", lat_e5: 1_194_040, lon_e5: 10_843_830 },
    PresetPlace { key: "tokyo", name: "Shibuya, Tokyo", lat_e5: 3_565_950, lon_e5: 13_970_040 },
    PresetPlace { key: "singapore", name: "Marina Bay, Singapore", lat_e5: 128_340, lon_e5: 10_386_070 },
    PresetPlace { key: "sf", name: "Golden Gate, SF", lat_e5: 3_781_990, lon_e5: -12_247_830 },
];

#[derive(Clone, Copy)]
struct DynPlace {
    name: [u8; MAX_PLACE_NAME],
    name_len: u8,
    lat_e5: i32,
    lon_e5: i32,
}

impl DynPlace {
    const fn from_preset(p: PresetPlace) -> Self {
        let mut buf = [0u8; MAX_PLACE_NAME];
        let b = p.name.as_bytes();
        let len = if b.len() < MAX_PLACE_NAME { b.len() } else { MAX_PLACE_NAME };
        let mut i = 0;
        while i < len {
            buf[i] = b[i];
            i += 1;
        }
        Self {
            name: buf,
            name_len: len as u8,
            lat_e5: p.lat_e5,
            lon_e5: p.lon_e5,
        }
    }

    #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
    fn from_parts(name_s: &str, lat_e5: i32, lon_e5: i32, fallback: &str) -> Self {
        fn fold_into(src: &str, buf: &mut [u8; MAX_PLACE_NAME]) -> usize {
            let mut len = 0usize;
            for ch in src.chars() {
                if len >= MAX_PLACE_NAME {
                    break;
                }
                let mapped = ascii_fold(ch);
                if (0x20..=0x7E).contains(&mapped) {
                    buf[len] = mapped;
                    len += 1;
                }
            }
            while len > 0 && buf[len - 1] == b' ' {
                len -= 1;
            }
            len
        }
        let mut buf = [0u8; MAX_PLACE_NAME];
        let mut len = fold_into(name_s, &mut buf);
        if len == 0 && !fallback.is_empty() {
            len = fold_into(fallback, &mut buf);
        }
        Self {
            name: buf,
            name_len: len as u8,
            lat_e5,
            lon_e5,
        }
    }

    fn name_str(&self) -> &str {
        let n = (self.name_len as usize).min(MAX_PLACE_NAME);
        core::str::from_utf8(&self.name[..n]).unwrap_or("Pinned Place")
    }
}

/// Fold common Vietnamese / Latin accented characters to clean ASCII for the 8x16 HUD font.
#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn ascii_fold(ch: char) -> u8 {
    if ch.is_ascii() {
        return ch as u8;
    }
    match ch {
        'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' => b'a',
        'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ẳ' | 'Ẵ' | 'Ặ' | 'Â' | 'Ầ' | 'Ấ' | 'Ẩ' | 'Ẫ' | 'Ậ' => b'A',
        'đ' => b'd',
        'Đ' => b'D',
        'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => b'e',
        'È' | 'É' | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' => b'E',
        'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => b'i',
        'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' => b'I',
        'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở' | 'ỡ' | 'ợ' => b'o',
        'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố' | 'Ổ' | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ờ' | 'Ớ' | 'Ở' | 'Ỡ' | 'Ợ' => b'O',
        'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => b'u',
        'Ù' | 'Ú' | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' => b'U',
        'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => b'y',
        'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' => b'Y',
        _ => b' ',
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MapLayer {
    Standard = 0,
    Roadmap = 1,
    Roads = 2,
    Night = 3,
}

impl MapLayer {
    fn next(self) -> Self {
        match self {
            Self::Standard => Self::Roadmap,
            Self::Roadmap => Self::Roads,
            Self::Roads => Self::Night,
            Self::Night => Self::Standard,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Roadmap => "Roadmap",
            Self::Roads => "Roads",
            Self::Night => "Night",
        }
    }

    #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
    fn google_lyrs(self) -> &'static str {
        match self {
            Self::Standard => "m",
            Self::Roadmap => "r",
            Self::Roads => "h",
            Self::Night => "m",
        }
    }
}

struct MapState {
    lat_e5: i32,
    lon_e5: i32,
    zoom: u8,
    layer: MapLayer,
    active: DynPlace,
    route_from: Option<DynPlace>,
    route_to: Option<DynPlace>,
    tile_status: &'static str,
    search_status: &'static str,
}

static MAP: Mutex<MapState> = Mutex::new(MapState {
    lat_e5: PRESETS[0].lat_e5,
    lon_e5: PRESETS[0].lon_e5,
    zoom: 13,
    layer: MapLayer::Standard,
    active: DynPlace::from_preset(PRESETS[0]),
    route_from: None,
    route_to: None,
    tile_status: "Offline",
    search_status: "Ready",
});

// ── Google Maps 256x256 PNG Tile Cache & Async HTTP Fetchers ──────────────────

#[cfg(all(feature = "chip-esp32p4", any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3")))]
const MAX_CACHED_TILES: usize = 18;
#[cfg(all(not(feature = "chip-esp32p4"), any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3")))]
const MAX_CACHED_TILES: usize = 12;

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
#[derive(Clone, Copy, PartialEq, Eq)]
struct TileKey {
    x: i32,
    y: i32,
    z: u8,
    layer: u8,
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
struct CachedTile {
    key: TileKey,
    last_used: u32,
    pixels: Vec<u16>,
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
const MAX_FAILED_TILES: usize = 8;
#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
const TILE_RETRY_BACKOFF_MS: u64 = 8_000;

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
struct TileStore {
    tiles: Vec<CachedTile>,
    tick: u32,
    failed: [Option<(TileKey, u64)>; MAX_FAILED_TILES],
    failed_cursor: usize,
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
impl TileStore {
    fn is_backed_off(&self, key: TileKey, now_ms: u64) -> bool {
        self.failed.iter().any(|slot| {
            matches!(slot, Some((k, at)) if *k == key && now_ms.saturating_sub(*at) < TILE_RETRY_BACKOFF_MS)
        })
    }

    fn record_failure(&mut self, key: TileKey, now_ms: u64) {
        if let Some(slot) = self
            .failed
            .iter_mut()
            .find(|slot| matches!(slot, Some((k, _)) if *k == key))
        {
            *slot = Some((key, now_ms));
            return;
        }
        let idx = self.failed_cursor % MAX_FAILED_TILES;
        self.failed[idx] = Some((key, now_ms));
        self.failed_cursor = (idx + 1) % MAX_FAILED_TILES;
    }

    fn clear_failure(&mut self, key: TileKey) {
        for slot in &mut self.failed {
            if matches!(slot, Some((k, _)) if *k == key) {
                *slot = None;
            }
        }
    }

    fn clear_failures(&mut self) {
        self.failed = [None; MAX_FAILED_TILES];
        self.failed_cursor = 0;
    }
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
static TILE_STORE: Mutex<TileStore> = Mutex::new(TileStore {
    tiles: Vec::new(),
    tick: 0,
    failed: [None; MAX_FAILED_TILES],
    failed_cursor: 0,
});

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
static TILE_FETCH_BUSY: AtomicBool = AtomicBool::new(false);
#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
static GEO_FETCH_BUSY: AtomicBool = AtomicBool::new(false);

fn mark_ui_dirty() {
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

// ── Pure no_std Web Mercator Projection ───────────────────────────────────────

#[cfg(feature = "has-display")]
fn sin_rad(x: f64) -> f64 {
    let x2 = x * x;
    x * (1.0 - x2 * (1.0 / 6.0 - x2 * (1.0 / 120.0 - x2 * (1.0 / 5040.0 - x2 / 362880.0))))
}

fn cos_rad(x: f64) -> f64 {
    let x2 = x * x;
    1.0 - x2 * (0.5 - x2 * (1.0 / 24.0 - x2 * (1.0 / 720.0 - x2 / 40320.0)))
}

#[cfg(feature = "has-display")]
fn ln_f64(mut x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    const LN2: f64 = 0.693_147_180_559_945_3;
    let mut k = 0i32;
    while x > 1.414_213_56 {
        x *= 0.5;
        k += 1;
    }
    while x < 0.707_106_78 {
        x *= 2.0;
        k -= 1;
    }
    let t = (x - 1.0) / (x + 1.0);
    let t2 = t * t;
    let poly = 2.0 * t * (1.0 + t2 * (1.0 / 3.0 + t2 * (1.0 / 5.0 + t2 * (1.0 / 7.0 + t2 / 9.0))));
    poly + (k as f64) * LN2
}

#[cfg(feature = "has-display")]
fn lat_lon_to_world_px(lat_e5: i32, lon_e5: i32, zoom: u8) -> (i64, i64) {
    const PI: f64 = 3.141_592_653_589_793;
    let scale = (256u64 << (zoom.clamp(3, 17) as u32)) as f64;
    let lon = (lon_e5 as f64) * 1e-5;
    let lat = ((lat_e5 as f64) * 1e-5).clamp(-85.05, 85.05);
    let lat_rad = lat * (PI / 180.0);
    let s = sin_rad(lat_rad);
    let c = cos_rad(lat_rad).max(1e-6);
    let merc = ln_f64((s + 1.0) / c);
    let wx = ((lon + 180.0) / 360.0) * scale;
    let wy = (0.5 - merc / (2.0 * PI)) * scale;
    (wx as i64, wy as i64)
}

// ── Minimal no_std PNG Decoder (Google Maps 256x256 RGB565) ───────────────────

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = (a as i32) + (b as i32) - (c as i32);
    let pa = (p - a as i32).abs();
    let pb = (p - b as i32).abs();
    let pc = (p - c as i32).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
const TRANSPARENT_565: u16 = 0x0001;

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
#[inline]
fn pack_rgb565(r: u8, g: u8, b: u8, night: bool) -> u16 {
    let (r, g, b) = if night {
        let nr = 255u8.saturating_sub(r).saturating_mul(7) / 10;
        let ng = 255u8.saturating_sub(g).saturating_mul(75) / 100;
        let nb = 255u8.saturating_sub(b).saturating_mul(88) / 100;
        (nr.max(20), ng.max(24), nb.max(32))
    } else {
        (r, g, b)
    };
    (((r as u16) & 0xF8) << 8) | (((g as u16) & 0xFC) << 3) | ((b as u16) >> 3)
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
#[inline]
fn pack_pixel_565(
    r: u8,
    g: u8,
    b: u8,
    alpha: u8,
    night: bool,
    overlay: bool,
    transparent_fill: u16,
) -> u16 {
    if alpha < 128 {
        return transparent_fill;
    }
    let px = pack_rgb565(r, g, b, night);
    if overlay && px == TRANSPARENT_565 {
        0x0000
    } else {
        px
    }
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn decode_png_256(data: &[u8], layer: MapLayer) -> Option<Vec<u16>> {
    const SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    if data.len() < 33 || data[..8] != SIG {
        return None;
    }

    let night = layer == MapLayer::Night;
    let overlay = layer == MapLayer::Roads;
    let transparent_fill = match layer {
        MapLayer::Standard => pack_rgb565(236, 234, 226, false),
        MapLayer::Roadmap => pack_rgb565(242, 241, 236, false),
        MapLayer::Roads => TRANSPARENT_565,
        MapLayer::Night => pack_rgb565(236, 234, 226, true),
    };

    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut color_type = 0u8;
    let mut palette_rgb = [(0u8, 0u8, 0u8); 256];
    let mut palette_alpha = [255u8; 256];
    let mut has_plte = false;
    let mut idat: Vec<u8> = Vec::new();

    while pos + 12 <= data.len() {
        let len = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let ctype = &data[pos + 4..pos + 8];
        let payload_start = pos + 8;
        let payload_end = payload_start.checked_add(len)?;
        let next_pos = payload_end.checked_add(4)?;
        if next_pos > data.len() {
            break;
        }
        let payload = &data[payload_start..payload_end];

        if ctype == b"IHDR" && payload.len() >= 13 {
            width = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
            height = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
            let bit_depth = payload[8];
            color_type = payload[9];
            let interlace = payload[12];
            if width != 256 || height != 256 || bit_depth != 8 || interlace != 0 {
                return None;
            }
        } else if ctype == b"PLTE" {
            let entries = (payload.len() / 3).min(256);
            for i in 0..entries {
                palette_rgb[i] = (payload[i * 3], payload[i * 3 + 1], payload[i * 3 + 2]);
            }
            has_plte = true;
        } else if ctype == b"tRNS" {
            for (i, &a) in payload.iter().take(256).enumerate() {
                palette_alpha[i] = a;
            }
        } else if ctype == b"IDAT" {
            idat.extend_from_slice(payload);
        } else if ctype == b"IEND" {
            break;
        }
        pos = next_pos;
    }

    if width != 256 || height != 256 || idat.is_empty() {
        return None;
    }
    let bpp: usize = match color_type {
        0 => 1,
        2 => 3,
        3 if has_plte => 1,
        4 => 2,
        6 => 4,
        _ => return None,
    };

    let mut palette = [0u16; 256];
    if color_type == 3 {
        for i in 0..256 {
            let (r, g, b) = palette_rgb[i];
            palette[i] = pack_pixel_565(r, g, b, palette_alpha[i], night, overlay, transparent_fill);
        }
    }

    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&idat).ok()?;
    let stride = 256 * bpp;
    if raw.len() < 256 * (stride + 1) {
        return None;
    }

    let mut out = alloc::vec![0u16; 256 * 256];
    let mut prev = alloc::vec![0u8; stride];
    let mut cur = alloc::vec![0u8; stride];

    for y in 0..256usize {
        let row_in = &raw[y * (stride + 1)..(y + 1) * (stride + 1)];
        let filter = row_in[0];
        let src = &row_in[1..];
        for i in 0..stride {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            cur[i] = match filter {
                0 => src[i],
                1 => src[i].wrapping_add(a),
                2 => src[i].wrapping_add(b),
                3 => src[i].wrapping_add((((a as u16) + (b as u16)) >> 1) as u8),
                4 => src[i].wrapping_add(paeth(a, b, c)),
                _ => src[i],
            };
        }

        let dst_row = &mut out[y * 256..(y + 1) * 256];
        match color_type {
            3 => {
                for x in 0..256 {
                    dst_row[x] = palette[cur[x] as usize];
                }
            }
            2 => {
                for x in 0..256 {
                    dst_row[x] = pack_pixel_565(cur[x * 3], cur[x * 3 + 1], cur[x * 3 + 2], 255, night, overlay, transparent_fill);
                }
            }
            6 => {
                for x in 0..256 {
                    dst_row[x] = pack_pixel_565(cur[x * 4], cur[x * 4 + 1], cur[x * 4 + 2], cur[x * 4 + 3], night, overlay, transparent_fill);
                }
            }
            4 => {
                for x in 0..256 {
                    let v = cur[x * 2];
                    dst_row[x] = pack_pixel_565(v, v, v, cur[x * 2 + 1], night, overlay, transparent_fill);
                }
            }
            0 => {
                for x in 0..256 {
                    let v = cur[x];
                    dst_row[x] = pack_pixel_565(v, v, v, 255, night, overlay, transparent_fill);
                }
            }
            _ => {}
        }
        core::mem::swap(&mut prev, &mut cur);
    }

    Some(out)
}

// ── Online Nominatim Geocoder (Shared NetTransport) ──────────────────────────

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn url_encode(raw: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(raw.len() * 2);
    for &b in raw.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn scan_json_quoted(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i = i.saturating_add(2);
            continue;
        }
        if bytes[i] == b'"' {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Extract a JSON string value for `"key": "value"` (whitespace-tolerant) and unescape `\uXXXX` / `\"`.
#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn extract_json_str(text: &str, key: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'"' {
            i += 1;
            continue;
        }
        let ks = i + 1;
        let ke = scan_json_quoted(bytes, ks)?;
        i = ke + 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b':' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'"' {
                let vs = i + 1;
                let ve = scan_json_quoted(bytes, vs)?;
                i = ve + 1;
                if &text[ks..ke] == key {
                    return Some(decode_json_escapes(&text[vs..ve]));
                }
            }
        }
    }
    None
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn decode_json_escapes(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some('/') => out.push('/'),
            Some('n') | Some('r') | Some('t') => out.push(' '),
            Some('u') => {
                let mut hex = 0u32;
                let mut ok = true;
                for _ in 0..4 {
                    match chars.next().and_then(|c| c.to_digit(16)) {
                        Some(d) => hex = (hex << 4) | d,
                        None => {
                            ok = false;
                            break;
                        }
                    }
                }
                if ok {
                    if let Some(uc) = char::from_u32(hex) {
                        out.push(uc);
                    }
                }
            }
            Some(other) => out.push(other),
            None => break,
        }
    }
    out
}

/// Parse a decimal coordinate string (e.g. `"-122.478301"`) into fixed-point `1e-5` degrees.
fn parse_deg_e5(s: &str) -> Option<i32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let (neg, digits) = if let Some(r) = s.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = s.strip_prefix('+') {
        (false, r)
    } else {
        (false, s)
    };
    if digits.is_empty() {
        return None;
    }
    let (int_part, frac_part) = match digits.split_once('.') {
        Some((a, b)) => (a, b),
        None => (digits, ""),
    };
    if int_part.is_empty() || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !frac_part.is_empty() && !frac_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let deg: i64 = int_part.parse().ok()?;
    if deg > 180 {
        return None;
    }
    let mut frac: i64 = 0;
    let mut scale: i64 = 10_000;
    for b in frac_part.bytes().take(5) {
        frac += ((b - b'0') as i64) * scale;
        scale /= 10;
    }
    let val = deg * 100_000 + frac;
    if val > 18_000_000 {
        return None;
    }
    Some(if neg { -(val as i32) } else { val as i32 })
}

/// Parse `"lat, lon"` or `"lat lon"` direct coordinates (optional leading `@`) into a [`DynPlace`].
fn parse_coord_pair(raw: &str) -> Option<DynPlace> {
    let clean = raw.trim().trim_start_matches('@').trim();
    let (lat_s, lon_s) = if let Some((a, b)) = clean.split_once(',') {
        (a.trim(), b.trim())
    } else {
        let mut parts = clean.split_whitespace();
        let a = parts.next()?;
        let b = parts.next()?;
        if parts.next().is_some() || (!a.contains('.') && !b.contains('.')) {
            return None;
        }
        (a, b)
    };
    let lat_e5 = parse_deg_e5(lat_s)?;
    let lon_e5 = parse_deg_e5(lon_s)?;
    if !(-8_500_000..=8_500_000).contains(&lat_e5) || !(-18_000_000..=18_000_000).contains(&lon_e5) {
        return None;
    }
    let mut label = super::StackBuf::<MAX_PLACE_NAME>::new();
    write_coord_e5(&mut label, lat_e5, 'N', 'S');
    let _ = label.write_str(", ");
    write_coord_e5(&mut label, lon_e5, 'E', 'W');
    let bytes = label.as_str().as_bytes();
    let mut buf = [0u8; MAX_PLACE_NAME];
    let len = bytes.len().min(MAX_PLACE_NAME);
    buf[..len].copy_from_slice(&bytes[..len]);
    Some(DynPlace {
        name: buf,
        name_len: len as u8,
        lat_e5,
        lon_e5,
    })
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn parse_nominatim_place(body: &[u8], fallback_label: &str) -> Option<DynPlace> {
    let text = core::str::from_utf8(body).ok()?;
    let lat_s = extract_json_str(text, "lat")?;
    let lon_s = extract_json_str(text, "lon")?;
    let lat_e5 = parse_deg_e5(&lat_s)?;
    let lon_e5 = parse_deg_e5(&lon_s)?;
    let raw_name = extract_json_str(text, "name")
        .filter(|s| !s.is_empty())
        .or_else(|| extract_json_str(text, "display_name"))
        .unwrap_or_else(|| String::from(fallback_label));
    // Keep up to the first 2 comma-separated components so the HUD chip stays concise
    let short_name = match raw_name.find(',') {
        Some(c1) => match raw_name[c1 + 1..].find(',') {
            Some(c2) => &raw_name[..c1 + 1 + c2],
            None => raw_name.as_str(),
        },
        None => raw_name.as_str(),
    };
    let label = if short_name.trim().is_empty() {
        fallback_label
    } else {
        short_name.trim()
    };
    Some(DynPlace::from_parts(label, lat_e5, lon_e5, fallback_label))
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn resolve_fallback_or_status(query: &str, as_route: bool, err_status: &'static str) {
    if let Some(place) = find_preset(query) {
        apply_resolved_place(place, as_route);
        MAP.with(|m| m.search_status = "Preset");
    } else {
        MAP.with(|m| m.search_status = err_status);
    }
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn spawn_online_search(query: &str, as_route: bool) -> &'static str {
    if GEO_FETCH_BUSY.swap(true, Ordering::AcqRel) {
        return "Search already in progress";
    }
    let q_owned = String::from(query);
    let encoded = url_encode(query);
    let path = alloc::format!("/search?q={}&format=json&limit=1&accept-language=en", encoded);
    MAP.with(|m| m.search_status = "Searching...");
    mark_ui_dirty();

    let _ = crate::kernel::executor::spawn("map-geo", async move {
        // Wait briefly for any active tile or HTTP transfer before claiming the shared HTTP mailbox.
        let mut transport = None;
        for _ in 0..80 {
            if !super::net::any_online() {
                break;
            }
            if !TILE_FETCH_BUSY.load(Ordering::Acquire) {
                if let Some(t) = super::net::dispatch_http_get("nominatim.openstreetmap.org", 443, &path, true) {
                    transport = Some(t);
                    break;
                }
            }
            crate::kernel::time::sleep_ms(50).await;
        }

        let Some(transport) = transport else {
            let st = if super::net::any_online() { "HTTP busy" } else { "Offline" };
            resolve_fallback_or_status(&q_owned, as_route, st);
            GEO_FETCH_BUSY.store(false, Ordering::Release);
            mark_ui_dirty();
            return;
        };

        for _ in 0..360 {
            crate::kernel::time::sleep_ms(50).await;
            if let Some(res) = super::net::poll_http(transport) {
                match res {
                    Ok(body) => {
                        if let Some(place) = parse_nominatim_place(&body, &q_owned) {
                            apply_resolved_place(place, as_route);
                            crate::kprintln!(
                                "map: online search '{}' -> {} ({}, {})",
                                q_owned,
                                place.name_str(),
                                place.lat_e5,
                                place.lon_e5
                            );
                        } else {
                            resolve_fallback_or_status(&q_owned, as_route, "Not found");
                            crate::kprintln!("map: online search '{}' returned 0 results", q_owned);
                        }
                    }
                    Err(e) => {
                        resolve_fallback_or_status(&q_owned, as_route, "Search err");
                        crate::kprintln!("map: online search '{}' failed: {}", q_owned, e);
                    }
                }
                GEO_FETCH_BUSY.store(false, Ordering::Release);
                mark_ui_dirty();
                return;
            }
        }
        resolve_fallback_or_status(&q_owned, as_route, "Timeout");
        GEO_FETCH_BUSY.store(false, Ordering::Release);
        mark_ui_dirty();
    });
    if as_route {
        "Searching destination online..."
    } else {
        "Searching place online..."
    }
}

/// Wrap longitude fixed-point (`1e-5` deg) continuously across the `±180°` antimeridian.
fn wrap_lon_e5(mut lon: i64) -> i32 {
    while lon > 18_000_000 {
        lon -= 36_000_000;
    }
    while lon < -18_000_000 {
        lon += 36_000_000;
    }
    lon as i32
}

fn apply_resolved_place(place: DynPlace, as_route: bool) {
    MAP.with(|m| {
        if as_route {
            let from = m.active;
            let dlon = wrap_lon_e5(place.lon_e5 as i64 - from.lon_e5 as i64) as i64;
            m.route_from = Some(from);
            m.route_to = Some(place);
            m.lat_e5 = (from.lat_e5 + place.lat_e5) / 2;
            m.lon_e5 = wrap_lon_e5(from.lon_e5 as i64 + dlon / 2);
            let km = distance_km(from.lat_e5, from.lon_e5, place.lat_e5, place.lon_e5);
            m.zoom = if km > 1500 {
                5
            } else if km > 400 {
                7
            } else if km > 80 {
                9
            } else if km > 15 {
                11
            } else {
                13
            };
            m.search_status = "Route ready";
        } else {
            m.active = place;
            m.lat_e5 = place.lat_e5;
            m.lon_e5 = place.lon_e5;
            if m.zoom < 12 {
                m.zoom = 14;
            }
            m.search_status = "Found";
        }
    });
    #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
    TILE_STORE.with(|st| st.clear_failures());
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn maybe_spawn_tile_fetch(key: TileKey, layer: MapLayer) {
    if GEO_FETCH_BUSY.load(Ordering::Acquire) {
        return;
    }
    if !super::net::any_online() {
        MAP.with(|m| m.tile_status = "Offline");
        return;
    }
    let now_ms = crate::kernel::time::millis();
    let skip = TILE_STORE.with(|st| {
        st.tiles.iter().any(|t| t.key == key) || st.is_backed_off(key, now_ms)
    });
    if skip {
        return;
    }
    if TILE_FETCH_BUSY.swap(true, Ordering::AcqRel) {
        return;
    }

    let path = alloc::format!(
        "/vt/lyrs={}&hl=vi&x={}&y={}&z={}",
        layer.google_lyrs(),
        key.x,
        key.y,
        key.z
    );

    let Some(transport) = super::net::dispatch_http_get("mt1.google.com", 80, &path, false) else {
        TILE_FETCH_BUSY.store(false, Ordering::Release);
        return;
    };

    MAP.with(|m| m.tile_status = "Loading...");
    let _ = crate::kernel::executor::spawn("map-tile", async move {
        for _ in 0..240 {
            crate::kernel::time::sleep_ms(50).await;
            if let Some(res) = super::net::poll_http(transport) {
                match res {
                    Ok(body) => {
                        if let Some(pixels) = decode_png_256(&body, layer) {
                            TILE_STORE.with(|st| {
                                st.tick = st.tick.wrapping_add(1);
                                let tick = st.tick;
                                if let Some(existing) = st.tiles.iter_mut().find(|t| t.key == key) {
                                    existing.pixels = pixels;
                                    existing.last_used = tick;
                                } else {
                                    if st.tiles.len() >= MAX_CACHED_TILES {
                                        if let Some((evict_idx, _)) = st
                                            .tiles
                                            .iter()
                                            .enumerate()
                                            .min_by_key(|(_, t)| t.last_used)
                                        {
                                            st.tiles.remove(evict_idx);
                                        }
                                    }
                                    st.tiles.push(CachedTile {
                                        key,
                                        last_used: tick,
                                        pixels,
                                    });
                                }
                                st.clear_failure(key);
                            });
                            MAP.with(|m| m.tile_status = "Live");
                        } else {
                            let now_ms = crate::kernel::time::millis();
                            TILE_STORE.with(|st| st.record_failure(key, now_ms));
                            MAP.with(|m| m.tile_status = "Decode err");
                        }
                    }
                    Err(_) => {
                        let now_ms = crate::kernel::time::millis();
                        TILE_STORE.with(|st| st.record_failure(key, now_ms));
                        MAP.with(|m| m.tile_status = "Retry");
                    }
                }
                TILE_FETCH_BUSY.store(false, Ordering::Release);
                mark_ui_dirty();
                return;
            }
        }
        let now_ms = crate::kernel::time::millis();
        TILE_STORE.with(|st| st.record_failure(key, now_ms));
        MAP.with(|m| m.tile_status = "Timeout");
        TILE_FETCH_BUSY.store(false, Ordering::Release);
        mark_ui_dirty();
    });
}

// ── Offline Preset Fallback, Distance & Formatting ────────────────────────────

fn find_preset(query: &str) -> Option<DynPlace> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    let mut ql = [0u8; 32];
    let qlen = q.len().min(ql.len());
    for (i, &b) in q.as_bytes()[..qlen].iter().enumerate() {
        ql[i] = b.to_ascii_lowercase();
    }
    let q_low = core::str::from_utf8(&ql[..qlen]).unwrap_or("");

    for p in PRESETS {
        if p.key == q_low {
            return Some(DynPlace::from_preset(*p));
        }
    }
    if q_low.contains("hcm") || q_low.contains("ho chi minh") || q_low.contains("sai gon") {
        return Some(DynPlace::from_preset(PRESETS[1]));
    }
    if q_low.contains("ha noi") {
        return Some(DynPlace::from_preset(PRESETS[0]));
    }
    if q_low.contains("da nang") {
        return Some(DynPlace::from_preset(PRESETS[2]));
    }
    if q_low.contains("hoi an") {
        return Some(DynPlace::from_preset(PRESETS[4]));
    }
    if q_low.contains("nha trang") {
        return Some(DynPlace::from_preset(PRESETS[5]));
    }
    if q_low.contains("phu quoc") {
        return Some(DynPlace::from_preset(PRESETS[6]));
    }
    if q_low.contains("da lat") {
        return Some(DynPlace::from_preset(PRESETS[7]));
    }
    if q_low.contains("san francisco") || q_low.contains("golden gate") {
        return Some(DynPlace::from_preset(PRESETS[10]));
    }
    for p in PRESETS {
        let mut nl = [0u8; 32];
        let nlen = p.name.len().min(nl.len());
        for (j, &b) in p.name.as_bytes()[..nlen].iter().enumerate() {
            nl[j] = b.to_ascii_lowercase();
        }
        let n_low = core::str::from_utf8(&nl[..nlen]).unwrap_or("");
        if n_low.contains(q_low) || p.key.contains(q_low) {
            return Some(DynPlace::from_preset(*p));
        }
    }
    None
}

fn distance_km(lat1: i32, lon1: i32, lat2: i32, lon2: i32) -> u32 {
    const PI: f64 = 3.141_592_653_589_793;
    let dlat = (lat1 - lat2).unsigned_abs() as u64;
    let dlon_raw = (lon1 - lon2).unsigned_abs() as u64;
    let dlon = dlon_raw.min(36_000_000u64.saturating_sub(dlon_raw));
    let mid_lat_rad = (((lat1 as i64 + lat2 as i64) as f64) * 0.5e-5).clamp(-85.0, 85.0) * (PI / 180.0);
    let lon_m_per_e5 = ((1113.2 * cos_rad(mid_lat_rad).clamp(0.05, 1.0)) + 0.5) as u64;
    let dy_m = (dlat * 1111) / 1000;
    let dx_m = (dlon * lon_m_per_e5) / 1000;
    let dist_m = isqrt64(dx_m * dx_m + dy_m * dy_m);
    ((dist_m + 500) / 1000) as u32
}

fn isqrt64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = (x + 1) >> 1;
    while y < x {
        x = y;
        y = (x + n / x) >> 1;
    }
    x
}

fn pan_step_e5(zoom: u8) -> i32 {
    let shift = 17u8.saturating_sub(zoom.clamp(3, 17)).min(12);
    120i32 << (shift as u32)
}

fn write_coord_e5(out: &mut dyn Write, val_e5: i32, pos: char, neg: char) {
    let dir = if val_e5 >= 0 { pos } else { neg };
    let abs = val_e5.unsigned_abs();
    let deg = abs / 100_000;
    let frac = (abs % 100_000) / 100;
    let _ = write!(out, "{}.{:03}{}", deg, frac, dir);
}

pub struct MapService;

impl OsService for MapService {
    fn name(&self) -> &'static str {
        "map"
    }

    fn kind(&self) -> &'static str {
        "location"
    }

    fn detail(&self) -> &'static str {
        "Google Maps tiles, online search & routing"
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "map_place" => {
                let active = MAP.with(|m| m.active);
                let _ = out.write_str(active.name_str());
                true
            }
            "map_coords" => {
                let (lat, lon) = MAP.with(|m| (m.lat_e5, m.lon_e5));
                write_coord_e5(out, lat, 'N', 'S');
                let _ = out.write_str(", ");
                write_coord_e5(out, lon, 'E', 'W');
                true
            }
            "map_zoom" => {
                let z = MAP.with(|m| m.zoom);
                let _ = write!(out, "Z{}", z);
                true
            }
            "map_layer" => {
                let l = MAP.with(|m| m.layer.as_str());
                let _ = out.write_str(l);
                true
            }
            "map_tile" => {
                let st = MAP.with(|m| m.tile_status);
                let _ = out.write_str(st);
                true
            }
            "map_search" => {
                let st = MAP.with(|m| m.search_status);
                let _ = out.write_str(st);
                true
            }
            "map_route" => {
                let (f, t) = MAP.with(|m| (m.route_from, m.route_to));
                match (f, t) {
                    (Some(a), Some(b)) => {
                        let _ = write!(out, "{} -> {}", a.name_str(), b.name_str());
                    }
                    _ => {
                        let _ = out.write_str("No active route");
                    }
                }
                true
            }
            "map_dist" => {
                let (f, t) = MAP.with(|m| (m.route_from, m.route_to));
                match (f, t) {
                    (Some(a), Some(b)) => {
                        let km = distance_km(a.lat_e5, a.lon_e5, b.lat_e5, b.lon_e5);
                        let _ = write!(out, "{} km", km);
                    }
                    _ => {
                        let _ = out.write_str("-- km");
                    }
                }
                true
            }
            "map_eta" => {
                let (f, t) = MAP.with(|m| (m.route_from, m.route_to));
                match (f, t) {
                    (Some(a), Some(b)) => {
                        let km = distance_km(a.lat_e5, a.lon_e5, b.lat_e5, b.lon_e5);
                        let mins = (km * 60) / 55;
                        let h = mins / 60;
                        let m = mins % 60;
                        if h > 0 {
                            let _ = write!(out, "{}h {:02}m drive ({} km)", h, m, km);
                        } else {
                            let _ = write!(out, "{} min drive ({} km)", m.max(1), km);
                        }
                    }
                    _ => {
                        let _ = out.write_str("Search place or route");
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        fn resolve_place_cmd(arg: &str, as_route: bool) -> &'static str {
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let mut tbuf = super::StackBuf::<160>::new();
            let query = super::resolve_or_expand_arg(arg, &mut buf, &mut tbuf);
            if query.is_empty() {
                return if as_route {
                    "Enter destination address"
                } else {
                    "Enter a place or address"
                };
            }
            if let Some(place) = parse_coord_pair(query) {
                apply_resolved_place(place, as_route);
                MAP.with(|m| {
                    m.search_status = if as_route { "Route ready" } else { "Found" };
                });
                mark_ui_dirty();
                return if as_route {
                    "Route to coordinates"
                } else {
                    "Centered on coordinates"
                };
            }
            #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
            if super::net::any_online() {
                return spawn_online_search(query, as_route);
            }
            if let Some(place) = find_preset(query) {
                apply_resolved_place(place, as_route);
                mark_ui_dirty();
                return if as_route {
                    "Route calculated (offline)"
                } else {
                    "Offline preset loaded"
                };
            }
            MAP.with(|m| m.search_status = "Offline");
            if as_route {
                "Connect Wi-Fi/ETH to route online"
            } else {
                "Connect Wi-Fi/ETH to search online"
            }
        }
        if let Some(arg) = cmd.strip_prefix("go:") {
            return Some(resolve_place_cmd(arg, false));
        }
        if let Some(arg) = cmd.strip_prefix("route:") {
            return Some(resolve_place_cmd(arg, true));
        }
        match cmd {
            "zoom_in" => {
                MAP.with(|m| m.zoom = (m.zoom + 1).min(17));
                mark_ui_dirty();
                Some("Zoom in")
            }
            "zoom_out" => {
                MAP.with(|m| m.zoom = m.zoom.saturating_sub(1).max(3));
                mark_ui_dirty();
                Some("Zoom out")
            }
            "north" => {
                MAP.with(|m| m.lat_e5 = (m.lat_e5 + pan_step_e5(m.zoom)).min(8_500_000));
                mark_ui_dirty();
                None
            }
            "south" => {
                MAP.with(|m| m.lat_e5 = (m.lat_e5 - pan_step_e5(m.zoom)).max(-8_500_000));
                mark_ui_dirty();
                None
            }
            "east" => {
                MAP.with(|m| m.lon_e5 = wrap_lon_e5(m.lon_e5 as i64 + pan_step_e5(m.zoom) as i64));
                mark_ui_dirty();
                None
            }
            "west" => {
                MAP.with(|m| m.lon_e5 = wrap_lon_e5(m.lon_e5 as i64 - pan_step_e5(m.zoom) as i64));
                mark_ui_dirty();
                None
            }
            "center" => {
                MAP.with(|m| {
                    let p = m.active;
                    m.lat_e5 = p.lat_e5;
                    m.lon_e5 = p.lon_e5;
                    m.zoom = 14;
                });
                mark_ui_dirty();
                Some("Centered on active pin")
            }
            "layer" => {
                let name = MAP.with(|m| {
                    m.layer = m.layer.next();
                    m.layer.as_str()
                });
                mark_ui_dirty();
                Some(name)
            }
            "clear_route" => {
                MAP.with(|m| {
                    m.route_from = None;
                    m.route_to = None;
                });
                mark_ui_dirty();
                Some("Route cleared")
            }
            "refresh" => {
                #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
                TILE_STORE.with(|st| {
                    st.tiles.clear();
                    st.clear_failures();
                });
                mark_ui_dirty();
                Some("Refreshing Google Maps tiles...")
            }
            _ => None,
        }
    }
}

/// Handle a tap on the on-map Google Maps HUD chips (Compass recenter, Zoom +/-, Layer, Tiles).
#[cfg(feature = "has-display")]
pub fn touch_view(rect: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    let (rx, ry, rw, rh) = rect;
    let ix = rx + 6;
    let iy = ry + 6;
    let iw = rw - 12;
    let ih = rh - 12;
    if iw < 80 || ih < 80 {
        return false;
    }

    // Right-edge floating control column: Compass (N), Zoom +, Zoom -
    if x >= ix + iw - 42 && x <= ix + iw {
        if y >= iy && y < iy + 36 {
            MAP.with(|m| {
                let p = m.active;
                m.lat_e5 = p.lat_e5;
                m.lon_e5 = p.lon_e5;
                m.zoom = 14;
            });
            return true;
        }
        if ih >= 148 {
            if y >= iy + 36 && y < iy + 68 {
                MAP.with(|m| m.zoom = (m.zoom + 1).min(17));
                return true;
            }
            if y >= iy + 68 && y < iy + 100 {
                MAP.with(|m| m.zoom = m.zoom.saturating_sub(1).max(3));
                return true;
            }
        }
    }

    // Bottom-right Google Maps / Layer badge cycles map style
    if y >= iy + ih - 34 && y <= iy + ih && x >= ix + iw - 190 {
        MAP.with(|m| m.layer = m.layer.next());
        return true;
    }

    // Top-left place chip clears failed tile retries and refreshes tiles
    if y >= iy && y <= iy + 36 && x >= ix && x <= ix + 240 {
        #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
        TILE_STORE.with(|st| st.clear_failures());
        return true;
    }

    false
}

/// Pan Google Maps 1:1 in exact Web Mercator pixel space when dragging inside `<NativeView provider="map" />`.
#[cfg(feature = "has-display")]
pub fn drag_view(_rect: (i32, i32, i32, i32), step_dx: i32, step_dy: i32) -> bool {
    const PI: f64 = 3.141_592_653_589_793;
    if step_dx == 0 && step_dy == 0 {
        return false;
    }
    MAP.with(|m| {
        let scale = (256u64 << (m.zoom.clamp(3, 17) as u32)) as f64;
        let deg_e5_per_px = 36_000_000.0 / scale;
        let lat_rad = ((m.lat_e5 as f64) * 1e-5).clamp(-85.0, 85.0) * (PI / 180.0);
        let c = cos_rad(lat_rad).clamp(0.15, 1.0);
        let dlon = (step_dx as f64) * deg_e5_per_px;
        let dlat = (step_dy as f64) * deg_e5_per_px * c;
        let dlon_i = if dlon >= 0.0 {
            (dlon + 0.5) as i32
        } else {
            (dlon - 0.5) as i32
        };
        let dlat_i = if dlat >= 0.0 {
            (dlat + 0.5) as i32
        } else {
            (dlat - 0.5) as i32
        };
        m.lon_e5 = wrap_lon_e5(m.lon_e5 as i64 - dlon_i as i64);
        m.lat_e5 = (m.lat_e5 + dlat_i).clamp(-8_500_000, 8_500_000);
    });
    true
}

#[cfg(feature = "has-display")]
pub fn draw_view(
    canvas: &mut crate::gui::canvas::Canvas,
    rect: (i32, i32, i32, i32),
    _now_ms: u64,
) -> bool {
    use crate::gui::theme::rgb;

    let (rx, ry, rw, rh) = rect;
    if rw < 60 || rh < 60 {
        return false;
    }

    let (lat_e5, lon_e5, zoom, layer, active, route_from, route_to, tile_status) = MAP.with(|m| {
        (
            m.lat_e5,
            m.lon_e5,
            m.zoom,
            m.layer,
            m.active,
            m.route_from,
            m.route_to,
            m.tile_status,
        )
    });

    let (bg, water, park, block, road_minor, road_major, highway, badge_bg, badge_fg, muted_fg) =
        match layer {
            MapLayer::Standard => (
                rgb(236, 234, 226),
                rgb(165, 210, 230),
                rgb(198, 232, 194),
                rgb(224, 221, 212),
                rgb(255, 255, 255),
                rgb(255, 245, 200),
                rgb(248, 198, 86),
                rgb(28, 32, 42),
                rgb(245, 247, 250),
                rgb(100, 110, 125),
            ),
            MapLayer::Roadmap => (
                rgb(242, 241, 236),
                rgb(172, 214, 234),
                rgb(206, 236, 202),
                rgb(232, 230, 224),
                rgb(255, 255, 255),
                rgb(252, 244, 210),
                rgb(246, 194, 84),
                rgb(28, 32, 42),
                rgb(245, 247, 250),
                rgb(100, 110, 125),
            ),
            MapLayer::Roads => (
                rgb(228, 232, 236),
                rgb(168, 206, 226),
                rgb(198, 224, 196),
                rgb(218, 222, 228),
                rgb(250, 250, 252),
                rgb(252, 238, 192),
                rgb(244, 186, 78),
                rgb(26, 30, 38),
                rgb(245, 247, 250),
                rgb(108, 116, 130),
            ),
            MapLayer::Night => (
                rgb(28, 35, 46),
                rgb(18, 36, 58),
                rgb(28, 50, 42),
                rgb(36, 44, 58),
                rgb(50, 60, 76),
                rgb(66, 82, 108),
                rgb(98, 132, 184),
                rgb(16, 20, 28),
                rgb(238, 242, 248),
                rgb(148, 162, 184),
            ),
        };

    canvas.round_rect(rx, ry, rw, rh, 16, bg);

    let ix = rx + 6;
    let iy = ry + 6;
    let iw = rw - 12;
    let ih = rh - 12;
    let cx = ix + iw / 2;
    let cy = iy + ih / 2;

    // 1. Offline vector backdrop
    let scale_shift = 17u8.saturating_sub(zoom.clamp(3, 17)).min(11);
    let px_per_cell = 44 + ((zoom as i32 - 3) * 3).min(42);
    let ox = -((lon_e5 >> scale_shift) % px_per_cell);
    let oy = (lat_e5 >> scale_shift) % px_per_cell;
    let cell_x0 = (lon_e5 >> scale_shift) / px_per_cell;
    let cell_y0 = (lat_e5 >> scale_shift) / px_per_cell;
    let cols = iw / px_per_cell + 2;
    let rows = ih / px_per_cell + 2;

    for r in -1..=rows {
        for c in -1..=cols {
            let wx = cell_x0 + c;
            let wy = cell_y0 - r;
            let hash = (wx.wrapping_mul(73856093) ^ wy.wrapping_mul(19349663)).unsigned_abs();
            let bx = ix + c * px_per_cell + ox;
            let by = iy + r * px_per_cell + oy;
            let pad = 6;
            let x0 = (bx + pad).max(ix);
            let y0 = (by + pad).max(iy);
            let x1 = (bx + px_per_cell - pad).min(ix + iw);
            let y1 = (by + px_per_cell - pad).min(iy + ih);
            if x1 <= x0 + 6 || y1 <= y0 + 6 {
                continue;
            }
            let kind = hash % 11;
            if kind == 0 || kind == 1 {
                canvas.round_rect(x0, y0, x1 - x0, y1 - y0, 8, park);
            } else if kind == 2 {
                canvas.round_rect(x0, y0, x1 - x0, y1 - y0, 10, water);
            } else if zoom >= 11 && kind < 8 {
                canvas.fill_rect(x0 + 2, y0 + 2, (x1 - x0 - 4).max(2), (y1 - y0 - 4).max(2), block);
            }
        }
    }

    let mut gx = ix + ox;
    let mut col_i = cell_x0;
    while gx < ix + iw {
        if gx > ix + 2 && gx < ix + iw - 2 {
            let (w, col) = if col_i.rem_euclid(4) == 0 {
                (5, highway)
            } else if col_i.rem_euclid(2) == 0 {
                (3, road_major)
            } else {
                (2, road_minor)
            };
            canvas.fill_rect(gx - w / 2, iy, w, ih, col);
        }
        gx += px_per_cell;
        col_i += 1;
    }
    let mut gy = iy + oy;
    let mut row_i = cell_y0;
    while gy < iy + ih {
        if gy > iy + 2 && gy < iy + ih - 2 {
            let (h, col) = if row_i.rem_euclid(4) == 0 {
                (5, highway)
            } else if row_i.rem_euclid(2) == 0 {
                (3, road_major)
            } else {
                (2, road_minor)
            };
            canvas.fill_rect(ix, gy - h / 2, iw, h, col);
        }
        gy += px_per_cell;
        row_i -= 1;
    }

    // 2. Live Google Maps 256x256 PNG tiles (Web Mercator aligned)
    let (center_wx, center_wy) = lat_lon_to_world_px(lat_e5, lon_e5, zoom);
    #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
    let mut live_tiles_drawn = 0u8;
    #[cfg(not(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3")))]
    let live_tiles_drawn = 0u8;

    #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
    {
        let max_tile = 1i32 << (zoom.clamp(3, 17) as u32);
        let min_wx = center_wx - (iw as i64) / 2;
        let min_wy = center_wy - (ih as i64) / 2;
        let max_wx = center_wx + (iw as i64) / 2;
        let max_wy = center_wy + (ih as i64) / 2;

        let tx0 = (min_wx >> 8) as i32;
        let ty0 = ((min_wy >> 8) as i32).clamp(0, max_tile - 1);
        let tx1 = (max_wx >> 8) as i32;
        let ty1 = ((max_wy >> 8) as i32).clamp(0, max_tile - 1);

        let center_tx = (center_wx >> 8) as i32;
        let center_ty = (center_wy >> 8) as i32;
        let now_ms = crate::kernel::time::millis();
        let mut best_missing: Option<(i32, TileKey)> = None;

        TILE_STORE.with(|st| {
            st.tick = st.tick.wrapping_add(1);
            let tick = st.tick;
            for ty in ty0..=ty1 {
                for tx_raw in tx0..=tx1 {
                    let tx = tx_raw.rem_euclid(max_tile);
                    let key = TileKey {
                        x: tx,
                        y: ty,
                        z: zoom,
                        layer: layer as u8,
                    };
                    if let Some(tile) = st.tiles.iter_mut().find(|t| t.key == key) {
                        tile.last_used = tick;
                        let dst_x = cx + ((tx_raw as i64 * 256) - center_wx) as i32;
                        let dst_y = cy + ((ty as i64 * 256) - center_wy) as i32;
                        if layer == MapLayer::Roads {
                            canvas.blit_rgb565_keyed(
                                dst_x,
                                dst_y,
                                256,
                                256,
                                &tile.pixels,
                                (ix, iy, iw, ih),
                                TRANSPARENT_565,
                            );
                        } else {
                            canvas.blit_rgb565(dst_x, dst_y, 256, 256, &tile.pixels, (ix, iy, iw, ih));
                        }
                        live_tiles_drawn = live_tiles_drawn.saturating_add(1);
                    } else if !st.is_backed_off(key, now_ms) {
                        let dist = (tx_raw - center_tx).abs() + (ty - center_ty).abs();
                        if best_missing.map_or(true, |(bd, _)| dist < bd) {
                            best_missing = Some((dist, key));
                        }
                    }
                }
            }
        });

        if let Some((_, missing_key)) = best_missing {
            maybe_spawn_tile_fetch(missing_key, layer);
        } else if live_tiles_drawn > 0 {
            MAP.with(|m| m.tile_status = "Live");
        }
    }

    let world_w = (256u64 << (zoom.clamp(3, 17) as u32)) as i64;
    let project = |p_lat: i32, p_lon: i32| -> (i64, i64) {
        let (wx, wy) = lat_lon_to_world_px(p_lat, p_lon, zoom);
        let mut dx = wx - center_wx;
        if dx > world_w / 2 {
            dx -= world_w;
        } else if dx < -world_w / 2 {
            dx += world_w;
        }
        (cx as i64 + dx, cy as i64 + (wy - center_wy))
    };

    // 3. Active Google-blue route polyline & destination/active pins (clipped to map viewport)
    let g_blue = rgb(66, 133, 244);
    let g_blue_dark = rgb(26, 86, 200);
    let g_red = rgb(234, 67, 53);
    let white = rgb(255, 255, 255);

    canvas.with_clip((ix, iy, iw, ih), |canvas| {
        let mut route_dest_px: Option<(i64, i64)> = None;
        if let (Some(f), Some(t)) = (route_from, route_to) {
            let (x0, y0) = project(f.lat_e5, f.lon_e5);
            let (x1, y1) = project(t.lat_e5, t.lon_e5);
            let span = (x1 - x0).abs() + (y1 - y0).abs();
            let arc = (span / 12).clamp(0, 18);
            let mx = (x0 + x1) / 2;
            let my = (y0 + y1) / 2 - arc;
            let segs = [
                clip_segment_to_rect(x0, y0, mx, my, ix - 16, iy - 16, ix + iw + 16, iy + ih + 16),
                clip_segment_to_rect(mx, my, x1, y1, ix - 16, iy - 16, ix + iw + 16, iy + ih + 16),
            ];
            for (half_w_q4, col) in [(7 << 3, g_blue_dark), (4 << 3, g_blue)] {
                for seg in segs.iter().flatten() {
                    canvas.aa_line_thick(
                        seg.0 << 4,
                        seg.1 << 4,
                        seg.2 << 4,
                        seg.3 << 4,
                        half_w_q4,
                        col,
                    );
                }
            }

            if x0 >= ix as i64 && x0 < (ix + iw) as i64 && y0 >= iy as i64 && y0 < (iy + ih) as i64 {
                canvas.aa_circle((x0 as i32) << 4, (y0 as i32) << 4, 8 << 4, white);
                canvas.aa_circle((x0 as i32) << 4, (y0 as i32) << 4, 5 << 4, g_blue);
            }
            if x1 >= ix as i64 && x1 < (ix + iw) as i64 && y1 >= iy as i64 && y1 < (iy + ih + 16) as i64 {
                draw_map_pin(canvas, x1 as i32, y1 as i32, g_red, white);
                route_dest_px = Some((x1, y1));
            }
        }

        // 4. Active pin (or center crosshair if panned away)
        let (apx, apy) = project(active.lat_e5, active.lon_e5);
        if apx >= (ix + 18) as i64
            && apx <= (ix + iw - 18) as i64
            && apy >= (iy + 36) as i64
            && apy <= (iy + ih - 32) as i64
        {
            if route_dest_px != Some((apx, apy)) {
                draw_map_pin(canvas, apx as i32, apy as i32, g_red, white);
            }
        } else {
            canvas.hline(cx - 8, cy, 17, g_red);
            canvas.vline(cx, cy - 8, 17, g_red);
        }
    });

    // 5. Floating matte HUD chips
    let chip_w = (iw - 90).min(280).max(120);
    canvas.round_rect(ix + 6, iy + 6, chip_w, 28, 10, badge_bg);
    canvas.aa_circle((ix + 20) << 4, (iy + 20) << 4, 5 << 4, g_red);
    let label = crate::gui::canvas::truncate_px(active.name_str(), chip_w - 34, 1);
    canvas.text(ix + 30, iy + 13, label, 1, badge_fg);

    let comp_x = ix + iw - 34;
    canvas.round_rect(comp_x, iy + 6, 28, 28, 10, badge_bg);
    canvas.text_center(comp_x + 14, iy + 13, "N", 1, g_red);

    if ih >= 148 {
        canvas.round_rect(comp_x, iy + 38, 28, 26, 8, badge_bg);
        canvas.text_center(comp_x + 14, iy + 44, "+", 1, badge_fg);
        canvas.round_rect(comp_x, iy + 68, 28, 26, 8, badge_bg);
        canvas.text_center(comp_x + 14, iy + 74, "-", 1, badge_fg);
    }

    let scale_txt = match zoom {
        3..=5 => "200 km",
        6..=8 => "50 km",
        9..=10 => "10 km",
        11..=12 => "2 km",
        13 => "1 km",
        14 => "500 m",
        15 => "250 m",
        16 => "100 m",
        _ => "50 m",
    };
    canvas.round_rect(ix + 6, iy + ih - 30, 86, 24, 8, badge_bg);
    canvas.hline(ix + 14, iy + ih - 12, 32, badge_fg);
    canvas.vline(ix + 14, iy + ih - 16, 5, badge_fg);
    canvas.vline(ix + 46, iy + ih - 16, 5, badge_fg);
    canvas.text(ix + 52, iy + ih - 24, scale_txt, 1, muted_fg);

    let status_lbl = if live_tiles_drawn > 0 { "Live" } else { tile_status };
    let mut zbuf = crate::gui::canvas::FmtBuf::<40>::new();
    let _ = write!(zbuf, "Google Maps · {} · Z{}", status_lbl, zoom);
    let zw = (crate::gui::canvas::Canvas::text_width(zbuf.as_str(), 1) + 16)
        .min((iw - 104).max(60));
    canvas.round_rect(ix + iw - zw - 6, iy + ih - 30, zw, 24, 8, badge_bg);
    let zfit = crate::gui::canvas::truncate_px(zbuf.as_str(), (zw - 16).max(24), 1);
    canvas.text(ix + iw - zw + 2, iy + ih - 24, zfit, 1, badge_fg);

    canvas.round_rect_stroke(rx, ry, rw, rh, 16, rgb(70, 78, 92));
    true
}

#[cfg(feature = "has-display")]
fn draw_map_pin(
    canvas: &mut crate::gui::canvas::Canvas,
    x: i32,
    y: i32,
    pin_col: crate::gui::theme::Color,
    dot_col: crate::gui::theme::Color,
) {
    let head_y = y - 14;
    canvas.aa_triangle(
        (x - 7) << 4,
        (head_y + 4) << 4,
        (x + 7) << 4,
        (head_y + 4) << 4,
        x << 4,
        y << 4,
        pin_col,
    );
    canvas.aa_circle(x << 4, head_y << 4, 9 << 4, dot_col);
    canvas.aa_circle(x << 4, head_y << 4, 7 << 4, pin_col);
    canvas.aa_circle(x << 4, head_y << 4, 3 << 4, dot_col);
}

#[cfg(feature = "has-display")]
#[allow(clippy::too_many_arguments)]
fn clip_segment_to_rect(
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    rx0: i32,
    ry0: i32,
    rx1: i32,
    ry1: i32,
) -> Option<(i32, i32, i32, i32)> {
    let dx = (x1 - x0) as f64;
    let dy = (y1 - y0) as f64;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    let checks = [
        (-dx, (x0 - rx0 as i64) as f64),
        (dx, (rx1 as i64 - x0) as f64),
        (-dy, (y0 - ry0 as i64) as f64),
        (dy, (ry1 as i64 - y0) as f64),
    ];
    for &(p, q) in &checks {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return None;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    let cx0 = x0 as f64 + t0 * dx;
    let cy0 = y0 as f64 + t0 * dy;
    let cx1 = x0 as f64 + t1 * dx;
    let cy1 = y0 as f64 + t1 * dy;
    Some((
        (if cx0 >= 0.0 { cx0 + 0.5 } else { cx0 - 0.5 }) as i32,
        (if cy0 >= 0.0 { cy0 + 0.5 } else { cy0 - 0.5 }) as i32,
        (if cx1 >= 0.0 { cx1 + 0.5 } else { cx1 - 0.5 }) as i32,
        (if cy1 >= 0.0 { cy1 + 0.5 } else { cy1 - 0.5 }) as i32,
    ))
}
