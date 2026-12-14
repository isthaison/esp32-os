//! Locale, language & clock capability provider (`locale:*`, `{lang}`, `{clock}`, `{tz}`, `{24h}`).

use core::fmt::Write;

use crate::kernel::{config, time};

use super::AppProvider;
use super::super::canvas::FmtBuf;
use super::super::i18n::{self, Language};

pub struct LocaleProvider;

impl AppProvider for LocaleProvider {
    fn namespace(&self) -> &'static str {
        "locale"
    }

    fn resolve_var(&self, tag: &str, out: &mut FmtBuf<96>) -> bool {
        match tag {
            "lang" => {
                let code = match i18n::lang() {
                    Language::En => "English (EN)",
                    Language::Vi => "Tieng Viet (VI)",
                    Language::Zh => "Zhongwen (ZH)",
                };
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
            "tz" => {
                let _ = write!(out, "UTC{:+}", time::tz_offset_hours());
                true
            }
            "24h" => {
                let _ = out.write_str(if time::use_24h() { "24H" } else { "12H" });
                true
            }
            _ => false,
        }
    }

    fn handle_action(&self, cmd: &str) -> Option<&'static str> {
        match cmd {
            "en" => {
                i18n::set_lang(Language::En);
                config::set_lang(0);
                Some("Language: English")
            }
            "vi" => {
                i18n::set_lang(Language::Vi);
                config::set_lang(1);
                Some("Language: Tieng Viet")
            }
            "zh" => {
                i18n::set_lang(Language::Zh);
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
            _ => None,
        }
    }
}
