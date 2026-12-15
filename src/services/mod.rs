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
pub mod net;
pub mod notify;
pub mod pkg;
pub mod power;
pub mod sys;

use core::fmt::Write;

use crate::kernel::service::{self, ServiceState};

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
