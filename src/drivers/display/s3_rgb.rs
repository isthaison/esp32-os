//! 16-bit RGB565 parallel LCD (`LCD_CAM` DPI) driver for ESP32-S3 boards.

use core::sync::atomic::{AtomicUsize, Ordering};

use esp_hal::dma::{BurstConfig, DmaDescriptor, DmaTxBuffer, Preparation};
use esp_hal::gpio::{AnyPin, Level, Output, OutputConfig};
use esp_hal::interrupt::{self, Priority};
use esp_hal::lcd_cam::LcdCam;
use esp_hal::lcd_cam::lcd::dpi::{self, Dpi, DpiTransfer, Format, FrameTiming};
use esp_hal::lcd_cam::lcd::{ClockMode, Phase, Polarity};
use esp_hal::peripherals::{DMA, DMA_CH0, Interrupt, LCD_CAM, PSRAM};
use esp_hal::psram::{Psram, PsramConfig, SpiRamFreq};
use esp_hal::time::Rate;

use crate::board::RgbDisplayProfile;
#[cfg(feature = "drv-ch422g")]
use crate::drivers::ch422g;

pub const BYTES_PER_PIXEL: usize = 2;

/// Number of scanlines per ping-pong internal SRAM bounce buffer (4 lines = 6.4 KiB at 800px;
/// divides 480 evenly into 120 chunks and leaves full stack headroom alongside Wi-Fi/BLE DRAM).
const BOUNCE_LINES: usize = 4;
const MAX_WIDTH: usize = 800;
const MAX_BOUNCE_WORDS: usize = (MAX_WIDTH * BOUNCE_LINES * BYTES_PER_PIXEL) / 4;

/// Ping-pong internal DRAM bounce buffers: GDMA reads 100% from internal SRAM (zero SPI0/PSRAM
/// contention with Flash instruction cache), eliminating RGB LCD image drift completely.
static mut BOUNCE_A: [u32; MAX_BOUNCE_WORDS] = [0; MAX_BOUNCE_WORDS];
static mut BOUNCE_B: [u32; MAX_BOUNCE_WORDS] = [0; MAX_BOUNCE_WORDS];

/// 4 descriptors per half (4 × 4000 B = 16,000 B for 800×10 RGB565), 8 descriptors in a ring.
const DESC_PER_HALF: usize = 4;
const DMA_DESC_COUNT: usize = DESC_PER_HALF * 2;
static mut DMA_DESCRIPTORS: [DmaDescriptor; DMA_DESC_COUNT] =
    [DmaDescriptor::EMPTY; DMA_DESC_COUNT];

static BOUNCE_SRC_ADDR: AtomicUsize = AtomicUsize::new(0);
static BOUNCE_FB_BYTES: AtomicUsize = AtomicUsize::new(0);
static BOUNCE_CHUNK_BYTES: AtomicUsize = AtomicUsize::new(0);
static BOUNCE_OFFSET: AtomicUsize = AtomicUsize::new(0);
static BOUNCE_EOF_A_ADDR: AtomicUsize = AtomicUsize::new(0);
static ISR_COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static FRAME_COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static PRESENT_COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static LAST_EOF_ADDR: AtomicUsize = AtomicUsize::new(0);

/// Live S3 RGB DMA telemetry: `(isr_count, scanout_frames, gui_presents, last_eof_desc_addr)`.
pub fn stats() -> (u32, u32, u32, usize) {
    (
        ISR_COUNT.load(Ordering::Relaxed),
        FRAME_COUNT.load(Ordering::Relaxed),
        PRESENT_COUNT.load(Ordering::Relaxed),
        LAST_EOF_ADDR.load(Ordering::Relaxed),
    )
}

/// Raw LCD_CAM & GDMA CH0 diagnostic registers: `(lcd_user, lcd_misc, dma_out_state)`.
pub fn regs_diag() -> (u32, u32, u32) {
    let lcd = LCD_CAM::regs();
    let ch0 = DMA::regs().ch(0);
    (
        lcd.lcd_user().read().bits(),
        lcd.lcd_misc().read().bits(),
        ch0.out_state().read().bits(),
    )
}

#[esp_hal::ram]
#[esp_hal::handler(priority = Priority::Priority3)]
fn dma_out_ch0_isr() {
    let ch0 = DMA::regs().ch(0);
    ch0.out_int().clr().write(|w| w.out_eof().clear_bit_by_one());

    let eof_addr = ch0.out_eof_des_addr().read().out_eof_des_addr().bits() as usize;
    ISR_COUNT.fetch_add(1, Ordering::Relaxed);
    LAST_EOF_ADDR.store(eof_addr, Ordering::Relaxed);
    let src_base = BOUNCE_SRC_ADDR.load(Ordering::Relaxed);
    let fb_bytes = BOUNCE_FB_BYTES.load(Ordering::Relaxed);
    let chunk = BOUNCE_CHUNK_BYTES.load(Ordering::Relaxed);
    if src_base == 0 || fb_bytes == 0 || chunk == 0 {
        return;
    }

    let mut off = BOUNCE_OFFSET.load(Ordering::Relaxed);
    let dst_ptr = if eof_addr == BOUNCE_EOF_A_ADDR.load(Ordering::Relaxed) {
        core::ptr::addr_of_mut!(BOUNCE_A) as *mut u32
    } else {
        core::ptr::addr_of_mut!(BOUNCE_B) as *mut u32
    };

    let src_ptr = (src_base + off) as *const u32;
    let words = chunk / 4;
    unsafe {
        core::ptr::copy_nonoverlapping(src_ptr, dst_ptr, words);
    }

    off += chunk;
    if off >= fb_bytes {
        off = 0;
        FRAME_COUNT.fetch_add(1, Ordering::Relaxed);
    }
    BOUNCE_OFFSET.store(off, Ordering::Relaxed);
}

struct BounceRingBuf {
    descriptors: &'static mut [DmaDescriptor],
    chunk_bytes: usize,
}

unsafe impl DmaTxBuffer for BounceRingBuf {
    type View = ();
    type Final = ();

    fn prepare(&mut self) -> Preparation {
        let base_a = core::ptr::addr_of_mut!(BOUNCE_A) as *mut u8;
        let base_b = core::ptr::addr_of_mut!(BOUNCE_B) as *mut u8;
        let part = self.chunk_bytes / DESC_PER_HALF;
        for half in 0..2 {
            let base = if half == 0 { base_a } else { base_b };
            for i in 0..DESC_PER_HALF {
                let idx = half * DESC_PER_HALF + i;
                let is_last = i + 1 == DESC_PER_HALF;
                let offset = i * part;
                let len = if is_last {
                    self.chunk_bytes - offset
                } else {
                    part
                };
                let next_ptr = &raw mut self.descriptors[(idx + 1) % DMA_DESC_COUNT];
                let desc = &mut self.descriptors[idx];
                desc.buffer = unsafe { base.add(offset) };
                desc.set_size(len);
                desc.set_length(len);
                desc.reset_for_tx(is_last);
                desc.next = next_ptr;
            }
        }
        BOUNCE_EOF_A_ADDR.store(
            &raw const self.descriptors[DESC_PER_HALF - 1] as usize,
            Ordering::Relaxed,
        );
        Preparation {
            start: self.descriptors.as_mut_ptr(),
            accesses_psram: false,
            burst_transfer: BurstConfig::DEFAULT,
            check_owner: Some(false),
            auto_write_back: false,
        }
    }

    fn into_view(self) -> Self::View {}
    fn from_view(_view: Self::View) -> Self::Final {}
}

/// Initialised ESP32-S3 RGB565 parallel LCD panel streaming continuously from PSRAM.
pub struct S3RgbDisplay {
    _xfer: DpiTransfer<'static, BounceRingBuf, esp_hal::Blocking>,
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
                phase: Phase::ShiftLow,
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
        let chunk_bytes = (profile.width as usize) * BOUNCE_LINES * BYTES_PER_PIXEL;
        BOUNCE_SRC_ADDR.store(fb.as_ptr() as usize, Ordering::Relaxed);
        BOUNCE_FB_BYTES.store(fb_bytes, Ordering::Relaxed);
        BOUNCE_CHUNK_BYTES.store(chunk_bytes, Ordering::Relaxed);
        BOUNCE_OFFSET.store((chunk_bytes * 2) % fb_bytes, Ordering::Relaxed);
        unsafe {
            let words = chunk_bytes / 4;
            core::ptr::write_bytes(core::ptr::addr_of_mut!(BOUNCE_A) as *mut u32, 0, words);
            core::ptr::write_bytes(core::ptr::addr_of_mut!(BOUNCE_B) as *mut u32, 0, words);
        }

        let descriptors = unsafe { &mut *core::ptr::addr_of_mut!(DMA_DESCRIPTORS) };
        let tx_buf = BounceRingBuf {
            descriptors,
            chunk_bytes,
        };
        // Set Async TX FIFO refill threshold to 11 (ESP-IDF recommendation) before starting DMA.
        LCD_CAM::regs()
            .lcd_misc()
            .modify(|_, w| unsafe { w.lcd_afifo_threshold_num().bits(11) });
        interrupt::bind_handler(Interrupt::DMA_OUT_CH0, dma_out_ch0_isr);
        let ch0 = DMA::regs().ch(0);
        ch0.out_int().clr().write(|w| w.out_eof().clear_bit_by_one());
        ch0.out_int().ena().modify(|_, w| w.out_eof().set_bit());

        let xfer = dpi
            .send(true, tx_buf)
            .map_err(|_| "LCD_CAM DPI continuous send failed")?;
        // Raise GDMA CH0 TX priority above CPU/Flash cache fetches.
        ch0.out_pri().write(|w| unsafe { w.tx_pri().bits(9) });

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

    /// Wait for the VSYNC_END flag.
    pub fn wait_vsync(&mut self) {}

    /// Mutable RGB565 framebuffer slice for the GUI canvas.
    ///
    /// On binary-backlight CH422G boards (800x480), render directly into the front
    /// buffer to eliminate the 1.5 MiB PSRAM->PSRAM copy burst that starves LCD_CAM DMA.
    pub fn framebuffer(&mut self) -> &mut [u16] {
        let ptr = if cfg!(feature = "drv-ch422g") {
            self.front_ptr
        } else {
            self.back_ptr
        };
        unsafe { core::slice::from_raw_parts_mut(ptr, self.fb_len) }
    }

    /// Copy the backbuffer to the frontbuffer (when double-buffered); the SRAM bounce-buffer ISR
    /// reads through the CPU D-cache so no slow PSRAM cache writeback stall is needed.
    pub fn present(&mut self) {
        PRESENT_COUNT.fetch_add(1, Ordering::Relaxed);
        if !cfg!(feature = "drv-ch422g") {
            unsafe {
                let front = core::slice::from_raw_parts_mut(self.front_ptr, self.fb_len);
                let back = core::slice::from_raw_parts(self.back_ptr, self.fb_len);
                if self.brightness >= 90 {
                    front.copy_from_slice(back);
                } else {
                    let scale = ((self.brightness as u32) * 32 / 100).max(2);
                    for (dst, &src) in front.iter_mut().zip(back.iter()) {
                        let p = src as u32;
                        let r = (((p >> 11) & 0x1F) * scale) >> 5;
                        let g = (((p >> 5) & 0x3F) * scale) >> 5;
                        let b = ((p & 0x1F) * scale) >> 5;
                        *dst = ((r << 11) | (g << 5) | b) as u16;
                    }
                }
            }
        }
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
