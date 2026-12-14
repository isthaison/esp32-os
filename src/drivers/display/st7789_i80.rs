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

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use esp_hal::delay::Delay;
use esp_hal::gpio::{DriveMode, Level, Output, OutputConfig};
use esp_hal::ledc::channel::{self, Channel, ChannelIFace};
use esp_hal::ledc::timer::{self, TimerIFace};
use esp_hal::ledc::{LSGlobalClkSource, Ledc, LowSpeed};
use esp_hal::peripherals::{
    GPIO5, GPIO6, GPIO7, GPIO8, GPIO9, GPIO15, GPIO38, GPIO39, GPIO40, GPIO41, GPIO42, GPIO45,
    GPIO46, GPIO47, GPIO48, LEDC, PSRAM,
};
use esp_hal::psram::{Psram, PsramConfig, SpiRamFreq};
use esp_hal::time::Rate;

use crate::drivers::DisplayDevice;

const WIDTH: usize = 320;
const HEIGHT: usize = 170;

const PIN_PWR: u8 = 15;
const PIN_CS: u8 = 6;
const PIN_DC: u8 = 7;
const PIN_WR: u8 = 8;
const PIN_RD: u8 = 9;
const PIN_RST: u8 = 5;

const GPIO_OUT_W1TS: *mut u32 = 0x6000_4008 as *mut u32;
const GPIO_OUT_W1TC: *mut u32 = 0x6000_400C as *mut u32;
const GPIO_OUT1_W1TS: *mut u32 = 0x6000_4014 as *mut u32;
const GPIO_OUT1_W1TC: *mut u32 = 0x6000_4018 as *mut u32;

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
    backlight_enabled: bool,
    _ledc: Ledc<'static>,
    backlight_pwm: Channel<'static, LowSpeed>,
}

// SAFETY: This display exclusively owns its LEDC channel and is only moved to the GUI task.
unsafe impl Send for St7789I80Display {}

impl St7789I80Display {
    pub fn init(psram_periph: PSRAM<'static>) -> Result<Self, &'static str> {
        // Initialise 8 MiB Octal PSRAM first so framebuffer & GUI allocations have plenty of RAM.
        let psram = Psram::new(
            psram_periph,
            PsramConfig {
                ram_frequency: SpiRamFreq::Freq80m,
                ..PsramConfig::default()
            },
        );
        let (raw, size) = psram.raw_parts();
        if size > 0 {
            crate::kernel::heap::register_psram(raw as usize, size, 0);
            crate::kprintln!(
                "psram: {} KiB mapped at {:#010x}",
                size / 1024,
                raw as usize
            );
        }

        // Configure IO_MUX + GPIO Matrix properly via esp-hal (critical for JTAG pins GPIO39..42!).
        let cfg = OutputConfig::default();
        unsafe {
            core::mem::forget(Output::new(GPIO15::steal(), Level::High, cfg)); // PWR_ON = HIGH
            core::mem::forget(Output::new(GPIO6::steal(), Level::High, cfg)); // CS
            core::mem::forget(Output::new(GPIO7::steal(), Level::High, cfg)); // DC
            core::mem::forget(Output::new(GPIO8::steal(), Level::High, cfg)); // WR
            core::mem::forget(Output::new(GPIO9::steal(), Level::High, cfg)); // RD = HIGH
            core::mem::forget(Output::new(GPIO5::steal(), Level::High, cfg)); // RST
            core::mem::forget(Output::new(GPIO39::steal(), Level::Low, cfg)); // D0
            core::mem::forget(Output::new(GPIO40::steal(), Level::Low, cfg)); // D1
            core::mem::forget(Output::new(GPIO41::steal(), Level::Low, cfg)); // D2
            core::mem::forget(Output::new(GPIO42::steal(), Level::Low, cfg)); // D3
            core::mem::forget(Output::new(GPIO45::steal(), Level::Low, cfg)); // D4
            core::mem::forget(Output::new(GPIO46::steal(), Level::Low, cfg)); // D5
            core::mem::forget(Output::new(GPIO47::steal(), Level::Low, cfg)); // D6
            core::mem::forget(Output::new(GPIO48::steal(), Level::Low, cfg)); // D7
        }

        let delay = Delay::new();
        let _ = (PIN_PWR, PIN_RD);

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

        let mut ledc = Ledc::new(unsafe { LEDC::steal() });
        ledc.set_global_slow_clock(LSGlobalClkSource::APBClk);
        let mut timer = ledc.timer::<LowSpeed>(timer::Number::Timer0);
        timer
            .configure(timer::config::Config {
                duty: timer::config::Duty::Duty10Bit,
                clock_source: timer::LSClockSource::APBClk,
                frequency: Rate::from_khz(20),
            })
            .map_err(|_| "backlight PWM timer initialization failed")?;
        // The channel retains this timer reference for the display's lifetime.
        let timer = Box::leak(Box::new(timer));
        let mut backlight_pwm =
            ledc.channel::<LowSpeed>(channel::Number::Channel0, unsafe { GPIO38::steal() });
        backlight_pwm
            .configure(channel::config::Config {
                timer,
                duty_pct: 0,
                drive_mode: DriveMode::PushPull,
            })
            .map_err(|_| "backlight PWM channel initialization failed")?;

        Ok(Self {
            fb,
            brightness: 100,
            backlight_enabled: false,
            _ledc: ledc,
            backlight_pwm,
        })
    }

    fn apply_backlight_brightness(&self) {
        let pct = if self.backlight_enabled {
            self.brightness
        } else {
            0
        };
        if let Err(err) = self.backlight_pwm.set_duty(pct) {
            crate::kprintln!("display: backlight brightness update failed ({:?})", err);
        }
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
        self.backlight_enabled = true;
        self.apply_backlight_brightness();
    }

    fn set_brightness(&mut self, pct: u8) {
        let brightness = pct.clamp(10, 100);
        if self.brightness != brightness {
            self.brightness = brightness;
            self.apply_backlight_brightness();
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
    if val & 0x01 != 0 {
        set_mask |= 1 << (39 - 32);
    }
    if val & 0x02 != 0 {
        set_mask |= 1 << (40 - 32);
    }
    if val & 0x04 != 0 {
        set_mask |= 1 << (41 - 32);
    }
    if val & 0x08 != 0 {
        set_mask |= 1 << (42 - 32);
    }
    if val & 0x10 != 0 {
        set_mask |= 1 << (45 - 32);
    }
    if val & 0x20 != 0 {
        set_mask |= 1 << (46 - 32);
    }
    if val & 0x40 != 0 {
        set_mask |= 1 << (47 - 32);
    }
    if val & 0x80 != 0 {
        set_mask |= 1 << (48 - 32);
    }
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
