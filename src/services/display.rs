//! Display & theme OS service (`display:*`, `{theme}`, `{brightness}`, `{accent}`, `{draw_ms}`, `{fps}`).

use core::fmt::Write;

use super::OsService;

pub struct DisplayService;

impl OsService for DisplayService {
    fn name(&self) -> &'static str {
        "display"
    }

    fn kind(&self) -> &'static str {
        "display"
    }

    fn detail(&self) -> &'static str {
        "Backlight, theme & accent"
    }

    fn is_available(&self) -> bool {
        #[cfg(feature = "has-display")]
        {
            true
        }
        #[cfg(not(feature = "has-display"))]
        {
            false
        }
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        #[cfg(feature = "has-display")]
        {
            use crate::gui::theme::{self, ThemeMode};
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
                    let _ = write!(out, "{}%", crate::gui::brightness());
                    true
                }
                "accent" => {
                    let name = match theme::accent_preset() {
                        theme::AccentPreset::Teal => "Teal",
                        theme::AccentPreset::Blue => "Blue",
                        theme::AccentPreset::Violet => "Violet",
                        theme::AccentPreset::Green => "Green",
                        theme::AccentPreset::Amber => "Amber",
                    };
                    let _ = out.write_str(name);
                    true
                }
                "draw_ms" => {
                    let _ = write!(out, "{}ms", crate::gui::last_draw_ms());
                    true
                }
                "fps" => {
                    let ms = crate::gui::last_draw_ms();
                    let fps = if ms <= 16 { 60 } else { (1000 / ms).max(1) };
                    let _ = write!(out, "{} fps", fps);
                    true
                }
                _ => false,
            }
        }
        #[cfg(not(feature = "has-display"))]
        {
            let _ = (tag, out);
            false
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        #[cfg(feature = "has-display")]
        {
            use crate::gui::theme::{self, AccentPreset, ThemeMode};
            use crate::kernel::config;

            if let Some(pct_str) = cmd.strip_prefix("bright_live:") {
                if let Ok(pct) = pct_str.parse::<u8>() {
                    let _ = crate::gui::set_brightness_live(pct);
                }
                return None;
            }
            if let Some(pct_str) = cmd.strip_prefix("bright:") {
                if let Ok(pct) = pct_str.parse::<u8>() {
                    let _ = crate::gui::set_brightness(pct);
                }
                return None;
            }
            if let Some(acc_str) = cmd.strip_prefix("accent:") {
                let next = match acc_str.trim() {
                    "teal" => Some(AccentPreset::Teal),
                    "blue" => Some(AccentPreset::Blue),
                    "violet" => Some(AccentPreset::Violet),
                    "green" => Some(AccentPreset::Green),
                    "amber" => Some(AccentPreset::Amber),
                    _ => None,
                };
                if let Some(preset) = next {
                    theme::set_accent(preset);
                    let cfg = config::current();
                    config::set_theme(cfg.theme_mode, preset as u8);
                    return Some("Accent updated");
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
                    config::set_theme(
                        if matches!(next, ThemeMode::Dark) { 0 } else { 1 },
                        cfg.accent,
                    );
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
                    let _ = crate::gui::set_brightness(crate::gui::brightness().saturating_add(15));
                    Some("Brightness +")
                }
                "bright-" => {
                    let _ = crate::gui::set_brightness(crate::gui::brightness().saturating_sub(15));
                    Some("Brightness -")
                }
                _ => None,
            }
        }
        #[cfg(not(feature = "has-display"))]
        {
            let _ = cmd;
            None
        }
    }
}
