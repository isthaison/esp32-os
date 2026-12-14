//! Installable Application Package Manager (`EspPkg v1`) mounted at `/apps`.
//!
//! Stores sandboxed `.app` packages persistently in Flash (at offset +128 KiB
//! inside the `storage` partition, separate from `/home`) so new apps can be
//! installed, listed, launched, and removed without recompiling or reflashing
//! the OS firmware.

use alloc::string::String;
use alloc::vec;

use super::config::with_flash;
use super::storage::partition_offset;
use super::sync::Mutex;
use super::time;

pub const MAX_PACKAGES: usize = 16;
pub const MAX_ID_LEN: usize = 24;
pub const MAX_TITLE_LEN: usize = 24;
pub const MAX_CODE_SIZE: usize = 2048;
const APP_PARTITION_DELTA: u32 = 0x0002_0000;
const SECTOR_SIZE: u32 = 4096;
const MAGIC: u32 = 0x4550_4B47; // "EPKG"
const VERSION: u16 = 1;

const fn base_offset() -> u32 {
    partition_offset() + APP_PARTITION_DELTA
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PkgEntry {
    pub used: u8,
    pub id_len: u8,
    pub title_len: u8,
    pub _res0: u8,
    pub color: u16,
    pub code_len: u16,
    pub checksum: u32,
    pub id: [u8; MAX_ID_LEN],
    pub title: [u8; MAX_TITLE_LEN],
    pub _pad: [u8; 4],
}

impl PkgEntry {
    const fn empty() -> Self {
        Self {
            used: 0,
            id_len: 0,
            title_len: 0,
            _res0: 0,
            color: 0x07E0,
            code_len: 0,
            checksum: 0,
            id: [0; MAX_ID_LEN],
            title: [0; MAX_TITLE_LEN],
            _pad: [0; 4],
        }
    }

    pub fn id_str(&self) -> &str {
        let len = (self.id_len as usize).min(MAX_ID_LEN);
        core::str::from_utf8(&self.id[..len]).unwrap_or("")
    }

    pub fn title_str(&self) -> &str {
        let len = (self.title_len as usize).min(MAX_TITLE_LEN);
        core::str::from_utf8(&self.title[..len]).unwrap_or("")
    }
}

#[repr(C, align(4))]
#[derive(Clone, Copy)]
struct PkgSuperblock {
    magic: u32,
    version: u16,
    _pad: u16,
    checksum: u32,
    _reserved: u32,
    entries: [PkgEntry; MAX_PACKAGES],
}

impl PkgSuperblock {
    const fn empty() -> Self {
        Self {
            magic: MAGIC,
            version: VERSION,
            _pad: 0,
            checksum: 0,
            _reserved: 0,
            entries: [PkgEntry::empty(); MAX_PACKAGES],
        }
    }

    fn compute_checksum(&self) -> u32 {
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (self as *const Self) as *const u8,
                core::mem::size_of::<Self>(),
            )
        };
        let mut h: u32 = 0x811C_9DC5;
        for (i, &b) in bytes.iter().enumerate() {
            if (8..12).contains(&i) {
                continue;
            }
            h ^= b as u32;
            h = h.wrapping_mul(0x0100_0193);
        }
        h
    }
}

fn fnv1a(data: &[u8]) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for &b in data {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

struct PkgState {
    mounted: bool,
    sb: PkgSuperblock,
    active_idx: Option<usize>,
    active_code: [u8; MAX_CODE_SIZE],
    active_code_len: usize,
    vars: [i32; 4],
}

impl PkgState {
    const fn new() -> Self {
        Self {
            mounted: false,
            sb: PkgSuperblock::empty(),
            active_idx: None,
            active_code: [0; MAX_CODE_SIZE],
            active_code_len: 0,
            vars: [0; 4],
        }
    }
}

static PKG: Mutex<PkgState> = Mutex::new(PkgState::new());

fn ensure_mounted(st: &mut PkgState) {
    if st.mounted {
        return;
    }
    let mut raw = [0u8; core::mem::size_of::<PkgSuperblock>()];
    let ok = with_flash(|flash| flash.read(base_offset(), &mut raw).is_ok());
    if ok {
        let sb = unsafe { core::ptr::read_unaligned(raw.as_ptr() as *const PkgSuperblock) };
        if sb.magic == MAGIC && sb.version == VERSION && sb.checksum == sb.compute_checksum() {
            st.sb = sb;
            st.mounted = true;
            return;
        }
    }
    st.sb = PkgSuperblock::empty();
    st.sb.checksum = st.sb.compute_checksum();
    st.mounted = true;
}

fn flush_superblock(sb: &mut PkgSuperblock) -> Result<(), &'static str> {
    sb.magic = MAGIC;
    sb.version = VERSION;
    sb.checksum = sb.compute_checksum();
    let raw = unsafe {
        core::slice::from_raw_parts(
            (sb as *const PkgSuperblock) as *const u8,
            core::mem::size_of::<PkgSuperblock>(),
        )
    };
    with_flash(|flash| {
        flash
            .write(base_offset(), raw)
            .map_err(|_| "pkg superblock write failed")
    })
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && !id.contains('/')
        && id.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Mount the package store at boot.
pub fn init() {
    PKG.with(|st| ensure_mounted(st));
}

/// Number of installed packages.
pub fn count() -> usize {
    PKG.with(|st| {
        ensure_mounted(st);
        st.sb.entries.iter().filter(|e| e.used != 0).count()
    })
}

/// Check whether an app with `id` is currently installed in `/apps`.
pub fn is_installed(id: &str) -> bool {
    PKG.with(|st| {
        ensure_mounted(st);
        st.sb.entries.iter().any(|e| e.used != 0 && e.id_str() == id)
    })
}

/// Snapshot all installed packages.
pub fn list() -> [Option<PkgEntry>; MAX_PACKAGES] {
    PKG.with(|st| {
        ensure_mounted(st);
        let mut out = [None; MAX_PACKAGES];
        for (i, e) in st.sb.entries.iter().enumerate() {
            if e.used != 0 {
                out[i] = Some(*e);
            }
        }
        out
    })
}

/// Install or update an `.app` package in Flash.
pub fn install(id: &str, title: &str, color: u16, code: &[u8]) -> Result<(), &'static str> {
    if !valid_id(id) {
        return Err("invalid app id (alphanumeric/-/_)");
    }
    if title.is_empty() || title.len() > MAX_TITLE_LEN {
        return Err("invalid app title");
    }
    if code.is_empty() || code.len() > MAX_CODE_SIZE {
        return Err("invalid app code size (1..=2048 B)");
    }

    PKG.with(|st| {
        ensure_mounted(st);
        let mut slot_idx = None;
        let mut free_idx = None;
        for (idx, e) in st.sb.entries.iter().enumerate() {
            if e.used != 0 && e.id_str() == id {
                slot_idx = Some(idx);
                break;
            }
            if e.used == 0 && free_idx.is_none() {
                free_idx = Some(idx);
            }
        }
        let idx = slot_idx.or(free_idx).ok_or("app storage full (max 16)")?;
        let addr = base_offset() + ((idx as u32) + 1) * SECTOR_SIZE;
        let words = (code.len() + 3) / 4;
        let mut aligned = vec![0xFFFF_FFFFu32; words];
        let aligned_bytes = unsafe {
            core::slice::from_raw_parts_mut(aligned.as_mut_ptr() as *mut u8, words * 4)
        };
        aligned_bytes[..code.len()].copy_from_slice(code);
        with_flash(|flash| {
            flash
                .write(addr, aligned_bytes)
                .map_err(|_| "pkg code write failed")
        })?;

        let mut entry = PkgEntry::empty();
        entry.used = 1;
        entry.id_len = id.len() as u8;
        entry.title_len = title.len() as u8;
        entry.color = color;
        entry.code_len = code.len() as u16;
        entry.checksum = fnv1a(code);
        entry.id[..id.len()].copy_from_slice(id.as_bytes());
        entry.title[..title.len()].copy_from_slice(title.as_bytes());
        st.sb.entries[idx] = entry;
        flush_superblock(&mut st.sb)
    })
}

/// Uninstall an `.app` package by id.
pub fn remove(id: &str) -> Result<(), &'static str> {
    if !valid_id(id) {
        return Err("invalid app id");
    }
    PKG.with(|st| {
        ensure_mounted(st);
        for (idx, e) in st.sb.entries.iter_mut().enumerate() {
            if e.used != 0 && e.id_str() == id {
                *e = PkgEntry::empty();
                if st.active_idx == Some(idx) {
                    st.active_idx = None;
                    st.active_code_len = 0;
                }
                return flush_superblock(&mut st.sb);
            }
        }
        Err("app not installed")
    })
}

/// Read an installed app's script/bytecode into `buf`.
pub fn read_code(id: &str, buf: &mut [u8]) -> Result<(PkgEntry, usize), &'static str> {
    if !valid_id(id) {
        return Err("invalid app id");
    }
    PKG.with(|st| {
        ensure_mounted(st);
        for (idx, e) in st.sb.entries.iter().enumerate() {
            if e.used != 0 && e.id_str() == id {
                let len = (e.code_len as usize).min(MAX_CODE_SIZE);
                if buf.len() < len {
                    return Err("buffer too small");
                }
                let addr = base_offset() + ((idx as u32) + 1) * SECTOR_SIZE;
                let words = (len + 3) / 4;
                let mut aligned = vec![0u32; words.max(1)];
                let aligned_bytes = unsafe {
                    core::slice::from_raw_parts_mut(aligned.as_mut_ptr() as *mut u8, words * 4)
                };
                with_flash(|flash| {
                    flash
                        .read(addr, aligned_bytes)
                        .map_err(|_| "pkg read failed")
                })?;
                buf[..len].copy_from_slice(&aligned_bytes[..len]);
                if fnv1a(&buf[..len]) != e.checksum {
                    return Err("pkg checksum mismatch");
                }
                return Ok((*e, len));
            }
        }
        Err("app not installed")
    })
}

/// Load an installed app into the active VM slot so `Screen::AppHost` can run it.
pub fn launch(id: &str) -> Result<PkgEntry, &'static str> {
    let mut tmp = [0u8; MAX_CODE_SIZE];
    let (entry, len) = read_code(id, &mut tmp)?;
    PKG.with(|st| {
        for (idx, e) in st.sb.entries.iter().enumerate() {
            if e.used != 0 && e.id_str() == id {
                st.active_idx = Some(idx);
                st.active_code[..len].copy_from_slice(&tmp[..len]);
                st.active_code_len = len;
                st.vars = [0; 4];
                return;
            }
        }
    });
    Ok(entry)
}

/// Snapshot the currently launched app's `(title, code_len, vars)` and copy its code.
pub fn active_snapshot(out_code: &mut [u8; MAX_CODE_SIZE]) -> Option<([u8; MAX_TITLE_LEN], usize, usize, [i32; 4])> {
    PKG.with(|st| {
        let idx = st.active_idx?;
        let e = st.sb.entries[idx];
        if e.used == 0 {
            return None;
        }
        let len = st.active_code_len.min(MAX_CODE_SIZE);
        out_code[..len].copy_from_slice(&st.active_code[..len]);
        Some((e.title, e.title_len as usize, len, st.vars))
    })
}

/// Mutate VM state variables (`vars`) for the active app.
pub fn exec_action(action: &str) -> Option<&'static str> {
    match action {
        "inc0" => {
            PKG.with(|st| st.vars[0] = st.vars[0].saturating_add(1));
            None
        }
        "dec0" => {
            PKG.with(|st| st.vars[0] = st.vars[0].saturating_sub(1));
            None
        }
        "reset0" => {
            PKG.with(|st| st.vars[0] = 0);
            Some("Reset counter")
        }
        "inc1" => {
            PKG.with(|st| st.vars[1] = st.vars[1].saturating_add(1));
            None
        }
        "dec1" => {
            PKG.with(|st| st.vars[1] = st.vars[1].saturating_sub(1));
            None
        }
        "toggle0" => {
            PKG.with(|st| st.vars[0] = if st.vars[0] == 0 { 1 } else { 0 });
            None
        }
        "toggle1" => {
            PKG.with(|st| st.vars[1] = if st.vars[1] == 0 { 1 } else { 0 });
            None
        }
        _ => None,
    }
}

/// Metadata for a built-in / catalog installable `.eapp` package.
#[derive(Clone, Copy)]
pub struct CatalogItem {
    pub id: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    pub color: u16,
    pub code: &'static [u8],
}

/// Official starter catalog shown in the GUI App Store and `pkg install-demo`.
pub const CATALOG: [CatalogItem; 4] = [
    CatalogItem {
        id: "counter",
        title: "Counter",
        desc: "Interactive counter with progress bar",
        color: 0x05BF,
        code: b"H|Counter App|EspApp v1 standard package\n\
                C|Current Value|Count: {var0} / 10\n\
                P|Progress|0|10\n\
                B|+1|inc0\n\
                B|-1|dec0\n\
                B|RESET|reset0\n\
                B|HOME|home\n",
    },
    CatalogItem {
        id: "sysmon",
        title: "SysMon",
        desc: "Live board, IP, uptime & heap telemetry",
        color: 0x268B,
        code: b"H|System Monitor|Live /proc & network status\n\
                C|Device|{board} | IP: {ip}\n\
                C|Runtime|Up: {uptime}s | Heap: {heap}\n\
                B|REFRESH|toast:Refreshed\n\
                B|HOME|home\n",
    },
    CatalogItem {
        id: "piano",
        title: "TonePad",
        desc: "ES8311 audio synthesizer note pad",
        color: 0xC2DD,
        code: b"H|Tone Pad|ES8311 audio synthesizer\n\
                C|Speaker|Tap any note to play tone\n\
                B|C5 (523Hz)|beep:523:180\n\
                B|E5 (659Hz)|beep:659:180\n\
                B|G5 (784Hz)|beep:784:180\n\
                B|A5 (880Hz)|beep:880:220\n",
    },
    CatalogItem {
        id: "switches",
        title: "Switches",
        desc: "Standard UI toggle & state demo",
        color: 0xFC80,
        code: b"H|Smart Switches|Standard UI toggle demo\n\
                C|State|Relay A={var0} | Relay B={var1}\n\
                T|Relay A|0\n\
                T|Relay B|1\n\
                B|TEST BEEP|beep:880:120\n\
                B|HOME|home\n",
    },
];

/// Install an app from [`CATALOG`] by id.
pub fn install_demo(name: &str) -> Result<&'static str, &'static str> {
    for item in &CATALOG {
        if item.id == name {
            install(item.id, item.title, item.color, item.code)?;
            return Ok(item.id);
        }
    }
    Err("unknown app (try: counter | sysmon | piano | switches)")
}

/// Download an `.eapp` package over HTTP (using C6 or S3 TCP/IP stack) and install it into `/apps`.
pub fn spawn_fetch(
    id: &str,
    title: &str,
    host: &str,
    port: u16,
    path: &str,
) -> Result<(), &'static str> {
    if !valid_id(id) {
        return Err("invalid app id");
    }
    #[cfg(any(feature = "drv-net-c6", feature = "drv-wifi-s3"))]
    {
        let ok = {
            #[cfg(feature = "drv-net-c6")]
            {
                crate::drivers::net_c6::request_http_get(host, port, path)
            }
            #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
            {
                crate::drivers::net_s3::request_http_get(host, port, path)
            }
        };
        if !ok {
            return Err("network offline or HTTP busy");
        }
        let id_s = String::from(id);
        let title_s = String::from(title);
        let _ = crate::kernel::executor::spawn("pkg-fetch", async move {
            for _ in 0..300 {
                time::sleep_ms(50).await;
                #[cfg(feature = "drv-net-c6")]
                let status = crate::drivers::net_c6::http_status();
                #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                let status = crate::drivers::net_s3::http_status();

                #[cfg(feature = "drv-net-c6")]
                let done = status == crate::drivers::net_c6::HttpStatus::Done;
                #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                let done = status == crate::drivers::net_s3::HttpStatus::Done;

                #[cfg(feature = "drv-net-c6")]
                let err = status == crate::drivers::net_c6::HttpStatus::Error;
                #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                let err = status == crate::drivers::net_s3::HttpStatus::Error;

                if done {
                    #[cfg(feature = "drv-net-c6")]
                    let body = crate::drivers::net_c6::take_http_body();
                    #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                    let body = crate::drivers::net_s3::take_http_body();
                    match install(&id_s, &title_s, 0x05BF, &body) {
                        Ok(()) => {
                            #[cfg(feature = "has-display")]
                            crate::gui::mark_dirty();
                            crate::kprintln!(
                                "pkg: downloaded & installed '{}' ({} B)",
                                id_s,
                                body.len()
                            );
                        }
                        Err(e) => crate::kprintln!("pkg: install '{}' failed: {}", id_s, e),
                    }
                    return;
                }
                if err {
                    #[cfg(feature = "drv-net-c6")]
                    let msg = crate::drivers::net_c6::http_error();
                    #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                    let msg = crate::drivers::net_s3::http_error();
                    crate::kprintln!("pkg: fetch '{}' failed: {}", id_s, msg);
                    return;
                }
            }
            crate::kprintln!("pkg: fetch '{}' timed out", id_s);
        });
        Ok(())
    }
    #[cfg(not(any(feature = "drv-net-c6", feature = "drv-wifi-s3")))]
    {
        let _ = (title, host, port, path);
        Err("networking not enabled on this board")
    }
}
