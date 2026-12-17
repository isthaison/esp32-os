//! Power, lock screen & board telemetry OS service (`power:*`, `{battery}`, `{board}`, `{uptime}`, `{heap}`, `{ip}`, `{lock_state}`).

use core::fmt::Write;

use crate::kernel::{app_vm, config, heap, time};

use super::OsService;

pub struct PowerService;

impl OsService for PowerService {
    fn name(&self) -> &'static str {
        "power"
    }

    fn kind(&self) -> &'static str {
        "system"
    }

    fn detail(&self) -> &'static str {
        "Battery, uptime, lock & reboot"
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "battery" => {
                let st = crate::drivers::power::status();
                let _ = write!(
                    out,
                    "{}% ({})",
                    st.battery_pct,
                    if st.charging { "Charging" } else { "Battery/USB" }
                );
                true
            }
            "battery_mv" => {
                let st = crate::drivers::power::status();
                let _ = write!(
                    out,
                    "{} mV ({})",
                    st.battery_mv,
                    if st.has_battery_adc { "ADC" } else { "USB 5V" }
                );
                true
            }
            "power_mode" => {
                let st = crate::drivers::power::status();
                let _ = out.write_str(if st.power_save { "Low Power (30%)" } else { "Normal" });
                true
            }
            "board" => {
                let _ = out.write_str(crate::board::BOARD.short_name);
                true
            }
            "uptime" => {
                let _ = write!(out, "{}", time::seconds());
                true
            }
            "heap" => {
                let st = heap::stats();
                let _ = write!(out, "{} / {} B", st.used, st.total);
                true
            }
            "lock_state" => {
                let cfg = config::current();
                let _ = out.write_str(if cfg.lock_enabled != 0 { "Enabled" } else { "Off" });
                true
            }
            "auto_lock" => {
                let secs = config::current().auto_lock_secs;
                match secs {
                    0 => {
                        let _ = out.write_str("Never");
                    }
                    s if s % 60 == 0 => {
                        let _ = write!(out, "{}m", s / 60);
                    }
                    s => {
                        let _ = write!(out, "{}s", s);
                    }
                }
                true
            }
            "ip" => {
                #[cfg(feature = "drv-eth-p4")]
                let eth_ip = crate::drivers::eth_p4::ip_addr();
                #[cfg(not(feature = "drv-eth-p4"))]
                let eth_ip: Option<[u8; 4]> = None;

                #[cfg(feature = "drv-net-c6")]
                let wifi_ip = crate::drivers::net_c6::ip_addr();
                #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                let wifi_ip = crate::drivers::net_s3::ip_addr();
                #[cfg(not(any(feature = "drv-net-c6", feature = "drv-wifi-s3")))]
                let wifi_ip: Option<[u8; 4]> = None;

                if let Some([a, b, c, d]) = eth_ip.or(wifi_ip) {
                    let _ = write!(out, "{}.{}.{}.{}", a, b, c, d);
                } else {
                    let _ = out.write_str("offline");
                }
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if let Some(raw_pin) = cmd.strip_prefix("pin:") {
            let mut pbuf = [0u8; app_vm::MAX_STR_LEN];
            let pin_s = super::resolve_arg(raw_pin, &mut pbuf);
            let pb = pin_s.as_bytes();
            if pb.len() == 4 && pb.iter().all(|b| b.is_ascii_digit()) {
                let cfg = config::current();
                let pin = [pb[0] - b'0', pb[1] - b'0', pb[2] - b'0', pb[3] - b'0'];
                config::set_lock(cfg.lock_enabled != 0, pin);
                return Some("PIN updated");
            }
            return Some("Enter 4 digits");
        }
        if let Some(secs_s) = cmd.strip_prefix("autolock:") {
            if let Ok(secs) = secs_s.trim().parse::<u8>() {
                config::set_auto_lock(secs);
                #[cfg(feature = "has-display")]
                crate::gui::note_activity();
                return Some(if secs == 0 { "Auto-lock off" } else { "Auto-lock updated" });
            }
            return Some("Invalid seconds");
        }
        match cmd {
            "lock" => {
                #[cfg(feature = "has-display")]
                crate::gui::set_locked(true);
                None
            }
            "lock_toggle" => {
                let cfg = config::current();
                let next = cfg.lock_enabled == 0;
                config::set_lock(next, cfg.pin);
                Some(if next { "Boot lock enabled" } else { "Boot lock off" })
            }
            "autolock_cycle" => {
                let cur = config::current().auto_lock_secs;
                let (next, msg) = match cur {
                    0 => (30, "Auto-lock: 30s"),
                    1..=30 => (60, "Auto-lock: 1m"),
                    31..=60 => (120, "Auto-lock: 2m"),
                    61..=120 => (240, "Auto-lock: 4m"),
                    _ => (0, "Auto-lock: Never"),
                };
                config::set_auto_lock(next);
                #[cfg(feature = "has-display")]
                crate::gui::note_activity();
                Some(msg)
            }
            "reset_cfg" => {
                config::reset();
                let cfg = config::current();
                #[cfg(feature = "drv-audio-es8311")]
                let _ = crate::drivers::audio::set_volume(cfg.volume);
                #[cfg(feature = "has-display")]
                {
                    crate::gui::apply_saved_appearance(&cfg);
                    let _ = crate::gui::set_brightness(cfg.brightness);
                    crate::gui::note_activity();
                    crate::gui::mark_dirty();
                }
                #[cfg(not(feature = "has-display"))]
                let _ = cfg;
                Some("Config reset to defaults")
            }
            "save" => {
                let on = crate::drivers::power::toggle_power_save();
                #[cfg(feature = "has-display")]
                crate::gui::mark_dirty();
                Some(if on { "Low Power ON (30%)" } else { "Low Power OFF (90%)" })
            }
            "sample" => {
                let _ = crate::drivers::power::sample();
                #[cfg(feature = "has-display")]
                crate::gui::mark_dirty();
                Some("Battery sampled")
            }
            "reboot" => crate::platform::reboot(),
            _ => None,
        }
    }
}
