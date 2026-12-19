//! The graphical user interface.
//!
//! The GUI is a normal cooperative task: [`start`] spawns it, and it redraws
//! the panel about ten times per second. Rendering is split into reusable
//! components:
//!
//! * [`canvas`]  - clipped drawing primitives and bitmap text,
//! * [`theme`]   - the colour palette,
//! * [`screens`] - dashboard, app launcher, tasks and about pages,
//! * [`log`]     - a mirror of the serial console shown on the dashboard.
//!
//! Screens are switched from the serial shell (`ui <n>`, `ui next`) or by
//! touching the footer. The launcher can start and stop independent demo tasks.

pub mod anim;
pub mod apps;
pub mod canvas;
pub mod cjk_font;
pub mod components;
pub mod font_prompt;
pub mod i18n;
pub mod icons;
pub mod log;
pub mod runtime;
pub mod screens;
pub mod theme;

use alloc::boxed::Box;

use crate::drivers::{DisplayDevice, TouchDevice};
use crate::kernel::{executor, heap, sync::Mutex, time};

pub(super) const MAX_APP_COUNTERS: usize = 8;

/// The single React Native Fabric Runtime host screen.
/// 100% of screens (`launcher`, `switcher`, `wifi`, `bluetooth`, `store`,
/// `settings`, `camera`, ...) render through [`Screen::AppHost`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    AppHost,
}

impl Screen {
    /// All built-in runtime screens.
    pub const ALL: [Screen; 1] = [Screen::AppHost];

    /// Zero-based position in [`Screen::ALL`].
    pub const fn index(self) -> usize {
        match self {
            Screen::AppHost => 0,
        }
    }

    /// Name used by the shell.
    pub fn name(self) -> &'static str {
        apps::meta(self).id
    }

    /// The screen shown after pressing TAB or swiping left.
    pub fn next(self) -> Screen {
        Screen::ALL[(self.index() + 1) % Screen::ALL.len()]
    }

    /// The screen shown after swiping right.
    pub fn prev(self) -> Screen {
        let len = Screen::ALL.len();
        Screen::ALL[(self.index() + len - 1) % len]
    }

    /// Whether this screen hosts a vertically scrollable list or canvas.
    pub const fn is_scrollable(self) -> bool {
        apps::meta(self).is_scrollable
    }

    /// Parent screen used by the left-edge back-swipe gesture.
    pub const fn parent_screen(self) -> Screen {
        apps::meta(self).parent
    }

    /// Parse a shell argument (`1`..=`N` or a screen `id` / alias) via [`apps::APP_TABLE`].
    pub fn from_arg(text: &str) -> Option<Screen> {
        apps::find_by_arg(text)
    }
}

struct UiState {
    screen: Screen,
    enabled: bool,
    dirty: bool,
    width: usize,
    height: usize,
    frames: u64,
    history: [u8; screens::HISTORY],
    history_len: usize,
    last_sample_ms: u64,
    touch_ready: bool,
    touch_down: bool,
    press_pos: Option<(i32, i32)>,
    touch_samples: u32,
    touch_errors: u32,
    last_touch: Option<(u16, u16)>,
    toast_msg: [u8; 36],
    toast_len: usize,
    toast_until_ms: u64,
    reboot_armed_until_ms: u64,
    wifi_enabled: bool,
    ble_enabled: bool,
    /// Pending Flash NVS brightness save timestamp (`0` = no save pending; debounced 300ms).
    bright_save_at_ms: u64,
    /// Pending Flash NVS volume save timestamp (`0` = no save pending; debounced 300ms).
    vol_save_at_ms: u64,
    /// Latest live volume value waiting for debounced NVS persistence.
    vol_pending: u8,
    /// Smooth spring-interpolated brightness for silky 60 FPS slider animation.
    disp_brightness: u8,
    /// Smooth spring-interpolated volume for silky 60 FPS slider animation.
    disp_volume: u8,
    control_shade: bool,
    notif_shade: bool,
    locked: bool,
    pin_buf: [u8; 4],
    pin_len: u8,
    pin_error_until_ms: u64,
    last_activity_ms: u64,
    dimmed: bool,
    brightness: u8,
    anim: anim::AnimState,
}

impl UiState {
    const fn new() -> Self {
        Self {
            screen: Screen::AppHost,
            enabled: true,
            dirty: true,
            width: 480,
            height: 480,
            frames: 0,
            history: [0; screens::HISTORY],
            history_len: 0,
            last_sample_ms: 0,
            touch_ready: false,
            touch_down: false,
            press_pos: None,
            touch_samples: 0,
            touch_errors: 0,
            last_touch: None,
            toast_msg: [0; 36],
            toast_len: 0,
            toast_until_ms: 0,
            reboot_armed_until_ms: 0,
            wifi_enabled: false,
            ble_enabled: false,
            bright_save_at_ms: 0,
            vol_save_at_ms: 0,
            vol_pending: 70,
            disp_brightness: if cfg!(feature = "chip-esp32p4") { 50 } else { 100 },
            disp_volume: 70,
            control_shade: false,
            notif_shade: false,
            locked: false,
            pin_buf: [0; 4],
            pin_len: 0,
            pin_error_until_ms: 0,
            last_activity_ms: 0,
            dimmed: false,
            brightness: if cfg!(feature = "chip-esp32p4") { 50 } else { 100 },
            anim: anim::AnimState::new(),
        }
    }
}

static LAST_DRAW_MS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Duration in milliseconds of the most recent GUI frame draw + present.
pub fn last_draw_ms() -> u32 {
    LAST_DRAW_MS.load(core::sync::atomic::Ordering::Relaxed)
}

pub(self) fn show_toast(msg: &str) {
    let now = time::millis();
    STATE.with(|state| {
        let mut len = msg.len().min(state.toast_msg.len());
        while len > 0 && !msg.is_char_boundary(len) {
            len -= 1;
        }
        state.toast_msg[..len].copy_from_slice(&msg.as_bytes()[..len]);
        state.toast_len = len;
        state.toast_until_ms = now + 1850;
        state.anim.toast_start_ms = now;
        state.dirty = true;
    });
}

/// Open or close the Control Center sheet with smooth spring/ease-out animation.
pub(self) fn set_control_shade(open: bool) {
    let now = time::millis();
    STATE.with(|state| {
        if open && state.notif_shade {
            state.notif_shade = false;
            state.anim.set_notif_open(false, now);
        }
        state.control_shade = open;
        state.anim.set_shade_open(open, now);
        state.dirty = true;
    });
}

/// Open or close the OS Notification Center sheet with smooth spring/ease-out animation.
pub fn set_notif_shade(open: bool) {
    let now = time::millis();
    screens::notif_reset_scroll();
    STATE.with(|state| {
        if open && state.control_shade {
            state.control_shade = false;
            state.anim.set_shade_open(false, now);
        }
        state.notif_shade = open;
        state.anim.set_notif_open(open, now);
        state.dirty = true;
    });
}

/// Record user interaction (touch/key/unlock), waking the screen smoothly if auto-dimmed.
pub fn note_activity() {
    let now = time::millis();
    STATE.with(|state| {
        state.last_activity_ms = now;
        if state.dimmed {
            state.dimmed = false;
            state.dirty = true;
        }
    });
}

/// Lock or unlock the OS Lock / PIN Login Screen with smooth curtain slide animation.
pub fn set_locked(locked: bool) {
    let now = time::millis();
    STATE.with(|state| {
        state.locked = locked;
        state.pin_len = 0;
        state.pin_buf = [0; 4];
        state.pin_error_until_ms = 0;
        if locked {
            state.control_shade = false;
            state.notif_shade = false;
            state.anim.set_shade_open(false, now);
            state.anim.set_notif_open(false, now);
        } else {
            state.last_activity_ms = now;
            state.dimmed = false;
        }
        state.anim.set_lock_visible(locked, now, false);
        state.dirty = true;
    });
}

/// Trigger a smooth iOS screen or sub-screen navigation transition.
pub fn trigger_transition(kind: anim::TransitionKind) {
    let now = time::millis();
    STATE.with(|state| {
        state.anim.start_transition(kind, now);
        state.dirty = true;
    });
}

pub(self) static STATE: Mutex<UiState> = Mutex::new(UiState::new());

/// The most recently drawn frame, referenced in place instead of copied.
///
/// Copying 1024x600 RGB565 (1.2 MiB) every frame saturated the PSRAM bus and
/// starved the DSI VDMA, blanking the panel. The pointer is only read on
/// demand by the `FRAME` remote command, which runs on the same cooperative
/// executor as the GUI (so the buffer cannot be redrawn mid-encode).
struct MirrorFrame {
    width: usize,
    height: usize,
    ptr: usize,
}

static MIRROR_FRAME: Mutex<MirrorFrame> = Mutex::new(MirrorFrame {
    width: 0,
    height: 0,
    ptr: 0,
});

const B64_TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Return `(width, height)` for the next `FRAME332` (`fast=true`) or `FRAME565` (`fast=false`) capture.
pub fn mirror_dimensions(fast: bool) -> Option<(usize, usize)> {
    let (w, h, ptr) = MIRROR_FRAME.with(|m| (m.width, m.height, m.ptr));
    if ptr == 0 || w == 0 || h == 0 {
        return None;
    }
    let step = if fast && w >= 640 { 2usize } else { 1usize };
    Some((w / step, h / step))
}

#[inline(always)]
fn push_b64_bytes(out: &mut alloc::string::String, bytes: [u8; 4]) {
    // SAFETY: `B64_TBL` and `'='` are strictly 7-bit ASCII, preserving UTF-8 invariants.
    unsafe { out.as_mut_vec().extend_from_slice(&bytes) };
}

/// Base64-encode native-resolution RGB565 run-length data directly from PSRAM (single-pass).
pub fn encode_frame_rle_base64_rgb565(out: &mut alloc::string::String) -> (usize, usize) {
    let (w, h, ptr) = MIRROR_FRAME.with(|m| (m.width, m.height, m.ptr));
    if ptr == 0 || w == 0 || h == 0 {
        return (0, 0);
    }
    let n = w * h;
    // SAFETY: `ptr` is the live framebuffer recorded by the GUI task. Both the
    // GUI and this encoder run on the single cooperative executor, so the
    // buffer is not being drawn while we read it, and it lives forever.
    let pixels = unsafe { core::slice::from_raw_parts(ptr as *const u16, n) };

    out.reserve(32_768);
    let mut i = 0usize;
    while i < n {
        let val = pixels[i];
        let mut cnt = 1u8;
        while i + (cnt as usize) < n && cnt < 255 && pixels[i + cnt as usize] == val {
            cnt += 1;
        }
        let packed = ((cnt as u32) << 16) | (((val & 0xFF) as u32) << 8) | (val >> 8) as u32;
        push_b64_bytes(
            out,
            [
                B64_TBL[((packed >> 18) & 63) as usize],
                B64_TBL[((packed >> 12) & 63) as usize],
                B64_TBL[((packed >> 6) & 63) as usize],
                B64_TBL[(packed & 63) as usize],
            ],
        );
        i += cnt as usize;
    }
    (w, h)
}

/// Fast interactive remote preview encoder: 2x downsampled RGB332 RLE Base64 (`FRAME332`).
/// Typically 15x–25x smaller than full-resolution `FRAME565` for snappy live mirroring over UART/USB.
pub fn encode_frame_rle_base64_rgb332_fast(out: &mut alloc::string::String) -> (usize, usize) {
    let (w, h, ptr) = MIRROR_FRAME.with(|m| (m.width, m.height, m.ptr));
    if ptr == 0 || w == 0 || h == 0 {
        return (0, 0);
    }
    let step = if w >= 640 { 2usize } else { 1usize };
    let ow = w / step;
    let oh = h / step;
    let pixels = unsafe { core::slice::from_raw_parts(ptr as *const u16, w * h) };

    let mut raw = alloc::vec::Vec::with_capacity(8192);
    let mut run_val: u8 = 0;
    let mut run_cnt: u8 = 0;

    for oy in 0..oh {
        let row_base = (oy * step) * w;
        for ox in 0..ow {
            let px = pixels[row_base + ox * step];
            let c332 = (((px >> 8) & 0xE0) | ((px >> 6) & 0x1C) | ((px >> 3) & 0x03)) as u8;
            if run_cnt == 0 {
                run_val = c332;
                run_cnt = 1;
            } else if c332 == run_val && run_cnt < 255 {
                run_cnt += 1;
            } else {
                raw.push(run_cnt);
                raw.push(run_val);
                run_val = c332;
                run_cnt = 1;
            }
        }
    }
    if run_cnt > 0 {
        raw.push(run_cnt);
        raw.push(run_val);
    }

    out.reserve((raw.len() + 2) / 3 * 4);
    let mut i = 0usize;
    while i < raw.len() {
        let b0 = raw[i] as u32;
        let b1 = if i + 1 < raw.len() { raw[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < raw.len() { raw[i + 2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        push_b64_bytes(
            out,
            [
                B64_TBL[((n >> 18) & 63) as usize],
                B64_TBL[((n >> 12) & 63) as usize],
                if i + 1 < raw.len() { B64_TBL[((n >> 6) & 63) as usize] } else { b'=' },
                if i + 2 < raw.len() { B64_TBL[(n & 63) as usize] } else { b'=' },
            ],
        );
        i += 3;
    }
    (ow, oh)
}

/// Apply persisted theme mode, accent preset, and UI language from [`OsConfig`].
pub fn apply_saved_appearance(cfg: &crate::kernel::config::OsConfig) {
    theme::set_mode(theme::ThemeMode::from_id(cfg.theme_mode));
    theme::set_accent(theme::AccentPreset::from_id(cfg.accent));
    i18n::set_lang(i18n::Language::from_id(cfg.lang));
}

/// Spawn the GUI task (and a dedicated touch polling task when touch hardware is present).
pub fn start(display: Box<dyn DisplayDevice>, touch: Option<Box<dyn TouchDevice>>) {
    let width = display.width();
    let height = display.height();
    let cfg = crate::kernel::config::current();
    apply_saved_appearance(&cfg);
    STATE.with(|state| {
        state.touch_ready = touch.is_some();
        state.width = width;
        state.height = height;
        state.wifi_enabled = cfg.wifi_enabled != 0;
        state.ble_enabled = cfg.ble_enabled != 0;
        state.brightness = cfg.brightness.clamp(10, 100);
        state.disp_brightness = state.brightness;
        state.locked = cfg.lock_enabled != 0;
        state.anim.set_lock_visible(state.locked, 0, true);
    });
    crate::services::notify::push("ESP32-OS", "System ready - swipe top-left for alerts");
    let _ = crate::kernel::pkg::launch("launcher");
    if let Some(driver) = touch {
        let _ = executor::spawn("touch", touch_task(driver, width, height));
    }
    let _ = executor::spawn("gui", run(display));
    crate::kernel::service::register(
        "gui",
        "ui",
        crate::kernel::service::ServiceState::Running,
        "compositor",
    );
}

/// Advance to the next screen (`ui next`, touch footer, or swipe left).
pub fn next_screen() {
    STATE.with(|state| {
        state.screen = state.screen.next();
        state.dirty = true;
    });
}

/// Return to the previous screen (swipe right).
pub fn prev_screen() {
    STATE.with(|state| {
        state.screen = state.screen.prev();
        state.dirty = true;
    });
}

/// Jump to a specific screen and track open apps in MRU background stack.
pub fn set_screen(screen: Screen) {
    STATE.with(|state| {
        state.screen = screen;
        if screen == Screen::AppHost {
            runtime::fabric::reset_scroll();
        }
        state.dirty = true;
    });
}

fn is_active_app(name: &str) -> bool {
    let (buf, len) = crate::kernel::pkg::active_id();
    core::str::from_utf8(&buf[..len]).ok() == Some(name)
}

fn open_home() {
    let _ = crate::services::sys::open_rn_app("launcher");
}

fn open_switcher() {
    let _ = crate::services::sys::open_rn_app("switcher");
}

/// Close an app from background, freeing its cached resources.
#[allow(dead_code)]
pub fn close_app(_screen: Screen) {
    open_home();
}

/// Close all background apps and free cached resources.
#[allow(dead_code)]
pub fn close_all_apps() {
    crate::kernel::pkg::recent_clear();
    STATE.with(|s| {
        s.dirty = true;
    });
    crate::kprintln!("os: closed all background apps");
    show_toast("Closed all apps");
}

/// Request an immediate GUI redraw on the next tick.
pub fn mark_dirty() {
    STATE.with(|state| state.dirty = true);
}

/// Current display brightness (`10..=100`%).
pub fn brightness() -> u8 {
    STATE.with(|state| state.brightness)
}

/// Set display brightness live during touch drag with 300ms time-debounced Flash NVS persistence.
pub fn set_brightness_live(pct: u8) -> u8 {
    let clamped = pct.clamp(10, 100);
    let save_at = time::millis().saturating_add(300);
    STATE.with(|state| {
        state.brightness = clamped;
        state.bright_save_at_ms = save_at;
        state.dirty = true;
    });
    clamped
}

/// Set display brightness (`10..=100`%), redraw immediately, and schedule debounced Flash NVS save.
pub fn set_brightness(pct: u8) -> u8 {
    set_brightness_live(pct)
}

/// Set speaker volume live during touch drag with 300ms time-debounced Flash NVS persistence.
pub fn set_volume_live(pct: u8) -> u8 {
    let clamped = pct.min(100);
    #[cfg(feature = "drv-audio-es8311")]
    let _ = crate::drivers::audio::set_volume(clamped);
    let save_at = time::millis().saturating_add(300);
    STATE.with(|state| {
        state.vol_pending = clamped;
        state.vol_save_at_ms = save_at;
        state.dirty = true;
    });
    clamped
}

/// Enable or disable rendering (the panel keeps showing the last frame).
pub fn set_enabled(enabled: bool) -> bool {
    STATE.with(|state| {
        state.enabled = enabled;
        state.dirty = true;
        state.enabled
    })
}

/// `(current screen, rendering enabled, frames drawn)`.
pub fn status() -> (Screen, bool, u64) {
    STATE.with(|state| (state.screen, state.enabled, state.frames))
}

pub fn resolution() -> (usize, usize) {
    STATE.with(|state| (state.width, state.height))
}

/// `(touch_ready, touch_down, touch_samples, touch_errors, last_touch)`.
pub fn touch_debug() -> (bool, bool, u32, u32, Option<(u16, u16)>) {
    STATE.with(|state| {
        (
            state.touch_ready,
            state.touch_down,
            state.touch_samples,
            state.touch_errors,
            state.last_touch,
        )
    })
}

/// Convert logical screen coordinates `(x, y)` into raw touch-panel coordinates
/// expected by `GestureTracker::update` (accounts for P4-Function-EV 180° touch mirroring).
fn logical_to_raw_touch(x: u16, y: u16, w: usize, h: usize) -> (u16, u16) {
    let cx = x.min(w.saturating_sub(1) as u16);
    let cy = y.min(h.saturating_sub(1) as u16);
    #[cfg(feature = "board-p4-function-ev")]
    {
        (
            w.saturating_sub(1).saturating_sub(cx as usize) as u16,
            h.saturating_sub(1).saturating_sub(cy as usize) as u16,
        )
    }
    #[cfg(not(feature = "board-p4-function-ev"))]
    {
        (cx, cy)
    }
}

/// Inject a simulated tap through the real `GestureTracker` pipeline (for automated self-tests).
pub fn inject_tap(x: u16, y: u16) -> bool {
    let (w, h) = STATE.with(|s| (s.width, s.height));
    let raw = logical_to_raw_touch(x, y, w, h);
    let mut g = GestureTracker::new();
    let _ = g.update(Some(raw), w, h);
    let mut acted = g.update(None, w, h);
    acted |= g.update(None, w, h);
    if acted {
        STATE.with(|s| s.dirty = true);
    }
    acted
}

/// Whether a GUI screen currently has an active text input field focused.
pub fn has_active_text_input() -> bool {
    let host_active = STATE.with(|s| s.screen == Screen::AppHost);
    host_active && runtime::fabric::has_focused_input()
}

/// Drain queued [`crate::kernel::input::InputEvent`] items and dispatch them to the UI.
fn drain_input_events() {
    use crate::kernel::input::{InputEvent, pop};
    while let Some(ev) = pop() {
        match ev {
            InputEvent::PointerDown { .. }
            | InputEvent::PointerMove { .. }
            | InputEvent::PointerUp => {
                // Pointer samples are already routed at 100 Hz by `touch_task`.
            }
            InputEvent::KeyChar(b) => {
                if (0x20..=0x7E).contains(&b) {
                    let _ = handle_external_key(components::KeyboardEvent::Char(b));
                }
            }
            InputEvent::KeyBackspace => {
                let _ = handle_external_key(components::KeyboardEvent::Backspace);
            }
            InputEvent::KeyEnter => {
                let _ = handle_external_key(components::KeyboardEvent::Submit);
            }
            InputEvent::KeyEsc => {
                let _ = cancel_external_input();
            }
            InputEvent::ButtonPress(_pin) => {
                open_home();
            }
        }
    }
}

/// Forward a BLE, USB-Serial, or UART keyboard event to the active TextInput.
pub fn handle_external_key(ev: components::KeyboardEvent) -> bool {
    let host_active = STATE.with(|s| s.screen == Screen::AppHost);
    host_active && runtime::fabric::on_keyboard_event(ev)
}

/// Type a string from an external non-BLE keyboard into the active TextInput.
pub fn type_external_text(text: &str) -> bool {
    let host_active = STATE.with(|s| s.screen == Screen::AppHost);
    if !(host_active && runtime::fabric::has_focused_input()) {
        return false;
    }
    for &b in text.as_bytes() {
        if (0x20..=0x7E).contains(&b) {
            let _ = runtime::fabric::on_keyboard_event(components::KeyboardEvent::Char(b));
        }
    }
    mark_dirty();
    true
}

/// Cancel/close the active TextInput from an external keyboard (`Esc`).
pub fn cancel_external_input() -> bool {
    let host_active = STATE.with(|s| s.screen == Screen::AppHost);
    let cancelled = host_active && runtime::fabric::cancel_input();
    if cancelled {
        mark_dirty();
    }
    cancelled
}

/// Inject a simulated swipe through the real `GestureTracker` pipeline (for automated self-tests).
pub fn inject_swipe(x0: u16, y0: u16, x1: u16, y1: u16) -> bool {
    let (w, h) = STATE.with(|s| (s.width, s.height));
    let mut g = GestureTracker::new();
    let mx = ((x0 as u32 + x1 as u32) / 2) as u16;
    let my = ((y0 as u32 + y1 as u32) / 2) as u16;
    let mut acted = g.update(Some(logical_to_raw_touch(x0, y0, w, h)), w, h);
    acted |= g.update(Some(logical_to_raw_touch(mx, my, w, h)), w, h);
    acted |= g.update(Some(logical_to_raw_touch(x1, y1, w, h)), w, h);
    acted |= g.update(None, w, h);
    acted |= g.update(None, w, h);
    if acted {
        STATE.with(|s| s.dirty = true);
    }
    acted
}

struct GestureTracker {
    active: bool,
    start_x: i32,
    start_y: i32,
    last_x: i32,
    last_y: i32,
    /// EMA-filtered X coordinate for silky-smooth jitter-free slider dragging.
    smooth_x: i32,
    triggered: bool,
    dragging_slider: bool,
    /// Locked Control Center shade slider (`0=none, 1=volume, 2=brightness`).
    locked_shade_slider: u8,
    /// Wall-clock timestamp of last active touch sample for 45ms release debounce.
    last_down_ms: u64,
    /// Whether this gesture is actively scrolling a list/ScrollView (enables release inertia).
    scrolling: bool,
    /// Smoothed vertical drag velocity (px per touch sample) for kinetic scroll inertia.
    scroll_vel_y: i32,
    /// Smoothed horizontal drag velocity (px per touch sample) for flick gestures.
    vel_x: i32,
    /// Interactive 1:1 finger-tracking sheet drag (`0=none, 1=Control Center, 2=Notification Center`).
    dragging_sheet: u8,
    /// Whether the sheet being dragged started open (`true`) or was pulled down from top bar (`false`).
    sheet_was_open: bool,
    /// Interactive left-edge back-swipe peek active.
    edge_back_drag: bool,
    /// Interactive 1:1 drag inside a NativeView (e.g. Google Maps panning).
    dragging_view: bool,
}

impl GestureTracker {
    const fn new() -> Self {
        Self {
            active: false,
            start_x: 0,
            start_y: 0,
            last_x: 0,
            last_y: 0,
            smooth_x: 0,
            triggered: false,
            dragging_slider: false,
            locked_shade_slider: 0,
            last_down_ms: 0,
            scrolling: false,
            scroll_vel_y: 0,
            vel_x: 0,
            dragging_sheet: 0,
            sheet_was_open: false,
            edge_back_drag: false,
            dragging_view: false,
        }
    }

    fn reset_state(&mut self) {
        self.active = false;
        self.triggered = false;
        self.dragging_slider = false;
        self.locked_shade_slider = 0;
        self.scrolling = false;
        self.scroll_vel_y = 0;
        self.vel_x = 0;
        self.dragging_sheet = 0;
        self.sheet_was_open = false;
        self.edge_back_drag = false;
        self.dragging_view = false;
    }

    /// Feed a continuous touch sample (`Some((x, y))` while down, `None` on release).
    /// Returns `true` if a screen change or action occurred so the GUI can redraw immediately.
    fn update(&mut self, sample: Option<(u16, u16)>, width: usize, height: usize) -> bool {
        const SWIPE_THRESHOLD: i32 = 48;
        const SLIDER_RELEASE_DEBOUNCE_MS: u64 = 45;
        let tap_max_drift: i32 = if width >= 800 { 36 } else { 24 };
        let now = time::millis();

        let Some((raw_x, raw_y)) = sample else {
            if !self.active {
                self.reset_state();
                return false;
            }
            // Wall-clock 45ms release debounce while dragging a slider so capacitive jitter
            // never drops a drag regardless of frame time.
            if self.dragging_slider && now.saturating_sub(self.last_down_ms) < SLIDER_RELEASE_DEBOUNCE_MS {
                return false;
            }
            if !self.triggered {
                let dx = self.last_x - self.start_x;
                let dy = self.last_y - self.start_y;
                if dx.abs() < tap_max_drift && dy.abs() < tap_max_drift {
                    handle_tap(self.start_x, self.start_y, width, height);
                    self.reset_state();
                    return true;
                }
            } else if self.dragging_sheet != 0 {
                // Commit or spring-back the sheet smoothly from its exact finger-scrubbed position
                let which = self.dragging_sheet;
                let was_open = self.sheet_was_open;
                let vy = self.scroll_vel_y;
                let val = STATE.with(|s| if which == 1 { s.anim.shade_val } else { s.anim.notif_val });
                let should_open = if was_open {
                    val > 195 && vy > -6
                } else {
                    val >= 58 || vy >= 6
                };
                if which == 1 {
                    set_control_shade(should_open);
                } else {
                    set_notif_shade(should_open);
                }
                self.reset_state();
                return true;
            } else if self.edge_back_drag {
                let dx = self.last_x - self.start_x;
                let vx = self.vel_x;
                STATE.with(|s| {
                    s.anim.edge_drag_dx = 0;
                    s.dirty = true;
                });
                if dx >= 56 || vx >= 6 {
                    if !runtime::fabric::nav_pop_if_any() {
                        open_home();
                    }
                }
                self.reset_state();
                return true;
            } else if self.scrolling && self.scroll_vel_y.abs() >= 2 {
                // Launch smooth kinetic scroll inertia on finger release
                let vx = self.start_x;
                let vy = self.start_y;
                let vel = self.scroll_vel_y;
                STATE.with(|s| {
                    s.anim.set_scroll_momentum(vel, vx, vy);
                    s.dirty = true;
                });
            }
            self.reset_state();
            return false;
        };
        self.last_down_ms = now;
        note_activity();

        let raw_x = raw_x.min(width.saturating_sub(1) as u16);
        let raw_y = raw_y.min(height.saturating_sub(1) as u16);

        // The P4 Function-EV board's touch BSP mirrors both axes for this panel.
        #[cfg(feature = "board-p4-function-ev")]
        let (x, y) = (
            width as i32 - 1 - raw_x as i32,
            height as i32 - 1 - raw_y as i32,
        );
        #[cfg(not(feature = "board-p4-function-ev"))]
        let (x, y) = (raw_x as i32, raw_y as i32);

        if !self.active {
            // Immediately catch any in-flight kinetic scroll on finger touch-down
            STATE.with(|s| s.anim.stop_scroll_momentum());
            self.active = true;
            self.triggered = false;
            self.dragging_slider = false;
            self.locked_shade_slider = 0;
            self.dragging_view = false;
            self.scrolling = false;
            self.scroll_vel_y = 0;
            self.start_x = x;
            self.start_y = y;
            self.last_x = x;
            self.last_y = y;
            self.smooth_x = x;
            // Alarm Ringing Overlay, Lock Screen, and Notification Center own 100% of touch-down events (zero background conflict).
            if crate::services::locale::is_alarm_ringing() || STATE.with(|s| s.locked || s.notif_shade) {
                return false;
            }
            // Immediately latch onto a slider on touch-down so both taps and
            // drags track the finger from the very first frame.
            if STATE.with(|s| s.control_shade) {
                let layout = screens::shade_geometry(width as i32, height as i32);
                if components::slider_hit(x, y, layout.vol_slider) {
                    self.locked_shade_slider = 1;
                    self.dragging_slider = true;
                    self.triggered = true;
                    let _ = apply_shade_slider(1, x, layout);
                    return true;
                }
                if components::slider_hit(x, y, layout.bright_slider) {
                    self.locked_shade_slider = 2;
                    self.dragging_slider = true;
                    self.triggered = true;
                    let _ = apply_shade_slider(2, x, layout);
                    return true;
                }
                return false;
            }
            let (hit, changed) = try_drag_slider(x, y, x, width as i32, height as i32);
            if hit {
                self.dragging_slider = true;
                self.triggered = true;
                return changed || true;
            }
            return false;
        }

        let step_dx = x - self.last_x;
        let step_dy = y - self.last_y;
        self.vel_x = (self.vel_x * 2 + step_dx * 3) / 5;
        // Adaptive EMA low-pass filter on X: eliminates +/-2..4px capacitive jitter while staying snappy on fast swipes
        let delta_x = (x - self.smooth_x).abs();
        self.smooth_x = if delta_x > 24 {
            x
        } else {
            (self.smooth_x * 2 + x + 1) / 3
        };
        self.last_x = x;
        self.last_y = y;
        let (shade_open, notif_open, is_locked) =
            STATE.with(|s| (s.control_shade, s.notif_shade, s.locked));

        if is_locked || crate::services::locale::is_alarm_ringing() {
            return false;
        }

        let dx = x - self.start_x;
        let dy = y - self.start_y;

        if self.triggered {
            if self.dragging_sheet != 0 {
                self.scroll_vel_y = (self.scroll_vel_y * 2 + step_dy * 3) / 5;
                let sh = if self.dragging_sheet == 1 {
                    screens::shade_geometry(width as i32, height as i32).panel.3.max(120)
                } else {
                    screens::notif_geometry(width as i32, height as i32).panel.3.max(120)
                };
                let val = if self.sheet_was_open {
                    if dy > 0 { 256 + (dy / 6).min(8) } else { 256 + (dy * 256) / sh }
                } else {
                    (dy * 256) / sh
                };
                let which = self.dragging_sheet;
                STATE.with(|s| {
                    if which == 1 {
                        s.anim.scrub_shade(val);
                    } else {
                        s.anim.scrub_notif(val);
                    }
                    s.dirty = true;
                });
                return true;
            }
            if self.edge_back_drag {
                let drag = dx.clamp(0, (width as i32) / 2);
                STATE.with(|s| {
                    s.anim.edge_drag_dx = drag;
                    s.dirty = true;
                });
                return true;
            }
            if self.dragging_slider {
                if self.locked_shade_slider != 0 && shade_open {
                    let layout = screens::shade_geometry(width as i32, height as i32);
                    return apply_shade_slider(self.locked_shade_slider, self.smooth_x, layout);
                }
                let (_hit, changed) =
                    try_drag_slider(self.start_x, self.start_y, self.smooth_x, width as i32, height as i32);
                return changed;
            }
            if self.dragging_view {
                if !shade_open && !notif_open && (step_dx != 0 || step_dy != 0) {
                    return try_drag_view(
                        self.start_x,
                        self.start_y,
                        step_dx,
                        step_dy,
                        width as i32,
                        height as i32,
                    );
                }
                return false;
            }
            // Strictly isolate modal Control Center / Notification Center: never scroll background app!
            if self.scrolling && notif_open && step_dy != 0 {
                let _ = screens::notif_scroll_by(step_dy, width as i32, height as i32);
                return true;
            }
            if !shade_open && !notif_open && step_dy != 0 {
                self.scrolling = true;
                self.scroll_vel_y = (self.scroll_vel_y * 2 + step_dy * 3) / 5;
                let _ = try_scroll_list(self.start_x, self.start_y, step_dy, width as i32, height as i32);
                return true;
            }
            return false;
        }

        if notif_open {
            // Swipe left on an individual notification card to dismiss it
            if dx <= -48 && dx.abs() > dy.abs() * 2 {
                if let Some(idx) = screens::notif_card_index_at(self.start_x, self.start_y, width as i32, height as i32) {
                    if crate::services::notify::remove_at(idx) {
                        show_toast("Notification dismissed");
                        self.triggered = true;
                        return true;
                    }
                }
            }
            // Scroll notification list when cards overflow, otherwise swipe up to close Notification Center
            if dy.abs() >= 12 && dy.abs() > dx.abs() {
                let layout = screens::notif_geometry(width as i32, height as i32);
                let (cur_s, max_s) = screens::notif_scroll_bounds(width as i32, height as i32);
                let in_list = self.start_y < layout.close_btn.1 - 8;
                if in_list && max_s > 0 && ((dy < 0 && cur_s < max_s) || (dy > 0 && cur_s > 0)) {
                    self.scrolling = true;
                    self.triggered = true;
                    let _ = screens::notif_scroll_by(dy, width as i32, height as i32);
                    return true;
                }
                if dy <= -12 {
                    self.dragging_sheet = 2;
                    self.sheet_was_open = true;
                    self.triggered = true;
                    let sh = layout.panel.3.max(120);
                    let val = 256 + (dy * 256) / sh;
                    STATE.with(|s| {
                        s.anim.scrub_notif(val);
                        s.dirty = true;
                    });
                    return true;
                }
            }
            return false;
        }

        // If slide-down Control Center is open, it owns 100% of touch events (zero background conflict).
        if shade_open {
            let layout = screens::shade_geometry(width as i32, height as i32);
            if components::slider_hit(self.start_x, self.start_y, layout.vol_slider) {
                self.locked_shade_slider = 1;
                self.dragging_slider = true;
                self.triggered = true;
                return apply_shade_slider(1, x, layout);
            }
            if components::slider_hit(self.start_x, self.start_y, layout.bright_slider) {
                self.locked_shade_slider = 2;
                self.dragging_slider = true;
                self.triggered = true;
                return apply_shade_slider(2, x, layout);
            }
            // Interactive 1:1 finger drag upward to close Control Center
            if dy <= -12 && dy.abs() > dx.abs() {
                self.dragging_sheet = 1;
                self.sheet_was_open = true;
                self.triggered = true;
                let sh = layout.panel.3.max(120);
                let val = 256 + (dy * 256) / sh;
                STATE.with(|s| {
                    s.anim.scrub_shade(val);
                    s.dirty = true;
                });
                return true;
            }
            return false;
        }

        // Slider drag inside active React Native app.
        let (slider_hit, slider_changed) =
            try_drag_slider(self.start_x, self.start_y, x, width as i32, height as i32);
        if slider_hit {
            self.dragging_slider = true;
            self.triggered = true;
            return slider_changed;
        }

        let home_bar_zone =
            self.start_y >= height as i32 - if screens::is_compact(height as i32) { 34 } else { 64 };

        let top_bar_zone = self.start_y < screens::top_bar_h(height as i32) + 18;
        let left_edge_zone = self.start_x < 36;

        // Priority 0: Split top Status Bar interactive pull-down (1:1 finger tracking):
        // - Left half -> Notification Center
        // - Right half -> Control Center
        if top_bar_zone && dy >= 12 && dy.abs() * 3 >= dx.abs() * 2 {
            let which = if self.start_x < (width as i32) / 2 { 2 } else { 1 };
            self.dragging_sheet = which;
            self.sheet_was_open = false;
            self.triggered = true;
            let sh = if which == 1 {
                screens::shade_geometry(width as i32, height as i32).panel.3.max(120)
            } else {
                screens::notif_geometry(width as i32, height as i32).panel.3.max(120)
            };
            let val = (dy * 256) / sh;
            STATE.with(|s| {
                if which == 1 {
                    s.anim.scrub_shade(val);
                } else {
                    s.anim.scrub_notif(val);
                }
                s.dirty = true;
            });
            return true;
        }

        // Keep modal on-screen QWERTY keyboard isolated from home-bar, edge-back, map-pan, and scroll gestures.
        if has_active_text_input() {
            return false;
        }

        // Priority 1: Bottom-edge iOS Home Indicator swipe up:
        // - From Launcher Home -> opens React Native App Switcher
        // - Long swipe up (dy <= -120) from any app -> opens App Switcher
        // - Short/medium swipe up from any app -> returns to React Native Launcher Home
        if home_bar_zone && dy <= -28 && dy.abs() * 3 >= dx.abs() * 2 {
            if is_active_app("launcher") || (!is_active_app("switcher") && dy <= -120) {
                open_switcher();
            } else {
                open_home();
            }
            self.triggered = true;
            return true;
        }

        // Priority 1b: Interactive left-edge iOS Back Swipe (screen tracks thumb, commits pop/home on release).
        if left_edge_zone && dx >= 14 && dx.abs() > dy.abs() * 2 && !is_active_app("launcher") {
            self.edge_back_drag = true;
            self.triggered = true;
            STATE.with(|s| {
                s.anim.edge_drag_dx = dx.clamp(0, (width as i32) / 2);
                s.dirty = true;
            });
            return true;
        }

        // Priority 1c: Interactive 1:1 finger drag inside a NativeView (e.g. Google Maps pan).
        if !home_bar_zone
            && (dx.abs() >= 8 || dy.abs() >= 8)
            && try_drag_view(self.start_x, self.start_y, dx, dy, width as i32, height as i32)
        {
            self.dragging_view = true;
            self.triggered = true;
            return true;
        }

        // Priority 2: Drag-scroll inside React Native Fabric ScrollView.
        if !home_bar_zone
            && dy.abs() >= 14
            && dy.abs() > dx.abs()
            && try_scroll_list(self.start_x, self.start_y, dy, width as i32, height as i32)
        {
            self.scrolling = true;
            self.scroll_vel_y = dy / 2;
            self.triggered = true;
            return true;
        }

        // Priority 4: Split swipe down on Launcher (Left -> Notifications, Right -> Control Center).
        if dy >= SWIPE_THRESHOLD && dy.abs() > dx.abs() && is_active_app("launcher") {
            if self.start_x < (width as i32) / 2 {
                set_notif_shade(true);
            } else {
                set_control_shade(true);
            }
            self.triggered = true;
            return true;
        }

        false
    }
}

async fn touch_task(mut touch: Box<dyn TouchDevice>, width: usize, height: usize) {
    const TOUCH_ERR_HOLD: u8 = 3;
    let mut gesture = GestureTracker::new();
    let mut prev_sample: Option<(u16, u16)> = None;
    let mut err_streak: u8 = 0;
    loop {
        let sample = match touch.poll() {
            Ok(pt) => {
                err_streak = 0;
                let coords = pt.map(|p| (p.x, p.y));
                STATE.with(|state| {
                    state.touch_down = coords.is_some();
                    if let Some(c) = coords {
                        state.touch_samples = state.touch_samples.wrapping_add(1);
                        state.last_touch = Some(c);
                    }
                });
                coords
            }
            Err(error) => {
                let errs = STATE.with(|state| {
                    state.touch_errors = state.touch_errors.saturating_add(1);
                    state.touch_errors
                });
                if errs == 1 || errs % 100 == 0 {
                    kprintln!("touch: poll error #{}: {}", errs, error);
                }
                err_streak = err_streak.saturating_add(1);
                // Hold active touch across brief I2C bus contention so drags do not break.
                if prev_sample.is_some() && err_streak <= TOUCH_ERR_HOLD {
                    prev_sample
                } else {
                    None
                }
            }
        };

        match (prev_sample, sample) {
            (None, Some((x, y))) => {
                crate::kernel::input::push(crate::kernel::input::InputEvent::PointerDown { x, y });
            }
            (Some(prev), Some((x, y))) if prev != (x, y) => {
                crate::kernel::input::push(crate::kernel::input::InputEvent::PointerMove { x, y });
            }
            (Some(_), None) => {
                crate::kernel::input::push(crate::kernel::input::InputEvent::PointerUp);
            }
            _ => {}
        }
        prev_sample = sample;

        let acted = gesture.update(sample, width, height);
        // Anchor press highlight to touch-down coordinate while waiting for tap/gesture so
        // 1-2px capacitive finger jitter never triggers redundant full-screen PSRAM redraws.
        let next_press = if gesture.active && !gesture.triggered {
            Some((gesture.start_x, gesture.start_y))
        } else {
            None
        };
        STATE.with(|state| {
            if acted || state.press_pos != next_press {
                state.press_pos = next_press;
                state.dirty = true;
            }
        });

        let poll_ms = if gesture.active { 5 } else { 10 };
        time::sleep_ms(poll_ms).await;
    }
}

async fn run(mut display: Box<dyn DisplayDevice>) {
    let mut first_frame = true;
    let mut backlight_on = false;
    let width = display.width();
    let height = display.height();
    let mut tick: u8 = 0;
    let mut last_clock_min: u32 = u32::MAX;

    #[inline]
    fn take_due_nvs(deadline_ms: &mut u64, val: u8, now_ms: u64) -> Option<u8> {
        if *deadline_ms != 0 && now_ms >= *deadline_ms {
            *deadline_ms = 0;
            Some(val)
        } else {
            None
        }
    }

    loop {
        drain_input_events();
        // Flush time-debounced brightness/volume saves to Flash NVS strictly after finger release
        let now_ms = time::millis();
        let (persist_bright, persist_vol) = STATE.with(|state| {
            if state.touch_down {
                (None, None)
            } else {
                (
                    take_due_nvs(&mut state.bright_save_at_ms, state.brightness, now_ms),
                    take_due_nvs(&mut state.vol_save_at_ms, state.vol_pending, now_ms),
                )
            }
        });
        if let Some(b) = persist_bright {
            crate::kernel::config::set_brightness(b);
        }
        if let Some(v) = persist_vol {
            crate::kernel::config::set_volume(v);
        }

        if tick % 5 == 0 {
            runtime::fabric::tick(now_ms);
            if tick % 50 == 0 {
                // Trigger one redraw when the displayed HH:MM minute rolls over (keeps S3 DMA bus idle otherwise).
                let cur_min = time::wall_hms()
                    .map(|(h, m, _)| (h as u32) * 60 + (m as u32))
                    .unwrap_or_else(|| ((time::seconds() / 60) % 1440) as u32);
                if cur_min != last_clock_min {
                    last_clock_min = cur_min;
                    STATE.with(|state| state.dirty = true);
                }
            }
            // Idle auto-dim (at 50% of timeout, min 10s) and auto-lock (at 100% of timeout)
            let timeout_s = crate::kernel::config::current().auto_lock_secs;
            if timeout_s > 0 {
                let timeout_ms = (timeout_s as u64) * 1000;
                let dim_ms = (timeout_ms / 2).max(10_000).min(timeout_ms);
                let should_lock = STATE.with(|state| {
                    if state.last_activity_ms == 0 {
                        state.last_activity_ms = now_ms;
                        return false;
                    }
                    if state.locked {
                        return false;
                    }
                    let idle = now_ms.saturating_sub(state.last_activity_ms);
                    if idle >= timeout_ms {
                        return true;
                    }
                    if idle >= dim_ms && !state.dimmed {
                        state.dimmed = true;
                        state.dirty = true;
                    }
                    false
                });
                if should_lock {
                    set_locked(true);
                }
            } else {
                STATE.with(|state| {
                    if state.dimmed {
                        state.dimmed = false;
                        state.dirty = true;
                    }
                });
            }
        }

        // Advance wall-clock UI animations (Control Center slide, screen transitions, toast, scroll inertia, sliders)
        #[cfg(feature = "drv-audio-es8311")]
        let target_vol = crate::drivers::audio::info().map(|i| i.volume).unwrap_or(70);
        #[cfg(not(feature = "drv-audio-es8311"))]
        let target_vol = 70u8;

        let (screen, enabled, should_draw, bright, animating, scroll_job) = STATE.with(|state| {
            let (mut anim_active, dt_ms, scroll_delta) =
                state.anim.step(now_ms, state.toast_until_ms);
            let target_bright = if state.dimmed {
                state.brightness.min(15)
            } else {
                state.brightness
            };
            if state.disp_brightness != target_bright {
                state.disp_brightness =
                    anim::approach_u8(state.disp_brightness, target_bright, dt_ms, 28)
                        .clamp(10, 100);
                anim_active = true;
            }
            if state.disp_volume != target_vol {
                state.disp_volume =
                    anim::approach_u8(state.disp_volume, target_vol, dt_ms, 28).clamp(0, 100);
                anim_active = true;
            }
            let scroll_job = if scroll_delta != 0
                && !state.control_shade
                && !state.notif_shade
                && !state.locked
                && !crate::services::locale::is_alarm_ringing()
            {
                Some((
                    state.anim.scroll_anchor_x,
                    state.anim.scroll_anchor_y,
                    scroll_delta,
                ))
            } else {
                None
            };
            // Avoid unnecessary periodic full-screen PSRAM redraws on ESP32-S3 RGB panels
            // (keeps PSRAM bus 100% idle for LCD_CAM DMA when nothing on screen changed).
            let periodic = if cfg!(feature = "drv-s3-rgb") {
                false
            } else {
                tick == 0 || (state.screen == Screen::AppHost && (tick % 50 == 0))
            };
            let draw = first_frame
                || state.dirty
                || anim_active
                || scroll_job.is_some()
                || periodic;
            if draw && state.enabled && !first_frame {
                state.dirty = false;
            }
            (
                state.screen,
                state.enabled,
                draw,
                state.disp_brightness,
                anim_active || scroll_job.is_some(),
                scroll_job,
            )
        });

        if let Some((ax, ay, dy)) = scroll_job {
            if !try_scroll_list(ax, ay, dy, width as i32, height as i32) {
                STATE.with(|s| s.anim.stop_scroll_momentum());
            }
        }

        if enabled && should_draw {
            let draw_t0 = time::millis();
            // Draw into the back buffer while the DMA scans the front one.
            display.wait_vsync();

            {
                let buffer = display.framebuffer();
                let mut canvas = canvas::Canvas::new(buffer, width, height);

                if first_frame {
                    screens::splash(&mut canvas);
                    first_frame = false;
                } else {
                    let frame = snapshot(screen, width, height);
                    screens::draw(&mut canvas, &frame);
                }

                // Record the frame for the remote `FRAME` command by reference;
                // never copy the whole buffer (it starves the DSI VDMA).
                MIRROR_FRAME.with(|m| {
                    m.width = width;
                    m.height = height;
                    m.ptr = buffer.as_ptr() as usize;
                });
            }

            display.set_brightness(bright);
            display.present();

            if !backlight_on {
                display.backlight_on();
                backlight_on = true;
            }

            let draw_ms = time::millis().saturating_sub(draw_t0) as u32;
            LAST_DRAW_MS.store(draw_ms, core::sync::atomic::Ordering::Relaxed);
            STATE.with(|state| state.frames = state.frames.wrapping_add(1));
        }

        tick = (tick + 1) % 50;
        let still_dirty = animating || STATE.with(|s| s.dirty);
        // Pace redraws (>=16ms) so PSRAM CPU writes never starve MIPI-DSI VDMA (P4) or LCD_CAM DMA (S3).
        time::sleep_ms(if still_dirty { 16 } else { 24 }).await;
    }
}

fn live_ble_enabled(fallback: bool) -> bool {
    #[cfg(feature = "chip-esp32p4")]
    {
        let _ = fallback;
        crate::drivers::ble::is_enabled()
    }
    #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
    {
        let _ = fallback;
        crate::drivers::ble_s3::is_enabled()
    }
    #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
    {
        fallback
    }
}

fn is_wifi_active_link() -> bool {
    #[cfg(feature = "chip-esp32p4")]
    {
        matches!(
            crate::drivers::wifi::connect_status(),
            crate::drivers::wifi::ConnectStatus::Connected
                | crate::drivers::wifi::ConnectStatus::Connecting
        )
    }
    #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
    {
        matches!(
            crate::drivers::wifi_s3::connect_status(),
            crate::drivers::wifi_s3::ConnectStatus::Connected
                | crate::drivers::wifi_s3::ConnectStatus::Connecting
        )
    }
    #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
    {
        false
    }
}

/// Capture everything the screens need for one frame.
fn snapshot(screen: Screen, width: usize, height: usize) -> screens::Frame {
    let heap = heap::stats();
    let tasks = executor::EXECUTOR.task_info();
    let spawned = executor::EXECUTOR.spawned();
    let alive = executor::EXECUTOR.alive();
    let now_ms = time::millis();
    let touch_ready = STATE.with(|state| state.touch_ready);
    let press_pos = STATE.with(|state| state.press_pos);

    let percent = if heap.total == 0 {
        0
    } else {
        (heap.used * 100 / heap.total) as u8
    };

    let (
        history,
        history_len,
        audio_vol,
        toast,
        toast_len,
        reboot_armed,
        wifi_enabled,
        ble_enabled,
        control_shade,
        brightness,
        shade_anim,
        toast_anim,
        trans_offset,
        locked,
        pin_len,
        pin_error,
        notif_shade,
        notif_anim,
        lock_anim,
        pin_shake_dx,
    ) = STATE.with(|state| {
        // Sample twice a second; the sparkline then covers ~24 seconds.
        if state.history_len == 0 || now_ms.saturating_sub(state.last_sample_ms) >= 500 {
            if state.history_len < screens::HISTORY {
                state.history[state.history_len] = percent;
                state.history_len += 1;
            } else {
                state.history.copy_within(1..screens::HISTORY, 0);
                state.history[screens::HISTORY - 1] = percent;
            }
            state.last_sample_ms = now_ms;
        }

        let mut copy = [0u8; screens::HISTORY];
        copy[..state.history_len].copy_from_slice(&state.history[..state.history_len]);
        #[cfg(feature = "drv-audio-es8311")]
        let vol = Some(state.disp_volume);
        #[cfg(not(feature = "drv-audio-es8311"))]
        let vol: Option<u8> = None;
        let t_len = if now_ms < state.toast_until_ms {
            state.toast_len
        } else {
            0
        };
        (
            copy,
            state.history_len,
            vol,
            state.toast_msg,
            t_len,
            now_ms < state.reboot_armed_until_ms,
            state.wifi_enabled,
            state.ble_enabled,
            state.control_shade,
            state.disp_brightness,
            state.anim.shade_val,
            state.anim.toast_progress(now_ms, state.toast_until_ms),
            state.anim.transition_offset(width as i32, height as i32),
            state.locked,
            state.pin_len,
            now_ms < state.pin_error_until_ms,
            state.notif_shade,
            state.anim.notif_val,
            state.anim.lock_val,
            state.anim.pin_shake_dx(now_ms),
        )
    });

    let wifi_enabled_val = wifi_enabled || is_wifi_active_link();
    let ble_enabled_val = live_ble_enabled(ble_enabled);

    screens::Frame {
        screen,
        width,
        height,
        now_ms,
        heap,
        tasks,
        spawned,
        alive,
        history,
        history_len,
        touch_ready,
        press_pos,
        audio_vol,
        toast_msg: toast,
        toast_len,
        reboot_armed,
        wifi_enabled: wifi_enabled_val,
        ble_enabled: ble_enabled_val,
        control_shade,
        brightness,
        shade_anim,
        toast_anim,
        trans_offset,
        locked,
        pin_len,
        pin_error,
        notif_shade,
        notif_unread: crate::services::notify::unread_count().min(99) as u8,
        notif_anim,
        lock_anim,
        pin_shake_dx,
    }
}

fn lock_screen_touch(x: i32, y: i32, width: i32, height: i32) {
    let layout = screens::lock_geometry(width, height);
    for (idx, &rect) in layout.keys.iter().enumerate() {
        if !in_rect(x, y, rect) {
            continue;
        }
        let now = time::millis();
        enum PinAction {
            None,
            Unlocked,
            WrongPin,
        }
        let res = STATE.with(|s| {
            s.pin_error_until_ms = 0;
            if idx == 9 {
                // CLR
                s.pin_len = 0;
                return PinAction::None;
            }
            if idx == 11 {
                // DEL
                if s.pin_len > 0 {
                    s.pin_len -= 1;
                }
                return PinAction::None;
            }
            let digit = if idx == 10 { 0u8 } else { (idx + 1) as u8 };
            if (s.pin_len as usize) < 4 {
                s.pin_buf[s.pin_len as usize] = digit;
                s.pin_len += 1;
            }
            if s.pin_len == 4 {
                let target = crate::kernel::config::current().pin;
                if s.pin_buf == target {
                    s.locked = false;
                    s.pin_len = 0;
                    s.pin_buf = [0; 4];
                    s.anim.set_lock_visible(false, now, false);
                    return PinAction::Unlocked;
                } else {
                    s.pin_len = 0;
                    s.pin_buf = [0; 4];
                    s.pin_error_until_ms = now + 1500;
                    s.anim.start_pin_shake(now);
                    return PinAction::WrongPin;
                }
            }
            PinAction::None
        });
        match res {
            PinAction::Unlocked => {
                let _ = crate::services::dispatch("beep:1047:60");
                show_toast("Unlocked");
            }
            PinAction::WrongPin => {
                let _ = crate::services::dispatch("beep:240:120");
            }
            PinAction::None => {}
        }
        return;
    }
}

fn notif_shade_touch(x: i32, y: i32, width: i32, height: i32) {
    let layout = screens::notif_geometry(width, height);
    if !in_rect(x, y, layout.panel) || in_rect(x, y, layout.close_btn) {
        set_notif_shade(false);
        return;
    }
    if in_rect(x, y, layout.clear_btn) {
        crate::services::notify::clear_all();
        screens::notif_reset_scroll();
        show_toast("Notifications cleared");
        return;
    }
    if in_rect(x, y, layout.lock_btn) {
        set_locked(true);
        return;
    }
    if let Some(idx) = screens::notif_card_index_at(x, y, width, height) {
        if !crate::services::notify::mark_read_at(idx) {
            show_toast("Swipe left to dismiss");
        }
    }
}

fn handle_tap(x: i32, y: i32, width: usize, height: usize) {
    note_activity();
    if crate::services::locale::is_alarm_ringing() {
        let layout = screens::alarm_overlay_geometry(width as i32, height as i32);
        if in_rect(x, y, layout.snooze_btn) {
            crate::services::locale::alarm_snooze(5);
            show_toast("Alarm snoozed +5 min");
        } else if in_rect(x, y, layout.dismiss_btn) {
            crate::services::locale::alarm_dismiss();
            show_toast("Alarm dismissed");
        }
        return;
    }
    if STATE.with(|s| s.locked) {
        lock_screen_touch(x, y, width as i32, height as i32);
        return;
    }
    if STATE.with(|s| s.notif_shade) {
        notif_shade_touch(x, y, width as i32, height as i32);
        return;
    }
    if STATE.with(|s| s.control_shade) {
        control_shade_touch(x, y, width as i32, height as i32);
        return;
    }

    let footer_y = if has_active_text_input() {
        height as i32 - (screens::FOOTER / 2).max(10)
    } else {
        height as i32 - screens::FOOTER - 6
    };
    let current = STATE.with(|state| state.screen);

    if y >= footer_y {
        // Tapping the iPhone/HyperOS Home Indicator returns cleanly to React Native Launcher Home.
        open_home();
        return;
    }

    // Tapping top-left clock / notification badge opens Notification Center.
    if y < screens::top_bar_h(height as i32) + 4 && x < (width as i32 / 3) {
        set_notif_shade(true);
        return;
    }

    // Tapping top-right Wi-Fi / Bluetooth / Battery cluster opens Control Center.
    if y < screens::top_bar_h(height as i32) + 4 && x > (width as i32 * 2) / 3 {
        set_control_shade(true);
        return;
    }

    // Tapping the centered top bar segment toggles React Native App Switcher from any screen
    // without overlapping the left (Notification Center) or right (Control Center) hit zones.
    if y < screens::top_bar_h(height as i32) + 4
        && x >= (width as i32 / 3)
        && x <= (width as i32 * 2) / 3
    {
        if is_active_app("switcher") {
            open_home();
        } else {
            open_switcher();
        }
        return;
    }

    apps::on_touch(
        current,
        &apps::TouchCtx {
            x,
            y,
            width: width as i32,
            height: height as i32,
        },
    );
}

pub(self) fn in_rect(x: i32, y: i32, r: (i32, i32, i32, i32)) -> bool {
    components::hit_rect(x, y, r, 4)
}

pub fn spawn_counter_app() {
    let running = executor::EXECUTOR
        .task_info()
        .iter()
        .filter(|task| task.name == "app-counter" && task.state != "finished")
        .count();
    if running < MAX_APP_COUNTERS {
        let index = executor::EXECUTOR.spawned() as u32 + 1;
        let _ = executor::spawn("app-counter", crate::apps::counter(index, 1000));
        show_toast("Started counter task");
    } else {
        show_toast("Max 8 counters reached");
    }
}

fn try_drag_view(
    start_x: i32,
    start_y: i32,
    step_dx: i32,
    step_dy: i32,
    width: i32,
    height: i32,
) -> bool {
    if STATE.with(|s| s.screen == Screen::AppHost) {
        return runtime::fabric::try_drag_view(start_x, start_y, step_dx, step_dy, width, height);
    }
    false
}

fn try_scroll_list(start_x: i32, start_y: i32, delta_y: i32, width: i32, height: i32) -> bool {
    runtime::fabric::scroll_by(start_x, start_y, delta_y, width, height)
}

fn apply_shade_slider(which: u8, cur_x: i32, layout: screens::ShadeLayout) -> bool {
    match which {
        1 => {
            #[cfg(feature = "drv-audio-es8311")]
            {
                let val = components::slider_value(cur_x, layout.vol_slider, 0, 100) as u8;
                if crate::drivers::audio::info().map(|i| i.volume) != Some(val) {
                    set_volume_live(val);
                    return true;
                }
            }
            let _ = (cur_x, layout);
            false
        }
        2 => {
            let val = components::slider_value(cur_x, layout.bright_slider, 10, 100) as u8;
            let changed = brightness() != val;
            if changed {
                set_brightness_live(val);
            }
            changed
        }
        _ => false,
    }
}

fn try_drag_slider(start_x: i32, start_y: i32, cur_x: i32, width: i32, height: i32) -> (bool, bool) {
    if STATE.with(|s| s.control_shade) {
        let layout = screens::shade_geometry(width, height);
        if components::slider_hit(start_x, start_y, layout.vol_slider) {
            return (true, apply_shade_slider(1, cur_x, layout));
        }
        if components::slider_hit(start_x, start_y, layout.bright_slider) {
            return (true, apply_shade_slider(2, cur_x, layout));
        }
        return (false, false);
    }

    if STATE.with(|s| s.screen == Screen::AppHost) {
        return runtime::fabric::try_drag_slider(start_x, start_y, cur_x, width, height);
    }
    (false, false)
}

fn control_shade_touch(x: i32, y: i32, width: i32, height: i32) {
    let layout = screens::shade_geometry(width, height);
    if !in_rect(x, y, layout.panel) || in_rect(x, y, layout.close) {
        set_control_shade(false);
        return;
    }

    if components::slider_hit(x, y, layout.vol_slider) {
        #[cfg(feature = "drv-audio-es8311")]
        {
            let val = components::slider_value(x, layout.vol_slider, 0, 100) as u8;
            set_volume_live(val);
        }
        return;
    }
    if components::slider_hit(x, y, layout.bright_slider) {
        let val = components::slider_value(x, layout.bright_slider, 10, 100) as u8;
        set_brightness(val);
        return;
    }

    if in_rect(x, y, layout.wifi) {
        let on = STATE.with(|s| {
            s.wifi_enabled = !s.wifi_enabled;
            s.wifi_enabled
        });
        crate::kernel::config::set_wifi_enabled(on);
        if !on && is_wifi_active_link() {
            let _ = crate::services::dispatch("net:disconnect");
            show_toast("Wi-Fi OFF");
        } else if on && crate::services::net::reconnect_saved() {
            show_toast("Wi-Fi connecting...");
        } else {
            show_toast(if on { "Wi-Fi ON" } else { "Wi-Fi OFF" });
        }
    } else if in_rect(x, y, layout.ble) {
        let status = crate::services::dispatch("ble:toggle").flatten();
        let on = STATE.with(|s| {
            let fallback = !s.ble_enabled;
            s.ble_enabled = live_ble_enabled(fallback);
            s.ble_enabled
        });
        #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
        crate::kernel::config::set_ble(on, false);
        show_toast(status.unwrap_or(if on { "Bluetooth ON" } else { "Bluetooth OFF" }));
    } else if in_rect(x, y, layout.dnd) {
        let on = crate::services::notify::toggle_dnd();
        show_toast(if on { "Do Not Disturb ON" } else { "Do Not Disturb OFF" });
    } else if in_rect(x, y, layout.theme_btn) {
        if let Some(Some(msg)) = crate::services::dispatch("display:theme") {
            show_toast(msg);
        }
    } else if in_rect(x, y, layout.lock_btn) {
        set_locked(true);
    } else if in_rect(x, y, layout.settings) {
        set_control_shade(false);
        if let Some(msg) = crate::services::sys::open_rn_app("settings") {
            show_toast(msg);
        }
    }
}

