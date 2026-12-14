//! Modular OS capability providers for dynamically installed `.eapp` packages.
//!
//! [`super::apps::app_host`] stays a 100% generic UI container; each hardware
//! or system domain owns its own isolated provider implementing [`AppProvider`]
//! and registers itself in [`PROVIDERS`].

pub mod audio;
pub mod camera;
pub mod display;
pub mod fs;
pub mod locale;
pub mod net;
pub mod power;
pub mod sys;

use super::canvas::{Canvas, FmtBuf};

/// Interface implemented by each independent OS capability handler.
pub trait AppProvider: Sync {
    /// Action & view namespace prefix (e.g. `"cam"`, `"beep"`, `"display"`, `"locale"`, `"power"`).
    fn namespace(&self) -> &'static str;

    /// Resolve a `{tag}` template token into `out`. Returns `true` if handled.
    fn resolve_var(&self, _tag: &str, _out: &mut FmtBuf<96>) -> bool {
        false
    }

    /// Render a custom embedded view `V|<namespace>` inside `rect`. Returns `true` if handled.
    fn draw_view(&self, _canvas: &mut Canvas, _rect: (i32, i32, i32, i32), _now_ms: u64) -> bool {
        false
    }

    /// Handle a `<namespace>:<cmd>` action. Returns an optional toast message.
    fn handle_action(&self, _cmd: &str) -> Option<&'static str> {
        None
    }
}

/// Declarative registry of all OS capability providers (no central `match`).
static PROVIDERS: &[&dyn AppProvider] = &[
    &camera::CameraProvider,
    &audio::AudioProvider,
    &display::DisplayProvider,
    &fs::FsProvider,
    &locale::LocaleProvider,
    &net::NetProvider,
    &power::PowerProvider,
    &sys::SysProvider,
];

/// Resolve a `{tag}` token by querying registered providers.
pub fn resolve_var(tag: &str, out: &mut FmtBuf<96>) -> bool {
    for p in PROVIDERS {
        if p.resolve_var(tag, out) {
            return true;
        }
    }
    false
}

/// Render a custom `V|<kind>` widget via its owning provider.
pub fn draw_view(kind: &str, canvas: &mut Canvas, rect: (i32, i32, i32, i32), now_ms: u64) -> bool {
    for p in PROVIDERS {
        if p.namespace() == kind {
            return p.draw_view(canvas, rect, now_ms);
        }
    }
    false
}

/// Dispatch a `<namespace>:<cmd>` action to the matching provider.
/// Returns `Some(toast_opt)` if a provider matched the namespace, or `None` otherwise.
pub fn dispatch_action(action: &str) -> Option<Option<&'static str>> {
    let (ns, cmd) = action.split_once(':')?;
    for p in PROVIDERS {
        if p.namespace() == ns {
            return Some(p.handle_action(cmd));
        }
    }
    None
}
