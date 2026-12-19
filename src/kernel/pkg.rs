//! Installable Application Package Manager (`EspPkg v1`) mounted at `/apps`.
//!
//! Zero app code is bundled inside the OS firmware. Users configure a remote
//! HTTP repository (`pkg repo <host> <port> [base_path]`), sync its catalog
//! (`pkg update` -> `index.json`), and download/install `.eapp` packages on
//! demand into the Flash `storage` partition (`+0x20000`, separate from `/home`).

use alloc::string::String;
use alloc::vec;

use super::config::with_flash;
use super::storage::partition_offset;
use super::sync::Mutex;
#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
use super::time;

pub const MAX_PACKAGES: usize = 48;
#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
pub const MAX_REMOTE_CATALOG: usize = 48;
pub const MAX_ID_LEN: usize = 24;
pub const MAX_TITLE_LEN: usize = 24;
pub const MAX_DESC_LEN: usize = 48;
pub const MAX_ENTRY_LEN: usize = 48;
pub const MAX_CODE_SIZE: usize = 3968;
const APP_PARTITION_DELTA: u32 = 0x0002_0000;
const SECTOR_SIZE: u32 = 4096;
const MAGIC: u32 = 0x4550_4B47; // "EPKG"
const VERSION: u16 = 2;
const V1_MAX_PACKAGES: usize = 16;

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
            color: 0x05BF,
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

/// One remote app entry parsed dynamically from `<repo>/index.json` (RAM cache only).
#[derive(Clone, Copy)]
pub struct RemoteApp {
    pub id: [u8; MAX_ID_LEN],
    pub id_len: u8,
    pub title: [u8; MAX_TITLE_LEN],
    pub title_len: u8,
    pub desc: [u8; MAX_DESC_LEN],
    pub desc_len: u8,
    pub entry: [u8; MAX_ENTRY_LEN],
    pub entry_len: u8,
    pub color: u16,
}

impl RemoteApp {
    #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
    const fn empty() -> Self {
        Self {
            id: [0; MAX_ID_LEN],
            id_len: 0,
            title: [0; MAX_TITLE_LEN],
            title_len: 0,
            desc: [0; MAX_DESC_LEN],
            desc_len: 0,
            entry: [0; MAX_ENTRY_LEN],
            entry_len: 0,
            color: 0x05BF,
        }
    }

    pub fn id_str(&self) -> &str {
        core::str::from_utf8(&self.id[..(self.id_len as usize).min(MAX_ID_LEN)]).unwrap_or("")
    }

    pub fn title_str(&self) -> &str {
        core::str::from_utf8(&self.title[..(self.title_len as usize).min(MAX_TITLE_LEN)]).unwrap_or("")
    }

    pub fn desc_str(&self) -> &str {
        core::str::from_utf8(&self.desc[..(self.desc_len as usize).min(MAX_DESC_LEN)]).unwrap_or("")
    }

    pub fn entry_str(&self) -> &str {
        core::str::from_utf8(&self.entry[..(self.entry_len as usize).min(MAX_ENTRY_LEN)]).unwrap_or("")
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

#[repr(C, align(4))]
#[derive(Clone, Copy)]
struct PkgSuperblockV1 {
    magic: u32,
    version: u16,
    _pad: u16,
    checksum: u32,
    _reserved: u32,
    entries: [PkgEntry; V1_MAX_PACKAGES],
}

fn fnv1a_sb(bytes: &[u8]) -> u32 {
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
        fnv1a_sb(bytes)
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

struct RepoConfig {
    host: [u8; 48],
    host_len: usize,
    port: u16,
    base: [u8; 48],
    base_len: usize,
    use_tls: bool,
}

impl RepoConfig {
    const fn default_repo() -> Self {
        let mut host = [0u8; 48];
        let h = b"isthaison.github.io";
        let mut i = 0;
        while i < h.len() {
            host[i] = h[i];
            i += 1;
        }
        let mut base = [0u8; 48];
        let b = b"/esp32-os/store/";
        let mut j = 0;
        while j < b.len() {
            base[j] = b[j];
            j += 1;
        }
        Self {
            host,
            host_len: h.len(),
            port: 443,
            base,
            base_len: b.len(),
            use_tls: true,
        }
    }

    fn host_str(&self) -> &str {
        core::str::from_utf8(&self.host[..self.host_len.min(48)]).unwrap_or("")
    }

    fn base_str(&self) -> &str {
        core::str::from_utf8(&self.base[..self.base_len.min(48)]).unwrap_or("/")
    }
}

struct PkgState {
    mounted: bool,
    sb: PkgSuperblock,
    code_cache: [alloc::vec::Vec<u8>; MAX_PACKAGES],
    active_entry: Option<PkgEntry>,
    active_code: [u8; MAX_CODE_SIZE],
    active_code_len: usize,
    recent_ids: [[u8; MAX_ID_LEN]; 8],
    recent_lens: [u8; 8],
    recent_count: usize,
    vars: [i32; 4],
    repo: RepoConfig,
    remote: alloc::vec::Vec<RemoteApp>,
    sync_msg: &'static str,
}

/// Built-in React Native iOS system apps (~3.2 KiB total `.eapp` bytecode).
/// Rendered 100% by React Native Fabric (`Screen::AppHost`), and automatically
/// overridden if the user installs a newer version into Flash `/apps`.
pub struct SystemAppMeta {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub color: u16,
    pub show_on_home: bool,
    pub code: &'static [u8],
}

pub const SYSTEM_APPS: &[SystemAppMeta] = &[
    SystemAppMeta { id: "launcher",  title: "Home",      icon: "oslogo",    color: 0x043F, show_on_home: false, code: include_bytes!("../../apps/launcher/app.eapp") },
    SystemAppMeta { id: "switcher",  title: "Switcher",  icon: "dashboard", color: 0x5AEB, show_on_home: true,  code: include_bytes!("../../apps/switcher/app.eapp") },
    SystemAppMeta { id: "wifi",      title: "Wi-Fi",     icon: "wifi",      color: 0x043F, show_on_home: true,  code: include_bytes!("../../apps/wifi/app.eapp") },
    SystemAppMeta { id: "bluetooth", title: "Bluetooth", icon: "bluetooth", color: 0x03DF, show_on_home: true,  code: include_bytes!("../../apps/bluetooth/app.eapp") },
    SystemAppMeta { id: "store",     title: "App Store", icon: "oslogo",    color: 0x0C3F, show_on_home: true,  code: include_bytes!("../../apps/store/app.eapp") },
    SystemAppMeta { id: "files",     title: "Files",     icon: "folder",    color: 0x25DF, show_on_home: true,  code: include_bytes!("../../apps/files/app.eapp") },
    SystemAppMeta { id: "settings",  title: "Settings",  icon: "gear",      color: 0x632C, show_on_home: true,  code: include_bytes!("../../apps/settings/app.eapp") },
    SystemAppMeta { id: "camera",    title: "Camera",    icon: "camera",    color: 0x4228, show_on_home: true,  code: include_bytes!("../../apps/camera/app.eapp") },
    SystemAppMeta { id: "control",   title: "Control",   icon: "brightness",color: 0xFBE0, show_on_home: true,  code: include_bytes!("../../apps/control/app.eapp") },
];

fn builtin_system_app(id: &str) -> Option<(&'static str, u16, &'static [u8])> {
    for app in SYSTEM_APPS {
        if app.id == id {
            return Some((app.title, app.color, app.code));
        }
    }
    None
}

pub fn system_app_meta(id: &str) -> Option<&'static SystemAppMeta> {
    SYSTEM_APPS.iter().find(|a| a.id == id)
}

fn make_builtin_entry(id: &str, title: &str, color: u16, code: &[u8]) -> PkgEntry {
    let mut e = PkgEntry::empty();
    e.used = 1;
    let id_b = id.as_bytes();
    let ilen = id_b.len().min(MAX_ID_LEN);
    e.id[..ilen].copy_from_slice(&id_b[..ilen]);
    e.id_len = ilen as u8;
    let t_b = title.as_bytes();
    let tlen = t_b.len().min(MAX_TITLE_LEN);
    e.title[..tlen].copy_from_slice(&t_b[..tlen]);
    e.title_len = tlen as u8;
    e.color = color;
    e.code_len = code.len().min(MAX_CODE_SIZE) as u16;
    e.checksum = fnv1a(code);
    e
}

impl PkgState {
    const fn new() -> Self {
        Self {
            mounted: false,
            sb: PkgSuperblock::empty(),
            code_cache: [const { alloc::vec::Vec::new() }; MAX_PACKAGES],
            active_entry: None,
            active_code: [0; MAX_CODE_SIZE],
            active_code_len: 0,
            recent_ids: [[0; MAX_ID_LEN]; 8],
            recent_lens: [0; 8],
            recent_count: 0,
            vars: [0; 4],
            repo: RepoConfig::default_repo(),
            remote: alloc::vec::Vec::new(),
            sync_msg: "Tap REFRESH or run 'pkg update'",
        }
    }
}

static PKG: Mutex<PkgState> = Mutex::new(PkgState::new());

fn preload_entries(st: &mut PkgState) {
    // Preload all installed app scripts into RAM before MIPI-DSI starts
    // so launching apps at runtime never touches SPI Flash.
    let mut aligned = [0u32; MAX_CODE_SIZE / 4];
    for (idx, e) in st.sb.entries.iter().enumerate() {
        if e.used != 0 {
            let len = (e.code_len as usize).min(MAX_CODE_SIZE);
            let words = (len + 3) / 4;
            let addr = base_offset() + ((idx as u32) + 1) * SECTOR_SIZE;
            let bytes = unsafe {
                core::slice::from_raw_parts_mut(
                    aligned.as_mut_ptr() as *mut u8,
                    words.max(1) * 4,
                )
            };
            let read_ok = with_flash(|flash| flash.read(addr, bytes).is_ok());
            if read_ok && fnv1a(&bytes[..len]) == e.checksum {
                st.code_cache[idx] = bytes[..len].to_vec();
            }
        }
    }
}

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
            preload_entries(st);
            st.mounted = true;
            return;
        }
        // Seamlessly migrate legacy v1 (16-slot) superblock without data loss.
        let v1_len = core::mem::size_of::<PkgSuperblockV1>();
        let sb1 = unsafe { core::ptr::read_unaligned(raw.as_ptr() as *const PkgSuperblockV1) };
        if sb1.magic == MAGIC && sb1.version == 1 && sb1.checksum == fnv1a_sb(&raw[..v1_len]) {
            let mut upgraded = PkgSuperblock::empty();
            upgraded.entries[..V1_MAX_PACKAGES].copy_from_slice(&sb1.entries);
            st.sb = upgraded;
            preload_entries(st);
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

/// Mount the package store at boot and load saved repo URL (if any).
pub fn init() {
    PKG.with(|st| ensure_mounted(st));
    load_repo_from_flash();
}

fn load_repo_from_flash() {
    let mut buf = [0u8; 128];
    let Ok(len) = super::storage::read(".repo", &mut buf) else {
        return;
    };
    let Ok(text) = core::str::from_utf8(&buf[..len]) else {
        return;
    };
    let mut parts = text.trim().split('|');
    if let (Some(host), Some(port_s), Some(base)) = (parts.next(), parts.next(), parts.next()) {
        if let Ok(port) = port_s.parse::<u16>() {
            let use_tls = match parts.next().map(str::trim) {
                Some("1") | Some("true") => true,
                Some("0") | Some("false") => false,
                _ => port == 443,
            };
            set_repo_inner(host, port, base, use_tls);
        }
    }
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
use core::sync::atomic::{AtomicBool, Ordering};

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
static PKG_HTTP_BUSY: AtomicBool = AtomicBool::new(false);

fn copy_utf8_prefix(s: &str, dst: &mut [u8]) -> usize {
    let mut end = s.len().min(dst.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    dst[..end].copy_from_slice(&s.as_bytes()[..end]);
    end
}

fn normalize_repo_base(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        return String::from("/");
    }
    let mut out = String::with_capacity(trimmed.len() + 2);
    out.push('/');
    out.push_str(trimmed);
    out.push('/');
    out
}

fn strip_ci_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let sb = s.as_bytes();
    let pb = prefix.as_bytes();
    if sb.len() >= pb.len() && sb[..pb.len()].eq_ignore_ascii_case(pb) {
        Some(&s[pb.len()..])
    } else {
        None
    }
}

fn parse_port_positive(s: &str) -> Result<u16, &'static str> {
    match s.trim().parse::<u16>() {
        Ok(p) if p > 0 => Ok(p),
        _ => Err("Invalid port (1..65535)"),
    }
}

/// Parse a repo target (`official`, `https://host:port/base/`, `host/base`, or `host`)
/// plus optional explicit `port` and `base` overrides into `(host, port, base, use_tls)`.
pub fn parse_repo_spec(
    target: &str,
    port_override: Option<&str>,
    base_override: Option<&str>,
) -> Result<(String, u16, String, bool), &'static str> {
    let clean = target.trim();
    if clean.is_empty() {
        return Err("Enter repo host or URL");
    }
    if clean.eq_ignore_ascii_case("official")
        || clean.eq_ignore_ascii_case("default")
        || clean.eq_ignore_ascii_case("github")
    {
        let base = match base_override.map(str::trim).filter(|s| !s.is_empty()) {
            Some(b) => normalize_repo_base(b),
            None => String::from("/esp32-os/store/"),
        };
        let port = match port_override.map(str::trim).filter(|s| !s.is_empty()) {
            Some(p) => parse_port_positive(p)?,
            None => 443,
        };
        return Ok((String::from("isthaison.github.io"), port, base, port == 443));
    }

    let (explicit_tls, rest) = if let Some(r) = strip_ci_prefix(clean, "https://") {
        (Some(true), r)
    } else if let Some(r) = strip_ci_prefix(clean, "http://") {
        (Some(false), r)
    } else {
        (None, clean)
    };
    let rest = rest.split_once('#').map_or(rest, |(u, _)| u);
    let rest = rest.split_once('?').map_or(rest, |(u, _)| u);
    let (authority, inline_path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], Some(&rest[idx..])),
        None => (rest, None),
    };
    let authority = authority.trim();
    if authority.is_empty() {
        return Err("Enter repo host or URL");
    }

    let (host, inline_port) = if let Some(inner) = authority.strip_prefix('[') {
        let Some((h, after)) = inner.split_once(']') else {
            return Err("Invalid IPv6 host");
        };
        let p = if let Some(ps) = after.strip_prefix(':') {
            Some(parse_port_positive(ps)?)
        } else if after.is_empty() {
            None
        } else {
            return Err("Invalid repo authority");
        };
        (h.trim(), p)
    } else if let Some((h, ps)) = authority.rsplit_once(':') {
        (h.trim(), Some(parse_port_positive(ps)?))
    } else {
        (authority, None)
    };

    if host.is_empty() || host.bytes().any(|b| b.is_ascii_whitespace()) {
        return Err("Invalid repo host");
    }

    let is_official = host.eq_ignore_ascii_case("isthaison.github.io") && explicit_tls != Some(false);
    let override_port = match port_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(ps) => Some(parse_port_positive(ps)?),
        None => None,
    };
    let port = inline_port.or(override_port).unwrap_or(match explicit_tls {
        Some(true) => 443,
        Some(false) => 80,
        None if is_official => 443,
        None => 8088,
    });
    let use_tls = explicit_tls.unwrap_or(port == 443);

    let base = if let Some(b) = base_override.map(str::trim).filter(|s| !s.is_empty()) {
        normalize_repo_base(b)
    } else if let Some(p) = inline_path.map(str::trim).filter(|s| !s.is_empty()) {
        normalize_repo_base(p)
    } else if is_official && use_tls {
        String::from("/esp32-os/store/")
    } else {
        String::from("/")
    };

    Ok((String::from(host), port, base, use_tls))
}

fn set_repo_inner(host: &str, port: u16, base: &str, use_tls: bool) {
    let host = host.trim();
    let norm_base = normalize_repo_base(base);
    PKG.with(|st| {
        st.repo.host = [0; 48];
        st.repo.host_len = copy_utf8_prefix(host, &mut st.repo.host);
        st.repo.port = port;
        st.repo.base = [0; 48];
        st.repo.base_len = copy_utf8_prefix(&norm_base, &mut st.repo.base);
        st.repo.use_tls = use_tls;
    });
}

/// Number of installed packages in Flash `/apps`.
pub fn count() -> usize {
    PKG.with(|st| {
        ensure_mounted(st);
        st.sb.entries.iter().filter(|e| e.used != 0).count()
    })
}

/// Check whether an app with `id` is currently installed in Flash `/apps`.
pub fn is_installed(id: &str) -> bool {
    PKG.with(|st| {
        ensure_mounted(st);
        st.sb.entries.iter().any(|e| e.used != 0 && e.id_str() == id)
    })
}

/// Snapshot all installed packages from Flash `/apps`.
pub fn list() -> alloc::vec::Vec<PkgEntry> {
    PKG.with(|st| {
        ensure_mounted(st);
        let mut out = alloc::vec::Vec::new();
        for e in st.sb.entries.iter() {
            if e.used != 0 {
                out.push(*e);
            }
        }
        out
    })
}

/// Configure the HTTP/HTTPS App Repository and persist to Flash.
pub fn set_repo_with_tls(host: &str, port: u16, base: &str, use_tls: bool) {
    let norm_base = normalize_repo_base(base);
    set_repo_inner(host, port, &norm_base, use_tls);
    let mut line = String::new();
    use core::fmt::Write;
    let _ = write!(
        line,
        "{}|{}|{}|{}",
        host.trim(),
        port,
        norm_base,
        if use_tls { 1 } else { 0 }
    );
    let _ = super::storage::write(".repo", line.as_bytes());
}

/// Configure the HTTP App Repository (`pkg repo <host> <port> [base_path]`) and persist to Flash.
#[allow(dead_code)]
pub fn set_repo(host: &str, port: u16, base: &str) {
    set_repo_with_tls(host, port, base, port == 443);
}

/// Parse a URL, `host:port/path`, or `official` shortcut and persist the repository config to Flash.
pub fn set_repo_from_spec(
    target: &str,
    port_override: Option<&str>,
    base_override: Option<&str>,
) -> Result<(String, u16, String, bool), &'static str> {
    let (host, port, base, use_tls) = parse_repo_spec(target, port_override, base_override)?;
    set_repo_with_tls(&host, port, &base, use_tls);
    Ok((host, port, base, use_tls))
}

/// Return current repository `(host, port, base_path, use_tls)`.
pub fn repo_info() -> (String, u16, String, bool) {
    PKG.with(|st| {
        (
            String::from(st.repo.host_str()),
            st.repo.port,
            String::from(st.repo.base_str()),
            st.repo.use_tls,
        )
    })
}

/// Return the dynamically synced remote catalog and status line.
pub fn remote_catalog() -> (alloc::vec::Vec<RemoteApp>, usize, &'static str) {
    PKG.with(|st| (st.remote.clone(), st.remote.len(), st.sync_msg))
}

/// Install or update an `.app` package in Flash `/apps`.
pub fn install(id: &str, title: &str, color: u16, code: &[u8]) -> Result<(), &'static str> {
    if !valid_id(id) {
        return Err("invalid app id (alphanumeric/-/_)");
    }
    if title.is_empty() || title.len() > MAX_TITLE_LEN {
        return Err("invalid app title");
    }
    if code.is_empty() || code.len() > MAX_CODE_SIZE {
        return Err("invalid app code size (1..=3968 B)");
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
        let idx = slot_idx.or(free_idx).ok_or("app storage full (max 48)")?;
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
        st.code_cache[idx] = code.to_vec();
        flush_superblock(&mut st.sb)
    })
}

/// Uninstall an `.app` package from Flash `/apps`.
pub fn remove(id: &str) -> Result<(), &'static str> {
    if !valid_id(id) {
        return Err("invalid app id");
    }
    PKG.with(|st| {
        ensure_mounted(st);
        for (idx, e) in st.sb.entries.iter_mut().enumerate() {
            if e.used != 0 && e.id_str() == id {
                *e = PkgEntry::empty();
                st.code_cache[idx].clear();
                if st.active_entry.is_some_and(|a| a.id_str() == id) {
                    st.active_entry = None;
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
                if st.code_cache[idx].len() == len {
                    buf[..len].copy_from_slice(&st.code_cache[idx]);
                    return Ok((*e, len));
                }
                let addr = base_offset() + ((idx as u32) + 1) * SECTOR_SIZE;
                let words = (len + 3) / 4;
                let mut aligned = vec![0u32; words.max(1)];
                let aligned_bytes = unsafe {
                    core::slice::from_raw_parts_mut(aligned.as_mut_ptr() as *mut u8, words.max(1) * 4)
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
                st.code_cache[idx] = buf[..len].to_vec();
                return Ok((*e, len));
            }
        }
        if let Some((title, color, bytes)) = builtin_system_app(id) {
            let len = bytes.len().min(MAX_CODE_SIZE);
            if buf.len() < len {
                return Err("buffer too small");
            }
            buf[..len].copy_from_slice(&bytes[..len]);
            return Ok((make_builtin_entry(id, title, color, &bytes[..len]), len));
        }
        Err("app not installed")
    })
}

/// Load an installed (or built-in React Native system) app into the active VM slot.
pub fn launch(id: &str) -> Result<PkgEntry, &'static str> {
    let mut tmp = vec![0u8; MAX_CODE_SIZE];
    let (entry, len) = read_code(id, &mut tmp)?;
    PKG.with(|st| {
        st.active_entry = Some(entry);
        st.active_code[..len].copy_from_slice(&tmp[..len]);
        st.active_code_len = len;
        st.vars = [0; 4];
        if id != "launcher" && id != "switcher" {
            let mut pos = None;
            for i in 0..st.recent_count {
                let rlen = st.recent_lens[i] as usize;
                if core::str::from_utf8(&st.recent_ids[i][..rlen]).ok() == Some(id) {
                    pos = Some(i);
                    break;
                }
            }
            let id_b = id.as_bytes();
            let clen = id_b.len().min(MAX_ID_LEN);
            if let Some(idx) = pos {
                for i in (1..=idx).rev() {
                    st.recent_ids[i] = st.recent_ids[i - 1];
                    st.recent_lens[i] = st.recent_lens[i - 1];
                }
            } else {
                let new_len = (st.recent_count + 1).min(8);
                for i in (1..new_len).rev() {
                    st.recent_ids[i] = st.recent_ids[i - 1];
                    st.recent_lens[i] = st.recent_lens[i - 1];
                }
                st.recent_count = new_len;
            }
            st.recent_ids[0] = [0; MAX_ID_LEN];
            st.recent_ids[0][..clen].copy_from_slice(&id_b[..clen]);
            st.recent_lens[0] = clen as u8;
        }
    });
    let script = core::str::from_utf8(&tmp[..len]).unwrap_or("");
    crate::kernel::app_vm::prepare_relaunch();
    crate::kernel::app_vm::ensure_initialized(id, script);
    Ok(entry)
}

/// Active React Native app ID (or empty if none launched yet).
pub fn active_id() -> ([u8; MAX_ID_LEN], usize) {
    PKG.with(|st| match st.active_entry {
        Some(e) => (e.id, e.id_len as usize),
        None => ([0; MAX_ID_LEN], 0),
    })
}

/// Snapshot MRU list of recently opened React Native app IDs.
pub fn recent_list() -> ([([u8; MAX_ID_LEN], usize); 8], usize) {
    PKG.with(|st| {
        let mut out = [([0u8; MAX_ID_LEN], 0usize); 8];
        for i in 0..st.recent_count {
            out[i] = (st.recent_ids[i], st.recent_lens[i] as usize);
        }
        (out, st.recent_count)
    })
}

/// Remove one app from the recent MRU list.
pub fn recent_remove(id: &str) {
    PKG.with(|st| {
        for i in 0..st.recent_count {
            let rlen = st.recent_lens[i] as usize;
            if core::str::from_utf8(&st.recent_ids[i][..rlen]).ok() == Some(id) {
                for j in i..st.recent_count.saturating_sub(1) {
                    st.recent_ids[j] = st.recent_ids[j + 1];
                    st.recent_lens[j] = st.recent_lens[j + 1];
                }
                st.recent_count = st.recent_count.saturating_sub(1);
                return;
            }
        }
    });
}

/// Clear all recent React Native apps from the switcher.
pub fn recent_clear() {
    PKG.with(|st| {
        st.recent_count = 0;
    });
}

/// Return an optional `ICON|<name>` hint declared inside an installed `.eapp`.
pub fn icon_hint(id: &str) -> Option<&'static str> {
    PKG.with(|st| {
        ensure_mounted(st);
        for (idx, e) in st.sb.entries.iter().enumerate() {
            if e.used != 0 && e.id_str() == id {
                if let Ok(script) = core::str::from_utf8(&st.code_cache[idx]) {
                    for line in script.lines() {
                        if let Some(name) = line.trim().strip_prefix("ICON|") {
                            return match name.trim() {
                                "camera" => Some("camera"),
                                "volume" | "audio" | "music" => Some("volume"),
                                "bell" | "alarm" | "clock" => Some("bell"),
                                "brightness" | "theme" => Some("brightness"),
                                "lock" => Some("lock"),
                                "chip" => Some("chip"),
                                "play" => Some("play"),
                                "stop" => Some("stop"),
                                "info" => Some("info"),
                                "trash" => Some("trash"),
                                "check" => Some("check"),
                                "globe" | "language" => Some("globe"),
                                "power" | "battery" => Some("power"),
                                "control" | "switches" => Some("control"),
                                "map" | "maps" => Some("map"),
                                "search" => Some("search"),
                                "oslogo" | "about" => Some("oslogo"),
                                "dashboard" | "sysmon" => Some("dashboard"),
                                "wifi" => Some("wifi"),
                                "bluetooth" => Some("bluetooth"),
                                "tasks" => Some("tasks"),
                                "folder" => Some("folder"),
                                "gear" => Some("gear"),
                                "calc" => Some("calc"),
                                "note" | "notes" => Some("note"),
                                _ => None,
                            };
                        }
                    }
                }
                return None;
            }
        }
        None
    })
}

/// Snapshot the currently launched app's `(title, title_len, code_len, vars)`.
pub fn active_snapshot(
    out_code: &mut [u8],
) -> Option<([u8; MAX_TITLE_LEN], usize, usize, [i32; 4])> {
    PKG.with(|st| {
        let e = st.active_entry?;
        if e.used == 0 {
            return None;
        }
        let len = st.active_code_len.min(MAX_CODE_SIZE).min(out_code.len());
        out_code[..len].copy_from_slice(&st.active_code[..len]);
        Some((e.title, e.title_len as usize, len, st.vars))
    })
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn scan_json_str(s: &str, start: usize) -> Option<(usize, usize)> {
    let b = s.as_bytes();
    let mut i = start;
    while i < b.len() {
        if b[i] == b'\\' {
            i = i.saturating_add(2);
            continue;
        }
        if b[i] == b'"' {
            return Some((start, i));
        }
        i += 1;
    }
    None
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn json_str_field<'a>(obj: &'a str, key: &str) -> Option<&'a str> {
    let b = obj.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] != b'"' {
            i += 1;
            continue;
        }
        let (ks, ke) = scan_json_str(obj, i + 1)?;
        i = ke + 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < b.len() && b[i] == b':' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && b[i] == b'"' {
                let (vs, ve) = scan_json_str(obj, i + 1)?;
                i = ve + 1;
                if &obj[ks..ke] == key {
                    return Some(&obj[vs..ve]);
                }
            }
        }
    }
    None
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn parse_hex_color(s: &str) -> u16 {
    let clean = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    u16::from_str_radix(clean, 16).unwrap_or(0x05BF)
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn parse_index_json(body: &[u8]) -> usize {
    let Ok(text) = core::str::from_utf8(body) else {
        return 0;
    };
    let mut parsed = alloc::vec::Vec::new();
    let bytes = text.as_bytes();
    let mut in_str = false;
    let mut escaped = false;
    let mut leaf_open: Option<usize> = None;

    for (idx, &b) in bytes.iter().enumerate() {
        if parsed.len() >= MAX_REMOTE_CATALOG {
            break;
        }
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        if b == b'"' {
            in_str = true;
        } else if b == b'{' {
            leaf_open = Some(idx);
        } else if b == b'}' {
            if let Some(open) = leaf_open.take() {
                let obj = &text[open + 1..idx];
                if let (Some(id), Some(title), Some(entry)) = (
                    json_str_field(obj, "id"),
                    json_str_field(obj, "title"),
                    json_str_field(obj, "entry"),
                ) {
                    if valid_id(id) {
                        let mut item = RemoteApp::empty();
                        let il = id.len().min(MAX_ID_LEN);
                        item.id[..il].copy_from_slice(&id.as_bytes()[..il]);
                        item.id_len = il as u8;
                        item.title_len = copy_utf8_prefix(title, &mut item.title) as u8;
                        if let Some(desc) = json_str_field(obj, "description") {
                            item.desc_len = copy_utf8_prefix(desc, &mut item.desc) as u8;
                        }
                        let el = entry.len().min(MAX_ENTRY_LEN);
                        item.entry[..el].copy_from_slice(&entry.as_bytes()[..el]);
                        item.entry_len = el as u8;
                        if let Some(col) = json_str_field(obj, "color") {
                            item.color = parse_hex_color(col);
                        }
                        parsed.push(item);
                    }
                }
            }
        }
    }
    let count = parsed.len();
    PKG.with(|st| {
        st.remote = parsed;
        st.sync_msg = if count > 0 {
            "Catalog synced from repo"
        } else {
            "Repo returned 0 apps"
        };
    });
    count
}

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
fn spawn_http_get(
    task_name: &'static str,
    busy_msg: &'static str,
    err_fallback: &'static str,
    timeout_msg: &'static str,
    host: &str,
    port: u16,
    use_tls: bool,
    path: &str,
    on_done: impl FnOnce(alloc::vec::Vec<u8>) + Send + 'static,
) -> Result<(), &'static str> {
    if !crate::services::net::any_online() {
        PKG.with(|st| st.sync_msg = "Network offline");
        return Err("network offline");
    }
    if PKG_HTTP_BUSY.swap(true, Ordering::AcqRel) {
        return Err("Package transfer in progress");
    }
    PKG.with(|st| st.sync_msg = busy_msg);
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();

    let host_owned = String::from(host);
    let path_owned = String::from(path);
    let _ = crate::kernel::executor::spawn(task_name, async move {
        // Wait briefly if another subsystem (clock sync, Maps, Weather) holds the shared HTTP mailbox.
        let mut transport = None;
        for _ in 0..80 {
            if !crate::services::net::any_online() {
                break;
            }
            if let Some(t) = crate::services::net::dispatch_http_get(&host_owned, port, &path_owned, use_tls) {
                transport = Some(t);
                break;
            }
            time::sleep_ms(50).await;
        }
        let Some(transport) = transport else {
            let msg = if crate::services::net::any_online() {
                "HTTP client busy"
            } else {
                "Network offline"
            };
            PKG.with(|st| st.sync_msg = msg);
            PKG_HTTP_BUSY.store(false, Ordering::Release);
            #[cfg(feature = "has-display")]
            crate::gui::mark_dirty();
            return;
        };

        // Exceed 6s DNS + 14s TLS total deadline so real HTTP/TLS errors aren't masked.
        for _ in 0..440 {
            time::sleep_ms(50).await;
            if let Some(res) = crate::services::net::poll_http(transport) {
                match res {
                    Ok(body) => on_done(body),
                    Err(msg) => {
                        let label = if msg.is_empty() { err_fallback } else { msg };
                        PKG.with(|st| st.sync_msg = label);
                        crate::kprintln!("pkg: {} failed: {}", task_name, label);
                    }
                }
                PKG_HTTP_BUSY.store(false, Ordering::Release);
                #[cfg(feature = "has-display")]
                crate::gui::mark_dirty();
                return;
            }
        }
        PKG.with(|st| st.sync_msg = timeout_msg);
        PKG_HTTP_BUSY.store(false, Ordering::Release);
        #[cfg(feature = "has-display")]
        crate::gui::mark_dirty();
        crate::kprintln!("pkg: {} timed out", task_name);
    });
    Ok(())
}

/// Sync the remote catalog (`index.json`) from the configured HTTP/HTTPS repo (`pkg update`).
pub fn spawn_update() -> Result<(), &'static str> {
    let (host, port, base, use_tls) = repo_info();
    let norm = normalize_repo_base(&base);
    let mut path = String::from(norm.trim_end_matches('/'));
    path.push_str("/index.json");

    #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
    {
        spawn_http_get(
            "pkg-update",
            "Syncing index.json...",
            "Repo sync failed",
            "Repo sync timed out",
            &host,
            port,
            use_tls,
            &path,
            |body| {
                let n = parse_index_json(&body);
                crate::kprintln!("pkg: synced {} remote apps from repo", n);
            },
        )
    }
    #[cfg(not(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3")))]
    {
        let _ = (host, port, use_tls, path);
        Err("networking not enabled on this board")
    }
}

/// Download an app by `id` from the synced remote catalog into Flash `/apps`.
pub fn spawn_install_remote(id: &str) -> Result<(), &'static str> {
    let found = PKG.with(|st| {
        st.remote
            .iter()
            .find(|r| r.id_str() == id)
            .copied()
    });
    let item = found.ok_or("app not in synced catalog (run 'pkg update' first)")?;
    let (host, port, base, use_tls) = repo_info();
    let norm = normalize_repo_base(&base);
    let mut path = String::from(norm.trim_end_matches('/'));
    path.push('/');
    path.push_str(item.entry_str().trim_start_matches('/'));
    spawn_fetch_colored(
        item.id_str(),
        item.title_str(),
        item.color,
        &host,
        port,
        use_tls,
        &path,
    )
}

/// Download an `.eapp` package over HTTP and install it into Flash `/apps`.
pub fn spawn_fetch(
    id: &str,
    title: &str,
    host: &str,
    port: u16,
    path: &str,
) -> Result<(), &'static str> {
    spawn_fetch_colored(id, title, 0x05BF, host, port, port == 443, path)
}

fn spawn_fetch_colored(
    id: &str,
    title: &str,
    color: u16,
    host: &str,
    port: u16,
    use_tls: bool,
    path: &str,
) -> Result<(), &'static str> {
    if !valid_id(id) {
        return Err("invalid app id");
    }
    #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
    {
        let id_s = String::from(id);
        let title_s = String::from(title);
        spawn_http_get(
            "pkg-fetch",
            "Downloading app...",
            "Download failed",
            "Download timed out",
            host,
            port,
            use_tls,
            path,
            move |body| match install(&id_s, &title_s, color, &body) {
                Ok(()) => {
                    PKG.with(|st| st.sync_msg = "App installed");
                    crate::kprintln!(
                        "pkg: downloaded & installed '{}' ({} B)",
                        id_s,
                        body.len()
                    );
                }
                Err(e) => {
                    PKG.with(|st| st.sync_msg = e);
                    crate::kprintln!("pkg: install '{}' failed: {}", id_s, e);
                }
            },
        )
    }
    #[cfg(not(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3")))]
    {
        let _ = (title, color, host, port, use_tls, path);
        Err("networking not enabled on this board")
    }
}

struct PushStage {
    active: bool,
    id: [u8; MAX_ID_LEN],
    id_len: usize,
    title: [u8; MAX_TITLE_LEN],
    title_len: usize,
    color: u16,
    code: alloc::vec::Vec<u8>,
}

impl PushStage {
    const fn new() -> Self {
        Self {
            active: false,
            id: [0; MAX_ID_LEN],
            id_len: 0,
            title: [0; MAX_TITLE_LEN],
            title_len: 0,
            color: 0x05BF,
            code: alloc::vec::Vec::new(),
        }
    }
}

static PUSH_STAGE: Mutex<PushStage> = Mutex::new(PushStage::new());

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Begin a chunked USB serial hot-reload upload for `/apps/<id>`.
pub fn push_begin(id: &str, title: &str, color: u16) -> Result<(), &'static str> {
    if id.is_empty() || id.len() > MAX_ID_LEN {
        return Err("invalid app id (1..24 bytes)");
    }
    let title_s = if title.is_empty() { id } else { title };
    PUSH_STAGE.with(|st| {
        st.active = true;
        st.id[..id.len()].copy_from_slice(id.as_bytes());
        st.id_len = id.len();
        st.title_len = copy_utf8_prefix(title_s, &mut st.title);
        st.color = color;
        st.code.clear();
    });
    Ok(())
}

/// Append a hex-encoded chunk of `.eapp` bytes to the active hot-reload staging buffer.
pub fn push_chunk_hex(hex: &str) -> Result<usize, &'static str> {
    let raw = hex.trim().as_bytes();
    if raw.len() % 2 != 0 {
        return Err("odd hex chunk length");
    }
    PUSH_STAGE.with(|st| {
        if !st.active {
            return Err("no active push (call pkg push-begin first)");
        }
        let add = raw.len() / 2;
        if st.code.len() + add > MAX_CODE_SIZE {
            st.active = false;
            st.code.clear();
            return Err("payload exceeds MAX_CODE_SIZE (3968 B)");
        }
        let mut i = 0;
        while i < raw.len() {
            let hi = hex_nibble(raw[i]).ok_or("invalid hex char")?;
            let lo = hex_nibble(raw[i + 1]).ok_or("invalid hex char")?;
            st.code.push((hi << 4) | lo);
            i += 2;
        }
        Ok(st.code.len())
    })
}

/// Commit the staged `.eapp` upload to Flash, reset Mini-VM state, and optionally launch/reload it.
pub fn push_commit(do_launch: bool) -> Result<(String, usize), &'static str> {
    let (id, title, color, code) = PUSH_STAGE.with(|st| {
        if !st.active {
            return Err("no active push");
        }
        let id = String::from(core::str::from_utf8(&st.id[..st.id_len]).unwrap_or(""));
        let title = String::from(core::str::from_utf8(&st.title[..st.title_len]).unwrap_or(""));
        let color = st.color;
        let code = core::mem::take(&mut st.code);
        st.active = false;
        Ok((id, title, color, code))
    })?;
    if code.is_empty() {
        return Err("empty payload");
    }
    let len = code.len();
    install(&id, &title, color, &code)?;
    crate::kernel::app_vm::reset();
    if do_launch {
        let _ = launch(&id)?;
    }
    Ok((id, len))
}
