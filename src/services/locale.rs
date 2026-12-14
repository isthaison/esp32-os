//! Locale, language, calendar date & clock OS service (`locale:*`, `{lang}`, `{clock}`, `{date}`, `{datetime}`, `{iso_date}`, `{weekday}`, `{tz}`, `{24h}`).

use core::fmt::Write;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::kernel::{config, time};

use super::OsService;

static LAST_ALARM_CHECK_SEC: AtomicU32 = AtomicU32::new(u32::MAX);
static LAST_ALARM_FIRED_MIN: AtomicU32 = AtomicU32::new(u32::MAX);

/// Poll OS-wide persisted daily alarm once per second (1 atomic load fast-path on idle ticks).
/// Returns `true` when the alarm triggers so the GUI shows an alert toast and repaints.
pub fn poll_alarm() -> bool {
    let sec = time::seconds() as u32;
    if LAST_ALARM_CHECK_SEC.load(Ordering::Relaxed) == sec {
        return false;
    }
    LAST_ALARM_CHECK_SEC.store(sec, Ordering::Relaxed);
    let cfg = config::current();
    if cfg.alarm_enabled == 0 {
        return false;
    }
    let Some((h, m, _)) = time::wall_hms() else {
        return false;
    };
    let cur_min = (h as u32) * 60 + (m as u32);
    if h == cfg.alarm_hour && m == cfg.alarm_min {
        if LAST_ALARM_FIRED_MIN.swap(cur_min, Ordering::Relaxed) != cur_min {
            let _ = super::dispatch("beep:880:250");
            super::notify::push("Alarm", "Daily alarm time is up!");
            return true;
        }
    } else if LAST_ALARM_FIRED_MIN.load(Ordering::Relaxed) == cur_min {
        LAST_ALARM_FIRED_MIN.store(u32::MAX, Ordering::Relaxed);
    }
    false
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
                    let mut tmp = alloc::string::String::new();
                    time::format_clock(&mut tmp, h, m, Some(s));
                    let _ = out.write_str(&tmp);
                } else {
                    let s = time::seconds();
                    let _ = write!(out, "{:02}:{:02}:{:02}", (s / 3600) % 24, (s / 60) % 60, s % 60);
                }
                true
            }
            "date" => {
                if let Some(dt) = time::wall_datetime() {
                    let mut tmp = alloc::string::String::new();
                    time::format_date(&mut tmp, &dt);
                    let _ = out.write_str(&tmp);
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
                    let mut clk = alloc::string::String::new();
                    time::format_clock(&mut clk, dt.hour, dt.minute, Some(dt.second));
                    let _ = write!(out, "{:02}/{:02}/{:04} {}", dt.day, dt.month, dt.year, clk);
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
                let mut tmp = alloc::string::String::new();
                time::format_clock(&mut tmp, cfg.alarm_hour, cfg.alarm_min, None);
                let _ = out.write_str(&tmp);
                true
            }
            "alarm_state" => {
                let cfg = config::current();
                let _ = out.write_str(if cfg.alarm_enabled != 0 { "Armed" } else { "Off" });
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
                    let s = sp.next().and_then(|v| v.trim().parse::<u8>().ok()).unwrap_or(0);
                    time::set_wall_hms(h % 24, m % 60, s % 60);
                    return Some("Time updated");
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
                    let (h, min, s) = time::wall_hms().unwrap_or((12, 0, 0));
                    time::set_utc_datetime(y.clamp(2000, 2099), m.clamp(1, 12), d.clamp(1, 31), h, min, s);
                    return Some("Date updated");
                }
            }
            return Some("Invalid date format");
        }
        match cmd {
            "en" => {
                #[cfg(feature = "has-display")]
                crate::gui::i18n::set_lang(crate::gui::i18n::Language::En);
                config::set_lang(0);
                Some("Language: English")
            }
            "vi" => {
                #[cfg(feature = "has-display")]
                crate::gui::i18n::set_lang(crate::gui::i18n::Language::Vi);
                config::set_lang(1);
                Some("Language: Tieng Viet")
            }
            "zh" => {
                #[cfg(feature = "has-display")]
                crate::gui::i18n::set_lang(crate::gui::i18n::Language::Zh);
                config::set_lang(2);
                Some("Language: Zhongwen")
            }
            "tz+" => {
                let tz = (time::tz_offset_hours() + 1).clamp(-12, 14);
                time::set_tz_offset_hours(tz);
                config::set_clock_prefs(tz, time::use_24h());
                Some("Timezone +1h")
            }
            "tz-" => {
                let tz = (time::tz_offset_hours() - 1).clamp(-12, 14);
                time::set_tz_offset_hours(tz);
                config::set_clock_prefs(tz, time::use_24h());
                Some("Timezone -1h")
            }
            "24h" => {
                let next = !time::use_24h();
                time::set_use_24h(next);
                config::set_clock_prefs(time::tz_offset_hours(), next);
                Some(if next { "24-hour clock" } else { "12-hour clock" })
            }
            "day+" => {
                time::shift_days(1);
                Some("Date +1 day")
            }
            "day-" => {
                time::shift_days(-1);
                Some("Date -1 day")
            }
            "alarm_toggle" => {
                let cfg = config::current();
                let next = cfg.alarm_enabled == 0;
                config::set_alarm(next, cfg.alarm_hour, cfg.alarm_min);
                LAST_ALARM_FIRED_MIN.store(u32::MAX, Ordering::Relaxed);
                Some(if next { "Alarm armed" } else { "Alarm off" })
            }
            "alarm_h+" => {
                let cfg = config::current();
                config::set_alarm(cfg.alarm_enabled != 0, (cfg.alarm_hour + 1) % 24, cfg.alarm_min);
                LAST_ALARM_FIRED_MIN.store(u32::MAX, Ordering::Relaxed);
                Some("Alarm +1h")
            }
            "alarm_h-" => {
                let cfg = config::current();
                config::set_alarm(cfg.alarm_enabled != 0, (cfg.alarm_hour + 23) % 24, cfg.alarm_min);
                LAST_ALARM_FIRED_MIN.store(u32::MAX, Ordering::Relaxed);
                Some("Alarm -1h")
            }
            "alarm_m+" => {
                let cfg = config::current();
                config::set_alarm(cfg.alarm_enabled != 0, cfg.alarm_hour, (cfg.alarm_min + 5) % 60);
                LAST_ALARM_FIRED_MIN.store(u32::MAX, Ordering::Relaxed);
                Some("Alarm +5m")
            }
            "alarm_m-" => {
                let cfg = config::current();
                config::set_alarm(cfg.alarm_enabled != 0, cfg.alarm_hour, (cfg.alarm_min + 55) % 60);
                LAST_ALARM_FIRED_MIN.store(u32::MAX, Ordering::Relaxed);
                Some("Alarm -5m")
            }
            "sync" => {
                #[cfg(feature = "drv-net-c6")]
                {
                    return if crate::drivers::net_c6::request_time_sync() {
                        Some("Syncing Internet time...")
                    } else {
                        Some("Connect Wi-Fi to sync time")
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
                Some("No Wi-Fi driver")
            }
            _ => None,
        }
    }
}
