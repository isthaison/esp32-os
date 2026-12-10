//! TCA9554 I2C IO expander driver for the ESP32-S3-LCD-EV-Board.
//!
//! 7-bit I2C address: `0x20` (A2=0, A1=0, A0=0).

use crate::drivers::i2c_bus;
use crate::kernel::sync::Mutex;

const ADDR: u8 = 0x20;
const REG_OUTPUT: u8 = 0x01;
const REG_CONFIG: u8 = 0x03;

// ESP32-S3-LCD-EV-Board IO expander pin assignments:
pub const IO_POWER_AMP: u8 = 1 << 0;
pub const IO_LCD_CS: u8 = 1 << 1;
pub const IO_LCD_SCK: u8 = 1 << 2;
pub const IO_LCD_SDO: u8 = 1 << 3;

const OUTPUT_MASK: u8 = IO_POWER_AMP | IO_LCD_CS | IO_LCD_SCK | IO_LCD_SDO;

static OUT_SHADOW: Mutex<u8> = Mutex::new(0);

fn write_outputs(val: u8) -> Result<(), &'static str> {
    i2c_bus::write(ADDR, &[REG_OUTPUT, val]).map_err(|_| "TCA9554 output write failed")?;
    OUT_SHADOW.with(|s| *s = val);
    Ok(())
}

/// Verify the device responds and configure IO0..3 as outputs (CS high, others low).
pub fn init() -> Result<(), &'static str> {
    // Verify the device responds before changing direction/output registers.
    let mut cfg = [0u8];
    i2c_bus::write_read(ADDR, &[REG_CONFIG], &mut cfg)
        .map_err(|_| "TCA9554 did not respond on I2C")?;

    // Keep LCD_CS idle high so 3-wire SPI devices are deselected.
    write_outputs(IO_LCD_CS)?;
    // 0 = output, 1 = input. Keep IO0..3 as outputs, IO4..7 as inputs.
    i2c_bus::write(ADDR, &[REG_CONFIG, !OUTPUT_MASK])
        .map_err(|_| "TCA9554 direction config failed")?;
    Ok(())
}

/// Update only the masked output bits on TCA9554, preserving other pins.
pub fn update_outputs(mask: u8, value: u8) -> Result<(), &'static str> {
    let next = OUT_SHADOW.with(|s| (*s & !mask) | (value & mask));
    write_outputs(next)
}

/// Enable or disable the onboard audio power amplifier via `IO0`.
#[allow(dead_code)]
pub fn set_power_amp(on: bool) -> Result<(), &'static str> {
    let next = OUT_SHADOW.with(|s| {
        if on {
            *s | IO_POWER_AMP
        } else {
            *s & !IO_POWER_AMP
        }
    });
    write_outputs(next)
}
