//! Locale, language & clock OS service (`locale:*`, `{lang}`, `{clock}`, `{tz}`, `{24h}`).

use core::fmt::Write;

use crate::kernel::{config, time};

use super::OsService;

pub struct LocaleService;

impl OsService for LocaleService {
    fn name(&self) -> &'static str {
        "locale"
    }

    fn kind(&self) -> &'static str {
        "system"
    }

    fn detail(&self) -> &'static str {
        "Language, timezone & clock"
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
            "tz" => {
                let _ = write!(out, "UTC{:+}", time::tz_offset_hours());
                true
            }
            "24h" | "h24" => {
                let _ = out.write_str(if time::use_24h() { "24H" } else { "12H" });
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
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
            _ => None,
        }
    }
}
