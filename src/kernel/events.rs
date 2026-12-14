//! Lightweight kernel event bus (`uevent` / D-Bus-lite for `no_std`).
//!
//! Subsystems emit timestamped [`KernelEvent`] records into a fixed ring buffer
//! so observers (GUI apps, shell `/proc/events`, telemetry) can react without
//! tight coupling to individual drivers.

use super::sync::Mutex;
use super::time;

pub const EVENT_HISTORY: usize = 32;

/// System-wide events emitted by kernel subsystems and drivers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KernelEvent {
    ServiceState {
        name: &'static str,
        state: &'static str,
    },
    ConfigSaved,
    #[allow(dead_code)]
    WifiConnected,
    #[allow(dead_code)]
    WifiDisconnected,
    #[allow(dead_code)]
    TimeSynced,
}

#[derive(Clone, Copy, Debug)]
pub struct EventRecord {
    pub uptime_ms: u64,
    pub event: KernelEvent,
}

struct EventBus {
    ring: [Option<EventRecord>; EVENT_HISTORY],
    head: usize,
    total: u32,
}

impl EventBus {
    const fn new() -> Self {
        Self {
            ring: [None; EVENT_HISTORY],
            head: 0,
            total: 0,
        }
    }

    fn publish(&mut self, event: KernelEvent) {
        self.ring[self.head] = Some(EventRecord {
            uptime_ms: time::millis(),
            event,
        });
        self.head = (self.head + 1) % EVENT_HISTORY;
        self.total = self.total.wrapping_add(1);
    }
}

static BUS: Mutex<EventBus> = Mutex::new(EventBus::new());

/// Publish a kernel event to the global event bus.
pub fn publish(event: KernelEvent) {
    BUS.with(|b| b.publish(event));
}

/// Snapshot the recent event ring and total event count.
pub fn snapshot() -> ([Option<EventRecord>; EVENT_HISTORY], usize, u32) {
    BUS.with(|b| (b.ring, b.head, b.total))
}
