//! Board expansion port & safe GPIO driver (`BOARD.expansion_pins`).
//!
//! Only GPIO numbers explicitly listed in the active board's `expansion_pins`
//! table are permitted, preventing apps or shell commands from accidentally
//! colliding with Flash, PSRAM, LCD, Touch, Audio, or Wi-Fi SDIO pins.
//!
//! Supports push-pull Digital Output, pull-up Digital Input, and 12-bit SAR
//! ADC1 Analog voltage sampling (`0..=4095`, `0..=3300 mV`).

use esp_hal::analog::adc::{Adc, AdcConfig, Attenuation};
use esp_hal::gpio::{AnyPin, Input, InputConfig, Level, Output, OutputConfig, Pull};
use esp_hal::peripherals;

use crate::board::{ExpansionPin, BOARD};
use crate::kernel::sync::Mutex;

pub const MAX_EXPANSION_PINS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PinMode {
    Unused,
    Input,
    Output,
    Analog,
}

#[derive(Clone, Copy)]
pub struct PinState {
    pub mode: PinMode,
    pub high: bool,
    pub adc_raw: u16,
    pub adc_mv: u16,
}

impl PinState {
    const fn unused() -> Self {
        Self {
            mode: PinMode::Unused,
            high: false,
            adc_raw: 0,
            adc_mv: 0,
        }
    }
}

struct GpioStore {
    states: [PinState; MAX_EXPANSION_PINS],
    last_pin: Option<u8>,
}

static STORE: Mutex<GpioStore> = Mutex::new(GpioStore {
    states: [PinState::unused(); MAX_EXPANSION_PINS],
    last_pin: None,
});

/// All expansion pins declared by the active board.
pub fn list() -> &'static [ExpansionPin] {
    BOARD.expansion_pins
}

/// Find the slot index of `gpio` in `BOARD.expansion_pins`.
fn slot_of(gpio: u8) -> Option<usize> {
    BOARD
        .expansion_pins
        .iter()
        .take(MAX_EXPANSION_PINS)
        .position(|p| p.gpio == gpio)
}

/// Return the tracked state for an expansion pin.
pub fn state(gpio: u8) -> Option<PinState> {
    let idx = slot_of(gpio)?;
    STORE.with(|s| Some(s.states[idx]))
}

/// Return the most recently sampled or updated expansion pin `(gpio, PinState)`.
pub fn last_reading() -> Option<(u8, PinState)> {
    STORE.with(|s| {
        let gpio = s.last_pin?;
        let idx = slot_of(gpio)?;
        Some((gpio, s.states[idx]))
    })
}

/// Return `(total_pins, active_high_outputs)` for status summaries.
pub fn summary() -> (usize, usize) {
    let total = BOARD.expansion_pins.len().min(MAX_EXPANSION_PINS);
    let high = STORE.with(|s| {
        s.states[..total]
            .iter()
            .filter(|st| st.mode == PinMode::Output && st.high)
            .count()
    });
    (total, high)
}

/// Drive an allowed expansion pin as push-pull digital output (`HIGH` or `LOW`).
pub fn write(gpio: u8, high: bool) -> Result<bool, &'static str> {
    let idx = slot_of(gpio).ok_or("GPIO not in board expansion ports")?;
    let level = if high { Level::High } else { Level::Low };
    let mut out = Output::new(unsafe { AnyPin::steal(gpio) }, level, OutputConfig::default());
    if high {
        out.set_high();
    } else {
        out.set_low();
    }
    // Keep the configured output latch active after returning.
    core::mem::forget(out);
    STORE.with(|s| {
        s.states[idx] = PinState {
            mode: PinMode::Output,
            high,
            adc_raw: 0,
            adc_mv: if high { 3300 } else { 0 },
        };
        s.last_pin = Some(gpio);
    });
    Ok(high)
}

/// Toggle an allowed expansion pin output (`LOW` -> `HIGH` or `HIGH` -> `LOW`).
pub fn toggle(gpio: u8) -> Result<bool, &'static str> {
    let idx = slot_of(gpio).ok_or("GPIO not in board expansion ports")?;
    let next = STORE.with(|s| !(s.states[idx].mode == PinMode::Output && s.states[idx].high));
    write(gpio, next)
}

/// Configure an allowed expansion pin as digital input (pull-up) and sample its level.
pub fn read(gpio: u8) -> Result<bool, &'static str> {
    let idx = slot_of(gpio).ok_or("GPIO not in board expansion ports")?;
    let inp = Input::new(
        unsafe { AnyPin::steal(gpio) },
        InputConfig::default().with_pull(Pull::Up),
    );
    let high = inp.is_high();
    core::mem::forget(inp);
    STORE.with(|s| {
        s.states[idx] = PinState {
            mode: PinMode::Input,
            high,
            adc_raw: if high { 4095 } else { 0 },
            adc_mv: if high { 3300 } else { 0 },
        };
        s.last_pin = Some(gpio);
    });
    Ok(high)
}

macro_rules! sample_adc1_pin {
    ($pin_ty:ident) => {{
        let mut cfg = AdcConfig::new();
        let mut pin = cfg.enable_pin(unsafe { peripherals::$pin_ty::steal() }, Attenuation::_11dB);
        let mut adc = Adc::new(unsafe { peripherals::ADC1::steal() }, cfg);
        let mut sum = 0u32;
        let mut ok = 0u32;
        for _ in 0..8 {
            for _ in 0..1024 {
                if let Ok(v) = adc.read_oneshot(&mut pin) {
                    sum += v as u32;
                    ok += 1;
                    break;
                }
            }
        }
        if ok > 0 {
            Ok((sum / ok) as u16)
        } else {
            Err("ADC1 read failed")
        }
    }};
}

/// Sample a 12-bit analog voltage on an ADC1-capable expansion pin.
/// Returns `(raw_12bit 0..=4095, approx_millivolts 0..=3300)`.
pub fn read_analog(gpio: u8) -> Result<(u16, u16), &'static str> {
    let idx = slot_of(gpio).ok_or("GPIO not in board expansion ports")?;

    #[cfg(feature = "chip-esp32p4")]
    let raw = match gpio {
        16 => sample_adc1_pin!(GPIO16),
        17 => sample_adc1_pin!(GPIO17),
        18 => sample_adc1_pin!(GPIO18),
        19 => sample_adc1_pin!(GPIO19),
        20 => sample_adc1_pin!(GPIO20),
        21 => sample_adc1_pin!(GPIO21),
        22 => sample_adc1_pin!(GPIO22),
        23 => sample_adc1_pin!(GPIO23),
        _ => Err("Pin has no ADC1 channel"),
    }?;

    #[cfg(feature = "chip-esp32s3")]
    let raw = match gpio {
        1 => sample_adc1_pin!(GPIO1),
        2 => sample_adc1_pin!(GPIO2),
        3 => sample_adc1_pin!(GPIO3),
        4 => sample_adc1_pin!(GPIO4),
        5 => sample_adc1_pin!(GPIO5),
        6 => sample_adc1_pin!(GPIO6),
        7 => sample_adc1_pin!(GPIO7),
        8 => sample_adc1_pin!(GPIO8),
        9 => sample_adc1_pin!(GPIO9),
        10 => sample_adc1_pin!(GPIO10),
        _ => Err("Pin has no ADC1 channel"),
    }?;

    #[cfg(not(any(feature = "chip-esp32p4", feature = "chip-esp32s3")))]
    let raw: u16 = {
        let _ = idx;
        return Err("ADC1 unsupported on chip");
    };

    let clamped = raw.min(4095);
    let mv = ((clamped as u32) * 3300 / 4095) as u16;
    STORE.with(|s| {
        s.states[idx] = PinState {
            mode: PinMode::Analog,
            high: clamped >= 2048,
            adc_raw: clamped,
            adc_mv: mv,
        };
        s.last_pin = Some(gpio);
    });
    Ok((clamped, mv))
}

/// Drive all currently-output expansion pins LOW.
pub fn all_off() {
    let pins = BOARD.expansion_pins;
    for (idx, p) in pins.iter().take(MAX_EXPANSION_PINS).enumerate() {
        let was_out = STORE.with(|s| s.states[idx].mode == PinMode::Output);
        if was_out {
            let _ = write(p.gpio, false);
        }
    }
}
