//! Unified OS Services layer (`NativeModules` + Shell Service Bus + `kernel::service`).
//!
//! Every system capability (`net`, `ble`, `cam`, `beep`, `display`, `fs`,
//! `locale`, `pkg`, `power`, `sys`) is an isolated [`OsService`] that:
//! 1. Registers its live status in [`crate::kernel::service`] at boot (`init()`),
//! 2. Exposes `{var}` state queries and `<service>:<cmd>` IPC calls to both
//!    React Native `NativeModules` and the serial shell (`svc call <name> <cmd>`).

pub mod audio;
pub mod ble;
pub mod camera;
pub mod display;
pub mod fs;
pub mod gpio;
pub mod i2c;
pub mod led;
pub mod locale;
pub mod map;
pub mod net;
pub mod notify;
pub mod pkg;
pub mod power;
pub mod sys;

use core::fmt::Write;

use crate::kernel::app_vm;
use crate::kernel::service::{self, ServiceState};

/// Stack-backed `core::fmt::Write` buffer for `no_std` service formatting without heap allocation.
pub struct StackBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    /// Create an empty fixed-capacity stack buffer.
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    /// Return the valid UTF-8 prefix written so far.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

/// Return the longest valid UTF-8 prefix of `raw` (safe when bounded reads slice mid-codepoint).
pub(crate) fn utf8_prefix(raw: &[u8]) -> &str {
    match core::str::from_utf8(raw) {
        Ok(s) => s,
        Err(e) => core::str::from_utf8(&raw[..e.valid_up_to()]).unwrap_or(""),
    }
}

/// Copy as much of `s` as fits in `dst` without splitting a UTF-8 code point.
pub(crate) fn copy_utf8_prefix(s: &str, dst: &mut [u8]) -> usize {
    let mut end = s.len().min(dst.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    dst[..end].copy_from_slice(&s.as_bytes()[..end]);
    end
}

impl<const N: usize> Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.len += copy_utf8_prefix(s, &mut self.buf[self.len..]);
        Ok(())
    }
}

/// Resolve an `app_vm` state key or literal argument string (trimmed) into `buf`.
pub fn resolve_arg<'a>(
    arg: &'a str,
    buf: &'a mut [u8; app_vm::MAX_STR_LEN],
) -> &'a str {
    let key_or_lit = arg.trim();
    match app_vm::read_str(key_or_lit, buf) {
        Some(n) => utf8_prefix(&buf[..n]).trim(),
        None => key_or_lit,
    }
}

/// Resolve an argument into `out`: expands `{var}` service templates when present,
/// otherwise resolves an `app_vm` state key or literal string.
pub fn resolve_or_expand(arg: &str, out: &mut dyn Write) {
    if arg.contains('{') {
        expand_vars(arg, out);
    } else {
        let mut buf = [0u8; app_vm::MAX_STR_LEN];
        let _ = out.write_str(resolve_arg(arg, &mut buf));
    }
}

/// Resolve a state key / literal argument directly, or expand `{var}` templates into `tpl_buf`.
/// Avoids truncating long literal strings (such as URLs) to `app_vm::MAX_STR_LEN`.
pub(crate) fn resolve_or_expand_arg<'a>(
    arg: &'a str,
    state_buf: &'a mut [u8; app_vm::MAX_STR_LEN],
    tpl_buf: &'a mut StackBuf<160>,
) -> &'a str {
    let trimmed = arg.trim();
    if trimmed.contains('{') {
        expand_vars(trimmed, tpl_buf);
        tpl_buf.as_str().trim()
    } else {
        resolve_arg(trimmed, state_buf)
    }
}

/// Schedule a GUI redraw on display-equipped boards after a service state mutation.
#[inline]
pub(crate) fn mark_ui_dirty() {
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

/// Convert a service `Result<(), &str>` to an optional UI toast while invalidating the GUI on success.
pub(crate) fn dirty_result(
    res: Result<(), &'static str>,
    ok_msg: &'static str,
) -> Option<&'static str> {
    match res {
        Ok(()) => {
            mark_ui_dirty();
            Some(ok_msg)
        }
        Err(e) => Some(e),
    }
}

/// Uniform interface implemented by every OS capability service.
pub trait OsService: Sync {
    /// Unique service identifier & `NativeModules` namespace (e.g. `"net"`, `"ble"`, `"pkg"`).
    fn name(&self) -> &'static str;

    /// Subsystem category shown in `services` / Tasks (e.g. `"wireless"`, `"media"`, `"system"`).
    fn kind(&self) -> &'static str;

    /// Short human-readable summary shown in `services`.
    fn detail(&self) -> &'static str;

    /// Whether this service's backing hardware/subsystem is currently available.
    fn is_available(&self) -> bool {
        true
    }

    /// Resolve a `{tag}` template token into `out`. Returns `true` if handled.
    fn resolve_var(&self, _tag: &str, _out: &mut dyn Write) -> bool {
        false
    }

    /// Handle a `<name>:<cmd>` IPC call. Returns an optional user-facing status/toast string.
    fn call(&self, _cmd: &str) -> Option<&'static str> {
        None
    }
}

/// Declarative registry of all OS Services (single source of truth for RN & Shell).
pub static SERVICES: &[&dyn OsService] = &[
    &camera::CameraService,
    &audio::AudioService,
    &ble::BleService,
    &display::DisplayService,
    &fs::FsService,
    &gpio::GpioService,
    &i2c::I2cService,
    &led::LedService,
    &locale::LocaleService,
    &map::MapService,
    &net::NetService,
    &notify::NotifyService,
    &pkg::PkgService,
    &power::PowerService,
    &sys::SysService,
];

/// Register all OS Services in [`crate::kernel::service`] at boot.
pub fn init() {
    for svc in SERVICES {
        let state = if svc.is_available() {
            ServiceState::Running
        } else {
            ServiceState::Stopped
        };
        service::register(svc.name(), svc.kind(), state, svc.detail());
    }
}

/// Resolve a `{tag}` token by querying registered OS Services.
pub fn resolve_var(tag: &str, out: &mut dyn Write) -> bool {
    for svc in SERVICES {
        if svc.resolve_var(tag, out) {
            return true;
        }
    }
    false
}

/// Expand `{tag}` placeholders in `raw` using registered OS Services.
pub fn expand_vars(raw: &str, out: &mut dyn Write) {
    let mut rest = raw;
    while let Some(open) = rest.find('{') {
        let _ = out.write_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            let _ = out.write_str(&rest[open..]);
            return;
        };
        let tag = after[..close].trim();
        if !resolve_var(tag, out) {
            let _ = out.write_str(&rest[open..open + 1 + close + 1]);
        }
        rest = &after[close + 1..];
    }
    let _ = out.write_str(rest);
}

/// Dispatch a `<service>:<cmd>` call to the owning OS Service.
/// Returns `Some(status_opt)` if a service matched the namespace, or `None` otherwise.
pub fn dispatch(action: &str) -> Option<Option<&'static str>> {
    let (ns, cmd) = action.split_once(':')?;
    for svc in SERVICES {
        if svc.name() == ns {
            return Some(svc.call(cmd));
        }
    }
    None
}

/// Render a custom native surface `V|<kind>` (e.g. live camera viewfinder) inside `rect`.
#[cfg(feature = "has-display")]
pub fn draw_view(
    kind: &str,
    canvas: &mut crate::gui::canvas::Canvas,
    rect: (i32, i32, i32, i32),
    now_ms: u64,
) -> bool {
    match kind {
        "cam" => camera::draw_view(canvas, rect, now_ms),
        "photo" => camera::draw_photo_view(canvas, rect),
        "map" => map::draw_view(canvas, rect, now_ms),
        _ => false,
    }
}

/// Dispatch a tap inside a native surface (`<NativeView provider="..." />`).
#[cfg(feature = "has-display")]
pub fn touch_view(kind: &str, rect: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    match kind {
        "map" => map::touch_view(rect, x, y),
        _ => false,
    }
}

/// Dispatch a 1:1 finger drag inside a native surface (`<NativeView provider="..." />`).
#[cfg(feature = "has-display")]
pub fn drag_view(kind: &str, rect: (i32, i32, i32, i32), step_dx: i32, step_dy: i32) -> bool {
    match kind {
        "map" => map::drag_view(rect, step_dx, step_dy),
        _ => false,
    }
}

/// Read the live hardware/OS value for a slider bound to `on_change` (e.g. `"display:bright"`, `"beep:vol"`).
pub fn live_slider_value(on_change: &str) -> Option<i32> {
    match on_change {
        "display:bright" => {
            #[cfg(feature = "has-display")]
            {
                Some(crate::gui::brightness() as i32)
            }
            #[cfg(not(feature = "has-display"))]
            {
                None
            }
        }
        "beep:vol" => {
            #[cfg(feature = "drv-audio-es8311")]
            {
                crate::drivers::audio::info().map(|i| i.volume as i32)
            }
            #[cfg(not(feature = "drv-audio-es8311"))]
            {
                None
            }
        }
        _ => None,
    }
}
