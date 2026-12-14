//! 16-bit RGB565 parallel LCD (`LCD_CAM` DPI) driver for ESP32-S3 boards.

use esp_hal::dma::{BurstConfig, DmaDescriptor, DmaTxBuffer, ExternalBurstConfig, Preparation};
use esp_hal::gpio::{AnyPin, Level, Output, OutputConfig};
use esp_hal::lcd_cam::LcdCam;
use esp_hal::lcd_cam::lcd::dpi::{self, Dpi, DpiTransfer, Format, FrameTiming};
use esp_hal::lcd_cam::lcd::{ClockMode, Phase, Polarity};
use esp_hal::peripherals::{DMA_CH0, LCD_CAM, PSRAM};
use esp_hal::psram::{Psram, PsramConfig, SpiRamFreq};
use esp_hal::time::Rate;

use crate::board::RgbDisplayProfile;
#[cfg(feature = "drv-ch422g")]
use crate::drivers::ch422g;

pub const BYTES_PER_PIXEL: usize = 2;

/// Number of DMA descriptors needed for an 800x480 RGB565 frame (768 KiB / 4092 B = 188).
const DMA_DESC_COUNT: usize = 200;
static mut DMA_DESCRIPTORS: [DmaDescriptor; DMA_DESC_COUNT] =
    [DmaDescriptor::EMPTY; DMA_DESC_COUNT];

const DMA_CHUNK_SIZE: usize = 4032;

struct PsramFrameBuf {
    descriptors: &'static mut [DmaDescriptor],
    fb: &'static mut [u8],
}

unsafe impl DmaTxBuffer for PsramFrameBuf {
    type View = ();
    type Final = ();

    fn prepare(&mut self) -> Preparation {
        let count = self.fb.len().div_ceil(DMA_CHUNK_SIZE);
        for i in 0..count {
            let offset = i * DMA_CHUNK_SIZE;
            let len = (self.fb.len() - offset).min(DMA_CHUNK_SIZE);
            let is_last = i + 1 == count;
            let next_ptr = &raw mut self.descriptors[(i + 1) % count];
            let desc = &mut self.descriptors[i];
            desc.buffer = unsafe { self.fb.as_mut_ptr().add(offset) };
            desc.set_size(len);
            desc.set_length(len);
            desc.reset_for_tx(is_last);
            desc.next = next_ptr;
        }
        Preparation {
            start: self.descriptors.as_mut_ptr(),
            accesses_psram: true,
            burst_transfer: BurstConfig {
                external_memory: ExternalBurstConfig::Size64,
                ..BurstConfig::DEFAULT
            },
            check_owner: Some(false),
            auto_write_back: false,
        }
    }

    fn into_view(self) -> Self::View {}
    fn from_view(_view: Self::View) -> Self::Final {}
}

/// Initialised ESP32-S3 RGB565 parallel LCD panel streaming continuously from PSRAM.
pub struct S3RgbDisplay {
    _xfer: DpiTransfer<'static, PsramFrameBuf, esp_hal::Blocking>,
    front_ptr: *mut u16,
    back_ptr: *mut u16,
    fb_len: usize,
    width: usize,
    height: usize,
    brightness: u8,
    backlight: Option<Output<'static>>,
}

// SAFETY: only touched by the single cooperative GUI task.
unsafe impl Send for S3RgbDisplay {}

impl S3RgbDisplay {
    pub fn init(
        psram: PSRAM<'static>,
        lcd_cam: LCD_CAM<'static>,
        dma_ch0: DMA_CH0<'static>,
        profile: RgbDisplayProfile,
    ) -> Result<Self, &'static str> {
        let fb_bytes = (profile.width as usize) * (profile.height as usize) * BYTES_PER_PIXEL;
        let psram = Psram::new(
            psram,
            PsramConfig {
                ram_frequency: SpiRamFreq::Freq80m,
                ..PsramConfig::default()
            },
        );
        let (raw, size) = psram.raw_parts();
        if size < fb_bytes * 2 {
            return Err("PSRAM too small for double-buffered RGB565 framebuffers");
        }
        let fb = unsafe { core::slice::from_raw_parts_mut(raw, fb_bytes) };
        let back_fb = unsafe { core::slice::from_raw_parts_mut(raw.add(fb_bytes), fb_bytes) };
        fb.fill(0);
        back_fb.fill(0);
        writeback_dcache(raw as u32, (fb_bytes * 2) as u32);
        crate::kernel::heap::register_psram(raw as usize, size, fb_bytes * 2);
        kprintln!(
            "psram: {} KiB mapped at {:#010x}",
            size / 1024,
            raw as usize
        );

        let lcd_cam = LcdCam::new(lcd_cam);
        let config = dpi::Config::default()
            .with_frequency(Rate::from_mhz(profile.pclk_mhz))
            .with_clock_mode(ClockMode {
                polarity: Polarity::IdleLow,
                // ST7262 / Waveshare 4.3" samples RGB data on falling PCLK edge (pclk_active_neg = 1).
                phase: Phase::ShiftHigh,
            })
            .with_format(Format {
                enable_2byte_mode: true,
                ..Default::default()
            })
            .with_timing(FrameTiming {
                horizontal_active_width: profile.width as usize,
                horizontal_total_width: (profile.width + profile.hsw + profile.hbp + profile.hfp)
                    as usize,
                horizontal_blank_front_porch: (profile.hsw + profile.hbp) as usize,
                vertical_active_height: profile.height as usize,
                vertical_total_height: (profile.height + profile.vsw + profile.vbp + profile.vfp)
                    as usize,
                vertical_blank_front_porch: (profile.vsw + profile.vbp) as usize,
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

        let front_ptr = fb.as_mut_ptr() as *mut u16;
        let back_ptr = back_fb.as_mut_ptr() as *mut u16;
        let fb_len = fb.len() / BYTES_PER_PIXEL;
        let descriptors = unsafe { &mut *core::ptr::addr_of_mut!(DMA_DESCRIPTORS) };
        let tx_buf = PsramFrameBuf { descriptors, fb };
        // Match ESP-IDF `lcd_ll_enable_output_always_on(dev, true)` for continuous RGB output.
        LCD_CAM::regs()
            .lcd_user()
            .modify(|_, w| w.lcd_always_out_en().set_bit());
        let xfer = dpi
            .send(true, tx_buf)
            .map_err(|_| "LCD_CAM DPI continuous send failed")?;

        let backlight = profile.backlight.map(|pin| {
            Output::new(
                unsafe { AnyPin::steal(pin) },
                Level::Low,
                OutputConfig::default(),
            )
        });

        Ok(Self {
            _xfer: xfer,
            front_ptr,
            back_ptr,
            fb_len,
            width: profile.width as usize,
            height: profile.height as usize,
            brightness: 100,
            backlight,
        })
    }

    /// Wait for the hardware LCD VSYNC_END edge (bounded to 40ms so it never stalls).
    pub fn wait_vsync(&mut self) {
        let lcd = LCD_CAM::regs();
        lcd.lc_dma_int_clr().write(|w| w.lcd_vsync_int_clr().set_bit());
        let deadline = crate::kernel::time::millis().saturating_add(40);
        while lcd.lc_dma_int_raw().read().lcd_vsync_int_raw().bit_is_clear() {
            if crate::kernel::time::millis() >= deadline {
                break;
            }
            core::hint::spin_loop();
        }
        lcd.lc_dma_int_clr().write(|w| w.lcd_vsync_int_clr().set_bit());
    }

    /// Mutable RGB565 backbuffer slice for the GUI canvas (never torn by DMA).
    pub fn framebuffer(&mut self) -> &mut [u16] {
        // SAFETY: `back_ptr` points to `fb_len` u16 pixels in PSRAM, accessed only by the GUI task.
        unsafe { core::slice::from_raw_parts_mut(self.back_ptr, self.fb_len) }
    }

    /// Present the backbuffer to the LCD DMA without starving Octal PSRAM bandwidth.
    ///
    /// At 100% brightness uses a zero-copy VSYNC descriptor swap (~5 us, zero PSRAM copy!).
    /// Below 100% brightness scales into the frontbuffer and flushes D-cache.
    pub fn present(&mut self) {
        let fb_bytes = self.fb_len * BYTES_PER_PIXEL;
        if self.brightness >= 100 {
            writeback_dcache(self.back_ptr as u32, fb_bytes as u32);
            self.wait_vsync();
            core::mem::swap(&mut self.front_ptr, &mut self.back_ptr);
            let new_front = self.front_ptr as *mut u8;
            let count = fb_bytes.div_ceil(DMA_CHUNK_SIZE);
            unsafe {
                let descs = &mut *core::ptr::addr_of_mut!(DMA_DESCRIPTORS);
                for i in 0..count {
                    descs[i].buffer = new_front.add(i * DMA_CHUNK_SIZE);
                }
            }
            return;
        }
        unsafe {
            let front = core::slice::from_raw_parts_mut(self.front_ptr, self.fb_len);
            let back = core::slice::from_raw_parts(self.back_ptr, self.fb_len);
            let scale = ((self.brightness as u32) * 32 / 100).max(2);
            for (dst, &src) in front.iter_mut().zip(back.iter()) {
                let p = src as u32;
                let r = (((p >> 11) & 0x1F) * scale) >> 5;
                let g = (((p >> 5) & 0x3F) * scale) >> 5;
                let b = ((p & 0x1F) * scale) >> 5;
                *dst = ((r << 11) | (g << 5) | b) as u16;
            }
        }
        writeback_dcache(self.front_ptr as u32, fb_bytes as u32);
    }

    pub fn set_brightness(&mut self, pct: u8) {
        self.brightness = pct.clamp(10, 100);
    }

    /// Switch the panel backlight on after the first frame is drawn.
    pub fn backlight_on(&mut self) {
        if let Some(backlight) = self.backlight.as_mut() {
            backlight.set_high();
        }
        #[cfg(feature = "drv-ch422g")]
        let _ = ch422g::set_backlight(true);
    }
}

impl crate::drivers::DisplayDevice for S3RgbDisplay {
    fn width(&self) -> usize {
        self.width
    }

    fn height(&self) -> usize {
        self.height
    }

    fn wait_vsync(&mut self) {
        S3RgbDisplay::wait_vsync(self);
    }

    fn framebuffer(&mut self) -> &mut [u16] {
        S3RgbDisplay::framebuffer(self)
    }

    fn present(&mut self) {
        S3RgbDisplay::present(self);
    }

    fn backlight_on(&mut self) {
        S3RgbDisplay::backlight_on(self);
    }

    fn set_brightness(&mut self, pct: u8) {
        S3RgbDisplay::set_brightness(self, pct);
    }
}

fn writeback_dcache(addr: u32, size: u32) {
    unsafe extern "C" {
        fn rom_Cache_WriteBack_Addr(addr: u32, size: u32);
        fn Cache_Suspend_DCache_Autoload() -> u32;
        fn Cache_Resume_DCache_Autoload(value: u32);
    }
    // SAFETY: flushes the PSRAM framebuffer range from CPU D-cache to PSRAM.
    unsafe {
        let autoload = Cache_Suspend_DCache_Autoload();
        rom_Cache_WriteBack_Addr(addr, size);
        Cache_Resume_DCache_Autoload(autoload);
    }
}
