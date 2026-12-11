//! FocalTech FT5x06 capacitive touch controller over the shared I2C0 bus.

use crate::drivers::i2c_bus;
use crate::drivers::{TouchDevice, TouchPoint};

pub const DEFAULT_ADDR: u8 = 0x38;
const REG_TD_STATUS: u8 = 0x02;

pub struct Ft5x06Touch {
    address: u8,
}

impl Ft5x06Touch {
    /// Verify that an FT5x06 responds on the shared I2C0 bus and put it in normal polling mode.
    pub fn init(address: u8) -> Result<Self, &'static str> {
        let mut status = [0u8; 1];
        i2c_bus::write_read(address, &[REG_TD_STATUS], &mut status)
            .map_err(|_| "FT5x06 did not respond on I2C")?;
        // Ensure normal operating mode (0x00 = 0x00), keep active mode (0x86 = 0x00),
        // polling mode (0xA4 = 0x00), active power (0xA5 = 0x00).
        let _ = i2c_bus::write(address, &[0x00, 0x00]);
        let _ = i2c_bus::write(address, &[0x86, 0x00]);
        let _ = i2c_bus::write(address, &[0xA4, 0x00]);
        let _ = i2c_bus::write(address, &[0xA5, 0x00]);
        Ok(Self { address })
    }
}

impl TouchDevice for Ft5x06Touch {
    fn poll(&mut self) -> Result<Option<TouchPoint>, &'static str> {
        let mut data = [0u8; 5];
        if i2c_bus::write_read(self.address, &[REG_TD_STATUS], &mut data).is_err() {
            i2c_bus::write_read(self.address, &[REG_TD_STATUS], &mut data)
                .map_err(|_| "FT5x06 I2C read failed")?;
        }

        let points = data[0] & 0x0F;
        if points == 0 || points > 5 {
            return Ok(None);
        }

        let event = data[1] >> 6;
        if event == 1 {
            // Put Up
            return Ok(None);
        }

        let x = (((data[1] & 0x0F) as u16) << 8) | data[2] as u16;
        let y = (((data[3] & 0x0F) as u16) << 8) | data[4] as u16;
        Ok(Some(TouchPoint { x, y }))
    }
}
