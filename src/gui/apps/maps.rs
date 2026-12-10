//! Full-bleed Google Maps Raster Tile + Internet IP Geolocation + Live Routing Navigator.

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

#[derive(Clone, Copy)]
struct MapNode {
    name: &'static str,
    short: &'static str,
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

/// Popular landmarks (Hanoi & HCMC) for quick destination selection.
const NODES: [MapNode; NODE_COUNT] = [
    MapNode { name: "Hoan Kiem Lake", short: "HoanKiem", lat: 21_028_500, lon: 105_854_200 },
    MapNode { name: "Hanoi Opera House", short: "HN Opera", lat: 21_024_300, lon: 105_857_600 },
    MapNode { name: "Ba Dinh Square", short: "Ba Dinh", lat: 21_036_800, lon: 105_834_700 },
    MapNode { name: "West Lake", short: "WestLake", lat: 21_054_500, lon: 105_823_500 },
    MapNode { name: "Hanoi Station", short: "HN Stat", lat: 21_024_400, lon: 105_841_100 },
    MapNode { name: "Ben Thanh Market", short: "BenThanh", lat: 10_772_500, lon: 106_698_000 },
    MapNode { name: "Notre-Dame Post", short: "PostOff", lat: 10_779_800, lon: 106_699_000 },
    MapNode { name: "Opera House HCMC", short: "Opera", lat: 10_776_600, lon: 106_703_200 },
    MapNode { name: "Bitexco Tower", short: "Bitexco", lat: 10_771_700, lon: 106_704_400 },
    MapNode { name: "Landmark 81", short: "LM81", lat: 10_795_000, lon: 106_721_800 },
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
    mode: TravelMode,
    source: MapSource,
    zoom_level: u8, // 0 -> z=14, 1 -> z=15, 2 -> z=16
    pan_x: i32,
    pan_y: i32,
    navigating: bool,
    picker_open: bool,
    route_active: bool,
    route_dist_m: u32,
    route_dur_s: u32,
    route_pts: [(i32, i32); 64],
    route_pts_len: usize,
    net_job: NetJob,
    tiles: Vec<CachedTile>,
    failed_tile: Option<(u8, i32, i32, u64)>,
}

impl MapState {
    const fn new() -> Self {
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
            mode: TravelMode::Car,
            source: MapSource::GoogleRoad,
            zoom_level: 1, // z=15
            pan_x: 0,
            pan_y: 0,
            navigating: false,
            picker_open: false,
            route_active: false,
            route_dist_m: 0,
            route_dur_s: 0,
            route_pts: [(0, 0); 64],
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
        m.navigating = false;
        m.route_active = false;
        m.picker_open = false;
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

fn sin_approx(x: f64) -> f64 {
    let x2 = x * x;
    x * (1.0 - x2 / 6.0 * (1.0 - x2 / 20.0 * (1.0 - x2 / 42.0)))
}

fn ln_approx(v: f64) -> f64 {
    let t = (v - 1.0) / (v + 1.0);
    let t2 = t * t;
    2.0 * t * (1.0 + t2 / 3.0 + t2 * t2 / 5.0 + t2 * t2 * t2 / 7.0)
}

fn geo_dist_m(lat0: i32, lon0: i32, lat1: i32, lon1: i32) -> u32 {
    let dy = (lat1 - lat0) as i64 * 1106 / 10_000;
    let dx = (lon1 - lon0) as i64 * 1050 / 10_000;
    let d2 = (dx * dx + dy * dy) as u64;
    let mut x = d2;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + d2 / x) / 2;
    }
    (x as u32).max(50)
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
    x1: i32,
    y1: i32,
    thick: i32,
    color: Color,
    clip: (i32, i32, i32, i32),
) {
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
        mode,
        source,
        zoom_level,
        pan_x,
        pan_y,
        navigating,
        picker_open,
        route_active,
        route_dist_m,
        route_dur_s,
        route_pts,
        route_pts_len,
        net_job,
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
            m.mode,
            m.source,
            m.zoom_level,
            m.pan_x,
            m.pan_y,
            m.navigating,
            m.picker_open,
            m.route_active,
            m.route_dist_m,
            m.route_dur_s,
            m.route_pts,
            m.route_pts_len,
            m.net_job,
        )
    });

    // Auto-locate current position via Google Maps Web WPS (Wi-Fi BSSID triangulation) on first online frame.
    if !geo_requested && !wps_waiting_scan && net_job == NetJob::None {
        trigger_wps_locate();
    }

    let z = 14 + zoom_level.min(2);
    let dest = NODES[dest_idx];
    let (mx, my, mw, mh) = layout.map_rect;

    // 1. Edge-to-Edge Full-Screen Google Maps Raster Tiles
    canvas.fill_rect(mx, my, mw, mh, theme::rgb(232, 234, 237));

    let focus = if navigating || !route_active {
        (my_lat, my_lon)
    } else {
        ((my_lat + dest.lat) / 2, (my_lon + dest.lon) / 2)
    };
    let (center_wx, center_wy) = latlon_to_world_px(focus.0, focus.1, z);
    let view_wx0 = center_wx - (mw / 2) as i64 - pan_x as i64;
    let view_wy0 = center_wy - (mh / 2) as i64 - pan_y as i64;

    let tx0 = (view_wx0.div_euclid(256)) as i32;
    let ty0 = (view_wy0.div_euclid(256)) as i32;
    let tx1 = ((view_wx0 + mw as i64 - 1).div_euclid(256)) as i32;
    let ty1 = ((view_wy0 + mh as i64 - 1).div_euclid(256)) as i32;

    let mut missing_tile: Option<(u8, i32, i32)> = None;
    let mut any_tile = false;

    MAP.with(|m| {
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
    });

    if let Some((mz, mtx, mty)) = missing_tile {
        if MAP.with(|m| m.net_job == NetJob::None) && !picker_open {
            trigger_tile_fetch(mz, mtx, mty, source);
        }
    }

    // 2. Route Polyline (live street route if fetched, else direct line A -> B)
    if route_active && route_pts_len >= 2 {
        for w in route_pts[..route_pts_len].windows(2) {
            let (wx0, wy0) = latlon_to_world_px(w[0].0, w[0].1, z);
            let (wx1, wy1) = latlon_to_world_px(w[1].0, w[1].1, z);
            let x0 = mx + (wx0 - view_wx0) as i32;
            let y0 = my + (wy0 - view_wy0) as i32;
            let x1 = mx + (wx1 - view_wx0) as i32;
            let y1 = my + (wy1 - view_wy0) as i32;
            draw_thick_line(canvas, x0, y0, x1, y1, 7, theme::rgb(26, 115, 232), layout.map_rect);
            draw_thick_line(canvas, x0, y0, x1, y1, 4, theme::rgb(102, 179, 255), layout.map_rect);
        }
    } else if navigating {
        let (wx0, wy0) = latlon_to_world_px(my_lat, my_lon, z);
        let (wx1, wy1) = latlon_to_world_px(dest.lat, dest.lon, z);
        let x0 = mx + (wx0 - view_wx0) as i32;
        let y0 = my + (wy0 - view_wy0) as i32;
        let x1 = mx + (wx1 - view_wx0) as i32;
        let y1 = my + (wy1 - view_wy0) as i32;
        draw_thick_line(canvas, x0, y0, x1, y1, 5, theme::BLUE, layout.map_rect);
    }

    // 3. Google Maps Blue "My Location" Dot + Accuracy Ring (Web WPS style)
    let (mwx, mwy) = latlon_to_world_px(my_lat, my_lon, z);
    let my_sx = mx + (mwx - view_wx0) as i32;
    let my_sy = my + (mwy - view_wy0) as i32;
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
    let (dwx, dwy) = latlon_to_world_px(dest.lat, dest.lon, z);
    let dx = mx + (dwx - view_wx0) as i32;
    let dy = my + (dwy - view_wy0) as i32;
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
        let mut nav = FmtBuf::<44>::new();
        let dm = if route_active && route_dist_m > 0 {
            route_dist_m
        } else {
            geo_dist_m(my_lat, my_lon, dest.lat, dest.lon)
        };
        let _ = write!(nav, "NAV -> {} ({}m)", dest.name, dm);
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
        let _ = write!(lbl, "{} -> {}", city, dest.short);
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
    components::button(canvas, layout.gps_btn, "GPS", ButtonStyle::Toggle(my_loc_ready), components::is_pressed(frame.press_pos, layout.gps_btn, 3));
    components::button(canvas, layout.src_btn, source.label(), ButtonStyle::Secondary, components::is_pressed(frame.press_pos, layout.src_btn, 3));

    // 7. Ultra-slim Floating Bottom Route Bar
    let (shx, shy, shw, shh) = layout.sheet_rect;
    canvas.round_rect(shx, shy, shw, shh, 12, theme::surface());
    canvas.round_rect_stroke(shx, shy, shw, shh, 12, theme::border());

    let dist_m = if route_active && route_dist_m > 0 {
        route_dist_m
    } else {
        geo_dist_m(my_lat, my_lon, dest.lat, dest.lon)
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
    if wps_waiting_scan {
        let _ = write!(line2, "Scanning Wi-Fi APs...");
    } else {
        match net_job {
            NetJob::Wps => {
                let _ = write!(line2, "WPS ({} APs)...", wps_ap_count);
            }
            NetJob::GeoIp => {
                let _ = write!(line2, "IP GPS...");
            }
            NetJob::Route => {
                let _ = write!(line2, "Routing...");
            }
            NetJob::Tile { .. } => {
                let _ = write!(line2, "Loading...");
            }
            NetJob::None => {
                if route_active {
                    let _ = write!(line2, "Google Maps | Route");
                } else if my_loc_is_wps && my_accuracy_m > 0 {
                    let _ = write!(line2, "WPS ({} AP) +/-{}m", wps_ap_count, my_accuracy_m);
                } else if any_tile {
                    let _ = write!(line2, "Google Maps Live");
                } else {
                    let _ = write!(line2, "Google Maps");
                }
            }
        }
    }
    canvas.text(shx + 10, shy + 26, line2.as_str(), 1, theme::accent());

    components::button(
        canvas,
        layout.route_btn,
        "ROUTE",
        ButtonStyle::Toggle(route_active),
        components::is_pressed(frame.press_pos, layout.route_btn, 3),
    );
    components::button(
        canvas,
        layout.go_btn,
        if navigating { i18n::tr(Key::Exit) } else { i18n::tr(Key::Start) },
        if navigating { ButtonStyle::Danger } else { ButtonStyle::Primary },
        components::is_pressed(frame.press_pos, layout.go_btn, 3),
    );

    if picker_open {
        draw_picker(canvas, layout.map_rect, dest_idx);
    }
}

fn draw_picker(canvas: &mut Canvas, map_rect: (i32, i32, i32, i32), dest_idx: usize) {
    let (mx, my, mw, mh) = map_rect;
    canvas.round_rect(mx + 12, my + 42, mw - 24, mh - 96, 12, theme::chrome());
    canvas.round_rect_stroke(mx + 12, my + 42, mw - 24, mh - 96, 12, theme::accent());
    canvas.text(mx + 24, my + 52, "CHOOSE DESTINATION (B)", 1, theme::accent());

    let row_h = 22;
    let max_rows = ((mh - 134) / row_h).min(NODE_COUNT as i32).max(1) as usize;
    for (i, n) in NODES.iter().take(max_rows).enumerate() {
        let ry = my + 70 + i as i32 * row_h;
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

    if picker_open {
        let (mx, my, mw, mh) = l.map_rect;
        let row_h = 22;
        let max_rows = ((mh - 134) / row_h).min(NODE_COUNT as i32).max(1) as usize;
        for i in 0..max_rows {
            let ry = my + 70 + i as i32 * row_h;
            if in_rect(x, y, (mx + 20, ry, mw - 40, row_h - 2)) {
                MAP.with(|m| {
                    m.dest_idx = i;
                    m.route_active = false;
                    m.pan_x = 0;
                    m.pan_y = 0;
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
            m.picker_open = true;
            m.navigating = false;
        });
        return;
    }

    if in_rect(x, y, l.mode_chip) {
        let mode = MAP.with(|m| {
            m.mode = m.mode.next();
            m.route_active = false;
            m.mode
        });
        show_toast(mode.label());
        return;
    }

    if in_rect(x, y, l.zoom_in_btn) {
        let z = MAP.with(|m| {
            m.zoom_level = (m.zoom_level + 1).min(2);
            m.pan_x = 0;
            m.pan_y = 0;
            14 + m.zoom_level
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
            14 + m.zoom_level
        });
        let mut msg = FmtBuf::<16>::new();
        let _ = write!(msg, "Zoom z={}", z);
        show_toast(msg.as_str());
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
        show_toast("WPS: Scanning Wi-Fi...");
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

    if in_rect(x, y, l.route_btn) {
        trigger_route_fetch();
        return;
    }

    if in_rect(x, y, l.go_btn) {
        let nav = MAP.with(|m| {
            m.navigating = !m.navigating;
            m.pan_x = 0;
            m.pan_y = 0;
            m.navigating
        });
        if nav && !MAP.with(|m| m.route_active) {
            trigger_route_fetch();
        }
        show_toast(if nav { "Navigation started" } else { "Navigation stopped" });
    }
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
        });
        if !wifi_s3::is_scanning() {
            let _ = wifi_s3::request_scan();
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
    for ap in aps.iter().take(count) {
        if ap.bssid == [0; 6] {
            continue;
        }
        if added > 0 {
            json.push(',');
        }
        let b = ap.bssid;
        let _ = write!(
            json,
            "{{\"macAddress\":\"{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}\",\"signalStrength\":{},\"channel\":{}}}",
            b[0], b[1], b[2], b[3], b[4], b[5], ap.rssi, ap.channel
        );
        added += 1;
    }
    json.push_str("],\"considerIp\":true}");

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

fn trigger_route_fetch() {
    #[cfg(feature = "drv-wifi-s3")]
    {
        use crate::drivers::net_s3;
        if !net_s3::is_online() {
            show_toast("Connect Wi-Fi first");
            return;
        }
        let (lat0, lon0, dest_idx, mode) = MAP.with(|m| (m.my_lat, m.my_lon, m.dest_idx, m.mode));
        let dest = NODES[dest_idx];
        let profile = match mode {
            TravelMode::Car => "driving",
            TravelMode::Moto => "cycling",
            TravelMode::Walk => "foot",
        };
        let mut path = FmtBuf::<144>::new();
        let _ = write!(
            path,
            "/route/v1/{}/{}.{:06},{}.{:06};{}.{:06},{}.{:06}?overview=simplified&geometries=geojson",
            profile,
            lon0 / 1_000_000,
            (lon0 % 1_000_000).abs(),
            lat0 / 1_000_000,
            (lat0 % 1_000_000).abs(),
            dest.lon / 1_000_000,
            (dest.lon % 1_000_000).abs(),
            dest.lat / 1_000_000,
            (dest.lat % 1_000_000).abs(),
        );
        if net_s3::request_http_get("router.project-osrm.org", 80, path.as_str()) {
            MAP.with(|m| m.net_job = NetJob::Route);
            show_toast("Calculating route...");
        }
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
            return;
        }
        match net_s3::http_status() {
            HttpStatus::Done => {
                let body = net_s3::take_http_body();
                match job {
                    NetJob::Wps => {
                        if let Some((lat, lon, acc_m, is_wifi)) = parse_wps_json(&body) {
                            let ap_cnt = MAP.with(|m| {
                                m.my_lat = lat;
                                m.my_lon = lon;
                                m.my_accuracy_m = acc_m;
                                m.my_loc_ready = true;
                                m.my_loc_is_wps = is_wifi;
                                let label = if is_wifi { "WPS GPS" } else { "IP GPS" };
                                m.my_city = [0; 24];
                                let n = label.len().min(24);
                                m.my_city[..n].copy_from_slice(&label.as_bytes()[..n]);
                                m.my_city_len = n;
                                if lat > 16_000_000 && m.dest_idx >= 5 {
                                    m.dest_idx = 0;
                                } else if lat <= 16_000_000 && m.dest_idx < 5 {
                                    m.dest_idx = 7;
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
                                let _ = write!(msg, "WPS: +/-{}m ({} APs)", acc_m, ap_cnt);
                            } else {
                                let _ = write!(msg, "IP GPS: +/-{}km", (acc_m / 1000).max(1));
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
                                m.my_city = [0; 24];
                                let n = city.len().min(24);
                                m.my_city[..n].copy_from_slice(&city.as_bytes()[..n]);
                                m.my_city_len = n;
                                // Auto-pick a local landmark in the same region (North vs South VN).
                                if lat > 16_000_000 && m.dest_idx >= 5 {
                                    m.dest_idx = 0; // Hoan Kiem Lake
                                } else if lat <= 16_000_000 && m.dest_idx < 5 {
                                    m.dest_idx = 7; // Opera House HCMC
                                }
                                m.pan_x = 0;
                                m.pan_y = 0;
                                m.route_active = false;
                                m.net_job = NetJob::None;
                            });
                            let mut msg = FmtBuf::<32>::new();
                            let _ = write!(msg, "Located: {}", MAP.with(|m| {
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
                            MAP.with(|m| {
                                m.route_active = len >= 2;
                                m.route_dist_m = dist_m;
                                m.route_dur_s = dur_s;
                                m.route_pts = pts;
                                m.route_pts_len = len;
                                m.net_job = NetJob::None;
                            });
                            show_toast("Route ready");
                        } else {
                            MAP.with(|m| m.net_job = NetJob::None);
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
                    m.net_job = NetJob::None;
                });
                if job == NetJob::Wps {
                    crate::kprintln!("maps: WPS error ({}), falling back to ip-api", err);
                    trigger_geoip_fetch();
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
    let acc = find_json_num(text, "\"accuracy\":").unwrap_or(100);
    let is_wifi = !text.contains("\"fallback\":\"ipf\"");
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
fn parse_route_json(body: &[u8]) -> Option<(u32, u32, [(i32, i32); 64], usize)> {
    let text = core::str::from_utf8(body).ok()?;
    let dist_m = find_json_num(text, "\"distance\":")?;
    let dur_s = find_json_num(text, "\"duration\":")?;

    let mut pts = [(0i32, 0i32); 64];
    let mut len = 0usize;

    if let Some(cpos) = text.find("\"coordinates\":[") {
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
                    if len < pts.len() {
                        pts[len] = (lat, lon);
                        len += 1;
                    }
                }
            }
            s = &after_open[close + 1..];
            if s.starts_with(']') {
                break;
            }
        }
    }
    Some((dist_m, dur_s, pts, len))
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
