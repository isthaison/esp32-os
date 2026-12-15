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
use esp_hal::peripherals::{GPIO, HP_SYS_CLKRST, MCPWM0, MIPI_DSI, PSRAM, VDMA_CH0};
use esp_hal::psram::{Psram, PsramConfig};

use crate::board::{DisplayProfile, PanelKind};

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
static EK79007_INIT: &[(u8, &[u8])] = &[
    (0xB2, &[0x10]), // pad control: two DSI data lanes
    (0x80, &[0x8B]),
    (0x81, &[0x78]),
    (0x82, &[0x84]),
    (0x83, &[0x88]),
    (0x84, &[0xA8]),
    (0x85, &[0xE3]),
    (0x86, &[0x88]),
];

/// JD9165BA vendor init sequence (Guition JC1060P470C 7" panel), taken from
/// Espressif's public `esp_lcd_jd9165` component. Multi-page register writes
/// must stay in this order; the sleep-out/display-on commands are issued by
/// the driver after the table has been applied.
static JD9165_INIT: &[(u8, &[u8])] = &[
    (0x30, &[0x00]),
    (0xF7, &[0x49, 0x61, 0x02, 0x00]),
    (0x30, &[0x01]),
    (0x04, &[0x0C]),
    (0x05, &[0x00]),
    (0x06, &[0x00]),
    (0x0B, &[0x11]),
    (0x17, &[0x00]),
    (0x20, &[0x04]),
    (0x1F, &[0x05]),
    (0x23, &[0x00]),
    (0x25, &[0x19]),
    (0x28, &[0x18]),
    (0x29, &[0x04]),
    (0x2A, &[0x01]),
    (0x2B, &[0x04]),
    (0x2C, &[0x01]),
    (0x30, &[0x02]),
    (0x01, &[0x22]),
    (0x03, &[0x12]),
    (0x04, &[0x00]),
    (0x05, &[0x64]),
    (0x0A, &[0x08]),
    (
        0x0B,
        &[
            0x0A, 0x1A, 0x0B, 0x0D, 0x0D, 0x11, 0x10, 0x06, 0x08, 0x1F, 0x1D,
        ],
    ),
    (
        0x0C,
        &[
            0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D,
        ],
    ),
    (
        0x0D,
        &[
            0x16, 0x1B, 0x0B, 0x0D, 0x0D, 0x11, 0x10, 0x07, 0x09, 0x1E, 0x1C,
        ],
    ),
    (
        0x0E,
        &[
            0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D,
        ],
    ),
    (
        0x0F,
        &[
            0x16, 0x1B, 0x0D, 0x0B, 0x0D, 0x11, 0x10, 0x1C, 0x1E, 0x09, 0x07,
        ],
    ),
    (
        0x10,
        &[
            0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D,
        ],
    ),
    (
        0x11,
        &[
            0x0A, 0x1A, 0x0D, 0x0B, 0x0D, 0x11, 0x10, 0x1D, 0x1F, 0x08, 0x06,
        ],
    ),
    (
        0x12,
        &[
            0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D, 0x0D,
        ],
    ),
    (0x14, &[0x00, 0x00, 0x11, 0x11]),
    (0x18, &[0x99]),
    (0x30, &[0x06]),
    (
        0x12,
        &[
            0x36, 0x2C, 0x2E, 0x3C, 0x38, 0x35, 0x35, 0x32, 0x2E, 0x1D, 0x2B, 0x21, 0x16, 0x29,
        ],
    ),
    (
        0x13,
        &[
            0x36, 0x2C, 0x2E, 0x3C, 0x38, 0x35, 0x35, 0x32, 0x2E, 0x1D, 0x2B, 0x21, 0x16, 0x29,
        ],
    ),
    (0x30, &[0x0A]),
    (0x02, &[0x4F]),
    (0x0B, &[0x40]),
    (0x12, &[0x3E]),
    (0x13, &[0x78]),
    (0x30, &[0x0D]),
    (0x0D, &[0x04]),
    (0x10, &[0x0C]),
    (0x11, &[0x0C]),
    (0x12, &[0x0C]),
    (0x13, &[0x0C]),
    (0x30, &[0x00]),
    // 16-bit RGB565 input (the kernel streams RGB565 framebuffers).
    (0x3A, &[0x55]),
];

/// ESP32-P4 GPIO matrix output signal for MCPWM0 Channel 0 A.
const SIG_PWM0_CH0_A: u16 = 89;
/// MCPWM0 timer period in ticks (10 ticks per 1% brightness).
const BACKLIGHT_PWM_PERIOD: u16 = 1000;

/// An initialised MIPI-DSI panel with its frame buffers.
pub struct Display {
    dpi: DsiDpi<'static>,
    _backlight: Output<'static>,
    backlight_enabled: bool,
    backlight_inverted: bool,
    brightness: u8,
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

        // Panel reset is active-low; hold it for 20 ms, then let the panel
        // settle before the DSI link starts.
        let mut reset = Output::new(
            unsafe { AnyPin::steal(profile.reset) },
            Level::Low,
            OutputConfig::default(),
        );
        delay.delay_millis(20);
        reset.set_high();
        delay.delay_millis(120);

        // Keep the backlight dark until a real frame has been drawn, so the
        // user never sees uninitialised memory. Configure the backlight GPIO as
        // an output first, then route MCPWM0 CH0A to it so we have hardware PWM
        // dimming (default 50% duty keeps the 7" panel within a single USB port
        // budget).
        let idle_level = if profile.backlight_inverted {
            Level::High
        } else {
            Level::Low
        };
        let backlight = Output::new(
            unsafe { AnyPin::steal(profile.backlight) },
            idle_level,
            OutputConfig::default(),
        );
        Self::init_backlight_pwm(profile.backlight);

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
        // 64-byte aligned regions inside the PSRAM mapping.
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

        // Expose the remaining PSRAM to the kernel heap. The GUI mirrors each
        // frame (1024x600 RGB565 = 1.2 MiB) for the remote FRAME command, which
        // cannot fit in the internal-SRAM heap; allocations above 4 KiB are
        // routed to this PSRAM heap by `KernelHeap`.
        crate::kernel::heap::register_psram(raw as usize, size, needed);
        crate::kprintln!(
            "psram: {} KiB mapped at {:#010x} ({} KiB used by framebuffers)",
            size / 1024,
            raw as usize,
            needed / 1024
        );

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
        let panel_init = match profile.panel {
            PanelKind::Ek79007 => EK79007_INIT,
            PanelKind::Jd9165 => JD9165_INIT,
        };
        {
            let mut dbi = bus.dbi(0);
            // Software reset clears any stale BIST / blue-screen state on warm resets.
            let _ = dbi.write_cmd(0x01, &[]);
            delay.delay_millis(120);
            for &(cmd, params) in panel_init {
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
                    pixel_clock_mhz: profile.pixel_clock_mhz as f32,
                    dpi_clk_src: DpiClockSource::PllF240m,
                    in_color_format: ColorFormat::Rgb565,
                    out_color_format: ColorFormat::Rgb565,
                    timing: FrameTiming {
                        h_active: WIDTH as u32,
                        hsw: profile.hsw as u32,
                        hbp: profile.hbp as u32,
                        hfp: profile.hfp as u32,
                        v_active: HEIGHT as u32,
                        vsw: profile.vsw as u32,
                        vbp: profile.vbp as u32,
                        vfp: profile.vfp as u32,
                    },
                },
                &framebuffers,
            )
            .map_err(|_| "DPI video mode failed")?;

        Ok(Self {
            dpi,
            _backlight: backlight,
            backlight_enabled: false,
            backlight_inverted: profile.backlight_inverted,
            brightness: 50,
            _reset: reset,
        })
    }

    fn init_backlight_pwm(backlight_pin: u8) {
        let clkrst = HP_SYS_CLKRST::regs();
        clkrst
            .soc_clk_ctrl2()
            .modify(|_, w| w.mcpwm0_apb_clk_en().set_bit());
        clkrst.peri_clk_ctrl20().modify(|_, w| unsafe {
            w.mcpwm0_clk_src_sel()
                .bits(0)
                .mcpwm0_clk_div_num()
                .bits(0)
                .mcpwm0_clk_en()
                .set_bit()
        });
        clkrst.hp_rst_en1().modify(|_, w| w.rst_en_pwm0().set_bit());
        clkrst
            .hp_rst_en1()
            .modify(|_, w| w.rst_en_pwm0().clear_bit());

        let pwm = MCPWM0::regs();
        pwm.clk_cfg()
            .write(|w| unsafe { w.clk_prescale().bits(15) });
        pwm.clk().write(|w| w.en().set_bit());
        pwm.timer(0).cfg0().write(|w| unsafe {
            w.prescale()
                .bits(0)
                .period()
                .bits(BACKLIGHT_PWM_PERIOD)
                .period_upmethod()
                .bits(0)
        });
        pwm.operator_timersel()
            .write(|w| unsafe { w.operator0_timersel().bits(0) });
        // Start with 0% duty (forced LOW on timer=0).
        pwm.ch(0)
            .gen_(0)
            .write(|w| unsafe { w.utez().bits(1).utea().bits(1) });
        pwm.ch(0).gen_tstmp_a().write(|w| unsafe { w.a().bits(0) });
        pwm.timer(0)
            .cfg1()
            .write(|w| unsafe { w.start().bits(2).mod_().bits(1) });

        let gpio = GPIO::regs();
        gpio.func_out_sel_cfg(backlight_pin as usize)
            .modify(|_, w| unsafe { w.out_sel().bits(SIG_PWM0_CH0_A) });

        let t0 = pwm.timer(0).status().read().value().bits();
        Delay::new().delay_micros(200);
        let t1 = pwm.timer(0).status().read().value().bits();
        crate::kprintln!(
            "display: backlight PWM ready on GPIO{} (timer {}->{})",
            backlight_pin,
            t0,
            t1
        );
    }

    fn apply_backlight(&mut self) {
        let pct = if self.backlight_enabled {
            self.brightness.min(100)
        } else {
            0
        };
        // Active-low backlights are dimmed by raising the idle duty cycle.
        let duty = if self.backlight_inverted {
            100 - pct
        } else {
            pct
        };
        let pwm = MCPWM0::regs();
        if duty == 0 {
            pwm.ch(0)
                .gen_(0)
                .write(|w| unsafe { w.utez().bits(1).utea().bits(1) });
            pwm.ch(0).gen_tstmp_a().write(|w| unsafe { w.a().bits(0) });
        } else if duty >= 100 {
            pwm.ch(0)
                .gen_(0)
                .write(|w| unsafe { w.utez().bits(2).utea().bits(0) });
            pwm.ch(0)
                .gen_tstmp_a()
                .write(|w| unsafe { w.a().bits(BACKLIGHT_PWM_PERIOD) });
        } else {
            let ticks = (duty as u16) * (BACKLIGHT_PWM_PERIOD / 100);
            pwm.ch(0)
                .gen_tstmp_a()
                .write(|w| unsafe { w.a().bits(ticks) });
            pwm.ch(0)
                .gen_(0)
                .write(|w| unsafe { w.utez().bits(2).utea().bits(1) });
        }
    }

    /// Turn the panel backlight on.
    pub fn backlight_on(&mut self) {
        self.backlight_enabled = true;
        self.apply_backlight();
    }

    /// Turn the panel backlight off (the DSI stream keeps running).
    pub fn backlight_off(&mut self) {
        self.backlight_enabled = false;
        self.apply_backlight();
    }

    /// Adjust backlight brightness (`10..=100`%).
    pub fn set_brightness(&mut self, pct: u8) {
        let clamped = pct.clamp(10, 100);
        if self.brightness != clamped {
            self.brightness = clamped;
            self.apply_backlight();
        }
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

    fn set_brightness(&mut self, pct: u8) {
        Display::set_brightness(self, pct);
    }
}
