//! MIPI-DSI display driver for the ESP32-P4-Function-EV-Board.
//!
//! The board ships with a 7" 1024x600 panel driven by an EK79007 controller
//! over a two-lane MIPI-DSI link. Bringing it up takes four steps:
//!
//! 1. pulse the panel reset line,
//! 2. send the vendor init sequence over the DBI (command) interface,
//! 3. carve two RGB565 frame buffers out of PSRAM (they do not fit in SRAM),
//! 4. start the DSI host in DPI (video) mode so the VDMA streams frames
//!    forever without CPU involvement.
//!
//! After [`Display::init`] returns, the GUI only has to draw into
//! [`Display::framebuffer`] and call [`Display::present`].
//!
//! Only the ESP32-P4 has a MIPI-DSI host; the whole module is compiled for
//! that chip only.

use esp_hal::clock::ll::{MipiDsiPhyPllRefclkConfig, MipiDsiPhyPllRefclkSclk};
use esp_hal::delay::Delay;
use esp_hal::gpio::{AnyPin, Level, Output, OutputConfig};
use esp_hal::mipi_dsi::dpi::{ColorFormat, DpiClockSource, DpiConfig, DsiDpi, FrameTiming};
use esp_hal::mipi_dsi::{Config as DsiConfig, DataLanes, MipiDsi};
use esp_hal::peripherals::{MIPI_DSI, PSRAM, VDMA_CH0};
use esp_hal::psram::{Psram, PsramConfig};

use crate::board::DisplayProfile;

/// Panel width in pixels.
pub const WIDTH: usize = 1024;
/// Panel height in pixels.
pub const HEIGHT: usize = 600;
/// Bytes per pixel in the frame buffer (RGB565).
pub const BYTES_PER_PIXEL: usize = 2;
/// Size of one frame buffer, in bytes.
pub const FRAMEBUFFER_BYTES: usize = WIDTH * HEIGHT * BYTES_PER_PIXEL;
/// Number of RGB565 frame buffers used for tear-free display updates.
const FRAMEBUFFER_COUNT: usize = 2;
const FRAMEBUFFER_ALIGNMENT: usize = 64;

/// EK79007 register writes, in order, before the panel is taken out of sleep.
///
/// These are the vendor's "default" init commands (they configure the internal
/// timing generator, not the DSI link itself).
static PANEL_INIT: &[(u8, &[u8])] = &[
    (0xB2, &[0x10]), // pad control: two DSI data lanes
    (0x80, &[0x8B]),
    (0x81, &[0x78]),
    (0x82, &[0x84]),
    (0x83, &[0x88]),
    (0x84, &[0xA8]),
    (0x85, &[0xE3]),
    (0x86, &[0x88]),
];

/// An initialised MIPI-DSI panel with its frame buffers.
pub struct Display {
    dpi: DsiDpi<'static>,
    backlight: Output<'static>,
    _reset: Output<'static>,
}

// SAFETY: the DSI handle owns raw frame-buffer pointers, but it is only ever
// touched by the single GUI task (the driver is created before that task is
// spawned and then moved into it). The scheduler is cooperative, so there is no
// concurrent access, and `Send` is only needed because the task future is boxed
// as `Send`.
unsafe impl Send for Display {}

impl Display {
    /// Power up and configure the panel.
    ///
    /// Returns a human-readable error string if PSRAM, the D-PHY or the panel
    /// does not come up. The kernel keeps running in console-only mode in that
    /// case.
    pub fn init(
        psram: PSRAM<'static>,
        dsi: MIPI_DSI<'static>,
        vdma: VDMA_CH0<'static>,
        profile: DisplayProfile,
    ) -> Result<Self, &'static str> {
        let delay = Delay::new();

        // Panel reset is active-low; hold it for 10 ms, then let the panel
        // settle before the DSI link starts.
        let mut reset = Output::new(
            unsafe { AnyPin::steal(profile.reset) },
            Level::Low,
            OutputConfig::default(),
        );
        delay.delay_millis(10);
        reset.set_high();
        delay.delay_millis(120);

        // Keep the backlight dark until a real frame has been drawn, so the
        // user never sees uninitialised memory.
        let backlight = Output::new(
            unsafe { AnyPin::steal(profile.backlight) },
            Level::Low,
            OutputConfig::default(),
        );

        // Two 1024x600 RGB565 buffers are 2.4 MiB: PSRAM is mandatory.
        let psram = Psram::new(psram, PsramConfig::default());
        let (raw, size) = psram.raw_parts();
        let aligned_base =
            (raw as usize + FRAMEBUFFER_ALIGNMENT - 1) & !(FRAMEBUFFER_ALIGNMENT - 1);
        let aligned_offset = aligned_base - raw as usize;
        let needed = aligned_offset + FRAMEBUFFER_BYTES * FRAMEBUFFER_COUNT;
        if size < needed {
            return Err("PSRAM missing or too small for display framebuffers");
        }

        // The DSI VDMA needs 64-byte aligned frame buffers.
        let base = aligned_base;

        // SAFETY: `base` and `base + FRAMEBUFFER_BYTES` are two disjoint,
        // 64-byte aligned regions inside the PSRAM mapping. Nothing else uses
        // PSRAM (the kernel heap lives in internal SRAM), and the buffers live
        // for the rest of the program, so `'static` is accurate.
        let (fb0, fb1) = unsafe {
            (
                core::slice::from_raw_parts_mut(base as *mut u8, FRAMEBUFFER_BYTES),
                core::slice::from_raw_parts_mut(
                    (base + FRAMEBUFFER_BYTES) as *mut u8,
                    FRAMEBUFFER_BYTES,
                ),
            )
        };
        fb0.fill(0);
        fb1.fill(0);
        let framebuffers: [&'static mut [u8]; 2] = [fb0, fb1];

        let mut bus = MipiDsi::new(
            dsi,
            vdma,
            DsiConfig::default()
                .with_num_data_lanes(DataLanes::_2)
                .with_lane_bit_rate_mbps(1000.0)
                .with_phy_pll_refclk(MipiDsiPhyPllRefclkConfig::new(
                    MipiDsiPhyPllRefclkSclk::Xtal,
                    0,
                ))
                .with_force_clock_lane_hs(true),
        )
        .map_err(|_| "MIPI-DSI D-PHY did not lock")?;

        // Command mode: clock the controller, load its vendor registers, then
        // leave sleep and switch the display on.
        {
            let mut dbi = bus.dbi(0);
            for &(cmd, params) in PANEL_INIT {
                dbi.write_cmd(cmd, params)
                    .map_err(|_| "panel init command failed")?;
            }
            dbi.write_cmd(0x11, &[])
                .map_err(|_| "panel sleep-out failed")?;
            delay.delay_millis(120);
            dbi.write_cmd(0x29, &[])
                .map_err(|_| "panel display-on failed")?;
            delay.delay_millis(20);
        }

        // Video mode: 48 MHz pixel clock from PLL_F240M, porches tuned for the
        // EK79007 panel (this is the timing the esp-hal bring-up uses).
        let dpi = bus
            .dpi(
                DpiConfig {
                    virtual_channel: 0,
                    pixel_clock_mhz: 48.0,
                    dpi_clk_src: DpiClockSource::PllF240m,
                    in_color_format: ColorFormat::Rgb565,
                    out_color_format: ColorFormat::Rgb565,
                    timing: FrameTiming {
                        h_active: WIDTH as u32,
                        hsw: 10,
                        hbp: 120,
                        hfp: 120,
                        v_active: HEIGHT as u32,
                        vsw: 1,
                        vbp: 20,
                        vfp: 10,
                    },
                },
                &framebuffers,
            )
            .map_err(|_| "DPI video mode failed")?;

        Ok(Self {
            dpi,
            backlight,
            _reset: reset,
        })
    }

    /// Turn the panel backlight on.
    pub fn backlight_on(&mut self) {
        self.backlight.set_high();
    }

    /// Turn the panel backlight off (the DSI stream keeps running).
    pub fn backlight_off(&mut self) {
        self.backlight.set_low();
    }

    /// Block until the next vertical blank.
    pub fn wait_vsync(&mut self) {
        self.dpi.wait_for_vsync();
    }

    /// Return the back frame buffer as RGB565 pixels.
    ///
    /// The slice is exactly [`WIDTH`] * [`HEIGHT`] pixels and points at the
    /// buffer that is *not* currently being scanned out.
    pub fn framebuffer(&mut self) -> &mut [u16] {
        let bytes = self.dpi.framebuffer_mut();
        // SAFETY: the frame buffers are 64-byte aligned and an even number of
        // bytes long, so reinterpreting them as `u16` is valid.
        unsafe {
            core::slice::from_raw_parts_mut(bytes.as_mut_ptr().cast::<u16>(), bytes.len() / 2)
        }
    }

    /// Hand the back frame buffer to the display controller.
    pub fn present(&mut self) {
        self.dpi.commit();
    }
}

impl crate::drivers::DisplayDevice for Display {
    fn width(&self) -> usize {
        WIDTH
    }

    fn height(&self) -> usize {
        HEIGHT
    }

    fn wait_vsync(&mut self) {
        Display::wait_vsync(self);
    }

    fn framebuffer(&mut self) -> &mut [u16] {
        Display::framebuffer(self)
    }

    fn present(&mut self) {
        Display::present(self);
    }

    fn backlight_on(&mut self) {
        Display::backlight_on(self);
    }
}
