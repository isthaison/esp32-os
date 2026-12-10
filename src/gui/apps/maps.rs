//! Full-bleed OpenStreetMap tiles with internet geolocation and live routing.

#[cfg(feature = "drv-wifi-s3")]
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

use crate::kernel::sync::Mutex;
use crate::kernel::time;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components::{self, ButtonStyle};
use super::super::i18n::{self, Key};
use super::super::icons::{self, Icon};
use super::super::screens::{Frame, FOOTER};
use super::super::theme::{self, Color};
use super::super::{in_rect, show_toast};

const NODE_COUNT: usize = 10;
const MAX_TILES: usize = 12;
const MAX_ROUTE_POINTS: usize = 256;
const MIN_ZOOM: u8 = 4;
const MAX_ZOOM: u8 = 16;
const ROTATION_SCALE: i64 = 1 << 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum MapSource {
    GoogleRoad,
    GoogleAlt,
}

impl MapSource {
    const fn label(self) -> &'static str {
        match self {
            MapSource::GoogleRoad => "ROAD",
            MapSource::GoogleAlt => "ALT",
        }
    }
}

#[derive(Clone, Copy)]
struct MapNode {
    name: &'static str,
    lat: i32,
    lon: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TravelMode {
    Car,
    Moto,
    Walk,
}

impl TravelMode {
    const fn label(self) -> &'static str {
        match self {
            TravelMode::Car => "CAR",
            TravelMode::Moto => "MOTO",
            TravelMode::Walk => "WALK",
        }
    }

    const fn next(self) -> Self {
        match self {
            TravelMode::Car => TravelMode::Moto,
            TravelMode::Moto => TravelMode::Walk,
            TravelMode::Walk => TravelMode::Car,
        }
    }

    const fn m_per_min(self) -> u32 {
        match self {
            TravelMode::Car => 480,
            TravelMode::Moto => 380,
            TravelMode::Walk => 85,
        }
    }
}

/// Popular landmarks (Hanoi & HCMC) for quick destination selection.
const NODES: [MapNode; NODE_COUNT] = [
    MapNode { name: "Hoan Kiem Lake", lat: 21_028_500, lon: 105_854_200 },
    MapNode { name: "Hanoi Opera House", lat: 21_024_300, lon: 105_857_600 },
    MapNode { name: "Ba Dinh Square", lat: 21_036_800, lon: 105_834_700 },
    MapNode { name: "West Lake", lat: 21_054_500, lon: 105_823_500 },
    MapNode { name: "Hanoi Station", lat: 21_024_400, lon: 105_841_100 },
    MapNode { name: "Ben Thanh Market", lat: 10_772_500, lon: 106_698_000 },
    MapNode { name: "Notre-Dame Post", lat: 10_779_800, lon: 106_699_000 },
    MapNode { name: "Opera House HCMC", lat: 10_776_600, lon: 106_703_200 },
    MapNode { name: "Bitexco Tower", lat: 10_771_700, lon: 106_704_400 },
    MapNode { name: "Landmark 81", lat: 10_795_000, lon: 106_721_800 },
];

struct CachedTile {
    z: u8,
    x: i32,
    y: i32,
    source: MapSource,
    pixels: Vec<u16>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NetJob {
    None,
    Wps,
    GeoIp,
    Geocode,
    Route,
    Tile { z: u8, x: i32, y: i32, source: MapSource },
}

struct MapState {
    my_lat: i32,
    my_lon: i32,
    my_accuracy_m: u32,
    my_loc_ready: bool,
    my_loc_is_wps: bool,
    wps_ap_count: u8,
    wps_waiting_scan: bool,
    geo_requested: bool,
    my_city: [u8; 24],
    my_city_len: usize,
    dest_idx: usize,
    dest_lat: i32,
    dest_lon: i32,
    dest_name: [u8; 48],
    dest_name_len: usize,
    search_query: [u8; 64],
    search_len: usize,
    search_kb_mode: u8,
    search_input_open: bool,
    mode: TravelMode,
    source: MapSource,
    zoom_level: u8, // Offset from MIN_ZOOM.
    pan_x: i32,
    pan_y: i32,
    navigating: bool,
    navigation_pending: bool,
    navigation_preview_zoom: u8,
    picker_open: bool,
    route_active: bool,
    route_dist_m: u32,
    route_dur_s: u32,
    route_center: (i32, i32),
    route_pts: [(i32, i32); MAX_ROUTE_POINTS],
    route_pts_len: usize,
    net_job: NetJob,
    tiles: Vec<CachedTile>,
    failed_tile: Option<(u8, i32, i32, u64)>,
}

impl MapState {
    const fn new() -> Self {
        let mut dest_name = [0; 48];
        let initial_name = b"Opera House HCMC";
        let mut i = 0;
        while i < initial_name.len() {
            dest_name[i] = initial_name[i];
            i += 1;
        }
        Self {
            my_lat: 10_772_500,
            my_lon: 106_698_000,
            my_accuracy_m: 0,
            my_loc_ready: false,
            my_loc_is_wps: false,
            wps_ap_count: 0,
            wps_waiting_scan: false,
            geo_requested: false,
            my_city: [0; 24],
            my_city_len: 0,
            dest_idx: 7, // Opera House HCMC (auto-switches if IP is in Hanoi)
            dest_lat: 10_776_600,
            dest_lon: 106_703_200,
            dest_name,
            dest_name_len: 16,
            search_query: [0; 64],
            search_len: 0,
            search_kb_mode: 0,
            search_input_open: false,
            mode: TravelMode::Car,
            source: MapSource::GoogleRoad,
            zoom_level: 11, // z=15
            pan_x: 0,
            pan_y: 0,
            navigating: false,
            navigation_pending: false,
            navigation_preview_zoom: 11,
            picker_open: false,
            route_active: false,
            route_dist_m: 0,
            route_dur_s: 0,
            route_center: (10_774_550, 106_700_600),
            route_pts: [(0, 0); MAX_ROUTE_POINTS],
            route_pts_len: 0,
            net_job: NetJob::None,
            tiles: Vec::new(),
            failed_tile: None,
        }
    }

    fn city_str(&self) -> &str {
        if self.my_city_len > 0 {
            core::str::from_utf8(&self.my_city[..self.my_city_len]).unwrap_or("My Loc")
        } else {
            "My Loc"
        }
    }
}

static MAP: Mutex<MapState> = Mutex::new(MapState::new());

/// Release cached PSRAM map tiles and reset active navigation when closed from App Switcher.
pub fn close_app() {
    MAP.with(|m| {
        m.tiles.clear();
        m.tiles.shrink_to_fit();
        stop_navigation(m);
        m.route_active = false;
        m.picker_open = false;
        m.search_input_open = false;
        m.pan_x = 0;
        m.pan_y = 0;
        m.net_job = NetJob::None;
    });
}

fn latlon_to_world_px(lat_mdeg: i32, lon_mdeg: i32, z: u8) -> (i64, i64) {
    let n = 256i64 << z;
    let lon_f = lon_mdeg as f64 / 1_000_000.0;
    let lat_rad = (lat_mdeg as f64 / 1_000_000.0).to_radians();
    let x = ((lon_f + 180.0) / 360.0) * (n as f64);
    let s = sin_approx(lat_rad);
    let y_merc = 0.5 * ln_approx((1.0 + s) / (1.0 - s));
    let y = (1.0 - y_merc / core::f64::consts::PI) * 0.5 * (n as f64);
    (x as i64, y as i64)
}

fn navigation_rotation(
    points: &[(i32, i32); MAX_ROUTE_POINTS],
    len: usize,
    my_lat: i32,
    my_lon: i32,
    dest_lat: i32,
    dest_lon: i32,
    z: u8,
) -> (i64, i64) {
    let (start_x, start_y) = if len >= 2 {
        latlon_to_world_px(points[0].0, points[0].1, z)
    } else {
        latlon_to_world_px(my_lat, my_lon, z)
    };
    let mut direction = None;
    if len >= 2 {
        for &(lat, lon) in points.iter().take(len.min(points.len())).skip(1) {
            let (x, y) = latlon_to_world_px(lat, lon, z);
            let dx = x - start_x;
            let dy = y - start_y;
            if dx != 0 || dy != 0 {
                direction = Some((dx, dy));
                break;
            }
        }
    } else {
        let (x, y) = latlon_to_world_px(dest_lat, dest_lon, z);
        direction = Some((x - start_x, y - start_y));
    }

    if let Some((dx, dy)) = direction {
        let length = sqrt_u64((dx * dx + dy * dy) as u64) as f64;
        if length > 0.0 {
            return (
                (dx as f64 * ROTATION_SCALE as f64 / length) as i64,
                (-dy as f64 * ROTATION_SCALE as f64 / length) as i64,
            );
        }
    }
    (0, ROTATION_SCALE)
}

fn world_to_screen(
    world_x: i64,
    world_y: i64,
    center_x: i64,
    center_y: i64,
    sin: i64,
    cos: i64,
    mx: i32,
    my: i32,
    mw: i32,
    mh: i32,
    pan_x: i32,
    pan_y: i32,
) -> (i32, i32) {
    let dx = world_x - center_x;
    let dy = world_y - center_y;
    let x = cos * dx + sin * dy;
    let y = -sin * dx + cos * dy;
    (
        mx + mw / 2 + (x / ROTATION_SCALE) as i32 + pan_x,
        my + mh / 2 + (y / ROTATION_SCALE) as i32 + pan_y,
    )
}

fn draw_rotated_tiles(
    canvas: &mut Canvas,
    tiles: &[CachedTile],
    z: u8,
    source: MapSource,
    mx: i32,
    my: i32,
    mw: i32,
    mh: i32,
    center_x: i64,
    center_y: i64,
    sin: i64,
    cos: i64,
    pan_x: i32,
    pan_y: i32,
    failed_tile: Option<(u8, i32, i32, u64)>,
    now_ms: u64,
) -> (bool, Option<(u8, i32, i32)>) {
    let mut any_tile = false;
    let mut missing_tile = None;
    let mut missing_distance = i64::MAX;

    for screen_y in my..my + mh {
        let dy = screen_y - my - mh / 2 - pan_y;
        let dx0 = -mw / 2 - pan_x;
        let mut world_x = center_x * ROTATION_SCALE + cos * dx0 as i64 - sin * dy as i64;
        let mut world_y = center_y * ROTATION_SCALE + sin * dx0 as i64 + cos * dy as i64;
        let mut cached_tx = i32::MIN;
        let mut cached_ty = i32::MIN;
        let mut cached_tile = None;

        for screen_x in mx..mx + mw {
            let world_px = world_x.div_euclid(ROTATION_SCALE);
            let world_py = world_y.div_euclid(ROTATION_SCALE);
            let tx = world_px.div_euclid(256) as i32;
            let ty = world_py.div_euclid(256) as i32;
            if tx != cached_tx || ty != cached_ty {
                cached_tx = tx;
                cached_ty = ty;
                cached_tile = tiles.iter().find(|tile| {
                    tile.z == z && tile.x == tx && tile.y == ty && tile.source == source
                });
            }

            if let Some(tile) = cached_tile {
                let px = world_px.rem_euclid(256) as usize;
                let py = world_py.rem_euclid(256) as usize;
                canvas.pixel(
                    screen_x,
                    screen_y,
                    theme::Color(tile.pixels[py * 256 + px]),
                );
                any_tile = true;
            } else {
                let recently_failed = failed_tile
                    .map(|(fz, fx, fy, until)| {
                        fz == z && fx == tx && fy == ty && now_ms < until
                    })
                    .unwrap_or(false);
                let dx = world_px - center_x;
                let dy = world_py - center_y;
                let distance = dx * dx + dy * dy;
                if !recently_failed && distance < missing_distance {
                    missing_distance = distance;
                    missing_tile = Some((z, tx, ty));
                }
            }
            world_x += cos;
            world_y += sin;
        }
    }
    (any_tile, missing_tile)
}

fn sin_approx(x: f64) -> f64 {
    let x2 = x * x;
    x * (1.0 - x2 / 6.0 * (1.0 - x2 / 20.0 * (1.0 - x2 / 42.0)))
}

fn ln_approx(v: f64) -> f64 {
    let t = (v - 1.0) / (v + 1.0);
    let t2 = t * t;
    2.0 * t * (1.0 + t2 / 3.0 + t2 * t2 / 5.0 + t2 * t2 * t2 / 7.0)
}

fn sqrt_u64(value: u64) -> u64 {
    if value == 0 {
        return 0;
    }
    let mut x = value;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + value / x) / 2;
    }
    x
}

fn geo_dist_m(lat0: i32, lon0: i32, lat1: i32, lon1: i32) -> u32 {
    let dy = (lat1 - lat0) as i64 * 1106 / 10_000;
    let dx = (lon1 - lon0) as i64 * 1050 / 10_000;
    let d2 = (dx * dx + dy * dy) as u64;
    (sqrt_u64(d2) as u32).max(50)
}

fn line_outcode(x: i32, y: i32, left: i32, top: i32, right: i32, bottom: i32) -> u8 {
    let mut code = 0;
    if x < left {
        code |= 1;
    } else if x > right {
        code |= 2;
    }
    if y < top {
        code |= 4;
    } else if y > bottom {
        code |= 8;
    }
    code
}

fn clip_line_to_rect(
    x0: &mut i32,
    y0: &mut i32,
    x1: &mut i32,
    y1: &mut i32,
    rect: (i32, i32, i32, i32),
) -> bool {
    let (left, top, width, height) = rect;
    let right = left + width - 1;
    let bottom = top + height - 1;
    loop {
        let code0 = line_outcode(*x0, *y0, left, top, right, bottom);
        let code1 = line_outcode(*x1, *y1, left, top, right, bottom);
        if code0 | code1 == 0 {
            return true;
        }
        if code0 & code1 != 0 {
            return false;
        }

        let code = if code0 != 0 { code0 } else { code1 };
        let (x, y) = if code & 4 != 0 {
            (
                *x0 as i64
                    + (*x1 as i64 - *x0 as i64) * (top as i64 - *y0 as i64)
                        / (*y1 as i64 - *y0 as i64),
                top as i64,
            )
        } else if code & 8 != 0 {
            (
                *x0 as i64
                    + (*x1 as i64 - *x0 as i64) * (bottom as i64 - *y0 as i64)
                        / (*y1 as i64 - *y0 as i64),
                bottom as i64,
            )
        } else if code & 2 != 0 {
            (
                right as i64,
                *y0 as i64
                    + (*y1 as i64 - *y0 as i64) * (right as i64 - *x0 as i64)
                        / (*x1 as i64 - *x0 as i64),
            )
        } else {
            (
                left as i64,
                *y0 as i64
                    + (*y1 as i64 - *y0 as i64) * (left as i64 - *x0 as i64)
                        / (*x1 as i64 - *x0 as i64),
            )
        };

        if code == code0 {
            *x0 = x as i32;
            *y0 = y as i32;
        } else {
            *x1 = x as i32;
            *y1 = y as i32;
        }
    }
}

fn select_destination(state: &mut MapState, idx: usize) {
    stop_navigation(state);
    let node = NODES[idx];
    state.dest_idx = idx;
    state.dest_lat = node.lat;
    state.dest_lon = node.lon;
    state.dest_name = [0; 48];
    let len = node.name.len().min(state.dest_name.len());
    state.dest_name[..len].copy_from_slice(&node.name.as_bytes()[..len]);
    state.dest_name_len = len;
    state.route_active = false;
    state.route_pts_len = 0;
    state.pan_x = 0;
    state.pan_y = 0;
}

fn stop_navigation(state: &mut MapState) {
    if state.navigating {
        state.zoom_level = state.navigation_preview_zoom;
    }
    state.navigating = false;
    state.navigation_pending = false;
    state.pan_x = 0;
    state.pan_y = 0;
}

pub struct Layout {
    pub map_rect: (i32, i32, i32, i32),
    pub search_bar: (i32, i32, i32, i32),
    pub mode_chip: (i32, i32, i32, i32),
    pub zoom_in_btn: (i32, i32, i32, i32),
    pub zoom_out_btn: (i32, i32, i32, i32),
    pub gps_btn: (i32, i32, i32, i32),
    pub src_btn: (i32, i32, i32, i32),
    pub sheet_rect: (i32, i32, i32, i32),
    pub route_btn: (i32, i32, i32, i32),
    pub go_btn: (i32, i32, i32, i32),
}

/// Edge-to-edge full-screen map layout (`480 x 376` on 480x480) with floating Google Maps pills.
pub fn geometry(width: i32, height: i32) -> Layout {
    let map_y = super::super::screens::top_bar_h(height);
    let map_h = (height - map_y - FOOTER).max(96);
    let compact = height < 240;
    let pad = if compact { 4 } else { 8 };

    let bar_y = map_y + pad;
    let bar_h = if compact { 22 } else { 28 };
    let mode_w = if compact { 44 } else { 54 };
    let search_w = width - 2 * pad - mode_w - 6;

    let fbtn_sz = if compact { 24 } else { 36 };
    let fbtn_x = width - pad - fbtn_sz;
    let fbtn_y = bar_y + bar_h + if compact { 4 } else { 8 };

    let sheet_h = if compact { 32 } else { 46 };
    let sheet_y = map_y + map_h - pad - sheet_h;
    let btn_h = if compact { 22 } else { 28 };
    let btn_y = sheet_y + (sheet_h - btn_h) / 2;
    let btn_w = if compact { 52 } else { 68 };

    if compact {
        return Layout {
            map_rect: (0, map_y, width, map_h),
            search_bar: (pad, bar_y, search_w, bar_h),
            mode_chip: (pad + search_w + 6, bar_y, mode_w, bar_h),
            zoom_in_btn: (fbtn_x - fbtn_sz - 4, fbtn_y, fbtn_sz, fbtn_sz),
            zoom_out_btn: (fbtn_x, fbtn_y, fbtn_sz, fbtn_sz),
            gps_btn: (fbtn_x - fbtn_sz - 4, fbtn_y + fbtn_sz + 4, fbtn_sz, fbtn_sz),
            src_btn: (fbtn_x, fbtn_y + fbtn_sz + 4, fbtn_sz, fbtn_sz),
            sheet_rect: (pad, sheet_y, width - 2 * pad, sheet_h),
            route_btn: (width - pad - 2 * btn_w - 10, btn_y, btn_w, btn_h),
            go_btn: (width - pad - btn_w - 6, btn_y, btn_w, btn_h),
        };
    }

    Layout {
        map_rect: (0, map_y, width, map_h),
        search_bar: (pad, bar_y, search_w, bar_h),
        mode_chip: (pad + search_w + 6, bar_y, mode_w, bar_h),
        zoom_in_btn: (fbtn_x, fbtn_y, 36, 26),
        zoom_out_btn: (fbtn_x, fbtn_y + 30, 36, 26),
        gps_btn: (fbtn_x, fbtn_y + 62, 36, 26),
        src_btn: (fbtn_x, fbtn_y + 94, 36, 26),
        sheet_rect: (pad, sheet_y, width - 2 * pad, sheet_h),
        route_btn: (width - pad - 2 * btn_w - 14, btn_y, btn_w, btn_h),
        go_btn: (width - pad - btn_w - 8, btn_y, btn_w, btn_h),
    }
}

fn draw_thick_line(
    canvas: &mut Canvas,
    mut x0: i32,
    mut y0: i32,
    mut x1: i32,
    mut y1: i32,
    thick: i32,
    color: Color,
    clip: (i32, i32, i32, i32),
) {
    if !clip_line_to_rect(&mut x0, &mut y0, &mut x1, &mut y1, clip) {
        return;
    }
    let half = thick / 2;
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let (cx, cy, cw, ch) = clip;
    loop {
        if x0 >= cx && x0 < cx + cw && y0 >= cy && y0 < cy + ch {
            canvas.fill_rect(x0 - half, y0 - half, thick, thick, color);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    poll_net_response();
    let width = canvas.width();
    let height = canvas.height();
    let layout = geometry(width, height);

    let (
        my_lat,
        my_lon,
        my_accuracy_m,
        my_loc_ready,
        my_loc_is_wps,
        wps_ap_count,
        wps_waiting_scan,
        geo_requested,
        city_buf,
        city_len,
        dest_idx,
        dest_lat,
        dest_lon,
        dest_name_buf,
        dest_name_len,
        mode,
        source,
        zoom_level,
        pan_x,
        pan_y,
        navigating,
        navigation_pending,
        picker_open,
        route_active,
        route_dist_m,
        route_dur_s,
        route_center,
        route_pts,
        route_pts_len,
        net_job,
        search_input_open,
    ) = MAP.with(|m| {
        (
            m.my_lat,
            m.my_lon,
            m.my_accuracy_m,
            m.my_loc_ready,
            m.my_loc_is_wps,
            m.wps_ap_count,
            m.wps_waiting_scan,
            m.geo_requested,
            m.my_city,
            m.my_city_len,
            m.dest_idx,
            m.dest_lat,
            m.dest_lon,
            m.dest_name,
            m.dest_name_len,
            m.mode,
            m.source,
            m.zoom_level,
            m.pan_x,
            m.pan_y,
            m.navigating,
            m.navigation_pending,
            m.picker_open,
            m.route_active,
            m.route_dist_m,
            m.route_dur_s,
            m.route_center,
            m.route_pts,
            m.route_pts_len,
            m.net_job,
            m.search_input_open,
        )
    });

    // Request a best-effort Wi-Fi location when Maps first comes online.
    if !geo_requested && !wps_waiting_scan && net_job == NetJob::None {
        trigger_wps_locate();
    }

    let z = MIN_ZOOM + zoom_level.min(MAX_ZOOM - MIN_ZOOM);
    let dest_name = core::str::from_utf8(&dest_name_buf[..dest_name_len]).unwrap_or("Destination");
    let (mx, my, mw, mh) = layout.map_rect;

    // 1. Edge-to-edge Google Maps Raster Tiles
    canvas.fill_rect(mx, my, mw, mh, theme::rgb(232, 234, 237));

    let focus = if navigating || !route_active {
        (my_lat, my_lon)
    } else {
        route_center
    };
    let (center_wx, center_wy) = latlon_to_world_px(focus.0, focus.1, z);
    let (rotation_sin, rotation_cos) = if navigating {
        navigation_rotation(
            &route_pts,
            route_pts_len,
            my_lat,
            my_lon,
            dest_lat,
            dest_lon,
            z,
        )
    } else {
        (0, ROTATION_SCALE)
    };
    let view_wx0 = center_wx - (mw / 2) as i64 - pan_x as i64;
    let view_wy0 = center_wy - (mh / 2) as i64 - pan_y as i64;

    let tx0 = (view_wx0.div_euclid(256)) as i32;
    let ty0 = (view_wy0.div_euclid(256)) as i32;
    let tx1 = ((view_wx0 + mw as i64 - 1).div_euclid(256)) as i32;
    let ty1 = ((view_wy0 + mh as i64 - 1).div_euclid(256)) as i32;

    let mut missing_tile: Option<(u8, i32, i32)> = None;
    let mut any_tile = false;

    MAP.with(|m| {
        if navigating {
            (any_tile, missing_tile) = draw_rotated_tiles(
                canvas,
                &m.tiles,
                z,
                source,
                mx,
                my,
                mw,
                mh,
                center_wx,
                center_wy,
                rotation_sin,
                rotation_cos,
                pan_x,
                pan_y,
                m.failed_tile,
                time::millis(),
            );
        } else {
            for ty in ty0..=ty1 {
                for tx in tx0..=tx1 {
                    if let Some(tile) = m
                        .tiles
                        .iter()
                        .find(|t| t.z == z && t.x == tx && t.y == ty && t.source == source)
                    {
                        let sx = mx + (tx as i64 * 256 - view_wx0) as i32;
                        let sy = my + (ty as i64 * 256 - view_wy0) as i32;
                        canvas.blit_rgb565(sx, sy, 256, 256, &tile.pixels, layout.map_rect);
                        any_tile = true;
                    } else if missing_tile.is_none() {
                        let recently_failed = m
                            .failed_tile
                            .map(|(fz, fx, fy, until)| {
                                fz == z && fx == tx && fy == ty && time::millis() < until
                            })
                            .unwrap_or(false);
                        if !recently_failed {
                            missing_tile = Some((z, tx, ty));
                        }
                    }
                }
            }
        }
    });

    if let Some((mz, mtx, mty)) = missing_tile {
        if MAP.with(|m| m.net_job == NetJob::None)
            && !picker_open
            && !navigation_pending
            && !wps_waiting_scan
        {
            trigger_tile_fetch(mz, mtx, mty, source);
        }
    }

    // 2. Route Polyline (live street route if fetched, else direct line A -> B)
    if route_active && route_pts_len >= 2 {
        for w in route_pts[..route_pts_len].windows(2) {
            let (wx0, wy0) = latlon_to_world_px(w[0].0, w[0].1, z);
            let (wx1, wy1) = latlon_to_world_px(w[1].0, w[1].1, z);
            let (x0, y0) = world_to_screen(
                wx0, wy0, center_wx, center_wy, rotation_sin, rotation_cos, mx, my, mw, mh, pan_x,
                pan_y,
            );
            let (x1, y1) = world_to_screen(
                wx1, wy1, center_wx, center_wy, rotation_sin, rotation_cos, mx, my, mw, mh, pan_x,
                pan_y,
            );
            draw_thick_line(canvas, x0, y0, x1, y1, 7, theme::rgb(26, 115, 232), layout.map_rect);
            draw_thick_line(canvas, x0, y0, x1, y1, 4, theme::rgb(102, 179, 255), layout.map_rect);
        }
    } else if navigating {
        let (wx0, wy0) = latlon_to_world_px(my_lat, my_lon, z);
        let (wx1, wy1) = latlon_to_world_px(dest_lat, dest_lon, z);
        let (x0, y0) = world_to_screen(
            wx0, wy0, center_wx, center_wy, rotation_sin, rotation_cos, mx, my, mw, mh, pan_x,
            pan_y,
        );
        let (x1, y1) = world_to_screen(
            wx1, wy1, center_wx, center_wy, rotation_sin, rotation_cos, mx, my, mw, mh, pan_x,
            pan_y,
        );
        draw_thick_line(canvas, x0, y0, x1, y1, 5, theme::BLUE, layout.map_rect);
    }

    // 3. Google Maps Blue "My Location" Dot + Accuracy Ring (Web WPS style)
    let (mwx, mwy) = latlon_to_world_px(my_lat, my_lon, z);
    let (my_sx, my_sy) = world_to_screen(
        mwx, mwy, center_wx, center_wy, rotation_sin, rotation_cos, mx, my, mw, mh, pan_x, pan_y,
    );
    if in_rect(my_sx, my_sy, (mx + 12, my + 12, mw - 24, mh - 24)) {
        let m_per_px = (150_000u32 >> z).max(1);
        let halo_r = if my_accuracy_m > 0 {
            ((my_accuracy_m / m_per_px) as i32).clamp(14, 38)
        } else {
            16
        };
        canvas.round_rect_stroke(
            my_sx - halo_r,
            my_sy - halo_r,
            halo_r * 2 + 1,
            halo_r * 2 + 1,
            halo_r,
            theme::rgb(66, 133, 244),
        );
        canvas.round_rect(my_sx - 9, my_sy - 9, 19, 19, 9, theme::rgb(255, 255, 255));
        canvas.round_rect(my_sx - 6, my_sy - 6, 13, 13, 6, theme::rgb(26, 115, 232));
    }

    // 4. Destination Pin (B)
    let (dwx, dwy) = latlon_to_world_px(dest_lat, dest_lon, z);
    let (dx, dy) = world_to_screen(
        dwx, dwy, center_wx, center_wy, rotation_sin, rotation_cos, mx, my, mw, mh, pan_x, pan_y,
    );
    if in_rect(dx, dy, (mx + 10, my + 10, mw - 20, mh - 20)) {
        canvas.round_rect(dx - 9, dy - 9, 19, 19, 9, theme::rgb(255, 255, 255));
        canvas.round_rect(dx - 7, dy - 7, 15, 15, 7, theme::RED);
        canvas.text(dx - 2, dy - 3, "B", 1, theme::rgb(255, 255, 255));
    }

    // 5. Floating Top Search / Navigation Pill
    let (sx, sy, sw, sh) = layout.search_bar;
    if navigating {
        let full_w = sw + layout.mode_chip.2 + 6;
        canvas.round_rect(sx, sy, full_w, sh, 10, theme::rgb(15, 157, 88));
        let mut nav = FmtBuf::<56>::new();
        let mins = if route_active && route_dur_s > 0 {
            ((route_dur_s + 59) / 60).max(1)
        } else {
            let distance = geo_dist_m(my_lat, my_lon, dest_lat, dest_lon);
            ((distance + mode.m_per_min() - 1) / mode.m_per_min()).max(1)
        };
        let _ = write!(nav, "NAV -> {} | {} min", dest_name, mins);
        canvas.text(
            sx + 10,
            sy + 10,
            truncate(nav.as_str(), ((full_w - 20) / 6).max(16) as usize),
            1,
            theme::rgb(255, 255, 255),
        );
    } else {
        canvas.round_rect(sx, sy, sw, sh, 10, theme::surface());
        canvas.round_rect_stroke(sx, sy, sw, sh, 10, theme::border());
        icons::draw(canvas, sx + 8, sy + 6, Icon::Search, 1, theme::accent());

        let city = if city_len > 0 {
            core::str::from_utf8(&city_buf[..city_len]).unwrap_or("My Loc")
        } else if my_loc_ready {
            "My Loc"
        } else {
            "Locating"
        };
        let mut lbl = FmtBuf::<40>::new();
        let _ = write!(lbl, "{} -> {}", city, truncate(dest_name, 18));
        canvas.text(
            sx + 28,
            sy + 10,
            truncate(lbl.as_str(), ((sw - 36) / 6).max(14) as usize),
            1,
            theme::text(),
        );

        components::button(
            canvas,
            layout.mode_chip,
            mode.label(),
            ButtonStyle::Toggle(true),
            components::is_pressed(frame.press_pos, layout.mode_chip, 3),
        );
    }

    // 6. Floating Right Controls (+, -, GPS, ROAD/ALT)
    components::button(canvas, layout.zoom_in_btn, "+", ButtonStyle::Secondary, components::is_pressed(frame.press_pos, layout.zoom_in_btn, 3));
    components::button(canvas, layout.zoom_out_btn, "-", ButtonStyle::Secondary, components::is_pressed(frame.press_pos, layout.zoom_out_btn, 3));
    components::button(canvas, layout.gps_btn, "LOC", ButtonStyle::Toggle(my_loc_ready), components::is_pressed(frame.press_pos, layout.gps_btn, 3));
    components::button(canvas, layout.src_btn, source.label(), ButtonStyle::Secondary, components::is_pressed(frame.press_pos, layout.src_btn, 3));

    // 7. Ultra-slim Floating Bottom Route Bar
    let (shx, shy, shw, shh) = layout.sheet_rect;
    canvas.round_rect(shx, shy, shw, shh, 12, theme::surface());
    canvas.round_rect_stroke(shx, shy, shw, shh, 12, theme::border());

    let dist_m = if route_active && route_dist_m > 0 {
        route_dist_m
    } else {
        geo_dist_m(my_lat, my_lon, dest_lat, dest_lon)
    };
    let mins = if route_active && route_dur_s > 0 {
        ((route_dur_s + 59) / 60).max(1)
    } else {
        ((dist_m + mode.m_per_min() - 1) / mode.m_per_min()).max(1)
    };

    let mut line1 = FmtBuf::<32>::new();
    let _ = write!(line1, "{} min ({}m)", mins, dist_m);
    canvas.text(shx + 10, shy + 9, line1.as_str(), 1, theme::text());

    let mut line2 = FmtBuf::<36>::new();
    if navigation_pending && net_job == NetJob::None {
        let _ = write!(line2, "Preparing route...");
    } else if wps_waiting_scan {
        let _ = write!(line2, "Scanning Wi-Fi APs...");
    } else {
        match net_job {
            NetJob::Wps => {
                let _ = write!(line2, "Wi-Fi locate ({} APs)...", wps_ap_count);
            }
            NetJob::GeoIp => {
                let _ = write!(line2, "IP area only...");
            }
            NetJob::Route => {
                let _ = write!(line2, "Routing...");
            }
            NetJob::Geocode => {
                let _ = write!(line2, "Searching address...");
            }
            NetJob::Tile { .. } => {
                let _ = write!(line2, "Loading...");
            }
            NetJob::None => {
                if navigating {
                    let _ = write!(line2, "{}", i18n::tr(Key::Navigating));
                } else if route_active {
                    let _ = write!(line2, "Google Maps | Route");
                } else if my_loc_is_wps && my_accuracy_m > 0 {
                    let _ = write!(line2, "Wi-Fi ({} AP) +/-{}m", wps_ap_count, my_accuracy_m);
                } else if my_loc_ready {
                    let _ = write!(line2, "Approx area; route blocked");
                } else if any_tile {
                    let _ = write!(line2, "Google Maps Live");
                } else {
                    let _ = write!(line2, "Google Maps");
                }
            }
        }
    }
    canvas.text(
        shx + 10,
        shy + if height < 240 { 20 } else { 26 },
        line2.as_str(),
        1,
        theme::accent(),
    );

    if !navigating && !navigation_pending {
        components::button(
            canvas,
            layout.route_btn,
            "ROUTE",
            ButtonStyle::Toggle(route_active),
            components::is_pressed(frame.press_pos, layout.route_btn, 3),
        );
    }
    components::button(
        canvas,
        layout.go_btn,
        if navigating || navigation_pending {
            i18n::tr(Key::StopNavigation)
        } else {
            i18n::tr(Key::Start)
        },
        if navigating || navigation_pending {
            ButtonStyle::Danger
        } else {
            ButtonStyle::Primary
        },
        components::is_pressed(frame.press_pos, layout.go_btn, 3),
    );

    if picker_open {
        draw_picker(canvas, layout.map_rect, dest_idx, frame);
    }
    if search_input_open {
        draw_search_keyboard(canvas, frame);
    }
}

fn draw_picker(
    canvas: &mut Canvas,
    map_rect: (i32, i32, i32, i32),
    dest_idx: usize,
    frame: &Frame,
) {
    let (mx, my, mw, mh) = map_rect;
    if mh < 240 {
        let panel = (mx + 8, my + 4, mw - 16, mh - 8);
        canvas.round_rect(panel.0, panel.1, panel.2, panel.3, 10, theme::chrome());
        canvas.round_rect_stroke(panel.0, panel.1, panel.2, panel.3, 10, theme::accent());
        canvas.text(mx + 14, my + 8, "DESTINATION", 1, theme::accent());

        let search_rect = (mx + 10, my + 24, (mw - 92).max(1), 22);
        let find_rect = (mx + mw - 70, my + 24, 60, 22);
        let query = MAP.with(|m| m.search_query);
        let query_len = MAP.with(|m| m.search_len);
        let query_text = core::str::from_utf8(&query[..query_len]).unwrap_or("");
        components::text_input(
            canvas,
            search_rect,
            components::TextInputProps {
                value: query_text,
                placeholder: "Search address",
                focused: false,
                masked: false,
                pressed: components::is_pressed(frame.press_pos, search_rect, 2),
                now_ms: time::millis(),
            },
        );
        components::button(
            canvas,
            find_rect,
            "FIND",
            ButtonStyle::Primary,
            components::is_pressed(frame.press_pos, find_rect, 2),
        );

        let row_h = 20;
        let row_count = ((mh - 56) / 22).clamp(0, 3) as usize;
        for row in 0..row_count {
            let idx = picker_node_index(row, true);
            let node = NODES[idx];
            components::list_row(
                canvas,
                (mx + 10, my + 48 + row as i32 * 22, mw - 20, row_h),
                truncate(node.name, 24),
                if idx < 5 { "HN" } else { "HCMC" },
                if idx == dest_idx { theme::GREEN } else { theme::text_dim() },
                idx == dest_idx,
            );
        }
        return;
    }

    canvas.round_rect(mx + 12, my + 42, mw - 24, mh - 96, 12, theme::chrome());
    canvas.round_rect_stroke(mx + 12, my + 42, mw - 24, mh - 96, 12, theme::accent());
    canvas.text(mx + 24, my + 52, "CHOOSE DESTINATION", 1, theme::accent());

    let query = MAP.with(|m| m.search_query);
    let query_len = MAP.with(|m| m.search_len);
    let query_text = core::str::from_utf8(&query[..query_len]).unwrap_or("");
    let search_rect = (mx + 20, my + 68, mw - 40, 26);
    components::text_input(
        canvas,
        search_rect,
        components::TextInputProps {
            value: query_text,
            placeholder: "Search an address",
            focused: false,
            masked: false,
            pressed: components::is_pressed(frame.press_pos, search_rect, 2),
            now_ms: time::millis(),
        },
    );
    components::button(
        canvas,
        (mx + mw - 82, my + 98, 58, 24),
        "FIND",
        ButtonStyle::Primary,
        components::is_pressed(frame.press_pos, (mx + mw - 82, my + 98, 58, 24), 2),
    );

    let row_h = 22;
    let max_rows = ((mh - 164) / row_h).min(NODE_COUNT as i32).max(1) as usize;
    for (i, n) in NODES.iter().take(max_rows).enumerate() {
        let ry = my + 126 + i as i32 * row_h;
        components::list_row(
            canvas,
            (mx + 20, ry, mw - 40, row_h - 2),
            truncate(n.name, 26),
            if i < 5 { "HN" } else { "HCMC" },
            if i == dest_idx { theme::GREEN } else { theme::text_dim() },
            i == dest_idx,
        );
    }
}

fn picker_node_index(row: usize, compact: bool) -> usize {
    if compact {
        [0, 5, 9].get(row).copied().unwrap_or(row)
    } else {
        row
    }
}

fn draw_search_keyboard(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let top = super::super::screens::top_bar_h(height);
    let query = MAP.with(|m| m.search_query);
    let query_len = MAP.with(|m| m.search_len);
    let mode = MAP.with(|m| m.search_kb_mode);
    let text = core::str::from_utf8(&query[..query_len]).unwrap_or("");
    let compact = height < 240;
    canvas.fill_rect(0, top, width, height - top, theme::chrome());
    canvas.text(12, top + 8, "SEARCH ADDRESS", 1, theme::accent());
    let input = if compact {
        (12, top + 24, width - 24, 22)
    } else {
        (12, top + 26, width - 24, 34)
    };
    components::text_input(
        canvas,
        input,
        components::TextInputProps {
            value: text,
            placeholder: "Enter street, city, or place",
            focused: true,
            masked: false,
            pressed: false,
            now_ms: frame.now_ms,
        },
    );
    components::button(
        canvas,
        (width - 72, top + if compact { 2 } else { 3 }, 60, 20),
        "CANCEL",
        ButtonStyle::Danger,
        components::is_pressed(
            frame.press_pos,
            (width - 72, top + if compact { 2 } else { 3 }, 60, 20),
            2,
        ),
    );
    components::keyboard(
        canvas,
        width,
        top + if compact { 48 } else { 72 },
        height - FOOTER - if compact { 2 } else { 10 },
        8,
        mode,
        "FIND",
        frame.press_pos,
    );
}

pub fn can_pan(x: i32, y: i32, width: i32, height: i32) -> bool {
    if MAP.with(|m| m.picker_open) {
        return false;
    }
    let l = geometry(width, height);
    in_rect(x, y, l.map_rect)
        && !in_rect(x, y, l.search_bar)
        && !in_rect(x, y, l.mode_chip)
        && !in_rect(x, y, l.sheet_rect)
        && !in_rect(x, y, l.zoom_in_btn)
        && !in_rect(x, y, l.zoom_out_btn)
        && !in_rect(x, y, l.gps_btn)
        && !in_rect(x, y, l.src_btn)
}

pub fn on_pan(dx: i32, dy: i32) {
    MAP.with(|m| {
        m.pan_x = (m.pan_x + dx).clamp(-600, 600);
        m.pan_y = (m.pan_y + dy).clamp(-600, 600);
    });
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let l = geometry(width, height);
    let picker_open = MAP.with(|m| m.picker_open);

    if MAP.with(|m| m.search_input_open) {
        let top = super::super::screens::top_bar_h(height);
        let compact = height < 240;
        let cancel = (width - 72, top + if compact { 2 } else { 3 }, 60, 20);
        if in_rect(x, y, cancel) {
            MAP.with(|m| m.search_input_open = false);
            return;
        }
        if let Some(event) = components::keyboard_touch(
            x,
            y,
            width,
            top + if compact { 48 } else { 72 },
            height - FOOTER - if compact { 2 } else { 10 },
            8,
            MAP.with(|m| m.search_kb_mode),
            "FIND",
        ) {
            on_search_keyboard_event(event);
        }
        return;
    }

    if picker_open {
        let (mx, my, mw, mh) = l.map_rect;
        let compact = mh < 240;
        let search_rect = if compact {
            (mx + 10, my + 24, (mw - 92).max(1), 22)
        } else {
            (mx + 20, my + 68, mw - 40, 26)
        };
        if in_rect(x, y, search_rect) {
            MAP.with(|m| {
                m.search_kb_mode = 0;
                m.search_input_open = true;
            });
            return;
        }
        let find_rect = if compact {
            (mx + mw - 70, my + 24, 60, 22)
        } else {
            (mx + mw - 82, my + 98, 58, 24)
        };
        if in_rect(x, y, find_rect) {
            trigger_geocode();
            return;
        }
        let row_h = if compact { 20 } else { 22 };
        let max_rows = if compact {
            ((mh - 56) / 22).clamp(0, 3) as usize
        } else {
            ((mh - 164) / row_h).min(NODE_COUNT as i32).max(1) as usize
        };
        for i in 0..max_rows {
            let ry = if compact {
                my + 48 + i as i32 * 22
            } else {
                my + 126 + i as i32 * row_h
            };
            let row_rect = if compact {
                (mx + 10, ry, mw - 20, row_h)
            } else {
                (mx + 20, ry, mw - 40, row_h - 2)
            };
            if in_rect(x, y, row_rect) {
                MAP.with(|m| {
                    select_destination(m, picker_node_index(i, compact));
                    m.picker_open = false;
                });
                show_toast(NODES[i].name);
                return;
            }
        }
        MAP.with(|m| m.picker_open = false);
        return;
    }

    if in_rect(x, y, l.search_bar) {
        MAP.with(|m| {
            stop_navigation(m);
            m.picker_open = true;
        });
        return;
    }

    if in_rect(x, y, l.mode_chip) {
        let mode = MAP.with(|m| {
            stop_navigation(m);
            m.mode = m.mode.next();
            m.route_active = false;
            m.mode
        });
        show_toast(mode.label());
        return;
    }

    if in_rect(x, y, l.zoom_in_btn) {
        let z = MAP.with(|m| {
            m.zoom_level = (m.zoom_level + 1).min(MAX_ZOOM - MIN_ZOOM);
            m.pan_x = 0;
            m.pan_y = 0;
            MIN_ZOOM + m.zoom_level
        });
        let mut msg = FmtBuf::<16>::new();
        let _ = write!(msg, "Zoom z={}", z);
        show_toast(msg.as_str());
        return;
    }

    if in_rect(x, y, l.zoom_out_btn) {
        let z = MAP.with(|m| {
            m.zoom_level = m.zoom_level.saturating_sub(1);
            m.pan_x = 0;
            m.pan_y = 0;
            MIN_ZOOM + m.zoom_level
        });
        let mut msg = FmtBuf::<16>::new();
        let _ = write!(msg, "Zoom z={}", z);
        show_toast(msg.as_str());
        return;
    }

    if in_rect(x, y, l.src_btn) {
        let src = MAP.with(|m| {
            m.source = match m.source {
                MapSource::GoogleRoad => MapSource::GoogleAlt,
                MapSource::GoogleAlt => MapSource::GoogleRoad,
            };
            m.failed_tile = None;
            m.source
        });
        show_toast(match src {
            MapSource::GoogleRoad => "Google Road",
            MapSource::GoogleAlt => "Google Alt",
        });
        return;
    }

    if in_rect(x, y, l.gps_btn) {
        MAP.with(|m| {
            m.pan_x = 0;
            m.pan_y = 0;
            m.geo_requested = false;
            m.wps_waiting_scan = false;
        });
        trigger_wps_locate();
        show_toast("Scanning Wi-Fi APs...");
        return;
    }

    if in_rect(x, y, l.route_btn) {
        trigger_route_fetch(true);
        return;
    }

    if in_rect(x, y, l.go_btn) {
        let action = MAP.with(|m| {
            if m.navigating || m.navigation_pending {
                stop_navigation(m);
                0
            } else if m.route_active {
                m.navigating = true;
                m.navigation_preview_zoom = m.zoom_level;
                                        m.zoom_level = navigation_zoom();
                m.pan_x = 0;
                m.pan_y = 0;
                1
            } else {
                m.navigation_pending = true;
                m.pan_x = 0;
                m.pan_y = 0;
                2
            }
        });
        match action {
            0 => show_toast("Navigation stopped"),
            1 => show_toast("Navigation started"),
            _ => {
                show_toast("Preparing route...");
                #[cfg(feature = "drv-wifi-s3")]
                poll_net_response();
                #[cfg(not(feature = "drv-wifi-s3"))]
                {
                    MAP.with(|m| m.navigation_pending = false);
                    show_toast("Directions require Wi-Fi");
                }
            }
        }
    }
}

pub fn on_search_keyboard_event(event: components::KeyboardEvent) {
    match event {
        components::KeyboardEvent::Mode(mode) => MAP.with(|m| m.search_kb_mode = mode),
        components::KeyboardEvent::Backspace => MAP.with(|m| {
            if m.search_len > 0 {
                m.search_len -= 1;
                m.search_query[m.search_len] = 0;
            }
        }),
        components::KeyboardEvent::Char(byte) => MAP.with(|m| {
            if m.search_len < m.search_query.len()
                && (byte.is_ascii_graphic() || byte == b' ')
            {
                m.search_query[m.search_len] = byte;
                m.search_len += 1;
            }
        }),
        components::KeyboardEvent::Submit => trigger_geocode(),
    }
}

pub fn search_input_active() -> bool {
    MAP.with(|m| m.search_input_open)
}

pub fn cancel_search_input() -> bool {
    MAP.with(|m| {
        if m.search_input_open {
            m.search_input_open = false;
            true
        } else {
            false
        }
    })
}

fn trigger_geocode() {
    #[cfg(feature = "drv-wifi-s3")]
    {
        use crate::drivers::net_s3;
        if !net_s3::is_online() {
            show_toast("Connect Wi-Fi first");
            return;
        }
        let query = MAP.with(|m| {
            m.search_input_open = false;
            core::str::from_utf8(&m.search_query[..m.search_len])
                .unwrap_or("")
                .to_string()
        });
        if query.trim().is_empty() {
            show_toast("Enter an address");
            return;
        }

        let mut path = String::with_capacity(query.len().saturating_mul(3) + 32);
        path.push_str("/search?q=");
        for byte in query.trim().bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                path.push(byte as char);
            } else {
                let _ = write!(path, "%{byte:02X}");
            }
        }
        path.push_str("&format=jsonv2&limit=1");
        if net_s3::request_https_get("nominatim.openstreetmap.org", 443, path.as_str()) {
            MAP.with(|m| m.net_job = NetJob::Geocode);
            show_toast("Searching address...");
        } else {
            MAP.with(|m| m.search_input_open = true);
            show_toast("Network busy; try again");
        }
    }
    #[cfg(not(feature = "drv-wifi-s3"))]
    show_toast("Address search requires Wi-Fi");
}

fn trigger_wps_locate() {
    #[cfg(feature = "drv-wifi-s3")]
    {
        use crate::drivers::{net_s3, wifi_s3};
        if !net_s3::is_online() {
            return;
        }
        MAP.with(|m| {
            m.geo_requested = true;
            m.wps_waiting_scan = true;
            m.wps_ap_count = 0;
            m.my_loc_is_wps = false;
        });
        if !wifi_s3::is_scanning() && !wifi_s3::request_scan() {
            MAP.with(|m| {
                m.geo_requested = false;
                m.wps_waiting_scan = false;
            });
            trigger_geoip_fetch();
        }
    }
}

#[cfg(feature = "drv-wifi-s3")]
fn send_wps_https_post() {
    use crate::drivers::{net_s3, wifi_s3};
    if !net_s3::is_online() {
        return;
    }
    let (aps, count) = wifi_s3::aps();
    let mut json = alloc::string::String::with_capacity(768);
    json.push_str("{\"wifiAccessPoints\":[");
    let mut added = 0u8;
    let mut seen_bssids = [[0u8; 6]; wifi_s3::MAX_APS];
    for ap in aps.iter().take(count) {
        let b = ap.bssid;
        let ssid = &ap.ssid[..ap.ssid_len as usize];
        if b == [0; 6]
            || b == [0xff; 6]
            || b[0] & 1 != 0
            || ssid.is_empty()
            || ssid.ends_with(b"_nomap")
            || !(-100..=-10).contains(&ap.rssi)
            || seen_bssids[..added as usize].contains(&b)
        {
            continue;
        }
        seen_bssids[added as usize] = b;
        if added > 0 {
            json.push(',');
        }
        let _ = write!(
            json,
            "{{\"macAddress\":\"{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}\",\"signalStrength\":{},\"channel\":{}}}",
            b[0], b[1], b[2], b[3], b[4], b[5], ap.rssi, ap.channel
        );
        added += 1;
    }
    if added < 2 {
        crate::kprintln!("maps: Wi-Fi locate skipped ({} usable APs)", added);
        trigger_geoip_fetch();
        return;
    }
    json.push_str("],\"fallbacks\":{\"lacf\":false,\"ipf\":false}}");

    if net_s3::request_https_post(
        "api.beacondb.net",
        443,
        "/v1/geolocate",
        "application/json",
        json.as_bytes(),
    ) {
        crate::kprintln!("maps: WPS query sent ({} Wi-Fi APs via HTTPS)", added);
        MAP.with(|m| {
            m.wps_ap_count = added;
            m.net_job = NetJob::Wps;
        });
    } else {
        trigger_geoip_fetch();
    }
}

fn trigger_geoip_fetch() {
    #[cfg(feature = "drv-wifi-s3")]
    {
        use crate::drivers::net_s3;
        if !net_s3::is_online() {
            return;
        }
        if net_s3::request_http_get("ip-api.com", 80, "/json/?fields=status,lat,lon,city") {
            MAP.with(|m| {
                m.geo_requested = true;
                m.net_job = NetJob::GeoIp;
            });
        }
    }
}

fn trigger_tile_fetch(z: u8, x: i32, y: i32, source: MapSource) {
    #[cfg(feature = "drv-wifi-s3")]
    {
        use crate::drivers::net_s3;
        if !net_s3::is_online() {
            return;
        }
        let hl = match i18n::lang() {
            i18n::Language::Vi => "vi",
            i18n::Language::Zh => "zh-CN",
            i18n::Language::En => "en",
        };
        let lyrs = match source {
            MapSource::GoogleRoad => "m",
            MapSource::GoogleAlt => "r",
        };
        let mut path = FmtBuf::<96>::new();
        let _ = write!(path, "/vt/lyrs={}&hl={}&x={}&y={}&z={}", lyrs, hl, x, y, z);
        if net_s3::request_http_get("mt1.google.com", 80, path.as_str()) {
            MAP.with(|m| m.net_job = NetJob::Tile { z, x, y, source });
        }
    }
    #[cfg(not(feature = "drv-wifi-s3"))]
    {
        let _ = (z, x, y, source);
    }
}

fn trigger_route_fetch(show_feedback: bool) -> bool {
    #[cfg(feature = "drv-wifi-s3")]
    {
        use crate::drivers::net_s3;
        if !net_s3::is_online() {
            MAP.with(|m| m.navigation_pending = false);
            if show_feedback {
                show_toast("Connect Wi-Fi first");
            }
            return false;
        }
        let (location_is_wifi, lat0, lon0, dest_lat, dest_lon, mode) = MAP.with(|m| {
            (
                m.my_loc_ready && m.my_loc_is_wps,
                m.my_lat,
                m.my_lon,
                m.dest_lat,
                m.dest_lon,
                m.mode,
            )
        });
        if !location_is_wifi {
            MAP.with(|m| m.navigation_pending = false);
            show_toast("Approx area is too rough; scan Wi-Fi first");
            return false;
        }
        let (host, prefix) = match mode {
            TravelMode::Walk => ("routing.openstreetmap.de", "/routed-foot"),
            TravelMode::Car | TravelMode::Moto => ("router.project-osrm.org", ""),
        };
        let mut path = FmtBuf::<160>::new();
        let _ = write!(
            path,
            "{}/route/v1/driving/{}.{:06},{}.{:06};{}.{:06},{}.{:06}?overview=full&geometries=polyline",
            prefix,
            lon0 / 1_000_000,
            (lon0 % 1_000_000).abs(),
            lat0 / 1_000_000,
            (lat0 % 1_000_000).abs(),
            dest_lon / 1_000_000,
            (dest_lon % 1_000_000).abs(),
            dest_lat / 1_000_000,
            (dest_lat % 1_000_000).abs(),
        );
        if net_s3::request_http_get(host, 80, path.as_str()) {
            MAP.with(|m| m.net_job = NetJob::Route);
            if show_feedback {
                show_toast("Calculating route...");
            }
            true
        } else {
            MAP.with(|m| m.navigation_pending = false);
            show_toast("Network busy; retry route");
            false
        }
    }
    #[cfg(not(feature = "drv-wifi-s3"))]
    {
        if show_feedback {
            show_toast("Directions require Wi-Fi");
        }
        false
    }
}

fn poll_net_response() {
    #[cfg(feature = "drv-wifi-s3")]
    {
        use crate::drivers::{
            net_s3::{self, HttpStatus},
            wifi_s3,
        };

        // If waiting for Wi-Fi BSSID scan to complete before WPS HTTPS POST:
        let waiting_scan = MAP.with(|m| m.wps_waiting_scan);
        if waiting_scan && !wifi_s3::is_scanning() {
            let job_idle = MAP.with(|m| m.net_job == NetJob::None);
            if job_idle {
                MAP.with(|m| m.wps_waiting_scan = false);
                send_wps_https_post();
                return;
            }
        }

        let job = MAP.with(|m| m.net_job);
        if job == NetJob::None {
            let navigation_pending = MAP.with(|m| m.navigation_pending);
            if navigation_pending {
                if !net_s3::is_online() {
                    MAP.with(|m| m.navigation_pending = false);
                    show_toast("Connect Wi-Fi first");
                } else {
                    let _ = trigger_route_fetch(false);
                }
            }
            return;
        }
        match net_s3::http_status() {
            HttpStatus::Done => {
                let body = net_s3::take_http_body();
                match job {
                    NetJob::Geocode => {
                        if let Some((lat, lon, name)) = parse_nominatim_json(&body) {
                            MAP.with(|m| {
                                m.dest_lat = lat;
                                m.dest_lon = lon;
                                m.dest_idx = NODE_COUNT;
                                m.dest_name = [0; 48];
                                let len = name.len().min(m.dest_name.len());
                                let len = (0..=len)
                                    .rev()
                                    .find(|&end| name.is_char_boundary(end))
                                    .unwrap_or(0);
                                m.dest_name[..len].copy_from_slice(&name.as_bytes()[..len]);
                                m.dest_name_len = len;
                                m.route_active = false;
                                m.route_pts_len = 0;
                                m.pan_x = 0;
                                m.pan_y = 0;
                                m.net_job = NetJob::None;
                                m.picker_open = false;
                            });
                            show_toast("Address found; tap ROUTE");
                        } else {
                            MAP.with(|m| m.net_job = NetJob::None);
                            show_toast("Address not found");
                        }
                    }
                    NetJob::Wps => {
                        if let Some((lat, lon, acc_m, is_wifi)) = parse_wps_json(&body) {
                            let ap_cnt = MAP.with(|m| {
                                m.my_lat = lat;
                                m.my_lon = lon;
                                m.my_accuracy_m = if is_wifi { acc_m } else { 0 };
                                m.my_loc_ready = true;
                                m.my_loc_is_wps = is_wifi;
                                let label = if is_wifi { "Wi-Fi location" } else { "Approx area" };
                                m.my_city = [0; 24];
                                let n = label.len().min(24);
                                m.my_city[..n].copy_from_slice(&label.as_bytes()[..n]);
                                m.my_city_len = n;
                                if m.dest_idx < NODE_COUNT && lat > 16_000_000 && m.dest_idx >= 5 {
                                    select_destination(m, 0);
                                } else if m.dest_idx < NODE_COUNT && lat <= 16_000_000 && m.dest_idx < 5 {
                                    select_destination(m, 7);
                                }
                                m.pan_x = 0;
                                m.pan_y = 0;
                                m.route_active = false;
                                m.net_job = NetJob::None;
                                m.wps_ap_count
                            });
                            crate::kprintln!(
                                "maps: {} located ({}.{:06}, {}.{:06}) acc={}m ({} APs)",
                                if is_wifi { "WPS" } else { "IP-fallback" },
                                lat / 1_000_000,
                                (lat % 1_000_000).abs(),
                                lon / 1_000_000,
                                (lon % 1_000_000).abs(),
                                acc_m,
                                ap_cnt
                            );
                            let mut msg = FmtBuf::<36>::new();
                            if is_wifi {
                                let _ = write!(msg, "Wi-Fi: +/-{}m ({} APs)", acc_m, ap_cnt);
                            } else {
                                let _ = write!(msg, "Approx area; not for routing");
                            }
                            show_toast(msg.as_str());
                        } else {
                            crate::kprintln!("maps: WPS parse failed, falling back to ip-api");
                            MAP.with(|m| m.net_job = NetJob::None);
                            trigger_geoip_fetch();
                        }
                    }
                    NetJob::GeoIp => {
                        if let Some((lat, lon, city)) = parse_geoip_json(&body) {
                            MAP.with(|m| {
                                m.my_lat = lat;
                                m.my_lon = lon;
                                m.my_loc_ready = true;
                                m.my_loc_is_wps = false;
                                m.my_accuracy_m = 0;
                                m.my_city = [0; 24];
                                let n = city.len().min(24);
                                m.my_city[..n].copy_from_slice(&city.as_bytes()[..n]);
                                m.my_city_len = n;
                                // Auto-pick a local landmark in the same region (North vs South VN).
                                if m.dest_idx < NODE_COUNT && lat > 16_000_000 && m.dest_idx >= 5 {
                                    select_destination(m, 0);
                                } else if m.dest_idx < NODE_COUNT && lat <= 16_000_000 && m.dest_idx < 5 {
                                    select_destination(m, 7);
                                }
                                m.pan_x = 0;
                                m.pan_y = 0;
                                m.route_active = false;
                                m.net_job = NetJob::None;
                            });
                            let mut msg = FmtBuf::<32>::new();
                            let _ = write!(msg, "IP area: {}", MAP.with(|m| {
                                let mut b = FmtBuf::<24>::new();
                                let _ = write!(b, "{}", m.city_str());
                                b
                            }).as_str());
                            show_toast(msg.as_str());
                        } else {
                            MAP.with(|m| m.net_job = NetJob::None);
                        }
                    }
                    NetJob::Route => {
                        if let Some((dist_m, dur_s, pts, len)) = parse_route_json(&body) {
                            let (width, height) = crate::gui::resolution();
                            let route_view = fit_route_view(&pts, len, width, height);
                            let navigation_started = MAP.with(|m| {
                                m.route_active = len >= 2;
                                m.route_dist_m = dist_m;
                                m.route_dur_s = dur_s;
                                m.route_pts = pts;
                                m.route_pts_len = len;
                                let should_navigate = m.navigation_pending && len >= 2;
                                m.navigation_pending = false;
                                if let Some((zoom_level, center)) = route_view {
                                    if should_navigate {
                                        m.navigation_preview_zoom = zoom_level;
                                                        m.zoom_level = navigation_zoom();
                                    } else {
                                        m.zoom_level = zoom_level;
                                    }
                                    m.route_center = center;
                                    m.pan_x = 0;
                                    m.pan_y = 0;
                                }
                                m.navigating = should_navigate;
                                m.net_job = NetJob::None;
                                m.navigating
                            });
                            show_toast(if navigation_started {
                                "Navigation started"
                            } else if len >= 2 {
                                "Route ready"
                            } else {
                                "Route unavailable"
                            });
                        } else {
                            MAP.with(|m| {
                                m.net_job = NetJob::None;
                                m.navigation_pending = false;
                            });
                            show_toast("Route unavailable");
                        }
                    }
                    NetJob::Tile { z, x, y, source } => {
                        if let Some(decoded) = super::super::png_dec::decode_png_rgb565(&body) {
                            if decoded.width == 256 && decoded.height == 256 {
                                MAP.with(|m| {
                                    if m.tiles.len() >= MAX_TILES {
                                        m.tiles.remove(0);
                                    }
                                    m.tiles.push(CachedTile {
                                        z,
                                        x,
                                        y,
                                        source,
                                        pixels: decoded.pixels,
                                    });
                                    m.net_job = NetJob::None;
                                });
                                return;
                            }
                        }
                        MAP.with(|m| {
                            m.net_job = NetJob::None;
                            m.failed_tile = Some((z, x, y, time::millis() + 8000));
                        });
                    }
                    NetJob::None => {}
                }
            }
            HttpStatus::Error => {
                let err = net_s3::http_error();
                MAP.with(|m| {
                    if let NetJob::Tile { z, x, y, .. } = job {
                        m.failed_tile = Some((z, x, y, time::millis() + 8000));
                    }
                    if job == NetJob::Route {
                        m.navigation_pending = false;
                        m.navigating = false;
                    }
                    m.net_job = NetJob::None;
                });
                if job == NetJob::Wps {
                    crate::kprintln!("maps: WPS error ({}), falling back to ip-api", err);
                    trigger_geoip_fetch();
                } else if job == NetJob::Geocode {
                    show_toast("Address lookup failed");
                } else if job == NetJob::Route {
                    show_toast("Route request failed");
                }
            }
            _ => {}
        }
    }
}

#[cfg(feature = "drv-wifi-s3")]
fn parse_wps_json(body: &[u8]) -> Option<(i32, i32, u32, bool)> {
    let text = core::str::from_utf8(body).ok()?;
    let lat = find_json_microdeg(text, "\"lat\":")?;
    let lon = find_json_microdeg(text, "\"lng\":")?;
    if !(-90_000_000..=90_000_000).contains(&lat)
        || !(-180_000_000..=180_000_000).contains(&lon)
    {
        return None;
    }
    let acc = find_json_num(text, "\"accuracy\":")?;
    let is_wifi = !text.contains("\"fallback\"");
    Some((lat, lon, acc, is_wifi))
}

#[cfg(feature = "drv-wifi-s3")]
fn parse_geoip_json(body: &[u8]) -> Option<(i32, i32, &str)> {
    let text = core::str::from_utf8(body).ok()?;
    let lat = find_json_microdeg(text, "\"lat\":")?;
    let lon = find_json_microdeg(text, "\"lon\":")?;
    let city = find_json_str(text, "\"city\":\"").unwrap_or("My Loc");
    Some((lat, lon, city))
}

#[cfg(feature = "drv-wifi-s3")]
fn parse_nominatim_json(body: &[u8]) -> Option<(i32, i32, &str)> {
    let text = core::str::from_utf8(body).ok()?;
    let lat = parse_microdeg(find_json_str(text, "\"lat\":\"")?)?;
    let lon = parse_microdeg(find_json_str(text, "\"lon\":\"")?)?;
    let name = find_json_str(text, "\"name\":\"")
        .or_else(|| find_json_str(text, "\"display_name\":\""))?;
    Some((lat, lon, name))
}

#[cfg(feature = "drv-wifi-s3")]
fn find_json_str<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let pos = text.find(key)?;
    let rest = &text[pos + key.len()..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

#[cfg(feature = "drv-wifi-s3")]
fn find_json_microdeg(text: &str, key: &str) -> Option<i32> {
    let pos = text.find(key)?;
    let rest = text[pos + key.len()..].trim_start();
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
        .unwrap_or(rest.len());
    parse_microdeg(&rest[..end])
}

#[cfg(feature = "drv-wifi-s3")]
fn append_route_point(
    point: (i32, i32),
    points: &mut [(i32, i32); MAX_ROUTE_POINTS],
    len: &mut usize,
    stride: &mut usize,
    seen: &mut usize,
    last_point: &mut Option<(i32, i32)>,
) {
    *last_point = Some(point);
    if *seen % *stride == 0 {
        if *len == points.len() {
            let mut write = 1;
            let mut read = 2;
            while read < *len {
                points[write] = points[read];
                write += 1;
                read += 2;
            }
            *len = write;
            *stride = stride.saturating_mul(2);
        }
        if *seen % *stride == 0 && *len < points.len() {
            points[*len] = point;
            *len += 1;
        }
    }
    *seen += 1;
}

#[cfg(feature = "drv-wifi-s3")]
fn finish_route_points(
    points: &mut [(i32, i32); MAX_ROUTE_POINTS],
    len: &mut usize,
    last_point: Option<(i32, i32)>,
) {
    if let Some(last) = last_point {
        if *len == 0 {
            points[0] = last;
            *len = 1;
        } else if points[*len - 1] != last {
            if *len < points.len() {
                points[*len] = last;
                *len += 1;
            } else {
                points[*len - 1] = last;
            }
        }
    }
}

#[cfg(feature = "drv-wifi-s3")]
fn decode_polyline_delta(bytes: &[u8], pos: &mut usize) -> Option<i64> {
    let mut result = 0u64;
    let mut shift = 0;
    loop {
        let byte = *bytes.get(*pos)?;
        let value = if byte == b'\\' {
            if bytes.get(*pos + 1) != Some(&b'\\') {
                return None;
            }
            *pos += 2;
            b'\\'
        } else {
            *pos += 1;
            byte
        };
        let value = value.checked_sub(63)? as u64;
        result |= (value & 0x1f) << shift;
        if value < 0x20 {
            break;
        }
        shift += 5;
        if shift > 60 {
            return None;
        }
    }
    let magnitude = (result >> 1) as i64;
    Some(if result & 1 == 0 {
        magnitude
    } else {
        !magnitude
    })
}

#[cfg(feature = "drv-wifi-s3")]
fn parse_route_json(
    body: &[u8],
) -> Option<(u32, u32, [(i32, i32); MAX_ROUTE_POINTS], usize)> {
    let text = core::str::from_utf8(body).ok()?;
    let dist_m = find_json_num(text, "\"distance\":")?;
    let dur_s = find_json_num(text, "\"duration\":")?;

    let mut pts = [(0i32, 0i32); MAX_ROUTE_POINTS];
    let mut len = 0usize;
    let mut stride = 1usize;
    let mut seen = 0usize;
    let mut last_point = None;

    if let Some(gpos) = text.find("\"geometry\":\"") {
        let bytes = text.as_bytes();
        let mut pos = gpos + "\"geometry\":\"".len();
        let mut lat = 0i64;
        let mut lon = 0i64;
        while pos < bytes.len() && bytes[pos] != b'"' {
            let Some(dlat) = decode_polyline_delta(bytes, &mut pos) else {
                break;
            };
            let Some(dlon) = decode_polyline_delta(bytes, &mut pos) else {
                break;
            };
            lat += dlat;
            lon += dlon;
            append_route_point(
                ((lat * 10) as i32, (lon * 10) as i32),
                &mut pts,
                &mut len,
                &mut stride,
                &mut seen,
                &mut last_point,
            );
        }
        if bytes.get(pos) != Some(&b'"') {
            return None;
        }
    } else if let Some(cpos) = text.find("\"coordinates\":[") {
        let mut s = &text[cpos + "\"coordinates\":[".len()..];
        while let Some(open) = s.find('[') {
            let after_open = &s[open + 1..];
            let Some(close) = after_open.find(']') else {
                break;
            };
            let pair = &after_open[..close];
            if let Some(comma) = pair.find(',') {
                if let (Some(lon), Some(lat)) = (
                    parse_microdeg(pair[..comma].trim()),
                    parse_microdeg(pair[comma + 1..].trim()),
                ) {
                    append_route_point(
                        (lat, lon),
                        &mut pts,
                        &mut len,
                        &mut stride,
                        &mut seen,
                        &mut last_point,
                    );
                }
            }
            s = &after_open[close + 1..];
            if s.starts_with(']') {
                break;
            }
        }
    }
    finish_route_points(&mut pts, &mut len, last_point);
    Some((dist_m, dur_s, pts, len))
}

fn navigation_zoom() -> u8 {
    MAX_ZOOM - MIN_ZOOM
}

#[cfg(feature = "drv-wifi-s3")]
fn fit_route_view(
    points: &[(i32, i32); MAX_ROUTE_POINTS],
    len: usize,
    width: usize,
    height: usize,
) -> Option<(u8, (i32, i32))> {
    if len < 2 {
        return None;
    }

    let mut min_lat = i32::MAX;
    let mut max_lat = i32::MIN;
    let mut min_lon = i32::MAX;
    let mut max_lon = i32::MIN;
    for &(lat, lon) in points.iter().take(len.min(points.len())) {
        min_lat = min_lat.min(lat);
        max_lat = max_lat.max(lat);
        min_lon = min_lon.min(lon);
        max_lon = max_lon.max(lon);
    }

    let lat_span = (max_lat - min_lat) as f64 / 1_000_000.0;
    let lon_span = (max_lon - min_lon) as f64 / 1_000_000.0;
    let center_lat = ((min_lat + max_lat) as f64 / 2_000_000.0).to_radians();
    let cos_lat = sin_approx(core::f64::consts::FRAC_PI_2 - center_lat)
        .abs()
        .max(0.2);
    let map = geometry(width as i32, height as i32).map_rect;
    let compact = height < 240;
    let available_width = (map.2 - if compact { 56 } else { 44 }).max(32) as f64;
    let available_height = (map.3 - if compact { 44 } else { 60 }).max(32) as f64;

    for zoom in (MIN_ZOOM..=MAX_ZOOM).rev() {
        let pixels_per_degree = 256.0 * ((1u32 << zoom) as f64) / 360.0;
        if lon_span * pixels_per_degree <= available_width * 0.9
            && lat_span * pixels_per_degree / cos_lat <= available_height * 0.9
        {
            return Some((
                zoom - MIN_ZOOM,
                ((min_lat + max_lat) / 2, (min_lon + max_lon) / 2),
            ));
        }
    }
    Some((
        0,
        ((min_lat + max_lat) / 2, (min_lon + max_lon) / 2),
    ))
}

#[cfg(feature = "drv-wifi-s3")]
fn find_json_num(text: &str, key: &str) -> Option<u32> {
    let pos = text.find(key)?;
    let rest = text[pos + key.len()..].trim_start();
    let mut val = 0u32;
    let mut any = false;
    for b in rest.bytes() {
        if b.is_ascii_digit() {
            val = val.saturating_mul(10).saturating_add((b - b'0') as u32);
            any = true;
        } else {
            break;
        }
    }
    if any { Some(val) } else { None }
}

#[cfg(feature = "drv-wifi-s3")]
fn parse_microdeg(s: &str) -> Option<i32> {
    let neg = s.starts_with('-');
    let s = if neg { &s[1..] } else { s };
    let dot = s.find('.')?;
    let whole: i32 = s[..dot].parse().ok()?;
    let frac_str = &s[dot + 1..];
    let mut frac = 0i32;
    let mut digits = 0u32;
    for b in frac_str.bytes() {
        if b.is_ascii_digit() && digits < 6 {
            frac = frac * 10 + (b - b'0') as i32;
            digits += 1;
        } else if !b.is_ascii_digit() {
            break;
        }
    }
    while digits < 6 {
        frac *= 10;
        digits += 1;
    }
    let val = whole * 1_000_000 + frac;
    Some(if neg { -val } else { val })
}
