//! Onboard status LED driver supporting both monochrome GPIO LEDs and
//! single-wire WS2812/SK6812 RGB LEDs (`BOARD.led`).

use esp_hal::delay::Delay;
use esp_hal::gpio::{AnyPin, Level, Output, OutputConfig};

use crate::board::LedKind;
use crate::kernel::sync::Mutex;

struct LedState {
    kind: LedKind,
    pin: Output<'static>,
    is_on: bool,
    rgb: (u8, u8, u8),
}

// SAFETY: accessed only under `LED_STATE` Mutex.
unsafe impl Send for LedState {}

static LED_STATE: Mutex<Option<LedState>> = Mutex::new(None);

/// Initialise the board status LED if `BOARD.led` is configured.
pub fn init(kind: LedKind) {
    let gpio = match kind {
        LedKind::Mono(pin) | LedKind::Rgb(pin) => pin,
    };
    let output = Output::new(
        unsafe { AnyPin::steal(gpio) },
        Level::Low,
        OutputConfig::default(),
    );
    LED_STATE.with(|slot| {
        *slot = Some(LedState {
            kind,
            pin: output,
            is_on: false,
            rgb: (0, 0, 0),
        });
    });
}

/// Return whether a board status LED is initialised.
pub fn is_ready() -> bool {
    LED_STATE.with(|slot| slot.is_some())
}

/// Return `(is_on, (r, g, b))` if a board status LED is initialised.
pub fn status() -> Option<(bool, (u8, u8, u8))> {
    LED_STATE.with(|slot| slot.as_ref().map(|s| (s.is_on, s.rgb)))
}

/// Turn the status LED on (for RGB LEDs, uses a dim white or the last colour).
pub fn on() -> Result<(), &'static str> {
    LED_STATE.with(|slot| {
        let state = slot.as_mut().ok_or("status LED not configured")?;
        match state.kind {
            LedKind::Mono(_) => state.pin.set_high(),
            LedKind::Rgb(_) => {
                let (r, g, b) = if state.rgb == (0, 0, 0) {
                    (0, 24, 32)
                } else {
                    state.rgb
                };
                state.rgb = (r, g, b);
                write_ws2812(&mut state.pin, r, g, b);
            }
        }
        state.is_on = true;
        Ok(())
    })
}

/// Turn the status LED off.
pub fn off() -> Result<(), &'static str> {
    LED_STATE.with(|slot| {
        let state = slot.as_mut().ok_or("status LED not configured")?;
        match state.kind {
            LedKind::Mono(_) => state.pin.set_low(),
            LedKind::Rgb(_) => write_ws2812(&mut state.pin, 0, 0, 0),
        }
        state.is_on = false;
        Ok(())
    })
}

/// Toggle the status LED.
pub fn toggle() -> Result<bool, &'static str> {
    let next = LED_STATE.with(|slot| {
        slot.as_ref()
            .map(|s| !s.is_on)
            .ok_or("status LED not configured")
    })?;
    if next {
        on()?;
    } else {
        off()?;
    }
    Ok(next)
}

/// Set an RGB LED colour (`0..=255` per channel). For mono LEDs, non-zero turns it on.
pub fn set_rgb(r: u8, g: u8, b: u8) -> Result<(), &'static str> {
    LED_STATE.with(|slot| {
        let state = slot.as_mut().ok_or("status LED not configured")?;
        state.rgb = (r, g, b);
        state.is_on = (r | g | b) != 0;
        match state.kind {
            LedKind::Mono(_) => {
                if state.is_on {
                    state.pin.set_high();
                } else {
                    state.pin.set_low();
                }
            }
            LedKind::Rgb(_) => write_ws2812(&mut state.pin, r, g, b),
        }
        Ok(())
    })
}

/// Bit-bang a single WS2812/SK6812 pixel in GRB order inside a critical section.
fn write_ws2812(pin: &mut Output<'static>, r: u8, g: u8, b: u8) {
    let delay = Delay::new();
    let grb = ((g as u32) << 16) | ((r as u32) << 8) | (b as u32);
    critical_section::with(|_| {
        for bit in (0..24).rev() {
            let one = ((grb >> bit) & 1) != 0;
            pin.set_high();
            if one {
                delay.delay_nanos(750);
                pin.set_low();
                delay.delay_nanos(450);
            } else {
                delay.delay_nanos(350);
                pin.set_low();
                delay.delay_nanos(850);
            }
        }
    });
    delay.delay_micros(60);
}
