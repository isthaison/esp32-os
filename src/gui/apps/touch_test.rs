//! Touch Test app: draws every touch sample as a trail with a live crosshair,
//! coordinates and sample-rate readout so the touch panel can be verified
//! (dead zones, mirroring, jitter, multi-sample drags).
//!
//! Exit with a swipe up from the bottom Home Bar.

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf};
use super::super::components::{self, ButtonStyle};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::in_rect;
use crate::kernel::sync::Mutex;
use crate::kernel::time;

/// Maximum number of stored trail points (ring buffer).
const MAX_POINTS: usize = 512;
/// Marker used in the ring buffer to break the trail between strokes.
const PEN_UP: (i16, i16) = (i16::MIN, i16::MIN);

struct TouchLog {
    points: [(i16, i16); MAX_POINTS],
    head: usize,
    len: usize,
    current: Option<(i32, i32)>,
    samples: u32,
    strokes: u32,
    rate_window_start_ms: u64,
    rate_window_count: u32,
    rate_hz: u32,
    min: (i32, i32),
    max: (i32, i32),
}

impl TouchLog {
    const fn new() -> Self {
        Self {
            points: [PEN_UP; MAX_POINTS],
            head: 0,
            len: 0,
            current: None,
            samples: 0,
            strokes: 0,
            rate_window_start_ms: 0,
            rate_window_count: 0,
            rate_hz: 0,
            min: (i32::MAX, i32::MAX),
            max: (i32::MIN, i32::MIN),
        }
    }

    fn push(&mut self, p: (i16, i16)) {
        self.points[self.head] = p;
        self.head = (self.head + 1) % MAX_POINTS;
        self.len = (self.len + 1).min(MAX_POINTS);
    }
}

static LOG: Mutex<TouchLog> = Mutex::new(TouchLog::new());

struct Layout {
    pad: (i32, i32, i32, i32),
    clear: (i32, i32, i32, i32),
}

fn geometry(width: i32, height: i32) -> Layout {
    let top = super::super::screens::top_bar_h(height) + 6;
    let info_h = if height < 240 { 22 } else { 40 };
    let btn_w = if width < 400 { 64 } else { 120 };
    let btn_h = if height < 240 { 20 } else { 32 };
    let pad_y = top + info_h;
    Layout {
        pad: (MARGIN, pad_y, width - 2 * MARGIN, (height - FOOTER - 8 - pad_y).max(60)),
        clear: (width - MARGIN - btn_w, top + (info_h - btn_h) / 2 - 2, btn_w, btn_h),
    }
}

/// Is `(x, y)` on the CLEAR button? (taps there should not draw).
pub fn is_control(x: i32, y: i32, width: i32, height: i32) -> bool {
    in_rect(x, y, geometry(width, height).clear)
}

/// Record a touch sample in screen coordinates (called from the gesture tracker).
pub fn record(x: i32, y: i32) {
    let now = time::millis();
    LOG.with(|log| {
        if log.current.is_none() {
            log.strokes = log.strokes.wrapping_add(1);
        }
        log.current = Some((x, y));
        log.samples = log.samples.wrapping_add(1);
        log.min = (log.min.0.min(x), log.min.1.min(y));
        log.max = (log.max.0.max(x), log.max.1.max(y));
        log.push((x as i16, y as i16));

        if log.rate_window_start_ms == 0 {
            log.rate_window_start_ms = now;
        }
        log.rate_window_count += 1;
        let elapsed = now.saturating_sub(log.rate_window_start_ms);
        if elapsed >= 500 {
            log.rate_hz = (log.rate_window_count as u64 * 1000 / elapsed.max(1)) as u32;
            log.rate_window_start_ms = now;
            log.rate_window_count = 0;
        }
    });
}

/// Finger lifted: end the current stroke.
pub fn release() {
    LOG.with(|log| {
        if log.current.is_some() {
            log.current = None;
            log.push(PEN_UP);
            log.rate_window_start_ms = 0;
            log.rate_window_count = 0;
        }
    });
}

fn clear() {
    LOG.with(|log| *log = TouchLog::new());
}

fn line(canvas: &mut Canvas, x0: i32, y0: i32, x1: i32, y1: i32, color: theme::Color) {
    // Bresenham with a 3-px brush so strokes are clearly visible.
    let (mut x, mut y) = (x0, y0);
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    for _ in 0..4096 {
        canvas.fill_rect(x - 1, y - 1, 3, 3, color);
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let layout = geometry(width, height);
    let compact = height < 240;
    let top = super::super::screens::top_bar_h(height) + 6;

    let (pts, head, len, current, samples, strokes, rate, min, max) = LOG.with(|l| {
        (l.points, l.head, l.len, l.current, l.samples, l.strokes, l.rate_hz, l.min, l.max)
    });

    // Header / stats line.
    canvas.text(MARGIN, top + if compact { 2 } else { 4 }, "Touch Test", if compact { 1 } else { 2 }, theme::text());
    let mut info = FmtBuf::<64>::new();
    match current {
        Some((x, y)) => {
            let _ = write!(info, "X {:4}  Y {:4}  {} Hz", x, y, rate);
        }
        None => {
            let _ = write!(info, "Touch the pad to draw");
        }
    }
    let info_x = MARGIN + if compact { 70 } else { 170 };
    canvas.text(info_x, top + if compact { 2 } else { 4 }, info.as_str(), 1, if current.is_some() { theme::GREEN } else { theme::text_dim() });
    let mut stats = FmtBuf::<64>::new();
    if samples > 0 {
        let _ = write!(stats, "samples {}  strokes {}  range x{}..{} y{}..{}", samples, strokes, min.0, max.0, min.1, max.1);
    } else {
        let _ = write!(stats, "samples 0  - swipe up from the bottom bar to exit");
    }
    if !compact {
        canvas.text(info_x, top + 20, stats.as_str(), 1, theme::text_faint());
    }
    components::button(
        canvas,
        layout.clear,
        "CLEAR",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.clear, 3),
    );

    // Drawing pad with a reference grid.
    let (px, py, pw, ph) = layout.pad;
    canvas.round_rect(px, py, pw, ph, 10, theme::surface());
    let grid = if compact { 20 } else { 50 };
    let mut gx = px + grid;
    while gx < px + pw {
        canvas.vline(gx, py + 2, ph - 4, theme::divider());
        gx += grid;
    }
    let mut gy = py + grid;
    while gy < py + ph {
        canvas.hline(px + 2, gy, pw - 4, theme::divider());
        gy += grid;
    }
    canvas.round_rect_stroke(px, py, pw, ph, 10, theme::border());

    // Trail (oldest -> newest).
    let start = (head + MAX_POINTS - len) % MAX_POINTS;
    let mut prev: Option<(i32, i32)> = None;
    for i in 0..len {
        let p = pts[(start + i) % MAX_POINTS];
        if p == PEN_UP {
            prev = None;
            continue;
        }
        let cur = (p.0 as i32, p.1 as i32);
        let color = if i + 64 >= len { theme::accent() } else { theme::BLUE };
        match prev {
            Some((x0, y0)) => line(canvas, x0, y0, cur.0, cur.1, color),
            None => canvas.fill_rect(cur.0 - 2, cur.1 - 2, 5, 5, color),
        }
        prev = Some(cur);
    }

    // Live crosshair for the finger currently on the panel.
    if let Some((x, y)) = current {
        canvas.hline(0, y, width, theme::RED);
        canvas.vline(x, 0, height, theme::RED);
        canvas.round_rect_stroke(x - 14, y - 14, 28, 28, 14, theme::RED);
        canvas.round_rect(x - 4, y - 4, 8, 8, 4, theme::RED);
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    if in_rect(x, y, geometry(width, height).clear) {
        clear();
        super::super::show_toast("Touch log cleared");
    }
}
