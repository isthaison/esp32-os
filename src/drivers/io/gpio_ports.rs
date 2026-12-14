//! Board expansion port & safe GPIO driver (`BOARD.expansion_pins`).
//!
//! Only GPIO numbers explicitly listed in the active board's `expansion_pins`
//! table are permitted, preventing apps or shell commands from accidentally
//! colliding with Flash, PSRAM, LCD, Touch, Audio, or Wi-Fi SDIO pins.

use esp_hal::gpio::{AnyPin, Input, InputConfig, Level, Output, OutputConfig, Pull};

use crate::board::{ExpansionPin, BOARD};
use crate::kernel::sync::Mutex;

pub const MAX_EXPANSION_PINS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PinMode {
    Unused,
    Input,
    Output,
}

#[derive(Clone, Copy)]
pub struct PinState {
    pub mode: PinMode,
    pub high: bool,
}

impl PinState {
    const fn unused() -> Self {
        Self {
            mode: PinMode::Unused,
            high: false,
        }
    }
}

static STATES: Mutex<[PinState; MAX_EXPANSION_PINS]> =
    Mutex::new([PinState::unused(); MAX_EXPANSION_PINS]);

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

/// Return the tracked `(mode, high)` state for an expansion pin.
pub fn state(gpio: u8) -> Option<PinState> {
    let idx = slot_of(gpio)?;
    STATES.with(|s| Some(s[idx]))
}

/// Return `(total_pins, active_high_outputs)` for status summaries.
pub fn summary() -> (usize, usize) {
    let total = BOARD.expansion_pins.len().min(MAX_EXPANSION_PINS);
    let high = STATES.with(|s| {
        s[..total]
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
    STATES.with(|s| {
        s[idx] = PinState {
            mode: PinMode::Output,
            high,
        };
    });
    Ok(high)
}

/// Toggle an allowed expansion pin output (`LOW` -> `HIGH` or `HIGH` -> `LOW`).
pub fn toggle(gpio: u8) -> Result<bool, &'static str> {
    let idx = slot_of(gpio).ok_or("GPIO not in board expansion ports")?;
    let next = STATES.with(|s| !(s[idx].mode == PinMode::Output && s[idx].high));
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
    STATES.with(|s| {
        s[idx] = PinState {
            mode: PinMode::Input,
            high,
        };
    });
    Ok(high)
}

/// Drive all currently-output expansion pins LOW.
pub fn all_off() {
    let pins = BOARD.expansion_pins;
    for (idx, p) in pins.iter().take(MAX_EXPANSION_PINS).enumerate() {
        let was_out = STATES.with(|s| s[idx].mode == PinMode::Output);
        if was_out {
            let _ = write(p.gpio, false);
        }
    }
}
