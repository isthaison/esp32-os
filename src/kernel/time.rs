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
use portable_atomic::{AtomicBool, AtomicI8, AtomicU64};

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

static UTC_OFFSET_SECS: AtomicU64 = AtomicU64::new(0);
static WALL_SYNCED: AtomicBool = AtomicBool::new(false);
static TZ_OFFSET_HOURS: AtomicI8 = AtomicI8::new(7); // Default UTC+7 (Vietnam)
static USE_24H: AtomicBool = AtomicBool::new(true);

/// Override the wall-clock offset (used to keep `millis()` monotonic across
/// deep sleeps once we add power management).
#[allow(dead_code)]
pub fn set_boot_millis(offset: u64) {
    BOOT_MILLIS.store(offset, Ordering::Relaxed);
}

pub fn tz_offset_hours() -> i8 {
    TZ_OFFSET_HOURS.load(Ordering::Relaxed)
}

pub fn set_tz_offset_hours(hours: i8) {
    TZ_OFFSET_HOURS.store(hours.clamp(-12, 14), Ordering::Relaxed);
}

pub fn use_24h() -> bool {
    USE_24H.load(Ordering::Relaxed)
}

pub fn set_use_24h(v: bool) {
    USE_24H.store(v, Ordering::Relaxed);
}

pub fn is_wall_synced() -> bool {
    WALL_SYNCED.load(Ordering::Acquire)
}

/// Set the real-time UTC clock from an Internet time server (`HH:MM:SS` GMT).
pub fn set_utc_hms(hour: u8, minute: u8, second: u8) {
    let target = (hour as u64 % 24) * 3600 + (minute as u64 % 60) * 60 + (second as u64 % 60);
    let up_secs = (millis() / 1000) % 86_400;
    let offset = (target + 86_400 - up_secs) % 86_400;
    UTC_OFFSET_SECS.store(offset, Ordering::Relaxed);
    WALL_SYNCED.store(true, Ordering::Release);
}

/// Set the real-time local wall clock to `hour:minute:second` (24-hour).
pub fn set_wall_hms(hour: u8, minute: u8, second: u8) {
    let local = (hour as i64 % 24) * 3600 + (minute as i64 % 60) * 60 + (second as i64 % 60);
    let tz_s = (tz_offset_hours() as i64) * 3600;
    let utc = (local - tz_s).rem_euclid(86_400) as u64;
    set_utc_hms((utc / 3600) as u8, ((utc / 60) % 60) as u8, (utc % 60) as u8);
}

/// Clear the synced wall clock (falls back to uptime).
pub fn clear_wall_time() {
    WALL_SYNCED.store(false, Ordering::Release);
}

/// Current local real-time `(hour, minute, second)` (0..23) adjusted for timezone if synced.
pub fn wall_hms() -> Option<(u8, u8, u8)> {
    if !WALL_SYNCED.load(Ordering::Acquire) {
        return None;
    }
    let utc_secs = ((millis() / 1000) + UTC_OFFSET_SECS.load(Ordering::Relaxed)) % 86_400;
    let tz_s = (tz_offset_hours() as i64) * 3600;
    let local = (utc_secs as i64 + tz_s).rem_euclid(86_400) as u64;
    Some(((local / 3600) as u8, ((local / 60) % 60) as u8, (local % 60) as u8))
}

/// Format `(hour, minute, opt_second)` into 12h AM/PM or 24h mode.
pub fn format_clock<W: core::fmt::Write>(out: &mut W, hour: u8, minute: u8, sec: Option<u8>) {
    if use_24h() {
        if let Some(s) = sec {
            let _ = write!(out, "{:02}:{:02}:{:02}", hour, minute, s);
        } else {
            let _ = write!(out, "{:02}:{:02}", hour, minute);
        }
    } else {
        let pm = hour >= 12;
        let h12 = match hour % 12 {
            0 => 12,
            v => v,
        };
        let suf = if pm { "PM" } else { "AM" };
        if let Some(s) = sec {
            let _ = write!(out, "{:02}:{:02}:{:02} {}", h12, minute, s, suf);
        } else {
            let _ = write!(out, "{:02}:{:02} {}", h12, minute, suf);
        }
    }
}
