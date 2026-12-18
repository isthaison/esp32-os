//! Bare-metal MicroSD card driver (SPI mode + FAT32 root directory reader).
//!
//! Works across both ESP32-P4 (Slot 0 pins: CLK=43, CMD/MOSI=44, D0/MISO=39,
//! D3/CS=42 with internal LDO4 3.3V) and ESP32-S3 boards without conflicting
//! with the ESP32-C6 SDIO Slot 1 controller.

use alloc::vec;
use alloc::vec::Vec;

use esp_hal::delay::Delay;
use esp_hal::gpio::{AnyPin, Input, InputConfig, Level, Output, OutputConfig, Pull};

use crate::kernel::sync::Mutex;

pub const MAX_SD_FILES: usize = 16;

#[derive(Clone, Copy)]
pub struct SdCardProfile {
    pub sck: u8,
    pub mosi: u8,
    pub miso: u8,
    pub cs: u8,
    pub ldo4_3v3: bool,
    /// Drive CS via CH422G I2C IO expander `EXIO4` (Waveshare ESP32-S3-Touch-LCD-4.3).
    pub ch422g_cs: bool,
}

#[derive(Clone, Copy)]
pub struct SdFile {
    pub name: [u8; 32],
    pub name_len: usize,
    pub size: u32,
    pub is_dir: bool,
    pub first_cluster: u32,
}

impl SdFile {
    pub const fn empty() -> Self {
        Self {
            name: [0; 32],
            name_len: 0,
            size: 0,
            is_dir: false,
            first_cluster: 0,
        }
    }

    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len.min(self.name.len())]).unwrap_or("")
    }
}

#[derive(Clone, Copy)]
pub struct SdInfo {
    pub mounted: bool,
    pub sdhc: bool,
    pub capacity_mib: u32,
    pub label: [u8; 11],
    pub label_len: usize,
    pub file_count: usize,
    pub fs_kind: &'static str,
}

impl SdInfo {
    pub const fn unmounted() -> Self {
        Self {
            mounted: false,
            sdhc: false,
            capacity_mib: 0,
            label: [0; 11],
            label_len: 0,
            file_count: 0,
            fs_kind: "None",
        }
    }

    pub fn label_str(&self) -> &str {
        core::str::from_utf8(&self.label[..self.label_len.min(self.label.len())]).unwrap_or("SDCARD")
    }
}

#[derive(Clone, Copy)]
struct FatGeom {
    is_fat32: bool,
    fat_lba: u32,
    first_data_lba: u32,
    sec_per_clus: u32,
}

impl FatGeom {
    const fn empty() -> Self {
        Self {
            is_fat32: false,
            fat_lba: 0,
            first_data_lba: 0,
            sec_per_clus: 0,
        }
    }
}

struct SdState {
    profile: Option<SdCardProfile>,
    info: SdInfo,
    files: [Option<SdFile>; MAX_SD_FILES],
    geom: FatGeom,
}

impl SdState {
    const fn new() -> Self {
        Self {
            profile: None,
            info: SdInfo::unmounted(),
            files: [None; MAX_SD_FILES],
            geom: FatGeom::empty(),
        }
    }
}

static SD: Mutex<SdState> = Mutex::new(SdState::new());

struct SoftSpi {
    sck: Output<'static>,
    mosi: Output<'static>,
    miso: Input<'static>,
    cs: Option<Output<'static>>,
    ch422g_cs: bool,
    slow: bool,
    delay: Delay,
}

impl SoftSpi {
    fn new(p: SdCardProfile) -> Self {
        let sck = Output::new(unsafe { AnyPin::steal(p.sck) }, Level::Low, OutputConfig::default());
        let mosi = Output::new(unsafe { AnyPin::steal(p.mosi) }, Level::High, OutputConfig::default());
        let miso = Input::new(
            unsafe { AnyPin::steal(p.miso) },
            InputConfig::default().with_pull(Pull::Up),
        );
        let cs = if p.ch422g_cs {
            #[cfg(feature = "drv-ch422g")]
            let _ = crate::drivers::ch422g::set_sd_cs(true);
            None
        } else {
            Some(Output::new(
                unsafe { AnyPin::steal(p.cs) },
                Level::High,
                OutputConfig::default(),
            ))
        };
        Self {
            sck,
            mosi,
            miso,
            cs,
            ch422g_cs: p.ch422g_cs,
            slow: true,
            delay: Delay::new(),
        }
    }

    #[inline(always)]
    fn cs_high(&mut self) {
        if self.ch422g_cs {
            #[cfg(feature = "drv-ch422g")]
            let _ = crate::drivers::ch422g::set_sd_cs(true);
        } else if let Some(ref mut pin) = self.cs {
            pin.set_high();
        }
    }

    #[inline(always)]
    fn cs_low(&mut self) {
        if self.ch422g_cs {
            #[cfg(feature = "drv-ch422g")]
            let _ = crate::drivers::ch422g::set_sd_cs(false);
        } else if let Some(ref mut pin) = self.cs {
            pin.set_low();
        }
    }

    #[inline(always)]
    fn xfer(&mut self, tx: u8) -> u8 {
        let mut rx = 0u8;
        for bit in (0..8).rev() {
            if (tx & (1 << bit)) != 0 {
                self.mosi.set_high();
            } else {
                self.mosi.set_low();
            }
            if self.slow {
                self.delay.delay_micros(5);
            }
            self.sck.set_high();
            if self.miso.is_high() {
                rx |= 1 << bit;
            }
            if self.slow {
                self.delay.delay_micros(5);
            }
            self.sck.set_low();
        }
        rx
    }

    fn select(&mut self) {
        self.cs_low();
        let _ = self.xfer(0xFF);
    }

    fn deselect(&mut self) {
        self.cs_high();
        let _ = self.xfer(0xFF);
    }

    fn send_cmd(&mut self, cmd: u8, arg: u32, crc: u8) -> u8 {
        self.deselect();
        self.select();
        let _ = self.xfer(0x40 | (cmd & 0x3F));
        let _ = self.xfer((arg >> 24) as u8);
        let _ = self.xfer((arg >> 16) as u8);
        let _ = self.xfer((arg >> 8) as u8);
        let _ = self.xfer(arg as u8);
        let _ = self.xfer(crc);
        for _ in 0..16 {
            let r = self.xfer(0xFF);
            if (r & 0x80) == 0 {
                return r;
            }
        }
        0xFF
    }

    fn read_data_block(&mut self, buf: &mut [u8]) -> Result<(), &'static str> {
        let mut token = 0xFF;
        for _ in 0..10_000 {
            token = self.xfer(0xFF);
            if token != 0xFF {
                break;
            }
        }
        if token != 0xFE {
            return Err("SD data token timeout");
        }
        for b in buf.iter_mut() {
            *b = self.xfer(0xFF);
        }
        // Discard 16-bit CRC
        let _ = self.xfer(0xFF);
        let _ = self.xfer(0xFF);
        Ok(())
    }

    fn read_sector(&mut self, lba: u32, sdhc: bool, buf: &mut [u8; 512]) -> Result<(), &'static str> {
        let addr = if sdhc { lba } else { lba.saturating_mul(512) };
        let r = self.send_cmd(17, addr, 0xFF);
        if r != 0x00 {
            self.deselect();
            return Err("SD CMD17 failed");
        }
        let res = self.read_data_block(buf);
        self.deselect();
        res
    }
}

fn parse_csd_capacity_mib(csd: &[u8; 16]) -> u32 {
    let csd_ver = (csd[0] >> 6) & 0x03;
    if csd_ver == 1 {
        // CSD Version 2.0 (SDHC / SDXC): capacity = (C_SIZE + 1) * 512 KiB
        let c_size = (((csd[7] & 0x3F) as u32) << 16) | ((csd[8] as u32) << 8) | (csd[9] as u32);
        (c_size + 1) / 2
    } else {
        // CSD Version 1.0 (SDSC)
        let read_bl_len = (csd[5] & 0x0F) as u32;
        let c_size = (((csd[6] & 0x03) as u32) << 10)
            | ((csd[7] as u32) << 2)
            | (((csd[8] >> 6) & 0x03) as u32);
        let c_size_mult = (((csd[9] & 0x03) as u32) << 1) | (((csd[10] >> 7) & 0x01) as u32);
        let blocks = (c_size + 1) << (c_size_mult + 2);
        let bytes_kib = (blocks << read_bl_len) >> 10;
        bytes_kib / 1024
    }
}

const MAX_LFN_UNITS: usize = 65; // 5 VFAT LFN entries * 13 UTF-16LE chars
const MAX_ROOT_SCAN_SECS: usize = 16;

struct LfnState {
    active: bool,
    expected_seq: u8,
    chksum: u8,
    units: [u16; MAX_LFN_UNITS],
    max_written: usize,
    nul_idx: usize,
}

impl LfnState {
    const fn new() -> Self {
        Self {
            active: false,
            expected_seq: 0,
            chksum: 0,
            units: [0xFFFF; MAX_LFN_UNITS],
            max_written: 0,
            nul_idx: MAX_LFN_UNITS,
        }
    }

    fn reset(&mut self) {
        self.active = false;
        self.expected_seq = 0;
    }

    /// Feed a 32-byte VFAT LFN directory entry (`attr & 0x3F == 0x0F`).
    fn feed(&mut self, ent: &[u8]) {
        const LFN_OFFSETS: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
        let ord = ent[0];
        let is_last = (ord & 0x40) != 0;
        let seq = ord & 0x1F;
        if !(1..=20).contains(&seq) || ent[12] != 0 || ent[26] != 0 || ent[27] != 0 {
            self.reset();
            return;
        }
        if is_last {
            self.active = true;
            self.chksum = ent[13];
            self.expected_seq = seq - 1;
            self.units.fill(0xFFFF);
            self.max_written = 0;
            self.nul_idx = MAX_LFN_UNITS;
        } else if !self.active || seq != self.expected_seq || ent[13] != self.chksum {
            self.reset();
            return;
        } else {
            self.expected_seq = seq - 1;
        }

        let base = ((seq as usize) - 1) * 13;
        for (k, &pos) in LFN_OFFSETS.iter().enumerate() {
            let idx = base + k;
            let unit = u16::from_le_bytes([ent[pos], ent[pos + 1]]);
            if unit == 0x0000 {
                if idx < self.nul_idx {
                    self.nul_idx = idx;
                }
                break;
            }
            if unit == 0xFFFF {
                break;
            }
            if idx < MAX_LFN_UNITS {
                self.units[idx] = unit;
                if idx + 1 > self.max_written {
                    self.max_written = idx + 1;
                }
            }
        }
    }

    /// Decode the accumulated LFN if its sequence is complete and matches the 8.3 checksum.
    fn take_if_valid(&mut self, short_name: &[u8]) -> Option<([u8; 32], usize)> {
        let valid =
            self.active && self.expected_seq == 0 && self.chksum == short_name_checksum(short_name);
        let len = self.nul_idx.min(self.max_written);
        self.reset();
        if !valid || len == 0 {
            return None;
        }
        decode_lfn_units(&self.units[..len])
    }
}

fn short_name_checksum(short_name: &[u8]) -> u8 {
    let mut sum = 0u8;
    for &b in &short_name[..11] {
        sum = sum.rotate_right(1).wrapping_add(b);
    }
    sum
}

fn floor_char_boundary(bytes: &[u8], limit: usize) -> usize {
    let mut i = limit.min(bytes.len());
    while i > 0 && i < bytes.len() && (bytes[i] & 0xC0) == 0x80 {
        i -= 1;
    }
    i
}

fn decode_lfn_units(units: &[u16]) -> Option<([u8; 32], usize)> {
    let mut utf8 = [0u8; 96];
    let mut ulen = 0usize;
    let mut idx = 0usize;
    while idx < units.len() {
        let u = units[idx];
        idx += 1;
        let ch = if (0xD800..=0xDBFF).contains(&u) {
            if idx < units.len() && (0xDC00..=0xDFFF).contains(&units[idx]) {
                let hi = (u as u32) - 0xD800;
                let lo = (units[idx] as u32) - 0xDC00;
                idx += 1;
                core::char::from_u32(0x10000 + ((hi << 10) | lo))
            } else {
                None
            }
        } else if (0xDC00..=0xDFFF).contains(&u) {
            None
        } else {
            core::char::from_u32(u as u32)
        };
        let Some(c) = ch else { continue };
        let mut tmp = [0u8; 4];
        let enc = c.encode_utf8(&mut tmp).as_bytes();
        if ulen + enc.len() > utf8.len() {
            break;
        }
        utf8[ulen..ulen + enc.len()].copy_from_slice(enc);
        ulen += enc.len();
    }
    if ulen == 0 {
        return None;
    }

    let mut out = [0u8; 32];
    let out_len = if ulen <= out.len() {
        out[..ulen].copy_from_slice(&utf8[..ulen]);
        ulen
    } else if let Some(dot) = utf8[..ulen].iter().rposition(|&b| b == b'.') {
        let ext = &utf8[dot..ulen];
        if ext.len() >= 2 && ext.len() <= 6 && dot > 0 {
            let keep = floor_char_boundary(&utf8[..dot], out.len() - ext.len());
            out[..keep].copy_from_slice(&utf8[..keep]);
            out[keep..keep + ext.len()].copy_from_slice(ext);
            keep + ext.len()
        } else {
            let keep = floor_char_boundary(&utf8[..ulen], out.len());
            out[..keep].copy_from_slice(&utf8[..keep]);
            keep
        }
    } else {
        let keep = floor_char_boundary(&utf8[..ulen], out.len());
        out[..keep].copy_from_slice(&utf8[..keep]);
        keep
    };
    if out_len == 0 {
        None
    } else {
        Some((out, out_len))
    }
}

fn parse_83_name(raw: &[u8], nt_res: u8) -> ([u8; 32], usize) {
    let mut out = [0u8; 32];
    let mut len = 0usize;
    let lower_base = (nt_res & 0x08) != 0;
    let lower_ext = (nt_res & 0x10) != 0;
    let mut base_end = 8;
    while base_end > 0 && raw[base_end - 1] == b' ' {
        base_end -= 1;
    }
    for &b in &raw[..base_end] {
        if len < out.len() {
            out[len] = if lower_base { b.to_ascii_lowercase() } else { b };
            len += 1;
        }
    }
    let mut ext_end = 3;
    while ext_end > 0 && raw[8 + ext_end - 1] == b' ' {
        ext_end -= 1;
    }
    if ext_end > 0 && len < out.len() {
        out[len] = b'.';
        len += 1;
        for &b in &raw[8..8 + ext_end] {
            if len < out.len() {
                out[len] = if lower_ext { b.to_ascii_lowercase() } else { b };
                len += 1;
            }
        }
    }
    (out, len)
}

fn parse_fat_root(
    spi: &mut SoftSpi,
    sdhc: bool,
    info: &mut SdInfo,
    files: &mut [Option<SdFile>; MAX_SD_FILES],
    geom: &mut FatGeom,
) {
    *geom = FatGeom::empty();
    let mut sec = [0u8; 512];
    if spi.read_sector(0, sdhc, &mut sec).is_err() {
        return;
    }
    if sec[510] != 0x55 || sec[511] != 0xAA {
        info.fs_kind = "RAW";
        return;
    }

    // Check if Sector 0 is MBR (partition entry 0) or direct VBR (BPB)
    let mut part_lba = 0u32;
    let is_vbr = (&sec[54..57] == b"FAT") || (&sec[82..87] == b"FAT32");
    if !is_vbr {
        for p in 0..4 {
            let off = 446 + p * 16;
            let ptype = sec[off + 4];
            if matches!(ptype, 0x04 | 0x06 | 0x0B | 0x0C | 0x0E) {
                part_lba = u32::from_le_bytes([
                    sec[off + 8],
                    sec[off + 9],
                    sec[off + 10],
                    sec[off + 11],
                ]);
                break;
            }
        }
        if part_lba == 0 || spi.read_sector(part_lba, sdhc, &mut sec).is_err() {
            info.fs_kind = "MBR";
            return;
        }
    }

    let bytes_per_sec = u16::from_le_bytes([sec[11], sec[12]]) as u32;
    let sec_per_clus = sec[13] as u32;
    let rsvd_secs = u16::from_le_bytes([sec[14], sec[15]]) as u32;
    let num_fats = sec[16] as u32;
    let root_ent_cnt = u16::from_le_bytes([sec[17], sec[18]]) as u32;
    let fat_sz16 = u16::from_le_bytes([sec[22], sec[23]]) as u32;
    let fat_sz32 = u32::from_le_bytes([sec[36], sec[37], sec[38], sec[39]]);

    if bytes_per_sec != 512 || sec_per_clus == 0 || num_fats == 0 {
        info.fs_kind = "Unknown";
        return;
    }

    let (mut cur_clus, mut cur_lba, mut rem_fat16_secs, is_fat32) = if fat_sz16 == 0 && fat_sz32 > 0 {
        let root_clus = u32::from_le_bytes([sec[44], sec[45], sec[46], sec[47]]);
        let fat_lba = part_lba + rsvd_secs;
        let first_data = fat_lba + num_fats * fat_sz32;
        info.fs_kind = "FAT32";
        *geom = FatGeom {
            is_fat32: true,
            fat_lba,
            first_data_lba: first_data,
            sec_per_clus,
        };
        // Copy FAT32 volume label at offset 71..82
        let mut llen = 11;
        while llen > 0 && sec[71 + llen - 1] == b' ' {
            llen -= 1;
        }
        info.label[..llen].copy_from_slice(&sec[71..71 + llen]);
        info.label_len = llen;
        (root_clus, 0, 0, true)
    } else if fat_sz16 > 0 && root_ent_cnt > 0 {
        let fat_lba = part_lba + rsvd_secs;
        let lba = fat_lba + num_fats * fat_sz16;
        let root_secs = (root_ent_cnt * 32).div_ceil(512);
        info.fs_kind = "FAT16";
        *geom = FatGeom {
            is_fat32: false,
            fat_lba,
            first_data_lba: lba + root_secs,
            sec_per_clus,
        };
        let mut llen = 11;
        while llen > 0 && sec[43 + llen - 1] == b' ' {
            llen -= 1;
        }
        info.label[..llen].copy_from_slice(&sec[43..43 + llen]);
        info.label_len = llen;
        (0, lba, root_secs.min(MAX_ROOT_SCAN_SECS as u32), false)
    } else {
        info.fs_kind = "Other";
        return;
    };

    let mut count = 0usize;
    let mut clus_sec = 0u32;
    let mut lfn = LfnState::new();

    for _ in 0..MAX_ROOT_SCAN_SECS {
        if count >= MAX_SD_FILES {
            break;
        }
        let sector_lba = if is_fat32 {
            if cur_clus < 2 {
                break;
            }
            let lba = geom.first_data_lba + (cur_clus - 2) * sec_per_clus + clus_sec;
            clus_sec += 1;
            if clus_sec >= sec_per_clus {
                clus_sec = 0;
                cur_clus = next_fat_cluster(spi, sdhc, *geom, cur_clus).unwrap_or(0);
            }
            lba
        } else {
            if rem_fat16_secs == 0 {
                break;
            }
            let lba = cur_lba;
            cur_lba += 1;
            rem_fat16_secs -= 1;
            lba
        };

        if spi.read_sector(sector_lba, sdhc, &mut sec).is_err() {
            break;
        }
        for e in 0..16 {
            let off = e * 32;
            let first = sec[off];
            if first == 0x00 {
                info.file_count = count;
                return;
            }
            if first == 0xE5 {
                lfn.reset();
                continue;
            }
            let attr = sec[off + 11];
            if (attr & 0x3F) == 0x0F {
                lfn.feed(&sec[off..off + 32]);
                continue;
            }
            if (attr & 0x08) != 0 || (attr & 0x06) != 0 {
                lfn.reset();
                continue;
            }
            let lfn_name = lfn.take_if_valid(&sec[off..off + 11]);
            let (name, name_len) = lfn_name.unwrap_or_else(|| parse_83_name(&sec[off..off + 11], sec[off + 12]));
            let name_s = core::str::from_utf8(&name[..name_len]).unwrap_or("");
            if name_len == 0 || name_s == "." || name_s == ".." || name_s.starts_with("._") {
                continue;
            }
            let clus_hi = if is_fat32 {
                u16::from_le_bytes([sec[off + 20], sec[off + 21]]) as u32
            } else {
                0
            };
            let clus_lo = u16::from_le_bytes([sec[off + 26], sec[off + 27]]) as u32;
            let first_cluster = (clus_hi << 16) | clus_lo;
            let size = u32::from_le_bytes([
                sec[off + 28],
                sec[off + 29],
                sec[off + 30],
                sec[off + 31],
            ]);
            files[count] = Some(SdFile {
                name,
                name_len,
                size,
                is_dir: (attr & 0x10) != 0,
                first_cluster,
            });
            count += 1;
            if count >= MAX_SD_FILES {
                break;
            }
        }
    }
    info.file_count = count;
}

/// Probe and mount the external MicroSD card.
pub fn init(profile: SdCardProfile) -> Result<SdInfo, &'static str> {
    SD.with(|st| st.profile = Some(profile));
    probe_and_mount(profile)
}

/// Re-probe and remount the external MicroSD card using the board's saved profile.
pub fn remount() -> Result<SdInfo, &'static str> {
    let profile = SD.with(|st| st.profile).ok_or("No SD card slot configured")?;
    probe_and_mount(profile)
}

#[cfg(feature = "chip-esp32p4")]
fn enable_p4_ldo4_3v3(delay: &Delay) {
    // ESP32-P4-Function-EV V1.4:
    // 1. Internal LDO_VO4 (PMU EXT_LDO_P1_0P2A) powers VDD_IO_5 (GPIO39-48) & SD slot at 3.3V.
    //    Mirrors esp-idf `ldo_ll` / `vendor/esp-hal/src/sdmmc/esp32p4.rs`:
    //    `force_tieh_sel = 1`, `tieh_sel = 0` selects `tieh`, `tieh = 1` ties output to 3.3V.
    let pmu = esp_hal::peripherals::PMU::regs();
    pmu.ext_ldo_p1_0p2a_ana().modify(|_, w| {
        w.ana_0p2a_en_cur_lim_1().set_bit();
        w.ana_0p2a_en_vdet_1().set_bit()
    });
    pmu.ext_ldo_p1_0p2a().modify(|_, w| {
        w._0p2a_force_tieh_sel_1().set_bit();
        unsafe { w._0p2a_tieh_sel_1().bits(0) };
        w._0p2a_tieh_1().set_bit();
        w._0p2a_xpd_1().set_bit()
    });
    delay.delay_micros(500);
    // Drop inrush current limit once the output capacitor has charged.
    pmu.ext_ldo_p1_0p2a_ana()
        .modify(|_, w| w.ana_0p2a_en_cur_lim_1().clear_bit());
    delay.delay_millis(2);

    // 2. Keep unused SDMMC DAT1 (GPIO40) & DAT2 (GPIO41) pulled high for clean SPI mode
    let d1 = Input::new(unsafe { AnyPin::steal(40) }, InputConfig::default().with_pull(Pull::Up));
    let d2 = Input::new(unsafe { AnyPin::steal(41) }, InputConfig::default().with_pull(Pull::Up));
    core::mem::forget(d1);
    core::mem::forget(d2);

    // 3. GPIO45 = SD_PWRn (active-LOW power switch MOSFET for MicroSD slot on Function-EV V1.4).
    //    Power-cycle cleanly (HIGH 25ms -> LOW 35ms) so the card resets cleanly into idle.
    let mut sd_pwr_n = Output::new(unsafe { AnyPin::steal(45) }, Level::High, OutputConfig::default());
    delay.delay_millis(25);
    sd_pwr_n.set_low();
    delay.delay_millis(35);
    core::mem::forget(sd_pwr_n);
}

fn probe_and_mount(profile: SdCardProfile) -> Result<SdInfo, &'static str> {
    let delay = Delay::new();
    #[cfg(feature = "chip-esp32p4")]
    if profile.ldo4_3v3 {
        enable_p4_ldo4_3v3(&delay);
    }
    delay.delay_millis(10);

    let mut spi = SoftSpi::new(profile);
    // >= 80 dummy clocks with CS high and MOSI high to enter SPI mode
    spi.cs_high();
    spi.mosi.set_high();
    for _ in 0..16 {
        let _ = spi.xfer(0xFF);
    }

    // CMD0: GO_IDLE_STATE (clean CS low -> 0x40 0x00 0x00 0x00 0x00 0x95)
    let mut r1 = 0xFF;
    for _ in 0..8 {
        spi.cs_high();
        let _ = spi.xfer(0xFF);
        spi.cs_low();
        let _ = spi.xfer(0x40);
        let _ = spi.xfer(0x00);
        let _ = spi.xfer(0x00);
        let _ = spi.xfer(0x00);
        let _ = spi.xfer(0x00);
        let _ = spi.xfer(0x95);
        for _ in 0..32 {
            let r = spi.xfer(0xFF);
            if (r & 0x80) == 0 {
                r1 = r;
                break;
            }
        }
        if r1 == 0x01 {
            break;
        }
        delay.delay_millis(5);
    }
    if r1 != 0x01 {
        spi.deselect();
        crate::kprintln!("sdcard: CMD0 failed (r1=0x{:02X})", r1);
        SD.with(|st| {
            st.info = SdInfo::unmounted();
            st.files = [None; MAX_SD_FILES];
        });
        return Err("No SD card detected");
    }

    // CMD8: SEND_IF_COND (2.7-3.6V, check pattern 0xAA)
    let r8 = spi.send_cmd(8, 0x0000_01AA, 0x87);
    let mut sd_v2 = false;
    if r8 == 0x01 {
        let _b0 = spi.xfer(0xFF);
        let _b1 = spi.xfer(0xFF);
        let b2 = spi.xfer(0xFF);
        let b3 = spi.xfer(0xFF);
        if (b2 & 0x0F) == 0x01 && b3 == 0xAA {
            sd_v2 = true;
        }
    }
    spi.deselect();

    // ACMD41: initialize card
    let mut ready = false;
    let hcs = if sd_v2 { 0x4000_0000 } else { 0 };
    for _ in 0..100 {
        let _ = spi.send_cmd(55, 0, 0x65);
        let r = spi.send_cmd(41, hcs, 0x77);
        spi.deselect();
        if r == 0x00 {
            ready = true;
            break;
        }
        delay.delay_millis(10);
    }
    if !ready {
        SD.with(|st| {
            st.info = SdInfo::unmounted();
            st.files = [None; MAX_SD_FILES];
        });
        return Err("SD card init timeout");
    }

    // CMD58: READ_OCR -> check CCS (SDHC/SDXC)
    let mut sdhc = false;
    if spi.send_cmd(58, 0, 0xFD) == 0x00 {
        let ocr0 = spi.xfer(0xFF);
        let _ = spi.xfer(0xFF);
        let _ = spi.xfer(0xFF);
        let _ = spi.xfer(0xFF);
        sdhc = (ocr0 & 0x40) != 0;
    }
    spi.deselect();

    // Switch to fast clock now that card is initialized
    spi.slow = false;

    // CMD9: SEND_CSD -> card capacity
    let mut capacity_mib = 0u32;
    if spi.send_cmd(9, 0, 0xAF) == 0x00 {
        let mut csd = [0u8; 16];
        if spi.read_data_block(&mut csd).is_ok() {
            capacity_mib = parse_csd_capacity_mib(&csd);
        }
    }
    spi.deselect();

    let mut info = SdInfo {
        mounted: true,
        sdhc,
        capacity_mib,
        label: [0; 11],
        label_len: 0,
        file_count: 0,
        fs_kind: "RAW",
    };
    let mut files = [None; MAX_SD_FILES];
    let mut geom = FatGeom::empty();
    parse_fat_root(&mut spi, sdhc, &mut info, &mut files, &mut geom);

    SD.with(|st| {
        st.info = info;
        st.files = files;
        st.geom = geom;
    });
    Ok(info)
}

fn next_fat_cluster(spi: &mut SoftSpi, sdhc: bool, geom: FatGeom, clus: u32) -> Option<u32> {
    let mut fat_sec = [0u8; 512];
    if geom.is_fat32 {
        let fat_offset = clus.saturating_mul(4);
        let lba = geom.fat_lba + fat_offset / 512;
        let ent = (fat_offset % 512) as usize;
        spi.read_sector(lba, sdhc, &mut fat_sec).ok()?;
        let next = u32::from_le_bytes([fat_sec[ent], fat_sec[ent + 1], fat_sec[ent + 2], fat_sec[ent + 3]])
            & 0x0FFF_FFFF;
        if next >= 2 && next < 0x0FFF_FFF8 {
            Some(next)
        } else {
            None
        }
    } else {
        let fat_offset = clus.saturating_mul(2);
        let lba = geom.fat_lba + fat_offset / 512;
        let ent = (fat_offset % 512) as usize;
        spi.read_sector(lba, sdhc, &mut fat_sec).ok()?;
        let next = u16::from_le_bytes([fat_sec[ent], fat_sec[ent + 1]]) as u32;
        if next >= 2 && next < 0xFFF8 {
            Some(next)
        } else {
            None
        }
    }
}

fn lookup_file(name: &str) -> Result<(SdCardProfile, SdInfo, FatGeom, SdFile), &'static str> {
    let target_name = name.trim();
    if target_name.is_empty() {
        return Err("Select an SD file first");
    }
    let (profile, info, geom, entry) = SD.with(|st| {
        let found = st
            .files
            .iter()
            .flatten()
            .find(|f| f.name_str().eq_ignore_ascii_case(target_name))
            .copied();
        (st.profile, st.info, st.geom, found)
    });
    if !info.mounted || geom.sec_per_clus == 0 {
        return Err("SD card not mounted");
    }
    let profile = profile.ok_or("No SD card slot configured")?;
    let file = entry.ok_or("File not found on /sd")?;
    if file.is_dir {
        return Err("Selected item is a folder");
    }
    Ok((profile, info, geom, file))
}

fn read_file_inner(
    profile: SdCardProfile,
    info: SdInfo,
    geom: FatGeom,
    file: SdFile,
    out: &mut [u8],
) -> Result<usize, &'static str> {
    let want = out.len().min(file.size as usize);
    if want == 0 || file.first_cluster < 2 {
        return Ok(0);
    }

    let mut spi = SoftSpi::new(profile);
    spi.slow = false;
    let mut sec = [0u8; 512];
    let mut written = 0usize;
    let mut clus = file.first_cluster;

    while written < want && clus >= 2 {
        let base_lba = geom.first_data_lba + (clus - 2) * geom.sec_per_clus;
        for s_off in 0..geom.sec_per_clus {
            if written >= want {
                break;
            }
            if spi.read_sector(base_lba + s_off, info.sdhc, &mut sec).is_err() {
                spi.deselect();
                return Err("SD read error");
            }
            let take = (want - written).min(512);
            out[written..written + take].copy_from_slice(&sec[..take]);
            written += take;
        }
        if written >= want {
            break;
        }
        match next_fat_cluster(&mut spi, info.sdhc, geom, clus) {
            Some(next) => clus = next,
            None => break,
        }
    }
    spi.deselect();
    Ok(written)
}

/// Return the cached byte size of a root file on `/sd` without performing SPI I/O.
pub fn file_size(name: &str) -> Option<u32> {
    lookup_file(name).ok().map(|(_, _, _, f)| f.size)
}

/// Read up to `out.len()` bytes of a root-directory file from the mounted FAT16/FAT32 SD card.
pub fn read_file(name: &str, out: &mut [u8]) -> Result<usize, &'static str> {
    let (profile, info, geom, file) = lookup_file(name)?;
    read_file_inner(profile, info, geom, file, out)
}

/// Read a root file from `/sd` into an exact-sized buffer capped at `max_bytes`
/// (fails cleanly before allocating when `/sd` is unmounted or the file is absent).
pub fn read_file_bounded(name: &str, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
    let (profile, info, geom, file) = lookup_file(name)?;
    let want = max_bytes.min(file.size as usize);
    let mut buf = vec![0u8; want];
    let read = read_file_inner(profile, info, geom, file, &mut buf)?;
    buf.truncate(read);
    Ok(buf)
}

/// Snapshot of external SD card status & capacity.
pub fn info() -> SdInfo {
    SD.with(|st| st.info)
}

/// Snapshot of cached root files on the external SD card (`/sd`).
pub fn list() -> ([Option<SdFile>; MAX_SD_FILES], usize) {
    SD.with(|st| (st.files, st.info.file_count))
}
