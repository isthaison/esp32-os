//! 16-bit RGB565 parallel LCD (`LCD_CAM` DPI) driver for the Waveshare ESP32-S3-Touch-LCD-4.3.

use esp_hal::dma::{DmaDescriptor, DmaTxBuf};
use esp_hal::gpio::{AnyPin, Level};
use esp_hal::lcd_cam::lcd::dpi::{self, Dpi, Format, FrameTiming};
use esp_hal::lcd_cam::lcd::{ClockMode, Phase, Polarity};
use esp_hal::lcd_cam::LcdCam;
use esp_hal::peripherals::{DMA_CH0, LCD_CAM, PSRAM};
use esp_hal::psram::{Psram, PsramConfig};
use esp_hal::time::Rate;

use crate::board::RgbDisplayProfile;
use crate::drivers::ch422g;

pub const WIDTH: usize = 800;
pub const HEIGHT: usize = 480;
pub const BYTES_PER_PIXEL: usize = 2;
pub const FRAMEBUFFER_BYTES: usize = WIDTH * HEIGHT * BYTES_PER_PIXEL;

/// Initialised Waveshare 4.3" 800x480 RGB565 panel.
pub struct S3RgbDisplay {
    dpi: Dpi<'static, esp_hal::Blocking>,
    fb: &'static mut [u8],
}

impl S3RgbDisplay {
    pub fn init(
        psram: PSRAM<'static>,
        lcd_cam: LCD_CAM<'static>,
        dma_ch0: DMA_CH0<'static>,
        profile: RgbDisplayProfile,
    ) -> Result<Self, &'static str> {
        // Allocate one 800x480 RGB565 framebuffer (768 KiB) in Octal PSRAM.
        let psram = Psram::new(psram, PsramConfig::default());
        let (raw, size) = psram.raw_parts();
        if size < FRAMEBUFFER_BYTES {
            return Err("PSRAM too small for 800x480 RGB565 framebuffer");
        }
        let fb = unsafe { core::slice::from_raw_parts_mut(raw, FRAMEBUFFER_BYTES) };
        fb.fill(0);

        let lcd_cam = LcdCam::new(lcd_cam);
        let config = dpi::Config::default()
            .with_frequency(Rate::from_mhz(profile.pclk_mhz))
            .with_clock_mode(ClockMode {
                polarity: Polarity::IdleLow,
                phase: Phase::ShiftLow,
            })
            .with_format(Format {
                enable_2byte_mode: true,
                ..Default::default()
            })
            .with_timing(FrameTiming {
                horizontal_active_width: profile.width as usize,
                horizontal_total_width: (profile.width + profile.hsw + profile.hbp + profile.hfp) as usize,
                horizontal_blank_front_porch: profile.hfp as usize,
                vertical_active_height: profile.height as usize,
                vertical_total_height: (profile.height + profile.vsw + profile.vbp + profile.vfp) as usize,
                vertical_blank_front_porch: profile.vfp as usize,
                hsync_width: profile.hsw as usize,
                vsync_width: profile.vsw as usize,
                hsync_position: 0,
            })
            .with_vsync_idle_level(Level::High)
            .with_hsync_idle_level(Level::High)
            .with_de_idle_level(Level::Low)
            .with_disable_black_region(false);

        let d = profile.data;
        let dpi = Dpi::new(lcd_cam.lcd, dma_ch0, config)
            .map_err(|_| "LCD_CAM DPI init failed")?
            .with_vsync(unsafe { AnyPin::steal(profile.vsync) })
            .with_hsync(unsafe { AnyPin::steal(profile.hsync) })
            .with_de(unsafe { AnyPin::steal(profile.de) })
            .with_pclk(unsafe { AnyPin::steal(profile.pclk) })
            .with_data0(unsafe { AnyPin::steal(d[0]) })
            .with_data1(unsafe { AnyPin::steal(d[1]) })
            .with_data2(unsafe { AnyPin::steal(d[2]) })
            .with_data3(unsafe { AnyPin::steal(d[3]) })
            .with_data4(unsafe { AnyPin::steal(d[4]) })
            .with_data5(unsafe { AnyPin::steal(d[5]) })
            .with_data6(unsafe { AnyPin::steal(d[6]) })
            .with_data7(unsafe { AnyPin::steal(d[7]) })
            .with_data8(unsafe { AnyPin::steal(d[8]) })
            .with_data9(unsafe { AnyPin::steal(d[9]) })
            .with_data10(unsafe { AnyPin::steal(d[10]) })
            .with_data11(unsafe { AnyPin::steal(d[11]) })
            .with_data12(unsafe { AnyPin::steal(d[12]) })
            .with_data13(unsafe { AnyPin::steal(d[13]) })
            .with_data14(unsafe { AnyPin::steal(d[14]) })
            .with_data15(unsafe { AnyPin::steal(d[15]) });

        let _ = ch422g::set_backlight(true);

        Ok(Self { dpi, fb })
    }

    pub fn framebuffer_mut(&mut self) -> &mut [u8] {
        self.fb
    }

    /// Push one frame from PSRAM over LCD_CAM DMA.
    pub fn send_frame(mut self, descriptors: &'static mut [DmaDescriptor]) -> Result<Self, &'static str> {
        let tx_buf = DmaTxBuf::new(descriptors, self.fb).map_err(|_| "RGB DMA buffer failed")?;
        match self.dpi.send(false, tx_buf) {
            Ok(xfer) => {
                let (res, dpi, _buf) = xfer.wait();
                self.dpi = dpi;
                if res.is_err() {
                    return Err("LCD_CAM DPI DMA transfer error");
                }
                Ok(self)
            }
            Err((_, dpi, _)) => {
                self.dpi = dpi;
                Err("LCD_CAM DPI send failed")
            }
        }
    }
}
