//! SPI-attached ST7789 / ILI9342C RGB565 LCD driver (ESP32-S3-BOX-3 class).
//!
//! The panel is driven with a 4-wire SPI link (SCLK/MOSI/CS/DC). Pixel data is
//! streamed straight out of the kernel framebuffer in small chunks, so the
//! driver does not need a second full-size DMA staging buffer. The backlight is
//! a plain LEDC PWM channel, which keeps `set_brightness` working the same way
//! as on the other panels.
//!
//! Wiring is described by [`SpiDisplayProfile`] in the board manifest:
//! - ESP32-S3-BOX-3: SCLK 7, MOSI 6, CS 5, DC 4, RST 48, BL 47 (ILI9342C).

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use esp_hal::delay::Delay;
use esp_hal::gpio::{AnyPin, DriveMode, Level, Output, OutputConfig};
use esp_hal::ledc::channel::{Channel, ChannelIFace};
use esp_hal::ledc::timer::{self, TimerIFace};
use esp_hal::ledc::{LSGlobalClkSource, Ledc, LowSpeed};
use esp_hal::peripherals::{LEDC, PSRAM, SPI3};
use esp_hal::psram::{Psram, PsramConfig, SpiRamFreq};
use esp_hal::spi::Mode;
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_hal::time::Rate;

use crate::boards::{SpiDisplayProfile, SpiPanelKind};
use crate::drivers::DisplayDevice;

const CHUNK_PIXELS: usize = 512;

pub struct St7789SpiDisplay {
    fb: Vec<u16>,
    width: usize,
    height: usize,
    panel: SpiPanelKind,
    spi: Spi<'static, esp_hal::Blocking>,
    cs: Output<'static>,
    dc: Output<'static>,
    brightness: u8,
    backlight_enabled: bool,
    _ledc: Ledc<'static>,
    backlight_pwm: Channel<'static, LowSpeed>,
}

// SAFETY: the display owns its SPI peripheral, GPIOs and LEDC channel, and is
// only moved to the single GUI task.
unsafe impl Send for St7789SpiDisplay {}

impl St7789SpiDisplay {
    /// Initialise PSRAM, the SPI bus, panel controller and backlight PWM.
    pub fn init(
        profile: SpiDisplayProfile,
        psram_periph: PSRAM<'static>,
        spi_periph: SPI3<'static>,
    ) -> Result<Self, &'static str> {
        // 8 MiB Octal PSRAM first, so the framebuffer and GUI allocations land
        // in external RAM.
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

        let cfg = OutputConfig::default();
        let cs = Output::new(unsafe { AnyPin::steal(profile.cs) }, Level::High, cfg);
        let dc = Output::new(unsafe { AnyPin::steal(profile.dc) }, Level::Low, cfg);

        // Hardware reset pulse. The ESP32-S3-BOX-3 panel reset is active-high,
        // while most ST7789 modules are active-low.
        let mut rst = Output::new(
            unsafe { AnyPin::steal(profile.reset) },
            if profile.reset_active_high {
                Level::Low
            } else {
                Level::High
            },
            cfg,
        );
        let delay = Delay::new();
        if profile.reset_active_high {
            rst.set_high();
            delay.delay_millis(20);
            rst.set_low();
        } else {
            rst.set_low();
            delay.delay_millis(20);
            rst.set_high();
        }
        delay.delay_millis(120);
        drop(rst);

        let spi_cfg = SpiConfig::default()
            .with_frequency(Rate::from_mhz(profile.spi_mhz))
            .with_mode(Mode::_0);
        let spi = Spi::new(spi_periph, spi_cfg)
            .map_err(|_| "SPI3 init failed")?
            .with_sck(unsafe { AnyPin::steal(profile.sclk) })
            .with_mosi(unsafe { AnyPin::steal(profile.mosi) });

        // Backlight PWM (20 kHz, 10-bit duty).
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
        let timer = Box::leak(Box::new(timer));
        let mut backlight_pwm = ledc
            .channel::<LowSpeed>(esp_hal::ledc::channel::Number::Channel0, unsafe {
                AnyPin::steal(profile.backlight)
            });
        backlight_pwm
            .configure(esp_hal::ledc::channel::config::Config {
                timer,
                duty_pct: 0,
                drive_mode: DriveMode::PushPull,
            })
            .map_err(|_| "backlight PWM channel initialization failed")?;

        let mut this = Self {
            fb: vec![0u16; usize::from(profile.width) * usize::from(profile.height)],
            width: usize::from(profile.width),
            height: usize::from(profile.height),
            panel: profile.panel,
            spi,
            cs,
            dc,
            brightness: 100,
            backlight_enabled: false,
            _ledc: ledc,
            backlight_pwm,
        };

        this.panel_init()?;
        this.cs.set_high();
        this.dc.set_low();
        Ok(this)
    }

    fn panel_init(&mut self) -> Result<(), &'static str> {
        let delay = Delay::new();
        // Software reset first, then controller-specific power/gamma setup.
        self.write_cmd(0x01)?;
        delay.delay_millis(150);

        match self.panel {
            SpiPanelKind::St7789 => {
                self.write_cmd(0x11)?; // SLPOUT
                delay.delay_millis(120);
                self.write_cmd_data(0x36, &[0x60])?; // MADCTL: MX|MV landscape
                self.write_cmd_data(0x3A, &[0x55])?; // COLMOD: RGB565
                self.write_cmd(0x21)?; // INVON (IPS panels)
                self.write_cmd(0x13)?; // NORON
                self.write_cmd(0x29)?; // DISPON
                delay.delay_millis(20);
            }
            SpiPanelKind::Ili9342 => {
                // Espressif ESP32-S3-BOX-3 vendor sequence (esp-bsp
                // `vendor_specific_init`), followed by mirror X/Y (MADCTL
                // 0x08 | 0xC0 = 0xC8).
                self.write_cmd_data(0xC8, &[0xFF, 0x93, 0x42])?;
                self.write_cmd_data(0xC0, &[0x0E, 0x0E])?; // Power control 1
                self.write_cmd_data(0xC5, &[0xD0])?; // VCOM
                self.write_cmd_data(0xC1, &[0x02])?; // Power control 2
                self.write_cmd_data(0xB4, &[0x02])?; // Display inversion off
                self.write_cmd_data(
                    0xE0,
                    &[
                        0x00, 0x03, 0x08, 0x06, 0x13, 0x09, 0x39, 0x39, 0x48, 0x02, 0x0A, 0x08,
                        0x17, 0x17, 0x0F,
                    ],
                )?;
                self.write_cmd_data(
                    0xE1,
                    &[
                        0x00, 0x28, 0x29, 0x01, 0x0D, 0x03, 0x3F, 0x33, 0x52, 0x04, 0x0F, 0x0E,
                        0x37, 0x38, 0x0F,
                    ],
                )?;
                self.write_cmd_data(0xB1, &[0x00, 0x1B])?; // Frame rate
                self.write_cmd_data(0x36, &[0xC8])?; // MADCTL: MX|MY|BGR
                self.write_cmd_data(0x3A, &[0x55])?; // COLMOD: RGB565
                self.write_cmd_data(0xB7, &[0x06])?;
                self.write_cmd(0x11)?; // SLPOUT
                delay.delay_millis(128);
                self.write_cmd(0x29)?; // DISPON
                delay.delay_millis(128);
            }
        }
        Ok(())
    }

    fn write_cmd(&mut self, cmd: u8) -> Result<(), &'static str> {
        self.cs.set_low();
        self.dc.set_low();
        let res = self
            .spi
            .write(&[cmd])
            .map_err(|_| "SPI command write failed");
        self.cs.set_high();
        res
    }

    fn write_cmd_data(&mut self, cmd: u8, data: &[u8]) -> Result<(), &'static str> {
        self.cs.set_low();
        self.dc.set_low();
        if self.spi.write(&[cmd]).is_err() {
            self.cs.set_high();
            return Err("SPI command write failed");
        }
        self.dc.set_high();
        let res = self.spi.write(data).map_err(|_| "SPI data write failed");
        self.cs.set_high();
        res
    }

    fn set_window(&mut self, x0: u16, y0: u16, x1: u16, y1: u16) -> Result<(), &'static str> {
        self.write_cmd_data(
            0x2A,
            &[(x0 >> 8) as u8, x0 as u8, (x1 >> 8) as u8, x1 as u8],
        )?;
        self.write_cmd_data(
            0x2B,
            &[(y0 >> 8) as u8, y0 as u8, (y1 >> 8) as u8, y1 as u8],
        )?;
        self.write_cmd(0x2C) // RAMWR
    }

    fn flush(&mut self) {
        if self
            .set_window(0, 0, self.width as u16 - 1, self.height as u16 - 1)
            .is_err()
        {
            return;
        }
        self.cs.set_low();
        self.dc.set_high();
        let mut buf = [0u8; CHUNK_PIXELS * 2];
        for chunk in self.fb.chunks(CHUNK_PIXELS) {
            for (i, &px) in chunk.iter().enumerate() {
                buf[i * 2] = (px >> 8) as u8;
                buf[i * 2 + 1] = px as u8;
            }
            if self.spi.write(&buf[..chunk.len() * 2]).is_err() {
                break;
            }
        }
        self.cs.set_high();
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
}

impl DisplayDevice for St7789SpiDisplay {
    fn width(&self) -> usize {
        self.width
    }

    fn height(&self) -> usize {
        self.height
    }

    fn framebuffer(&mut self) -> &mut [u16] {
        &mut self.fb
    }

    fn wait_vsync(&mut self) {}

    fn present(&mut self) {
        self.flush();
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
