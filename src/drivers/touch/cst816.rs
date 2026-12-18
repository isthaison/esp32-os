//! Hynitron CST816S / CST816D capacitive touch controller over I2C (LilyGO T-Display-S3 Touch).
//!
//! 7-bit I2C address: 0x15.
//! Register map:
//! - 0x02: finger count (0 or 1)
//! - 0x03: X high nibble (bits 3:0)
//! - 0x04: X low byte
//! - 0x05: Y high nibble (bits 3:0)
//! - 0x06: Y low byte
//! - 0xA7: Chip ID (0xB4=CST816S, 0xB5=CST816T, 0xB6=CST816D)

use crate::drivers::{TouchDevice, TouchPoint, i2c_bus};

pub const DEFAULT_ADDR: u8 = 0x15;
const REG_FINGER_NUM: u8 = 0x02;
const REG_CHIP_ID: u8 = 0xA7;

pub struct Cst816Touch {
    address: u8,
    landscape: bool,
    panel_w: u16,
    panel_h: u16,
    was_down: bool,
}

impl Cst816Touch {
    /// Probe the CST816 controller on `i2c_bus` after pulsing its hardware reset GPIO.
    pub fn init(
        address: u8,
        rst_gpio: u8,
        panel_w: u16,
        panel_h: u16,
    ) -> Result<Self, &'static str> {
        pulse_reset_gpio(rst_gpio);

        let mut id = [0u8; 1];
        // Note: CST816 enters sleep until touched or reset; probe CHIP_ID right after reset.
        i2c_bus::write_read(address, &[REG_CHIP_ID], &mut id)
            .map_err(|_| "CST816 not responding on I2C")?;

        Ok(Self {
            address,
            landscape: panel_w > panel_h,
            panel_w,
            panel_h,
            was_down: false,
        })
    }

    pub fn poll(&mut self) -> Result<Option<TouchPoint>, &'static str> {
        let mut buf = [0u8; 5];
        // CST816S sleeps between touches and NACKs when idle; surface active-drag NACKs as Err.
        if i2c_bus::write_read(self.address, &[REG_FINGER_NUM], &mut buf).is_err() {
            if self.was_down {
                return Err("CST816 I2C read failed");
            }
            return Ok(None);
        }
        let fingers = buf[0] & 0x0F;
        if fingers == 0 {
            self.was_down = false;
            return Ok(None);
        }
        self.was_down = true;
        let raw_x = (((buf[1] & 0x0F) as u16) << 8) | (buf[2] as u16);
        let raw_y = (((buf[3] & 0x0F) as u16) << 8) | (buf[4] as u16);

        let (x, y) = if self.landscape {
            // Portrait sensor (170x320) rotated 90° CW into 320x170 landscape.
            let lx = raw_y.min(self.panel_w.saturating_sub(1));
            let ly = self
                .panel_h
                .saturating_sub(1)
                .saturating_sub(raw_x.min(self.panel_h.saturating_sub(1)));
            (lx, ly)
        } else {
            (
                raw_x.min(self.panel_w.saturating_sub(1)),
                raw_y.min(self.panel_h.saturating_sub(1)),
            )
        };

        Ok(Some(TouchPoint { x, y }))
    }
}

impl TouchDevice for Cst816Touch {
    fn poll(&mut self) -> Result<Option<TouchPoint>, &'static str> {
        Cst816Touch::poll(self)
    }
}

fn pulse_reset_gpio(pin: u8) {
    // Drive reset low for 10ms then high for 50ms via ESP32-S3 GPIO registers.
    const GPIO_OUT_W1TS: u32 = 0x6000_4008;
    const GPIO_OUT_W1TC: u32 = 0x6000_400C;
    const GPIO_ENABLE_W1TS: u32 = 0x6000_4024;
    const GPIO_OUT1_W1TS: u32 = 0x6000_4014;
    const GPIO_OUT1_W1TC: u32 = 0x6000_4018;
    const GPIO_ENABLE1_W1TS: u32 = 0x6000_4030;

    let delay = esp_hal::delay::Delay::new();
    unsafe {
        if pin < 32 {
            let bit = 1u32 << pin;
            core::ptr::write_volatile(GPIO_ENABLE_W1TS as *mut u32, bit);
            core::ptr::write_volatile(GPIO_OUT_W1TC as *mut u32, bit);
            delay.delay_millis(10);
            core::ptr::write_volatile(GPIO_OUT_W1TS as *mut u32, bit);
        } else {
            let bit = 1u32 << (pin - 32);
            core::ptr::write_volatile(GPIO_ENABLE1_W1TS as *mut u32, bit);
            core::ptr::write_volatile(GPIO_OUT1_W1TC as *mut u32, bit);
            delay.delay_millis(10);
            core::ptr::write_volatile(GPIO_OUT1_W1TS as *mut u32, bit);
        }
    }
    delay.delay_millis(50);
}
