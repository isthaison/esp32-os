//! Bare-metal ESP32-P4 SDHOST (DesignWare SDMMC) Slot 1 SDIO Host driver for ESP32-C6.
//!
//! Uses PIO FIFO transfers (no DMA cache-coherency hazards) on Slot 1 routed
//! through the GPIO matrix (`GPIO18` CLK, `GPIO19` CMD, `GPIO14..17` D0..D3,
//! `GPIO54` C6 EN/RESET).

use esp_hal::delay::Delay;
use esp_hal::gpio::{AnyPin, Flex, Input, InputConfig, Level, Output, OutputConfig, Pull};
use esp_hal::peripherals::{GPIO, HP_SYS_CLKRST, LP_AON_CLKRST, SDHOST};

use crate::board::C6Profile;
use crate::kernel::sync::Mutex;

// ESP32-P4 GPIO matrix signal indices for SDHOST Slot 1 (`SD_CARD_*_2`).
const SIG_SD_CLK_2: u16 = 0;
const SIG_SD_CMD_2: u16 = 1;
const SIG_SD_D0_2: u16 = 2;
const SIG_SD_D1_2: u16 = 3;
const SIG_SD_D2_2: u16 = 4;
const SIG_SD_D3_2: u16 = 5;
const SIG_SD_CD_N_2: usize = 127;
const SIG_SD_INT_N_2: usize = 129;
const SIG_SD_WP_2: usize = 131;
const GPIO_MATRIX_CONST_ZERO: u8 = 0x3E;
const GPIO_MATRIX_CONST_ONE: u8 = 0x3F;

const SLOT: u32 = 1;
pub const SDIO_BLOCK_SIZE: usize = 512;

// RINTSTS bits
const INT_CD: u32 = 1 << 2; // CMD_DONE
const INT_DTO_DONE: u32 = 1 << 3; // DATA_OVER
const INT_TXDR: u32 = 1 << 4;
const INT_RXDR: u32 = 1 << 5;
const INT_ERR_MASK: u32 = (1 << 1)
    | (1 << 6)
    | (1 << 7)
    | (1 << 8)
    | (1 << 9)
    | (1 << 11)
    | (1 << 12)
    | (1 << 13)
    | (1 << 15);

// CMD register bits
const CMD_START: u32 = 1 << 31;
const CMD_USE_HOLD: u32 = 1 << 29;
const CMD_UPDATE_CLK: u32 = 1 << 21;
const CMD_WAIT_PRVDATA: u32 = 1 << 13;
const CMD_WRITE: u32 = 1 << 10;
const CMD_DATA_EXP: u32 = 1 << 9;
const CMD_CHECK_CRC: u32 = 1 << 8;
const CMD_RESP_EXP: u32 = 1 << 6;

#[derive(Clone, Copy)]
pub struct SdioCardInfo {
    pub rca: u16,
    pub ocr: u32,
    pub cccr_rev: u8,
    pub manfid: u16,
    pub prodid: u16,
    pub bus_width: u8,
    pub clock_khz: u32,
}

struct SdioState {
    profile: C6Profile,
    reset_pin: Output<'static>,
    info: Option<SdioCardInfo>,
}

unsafe impl Send for SdioState {}

static SDIO: Mutex<Option<SdioState>> = Mutex::new(None);

fn configure_bidir_pin(pin: u8, sig: u16) {
    // SDIO CMD/DAT lines are bidirectional: enable both pad directions while
    // the controller's matrix output signal controls the line during commands.
    let mut p = Flex::new(unsafe { AnyPin::steal(pin) });
    p.apply_input_config(&InputConfig::default().with_pull(Pull::Up));
    p.set_high();
    p.set_input_enable(true);
    p.set_output_enable(true);
    core::mem::forget(p);

    // ESP32-P4's PAC `func_in_sel_cfg` array starts at signal 1 (offset = 1),
    // matching `esp-hal`'s `gpio.func_in_sel_offset = 1`.
    let gpio = GPIO::regs();
    gpio.func_in_sel_cfg(sig as usize - 1)
        .modify(|_, w| unsafe {
            w.in_sel().bits(pin);
            w.sel().set_bit()
        });
    gpio.func_out_sel_cfg(pin as usize).modify(|_, w| unsafe {
        w.out_sel().bits(sig);
        w.oen_sel().clear_bit()
    });
}

fn configure_clk_pin(pin: u8) {
    let p = unsafe { AnyPin::steal(pin) };
    let _out = Output::new(p, Level::Low, OutputConfig::default());
    core::mem::forget(_out);

    GPIO::regs()
        .func_out_sel_cfg(pin as usize)
        .modify(|_, w| unsafe {
            w.out_sel().bits(SIG_SD_CLK_2);
            w.oen_sel().clear_bit()
        });
}

fn enable_sdhost_clocks_and_reset() {
    let hp = HP_SYS_CLKRST::regs();
    let lp = LP_AON_CLKRST::regs();

    hp.soc_clk_ctrl1()
        .modify(|_, w| w.sdmmc_sys_clk_en().set_bit());

    // Enable the PLL_F160M reference clock that feeds the SDMMC LS clock.
    // Without this gate `cclk_in` stays at 0, the controller never clocks, and
    // every command times out (matches esp-hal's P4 `set_module_clock`).
    hp.ref_clk_ctrl2()
        .modify(|_, w| w.ref_160m_clk_en().set_bit());

    lp.lp_aonclkrst_hp_sdmmc_emac_rst_ctrl()
        .modify(|_, w| w.lp_aonclkrst_rst_en_sdmmc().set_bit());
    Delay::new().delay_micros(10);
    lp.lp_aonclkrst_hp_sdmmc_emac_rst_ctrl()
        .modify(|_, w| w.lp_aonclkrst_rst_en_sdmmc().clear_bit());

    // Select PLL_160M (0) for SDIO LS clock, divide by 2 => 80 MHz host clock.
    hp.peri_clk_ctrl01().modify(|_, w| {
        w.sdio_ls_clk_src_sel().clear_bit();
        w.sdio_ls_clk_en().set_bit()
    });
    hp.peri_clk_ctrl02().modify(|_, w| unsafe {
        w.sdio_ls_clk_edge_h().bits(0); // div/2 - 1 = 0
        w.sdio_ls_clk_edge_n().bits(1); // div - 1 = 1
        w.sdio_ls_clk_edge_l().bits(1);
        w.sdio_ls_drv_clk_edge_sel().bits(1);
        w.sdio_ls_sam_clk_edge_sel().bits(0);
        w.sdio_ls_slf_clk_edge_sel().bits(0);
        w.sdio_ls_slf_clk_en().set_bit();
        w.sdio_ls_drv_clk_en().set_bit();
        w.sdio_ls_sam_clk_en().set_bit();
        w.sdio_ls_clk_edge_cfg_update().set_bit()
    });
    hp.peri_clk_ctrl02()
        .modify(|_, w| w.sdio_ls_clk_edge_cfg_update().clear_bit());
}

fn wait_cmd_accepted() -> Result<(), &'static str> {
    let sd = SDHOST::regs();
    for _ in 0..200_000 {
        if (sd.cmd().read().bits() & CMD_START) == 0 {
            return Ok(());
        }
    }
    Err("SDHOST CMD start timeout")
}

fn update_clock() -> Result<(), &'static str> {
    let sd = SDHOST::regs();
    unsafe {
        sd.cmd()
            .write(|w| w.bits(CMD_START | CMD_UPDATE_CLK | CMD_WAIT_PRVDATA | (SLOT << 16)));
    }
    wait_cmd_accepted()
}

fn set_card_clock_khz(khz: u32) -> Result<u32, &'static str> {
    let sd = SDHOST::regs();
    // Disable clock to slot 1 before changing divider.
    unsafe {
        sd.clkena().write(|w| w.bits(0));
    }
    update_clock()?;

    // Host clock = 80_000 kHz. SDHOST output = host_clk / (2 * div) (or host_clk if div=0).
    let div = if khz >= 40_000 {
        1u32
    } else {
        (80_000 / (2 * khz)).clamp(1, 255)
    };
    let actual_khz = 80_000 / (2 * div);

    unsafe {
        // Slot 1 uses clock divider 1 (bits 15:8 of clkdiv, clksrc bits 3:2 = 1).
        sd.clksrc().write(|w| w.bits(1 << 2));
        sd.clkdiv().write(|w| w.bits(div << 8));
    }
    update_clock()?;

    // Enable clock for slot 1 (bit 1).
    unsafe {
        sd.clkena().write(|w| w.bits(1 << SLOT));
    }
    update_clock()?;
    Ok(actual_khz)
}

fn reset_fifo() {
    let sd = SDHOST::regs();
    sd.ctrl().modify(|_, w| w.fifo_reset().set_bit());
    for _ in 0..10_000 {
        if sd.ctrl().read().fifo_reset().bit_is_clear() {
            break;
        }
    }
}

fn wait_data_not_busy() {
    let sd = SDHOST::regs();
    for _ in 0..200_000 {
        if (sd.status().read().bits() & (1 << 9)) == 0 {
            break;
        }
    }
}

fn send_cmd_raw(cmd_idx: u8, arg: u32, flags: u32) -> Result<u32, &'static str> {
    let sd = SDHOST::regs();
    wait_data_not_busy();
    unsafe {
        sd.rintsts().write(|w| w.bits(0xFFFF_FFFF));
        sd.cmdarg().write(|w| w.bits(arg));
        sd.cmd().write(|w| {
            w.bits(CMD_START | CMD_USE_HOLD | (SLOT << 16) | flags | (cmd_idx as u32 & 0x3F))
        });
    }
    wait_cmd_accepted()?;

    for _ in 0..500_000 {
        let st = sd.rintsts().read().bits();
        if (st & INT_CD) != 0 {
            unsafe { sd.rintsts().write(|w| w.bits(INT_CD)) };
            if (st & (1 << 8)) != 0 {
                return Err("SDIO CMD response timeout");
            }
            if (st & (1 << 1)) != 0 {
                return Err("SDIO CMD response error");
            }
            if (st & (1 << 6)) != 0 && (flags & CMD_CHECK_CRC) != 0 {
                return Err("SDIO CMD response CRC error");
            }
            return Ok(sd.resp0().read().bits());
        }
    }
    Err("SDIO CMD_DONE timeout")
}

/// CMD52: IO_RW_DIRECT (single-byte read or write).
pub fn cmd52_read(func: u8, addr: u32) -> Result<u8, &'static str> {
    let arg = ((func as u32 & 0x7) << 28) | ((addr & 0x1FFFF) << 9);
    let resp = send_cmd_raw(52, arg, CMD_RESP_EXP | CMD_CHECK_CRC)?;
    Ok((resp & 0xFF) as u8)
}

pub fn cmd52_write(func: u8, addr: u32, val: u8) -> Result<u8, &'static str> {
    let arg = (1 << 31) | ((func as u32 & 0x7) << 28) | ((addr & 0x1FFFF) << 9) | (val as u32);
    let resp = send_cmd_raw(52, arg, CMD_RESP_EXP | CMD_CHECK_CRC)?;
    Ok((resp & 0xFF) as u8)
}

#[repr(C, align(64))]
struct SdioDmaDesc {
    des0: u32,
    des1: u32,
    des2: u32,
    des3: u32,
}

#[repr(C, align(64))]
struct SdioDmaBuf([u8; 2048]);

static mut DMA_DESC: SdioDmaDesc = SdioDmaDesc {
    des0: 0,
    des1: 0,
    des2: 0,
    des3: 0,
};
static mut DMA_BUF: SdioDmaBuf = SdioDmaBuf([0; 2048]);

const DES0_OWN: u32 = 1 << 31;
const DES0_CH: u32 = 1 << 4;
const DES0_FS: u32 = 1 << 3;
const DES0_LD: u32 = 1 << 2;
const CACHE_MAP_L1_DCACHE: u32 = 1 << 4;

unsafe extern "C" {
    fn Cache_WriteBack_Addr(bus: u32, addr: u32, size: u32);
    fn Cache_Invalidate_Addr(bus: u32, addr: u32, size: u32);
}

#[inline]
fn cache_wb(addr: u32, size: u32) {
    let aligned_size = (size + 63) & !63;
    unsafe { Cache_WriteBack_Addr(CACHE_MAP_L1_DCACHE, addr, aligned_size) };
}

#[inline]
fn cache_inv(addr: u32, size: u32) {
    let aligned_size = (size + 63) & !63;
    unsafe { Cache_Invalidate_Addr(CACHE_MAP_L1_DCACHE, addr, aligned_size) };
}

fn prepare_idmac(len: usize, is_write: bool) {
    let sd = SDHOST::regs();
    let aligned = (len + 3) & !3;
    unsafe {
        let buf_ptr = core::ptr::addr_of_mut!(DMA_BUF.0) as u32;
        let desc_ptr = core::ptr::addr_of_mut!(DMA_DESC);
        core::ptr::write_volatile(
            &mut (*desc_ptr).des0,
            DES0_OWN | DES0_CH | DES0_FS | DES0_LD,
        );
        core::ptr::write_volatile(&mut (*desc_ptr).des1, (aligned as u32) & 0x1FFF);
        core::ptr::write_volatile(&mut (*desc_ptr).des2, buf_ptr);
        core::ptr::write_volatile(&mut (*desc_ptr).des3, 0);
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);

        cache_wb(desc_ptr as u32, 64);
        if is_write {
            cache_wb(buf_ptr, aligned as u32);
        } else {
            cache_inv(buf_ptr, aligned as u32);
        }

        sd.idsts().write(|w| w.bits(0xFFFF_FFFF));
        sd.dbaddr().write(|w| w.bits(desc_ptr as u32));
        // CTRL: bit 5 = dma_enable, bit 25 = use_internal_dmac.
        sd.ctrl().write(|w| w.bits((1 << 5) | (1 << 25)));
        // BMOD: bit 1 = fixed burst (fb), bit 7 = IDMAC enable (de).
        sd.bmod().write(|w| w.bits((1 << 1) | (1 << 7)));
        sd.pldmnd().write(|w| w.bits(1));
    }
}

fn stop_idmac() {
    let sd = SDHOST::regs();
    unsafe {
        // Match ESP-IDF `sdmmc_ll_stop_dma`: clear use_internal_dma, pulse dma_reset,
        // disable bmod.fb and bmod.enable.
        sd.ctrl().write(|w| w.bits(1 << 2)); // dma_reset
        for _ in 0..10_000 {
            if (sd.ctrl().read().bits() & (1 << 2)) == 0 {
                break;
            }
        }
        sd.bmod().write(|w| w.bits(0));
        sd.idsts().write(|w| w.bits(0xFFFF_FFFF));
    }
}

/// CMD53: IO_RW_EXTENDED read via internal DMA (IDMAC).
pub fn cmd53_read(
    func: u8,
    addr: u32,
    increment: bool,
    buf: &mut [u8],
) -> Result<(), &'static str> {
    if buf.is_empty() {
        return Ok(());
    }
    if buf.len() > 2048 {
        return Err("SDIO CMD53 read too large");
    }
    let sd = SDHOST::regs();
    wait_data_not_busy();
    reset_fifo();

    let (block_mode, count, total_bytes, blk_size) =
        if buf.len() >= SDIO_BLOCK_SIZE && buf.len().is_multiple_of(SDIO_BLOCK_SIZE) {
            let blocks = (buf.len() / SDIO_BLOCK_SIZE) as u32;
            (true, blocks, buf.len() as u32, SDIO_BLOCK_SIZE as u32)
        } else {
            let len = buf.len().min(512) as u32;
            let cnt = if len == 512 { 0 } else { len };
            (false, cnt, len, len)
        };

    unsafe {
        sd.blksiz().write(|w| w.bits(blk_size));
        sd.bytcnt().write(|w| w.bits(total_bytes));
        sd.rintsts().write(|w| w.bits(0xFFFF_FFFF));
    }
    prepare_idmac(total_bytes as usize, false);

    let arg = ((func as u32 & 0x7) << 28)
        | ((block_mode as u32) << 27)
        | ((increment as u32) << 26)
        | ((addr & 0x1FFFF) << 9)
        | (count & 0x1FF);

    unsafe {
        sd.cmdarg().write(|w| w.bits(arg));
        sd.cmd().write(|w| {
            w.bits(
                CMD_START
                    | CMD_USE_HOLD
                    | CMD_WAIT_PRVDATA
                    | CMD_DATA_EXP
                    | CMD_RESP_EXP
                    | CMD_CHECK_CRC
                    | (SLOT << 16)
                    | 53,
            )
        });
    }
    if let Err(e) = wait_cmd_accepted() {
        stop_idmac();
        return Err(e);
    }

    for _ in 0..250_000 {
        let st = sd.rintsts().read().bits();
        if (st & INT_ERR_MASK) != 0 {
            unsafe { sd.rintsts().write(|w| w.bits(0xFFFF_FFFF)) };
            stop_idmac();
            if (st & (1 << 12)) != 0 {
                // HLE: reset controller & FIFO so subsequent commands do not stall.
                sd.ctrl().modify(|_, w| {
                    w.controller_reset().set_bit();
                    w.fifo_reset().set_bit()
                });
                for _ in 0..10_000 {
                    let r = sd.ctrl().read();
                    if r.controller_reset().bit_is_clear() && r.fifo_reset().bit_is_clear() {
                        break;
                    }
                }
            }
            crate::kprintln!(
                "sdio: cmd53_read err rintsts={:#010x} len={} blk={}",
                st,
                total_bytes,
                block_mode as u8
            );
            return Err("SDIO CMD53 read error");
        }
        if (st & INT_DTO_DONE) != 0 {
            // Wait briefly for IDMAC to release descriptor ownership.
            let desc_addr = core::ptr::addr_of!(DMA_DESC) as u32;
            for _ in 0..10_000 {
                cache_inv(desc_addr, 64);
                let des0 = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(DMA_DESC.des0)) };
                if (des0 & DES0_OWN) == 0 {
                    break;
                }
            }
            core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
            let n = total_bytes as usize;
            unsafe {
                let src = core::ptr::addr_of!(DMA_BUF.0) as *const u8;
                cache_inv(src as u32, n as u32);
                core::ptr::copy_nonoverlapping(src, buf.as_mut_ptr(), n);
                sd.rintsts().write(|w| w.bits(0xFFFF_FFFF));
            }
            stop_idmac();
            return Ok(());
        }
    }
    stop_idmac();
    sd.ctrl().modify(|_, w| {
        w.controller_reset().set_bit();
        w.fifo_reset().set_bit()
    });
    for _ in 0..10_000 {
        let r = sd.ctrl().read();
        if r.controller_reset().bit_is_clear() && r.fifo_reset().bit_is_clear() {
            break;
        }
    }
    Err("SDIO CMD53 read timeout")
}

/// CMD53: IO_RW_EXTENDED write via PIO FIFO.
pub fn cmd53_write(func: u8, addr: u32, increment: bool, buf: &[u8]) -> Result<(), &'static str> {
    if buf.is_empty() {
        return Ok(());
    }
    let sd = SDHOST::regs();
    wait_data_not_busy();
    reset_fifo();

    let (block_mode, count, total_bytes, blk_size) =
        if buf.len() >= SDIO_BLOCK_SIZE && buf.len().is_multiple_of(SDIO_BLOCK_SIZE) {
            let blocks = (buf.len() / SDIO_BLOCK_SIZE) as u32;
            (true, blocks, buf.len() as u32, SDIO_BLOCK_SIZE as u32)
        } else {
            let len = buf.len().min(512) as u32;
            let cnt = if len == 512 { 0 } else { len };
            (false, cnt, len, len)
        };

    unsafe {
        sd.ctrl().write(|w| w.bits(0));
        sd.bmod().write(|w| w.bits(0));
        sd.blksiz().write(|w| w.bits(blk_size));
        sd.bytcnt().write(|w| w.bits(total_bytes));
        sd.rintsts().write(|w| w.bits(0xFFFF_FFFF));
    }

    let arg = (1 << 31)
        | ((func as u32 & 0x7) << 28)
        | ((block_mode as u32) << 27)
        | ((increment as u32) << 26)
        | ((addr & 0x1FFFF) << 9)
        | (count & 0x1FF);

    unsafe {
        sd.cmdarg().write(|w| w.bits(arg));
        sd.cmd().write(|w| {
            w.bits(
                CMD_START
                    | CMD_USE_HOLD
                    | CMD_WAIT_PRVDATA
                    | CMD_WRITE
                    | CMD_DATA_EXP
                    | CMD_RESP_EXP
                    | CMD_CHECK_CRC
                    | (SLOT << 16)
                    | 53,
            )
        });
    }
    wait_cmd_accepted()?;

    let mut pos = 0usize;
    let total = total_bytes as usize;
    for _ in 0..250_000 {
        let st = sd.rintsts().read().bits();
        if (st & INT_ERR_MASK) != 0 {
            crate::kprintln!(
                "sdio: CMD53 write err rintsts={:#010x} len={} addr={:#x}",
                st,
                total_bytes,
                addr
            );
            unsafe { sd.rintsts().write(|w| w.bits(0xFFFF_FFFF)) };
            return Err("SDIO CMD53 write error");
        }
        while pos < total && ((sd.status().read().bits() >> 17) & 0x1FFF) < 28 {
            let mut word = [0u8; 4];
            let take = (total - pos).min(4);
            word[..take].copy_from_slice(&buf[pos..pos + take]);
            unsafe { sd.buffifo().write(|w| w.bits(u32::from_le_bytes(word))) };
            pos += take;
        }
        if (st & INT_TXDR) != 0 {
            unsafe { sd.rintsts().write(|w| w.bits(INT_TXDR)) };
        }
        if (st & INT_DTO_DONE) != 0 && pos >= total {
            wait_data_not_busy();
            unsafe { sd.rintsts().write(|w| w.bits(0xFFFF_FFFF)) };
            return Ok(());
        }
    }
    crate::kprintln!(
        "sdio: CMD53 write timeout rintsts={:#010x} status={:#010x} pos={}/{}",
        sd.rintsts().read().bits(),
        sd.status().read().bits(),
        pos,
        total
    );
    Err("SDIO CMD53 write timeout")
}

/// Read CIS MANFID tuple (0x20) from Function 0 to identify the SDIO slave.
fn read_cis_manfid() -> (u16, u16) {
    let p0 = cmd52_read(0, 0x09).unwrap_or(0) as u32;
    let p1 = cmd52_read(0, 0x0A).unwrap_or(0) as u32;
    let p2 = cmd52_read(0, 0x0B).unwrap_or(0) as u32;
    let mut ptr = p0 | (p1 << 8) | (p2 << 16);
    if ptr == 0 || ptr > 0x17000 {
        return (0, 0);
    }
    for _ in 0..16 {
        let code = cmd52_read(0, ptr).unwrap_or(0xFF);
        if code == 0xFF || code == 0x00 {
            break;
        }
        let link = cmd52_read(0, ptr + 1).unwrap_or(0) as u32;
        if code == 0x20 && link >= 4 {
            let m0 = cmd52_read(0, ptr + 2).unwrap_or(0) as u16;
            let m1 = cmd52_read(0, ptr + 3).unwrap_or(0) as u16;
            let d0 = cmd52_read(0, ptr + 4).unwrap_or(0) as u16;
            let d1 = cmd52_read(0, ptr + 5).unwrap_or(0) as u16;
            return (m0 | (m1 << 8), d0 | (d1 << 8));
        }
        ptr += 2 + link;
    }
    (0, 0)
}

fn enumerate_sdio() -> Result<SdioCardInfo, &'static str> {
    let delay = Delay::new();
    let sd = SDHOST::regs();

    // Reset controller, FIFO, and DMA.
    sd.ctrl().modify(|_, w| {
        w.controller_reset().set_bit();
        w.fifo_reset().set_bit();
        w.dma_reset().set_bit()
    });
    for _ in 0..100_000 {
        let r = sd.ctrl().read();
        if r.controller_reset().bit_is_clear()
            && r.fifo_reset().bit_is_clear()
            && r.dma_reset().bit_is_clear()
        {
            break;
        }
    }

    // Initialise IDMAC (internal DMA), max timeouts, 1-bit bus width initially.
    unsafe {
        sd.ctrl().write(|w| w.bits(0));
        sd.bmod().write(|w| w.bits(1)); // SWR (software reset)
        for _ in 0..10_000 {
            if (sd.bmod().read().bits() & 1) == 0 {
                break;
            }
        }
        sd.idinten().write(|w| w.bits(0x103)); // NI | RI | TI
        sd.rst_n().write(|w| w.bits(0x3));
        sd.intmask().write(|w| w.bits(0));
        sd.rintsts().write(|w| w.bits(0xFFFF_FFFF));
        sd.tmout().write(|w| w.bits(0xFFFF_FF40));
        sd.ctype().write(|w| w.bits(0));
        sd.fifoth().write(|w| w.bits((15 << 16) | 16));
    }

    // Start at 400 kHz for SDIO card identification.
    set_card_clock_khz(400)?;
    delay.delay_millis(10);

    // Send 80 initialization clock cycles + CMD0 (GO_IDLE_STATE), plus SDIO
    // CCCR I/O Reset (CMD52 write 0x08 to addr 0x06) so an already-enumerated
    // C6 returns to IDLE state even without a hard GPIO54 reset.
    let _ = send_cmd_raw(0, 0, 1 << 15);
    delay.delay_millis(10);
    let _ = cmd52_write(0, 0x06, 0x08);
    delay.delay_millis(10);

    // CMD5 (IO_SEND_OP_COND) with arg=0 to probe OCR.
    let mut ocr = 0u32;
    let mut got_r4 = false;
    let mut last_err: &'static str = "ocr=0";
    let mut last_rintsts = 0u32;
    for _ in 0..40 {
        match send_cmd_raw(5, 0, CMD_RESP_EXP) {
            Ok(r4) => {
                ocr = r4 & 0x00FF_FFFF;
                if ocr != 0 {
                    got_r4 = true;
                    break;
                }
                last_err = "ocr=0";
            }
            Err(e) => {
                last_err = e;
                last_rintsts = sd.rintsts().read().bits();
            }
        }
        delay.delay_millis(25);
    }
    if !got_r4 {
        crate::kprintln!(
            "sdio: CMD5 failed ({}) rintsts={:#010x} status={:#010x} cdetect={:#x} clkena={:#x} clkdiv={:#x}",
            last_err,
            last_rintsts,
            sd.status().read().bits(),
            sd.cdetect().read().bits(),
            sd.clkena().read().bits(),
            sd.clkdiv().read().bits()
        );
        return Err("ESP32-C6 did not respond to SDIO CMD5");
    }

    // CMD5 with voltage window (3.3V = 0x0030_0000) until IORDY (bit 31) sets.
    let mut ready = false;
    for _ in 0..40 {
        if let Ok(r4) = send_cmd_raw(5, 0x0030_0000, CMD_RESP_EXP) {
            if (r4 & (1 << 31)) != 0 {
                ready = true;
                break;
            }
        }
        delay.delay_millis(20);
    }
    if !ready {
        return Err("ESP32-C6 SDIO IORDY timeout");
    }

    // CMD3: SEND_RELATIVE_ADDR
    let r6 = send_cmd_raw(3, 0, CMD_RESP_EXP | CMD_CHECK_CRC).map_err(|_| "SDIO CMD3 failed")?;
    let rca = ((r6 >> 16) & 0xFFFF) as u16;

    // CMD7: SELECT_CARD
    send_cmd_raw(7, (rca as u32) << 16, CMD_RESP_EXP | CMD_CHECK_CRC)
        .map_err(|_| "SDIO CMD7 failed")?;

    let cccr_rev = cmd52_read(0, 0x00).map_err(|_| "SDIO CCCR read failed")?;
    let (manfid, prodid) = read_cis_manfid();

    // Enable I/O Function 1 (CCCR reg 0x02 = 0x02) and wait for IOR1 (reg 0x03 bit 1).
    cmd52_write(0, 0x02, 0x02).map_err(|_| "SDIO FN1 enable failed")?;
    let mut fn1_ready = false;
    for _ in 0..200 {
        if let Ok(v) = cmd52_read(0, 0x03) {
            if (v & 0x02) != 0 {
                fn1_ready = true;
                break;
            }
        }
        delay.delay_millis(15);
    }
    if !fn1_ready {
        return Err("SDIO Function 1 ready timeout");
    }

    // Enable Master + Function 1 interrupts on slave (CCCR 0x04 = 0x03).
    cmd52_write(0, 0x04, 0x03).map_err(|_| "SDIO INT enable failed")?;

    // Switch to 4-bit SDIO bus width (CCCR 0x07 = 0x02) and Slot 1 4-bit in SDHOST.
    cmd52_write(0, 0x07, 0x02).map_err(|_| "SDIO 4-bit mode failed")?;
    unsafe {
        sd.ctype().write(|w| w.bits(1 << SLOT));
    }

    // Set Function 1 block size = 512 bytes (FBR1 0x110..0x111).
    cmd52_write(0, 0x110, (SDIO_BLOCK_SIZE & 0xFF) as u8)
        .map_err(|_| "SDIO FBR1 blksiz lo failed")?;
    cmd52_write(0, 0x111, ((SDIO_BLOCK_SIZE >> 8) & 0xFF) as u8)
        .map_err(|_| "SDIO FBR1 blksiz hi failed")?;

    // Ramp SDIO clock to 20 MHz.
    let clock_khz = set_card_clock_khz(20_000)?;

    Ok(SdioCardInfo {
        rca,
        ocr,
        cccr_rev,
        manfid,
        prodid,
        bus_width: 4,
        clock_khz,
    })
}

/// Initialise SDHOST Slot 1 and enumerate the already-booted ESP32-C6 SDIO slave.
///
/// Keeping C6_RESET (GPIO54) high avoids triggering a C6 RF calibration inrush
/// spike while the 7" LCD is active on USB power. Use `reset_and_reinit()` to
/// explicitly hard-reset the ESP32-C6.
pub fn init(profile: C6Profile) -> Result<SdioCardInfo, &'static str> {
    let reset_pin = Output::new(
        unsafe { AnyPin::steal(profile.reset) },
        Level::High,
        OutputConfig::default(),
    );
    // GPIO6 is wired to C6 IO2, the co-processor's host-wakeup output. The P4
    // must listen on this line, not drive against the C6.
    let _wake = Input::new(
        unsafe { AnyPin::steal(6) },
        InputConfig::default().with_pull(Pull::Up),
    );
    core::mem::forget(_wake);

    enable_sdhost_clocks_and_reset();
    configure_clk_pin(profile.clk);
    configure_bidir_pin(profile.cmd, SIG_SD_CMD_2);
    configure_bidir_pin(profile.d0, SIG_SD_D0_2);
    configure_bidir_pin(profile.d1, SIG_SD_D1_2);
    configure_bidir_pin(profile.d2, SIG_SD_D2_2);
    configure_bidir_pin(profile.d3, SIG_SD_D3_2);

    // Tie Slot 1 control inputs to constant levels matching ESP-IDF:
    // card_detect_n = 0 (card present), card_int_n = 1, write_protect = 0.
    // Note: `func_in_sel_cfg` is 1-based on ESP32-P4 (`signal - 1`).
    let gpio = GPIO::regs();
    gpio.func_in_sel_cfg(SIG_SD_CD_N_2 - 1)
        .modify(|_, w| unsafe {
            w.in_sel().bits(GPIO_MATRIX_CONST_ZERO);
            w.sel().set_bit()
        });
    gpio.func_in_sel_cfg(SIG_SD_INT_N_2 - 1)
        .modify(|_, w| unsafe {
            w.in_sel().bits(GPIO_MATRIX_CONST_ONE);
            w.sel().set_bit()
        });
    gpio.func_in_sel_cfg(SIG_SD_WP_2 - 1).modify(|_, w| unsafe {
        w.in_sel().bits(GPIO_MATRIX_CONST_ZERO);
        w.sel().set_bit()
    });

    Delay::new().delay_millis(50);

    let mut res = enumerate_sdio();
    SDIO.with(|slot| {
        *slot = Some(SdioState {
            profile,
            reset_pin,
            info: res.ok(),
        });
    });

    // On a warm P4 reboot (e.g. right after `espflash`), the C6 may still be in
    // 4-bit active mode and ignore 1-bit CMD5. Automatically issue one clean
    // GPIO54 reset + re-enumeration so Wi-Fi/BLE come up reliably on every boot.
    if res.is_err() {
        res = reset_and_reinit();
    }
    res
}

/// Hard-reset ESP32-C6 via GPIO54 and re-enumerate SDIO.
pub fn reset_and_reinit() -> Result<SdioCardInfo, &'static str> {
    SDIO.with(|slot| {
        if let Some(st) = slot.as_mut() {
            st.reset_pin.set_low();
        }
    });
    let delay = Delay::new();
    delay.delay_millis(30);
    SDIO.with(|slot| {
        if let Some(st) = slot.as_mut() {
            st.reset_pin.set_high();
        }
    });
    delay.delay_millis(900);

    enable_sdhost_clocks_and_reset();
    let res = enumerate_sdio();
    SDIO.with(|slot| {
        if let Some(st) = slot.as_mut() {
            st.info = res.ok();
        }
    });
    res
}

pub fn info() -> Option<SdioCardInfo> {
    SDIO.with(|slot| slot.as_ref().and_then(|s| s.info))
}
