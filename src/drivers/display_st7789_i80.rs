//! ST7789V 8-bit 8080 Parallel LCD driver for LilyGO T-Display-S3 Touch (320x170 RGB565).
//!
//! Hardware pinout (LilyGO T-Display-S3):
//! - PWR_ON: GPIO15 (active-high, required on battery)
//! - BL:     GPIO38 (backlight)
//! - CS:     GPIO6
//! - DC/RS:  GPIO7
//! - WR:     GPIO8
//! - RD:     GPIO9 (held high)
//! - RST:    GPIO5
//! - D0..D7: GPIO39, 40, 41, 42, 45, 46, 47, 48

use alloc::vec;
use alloc::vec::Vec;
use esp_hal::delay::Delay;

use crate::drivers::DisplayDevice;

const WIDTH: usize = 320;
const HEIGHT: usize = 170;

const PIN_PWR: u8 = 15;
const PIN_BL: u8 = 38;
const PIN_CS: u8 = 6;
const PIN_DC: u8 = 7;
const PIN_WR: u8 = 8;
const PIN_RD: u8 = 9;
const PIN_RST: u8 = 5;
const DATA_PINS: [u8; 8] = [39, 40, 41, 42, 45, 46, 47, 48];

const GPIO_OUT_W1TS: *mut u32 = 0x6000_4008 as *mut u32;
const GPIO_OUT_W1TC: *mut u32 = 0x6000_400C as *mut u32;
const GPIO_ENABLE_W1TS: *mut u32 = 0x6000_4024 as *mut u32;
const GPIO_OUT1_W1TS: *mut u32 = 0x6000_4014 as *mut u32;
const GPIO_OUT1_W1TC: *mut u32 = 0x6000_4018 as *mut u32;
const GPIO_ENABLE1_W1TS: *mut u32 = 0x6000_4030 as *mut u32;

const DATA_MASK_HI: u32 = (1 << (39 - 32))
    | (1 << (40 - 32))
    | (1 << (41 - 32))
    | (1 << (42 - 32))
    | (1 << (45 - 32))
    | (1 << (46 - 32))
    | (1 << (47 - 32))
    | (1 << (48 - 32));

pub struct St7789I80Display {
    fb: Vec<u16>,
    brightness: u8,
}

impl St7789I80Display {
    pub fn init() -> Result<Self, &'static str> {
        let delay = Delay::new();

        // Enable all control & data GPIOs as outputs.
        for pin in [PIN_PWR, PIN_BL, PIN_CS, PIN_DC, PIN_WR, PIN_RD, PIN_RST] {
            gpio_enable(pin);
        }
        for pin in DATA_PINS {
            gpio_enable(pin);
        }

        // Power on LCD rail, keep RD high, CS high, WR high, BL off during init.
        gpio_set(PIN_PWR, true);
        gpio_set(PIN_BL, false);
        gpio_set(PIN_RD, true);
        gpio_set(PIN_CS, true);
        gpio_set(PIN_WR, true);
        gpio_set(PIN_DC, true);

        // Hardware reset pulse.
        gpio_set(PIN_RST, false);
        delay.delay_millis(20);
        gpio_set(PIN_RST, true);
        delay.delay_millis(120);

        // ST7789V initialisation sequence for 320x170 landscape (MADCTL = 0x60).
        write_cmd(0x11); // SLPOUT
        delay.delay_millis(120);
        write_cmd_data(0x36, &[0x60]); // MADCTL: MV=1, MX=1 (landscape 320x170)
        write_cmd_data(0x3A, &[0x55]); // COLMOD: 16-bit RGB565
        write_cmd(0x21); // INVON (IPS panel requires inversion)
        write_cmd(0x13); // NORON
        write_cmd(0x29); // DISPON
        delay.delay_millis(20);

        let fb = vec![0u16; WIDTH * HEIGHT];
        Ok(Self {
            fb,
            brightness: 100,
        })
    }

    fn flush_window(&self) {
        // 320x170 visible window inside 320x240 GRAM (Y offset = 35..204).
        write_cmd_data(0x2A, &[0x00, 0x00, 0x01, 0x3F]); // X: 0..319
        write_cmd_data(0x2B, &[0x00, 0x23, 0x00, 0xCC]); // Y: 35..204 (170 rows)
        write_cmd(0x2C); // RAMWR

        gpio_set(PIN_CS, false);
        gpio_set(PIN_DC, true);
        for &px in &self.fb {
            write_bus_u8((px >> 8) as u8);
            write_bus_u8((px & 0xFF) as u8);
        }
        gpio_set(PIN_CS, true);
    }
}

impl DisplayDevice for St7789I80Display {
    fn width(&self) -> usize {
        WIDTH
    }

    fn height(&self) -> usize {
        HEIGHT
    }

    fn framebuffer(&mut self) -> &mut [u16] {
        &mut self.fb
    }

    fn wait_vsync(&mut self) {}

    fn present(&mut self) {
        self.flush_window();
    }

    fn backlight_on(&mut self) {
        gpio_set(PIN_BL, true);
    }

    fn set_brightness(&mut self, pct: u8) {
        self.brightness = pct.clamp(10, 100);
        gpio_set(PIN_BL, self.brightness > 0);
    }
}

#[inline]
fn gpio_enable(pin: u8) {
    unsafe {
        if pin < 32 {
            core::ptr::write_volatile(GPIO_ENABLE_W1TS, 1u32 << pin);
        } else {
            core::ptr::write_volatile(GPIO_ENABLE1_W1TS, 1u32 << (pin - 32));
        }
    }
}

#[inline]
fn gpio_set(pin: u8, high: bool) {
    unsafe {
        if pin < 32 {
            let reg = if high { GPIO_OUT_W1TS } else { GPIO_OUT_W1TC };
            core::ptr::write_volatile(reg, 1u32 << pin);
        } else {
            let reg = if high { GPIO_OUT1_W1TS } else { GPIO_OUT1_W1TC };
            core::ptr::write_volatile(reg, 1u32 << (pin - 32));
        }
    }
}

#[inline]
fn write_bus_u8(val: u8) {
    let mut set_mask = 0u32;
    if val & 0x01 != 0 { set_mask |= 1 << (39 - 32); }
    if val & 0x02 != 0 { set_mask |= 1 << (40 - 32); }
    if val & 0x04 != 0 { set_mask |= 1 << (41 - 32); }
    if val & 0x08 != 0 { set_mask |= 1 << (42 - 32); }
    if val & 0x10 != 0 { set_mask |= 1 << (45 - 32); }
    if val & 0x20 != 0 { set_mask |= 1 << (46 - 32); }
    if val & 0x40 != 0 { set_mask |= 1 << (47 - 32); }
    if val & 0x80 != 0 { set_mask |= 1 << (48 - 32); }
    let clr_mask = DATA_MASK_HI & !set_mask;
    unsafe {
        core::ptr::write_volatile(GPIO_OUT1_W1TS, set_mask);
        core::ptr::write_volatile(GPIO_OUT1_W1TC, clr_mask);
        // Pulse WR low -> high
        core::ptr::write_volatile(GPIO_OUT_W1TC, 1u32 << PIN_WR);
        core::ptr::write_volatile(GPIO_OUT_W1TS, 1u32 << PIN_WR);
    }
}

fn write_cmd(cmd: u8) {
    gpio_set(PIN_CS, false);
    gpio_set(PIN_DC, false);
    write_bus_u8(cmd);
    gpio_set(PIN_CS, true);
}

fn write_cmd_data(cmd: u8, data: &[u8]) {
    gpio_set(PIN_CS, false);
    gpio_set(PIN_DC, false);
    write_bus_u8(cmd);
    gpio_set(PIN_DC, true);
    for &b in data {
        write_bus_u8(b);
    }
    gpio_set(PIN_CS, true);
}
