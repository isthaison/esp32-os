//! Board expansion ports & GPIO OS service (`gpio:*`, `{gpio_count}`, `{gpio_summary}`).

use core::fmt::Write;

use crate::drivers::gpio_ports;
use crate::kernel::app_vm;

use super::OsService;

pub struct GpioService;

/// Parse a GPIO number from a literal (`"4"`, `"GPIO4"`, `"#4"`) or an `app_vm` state key.
fn resolve_gpio(arg: &str) -> Option<u8> {
    let mut buf = [0u8; app_vm::MAX_STR_LEN];
    let raw = super::resolve_arg(arg, &mut buf);
    // Accept formats like "4", "#4", "GPIO4", "J1 GPIO4", "IO4".
    for token in raw.split(|c: char| !c.is_ascii_alphanumeric()) {
        let digits = token
            .trim_start_matches("GPIO")
            .trim_start_matches("gpio")
            .trim_start_matches("IO")
            .trim_start_matches("io");
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(n) = digits.parse::<u8>() {
                if gpio_ports::state(n).is_some() {
                    return Some(n);
                }
            }
        }
    }
    None
}

/// Resolve an expansion pin argument and execute `op`, surfacing validation/driver errors cleanly.
fn call_pin(
    arg: &str,
    op: impl FnOnce(u8) -> Result<&'static str, &'static str>,
) -> Option<&'static str> {
    let Some(pin) = resolve_gpio(arg) else {
        return Some("Select an expansion pin");
    };
    Some(match op(pin) {
        Ok(msg) => {
            super::mark_ui_dirty();
            msg
        }
        Err(e) => e,
    })
}

impl OsService for GpioService {
    fn name(&self) -> &'static str {
        "gpio"
    }

    fn kind(&self) -> &'static str {
        "hardware"
    }

    fn detail(&self) -> &'static str {
        "Board expansion GPIO & ports"
    }

    fn is_available(&self) -> bool {
        !gpio_ports::list().is_empty()
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "gpio_count" => {
                let (total, _) = gpio_ports::summary();
                let _ = write!(out, "{} pins", total);
                true
            }
            "gpio_summary" => {
                let (total, high) = gpio_ports::summary();
                let _ = write!(out, "{} pins ({} HIGH)", total, high);
                true
            }
            "gpio_reading" => {
                match gpio_ports::last_reading() {
                    Some((pin, st)) => match st.mode {
                        gpio_ports::PinMode::Analog => {
                            let _ = write!(out, "GPIO{}: {} ({}mV)", pin, st.adc_raw, st.adc_mv);
                        }
                        gpio_ports::PinMode::Input => {
                            let _ = write!(out, "GPIO{}: IN {}", pin, if st.high { "HIGH (1)" } else { "LOW (0)" });
                        }
                        gpio_ports::PinMode::Output => {
                            let _ = write!(out, "GPIO{}: OUT {}", pin, if st.high { "HIGH" } else { "LOW" });
                        }
                        gpio_ports::PinMode::Pwm => {
                            let _ = write!(out, "GPIO{}: PWM {}% (1kHz)", pin, st.pwm_duty);
                        }
                        gpio_ports::PinMode::Unused => {
                            let _ = write!(out, "GPIO{}: IDLE", pin);
                        }
                    },
                    None => {
                        let _ = out.write_str("Tap Digital or Analog");
                    }
                }
                true
            }
            "gpio_adc_pct" => {
                let pct = match gpio_ports::last_reading() {
                    Some((_, st)) => ((st.adc_raw as u32) * 100 / 4095).min(100),
                    None => 0,
                };
                let _ = write!(out, "{}%", pct);
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if cmd == "all_off" {
            gpio_ports::all_off();
            super::mark_ui_dirty();
            return Some("All expansion GPIOs LOW");
        }
        if let Some(arg) = cmd.strip_prefix("high:") {
            return call_pin(arg, |pin| gpio_ports::write(pin, true).map(|_| "GPIO set HIGH"));
        }
        if let Some(arg) = cmd.strip_prefix("low:") {
            return call_pin(arg, |pin| gpio_ports::write(pin, false).map(|_| "GPIO set LOW"));
        }
        if let Some(arg) = cmd.strip_prefix("toggle:") {
            return call_pin(arg, |pin| {
                gpio_ports::toggle(pin).map(|high| if high { "GPIO -> HIGH" } else { "GPIO -> LOW" })
            });
        }
        if let Some(arg) = cmd.strip_prefix("read:") {
            return call_pin(arg, |pin| {
                gpio_ports::read(pin)
                    .map(|high| if high { "Digital IN = HIGH (1)" } else { "Digital IN = LOW (0)" })
            });
        }
        if let Some(arg) = cmd.strip_prefix("adc:") {
            return call_pin(arg, |pin| {
                gpio_ports::read_analog(pin).map(|_| "Analog ADC sampled")
            });
        }
        if let Some(rest) = cmd.strip_prefix("pwm:") {
            let (pin_arg, duty_arg) = rest.split_once(':').unwrap_or((rest, "50"));
            return call_pin(pin_arg, |pin| {
                let d_trimmed = duty_arg.trim();
                let duty = if let Ok(v) = d_trimmed.parse::<i32>() {
                    v
                } else if let Some(v) = app_vm::get_var(d_trimmed) {
                    v
                } else {
                    50
                }
                .clamp(0, 100) as u8;
                gpio_ports::set_pwm(pin, duty).map(|_| "PWM 1kHz updated")
            });
        }
        None
    }
}
