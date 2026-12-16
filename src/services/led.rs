//! Onboard RGB / Mono status LED OS service (`led:*`, `{led}`, `{led_state}`).

use core::fmt::Write;

use super::OsService;

fn led_result(res: Result<(), &'static str>, ok_msg: &'static str) -> Option<&'static str> {
    match res {
        Ok(()) => {
            #[cfg(feature = "has-display")]
            crate::gui::mark_dirty();
            Some(ok_msg)
        }
        Err(e) => Some(e),
    }
}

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
            Some((true, (r, g, b))) if (r | g | b) != 0 => {
                let _ = write!(out, "ON (#{:02X}{:02X}{:02X})", r, g, b);
            }
            Some((true, _)) => {
                let _ = out.write_str("ON");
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
            let r = parts.next().and_then(|s| s.trim().parse::<u8>().ok()).unwrap_or(0);
            let g = parts.next().and_then(|s| s.trim().parse::<u8>().ok()).unwrap_or(0);
            let b = parts.next().and_then(|s| s.trim().parse::<u8>().ok()).unwrap_or(0);
            return led_result(crate::drivers::led::set_rgb(r, g, b), "LED color updated");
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
            let msg = if rgb == (0, 0, 0) { "LED OFF" } else { "LED preset applied" };
            return led_result(crate::drivers::led::set_rgb(rgb.0, rgb.1, rgb.2), msg);
        }
        match cmd {
            "on" => led_result(crate::drivers::led::on(), "LED ON"),
            "off" => led_result(crate::drivers::led::off(), "LED OFF"),
            "toggle" => match crate::drivers::led::toggle() {
                Ok(on) => led_result(Ok(()), if on { "LED ON" } else { "LED OFF" }),
                Err(e) => Some(e),
            },
            _ => None,
        }
    }
}
