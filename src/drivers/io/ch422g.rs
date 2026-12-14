//! CH422G I2C IO expander driver for the Waveshare ESP32-S3-Touch-LCD-4.3.
//!
//! CH422G uses dedicated 7-bit I2C addresses per internal register:
//! - `0x24`: `WR_SET` (mode/output-enable config)
//! - `0x38`: `WR_OC`  (EXIO0..7 output levels)

use esp_hal::delay::Delay;

use crate::drivers::i2c_bus;
use crate::kernel::sync::Mutex;

const ADDR_WR_SET: u8 = 0x24;
const ADDR_WR_IO: u8 = 0x38;

// Waveshare ESP32-S3-Touch-LCD-4.3 EXIO pin assignments:
pub const EXIO_TP_RST: u8 = 1 << 1;
pub const EXIO_LCD_BL: u8 = 1 << 2;
pub const EXIO_LCD_RST: u8 = 1 << 3;
pub const EXIO_SD_CS: u8 = 1 << 4;
pub const EXIO_USB_SEL: u8 = 1 << 5;

static OUT_SHADOW: Mutex<u8> = Mutex::new(0);

fn write_outputs(val: u8) -> Result<(), &'static str> {
    i2c_bus::write(ADDR_WR_IO, &[val]).map_err(|_| "CH422G I2C output write failed")?;
    OUT_SHADOW.with(|s| *s = val);
    Ok(())
}

/// Enable EXIO0..7 push-pull outputs, reset the LCD + GT911 touch, and keep backlight off.
pub fn init() -> Result<(), &'static str> {
    // Enable IO0..IO7 output mode (bit 0 = IO_OE).
    i2c_bus::write(ADDR_WR_SET, &[0x01]).map_err(|_| "CH422G I2C config failed")?;

    let delay = Delay::new();
    // Hold TP_RST and LCD_RST low, keep SD_CS high.
    write_outputs(EXIO_SD_CS)?;
    delay.delay_millis(20);

    // Release TP_RST and LCD_RST high.
    write_outputs(EXIO_SD_CS | EXIO_TP_RST | EXIO_LCD_RST)?;
    delay.delay_millis(120);
    Ok(())
}

/// Switch the 4.3" LCD backlight on or off via `EXIO2`.
pub fn set_backlight(on: bool) -> Result<(), &'static str> {
    let next = OUT_SHADOW.with(|s| {
        if on {
            *s | EXIO_LCD_BL
        } else {
            *s & !EXIO_LCD_BL
        }
    });
    write_outputs(next)
}

/// Drive the MicroSD card Chip Select (`SD_CS`) line via `EXIO4` (active-low).
pub fn set_sd_cs(high: bool) -> Result<(), &'static str> {
    let next = OUT_SHADOW.with(|s| {
        if high {
            *s | EXIO_SD_CS
        } else {
            *s & !EXIO_SD_CS
        }
    });
    write_outputs(next)
}
