//! GT911 capacitive touch controller for the ESP32-P4-Function-EV-Board.

use esp_hal::gpio::AnyPin;
use esp_hal::i2c::master::{Config, I2c};
use esp_hal::peripherals::I2C0;
use esp_hal::time::Rate;

use crate::board::TouchProfile;

const REG_PRODUCT_ID: u16 = 0x8140;
const REG_STATUS: u16 = 0x814E;
const REG_FIRST_POINT: u16 = 0x8150;
const STATUS_READY: u8 = 0x80;

#[derive(Clone, Copy)]
pub struct Point {
    pub x: u16,
    pub y: u16,
}

pub struct Touch {
    i2c: I2c<'static, esp_hal::Blocking>,
    address: u8,
    pressed: bool,
}

impl Touch {
    /// Initialise the I2C bus and verify that a GT911 responds.
    pub fn init(peripheral: I2C0<'static>, profile: TouchProfile) -> Result<Self, &'static str> {
        let i2c = I2c::new(
            peripheral,
            Config::default().with_frequency(Rate::from_khz(400)),
        )
        .map_err(|_| "invalid touch I2C configuration")?
        .with_sda(unsafe { AnyPin::steal(profile.sda) })
        .with_scl(unsafe { AnyPin::steal(profile.scl) });

        let mut touch = Self {
            i2c,
            address: profile.address,
            pressed: false,
        };
        let mut product_id = [0; 4];
        touch
            .read_register(REG_PRODUCT_ID, &mut product_id)
            .map_err(|_| "GT911 did not respond on I2C")?;
        if &product_id[..3] != b"911" {
            return Err("touch controller is not a GT911");
        }

        Ok(touch)
    }

    /// Read one new press. A held finger only produces one event.
    pub fn poll(&mut self) -> Result<Option<Point>, esp_hal::i2c::master::Error> {
        let mut status = [0];
        self.read_register(REG_STATUS, &mut status)?;

        if status[0] & STATUS_READY == 0 {
            return Ok(None);
        }

        let point = if status[0] & 0x0F == 0 {
            None
        } else {
            let mut data = [0; 8];
            self.read_register(REG_FIRST_POINT, &mut data)?;
            Some(Point {
                x: u16::from_le_bytes([data[1], data[2]]),
                y: u16::from_le_bytes([data[3], data[4]]),
            })
        };

        self.i2c.write(self.address, &[0x81, 0x4E, 0])?;

        match point {
            Some(point) if !self.pressed => {
                self.pressed = true;
                Ok(Some(point))
            }
            Some(_) => Ok(None),
            None => {
                self.pressed = false;
                Ok(None)
            }
        }
    }

    fn read_register(
        &mut self,
        register: u16,
        buffer: &mut [u8],
    ) -> Result<(), esp_hal::i2c::master::Error> {
        let address = [(register >> 8) as u8, register as u8];
        self.i2c.write_read(self.address, &address, buffer)
    }
}
