//! Timekeeping and sleeping.
//!
//! A hardware timer fires `TICK_HZ` times per second and calls [`on_tick`] from
//! its interrupt handler. Tasks sleep by registering a `Waker` with a deadline;
//! the tick handler wakes the ones that are due.

use alloc::vec::Vec;
use core::future::Future;
use core::pin::Pin;
use core::sync::atomic::Ordering;
use core::task::{Context, Poll, Waker};
use portable_atomic::{AtomicBool, AtomicU64};

use super::sync::Mutex;

/// Scheduler tick rate, in Hz.
pub const TICK_HZ: u64 = 100;

static TICKS: AtomicU64 = AtomicU64::new(0);
static BOOT_MILLIS: AtomicU64 = AtomicU64::new(0);

/// Pending sleepers as `(deadline_in_ticks, waker)`.
///
/// Heap-allocated so that registering a sleeper costs nothing when nobody
/// sleeps. Shrinking the vector (`swap_remove`) never allocates, which keeps
/// the interrupt path allocation-free.
static SLEEPERS: Mutex<Vec<(u64, Waker)>> = Mutex::new(Vec::new());

pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

pub fn millis() -> u64 {
    ticks() * 1000 / TICK_HZ + BOOT_MILLIS.load(Ordering::Relaxed)
}

pub fn seconds() -> u64 {
    millis() / 1000
}

/// Called from the timer interrupt handler at `TICK_HZ` Hz.
pub fn on_tick() {
    let now = TICKS.fetch_add(1, Ordering::Relaxed) + 1;
    wake_sleepers(now);
}

/// Wake every sleeper whose deadline has been reached.
pub fn wake_sleepers(now: u64) {
    // Collect due wakers without allocating in interrupt context.
    let mut due: [Option<Waker>; 8] = [const { None }; 8];
    let mut count = 0;

    SLEEPERS.with(|sleepers| {
        let mut i = 0;
        while i < sleepers.len() && count < due.len() {
            if sleepers[i].0 <= now {
                due[count] = Some(sleepers.swap_remove(i).1);
                count += 1;
            } else {
                i += 1;
            }
        }
    });

    for waker in due[..count].iter_mut() {
        if let Some(waker) = waker.take() {
            waker.wake();
        }
    }
}

/// Future returned by [`sleep`]: resolves after `ticks` scheduler ticks.
pub struct Sleep {
    deadline: u64,
    registered: bool,
}

/// Sleep for the given number of ticks.
pub fn sleep(ticks_to_sleep: u64) -> Sleep {
    Sleep {
        deadline: ticks().saturating_add(ticks_to_sleep),
        registered: false,
    }
}

/// Sleep for the given number of milliseconds.
pub fn sleep_ms(ms: u64) -> Sleep {
    sleep(ms.saturating_mul(TICK_HZ) / 1000)
}

impl Future for Sleep {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        if ticks() >= this.deadline {
            return Poll::Ready(());
        }

        if !this.registered {
            let deadline = this.deadline;
            let waker = cx.waker().clone();
            let mut full = false;
            SLEEPERS.with(|sleepers| {
                if sleepers.len() < 32 {
                    sleepers.push((deadline, waker));
                } else {
                    full = true;
                }
            });
            // If the registry is full we simply stay "unregistered": the
            // executor will poll us again on the next loop iteration. This is
            // a last-resort fallback; 32 concurrent sleepers is plenty here.
            this.registered = !full;
        }

        Poll::Pending
    }
}

static WALL_OFFSET_SECS: AtomicU64 = AtomicU64::new(0);
static WALL_SYNCED: AtomicBool = AtomicBool::new(false);

/// Override the wall-clock offset (used to keep `millis()` monotonic across
/// deep sleeps once we add power management).
pub fn set_boot_millis(offset: u64) {
    BOOT_MILLIS.store(offset, Ordering::Relaxed);
}

/// Set the real-time wall clock to `hour:minute:second` (24-hour).
pub fn set_wall_hms(hour: u8, minute: u8, second: u8) {
    let target = (hour as u64 % 24) * 3600 + (minute as u64 % 60) * 60 + (second as u64 % 60);
    let up_secs = (millis() / 1000) % 86_400;
    let offset = (target + 86_400 - up_secs) % 86_400;
    WALL_OFFSET_SECS.store(offset, Ordering::Relaxed);
    WALL_SYNCED.store(true, Ordering::Release);
}

/// Clear the synced wall clock (falls back to uptime).
pub fn clear_wall_time() {
    WALL_SYNCED.store(false, Ordering::Release);
}

/// Current real-time `(hour, minute, second)` if synced.
pub fn wall_hms() -> Option<(u8, u8, u8)> {
    if !WALL_SYNCED.load(Ordering::Acquire) {
        return None;
    }
    let secs = ((millis() / 1000) + WALL_OFFSET_SECS.load(Ordering::Relaxed)) % 86_400;
    Some(((secs / 3600) as u8, ((secs / 60) % 60) as u8, (secs % 60) as u8))
}
