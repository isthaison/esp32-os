//! Google Maps OS service (`map:*`, `{map_place}`, `{map_coords}`, `{map_zoom}`,
//! `{map_layer}`, `{map_route}`, `{map_dist}`, `{map_eta}`, `{map_tile}`) and native
//! live Google Maps tile + vector renderer (`<NativeView provider="map" />`).
//!
//! When Ethernet or Wi-Fi is online, fetches real 256x256 PNG map tiles directly from
//! Google Maps (`mt1.google.com/vt/lyrs=m|r|h&hl=vi&x=...&y=...&z=...`), decodes them
//! in PSRAM using `miniz_oxide`, caches up to 6 tiles (LRU), and blits them at exact
//! Web Mercator pixel offsets. Falls back seamlessly to an instant 60 FPS vector map
//! when offline or while tiles are streaming in.

use core::fmt::Write;
#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
use core::sync::atomic::{AtomicBool, Ordering};

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
use alloc::vec::Vec;

use crate::kernel::app_vm;
use crate::kernel::sync::Mutex;

use super::OsService;

#[derive(Clone, Copy)]
struct Place {
    key: &'static str,
    name: &'static str,
    /// Latitude in 1e-5 degrees (e.g. 21.02850 -> 2_102_850).
    lat_e5: i32,
    /// Longitude in 1e-5 degrees (e.g. 105.85420 -> 10_585_420).
    lon_e5: i32,
}

const PLACES: &[Place] = &[
    Place { key: "hanoi", name: "Hoan Kiem, Hanoi", lat_e5: 2_102_850, lon_e5: 10_585_420 },
    Place { key: "saigon", name: "Ben Thanh, HCMC", lat_e5: 1_077_250, lon_e5: 10_669_800 },
    Place { key: "danang", name: "Dragon Bridge, Da Nang", lat_e5: 1_606_110, lon_e5: 10_822_750 },
    Place { key: "hue", name: "Imperial City, Hue", lat_e5: 1_646_980, lon_e5: 10_757_840 },
    Place { key: "hoian", name: "Hoi An Ancient Town", lat_e5: 1_588_010, lon_e5: 10_833_800 },
    Place { key: "nhatrang", name: "Tran Phu, Nha Trang", lat_e5: 1_223_880, lon_e5: 10_919_670 },
    Place { key: "phuquoc", name: "Duong Dong, Phu Quoc", lat_e5: 1_021_870, lon_e5: 10_395_850 },
    Place { key: "dalat", name: "Xuan Huong, Da Lat", lat_e5: 1_194_040, lon_e5: 10_843_830 },
    Place { key: "tokyo", name: "Shibuya, Tokyo", lat_e5: 3_565_950, lon_e5: 13_970_040 },
    Place { key: "singapore", name: "Marina Bay, Singapore", lat_e5: 128_340, lon_e5: 10_386_070 },
    Place { key: "sf", name: "Golden Gate, SF", lat_e5: 3_781_990, lon_e5: -12_247_830 },
];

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
    place_idx: usize,
    route_from: Option<usize>,
    route_to: Option<usize>,
    tile_status: &'static str,
}

static MAP: Mutex<MapState> = Mutex::new(MapState {
    lat_e5: PLACES[0].lat_e5,
    lon_e5: PLACES[0].lon_e5,
    zoom: 13,
    layer: MapLayer::Standard,
    place_idx: 0,
    route_from: Some(0),
    route_to: Some(2),
    tile_status: "Offline",
});

// ── Google Maps 256x256 PNG Tile Cache & Async Fetcher ────────────────────────

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
const MAX_CACHED_TILES: usize = 6;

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
    pixels: Vec<u16>, // 256 * 256 RGB565 (128 KiB in PSRAM)
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
struct TileStore {
    tiles: Vec<CachedTile>,
    tick: u32,
    failed_key: Option<TileKey>,
    failed_at_ms: u64,
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
static TILE_STORE: Mutex<TileStore> = Mutex::new(TileStore {
    tiles: Vec::new(),
    tick: 0,
    failed_key: None,
    failed_at_ms: 0,
});

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
static TILE_FETCH_BUSY: AtomicBool = AtomicBool::new(false);

fn mark_ui_dirty() {
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

// ── Pure no_std Web Mercator Projection ───────────────────────────────────────

#[cfg(feature = "has-display")]
fn sin_rad(x: f64) -> f64 {
    // Taylor series accurate to <1e-7 on [-pi/2, pi/2]
    let x2 = x * x;
    x * (1.0 - x2 * (1.0 / 6.0 - x2 * (1.0 / 120.0 - x2 * (1.0 / 5040.0 - x2 / 362880.0))))
}

#[cfg(feature = "has-display")]
fn cos_rad(x: f64) -> f64 {
    let x2 = x * x;
    1.0 - x2 * (0.5 - x2 * (1.0 / 24.0 - x2 * (1.0 / 720.0 - x2 / 40320.0)))
}

#[cfg(feature = "has-display")]
fn ln_f64(mut x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    // Range-reduce x into [0.707, 1.414] via powers of 2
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

/// Convert `(lat_e5, lon_e5)` to global Web Mercator pixel coordinates at `zoom`.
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
#[inline]
fn pack_rgb565(r: u8, g: u8, b: u8, night: bool) -> u16 {
    let (r, g, b) = if night {
        // Google Maps dark-slate transform (invert luminance + cool slate tint)
        let nr = 255u8.saturating_sub(r).saturating_mul(7) / 10;
        let ng = 255u8.saturating_sub(g).saturating_mul(75) / 100;
        let nb = 255u8.saturating_sub(b).saturating_mul(88) / 100;
        (nr.max(20), ng.max(24), nb.max(32))
    } else {
        (r, g, b)
    };
    (((r as u16) & 0xF8) << 8) | (((g as u16) & 0xFC) << 3) | ((b as u16) >> 3)
}

/// Decode a standard non-interlaced 256x256 PNG (8-bit indexed/RGB/RGBA/Gray) into RGB565.
#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn decode_png_256(data: &[u8], night: bool) -> Option<Vec<u16>> {
    const SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    if data.len() < 33 || data[..8] != SIG {
        return None;
    }

    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut palette = [0u16; 256];
    let mut has_plte = false;
    let mut idat: Vec<u8> = Vec::new();

    while pos + 12 <= data.len() {
        let len = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let ctype = &data[pos + 4..pos + 8];
        let payload_start = pos + 8;
        let payload_end = payload_start.checked_add(len)?;
        if payload_end + 4 > data.len() {
            break;
        }
        let payload = &data[payload_start..payload_end];

        if ctype == b"IHDR" && payload.len() >= 13 {
            width = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
            height = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
            bit_depth = payload[8];
            color_type = payload[9];
            let interlace = payload[12];
            if width != 256 || height != 256 || bit_depth != 8 || interlace != 0 {
                return None;
            }
        } else if ctype == b"PLTE" {
            let entries = (payload.len() / 3).min(256);
            for i in 0..entries {
                palette[i] = pack_rgb565(
                    payload[i * 3],
                    payload[i * 3 + 1],
                    payload[i * 3 + 2],
                    night,
                );
            }
            has_plte = true;
        } else if ctype == b"IDAT" {
            idat.extend_from_slice(payload);
        } else if ctype == b"IEND" {
            break;
        }
        pos = payload_end + 4;
    }

    if width != 256 || height != 256 || idat.is_empty() {
        return None;
    }
    let bpp: usize = match color_type {
        0 => 1,
        2 => 3,
        3 if has_plte => 1,
        6 => 4,
        _ => return None,
    };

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
                    dst_row[x] = pack_rgb565(cur[x * 3], cur[x * 3 + 1], cur[x * 3 + 2], night);
                }
            }
            6 => {
                for x in 0..256 {
                    let a = cur[x * 4 + 3];
                    if a < 32 {
                        dst_row[x] = pack_rgb565(236, 234, 226, night);
                    } else {
                        dst_row[x] = pack_rgb565(cur[x * 4], cur[x * 4 + 1], cur[x * 4 + 2], night);
                    }
                }
            }
            0 => {
                for x in 0..256 {
                    let v = cur[x];
                    dst_row[x] = pack_rgb565(v, v, v, night);
                }
            }
            _ => {}
        }
        core::mem::swap(&mut prev, &mut cur);
    }

    Some(out)
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn any_net_online() -> bool {
    #[cfg(feature = "drv-eth-p4")]
    if crate::drivers::eth_p4::is_online() {
        return true;
    }
    #[cfg(feature = "drv-net-c6")]
    if crate::drivers::net_c6::is_online() {
        return true;
    }
    #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
    if crate::drivers::net_s3::is_online() {
        return true;
    }
    false
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn maybe_spawn_tile_fetch(key: TileKey, layer: MapLayer) {
    if !any_net_online() {
        MAP.with(|m| m.tile_status = "Offline");
        return;
    }
    let now_ms = crate::kernel::time::millis();
    let skip = TILE_STORE.with(|st| {
        if st.tiles.iter().any(|t| t.key == key) {
            return true;
        }
        if st.failed_key == Some(key) && now_ms.saturating_sub(st.failed_at_ms) < 8_000 {
            return true;
        }
        false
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

    #[cfg(feature = "drv-eth-p4")]
    let via_eth = if crate::drivers::eth_p4::is_online() {
        crate::drivers::eth_p4::request_http_get("mt1.google.com", 80, &path)
    } else {
        false
    };
    #[cfg(not(feature = "drv-eth-p4"))]
    let via_eth = false;

    let dispatched = if via_eth {
        true
    } else {
        #[cfg(feature = "drv-net-c6")]
        {
            crate::drivers::net_c6::request_http_get("mt1.google.com", 80, &path)
        }
        #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
        {
            crate::drivers::net_s3::request_http_get("mt1.google.com", 80, &path)
        }
        #[cfg(all(not(feature = "drv-net-c6"), not(feature = "drv-wifi-s3")))]
        {
            false
        }
    };

    if !dispatched {
        TILE_FETCH_BUSY.store(false, Ordering::Release);
        return;
    }

    MAP.with(|m| m.tile_status = "Loading...");
    let night = layer == MapLayer::Night;
    let _ = crate::kernel::executor::spawn("map-tile", async move {
        for _ in 0..240 {
            crate::kernel::time::sleep_ms(50).await;
            let poll_res: Option<Result<Vec<u8>, &'static str>> = if via_eth {
                #[cfg(feature = "drv-eth-p4")]
                {
                    use crate::drivers::eth_p4::{self, HttpStatus};
                    match eth_p4::http_status() {
                        HttpStatus::Done => Some(Ok(eth_p4::take_http_body())),
                        HttpStatus::Error => Some(Err(eth_p4::http_error())),
                        _ => None,
                    }
                }
                #[cfg(not(feature = "drv-eth-p4"))]
                Some(Err("no eth"))
            } else {
                #[cfg(feature = "drv-net-c6")]
                {
                    use crate::drivers::net_c6::{self, HttpStatus};
                    match net_c6::http_status() {
                        HttpStatus::Done => Some(Ok(net_c6::take_http_body())),
                        HttpStatus::Error => Some(Err(net_c6::http_error())),
                        _ => None,
                    }
                }
                #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                {
                    use crate::drivers::net_s3::{self, HttpStatus};
                    match net_s3::http_status() {
                        HttpStatus::Done => Some(Ok(net_s3::take_http_body())),
                        HttpStatus::Error => Some(Err(net_s3::http_error())),
                        _ => None,
                    }
                }
                #[cfg(all(not(feature = "drv-net-c6"), not(feature = "drv-wifi-s3")))]
                Some(Err("no net"))
            };

            if let Some(res) = poll_res {
                match res {
                    Ok(body) => {
                        if let Some(pixels) = decode_png_256(&body, night) {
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
                                st.failed_key = None;
                            });
                            MAP.with(|m| m.tile_status = "Live");
                        } else {
                            TILE_STORE.with(|st| {
                                st.failed_key = Some(key);
                                st.failed_at_ms = crate::kernel::time::millis();
                            });
                            MAP.with(|m| m.tile_status = "Decode err");
                        }
                    }
                    Err(_) => {
                        TILE_STORE.with(|st| {
                            st.failed_key = Some(key);
                            st.failed_at_ms = crate::kernel::time::millis();
                        });
                        MAP.with(|m| m.tile_status = "Retry");
                    }
                }
                TILE_FETCH_BUSY.store(false, Ordering::Release);
                mark_ui_dirty();
                return;
            }
        }
        TILE_STORE.with(|st| {
            st.failed_key = Some(key);
            st.failed_at_ms = crate::kernel::time::millis();
        });
        MAP.with(|m| m.tile_status = "Timeout");
        TILE_FETCH_BUSY.store(false, Ordering::Release);
        mark_ui_dirty();
    });
}

// ── Places, Routing & Formatting Helpers ──────────────────────────────────────

fn find_place(query: &str) -> Option<usize> {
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

    for (i, p) in PLACES.iter().enumerate() {
        if p.key == q_low {
            return Some(i);
        }
    }
    if q_low.contains("hcm") || q_low.contains("ho chi minh") || q_low.contains("sai gon") {
        return Some(1);
    }
    if q_low.contains("ha noi") {
        return Some(0);
    }
    if q_low.contains("da nang") {
        return Some(2);
    }
    if q_low.contains("hoi an") {
        return Some(4);
    }
    if q_low.contains("nha trang") {
        return Some(5);
    }
    if q_low.contains("phu quoc") {
        return Some(6);
    }
    if q_low.contains("da lat") {
        return Some(7);
    }
    if q_low.contains("san francisco") || q_low.contains("golden gate") {
        return Some(10);
    }
    for (i, p) in PLACES.iter().enumerate() {
        let mut nl = [0u8; 32];
        let nlen = p.name.len().min(nl.len());
        for (j, &b) in p.name.as_bytes()[..nlen].iter().enumerate() {
            nl[j] = b.to_ascii_lowercase();
        }
        let n_low = core::str::from_utf8(&nl[..nlen]).unwrap_or("");
        if n_low.contains(q_low) || p.key.contains(q_low) {
            return Some(i);
        }
    }
    None
}

fn distance_km(a: &Place, b: &Place) -> u32 {
    let dlat = (a.lat_e5 - b.lat_e5).unsigned_abs() as u64;
    let dlon = (a.lon_e5 - b.lon_e5).unsigned_abs() as u64;
    let dy_m = (dlat * 1111) / 1000;
    let dx_m = (dlon * 1044) / 1000;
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
        "Google Maps tiles, landmarks & routing"
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "map_place" => {
                let idx = MAP.with(|m| m.place_idx);
                let _ = out.write_str(PLACES[idx].name);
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
            "map_route" => {
                let (f, t) = MAP.with(|m| (m.route_from, m.route_to));
                match (f, t) {
                    (Some(a), Some(b)) => {
                        let _ = write!(out, "{} -> {}", PLACES[a].name, PLACES[b].name);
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
                        let km = distance_km(&PLACES[a], &PLACES[b]);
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
                        let km = distance_km(&PLACES[a], &PLACES[b]);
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
                        let _ = out.write_str("Select destination");
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if let Some(arg) = cmd.strip_prefix("go:") {
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let query = super::resolve_arg(arg, &mut buf);
            if let Some(idx) = find_place(query) {
                MAP.with(|m| {
                    m.place_idx = idx;
                    m.lat_e5 = PLACES[idx].lat_e5;
                    m.lon_e5 = PLACES[idx].lon_e5;
                    if m.zoom < 11 {
                        m.zoom = 13;
                    }
                });
                mark_ui_dirty();
                return Some(PLACES[idx].name);
            }
            return Some("Place not found in index");
        }
        if let Some(arg) = cmd.strip_prefix("route:") {
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let query = super::resolve_arg(arg, &mut buf);
            if let Some(dest) = find_place(query) {
                MAP.with(|m| {
                    let from = m.place_idx;
                    m.route_from = Some(from);
                    m.route_to = Some(dest);
                    m.lat_e5 = (PLACES[from].lat_e5 + PLACES[dest].lat_e5) / 2;
                    m.lon_e5 = (PLACES[from].lon_e5 + PLACES[dest].lon_e5) / 2;
                    let km = distance_km(&PLACES[from], &PLACES[dest]);
                    m.zoom = if km > 1500 {
                        5
                    } else if km > 400 {
                        7
                    } else if km > 80 {
                        9
                    } else {
                        12
                    };
                });
                mark_ui_dirty();
                return Some("Route calculated");
            }
            return Some("Destination not found");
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
                MAP.with(|m| m.lon_e5 = (m.lon_e5 + pan_step_e5(m.zoom)).min(18_000_000));
                mark_ui_dirty();
                None
            }
            "west" => {
                MAP.with(|m| m.lon_e5 = (m.lon_e5 - pan_step_e5(m.zoom)).max(-18_000_000));
                mark_ui_dirty();
                None
            }
            "center" => {
                MAP.with(|m| {
                    let p = PLACES[m.place_idx];
                    m.lat_e5 = p.lat_e5;
                    m.lon_e5 = p.lon_e5;
                    m.zoom = 13;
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
                    st.failed_key = None;
                });
                mark_ui_dirty();
                Some("Refreshing Google Maps tiles...")
            }
            _ => None,
        }
    }
}

/// Blit a 256x256 RGB565 Google Maps tile clipped strictly to `(ix, iy, iw, ih)`.
#[cfg(all(
    feature = "has-display",
    any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3")
))]
fn blit_tile_clipped(
    canvas: &mut crate::gui::canvas::Canvas,
    pixels: &[u16],
    dst_x: i32,
    dst_y: i32,
    clip_x: i32,
    clip_y: i32,
    clip_w: i32,
    clip_h: i32,
) {
    if pixels.len() < 256 * 256 {
        return;
    }
    let x0 = dst_x.max(clip_x);
    let y0 = dst_y.max(clip_y);
    let x1 = (dst_x + 256).min(clip_x + clip_w);
    let y1 = (dst_y + 256).min(clip_y + clip_h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for sy in y0..y1 {
        let ty = (sy - dst_y) as usize;
        let row_off = ty * 256;
        for sx in x0..x1 {
            let tx = (sx - dst_x) as usize;
            canvas.pixel(sx, sy, crate::gui::theme::Color(pixels[row_off + tx]));
        }
    }
}

/// Render the interactive Google Maps viewport inside `rect`:
/// - Blits live cached 256x256 Google Maps PNG tiles (`mt1.google.com`) when online
/// - Falls back smoothly to an instant procedural vector map when offline or loading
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

    let (lat_e5, lon_e5, zoom, layer, place_idx, route_from, route_to, tile_status) = MAP.with(|m| {
        (
            m.lat_e5,
            m.lon_e5,
            m.zoom,
            m.layer,
            m.place_idx,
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

    // Map viewport background (r=16 Tactile Slate).
    canvas.round_rect(rx, ry, rw, rh, 16, bg);

    let ix = rx + 6;
    let iy = ry + 6;
    let iw = rw - 12;
    let ih = rh - 12;
    let cx = ix + iw / 2;
    let cy = iy + ih / 2;

    // 1. Instant offline vector backdrop (visible whenever tiles are offline or still loading).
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

    // 2. Live Google Maps 256x256 PNG tiles (Web Mercator aligned).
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
                        blit_tile_clipped(canvas, &tile.pixels, dst_x, dst_y, ix, iy, iw, ih);
                        live_tiles_drawn = live_tiles_drawn.saturating_add(1);
                    } else {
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

    // Project any Place into exact Web Mercator viewport pixels.
    let project = |p_lat: i32, p_lon: i32| -> (i32, i32) {
        let (wx, wy) = lat_lon_to_world_px(p_lat, p_lon, zoom);
        (cx + (wx - center_wx) as i32, cy + (wy - center_wy) as i32)
    };

    // 3. Active Google-blue route polyline if a route is set.
    let g_blue = rgb(66, 133, 244);
    let g_blue_dark = rgb(26, 86, 200);
    let g_red = rgb(234, 67, 53);
    let white = rgb(255, 255, 255);

    if let (Some(fi), Some(ti)) = (route_from, route_to) {
        let (x0, y0) = project(PLACES[fi].lat_e5, PLACES[fi].lon_e5);
        let (x1, y1) = project(PLACES[ti].lat_e5, PLACES[ti].lon_e5);
        let sx = x0.clamp(ix + 14, ix + iw - 14);
        let sy = y0.clamp(iy + 14, iy + ih - 14);
        let ex = x1.clamp(ix + 14, ix + iw - 14);
        let ey = y1.clamp(iy + 14, iy + ih - 14);
        let mx = (sx + ex) / 2;
        let my = ((sy + ey) / 2 - 14).clamp(iy + 16, iy + ih - 16);

        canvas.aa_line_thick(sx, sy, mx, my, 7, g_blue_dark);
        canvas.aa_line_thick(mx, my, ex, ey, 7, g_blue_dark);
        canvas.aa_line_thick(sx, sy, mx, my, 4, g_blue);
        canvas.aa_line_thick(mx, my, ex, ey, 4, g_blue);

        canvas.aa_circle(sx << 4, sy << 4, 8 << 4, white);
        canvas.aa_circle(sx << 4, sy << 4, 5 << 4, g_blue);
        draw_map_pin(canvas, ex, ey, g_red, white);
    }

    // 4. Landmark pins visible inside viewport.
    for (i, p) in PLACES.iter().enumerate() {
        let (px, py) = project(p.lat_e5, p.lon_e5);
        if px >= ix + 18 && px <= ix + iw - 18 && py >= iy + 36 && py <= iy + ih - 32 {
            if i == place_idx {
                draw_map_pin(canvas, px, py, g_red, white);
            } else {
                canvas.aa_circle(px << 4, py << 4, 5 << 4, white);
                canvas.aa_circle(px << 4, py << 4, 3 << 4, g_blue);
            }
        }
    }

    let (apx, apy) = project(PLACES[place_idx].lat_e5, PLACES[place_idx].lon_e5);
    if apx < ix + 18 || apx > ix + iw - 18 || apy < iy + 36 || apy > iy + ih - 32 {
        canvas.hline(cx - 8, cy, 17, g_red);
        canvas.vline(cx, cy - 8, 17, g_red);
    }

    // 5. Floating matte HUD chips.
    let place = PLACES[place_idx];
    let chip_w = (iw - 90).min(260).max(120);
    canvas.round_rect(ix + 6, iy + 6, chip_w, 28, 10, badge_bg);
    canvas.aa_circle((ix + 20) << 4, (iy + 20) << 4, 5 << 4, g_red);
    let label = crate::gui::canvas::truncate_px(place.name, chip_w - 34, 1);
    canvas.text(ix + 30, iy + 13, label, 1, badge_fg);

    // Top-right compass chip
    let comp_x = ix + iw - 34;
    canvas.round_rect(comp_x, iy + 6, 28, 28, 10, badge_bg);
    canvas.text_center(comp_x + 14, iy + 13, "N", 1, g_red);

    // Bottom-left scale bar
    let scale_txt = match zoom {
        3..=5 => "200 km",
        6..=8 => "50 km",
        9..=10 => "10 km",
        11..=12 => "2 km",
        13..=14 => "500 m",
        _ => "100 m",
    };
    canvas.round_rect(ix + 6, iy + ih - 30, 86, 24, 8, badge_bg);
    canvas.hline(ix + 14, iy + ih - 12, 32, badge_fg);
    canvas.vline(ix + 14, iy + ih - 16, 5, badge_fg);
    canvas.vline(ix + 46, iy + ih - 16, 5, badge_fg);
    canvas.text(ix + 52, iy + ih - 24, scale_txt, 1, muted_fg);

    // Bottom-right Google Maps + live tile status badge
    let status_lbl = if live_tiles_drawn > 0 { "Live" } else { tile_status };
    let mut zbuf = crate::gui::canvas::FmtBuf::<40>::new();
    let _ = write!(zbuf, "Google Maps · {} · Z{}", status_lbl, zoom);
    let zw = (crate::gui::canvas::Canvas::text_width(zbuf.as_str(), 1) + 16).min(iw - 104);
    canvas.round_rect(ix + iw - zw - 6, iy + ih - 30, zw, 24, 8, badge_bg);
    canvas.text(ix + iw - zw + 2, iy + ih - 24, zbuf.as_str(), 1, badge_fg);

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
