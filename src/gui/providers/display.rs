//! Display & theme capability provider (`display:*`, `{theme}`, `{brightness}`).

use core::fmt::Write;

use crate::kernel::config;

use super::AppProvider;
use super::super::canvas::FmtBuf;
use super::super::theme::{self, AccentPreset, ThemeMode};
use super::super::{brightness, set_brightness};

pub struct DisplayProvider;

impl AppProvider for DisplayProvider {
    fn namespace(&self) -> &'static str {
        "display"
    }

    fn resolve_var(&self, tag: &str, out: &mut FmtBuf<96>) -> bool {
        match tag {
            "theme" => {
                let mode = match theme::mode() {
                    ThemeMode::Dark => "Dark",
                    ThemeMode::Light => "Light",
                };
                let _ = out.write_str(mode);
                true
            }
            "brightness" => {
                let _ = write!(out, "{}%", brightness());
                true
            }
            _ => false,
        }
    }

    fn handle_action(&self, cmd: &str) -> Option<&'static str> {
        if let Some(pct_str) = cmd.strip_prefix("bright:") {
            if let Ok(pct) = pct_str.parse::<u8>() {
                let _ = set_brightness(pct);
            }
            return None;
        }
        match cmd {
            "theme" => {
                let next = match theme::mode() {
                    ThemeMode::Dark => ThemeMode::Light,
                    ThemeMode::Light => ThemeMode::Dark,
                };
                theme::set_mode(next);
                let cfg = config::current();
                config::set_theme(if matches!(next, ThemeMode::Dark) { 0 } else { 1 }, cfg.accent);
                Some("Theme updated")
            }
            "accent" => {
                let next = match theme::accent_preset() {
                    AccentPreset::Teal => AccentPreset::Blue,
                    AccentPreset::Blue => AccentPreset::Violet,
                    AccentPreset::Violet => AccentPreset::Green,
                    AccentPreset::Green => AccentPreset::Amber,
                    AccentPreset::Amber => AccentPreset::Teal,
                };
                theme::set_accent(next);
                let cfg = config::current();
                config::set_theme(cfg.theme_mode, next as u8);
                Some("Accent updated")
            }
            "bright+" => {
                let _ = set_brightness(brightness().saturating_add(15));
                Some("Brightness +")
            }
            "bright-" => {
                let _ = set_brightness(brightness().saturating_sub(15));
                Some("Brightness -")
            }
            _ => None,
        }
    }
}
