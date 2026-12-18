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

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub weekday: u8, // 0=Sun, 1=Mon, ..., 6=Sat
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl DateTime {
    pub fn weekday_str(&self) -> &'static str {
        match self.weekday % 7 {
            0 => "Sun",
            1 => "Mon",
            2 => "Tue",
            3 => "Wed",
            4 => "Thu",
            5 => "Fri",
            _ => "Sat",
        }
    }
}

/// Convert civil `(year, month 1..=12, day 1..=31)` to days since 1970-01-01 (Howard Hinnant algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Convert days since 1970-01-01 back to `(year, month 1..=12, day 1..=31, weekday 0=Sun..6=Sat)`.
fn civil_from_days(z: i64) -> (u16, u8, u8, u8) {
    let wday = (z + 4).rem_euclid(7) as u8;
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as u16, m as u8, d as u8, wday)
}

static UTC_EPOCH_BASE: AtomicU64 = AtomicU64::new(0);
static UTC_SYNC_UP_SECS: AtomicU64 = AtomicU64::new(0);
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

/// Return the number of days in `month` (1..=12) for civil `year`.
pub fn days_in_month(year: u16, month: u8) -> u8 {
    match month.clamp(1, 12) {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let y = year as i64;
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 31,
    }
}

/// Set the full real-time UTC date & time from an Internet server.
pub fn set_utc_datetime(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) {
    let m = month.clamp(1, 12);
    let d = day.clamp(1, days_in_month(year, m));
    let days = days_from_civil(year as i64, m as i64, d as i64);
    let secs_in_day =
        (hour as i64 % 24) * 3600 + (minute as i64 % 60) * 60 + (second as i64 % 60);
    let epoch = (days * 86_400 + secs_in_day).max(0) as u64;
    UTC_EPOCH_BASE.store(epoch, Ordering::Relaxed);
    UTC_SYNC_UP_SECS.store(millis() / 1000, Ordering::Relaxed);
    WALL_SYNCED.store(true, Ordering::Release);
}

/// Set the real-time UTC clock time (`HH:MM:SS` GMT), preserving current calendar date.
#[cfg_attr(
    not(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3")),
    allow(dead_code)
)]
pub fn set_utc_hms(hour: u8, minute: u8, second: u8) {
    let (y, m, d) = if let Some(dt) = utc_datetime() {
        (dt.year, dt.month, dt.day)
    } else {
        (2026, 1, 1)
    };
    set_utc_datetime(y, m, d, hour, minute, second);
}

/// Adjust local calendar date by `delta_days` (e.g. -1 or +1) while preserving time of day.
pub fn shift_days(delta_days: i64) {
    if !WALL_SYNCED.load(Ordering::Acquire) {
        set_utc_datetime(2026, 12, 10, 5, 0, 0);
    }
    let cur = UTC_EPOCH_BASE.load(Ordering::Relaxed) as i64;
    let next = (cur + delta_days * 86_400).max(0) as u64;
    UTC_EPOCH_BASE.store(next, Ordering::Relaxed);
}

/// Set the real-time local wall date & time (`YYYY-MM-DD HH:MM:SS` in current timezone).
pub fn set_local_datetime(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) {
    let m = month.clamp(1, 12);
    let d = day.clamp(1, days_in_month(year, m));
    let local_days = days_from_civil(year as i64, m as i64, d as i64);
    let local_epoch = local_days * 86_400
        + (hour as i64 % 24) * 3600
        + (minute as i64 % 60) * 60
        + (second as i64 % 60);
    let tz_s = (tz_offset_hours() as i64) * 3600;
    let utc_epoch = (local_epoch - tz_s).max(0) as u64;
    UTC_EPOCH_BASE.store(utc_epoch, Ordering::Relaxed);
    UTC_SYNC_UP_SECS.store(millis() / 1000, Ordering::Relaxed);
    WALL_SYNCED.store(true, Ordering::Release);
}

/// Set the real-time local wall date (`year-month-day`), keeping local time of day.
pub fn set_wall_date(year: u16, month: u8, day: u8) {
    let (h, min, s) = wall_hms().unwrap_or((12, 0, 0));
    set_local_datetime(year, month, day, h, min, s);
}

/// Set the real-time local wall clock to `hour:minute:second` (24-hour), keeping local date.
pub fn set_wall_hms(hour: u8, minute: u8, second: u8) {
    let (y, m, d) = if let Some(dt) = wall_datetime() {
        (dt.year, dt.month, dt.day)
    } else {
        (2026, 12, 10)
    };
    set_local_datetime(y, m, d, hour, minute, second);
}

/// Clear the synced wall clock (falls back to uptime).
pub fn clear_wall_time() {
    WALL_SYNCED.store(false, Ordering::Release);
}

fn utc_epoch_secs() -> Option<u64> {
    if !WALL_SYNCED.load(Ordering::Acquire) {
        return None;
    }
    let up_now = millis() / 1000;
    let up_sync = UTC_SYNC_UP_SECS.load(Ordering::Relaxed);
    let elapsed = up_now.saturating_sub(up_sync);
    Some(UTC_EPOCH_BASE.load(Ordering::Relaxed).saturating_add(elapsed))
}

pub fn utc_datetime() -> Option<DateTime> {
    let epoch = utc_epoch_secs()? as i64;
    let days = epoch.div_euclid(86_400);
    let rem = epoch.rem_euclid(86_400) as u64;
    let (year, month, day, weekday) = civil_from_days(days);
    Some(DateTime {
        year,
        month,
        day,
        weekday,
        hour: (rem / 3600) as u8,
        minute: ((rem / 60) % 60) as u8,
        second: (rem % 60) as u8,
    })
}

/// Current local real-time `DateTime` adjusted for timezone (handles date rollover cleanly).
pub fn wall_datetime() -> Option<DateTime> {
    let utc = utc_epoch_secs()? as i64;
    let tz_s = (tz_offset_hours() as i64) * 3600;
    let local = (utc + tz_s).max(0);
    let days = local.div_euclid(86_400);
    let rem = local.rem_euclid(86_400) as u64;
    let (year, month, day, weekday) = civil_from_days(days);
    Some(DateTime {
        year,
        month,
        day,
        weekday,
        hour: (rem / 3600) as u8,
        minute: ((rem / 60) % 60) as u8,
        second: (rem % 60) as u8,
    })
}

/// Current local real-time `(hour, minute, second)` (0..23) adjusted for timezone if synced.
pub fn wall_hms() -> Option<(u8, u8, u8)> {
    let dt = wall_datetime()?;
    Some((dt.hour, dt.minute, dt.second))
}

/// Format calendar date as `Thu, 10/12/2026`.
pub fn format_date<W: core::fmt::Write + ?Sized>(out: &mut W, dt: &DateTime) {
    let _ = write!(
        out,
        "{}, {:02}/{:02}/{:04}",
        dt.weekday_str(),
        dt.day,
        dt.month,
        dt.year
    );
}

/// Format `(hour, minute, opt_second)` into 12h AM/PM or 24h mode.
pub fn format_clock<W: core::fmt::Write + ?Sized>(out: &mut W, hour: u8, minute: u8, sec: Option<u8>) {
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
