//! Locale, language, calendar date & clock OS service (`locale:*`, `{lang}`, `{clock}`, `{date}`, `{datetime}`, `{iso_date}`, `{weekday}`, `{tz}`, `{24h}`).

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::kernel::{config, time};

use super::OsService;

static LAST_ALARM_CHECK_SEC: AtomicU32 = AtomicU32::new(u32::MAX);
static LAST_ALARM_FIRED_MIN: AtomicU32 = AtomicU32::new(u32::MAX);
static ALARM_RINGING: AtomicBool = AtomicBool::new(false);
static ALARM_SNOOZE_MIN: AtomicU32 = AtomicU32::new(u32::MAX);
static ALARM_RING_STARTED_SEC: AtomicU32 = AtomicU32::new(0);
static ALARM_LAST_CHIME_SEC: AtomicU32 = AtomicU32::new(u32::MAX);

const ALARM_AUTO_STOP_SECS: u32 = 60;

/// Returns `true` while the full-screen Alarm ringing overlay is active.
pub fn is_alarm_ringing() -> bool {
    ALARM_RINGING.load(Ordering::Relaxed)
}

/// Returns `true` if a daily alarm is armed or a snooze timer is pending.
pub fn is_alarm_armed() -> bool {
    config::current().alarm_enabled != 0 || ALARM_SNOOZE_MIN.load(Ordering::Relaxed) != u32::MAX
}

/// Trigger the active alarm ringing state immediately (wakes screen, speaks via speaker, pushes notification).
pub fn trigger_alarm_now() {
    let sec = time::seconds() as u32;
    ALARM_RINGING.store(true, Ordering::Relaxed);
    ALARM_RING_STARTED_SEC.store(sec, Ordering::Relaxed);
    ALARM_LAST_CHIME_SEC.store(sec, Ordering::Relaxed);
    let cfg = config::current();
    let mut msg = super::StackBuf::<64>::new();
    let _ = write!(msg, "{:02}:{:02} - ", cfg.alarm_hour % 24, cfg.alarm_min % 60);
    let mut custom = [0u8; 40];
    let custom_txt = crate::kernel::storage::read("alarm.txt", &mut custom)
        .ok()
        .and_then(|n| core::str::from_utf8(&custom[..n]).ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let _ = msg.write_str(custom_txt.unwrap_or("Chao buoi sang! Thuc day thoi!"));
    super::notify::push("Alarm", msg.as_str());
    #[cfg(feature = "has-display")]
    {
        crate::gui::note_activity();
        crate::gui::mark_dirty();
    }
    super::audio::speak_alarm_voice();
}

/// Stop ringing and clear any pending snooze.
pub fn alarm_dismiss() {
    ALARM_RINGING.store(false, Ordering::Relaxed);
    ALARM_SNOOZE_MIN.store(u32::MAX, Ordering::Relaxed);
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

/// Silence the ringing alarm and schedule a snooze `mins` minutes from now.
pub fn alarm_snooze(mins: u8) {
    ALARM_RINGING.store(false, Ordering::Relaxed);
    let m_add = (mins.max(1) as u32) % 1440;
    let cur_min = if let Some((h, m, _)) = time::wall_hms() {
        (h as u32) * 60 + (m as u32)
    } else {
        ((time::seconds() as u32) / 60) % 1440
    };
    let target = (cur_min + m_add) % 1440;
    ALARM_SNOOZE_MIN.store(target, Ordering::Relaxed);
    super::notify::push("Alarm", "Snoozed for 5 minutes");
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

/// Set daily alarm hour/minute and armed state (persisted to Flash NVS).
pub fn alarm_set(hour: u8, min: u8, enabled: bool) {
    config::set_alarm(enabled, hour % 24, min % 60);
    LAST_ALARM_FIRED_MIN.store(u32::MAX, Ordering::Relaxed);
    ALARM_SNOOZE_MIN.store(u32::MAX, Ordering::Relaxed);
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

/// Poll OS-wide persisted daily alarm & snooze once per second (1 atomic load fast-path on idle ticks).
/// Returns `true` when the alarm triggers or needs a ringing redraw.
pub fn poll_alarm() -> bool {
    let sec = time::seconds() as u32;
    if LAST_ALARM_CHECK_SEC.load(Ordering::Relaxed) == sec {
        return false;
    }
    LAST_ALARM_CHECK_SEC.store(sec, Ordering::Relaxed);

    // Repeating chime while alarm is actively ringing (auto-stops after 60s)
    if ALARM_RINGING.load(Ordering::Relaxed) {
        let started = ALARM_RING_STARTED_SEC.load(Ordering::Relaxed);
        if sec.saturating_sub(started) >= ALARM_AUTO_STOP_SECS {
            ALARM_RINGING.store(false, Ordering::Relaxed);
            return true;
        }
        let last_chime = ALARM_LAST_CHIME_SEC.load(Ordering::Relaxed);
        if sec.saturating_sub(last_chime) >= 6 {
            ALARM_LAST_CHIME_SEC.store(sec, Ordering::Relaxed);
            super::audio::speak_alarm_voice();
        }
        return true;
    }

    let cur_min = if let Some((h, m, _)) = time::wall_hms() {
        (h as u32) * 60 + (m as u32)
    } else {
        // Allow snooze to work even when wall clock is unsynced
        let snz = ALARM_SNOOZE_MIN.load(Ordering::Relaxed);
        if snz != u32::MAX {
            let up_min = (sec / 60) % 1440;
            if up_min == snz {
                ALARM_SNOOZE_MIN.store(u32::MAX, Ordering::Relaxed);
                trigger_alarm_now();
                return true;
            }
        }
        return false;
    };

    // 1. Check pending snooze first
    let snz = ALARM_SNOOZE_MIN.load(Ordering::Relaxed);
    if snz != u32::MAX && cur_min == snz {
        ALARM_SNOOZE_MIN.store(u32::MAX, Ordering::Relaxed);
        trigger_alarm_now();
        return true;
    }

    // 2. Check daily persisted alarm
    let cfg = config::current();
    if cfg.alarm_enabled == 0 {
        return false;
    }
    let alarm_min = (cfg.alarm_hour as u32) * 60 + (cfg.alarm_min as u32);
    if cur_min == alarm_min {
        if LAST_ALARM_FIRED_MIN.swap(cur_min, Ordering::Relaxed) != cur_min {
            trigger_alarm_now();
            return true;
        }
    } else if LAST_ALARM_FIRED_MIN.load(Ordering::Relaxed) == cur_min {
        LAST_ALARM_FIRED_MIN.store(u32::MAX, Ordering::Relaxed);
    }
    false
}

fn mark_ui_dirty() {
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

pub struct LocaleService;

impl OsService for LocaleService {
    fn name(&self) -> &'static str {
        "locale"
    }

    fn kind(&self) -> &'static str {
        "system"
    }

    fn detail(&self) -> &'static str {
        "Language, timezone, date & clock"
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "lang" => {
                #[cfg(feature = "has-display")]
                let code = match crate::gui::i18n::lang() {
                    crate::gui::i18n::Language::En => "English (EN)",
                    crate::gui::i18n::Language::Vi => "Tieng Viet (VI)",
                    crate::gui::i18n::Language::Zh => "Zhongwen (ZH)",
                };
                #[cfg(not(feature = "has-display"))]
                let code = "English (EN)";
                let _ = out.write_str(code);
                true
            }
            "clock" => {
                if let Some((h, m, s)) = time::wall_hms() {
                    time::format_clock(out, h, m, Some(s));
                } else {
                    let s = time::seconds();
                    let _ = write!(out, "{:02}:{:02}:{:02}", (s / 3600) % 24, (s / 60) % 60, s % 60);
                }
                true
            }
            "date" => {
                if let Some(dt) = time::wall_datetime() {
                    time::format_date(out, &dt);
                } else {
                    let _ = out.write_str("Not synced");
                }
                true
            }
            "iso_date" => {
                if let Some(dt) = time::wall_datetime() {
                    let _ = write!(out, "{:04}-{:02}-{:02}", dt.year, dt.month, dt.day);
                } else {
                    let _ = out.write_str("----/--/--");
                }
                true
            }
            "datetime" => {
                if let Some(dt) = time::wall_datetime() {
                    let _ = write!(out, "{:02}/{:02}/{:04} ", dt.day, dt.month, dt.year);
                    time::format_clock(out, dt.hour, dt.minute, Some(dt.second));
                } else {
                    let s = time::seconds();
                    let _ = write!(out, "Uptime {:02}:{:02}:{:02}", (s / 3600) % 24, (s / 60) % 60, s % 60);
                }
                true
            }
            "weekday" => {
                if let Some(dt) = time::wall_datetime() {
                    let _ = out.write_str(dt.weekday_str());
                } else {
                    let _ = out.write_str("---");
                }
                true
            }
            "year" => {
                let v = time::wall_datetime().map(|d| d.year).unwrap_or(2026);
                let _ = write!(out, "{:04}", v);
                true
            }
            "month" => {
                let v = time::wall_datetime().map(|d| d.month).unwrap_or(1);
                let _ = write!(out, "{:02}", v);
                true
            }
            "day" => {
                let v = time::wall_datetime().map(|d| d.day).unwrap_or(1);
                let _ = write!(out, "{:02}", v);
                true
            }
            "hour" => {
                let v = time::wall_datetime()
                    .map(|d| d.hour)
                    .unwrap_or(((time::seconds() / 3600) % 24) as u8);
                let _ = write!(out, "{:02}", v);
                true
            }
            "minute" => {
                let v = time::wall_datetime()
                    .map(|d| d.minute)
                    .unwrap_or(((time::seconds() / 60) % 60) as u8);
                let _ = write!(out, "{:02}", v);
                true
            }
            "second" => {
                let v = time::wall_datetime()
                    .map(|d| d.second)
                    .unwrap_or((time::seconds() % 60) as u8);
                let _ = write!(out, "{:02}", v);
                true
            }
            "time_synced" => {
                let _ = out.write_str(if time::is_wall_synced() { "Synced" } else { "Unsynced" });
                true
            }
            "tz" => {
                let _ = write!(out, "UTC{:+}", time::tz_offset_hours());
                true
            }
            "24h" | "h24" => {
                let _ = out.write_str(if time::use_24h() { "24H" } else { "12H" });
                true
            }
            "alarm_time" => {
                let cfg = config::current();
                time::format_clock(out, cfg.alarm_hour, cfg.alarm_min, None);
                true
            }
            "alarm_state" => {
                let cfg = config::current();
                let st = if is_alarm_ringing() {
                    "Ringing"
                } else if ALARM_SNOOZE_MIN.load(Ordering::Relaxed) != u32::MAX {
                    "Snoozed"
                } else if cfg.alarm_enabled != 0 {
                    "Armed"
                } else {
                    "Off"
                };
                let _ = out.write_str(st);
                true
            }
            "alarm_ringing" => {
                let _ = out.write_str(if is_alarm_ringing() { "1" } else { "0" });
                true
            }
            "alarm_countdown" => {
                if is_alarm_ringing() {
                    let _ = out.write_str("Ringing now!");
                } else {
                    let snz = ALARM_SNOOZE_MIN.load(Ordering::Relaxed);
                    let cfg = config::current();
                    if snz != u32::MAX {
                        let cur_min = time::wall_hms()
                            .map(|(h, m, _)| (h as u32) * 60 + (m as u32))
                            .unwrap_or(((time::seconds() as u32) / 60) % 1440);
                        let diff = (snz + 1440 - cur_min) % 1440;
                        let _ = write!(out, "Snooze in {}m", diff.max(1));
                    } else if cfg.alarm_enabled == 0 {
                        let _ = out.write_str("Alarm off");
                    } else if let Some((h, m, _)) = time::wall_hms() {
                        let cur_min = (h as u32) * 60 + (m as u32);
                        let target = (cfg.alarm_hour as u32) * 60 + (cfg.alarm_min as u32);
                        let diff = (target + 1440 - cur_min) % 1440;
                        let diff = if diff == 0 { 1440 } else { diff };
                        let dh = diff / 60;
                        let dm = diff % 60;
                        if dh > 0 {
                            let _ = write!(out, "in {}h {}m", dh, dm);
                        } else {
                            let _ = write!(out, "in {}m", dm);
                        }
                    } else {
                        let _ = out.write_str("Sync clock for countdown");
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if let Some(rest) = cmd.strip_prefix("set_time:") {
            let mut sp = rest.split(':');
            if let (Some(hs), Some(ms)) = (sp.next(), sp.next()) {
                if let (Ok(h), Ok(m)) = (hs.trim().parse::<u8>(), ms.trim().parse::<u8>()) {
                    let s = match sp.next() {
                        Some(v) => match v.trim().parse::<u8>() {
                            Ok(sec) if sec < 60 => sec,
                            _ => return Some("Invalid time format"),
                        },
                        None => 0,
                    };
                    if h < 24 && m < 60 {
                        time::set_wall_hms(h, m, s);
                        crate::drivers::rtc_pcf85063::sync_from_wall();
                        mark_ui_dirty();
                        return Some("Time updated");
                    }
                }
            }
            return Some("Invalid time format");
        }
        if let Some(rest) = cmd.strip_prefix("set_date:") {
            let mut sp = rest.split(|c| c == ':' || c == '-');
            if let (Some(ys), Some(ms), Some(ds)) = (sp.next(), sp.next(), sp.next()) {
                if let (Ok(y), Ok(m), Ok(d)) = (
                    ys.trim().parse::<u16>(),
                    ms.trim().parse::<u8>(),
                    ds.trim().parse::<u8>(),
                ) {
                    if (2000..=2099).contains(&y)
                        && (1..=12).contains(&m)
                        && (1..=time::days_in_month(y, m)).contains(&d)
                    {
                        time::set_wall_date(y, m, d);
                        crate::drivers::rtc_pcf85063::sync_from_wall();
                        mark_ui_dirty();
                        return Some("Date updated");
                    }
                }
            }
            return Some("Invalid date format");
        }
        if let Some(rest) = cmd.strip_prefix("alarm_set:") {
            if let Some((hs, ms)) = rest.split_once(':') {
                if let (Ok(h), Ok(m)) = (hs.trim().parse::<u8>(), ms.trim().parse::<u8>()) {
                    if h < 24 && m < 60 {
                        alarm_set(h, m, true);
                        return Some("Alarm set & armed");
                    }
                }
            }
            return Some("Invalid alarm time");
        }
        match cmd {
            "en" => {
                #[cfg(feature = "has-display")]
                crate::gui::i18n::set_lang(crate::gui::i18n::Language::En);
                config::set_lang(0);
                mark_ui_dirty();
                Some("Language: English")
            }
            "vi" => {
                #[cfg(feature = "has-display")]
                crate::gui::i18n::set_lang(crate::gui::i18n::Language::Vi);
                config::set_lang(1);
                mark_ui_dirty();
                Some("Language: Tieng Viet")
            }
            "zh" => {
                #[cfg(feature = "has-display")]
                crate::gui::i18n::set_lang(crate::gui::i18n::Language::Zh);
                config::set_lang(2);
                mark_ui_dirty();
                Some("Language: Zhongwen")
            }
            "tz+" => {
                let tz = (time::tz_offset_hours() + 1).clamp(-12, 14);
                time::set_tz_offset_hours(tz);
                config::set_clock_prefs(tz, time::use_24h());
                mark_ui_dirty();
                Some("Timezone +1h")
            }
            "tz-" => {
                let tz = (time::tz_offset_hours() - 1).clamp(-12, 14);
                time::set_tz_offset_hours(tz);
                config::set_clock_prefs(tz, time::use_24h());
                mark_ui_dirty();
                Some("Timezone -1h")
            }
            "24h" => {
                let next = !time::use_24h();
                time::set_use_24h(next);
                config::set_clock_prefs(time::tz_offset_hours(), next);
                mark_ui_dirty();
                Some(if next { "24-hour clock" } else { "12-hour clock" })
            }
            "day+" => {
                time::shift_days(1);
                crate::drivers::rtc_pcf85063::sync_from_wall();
                mark_ui_dirty();
                Some("Date +1 day")
            }
            "day-" => {
                time::shift_days(-1);
                crate::drivers::rtc_pcf85063::sync_from_wall();
                mark_ui_dirty();
                Some("Date -1 day")
            }
            "alarm_toggle" => {
                let cfg = config::current();
                let next = cfg.alarm_enabled == 0;
                alarm_set(cfg.alarm_hour, cfg.alarm_min, next);
                if !next {
                    alarm_dismiss();
                }
                Some(if next { "Alarm armed" } else { "Alarm off" })
            }
            "alarm_snooze" => {
                alarm_snooze(5);
                Some("Snoozed +5m")
            }
            "alarm_dismiss" => {
                alarm_dismiss();
                Some("Alarm dismissed")
            }
            "alarm_test" => {
                trigger_alarm_now();
                None
            }
            "alarm_h+" => {
                let cfg = config::current();
                alarm_set((cfg.alarm_hour + 1) % 24, cfg.alarm_min, cfg.alarm_enabled != 0);
                Some("Alarm +1h")
            }
            "alarm_h-" => {
                let cfg = config::current();
                alarm_set((cfg.alarm_hour + 23) % 24, cfg.alarm_min, cfg.alarm_enabled != 0);
                Some("Alarm -1h")
            }
            "alarm_m+" => {
                let cfg = config::current();
                alarm_set(cfg.alarm_hour, (cfg.alarm_min + 5) % 60, cfg.alarm_enabled != 0);
                Some("Alarm +5m")
            }
            "alarm_m-" => {
                let cfg = config::current();
                alarm_set(cfg.alarm_hour, (cfg.alarm_min + 55) % 60, cfg.alarm_enabled != 0);
                Some("Alarm -5m")
            }
            "alarm_m1+" => {
                let cfg = config::current();
                alarm_set(cfg.alarm_hour, (cfg.alarm_min + 1) % 60, cfg.alarm_enabled != 0);
                Some("Alarm +1m")
            }
            "alarm_m1-" => {
                let cfg = config::current();
                alarm_set(cfg.alarm_hour, (cfg.alarm_min + 59) % 60, cfg.alarm_enabled != 0);
                Some("Alarm -1m")
            }
            "sync" => {
                #[cfg(feature = "drv-eth-p4")]
                if crate::drivers::eth_p4::is_online() {
                    if crate::drivers::eth_p4::request_time_sync() {
                        return Some("Syncing Internet time (ETH)...");
                    }
                }
                #[cfg(feature = "drv-net-c6")]
                {
                    return if crate::drivers::net_c6::request_time_sync() {
                        Some("Syncing Internet time...")
                    } else {
                        Some("Connect Wi-Fi or Ethernet to sync")
                    };
                }
                #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                {
                    return if crate::drivers::net_s3::request_time_sync() {
                        Some("Syncing Internet time...")
                    } else {
                        Some("Connect Wi-Fi to sync time")
                    };
                }
                #[cfg(not(any(feature = "drv-net-c6", feature = "drv-wifi-s3")))]
                {
                    #[cfg(feature = "drv-eth-p4")]
                    return Some("Plug Ethernet cable to sync");
                    #[cfg(not(feature = "drv-eth-p4"))]
                    return Some("No network driver");
                }
            }
            _ => None,
        }
    }
}
