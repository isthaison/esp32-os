//! Onboard RGB / Mono status LED OS service (`led:*`, `{led}`, `{led_state}`).

use core::fmt::Write;

use super::OsService;

pub struct LedService;

impl OsService for LedService {
    fn name(&self) -> &'static str {
        "led"
    }

    fn kind(&self) -> &'static str {
        "hardware"
    }

    fn detail(&self) -> &'static str {
        "Onboard RGB / Mono LED"
    }

    fn is_available(&self) -> bool {
        crate::drivers::led::is_ready()
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        if tag != "led" && tag != "led_state" {
            return false;
        }
        match crate::drivers::led::status() {
            Some((true, (r, g, b))) => {
                let _ = write!(out, "ON (#{:02X}{:02X}{:02X})", r, g, b);
            }
            Some((false, _)) => {
                let _ = out.write_str("OFF");
            }
            None => {
                let _ = out.write_str("N/A");
            }
        }
        true
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if let Some(rgb_str) = cmd.strip_prefix("rgb:") {
            let mut parts = rgb_str.split(':');
            let r = parts.next().and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
            let g = parts.next().and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
            let b = parts.next().and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
            return match crate::drivers::led::set_rgb(r, g, b) {
                Ok(()) => Some("LED color updated"),
                Err(e) => Some(e),
            };
        }
        if let Some(preset) = cmd.strip_prefix("preset:") {
            let rgb = match preset.trim() {
                "warm" => (48, 28, 8),
                "cool" => (16, 36, 48),
                "red" => (48, 4, 4),
                "green" => (4, 48, 12),
                "blue" => (4, 20, 56),
                "purple" => (36, 8, 48),
                "off" => (0, 0, 0),
                _ => return Some("Unknown LED preset"),
            };
            return match crate::drivers::led::set_rgb(rgb.0, rgb.1, rgb.2) {
                Ok(()) => Some(if rgb == (0, 0, 0) { "LED OFF" } else { "LED preset applied" }),
                Err(e) => Some(e),
            };
        }
        match cmd {
            "on" => match crate::drivers::led::on() {
                Ok(()) => Some("LED ON"),
                Err(e) => Some(e),
            },
            "off" => match crate::drivers::led::off() {
                Ok(()) => Some("LED OFF"),
                Err(e) => Some(e),
            },
            "toggle" => match crate::drivers::led::toggle() {
                Ok(true) => Some("LED ON"),
                Ok(false) => Some("LED OFF"),
                Err(e) => Some(e),
            },
            _ => None,
        }
    }
}
