//! Goodix (GT911 / GT1151) capacitive touch controller over the shared I2C0 bus.

use crate::board::TouchProfile;
use crate::drivers::i2c_bus;

use esp_hal::delay::Delay;
use esp_hal::gpio::{AnyPin, Level, Output, OutputConfig};

const REG_PRODUCT_ID: u16 = 0x8140;
const REG_STATUS: u16 = 0x814E;
/// First byte of point 0 is `x_lo`: the GT911/GT1151 report starts at 0x814F
/// with the track id, so 0x8150 is already the X low byte.
const REG_FIRST_POINT: u16 = 0x8150;
const STATUS_READY: u8 = 0x80;

#[derive(Clone, Copy)]
pub struct Point {
    pub x: u16,
    pub y: u16,
}

pub struct Touch {
    address: u8,
    last_point: Option<Point>,
    idle_polls: u8,
}

impl Touch {
    /// Verify that a Goodix GT911 or GT1151 responds on the shared I2C0 bus.
    ///
    /// If the profile names a reset GPIO it is pulsed low/high first, then both
    /// of the two GT911 strap addresses (`0x5D`/`0x14`) are probed, because the
    /// selected address depends on the INT level during reset and on board
    /// strapping.
    pub fn init(profile: TouchProfile) -> Result<Self, &'static str> {
        if let Some(reset_pin) = profile.reset {
            let mut reset = Output::new(
                unsafe { AnyPin::steal(reset_pin) },
                Level::Low,
                OutputConfig::default(),
            );
            Delay::new().delay_millis(10);
            reset.set_high();
            Delay::new().delay_millis(120);
            // Keep the pin driven high so the controller is not reset again.
            core::mem::forget(reset);
        }

        let alternate = if profile.address == 0x5D { 0x14 } else { 0x5D };
        for address in [profile.address, alternate] {
            let mut touch = Self {
                address,
                last_point: None,
                idle_polls: 0,
            };
            let mut product_id = [0; 4];
            if touch.read_register(REG_PRODUCT_ID, &mut product_id).is_ok()
                && (&product_id[..3] == b"911" || &product_id[..3] == b"115")
            {
                return Ok(touch);
            }
        }

        Err("Goodix touch did not respond on I2C")
    }

    /// Read the current touch point if a finger is down (`None` when released).
    pub fn poll(&mut self) -> Result<Option<Point>, esp_hal::i2c::master::Error> {
        let mut status = [0];
        self.read_register(REG_STATUS, &mut status)?;

        if status[0] & STATUS_READY == 0 {
            // GT911 has not posted a new scan frame yet — keep the previous
            // finger state so continuous drags (sliders/scrolling) do not
            // break between 60 Hz scan cycles. Fall back to released after
            // 8 consecutive idle polls (~80 ms).
            if self.last_point.is_some() {
                self.idle_polls = self.idle_polls.saturating_add(1);
                if self.idle_polls >= 8 {
                    self.last_point = None;
                    self.idle_polls = 0;
                }
            }
            return Ok(self.last_point);
        }

        self.idle_polls = 0;
        let point = if status[0] & 0x0F == 0 {
            None
        } else {
            // Point layout from 0x8150: x_lo, x_hi, y_lo, y_hi, ...
            let mut data = [0; 6];
            self.read_register(REG_FIRST_POINT, &mut data)?;
            Some(Point {
                x: u16::from_le_bytes([data[0], data[1]]),
                y: u16::from_le_bytes([data[2], data[3]]),
            })
        };

        i2c_bus::write(self.address, &[0x81, 0x4E, 0])?;
        self.last_point = point;

        Ok(point)
    }

    fn read_register(
        &mut self,
        register: u16,
        buffer: &mut [u8],
    ) -> Result<(), esp_hal::i2c::master::Error> {
        let address = [(register >> 8) as u8, register as u8];
        i2c_bus::write_read(self.address, &address, buffer)
    }
}

impl crate::drivers::TouchDevice for Touch {
    fn poll(&mut self) -> Result<Option<crate::drivers::TouchPoint>, &'static str> {
        Touch::poll(self)
            .map(|opt| opt.map(|p| crate::drivers::TouchPoint { x: p.x, y: p.y }))
            .map_err(|_| "Goodix touch I2C error")
    }
}
