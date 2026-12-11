//! ESP32-P4 MIPI-CSI bring-up for the onboard SC2336 camera sensor.
//!
//! This is **phase 1** of the camera driver: it powers up the SC2336 (over the
//! shared I2C0/SCCB bus), programs the sensor's MIPI-CSI-2 output, starts the
//! P4 MIPI CSI host + D-PHY, and then samples the D-PHY lane stop-state to
//! prove that real high-speed packets are arriving from the sensor.
//!
//! The full capture path (CSI bridge → DW/AXI GDMA → ISP → RGB565 framebuffer)
//! is built on top of this in later phases. Until then the GUI still renders a
//! simulated preview, but `csi: ...` log lines / the `camera csi` shell command
//! report whether the MIPI link is actually alive.
//!
//! # Hardware notes (ESP32-P4-Function-EV, silicon v0.1)
//!
//! * The CSI and DSI D-PHYs share the `VDD_MIPI_DPHY` 2.5 V rail, which the
//!   display driver already powers through internal LDO channel 3. We must not
//!   touch that LDO here (the DSI owns it).
//! * The CSI host register block is identical between hw v1 and v3, but the
//!   bridge differs, so this file only touches the host block (offsets below)
//!   and leaves the bridge for the DMA phase.
//! * SC2336 needs no host-generated XCLK/reset/pwdn on this board (the module
//!   carries its own 24 MHz oscillator and the lines are hard-wired).

use esp_hal::delay::Delay;
use esp_hal::peripherals::HP_SYS_CLKRST;

use crate::drivers::bus::i2c_bus;

/// SC2336 7-bit I2C (SCCB) address.
const SENSOR_ADDR: u8 = 0x30;

/// Active capture mode: MIPI 2-lane, 24 MHz input, RAW8, 1024x600, 30 fps.
pub const WIDTH: u16 = 1024;
pub const HEIGHT: u16 = 600;
/// Lane bit rate for the mode above (SC2336 `mipi_clk = 288 MHz`).
pub const LANE_MBPS: u32 = 288;
pub const LANES: u8 = 2;

// ── SC2336 MIPI CSI-2 host register map (v0.1/v3 layout is identical) ─────────
const CSI_HOST_BASE: usize = 0x5009_f000;
const REG_N_LANES: usize = 0x04;
const REG_CSI2_RESETN: usize = 0x08;
const REG_INT_ST_MAIN: usize = 0x0c;
const REG_PHY_SHUTDOWNZ: usize = 0x40;
const REG_DPHY_RSTZ: usize = 0x44;
const REG_PHY_STOPSTATE: usize = 0x4c;
const REG_PHY_TEST_CTRL0: usize = 0x50;
const REG_PHY_TEST_CTRL1: usize = 0x54;
const REG_VC_EXTENSION: usize = 0xc8;
const REG_INT_ST_PHY_FATAL: usize = 0xe0;
const REG_INT_ST_PHY: usize = 0x110;
const REG_SCRAMBLING: usize = 0x300;

#[inline]
unsafe fn rd(off: usize) -> u32 {
    unsafe { core::ptr::read_volatile((CSI_HOST_BASE + off) as *const u32) }
}

#[inline]
unsafe fn wr(off: usize, value: u32) {
    unsafe { core::ptr::write_volatile((CSI_HOST_BASE + off) as *mut u32, value) }
}

#[inline]
fn rdw(off: usize) -> u32 {
    unsafe { rd(off) }
}

/// D-PHY helper: drive the test-interface clock with optional clear (`testclr`).
fn phy_write_clock(clock_level: u32, clear: bool) {
    let v = (clock_level << 1) | u32::from(clear);
    unsafe { wr(REG_PHY_TEST_CTRL0, v) };
}

/// D-PHY helper: latch a register address through the test interface.
fn phy_write_reg_addr(reg_addr: u8) {
    unsafe { wr(REG_PHY_TEST_CTRL1, (1 << 16) | u32::from(reg_addr)) };
}

/// D-PHY helper: latch a register value through the test interface.
fn phy_write_reg_val(reg_val: u8) {
    unsafe { wr(REG_PHY_TEST_CTRL1, u32::from(reg_val)) };
}

/// D-PHY helper: full address/value transaction (mirrors `mipi_csi_hal.c`).
fn phy_write_register(reg_addr: u8, reg_val: u8) {
    phy_write_clock(0, false);
    phy_write_reg_addr(reg_addr);
    phy_write_clock(1, false);
    phy_write_clock(0, false);
    phy_write_reg_val(reg_val);
    phy_write_clock(1, false);
    phy_write_clock(0, false);
}

/// Select the D-PHY PLL feedback divider for a given lane rate.
fn hs_freq_sel(lane_mbps: u32) -> u8 {
    // Subset of the ESP-IDF `soc_mipi_csi_phy_pll_ranges` table that covers the
    // common SC2336 modes; fall back to the widest range.
    match lane_mbps {
        90..=99 => 0x00,
        100..=109 => 0x10,
        110..=129 => 0x20,
        130..=139 => 0x01,
        140..=149 => 0x11,
        150..=169 => 0x21,
        170..=179 => 0x02,
        180..=199 => 0x12,
        200..=219 => 0x22,
        220..=239 => 0x03,
        240..=249 => 0x13,
        250..=269 => 0x23,
        270..=299 => 0x04,
        300..=329 => 0x14,
        330..=359 => 0x05,
        360..=399 => 0x15,
        400..=449 => 0x25,
        450..=499 => 0x06,
        500..=549 => 0x16,
        550..=599 => 0x07,
        600..=649 => 0x17,
        650..=699 => 0x08,
        700..=749 => 0x18,
        750..=799 => 0x09,
        800..=849 => 0x19,
        850..=899 => 0x29,
        900..=949 => 0x39,
        950..=999 => 0x0a,
        1000..=1049 => 0x1a,
        1050..=1099 => 0x2a,
        1100..=1149 => 0x3a,
        1150..=1199 => 0x0b,
        1200..=1249 => 0x1b,
        1250..=1299 => 0x2b,
        1300..=1349 => 0x3b,
        1350..=1399 => 0x0c,
        1400..=1449 => 0x1c,
        _ => 0x2c, // 1450..=1500
    }
}

fn enable_csi_clocks() {
    let hp = HP_SYS_CLKRST::regs();

    // Bus clocks for the CSI host (and bridge, so a later phase can use it).
    hp.soc_clk_ctrl1().modify(|_, w| {
        w.csi_host_sys_clk_en().set_bit();
        w.csi_brg_sys_clk_en().set_bit()
    });

    // Pulse the DesignWare resets.
    hp.hp_rst_en0()
        .modify(|_, w| w.rst_en_csi_host().set_bit());
    hp.hp_rst_en0()
        .modify(|_, w| w.rst_en_csi_host().clear_bit());
    hp.hp_rst_en0()
        .modify(|_, w| w.rst_en_csi_brg().set_bit());
    hp.hp_rst_en0()
        .modify(|_, w| w.rst_en_csi_brg().clear_bit());

    // D-PHY configuration clock: PLL_F20M (selector 0), gate on. PLL_F20M is
    // already running because the MIPI-DSI D-PHY has acquired it.
    hp.peri_clk_ctrl03().modify(|_, w| unsafe {
        w.mipi_csi_dphy_clk_src_sel().bits(0);
        w.mipi_csi_dphy_cfg_clk_en().set_bit()
    });
}

/// Reset + program the CSI D-PHY and host controller for `lanes` high-speed
/// data lanes at `lane_mbps`.
fn csi_host_init(lanes: u8, lane_mbps: u32) {
    // Hold the PHY/host in reset while programming the PLL divider.
    unsafe { wr(REG_PHY_SHUTDOWNZ, 0) }; // shutdown asserted (active low)
    unsafe { wr(REG_DPHY_RSTZ, 0) };
    unsafe { wr(REG_CSI2_RESETN, 0) };

    phy_write_reg_addr(0x00);
    phy_write_clock(0, true);
    phy_write_clock(0, false);

    let sel = hs_freq_sel(lane_mbps);
    // PHY register 0x44 = HS frequency range select, stored in bits [7:1].
    phy_write_register(0x44, sel << 1);

    // Release resets.
    unsafe { wr(REG_PHY_SHUTDOWNZ, 1) };
    unsafe { wr(REG_DPHY_RSTZ, 1) };
    unsafe { wr(REG_CSI2_RESETN, 1) };

    // Number of active lanes, single virtual channel, no data scrambling.
    unsafe { wr(REG_N_LANES, u32::from(lanes.saturating_sub(1))) };
    unsafe { wr(REG_VC_EXTENSION, 1) }; // VCX disabled (`vcx = !en`)
    unsafe { wr(REG_SCRAMBLING, 0) };
}

// ── Sensor programming ───────────────────────────────────────────────────────

/// Write one 16-bit-addressed 8-bit register on the SC2336.
fn sensor_write(reg: u16, val: u8) -> Result<(), ()> {
    let bytes = [(reg >> 8) as u8, (reg & 0xff) as u8, val];
    i2c_bus::write(SENSOR_ADDR, &bytes).map_err(|_| ())
}

fn sensor_stream(on: bool) -> Result<(), ()> {
    // 0x0100 sleep-mode: 0x00 = standby/stream-off, 0x01 = streaming.
    sensor_write(0x0100, if on { 0x01 } else { 0x00 })
}

/// Load the full SC2336 mode table (soft reset first, then stream off while we
/// program the analog/MIPI blocks).
fn sensor_program() -> Result<(), ()> {
    let delay = Delay::new();
    let mut first = true;
    for &(reg, val) in SC2336_1024X600_RAW8.iter() {
        if first && reg == 0x0103 && val == 0x01 {
            // Software reset needs a few ms to settle before the rest of the
            // table is accepted.
            sensor_write(reg, val)?;
            delay.delay_millis(5);
            first = false;
            continue;
        }
        first = false;
        sensor_write(reg, val)?;
    }
    Ok(())
}

// ── Public API ───────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Default)]
pub struct CsiStatus {
    /// `MIPI_CSI_HOST.VERSION` register, useful as an "is the block alive" check.
    pub version: u32,
    /// Samples where each data lane was *not* in low-power stop state.
    pub data0_active: u32,
    pub data1_active: u32,
    pub samples: u32,
    pub int_st_main: u32,
    pub int_st_phy: u32,
    pub int_st_phy_fatal: u32,
}

impl CsiStatus {
    /// True once at least one data lane has been seen carrying high-speed data.
    pub fn link_alive(&self) -> bool {
        self.data0_active > 0 || self.data1_active > 0
    }
}

/// Program the sensor and start the MIPI CSI host, then sample the link.
pub fn start() -> Result<CsiStatus, &'static str> {
    // The sensor may already be streaming from a previous call; put it back in
    // standby before re-loading the mode table.
    let _ = sensor_stream(false);
    sensor_program().map_err(|_| "SC2336 register write failed")?;

    enable_csi_clocks();
    csi_host_init(LANES, LANE_MBPS);

    // Let the D-PHY PLL and the sensor's MIPI transmitter lock.
    let delay = Delay::new();
    delay.delay_millis(20);

    sensor_stream(true).map_err(|_| "SC2336 stream-on failed")?;
    delay.delay_millis(30);

    Ok(sample_link())
}

/// Sample the D-PHY stop-state for ~60 ms to detect live high-speed packets.
pub fn sample_link() -> CsiStatus {
    let delay = Delay::new();
    let version = rdw(0x00);
    let mut status = CsiStatus {
        version,
        ..CsiStatus::default()
    };

    // Clear the sticky error/interrupt status registers (read-to-clear).
    let _ = rdw(REG_INT_ST_MAIN);
    let _ = rdw(REG_INT_ST_PHY);
    let _ = rdw(REG_INT_ST_PHY_FATAL);

    const SAMPLES: u32 = 120;
    for _ in 0..SAMPLES {
        let stop = rdw(REG_PHY_STOPSTATE);
        if stop & (1 << 0) == 0 {
            status.data0_active += 1;
        }
        if stop & (1 << 1) == 0 {
            status.data1_active += 1;
        }
        status.samples += 1;
        delay.delay_micros(500);
    }

    status.int_st_main = rdw(REG_INT_ST_MAIN);
    status.int_st_phy = rdw(REG_INT_ST_PHY);
    status.int_st_phy_fatal = rdw(REG_INT_ST_PHY_FATAL);
    status
}

/// Read the current cumulative CSI host error/status registers.
#[allow(dead_code)]
pub fn poll() -> (u32, u32, u32) {
    (
        rdw(REG_INT_ST_MAIN),
        rdw(REG_INT_ST_PHY),
        rdw(REG_INT_ST_PHY_FATAL),
    )
}

// ── Generated SC2336 mode table ──────────────────────────────────────────────

// Generated from esp-video-components esp_cam_sensor SC2336
// mode: MIPI 2-lane, 24 MHz input, RAW8, 1024x600, 30 fps, 288 Mbps/lane
pub const SC2336_1024X600_RAW8: [(u16, u8); 166] = [
    (0x0103, 0x01), (0x0100, 0x00), (0x36E9, 0x80), (0x37F9, 0x80), (0x301F, 0xC7), (0x3031, 0x08),
    (0x3037, 0x00), (0x3106, 0x05), (0x3200, 0x01), (0x3201, 0xB4), (0x3202, 0x00), (0x3203, 0xF0),
    (0x3204, 0x05), (0x3205, 0xD3), (0x3206, 0x03), (0x3207, 0x4F), (0x3208, 0x04), (0x3209, 0x00),
    (0x320A, 0x02), (0x320B, 0x58), (0x320C, 0x09), (0x320D, 0x60), (0x320E, 0x03), (0x320F, 0xE8),
    (0x3210, 0x00), (0x3211, 0x10), (0x3212, 0x00), (0x3213, 0x04), (0x3248, 0x04), (0x3249, 0x0B),
    (0x3253, 0x08), (0x3301, 0x09), (0x3302, 0xFF), (0x3303, 0x10), (0x3306, 0x60), (0x3307, 0x02),
    (0x330A, 0x01), (0x330B, 0x10), (0x330C, 0x16), (0x330D, 0xFF), (0x3318, 0x02), (0x3321, 0x0A),
    (0x3327, 0x0E), (0x332B, 0x12), (0x3333, 0x10), (0x3334, 0x40), (0x335E, 0x06), (0x335F, 0x0A),
    (0x3364, 0x1F), (0x337C, 0x02), (0x337D, 0x0E), (0x3390, 0x09), (0x3391, 0x0F), (0x3392, 0x1F),
    (0x3393, 0x20), (0x3394, 0x20), (0x3395, 0xFF), (0x33A2, 0x04), (0x33B1, 0x80), (0x33B2, 0x68),
    (0x33B3, 0x42), (0x33F9, 0x78), (0x33FB, 0xD8), (0x33FC, 0x0F), (0x33FD, 0x1F), (0x349F, 0x03),
    (0x34A6, 0x0F), (0x34A7, 0x1F), (0x34A8, 0x42), (0x34A9, 0x06), (0x34AA, 0x01), (0x34AB, 0x28),
    (0x34AC, 0x01), (0x34AD, 0x90), (0x3630, 0xF4), (0x3633, 0x22), (0x3639, 0xF4), (0x363C, 0x47),
    (0x3670, 0x09), (0x3674, 0xF4), (0x3675, 0xFB), (0x3676, 0xED), (0x367C, 0x09), (0x367D, 0x0F),
    (0x3690, 0x22), (0x3691, 0x22), (0x3692, 0x22), (0x3698, 0x89), (0x3699, 0x96), (0x369A, 0xD0),
    (0x369B, 0xD0), (0x369C, 0x09), (0x369D, 0x0F), (0x36A2, 0x09), (0x36A3, 0x0F), (0x36A4, 0x1F),
    (0x36D0, 0x01), (0x36EA, 0x08), (0x36EB, 0x0A), (0x36EC, 0x1A), (0x36ED, 0x18), (0x3722, 0xE1),
    (0x3724, 0x41), (0x3725, 0xC1), (0x3728, 0x20), (0x37FA, 0x08), (0x37FB, 0x32), (0x37FC, 0x11),
    (0x37FD, 0x37), (0x3900, 0x0D), (0x3905, 0x98), (0x391B, 0x81), (0x391C, 0x10), (0x3933, 0x81),
    (0x3934, 0xC5), (0x3940, 0x68), (0x3941, 0x00), (0x3942, 0x01), (0x3943, 0xC6), (0x3952, 0x02),
    (0x3953, 0x0F), (0x3E01, 0x37), (0x3E02, 0xE0), (0x3E08, 0x1F), (0x3E1B, 0x14), (0x4509, 0x38),
    (0x4819, 0x05), (0x481B, 0x03), (0x481D, 0x0A), (0x481F, 0x02), (0x4821, 0x08), (0x4823, 0x03),
    (0x4825, 0x02), (0x4827, 0x03), (0x4829, 0x04), (0x5799, 0x06), (0x5AE0, 0xFE), (0x5AE1, 0x40),
    (0x5AE2, 0x30), (0x5AE3, 0x28), (0x5AE4, 0x20), (0x5AE5, 0x30), (0x5AE6, 0x28), (0x5AE7, 0x20),
    (0x5AE8, 0x3C), (0x5AE9, 0x30), (0x5AEA, 0x28), (0x5AEB, 0x3C), (0x5AEC, 0x30), (0x5AED, 0x28),
    (0x5AEE, 0xFE), (0x5AEF, 0x40), (0x5AF4, 0x30), (0x5AF5, 0x28), (0x5AF6, 0x20), (0x5AF7, 0x30),
    (0x5AF8, 0x28), (0x5AF9, 0x20), (0x5AFA, 0x3C), (0x5AFB, 0x30), (0x5AFC, 0x28), (0x5AFD, 0x3C),
    (0x5AFE, 0x30), (0x5AFF, 0x28), (0x36E9, 0x53), (0x37F9, 0x53),
];
