//! Persistent flat flash filesystem (`EspFs v1`) mounted at `/home`.
//!
//! Uses the first 68 KiB (17 x 4 KiB sectors) of each board's `storage`
//! partition:
//! - Sector 0: Superblock + 16-slot directory table with FNV-1a checksum.
//! - Sectors 1..=16: One 4 KiB data sector per file (up to 4096 bytes each).

use alloc::vec;
use esp_storage::FlashStorage;

use super::sync::Mutex;

pub const MAX_FILES: usize = 16;
pub const MAX_NAME_LEN: usize = 32;
pub const MAX_FILE_SIZE: usize = 4096;
const SECTOR_SIZE: u32 = 4096;
const MAGIC: u32 = 0x4553_4653; // "ESFS"
const VERSION: u16 = 1;

/// Base offset of the `storage` partition for the active board profile.
pub const fn partition_offset() -> u32 {
    #[cfg(feature = "board-lilygo-t-display-s3-touch")]
    {
        0x0081_0000
    }
    #[cfg(feature = "board-waveshare-s3-lcd-4-3")]
    {
        0x0041_0000
    }
    #[cfg(feature = "board-s3-devkitc-1")]
    {
        0x0031_0000
    }
    #[cfg(not(any(
        feature = "board-lilygo-t-display-s3-touch",
        feature = "board-waveshare-s3-lcd-4-3",
        feature = "board-s3-devkitc-1"
    )))]
    {
        0x0061_0000
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FileEntry {
    pub used: u8,
    pub name_len: u8,
    pub size: u16,
    pub checksum: u32,
    pub name: [u8; MAX_NAME_LEN],
    pub _pad: [u8; 24],
}

impl FileEntry {
    const fn empty() -> Self {
        Self {
            used: 0,
            name_len: 0,
            size: 0,
            checksum: 0,
            name: [0; MAX_NAME_LEN],
            _pad: [0; 24],
        }
    }

    pub fn name_str(&self) -> &str {
        let len = (self.name_len as usize).min(MAX_NAME_LEN);
        core::str::from_utf8(&self.name[..len]).unwrap_or("")
    }
}

#[repr(C, align(4))]
#[derive(Clone, Copy)]
struct Superblock {
    magic: u32,
    version: u16,
    _pad: u16,
    checksum: u32,
    _reserved: u32,
    entries: [FileEntry; MAX_FILES],
}

impl Superblock {
    const fn empty() -> Self {
        Self {
            magic: MAGIC,
            version: VERSION,
            _pad: 0,
            checksum: 0,
            _reserved: 0,
            entries: [FileEntry::empty(); MAX_FILES],
        }
    }

    fn compute_checksum(&self) -> u32 {
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (self as *const Self) as *const u8,
                core::mem::size_of::<Self>(),
            )
        };
        // Skip the checksum field itself (bytes 8..12).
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

struct FsState {
    mounted: bool,
    sb: Superblock,
}

impl FsState {
    const fn new() -> Self {
        Self {
            mounted: false,
            sb: Superblock::empty(),
        }
    }
}

static FS: Mutex<FsState> = Mutex::new(FsState::new());

fn with_flash<R>(f: impl FnOnce(&mut FlashStorage<'static>) -> R) -> R {
    super::config::with_flash(f)
}

fn ensure_mounted(st: &mut FsState) {
    if st.mounted {
        return;
    }
    let mut raw = [0u8; core::mem::size_of::<Superblock>()];
    let ok = with_flash(|flash| flash.read(partition_offset(), &mut raw).is_ok());
    if ok {
        let sb = unsafe { core::ptr::read_unaligned(raw.as_ptr() as *const Superblock) };
        if sb.magic == MAGIC && sb.version == VERSION && sb.checksum == sb.compute_checksum() {
            st.sb = sb;
            st.mounted = true;
            return;
        }
    }
    // Unformatted partition: start clean in memory; superblock is persisted on first write.
    st.sb = Superblock::empty();
    st.sb.checksum = st.sb.compute_checksum();
    st.mounted = true;
}

fn flush_superblock(sb: &mut Superblock) -> Result<(), &'static str> {
    sb.magic = MAGIC;
    sb.version = VERSION;
    sb.checksum = sb.compute_checksum();
    let raw = unsafe {
        core::slice::from_raw_parts(
            (sb as *const Superblock) as *const u8,
            core::mem::size_of::<Superblock>(),
        )
    };
    with_flash(|flash| {
        flash
            .write(partition_offset(), raw)
            .map_err(|_| "flash superblock write failed")
    })
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && !name.contains('/')
        && name.bytes().all(|b| (0x21..=0x7E).contains(&b))
}

/// Mount the persistent filesystem on boot (called lazily if not already mounted).
#[allow(dead_code)]
pub fn init() {
    FS.with(|st| ensure_mounted(st));
}

/// Snapshot directory entries of all active files in `/home`.
pub fn list() -> [Option<FileEntry>; MAX_FILES] {
    FS.with(|st| {
        ensure_mounted(st);
        let mut out = [None; MAX_FILES];
        for (i, entry) in st.sb.entries.iter().enumerate() {
            if entry.used != 0 {
                out[i] = Some(*entry);
            }
        }
        out
    })
}

fn read_slot(name: &str, out: &mut [u8], require_full: bool) -> Result<(usize, usize), &'static str> {
    if !valid_name(name) {
        return Err("invalid filename");
    }
    FS.with(|st| {
        ensure_mounted(st);
        for (idx, entry) in st.sb.entries.iter().enumerate() {
            if entry.used != 0 && entry.name_str() == name {
                let len = (entry.size as usize).min(MAX_FILE_SIZE);
                if require_full && out.len() < len {
                    return Err("buffer too small");
                }
                let words = (len + 3) / 4;
                if words == 0 {
                    return if fnv1a(&[]) == entry.checksum {
                        Ok((0, 0))
                    } else {
                        Err("checksum mismatch")
                    };
                }
                let addr = partition_offset() + ((idx as u32) + 1) * SECTOR_SIZE;
                let mut aligned = vec![0u32; words];
                let aligned_bytes = unsafe {
                    core::slice::from_raw_parts_mut(aligned.as_mut_ptr() as *mut u8, words * 4)
                };
                with_flash(|flash| {
                    flash
                        .read(addr, aligned_bytes)
                        .map_err(|_| "flash read failed")
                })?;
                if fnv1a(&aligned_bytes[..len]) != entry.checksum {
                    return Err("checksum mismatch");
                }
                let copied = len.min(out.len());
                out[..copied].copy_from_slice(&aligned_bytes[..copied]);
                return Ok((copied, len));
            }
        }
        Err("no such file")
    })
}

/// Read a file's contents into `buf`, returning the number of bytes read.
pub fn read(name: &str, buf: &mut [u8]) -> Result<usize, &'static str> {
    read_slot(name, buf, true).map(|(copied, _)| copied)
}

/// Verify checksum of `/home/<name>` and read up to `out.len()` prefix bytes, returning `(copied, total_size)`.
pub fn read_prefix(name: &str, out: &mut [u8]) -> Result<(usize, usize), &'static str> {
    read_slot(name, out, false)
}

/// Create or overwrite a file in `/home` (persisted immediately to Flash).
pub fn write(name: &str, data: &[u8]) -> Result<(), &'static str> {
    if !valid_name(name) {
        return Err("invalid filename");
    }
    if data.len() > MAX_FILE_SIZE {
        return Err("file too large (max 4096 B)");
    }
    FS.with(|st| {
        ensure_mounted(st);
        let mut slot_idx = None;
        let mut free_idx = None;
        for (idx, entry) in st.sb.entries.iter().enumerate() {
            if entry.used != 0 && entry.name_str() == name {
                slot_idx = Some(idx);
                break;
            }
            if entry.used == 0 && free_idx.is_none() {
                free_idx = Some(idx);
            }
        }
        let idx = slot_idx.or(free_idx).ok_or("directory full (max 16 files)")?;
        let addr = partition_offset() + ((idx as u32) + 1) * SECTOR_SIZE;
        let words = (data.len() + 3) / 4;
        if words > 0 {
            let mut aligned = vec![0xFFFF_FFFFu32; words];
            let aligned_bytes = unsafe {
                core::slice::from_raw_parts_mut(aligned.as_mut_ptr() as *mut u8, words * 4)
            };
            aligned_bytes[..data.len()].copy_from_slice(data);
            with_flash(|flash| {
                if let Err(e) = flash.write(addr, aligned_bytes) {
                    crate::kprintln!(
                        "storage: write({:#x}, {}B) cap={:#x} err={:?}",
                        addr,
                        aligned_bytes.len(),
                        flash.capacity(),
                        e
                    );
                    Err("flash data write failed")
                } else {
                    Ok(())
                }
            })?;
        }

        let mut entry = FileEntry::empty();
        entry.used = 1;
        entry.name_len = name.len() as u8;
        entry.size = data.len() as u16;
        entry.checksum = fnv1a(data);
        entry.name[..name.len()].copy_from_slice(name.as_bytes());
        st.sb.entries[idx] = entry;
        flush_superblock(&mut st.sb)
    })
}

/// Append a line (plus `\n`) to `/home/<name>`, keeping the newest lines within [`MAX_FILE_SIZE`].
pub fn append_line(name: &str, line: &[u8]) -> Result<(), &'static str> {
    if !valid_name(name) {
        return Err("invalid filename");
    }
    let clean_len = line.iter().take_while(|&&b| b != 0).count();
    let trimmed_len = core::cmp::min(clean_len, MAX_FILE_SIZE.saturating_sub(1));
    let entry_line = &line[..trimmed_len];
    let need = entry_line.len() + 1;

    let mut buf = vec![0u8; MAX_FILE_SIZE];
    let cur_len = match read(name, &mut buf) {
        Ok(n) => n.min(MAX_FILE_SIZE),
        Err(_) => 0,
    };

    let mut out = alloc::vec::Vec::with_capacity((cur_len + need).min(MAX_FILE_SIZE));
    if cur_len > 0 {
        let mut keep_start = 0usize;
        while cur_len - keep_start + need > MAX_FILE_SIZE {
            match buf[keep_start..cur_len].iter().position(|&b| b == b'\n') {
                Some(nl) => keep_start += nl + 1,
                None => {
                    keep_start = cur_len;
                    break;
                }
            }
        }
        if keep_start < cur_len {
            out.extend_from_slice(&buf[keep_start..cur_len]);
            if !out.ends_with(b"\n") && out.len() + need < MAX_FILE_SIZE {
                out.push(b'\n');
            }
        }
    }
    out.extend_from_slice(entry_line);
    if out.len() < MAX_FILE_SIZE {
        out.push(b'\n');
    }
    write(name, &out)
}

/// Delete a file from `/home`.
pub fn remove(name: &str) -> Result<(), &'static str> {
    if !valid_name(name) {
        return Err("invalid filename");
    }
    FS.with(|st| {
        ensure_mounted(st);
        for entry in st.sb.entries.iter_mut() {
            if entry.used != 0 && entry.name_str() == name {
                *entry = FileEntry::empty();
                return flush_superblock(&mut st.sb);
            }
        }
        Err("no such file")
    })
}

/// Return `(used_files, used_bytes, partition_offset)`.
pub fn stats() -> (usize, usize, u32) {
    FS.with(|st| {
        ensure_mounted(st);
        let mut files = 0usize;
        let mut bytes = 0usize;
        for entry in st.sb.entries.iter() {
            if entry.used != 0 {
                files += 1;
                bytes += entry.size as usize;
            }
        }
        (files, bytes, partition_offset())
    })
}
