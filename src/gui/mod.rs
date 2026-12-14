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

pub mod apps;
pub mod canvas;
pub mod cjk_font;
pub mod components;
pub mod i18n;
pub mod icons;
pub mod log;
#[cfg(feature = "drv-wifi-s3")]
pub mod png_dec;
pub mod screens;
pub mod theme;

use alloc::boxed::Box;

use crate::drivers::{DisplayDevice, TouchDevice};
use crate::kernel::{executor, heap, sync::Mutex, time};

pub(super) const MAX_APP_COUNTERS: usize = 8;

/// The pages the GUI can show.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    Tasks,
    Control,
    Wifi,
    Bluetooth,
    Theme,
    Language,
    Maps,
    Camera,
    Power,
    Alarm,
    Settings,
    TimeSettings,
    About,
    TouchTest,
    Apps,
    Switcher,
    AppHost,
    Store,
}

impl Screen {
    /// All screens, in cycle order.
    pub const ALL: [Screen; 19] = [
        Screen::Dashboard,
        Screen::Tasks,
        Screen::Control,
        Screen::Wifi,
        Screen::Bluetooth,
        Screen::Theme,
        Screen::Language,
        Screen::Maps,
        Screen::Camera,
        Screen::Power,
        Screen::Alarm,
        Screen::Settings,
        Screen::TimeSettings,
        Screen::About,
        Screen::TouchTest,
        Screen::Apps,
        Screen::Switcher,
        Screen::AppHost,
        Screen::Store,
    ];

    /// Zero-based position in [`Screen::ALL`].
    pub const fn index(self) -> usize {
        match self {
            Screen::Dashboard => 0,
            Screen::Tasks => 1,
            Screen::Control => 2,
            Screen::Wifi => 3,
            Screen::Bluetooth => 4,
            Screen::Theme => 5,
            Screen::Language => 6,
            Screen::Maps => 7,
            Screen::Camera => 8,
            Screen::Power => 9,
            Screen::Alarm => 10,
            Screen::Settings => 11,
            Screen::TimeSettings => 12,
            Screen::About => 13,
            Screen::TouchTest => 14,
            Screen::Apps => 15,
            Screen::Switcher => 16,
            Screen::AppHost => 17,
            Screen::Store => 18,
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

    /// Parse a shell argument (`1`..=`8` or a screen name).
    pub fn from_arg(text: &str) -> Option<Screen> {
        match text {
            "1" | "dash" | "dashboard" | "home" => Some(Screen::Dashboard),
            "2" | "tasks" | "ps" => Some(Screen::Tasks),
            "3" | "ctrl" | "control" => Some(Screen::Control),
            "4" | "wifi" | "net" | "network" => Some(Screen::Wifi),
            "5" | "bt" | "ble" | "bluetooth" => Some(Screen::Bluetooth),
            "6" | "theme" | "dark" | "light" => Some(Screen::Theme),
            "7" | "lang" | "language" => Some(Screen::Language),
            "8" | "map" | "maps" | "nav" => Some(Screen::Maps),
            "9" | "cam" | "camera" | "photo" => Some(Screen::Camera),
            "10" | "power" | "battery" | "bat" => Some(Screen::Power),
            "11" | "alarm" | "clock" => Some(Screen::Alarm),
            "12" | "settings" | "prefs" => Some(Screen::Settings),
            "13" | "time" | "datetime" | "tz" => Some(Screen::TimeSettings),
            "14" | "about" | "info" => Some(Screen::About),
            "15" | "touch" | "touchtest" => Some(Screen::TouchTest),
            "16" | "apps" | "launcher" => Some(Screen::Apps),
            "17" | "switcher" | "recent" | "recents" => Some(Screen::Switcher),
            "18" | "store" | "pkg" | "appstore" => Some(Screen::Store),
            _ => None,
        }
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
    wifi_scanned: bool,
    wifi_kb_open: bool,
    wifi_details_open: bool,
    wifi_kb_mode: u8,
    wifi_selected_ssid: [u8; 32],
    wifi_selected_len: usize,
    wifi_pass: [u8; 32],
    wifi_pass_len: usize,
    wifi_scroll: i32,
    tasks_scroll: i32,
    tasks_tab: u8,
    ble_scroll: i32,
    apps_scroll: i32,
    settings_scroll: i32,
    switcher_scroll: i32,
    recent_apps: [Screen; 8],
    recent_len: usize,
    ble_enabled: bool,
    ble_discoverable: bool,
    ble_scanned: bool,
    control_shade: bool,
    brightness: u8,
}

impl UiState {
    const fn new() -> Self {
        Self {
            screen: Screen::Apps,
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
            wifi_scanned: false,
            wifi_kb_open: false,
            wifi_details_open: false,
            wifi_kb_mode: 0,
            wifi_selected_ssid: [0; 32],
            wifi_selected_len: 0,
            wifi_pass: [0; 32],
            wifi_pass_len: 0,
            wifi_scroll: 0,
            tasks_scroll: 0,
            tasks_tab: 0,
            ble_scroll: 0,
            apps_scroll: 0,
            settings_scroll: 0,
            switcher_scroll: 0,
            recent_apps: [Screen::Dashboard; 8],
            recent_len: 0,
            ble_enabled: false,
            ble_discoverable: false,
            ble_scanned: false,
            control_shade: false,
            brightness: if cfg!(feature = "chip-esp32p4") { 50 } else { 100 },
        }
    }
}

pub(self) fn show_toast(msg: &str) {
    let now = time::millis();
    STATE.with(|state| {
        let bytes = msg.as_bytes();
        let len = bytes.len().min(state.toast_msg.len());
        state.toast_msg[..len].copy_from_slice(&bytes[..len]);
        state.toast_len = len;
        state.toast_until_ms = now + 1800;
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

/// Base64-encode native-resolution RGB565 run-length data directly from PSRAM.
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

    let mut runs = 0usize;
    let mut i = 0usize;
    while i < n {
        let val = pixels[i];
        let mut cnt = 1u8;
        while i + (cnt as usize) < n && cnt < 255 && pixels[i + cnt as usize] == val {
            cnt += 1;
        }
        runs += 1;
        i += cnt as usize;
    }
    out.reserve(runs.saturating_mul(4));
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    i = 0;
    while i < n {
        let val = pixels[i];
        let mut cnt = 1u8;
        while i + (cnt as usize) < n && cnt < 255 && pixels[i + cnt as usize] == val {
            cnt += 1;
        }
        let n = ((cnt as u32) << 16) | (((val & 0xFF) as u32) << 8) | (val >> 8) as u32;
        out.push(TBL[((n >> 18) & 63) as usize] as char);
        out.push(TBL[((n >> 12) & 63) as usize] as char);
        out.push(TBL[((n >> 6) & 63) as usize] as char);
        out.push(TBL[(n & 63) as usize] as char);
        i += cnt as usize;
    }
    (w, h)
}

/// Spawn the GUI task (and a dedicated touch polling task when touch hardware is present).
pub fn start(display: Box<dyn DisplayDevice>, touch: Option<Box<dyn TouchDevice>>) {
    let width = display.width();
    let height = display.height();
    let cfg = crate::kernel::config::current();
    theme::set_mode(if cfg.theme_mode != 0 {
        theme::ThemeMode::Light
    } else {
        theme::ThemeMode::Dark
    });
    theme::set_accent(match cfg.accent {
        1 => theme::AccentPreset::Blue,
        2 => theme::AccentPreset::Violet,
        3 => theme::AccentPreset::Green,
        4 => theme::AccentPreset::Amber,
        _ => theme::AccentPreset::Teal,
    });
    i18n::set_lang(match cfg.lang {
        1 => i18n::Language::Vi,
        2 => i18n::Language::Zh,
        _ => i18n::Language::En,
    });
    STATE.with(|state| {
        state.touch_ready = touch.is_some();
        state.width = width;
        state.height = height;
        state.wifi_enabled = cfg.wifi_enabled != 0;
        state.ble_enabled = cfg.ble_enabled != 0;
        state.ble_discoverable = cfg.ble_discoverable != 0;
        state.brightness = cfg.brightness.clamp(10, 100);
    });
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
        if screen != Screen::Wifi {
            state.wifi_details_open = false;
        }
        if screen != Screen::Apps && screen != Screen::Switcher {
            // Move `screen` to the front of `recent_apps` (Most Recently Used).
            let mut pos = None;
            for i in 0..state.recent_len {
                if state.recent_apps[i] == screen {
                    pos = Some(i);
                    break;
                }
            }
            if let Some(idx) = pos {
                for i in (1..=idx).rev() {
                    state.recent_apps[i] = state.recent_apps[i - 1];
                }
                state.recent_apps[0] = screen;
            } else {
                let new_len = (state.recent_len + 1).min(state.recent_apps.len());
                for i in (1..new_len).rev() {
                    state.recent_apps[i] = state.recent_apps[i - 1];
                }
                state.recent_apps[0] = screen;
                state.recent_len = new_len;
            }
        }
        if screen == Screen::Switcher {
            state.switcher_scroll = 0;
        }
        state.dirty = true;
    });
}

/// Close an app from background, freeing its cached resources.
pub fn close_app(screen: Screen) {
    match screen {
        Screen::Maps => apps::maps::close_app(),
        Screen::Alarm => apps::alarm::stop_ringing(),
        Screen::Wifi => STATE.with(|s| {
            s.wifi_kb_open = false;
            s.wifi_scroll = 0;
        }),
        Screen::Bluetooth => STATE.with(|s| s.ble_scroll = 0),
        Screen::Tasks => STATE.with(|s| s.tasks_scroll = 0),
        Screen::Settings => STATE.with(|s| s.settings_scroll = 0),
        _ => {}
    }

    let (width, height, rem) = STATE.with(|s| {
        let mut idx = None;
        for i in 0..s.recent_len {
            if s.recent_apps[i] == screen {
                idx = Some(i);
                break;
            }
        }
        if let Some(pos) = idx {
            for i in pos..s.recent_len.saturating_sub(1) {
                s.recent_apps[i] = s.recent_apps[i + 1];
            }
            s.recent_len = s.recent_len.saturating_sub(1);
        }
        let max_s = apps::switcher::max_scroll(s.width as i32, s.height as i32, s.recent_len);
        s.switcher_scroll = s.switcher_scroll.clamp(0, max_s);
        s.dirty = true;
        (s.width, s.height, s.recent_len)
    });
    let _ = (width, height);
    crate::kprintln!("os: closed background app '{}' (remaining={})", screen.name(), rem);
    let mut msg = canvas::FmtBuf::<32>::new();
    let _ = core::fmt::Write::write_fmt(&mut msg, format_args!("Closed {}", screen.name()));
    show_toast(msg.as_str());
}

/// Close all background apps and free cached resources.
pub fn close_all_apps() {
    let (list, len) = STATE.with(|s| (s.recent_apps, s.recent_len));
    for i in 0..len {
        let scr = list[i];
        match scr {
            Screen::Maps => apps::maps::close_app(),
            Screen::Alarm => apps::alarm::stop_ringing(),
            _ => {}
        }
    }
    STATE.with(|s| {
        s.recent_len = 0;
        s.switcher_scroll = 0;
        s.wifi_kb_open = false;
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

/// Set display brightness (`10..=100`%) and redraw immediately.
pub fn set_brightness(pct: u8) -> u8 {
    let clamped = pct.clamp(10, 100);
    STATE.with(|state| {
        state.brightness = clamped;
        state.dirty = true;
    });
    crate::kernel::config::set_brightness(clamped);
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

/// Inject a simulated tap through the real `GestureTracker` pipeline (for automated self-tests).
pub fn inject_tap(x: u16, y: u16) -> bool {
    let (w, h) = STATE.with(|s| (s.width, s.height));
    let mut g = GestureTracker::new();
    let _ = g.update(Some((x, y)), w, h);
    let mut acted = g.update(None, w, h);
    acted |= g.update(None, w, h);
    if acted {
        STATE.with(|s| s.dirty = true);
    }
    acted
}

/// Whether a GUI screen currently has an active text input field focused.
pub fn has_active_text_input() -> bool {
    let (wifi_active, maps_active) = STATE.with(|s| {
        (
            s.screen == Screen::Wifi && s.wifi_kb_open,
            s.screen == Screen::Maps,
        )
    });
    wifi_active || (maps_active && apps::maps::search_input_active())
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
                set_screen(Screen::Apps);
            }
        }
    }
}

/// Forward a BLE, USB-Serial, or UART keyboard event to the active TextInput.
pub fn handle_external_key(ev: components::KeyboardEvent) -> bool {
    let (wifi_active, maps_active) = STATE.with(|s| {
        (
            s.screen == Screen::Wifi && s.wifi_kb_open,
            s.screen == Screen::Maps,
        )
    });
    if wifi_active {
        apps::wifi::on_keyboard_event(ev);
    } else if maps_active && apps::maps::search_input_active() {
        apps::maps::on_search_keyboard_event(ev);
    } else {
        return false;
    }
    mark_dirty();
    true
}

/// Type a string from an external non-BLE keyboard into the active TextInput.
pub fn type_external_text(text: &str) -> bool {
    let (wifi_active, maps_active) = STATE.with(|s| {
        (
            s.screen == Screen::Wifi && s.wifi_kb_open,
            s.screen == Screen::Maps,
        )
    });
    let map_input_active = maps_active && apps::maps::search_input_active();
    if !wifi_active && !map_input_active {
        return false;
    }
    for &b in text.as_bytes() {
        if (0x20..=0x7E).contains(&b) {
            let event = components::KeyboardEvent::Char(b);
            if wifi_active {
                apps::wifi::on_keyboard_event(event);
            } else {
                apps::maps::on_search_keyboard_event(event);
            }
        }
    }
    mark_dirty();
    true
}

/// Cancel/close the active TextInput from an external keyboard (`Esc`).
pub fn cancel_external_input() -> bool {
    let (wifi_active, maps_active) = STATE.with(|s| {
        if s.screen == Screen::Wifi && s.wifi_kb_open {
            s.wifi_kb_open = false;
            s.dirty = true;
            (true, false)
        } else {
            (false, s.screen == Screen::Maps)
        }
    });
    let cancelled = wifi_active || (maps_active && apps::maps::cancel_search_input());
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
    let mut acted = g.update(Some((x0, y0)), w, h);
    acted |= g.update(Some((mx, my)), w, h);
    acted |= g.update(Some((x1, y1)), w, h);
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
    triggered: bool,
    dragging_slider: bool,
    panning_map: bool,
}

impl GestureTracker {
    const fn new() -> Self {
        Self {
            active: false,
            start_x: 0,
            start_y: 0,
            last_x: 0,
            last_y: 0,
            triggered: false,
            dragging_slider: false,
            panning_map: false,
        }
    }

    /// Feed a continuous touch sample (`Some((x, y))` while down, `None` on release).
    /// Returns `true` if a screen change or action occurred so the GUI can redraw immediately.
    fn update(&mut self, sample: Option<(u16, u16)>, width: usize, height: usize) -> bool {
        const SWIPE_THRESHOLD: i32 = 48;
        let tap_max_drift: i32 = if width >= 800 { 36 } else { 24 };

        let Some((raw_x, raw_y)) = sample else {
            if !self.active {
                self.triggered = false;
                self.dragging_slider = false;
                self.panning_map = false;
                return false;
            }
            if STATE.with(|s| s.screen == Screen::TouchTest) {
                apps::touch_test::release();
            }
            if !self.triggered {
                let dx = self.last_x - self.start_x;
                let dy = self.last_y - self.start_y;
                if dx.abs() < tap_max_drift && dy.abs() < tap_max_drift {
                    handle_tap(self.start_x, self.start_y, width, height);
                    self.active = false;
                    self.dragging_slider = false;
                    self.panning_map = false;
                    return true;
                }
            }
            self.active = false;
            self.triggered = false;
            self.dragging_slider = false;
            self.panning_map = false;
            return false;
        };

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
            self.active = true;
            self.triggered = false;
            self.dragging_slider = false;
            self.panning_map = false;
            self.start_x = x;
            self.start_y = y;
            self.last_x = x;
            self.last_y = y;
            // Immediately latch onto a slider on touch-down so both taps and
            // drags track the finger from the very first frame.
            let (hit, changed) = try_drag_slider(x, y, x, width as i32, height as i32);
            if hit {
                self.dragging_slider = true;
                self.triggered = true;
                return changed || true;
            }
            // Touch Test draws live samples unless touching the bottom Home Bar or CLEAR button.
            if STATE.with(|s| !s.control_shade && s.screen == Screen::TouchTest)
                && y < height as i32 - if height < 240 { 34 } else { 64 }
                && !apps::touch_test::is_control(x, y, width as i32, height as i32)
            {
                apps::touch_test::record(x, y);
                return true;
            }
            return false;
        }

        let step_dx = x - self.last_x;
        let step_dy = y - self.last_y;
        self.last_x = x;
        self.last_y = y;

        if self.triggered {
            if self.dragging_slider {
                let (_hit, changed) =
                    try_drag_slider(self.start_x, self.start_y, x, width as i32, height as i32);
                return changed;
            }
            if self.panning_map {
                if step_dx != 0 || step_dy != 0 {
                    apps::maps::on_pan(step_dx, step_dy);
                    return true;
                }
                return false;
            }
            if step_dy != 0 {
                let _ = try_scroll_list(self.start_x, self.start_y, step_dy, width as i32, height as i32);
                return true;
            }
            // Touch Test draws live samples unless touching the bottom Home Bar or CLEAR button.
            if STATE.with(|s| !s.control_shade && s.screen == Screen::TouchTest)
                && y < height as i32 - if height < 240 { 34 } else { 64 }
                && !apps::touch_test::is_control(x, y, width as i32, height as i32)
            {
                apps::touch_test::record(x, y);
                return true;
            }
            return false;
        }

        let dx = x - self.start_x;
        let dy = y - self.start_y;
        let shade_open = STATE.with(|s| s.control_shade);

        // Slider drag (both inside Control Center shade and Control app).
        let (slider_hit, slider_changed) =
            try_drag_slider(self.start_x, self.start_y, x, width as i32, height as i32);
        if slider_hit {
            self.dragging_slider = true;
            self.triggered = true;
            return slider_changed;
        }

        // Map panning inside Maps viewport.
        if !shade_open
            && (dx.abs() >= 18 || dy.abs() >= 18)
            && STATE.with(|s| s.screen == Screen::Maps)
            && apps::maps::can_pan(self.start_x, self.start_y, width as i32, height as i32)
        {
            apps::maps::on_pan(dx, dy);
            self.panning_map = true;
            self.triggered = true;
            return true;
        }

        // If slide-down Control Center is open, swipe up closes it.
        if shade_open {
            if dy <= -40 && dy.abs() > dx.abs() {
                STATE.with(|s| s.control_shade = false);
                self.triggered = true;
                return true;
            }
            // Touch Test draws live samples unless touching the bottom Home Bar or CLEAR button.
            if STATE.with(|s| !s.control_shade && s.screen == Screen::TouchTest)
                && y < height as i32 - if height < 240 { 34 } else { 64 }
                && !apps::touch_test::is_control(x, y, width as i32, height as i32)
            {
                apps::touch_test::record(x, y);
                return true;
            }
            return false;
        }

        let home_bar_zone = self.start_y >= height as i32 - if height < 240 { 34 } else { 64 };
        let on_touch_test = !shade_open && STATE.with(|s| s.screen == Screen::TouchTest);
        if on_touch_test && !home_bar_zone && !apps::touch_test::is_control(self.start_x, self.start_y, width as i32, height as i32) {
            apps::touch_test::record(x, y);
            return true;
        }

        let top_bar_zone = self.start_y < screens::top_bar_h(height as i32) + 18;
        let left_edge_zone = self.start_x < 36;

        // Priority 0: Swipe down from top Status Bar / Dynamic Island opens iOS Control Center.
        if top_bar_zone && dy >= 32 && dy.abs() * 3 >= dx.abs() * 2 {
            STATE.with(|s| s.control_shade = true);
            self.triggered = true;
            return true;
        }

        // Priority 1: Bottom-edge iOS Home Indicator swipe up:
        // - From SpringBoard Home -> opens iPhone App Switcher (recent background apps)
        // - Long swipe up (dy <= -120) from any app -> opens App Switcher
        // - Short/medium swipe up from any app -> returns to SpringBoard Home
        if home_bar_zone && dy <= -28 && dy.abs() * 3 >= dx.abs() * 2 {
            let current = STATE.with(|state| state.screen);
            if current == Screen::Apps || (current != Screen::Switcher && dy <= -120) {
                set_screen(Screen::Switcher);
            } else {
                set_screen(Screen::Apps);
            }
            self.triggered = true;
            return true;
        }

        // Priority 1a: In App Switcher, swipe UP on a card closes that app from background,
        // and horizontal swipe scrolls between open app cards.
        if STATE.with(|s| s.screen == Screen::Switcher) {
            if !home_bar_zone && dy <= -40 && dy.abs() > dx.abs() {
                let (recent, len, scroll) = STATE.with(|s| (s.recent_apps, s.recent_len, s.switcher_scroll));
                if apps::switcher::try_swipe_close(
                    self.start_x,
                    self.start_y,
                    width as i32,
                    height as i32,
                    &recent[..len],
                    scroll,
                ) {
                    self.triggered = true;
                    return true;
                }
            }
            if dx.abs() >= 24 && dx.abs() > dy.abs() {
                let (len, cur_scroll) = STATE.with(|s| (s.recent_len, s.switcher_scroll));
                let max_s = apps::switcher::max_scroll(width as i32, height as i32, len);
                if max_s > 0 {
                    let l = apps::switcher::geometry(width as i32, height as i32);
                    let step = l.card_w + l.gap;
                    let next = if dx < 0 {
                        (cur_scroll + step).min(max_s)
                    } else {
                        (cur_scroll - step).max(0)
                    };
                    STATE.with(|s| s.switcher_scroll = next);
                    self.triggered = true;
                    return true;
                }
            }
        }

        // Priority 1b: Left-edge iOS Back Swipe pops hierarchically (Sub-settings -> Settings -> Home).
        if left_edge_zone && dx >= 48 && dx.abs() > dy.abs() * 2 {
            let current = STATE.with(|state| state.screen);
            let parent = current.parent_screen();
            if parent != current {
                set_screen(parent);
                self.triggered = true;
                return true;
            }
        }

        // Priority 2: Drag-scroll inside a scrollable list (above Home Bar).
        if !home_bar_zone
            && dy.abs() >= 14
            && dy.abs() > dx.abs()
            && try_scroll_list(self.start_x, self.start_y, dy, width as i32, height as i32)
        {
            self.triggered = true;
            return true;
        }

        // Priority 3: Swipe up from lower half on non-scrolling screens returns to SpringBoard Home.
        let is_scrollable = STATE.with(|s| s.screen.is_scrollable());
        if !is_scrollable && self.start_y >= height as i32 / 2 && dy <= -72 && dy.abs() > dx.abs() * 2 {
            set_screen(Screen::Apps);
            self.triggered = true;
            return true;
        }

        // Priority 4: Swipe down on SpringBoard opens Control Center.
        if dy >= SWIPE_THRESHOLD && dy.abs() > dx.abs() {
            let current = STATE.with(|state| state.screen);
            if current == Screen::Apps {
                STATE.with(|s| s.control_shade = true);
                self.triggered = true;
                return true;
            }
        }

        false
    }
}

async fn touch_task(mut touch: Box<dyn TouchDevice>, width: usize, height: usize) {
    let mut gesture = GestureTracker::new();
    let mut prev_sample: Option<(u16, u16)> = None;
    loop {
        let sample = match touch.poll() {
            Ok(pt) => {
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
                None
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
        let next_press = if gesture.active && (!gesture.triggered || gesture.dragging_slider) {
            Some((gesture.last_x, gesture.last_y))
        } else {
            None
        };
        STATE.with(|state| {
            if acted || state.press_pos != next_press {
                state.press_pos = next_press;
                state.dirty = true;
            }
        });

        time::sleep_ms(10).await;
    }
}

async fn run(mut display: Box<dyn DisplayDevice>) {
    let mut first_frame = true;
    let mut backlight_on = false;
    let width = display.width();
    let height = display.height();
    let mut tick: u8 = 0;

    loop {
        drain_input_events();
        let (screen, enabled, should_draw, bright) = STATE.with(|state| {
            let live_cam = state.screen == Screen::Camera && (tick % 50 == 0);
            let draw = first_frame || state.dirty || tick == 0 || live_cam;
            if draw && state.enabled {
                state.dirty = false;
            }
            (state.screen, state.enabled, draw, state.brightness)
        });

        if enabled && should_draw {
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

            STATE.with(|state| state.frames = state.frames.wrapping_add(1));
        }

        tick = (tick + 1) % 50;
        time::sleep_ms(10).await;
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
        wifi_scanned,
        wifi_kb_open,
        wifi_details_open,
        wifi_kb_mode,
        wifi_selected_ssid,
        wifi_selected_len,
        wifi_pass,
        wifi_pass_len,
        wifi_scroll,
        tasks_scroll,
        tasks_tab,
        ble_scroll,
        apps_scroll,
        settings_scroll,
        switcher_scroll,
        recent_apps,
        recent_len,
        ble_enabled,
        ble_discoverable,
        ble_scanned,
        control_shade,
        brightness,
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
        let vol = crate::drivers::audio::info().map(|i| i.volume);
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
            state.wifi_scanned,
            state.wifi_kb_open,
            state.wifi_details_open,
            state.wifi_kb_mode,
            state.wifi_selected_ssid,
            state.wifi_selected_len,
            state.wifi_pass,
            state.wifi_pass_len,
            state.wifi_scroll,
            state.tasks_scroll,
            state.tasks_tab,
            state.ble_scroll,
            state.apps_scroll,
            state.settings_scroll,
            state.switcher_scroll,
            state.recent_apps,
            state.recent_len,
            state.ble_enabled,
            state.ble_discoverable,
            state.ble_scanned,
            state.control_shade,
            state.brightness,
        )
    });

    let mut wifi_enabled_val = wifi_enabled;
    #[cfg(feature = "drv-wifi-s3")]
    {
        if crate::drivers::wifi_s3::is_ready() && !wifi_enabled_val && !wifi_scanned {
            wifi_enabled_val = true;
        }
    }
    #[cfg(feature = "chip-esp32p4")]
    {
        if crate::drivers::wifi::is_ready() && !wifi_enabled_val && !wifi_scanned {
            wifi_enabled_val = true;
        }
    }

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
        wifi_scanned,
        wifi_kb_open,
        wifi_details_open,
        wifi_kb_mode,
        wifi_selected_ssid,
        wifi_selected_len,
        wifi_pass,
        wifi_pass_len,
        wifi_scroll,
        tasks_scroll,
        tasks_tab,
        ble_scroll,
        apps_scroll,
        settings_scroll,
        switcher_scroll,
        recent_apps,
        recent_len,
        ble_enabled,
        ble_discoverable,
        ble_scanned,
        control_shade,
        brightness,
    }
}

fn handle_tap(x: i32, y: i32, width: usize, height: usize) {
    if STATE.with(|s| s.control_shade) {
        control_shade_touch(x, y, width as i32, height as i32);
        return;
    }

    let footer_y = height as i32 - screens::FOOTER - 6;
    let current = STATE.with(|state| state.screen);

    if y >= footer_y {
        if width >= 640 {
            let step = screens::footer_dot_step(width as i32);
            let dot_start = width as i32 - screens::MARGIN - Screen::ALL.len() as i32 * step;
            if x >= dot_start {
                let index = ((x - dot_start) / step) as usize;
                if let Some(screen) = Screen::ALL.get(index) {
                    set_screen(*screen);
                }
                return;
            }
        }
        // Tapping the iPhone Home Indicator returns cleanly to SpringBoard Home.
        set_screen(Screen::Apps);
        return;
    }

    if apps::alarm::on_overlay_touch(x, y, width as i32, height as i32) {
        return;
    }

    // Tapping the top Dynamic Island toggles iPhone App Switcher from any screen.
    if y < screens::top_bar_h(height as i32) + 4
        && x >= (width as i32 / 2 - 70)
        && x <= (width as i32 / 2 + 70)
    {
        set_screen(if current == Screen::Switcher {
            Screen::Apps
        } else {
            Screen::Switcher
        });
        return;
    }

    let (apps_scroll, settings_scroll, switcher_scroll, recent_apps, recent_len) = STATE.with(|s| {
        (
            s.apps_scroll,
            s.settings_scroll,
            s.switcher_scroll,
            s.recent_apps,
            s.recent_len,
        )
    });
    match current {
        Screen::Dashboard => apps::dashboard::on_touch(x, y, width as i32, height as i32),
        Screen::Tasks => apps::tasks::on_touch(x, y, width as i32, height as i32),
        Screen::Control => apps::control::on_touch(x, y, width as i32, height as i32),
        Screen::Wifi => apps::wifi::on_touch(x, y, width as i32, height as i32),
        Screen::Bluetooth => apps::bluetooth::on_touch(x, y, width as i32, height as i32),
        Screen::Theme => apps::theme_app::on_touch(x, y, width as i32, height as i32),
        Screen::Language => apps::language::on_touch(x, y, width as i32, height as i32),
        Screen::Maps => apps::maps::on_touch(x, y, width as i32, height as i32),
        Screen::Camera => apps::camera::on_touch(x, y, width as i32, height as i32),
        Screen::Power => apps::power::on_touch(x, y, width as i32, height as i32),
        Screen::Alarm => apps::alarm::on_touch(x, y, width as i32, height as i32),
        Screen::Settings => apps::settings::on_touch(x, y, width as i32, height as i32, settings_scroll),
        Screen::TimeSettings => apps::time_settings::on_touch(x, y, width as i32, height as i32),
        Screen::Apps => apps::launcher::on_touch(x, y, width as i32, height as i32, apps_scroll),
        Screen::Switcher => apps::switcher::on_touch(
            x,
            y,
            width as i32,
            height as i32,
            &recent_apps[..recent_len],
            switcher_scroll,
        ),
        Screen::About => {}
        Screen::TouchTest => apps::touch_test::on_touch(x, y, width as i32, height as i32),
        Screen::AppHost => apps::app_host::on_touch(x, y, width as i32, height as i32),
        Screen::Store => apps::store::on_touch(x, y, width as i32, height as i32),
    }
}

pub(self) fn in_rect(x: i32, y: i32, r: (i32, i32, i32, i32)) -> bool {
    const PAD: i32 = 4;
    x >= r.0 - PAD && x < r.0 + r.2 + PAD && y >= r.1 - PAD && y < r.1 + r.3 + PAD
}

pub(self) fn spawn_counter_app() {
    let running = executor::EXECUTOR
        .task_info()
        .iter()
        .filter(|task| task.name == "app-counter" && task.state != "finished")
        .count();
    if running < MAX_APP_COUNTERS {
        let index = executor::EXECUTOR.spawned() as u32 + 1;
        let _ = executor::spawn("app-counter", crate::apps::counter(index, 1000));
        let (w, h) = STATE.with(|s| (s.width as i32, s.height as i32));
        let list_rect = apps::tasks::list_rect(w, h);
        let count = executor::EXECUTOR.task_info().len();
        let metrics = components::scroll_list_metrics(list_rect.3, count, 22, 3);
        STATE.with(|s| s.tasks_scroll = metrics.max_scroll);
        show_toast("Started counter task");
    } else {
        show_toast("Max 8 counters reached");
    }
}

fn try_scroll_list(start_x: i32, start_y: i32, delta_y: i32, width: i32, height: i32) -> bool {
    let screen = STATE.with(|s| s.screen);
    match screen {
        Screen::Tasks => {
            let list_rect = apps::tasks::list_rect(width, height);
            if !in_rect(start_x, start_y, list_rect) {
                return false;
            }
            let tab = STATE.with(|s| s.tasks_tab);
            let count = if tab == 1 {
                crate::kernel::service::count()
            } else {
                executor::EXECUTOR.task_info().len()
            };
            let metrics = components::scroll_list_metrics(list_rect.3, count, 22, 3);
            if metrics.max_scroll == 0 {
                return false;
            }
            STATE.with(|s| {
                s.tasks_scroll = (s.tasks_scroll - delta_y).clamp(0, metrics.max_scroll);
            });
            true
        }
        Screen::Wifi => {
            let kb_open = STATE.with(|s| s.wifi_kb_open);
            if kb_open {
                return false;
            }
            let list_rect = apps::wifi::list_rect(width, height);
            if !in_rect(start_x, start_y, list_rect) {
                return false;
            }
            #[cfg(feature = "drv-wifi-s3")]
            let count = crate::drivers::wifi_s3::aps().1;
            #[cfg(not(feature = "drv-wifi-s3"))]
            let count = 0usize;
            let metrics = components::scroll_list_metrics(list_rect.3, count, 22, 3);
            if metrics.max_scroll == 0 {
                return false;
            }
            STATE.with(|s| {
                s.wifi_scroll = (s.wifi_scroll - delta_y).clamp(0, metrics.max_scroll);
            });
            true
        }
        Screen::Bluetooth => {
            #[cfg(feature = "drv-ble-s3")]
            if let Some(list_rect) = apps::bluetooth::details_list_rect(width, height) {
                if !in_rect(start_x, start_y, list_rect) {
                    return false;
                }
                let count = apps::bluetooth::details_row_count();
                let metrics = components::scroll_list_metrics(list_rect.3, count, 20, 2);
                if metrics.max_scroll == 0 {
                    return false;
                }
                STATE.with(|s| {
                    s.ble_scroll = (s.ble_scroll - delta_y).clamp(0, metrics.max_scroll);
                });
                return true;
            }

            let list_rect = apps::bluetooth::list_rect(width, height);
            if !in_rect(start_x, start_y, list_rect) {
                return false;
            }
            #[cfg(feature = "drv-ble-s3")]
            let count = crate::drivers::ble_s3::devices().1;
            #[cfg(feature = "chip-esp32p4")]
            let count = crate::drivers::ble::devices().1;
            #[cfg(not(feature = "drv-ble-s3"))]
            #[cfg(not(feature = "chip-esp32p4"))]
            let count = 0usize;
            let metrics = components::scroll_list_metrics(list_rect.3, count, 24, 2);
            if metrics.max_scroll == 0 {
                return false;
            }
            STATE.with(|s| {
                s.ble_scroll = (s.ble_scroll - delta_y).clamp(0, metrics.max_scroll);
            });
            true
        }
        Screen::Apps => {
            let list_rect = apps::launcher::list_rect(width, height);
            if !in_rect(start_x, start_y, list_rect) {
                return false;
            }
            let max_s = apps::launcher::max_scroll(width, height);
            if max_s == 0 {
                return false;
            }
            STATE.with(|s| {
                s.apps_scroll = (s.apps_scroll - delta_y).clamp(0, max_s);
            });
            true
        }
        Screen::Settings => {
            let list_rect = apps::settings::list_rect(width, height);
            if !in_rect(start_x, start_y, list_rect) {
                return false;
            }
            let rh = apps::settings::row_height(height);
            let metrics = components::scroll_list_metrics(list_rect.3, apps::settings::ITEM_COUNT, rh, 6);
            if metrics.max_scroll == 0 {
                return false;
            }
            STATE.with(|s| {
                s.settings_scroll = (s.settings_scroll - delta_y).clamp(0, metrics.max_scroll);
            });
            true
        }
        _ => false,
    }
}

pub(self) fn stop_counter_app() {
    if let Some(task) = executor::EXECUTOR
        .task_info()
        .into_iter()
        .filter(|task| task.name == "app-counter" && task.state != "finished")
        .max_by_key(|task| task.id)
    {
        executor::EXECUTOR.kill(task.id);
        show_toast("Stopped counter task");
    } else {
        show_toast("No counter running");
    }
}

fn try_drag_slider(start_x: i32, start_y: i32, cur_x: i32, width: i32, height: i32) -> (bool, bool) {
    if STATE.with(|s| s.control_shade) {
        let layout = screens::shade_geometry(width, height);
        if components::slider_hit(start_x, start_y, layout.vol_slider) {
            let mut changed = false;
            #[cfg(feature = "drv-audio-es8311")]
            {
                let val = components::slider_value(cur_x, layout.vol_slider, 0, 100) as u8;
                if crate::drivers::audio::info().map(|i| i.volume) != Some(val) {
                    let _ = crate::drivers::audio::set_volume(val);
                    changed = true;
                }
            }
            return (true, changed);
        }
        if components::slider_hit(start_x, start_y, layout.bright_slider) {
            let val = components::slider_value(cur_x, layout.bright_slider, 10, 100) as u8;
            let changed = brightness() != val;
            if changed {
                set_brightness(val);
            }
            return (true, changed);
        }
        return (false, false);
    }

    if STATE.with(|s| s.screen == Screen::Control) {
        let layout = apps::control::geometry(width, height);
        if components::slider_hit(start_x, start_y, layout.vol_slider) {
            let mut changed = false;
            #[cfg(feature = "drv-audio-es8311")]
            {
                let val = components::slider_value(cur_x, layout.vol_slider, 0, 100) as u8;
                if crate::drivers::audio::info().map(|i| i.volume) != Some(val) {
                    let _ = crate::drivers::audio::set_volume(val);
                    changed = true;
                }
            }
            return (true, changed);
        }
        if components::slider_hit(start_x, start_y, layout.bright_slider) {
            let val = components::slider_value(cur_x, layout.bright_slider, 10, 100) as u8;
            let changed = brightness() != val;
            if changed {
                set_brightness(val);
            }
            return (true, changed);
        }
    }
    (false, false)
}

fn control_shade_touch(x: i32, y: i32, width: i32, height: i32) {
    let layout = screens::shade_geometry(width, height);
    if !in_rect(x, y, layout.panel) || in_rect(x, y, layout.close) {
        STATE.with(|s| s.control_shade = false);
        return;
    }

    if components::slider_hit(x, y, layout.vol_slider) {
        #[cfg(feature = "drv-audio-es8311")]
        {
            let val = components::slider_value(x, layout.vol_slider, 0, 100) as u8;
            let _ = crate::drivers::audio::set_volume(val);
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
        show_toast(if on { "Wi-Fi ON" } else { "Wi-Fi OFF" });
    } else if in_rect(x, y, layout.ble) {
        let (on, disc) = STATE.with(|s| {
            s.ble_enabled = !s.ble_enabled;
            if !s.ble_enabled {
                s.ble_discoverable = false;
            }
            (s.ble_enabled, s.ble_discoverable)
        });
        #[cfg(feature = "drv-ble-s3")]
        crate::drivers::ble_s3::set_enabled(on);
        crate::kernel::config::set_ble(on, disc);
        show_toast(if on { "Bluetooth ON" } else { "Bluetooth OFF" });
    } else if in_rect(x, y, layout.beep) {
        #[cfg(feature = "drv-audio-es8311")]
        if crate::drivers::audio::play_tone(880, 220).is_ok() {
            show_toast("Played 880 Hz beep");
        } else {
            show_toast("Audio not ready");
        }
    } else if in_rect(x, y, layout.settings) {
        STATE.with(|s| {
            s.control_shade = false;
            s.screen = Screen::Control;
        });
    }
}

