//! Lightweight kernel service registry (`systemd`-style unit table).
//!
//! Hardware drivers, network stacks, and background daemons register their
//! lifecycle state here so the shell (`services`) and GUI (`Tasks`) can
//! inspect system health uniformly across all supported boards.

use super::sync::Mutex;

pub const MAX_SERVICES: usize = 36;

/// Lifecycle state of a kernel or driver service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ServiceState {
    Stopped,
    Starting,
    Running,
    Failed,
}

impl ServiceState {
    pub const fn as_str(self) -> &'static str {
        match self {
            ServiceState::Stopped => "stopped",
            ServiceState::Starting => "starting",
            ServiceState::Running => "running",
            ServiceState::Failed => "failed",
        }
    }
}

/// Snapshot of one registered service.
#[derive(Clone, Copy, Debug)]
pub struct ServiceInfo {
    pub name: &'static str,
    pub kind: &'static str,
    pub state: ServiceState,
    pub detail: &'static str,
}

struct ServiceTable {
    entries: [Option<ServiceInfo>; MAX_SERVICES],
}

impl ServiceTable {
    const fn new() -> Self {
        Self {
            entries: [None; MAX_SERVICES],
        }
    }

    fn upsert(&mut self, name: &'static str, kind: &'static str, state: ServiceState, detail: &'static str) {
        let mut empty_slot = None;
        for (idx, slot) in self.entries.iter_mut().enumerate() {
            match slot {
                Some(entry) if entry.name == name => {
                    entry.kind = kind;
                    entry.state = state;
                    entry.detail = detail;
                    return;
                }
                None if empty_slot.is_none() => empty_slot = Some(idx),
                _ => {}
            }
        }
        if let Some(idx) = empty_slot {
            self.entries[idx] = Some(ServiceInfo {
                name,
                kind,
                state,
                detail,
            });
        } else {
            crate::kprintln!("svc: table full (max {}), dropping '{}'", MAX_SERVICES, name);
        }
    }
}

static SERVICES: Mutex<ServiceTable> = Mutex::new(ServiceTable::new());

/// Register or update a service in the global kernel registry.
pub fn register(name: &'static str, kind: &'static str, state: ServiceState, detail: &'static str) {
    SERVICES.with(|t| t.upsert(name, kind, state, detail));
    super::events::publish(super::events::KernelEvent::ServiceState {
        name,
        state: state.as_str(),
    });
}

/// Return a snapshot of all registered services.
pub fn list() -> [Option<ServiceInfo>; MAX_SERVICES] {
    SERVICES.with(|t| t.entries)
}

/// Number of registered services.
pub fn count() -> usize {
    SERVICES.with(|t| t.entries.iter().filter(|e| e.is_some()).count())
}
