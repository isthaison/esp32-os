//! Network, Wi-Fi, Ethernet & async HTTP fetch OS service (`net:*`, `{wifi}`, `{net_link}`, `{eth_state}`, `{fetch_status}`, `{fetch_body}`).

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::kernel::app_vm;
use crate::kernel::sync::Mutex;

use super::OsService;

/// Active IP transport interface used to route and poll an async HTTP request.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum NetTransport {
    Eth = 1,
    C6 = 2,
    S3 = 3,
}

impl NetTransport {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Eth),
            2 => Some(Self::C6),
            3 => Some(Self::S3),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Eth => "Ethernet",
            Self::C6 => "Wi-Fi C6",
            Self::S3 => "Wi-Fi S3",
        }
    }
}

/// Active online transport (prefers wired Ethernet on P4 when up, else Wi-Fi).
pub fn active_transport() -> Option<NetTransport> {
    #[cfg(feature = "drv-eth-p4")]
    if crate::drivers::eth_p4::is_online() {
        return Some(NetTransport::Eth);
    }
    #[cfg(feature = "drv-net-c6")]
    if crate::drivers::net_c6::is_online() {
        return Some(NetTransport::C6);
    }
    #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
    if crate::drivers::net_s3::is_online() {
        return Some(NetTransport::S3);
    }
    None
}

/// Preferred active LAN IPv4 address (prefers wired Ethernet on P4 when up, else Wi-Fi).
pub fn active_ip() -> Option<[u8; 4]> {
    #[cfg(feature = "drv-eth-p4")]
    if let Some(ip) = crate::drivers::eth_p4::ip_addr() {
        return Some(ip);
    }
    #[cfg(feature = "drv-net-c6")]
    if let Some(ip) = crate::drivers::net_c6::ip_addr() {
        return Some(ip);
    }
    #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
    if let Some(ip) = crate::drivers::net_s3::ip_addr() {
        return Some(ip);
    }
    None
}

/// True when any configured network transport has an active link and DHCP IPv4 lease.
pub fn any_online() -> bool {
    active_transport().is_some()
}

/// Queue an HTTP/1.0 or HTTPS GET request, preferring wired Ethernet (`Eth`) over Wi-Fi (`C6`/`S3`).
pub fn dispatch_http_get(host: &str, port: u16, path: &str, use_tls: bool) -> Option<NetTransport> {
    #[cfg(feature = "drv-eth-p4")]
    if crate::drivers::eth_p4::is_online() {
        let ok = if use_tls {
            crate::drivers::eth_p4::request_https_get(host, port, path)
        } else {
            crate::drivers::eth_p4::request_http_get(host, port, path)
        };
        if ok {
            return Some(NetTransport::Eth);
        }
    }
    #[cfg(feature = "drv-net-c6")]
    {
        let ok = if use_tls {
            crate::drivers::net_c6::request_https_get(host, port, path)
        } else {
            crate::drivers::net_c6::request_http_get(host, port, path)
        };
        if ok {
            return Some(NetTransport::C6);
        }
    }
    #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
    {
        let ok = if use_tls {
            crate::drivers::net_s3::request_https_get(host, port, path)
        } else {
            crate::drivers::net_s3::request_http_get(host, port, path)
        };
        if ok {
            return Some(NetTransport::S3);
        }
    }
    let _ = (host, port, path, use_tls);
    None
}

/// Poll an in-flight HTTP request previously started on `transport`.
#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
pub fn poll_http(transport: NetTransport) -> Option<Result<alloc::vec::Vec<u8>, &'static str>> {
    match transport {
        NetTransport::Eth => {
            #[cfg(feature = "drv-eth-p4")]
            {
                use crate::drivers::eth_p4::{self, HttpStatus};
                return match eth_p4::http_status() {
                    HttpStatus::Done => Some(Ok(eth_p4::take_http_body())),
                    HttpStatus::Error => Some(Err(eth_p4::http_error())),
                    _ => None,
                };
            }
            #[cfg(not(feature = "drv-eth-p4"))]
            Some(Err("No Ethernet driver"))
        }
        NetTransport::C6 => {
            #[cfg(feature = "drv-net-c6")]
            {
                use crate::drivers::net_c6::{self, HttpStatus};
                return match net_c6::http_status() {
                    HttpStatus::Done => Some(Ok(net_c6::take_http_body())),
                    HttpStatus::Error => Some(Err(net_c6::http_error())),
                    _ => None,
                };
            }
            #[cfg(not(feature = "drv-net-c6"))]
            Some(Err("No C6 driver"))
        }
        NetTransport::S3 => {
            #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
            {
                use crate::drivers::net_s3::{self, HttpStatus};
                return match net_s3::http_status() {
                    HttpStatus::Done => Some(Ok(net_s3::take_http_body())),
                    HttpStatus::Error => Some(Err(net_s3::http_error())),
                    _ => None,
                };
            }
            #[cfg(not(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3")))]
            Some(Err("No S3 Wi-Fi driver"))
        }
    }
}

/// Queue an Internet wall-clock UTC time sync over Ethernet (preferred) or Wi-Fi.
pub fn sync_time() -> Result<&'static str, &'static str> {
    #[cfg(feature = "drv-eth-p4")]
    if crate::drivers::eth_p4::is_online() && crate::drivers::eth_p4::request_time_sync() {
        return Ok("Syncing Internet time (ETH)...");
    }
    #[cfg(feature = "drv-net-c6")]
    {
        return if crate::drivers::net_c6::request_time_sync() {
            Ok("Syncing Internet time...")
        } else {
            Err("Connect Wi-Fi or Ethernet to sync")
        };
    }
    #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
    {
        return if crate::drivers::net_s3::request_time_sync() {
            Ok("Syncing Internet time...")
        } else {
            Err("Connect Wi-Fi to sync time")
        };
    }
    #[cfg(not(any(feature = "drv-net-c6", feature = "drv-wifi-s3")))]
    {
        #[cfg(feature = "drv-eth-p4")]
        return Err("Plug Ethernet cable to sync");
        #[cfg(not(feature = "drv-eth-p4"))]
        return Err("No network driver");
    }
}

static FETCH_ACTIVE: AtomicBool = AtomicBool::new(false);
static FETCH_TRANSPORT: AtomicU8 = AtomicU8::new(0);

struct FetchState {
    target_key: [u8; app_vm::MAX_KEY_LEN],
    target_len: usize,
    status: &'static str,
    body: [u8; app_vm::MAX_STR_LEN],
    body_len: usize,
}

impl FetchState {
    const fn new() -> Self {
        Self {
            target_key: [0; app_vm::MAX_KEY_LEN],
            target_len: 0,
            status: "Idle",
            body: [0; app_vm::MAX_STR_LEN],
            body_len: 0,
        }
    }
}

static FETCH_STATE: Mutex<FetchState> = Mutex::new(FetchState::new());

fn normalize_snippet_char(ch: char) -> Option<char> {
    match ch {
        '\r' | '\n' | '\t' | ' ' => Some(' '),
        '’' | '‘' => Some('\''),
        '“' | '”' => Some('"'),
        '\u{0020}'..='\u{007E}'
        | '°'
        | '·'
        | '•'
        | '—'
        | '–'
        | '±'
        | '→'
        | '←'
        | '×'
        | '÷'
        | '…'
        | '\u{00C0}'..='\u{024F}'
        | '\u{1E00}'..='\u{1EFF}' => Some(ch),
        _ => None,
    }
}

fn sanitize_snippet(raw: &[u8], out: &mut [u8; app_vm::MAX_STR_LEN]) -> usize {
    let valid = super::utf8_prefix(raw);
    let mut len = 0usize;
    let mut prev_ws = false;
    let mut tmp = [0u8; 4];
    for raw_ch in valid.trim().chars() {
        let Some(ch) = normalize_snippet_char(raw_ch) else {
            continue;
        };
        if ch == ' ' {
            if !prev_ws && len > 0 && len < app_vm::MAX_STR_LEN {
                out[len] = b' ';
                len += 1;
                prev_ws = true;
            }
            continue;
        }
        let encoded = ch.encode_utf8(&mut tmp).as_bytes();
        if len + encoded.len() > app_vm::MAX_STR_LEN {
            break;
        }
        out[len..len + encoded.len()].copy_from_slice(encoded);
        len += encoded.len();
        prev_ws = false;
    }
    while len > 0 && out[len - 1] == b' ' {
        len -= 1;
    }
    len
}

/// Poll in-flight `net:fetch` HTTP request (lock-free O(1) fast-path when idle).
/// Returns `true` when the fetch completes or errors so the GUI repaints and flushes effects.
pub fn poll_fetch() -> bool {
    if !FETCH_ACTIVE.load(Ordering::Relaxed) {
        return false;
    }
    #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
    let done_or_err: Option<Result<alloc::vec::Vec<u8>, &'static str>> =
        match NetTransport::from_u8(FETCH_TRANSPORT.load(Ordering::Relaxed)) {
            Some(t) => poll_http(t),
            None => Some(Err("No network")),
        };
    #[cfg(not(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3")))]
    let done_or_err: Option<Result<alloc::vec::Vec<u8>, &'static str>> = Some(Err("No network"));

    let Some(res) = done_or_err else {
        return false;
    };
    FETCH_ACTIVE.store(false, Ordering::Relaxed);
    let mut kbuf = [0u8; app_vm::MAX_KEY_LEN];
    let mut vbuf = [0u8; app_vm::MAX_STR_LEN];
    let (klen, vlen) = FETCH_STATE.with(|fs| {
        let kl = fs.target_len.min(app_vm::MAX_KEY_LEN);
        kbuf[..kl].copy_from_slice(&fs.target_key[..kl]);
        let vl = match res {
            Ok(bytes) => {
                fs.status = "OK";
                let n = sanitize_snippet(&bytes, &mut fs.body);
                fs.body_len = n;
                vbuf[..n].copy_from_slice(&fs.body[..n]);
                n
            }
            Err(err) => {
                fs.status = "Error";
                let prefix = b"Error: ";
                let mut n = prefix.len().min(app_vm::MAX_STR_LEN);
                fs.body[..n].copy_from_slice(&prefix[..n]);
                let eb = err.as_bytes();
                let rem = (app_vm::MAX_STR_LEN - n).min(eb.len());
                fs.body[n..n + rem].copy_from_slice(&eb[..rem]);
                n += rem;
                fs.body_len = n;
                vbuf[..n].copy_from_slice(&fs.body[..n]);
                n
            }
        };
        (kl, vl)
    });
    if klen > 0 {
        let key = core::str::from_utf8(&kbuf[..klen]).unwrap_or("");
        let val = core::str::from_utf8(&vbuf[..vlen]).unwrap_or("");
        app_vm::set_str(key, val);
    }
    true
}

pub struct NetService;

#[cfg(any(feature = "chip-esp32p4", feature = "drv-wifi-s3"))]
fn write_ap_summary<'a>(out: &mut dyn Write, count: usize, mut items: impl Iterator<Item = (&'a str, i8)>) {
    if count == 0 {
        let _ = out.write_str("No APs scanned yet — tap Scan APs");
        return;
    }
    let _ = write!(out, "{} APs: ", count);
    for (i, (ssid, rssi)) in items.by_ref().take(3).enumerate() {
        if i > 0 {
            let _ = out.write_str(", ");
        }
        let _ = write!(out, "{}({}dBm)", ssid, rssi);
    }
}

impl OsService for NetService {
    fn name(&self) -> &'static str {
        "net"
    }

    fn kind(&self) -> &'static str {
        "wireless"
    }

    fn detail(&self) -> &'static str {
        "Wi-Fi, Ethernet & IP stack"
    }

    fn is_available(&self) -> bool {
        #[cfg(any(feature = "chip-esp32p4", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
        {
            true
        }
        #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-eth-p4", feature = "drv-wifi-s3")))]
        {
            false
        }
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "wifi" => {
                #[cfg(feature = "drv-net-c6")]
                let ip = crate::drivers::net_c6::ip_addr();
                #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                let ip = crate::drivers::net_s3::ip_addr();
                #[cfg(not(any(feature = "drv-net-c6", feature = "drv-wifi-s3")))]
                let ip: Option<[u8; 4]> = None;
                if let Some([a, b, c, d]) = ip {
                    let _ = write!(out, "{}.{}.{}.{}", a, b, c, d);
                } else {
                    let _ = out.write_str("Disconnected");
                }
                true
            }
            "wifi_state" => {
                #[cfg(feature = "chip-esp32p4")]
                let st = match crate::drivers::wifi::connect_status() {
                    crate::drivers::wifi::ConnectStatus::Connected => "Connected",
                    crate::drivers::wifi::ConnectStatus::Connecting => "Connecting...",
                    _ if crate::drivers::wifi::is_scanning() => "Scanning...",
                    crate::drivers::wifi::ConnectStatus::Failed => "Failed",
                    _ => "Idle",
                };
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                let st = match crate::drivers::wifi_s3::connect_status() {
                    crate::drivers::wifi_s3::ConnectStatus::Connected => "Connected",
                    crate::drivers::wifi_s3::ConnectStatus::Connecting => "Connecting...",
                    _ if crate::drivers::wifi_s3::is_scanning() => "Scanning...",
                    crate::drivers::wifi_s3::ConnectStatus::Failed => "Failed",
                    _ => "Idle",
                };
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                let st = "No driver";
                let _ = out.write_str(st);
                true
            }
            "wifi_ssid" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    let (buf, len) = crate::drivers::wifi::connected_ssid();
                    if len > 0 {
                        let _ = out.write_str(core::str::from_utf8(&buf[..len]).unwrap_or("Connected"));
                    } else {
                        let _ = out.write_str("Not connected");
                    }
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    if let Some(info) = crate::drivers::wifi_s3::connection_info() {
                        let len = (info.ssid_len as usize).min(info.ssid.len());
                        let _ = out.write_str(core::str::from_utf8(&info.ssid[..len]).unwrap_or("Connected"));
                    } else {
                        let _ = out.write_str("Not connected");
                    }
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                let _ = out.write_str("No Wi-Fi");
                true
            }
            "wifi_aps" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    let (aps, count) = crate::drivers::wifi::aps();
                    write_ap_summary(out, count, aps[..count].iter().map(|ap| (ap.ssid_str(), ap.rssi)));
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    let (aps, count) = crate::drivers::wifi_s3::aps();
                    write_ap_summary(out, count, aps[..count].iter().map(|ap| (ap.ssid_str(), ap.rssi)));
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                let _ = out.write_str("No Wi-Fi driver");
                true
            }
            "fetch_status" => {
                let st = FETCH_STATE.with(|fs| fs.status);
                let _ = out.write_str(st);
                true
            }
            "fetch_body" => {
                let mut buf = [0u8; app_vm::MAX_STR_LEN];
                let len = FETCH_STATE.with(|fs| {
                    let n = fs.body_len.min(app_vm::MAX_STR_LEN);
                    buf[..n].copy_from_slice(&fs.body[..n]);
                    n
                });
                let s = core::str::from_utf8(&buf[..len]).unwrap_or("");
                let _ = out.write_str(if s.is_empty() { "-" } else { s });
                true
            }
            "wifi_rssi" => {
                #[cfg(feature = "chip-esp32p4")]
                let info = crate::drivers::wifi::connection_info().map(|i| (i.channel, i.rssi));
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                let info = crate::drivers::wifi_s3::connection_info().map(|i| (i.channel, i.rssi));
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                let info: Option<(u8, Option<i8>)> = None;
                match info {
                    Some((ch, Some(rssi))) => {
                        let _ = write!(out, "{}dBm (CH{})", rssi, ch);
                    }
                    Some((ch, None)) => {
                        let _ = write!(out, "CH{}", ch);
                    }
                    None => {
                        let _ = out.write_str("-- dBm");
                    }
                }
                true
            }
            "net_stats" => {
                #[cfg(feature = "drv-eth-p4")]
                if crate::drivers::eth_p4::is_online() {
                    let (tx, rx) = crate::drivers::eth_p4::pkt_counts();
                    let _ = write!(out, "ETH TX {} / RX {} pkts", tx, rx);
                    return true;
                }
                #[cfg(feature = "drv-net-c6")]
                {
                    let (tx, rx) = crate::drivers::net_c6::pkt_counts();
                    let _ = write!(out, "TX {} / RX {} pkts", tx, rx);
                }
                #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                {
                    if crate::drivers::net_s3::is_online() {
                        if let Some(i) = crate::drivers::wifi_s3::connection_info() {
                            if let Some(r) = i.rssi {
                                let _ = write!(out, "Online · CH{} · {}dBm", i.channel, r);
                            } else {
                                let _ = write!(out, "Online · CH{}", i.channel);
                            }
                        } else {
                            let _ = out.write_str("Online");
                        }
                    } else if crate::drivers::wifi_s3::connect_status()
                        == crate::drivers::wifi_s3::ConnectStatus::Connecting
                    {
                        let _ = out.write_str("Connecting...");
                    } else {
                        let _ = out.write_str("Offline");
                    }
                }
                #[cfg(all(feature = "drv-eth-p4", not(any(feature = "drv-net-c6", feature = "drv-wifi-s3"))))]
                {
                    let (tx, rx) = crate::drivers::eth_p4::pkt_counts();
                    let _ = write!(out, "ETH TX {} / RX {} pkts", tx, rx);
                }
                #[cfg(not(any(feature = "drv-net-c6", feature = "drv-wifi-s3", feature = "drv-eth-p4")))]
                let _ = out.write_str("No network driver");
                true
            }
            "net_link" => {
                #[cfg(feature = "drv-eth-p4")]
                if crate::drivers::eth_p4::is_online() {
                    let (_, speed, _) = crate::drivers::eth_p4::link_info();
                    let _ = write!(out, "Eth {}M", speed);
                    return true;
                }
                #[cfg(feature = "chip-esp32p4")]
                {
                    let (buf, len) = crate::drivers::wifi::connected_ssid();
                    if len > 0 {
                        let _ = out.write_str(core::str::from_utf8(&buf[..len]).unwrap_or("Wi-Fi"));
                        return true;
                    }
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    if let Some(info) = crate::drivers::wifi_s3::connection_info() {
                        let len = (info.ssid_len as usize).min(info.ssid.len());
                        if len > 0 {
                            let _ = out.write_str(core::str::from_utf8(&info.ssid[..len]).unwrap_or("Wi-Fi"));
                            return true;
                        }
                    }
                }
                #[cfg(feature = "drv-eth-p4")]
                if crate::drivers::eth_p4::is_link_up() {
                    let _ = out.write_str("Eth DHCP...");
                    return true;
                }
                let _ = out.write_str("Offline");
                true
            }
            "eth" => {
                #[cfg(feature = "drv-eth-p4")]
                {
                    if let Some([a, b, c, d]) = crate::drivers::eth_p4::ip_addr() {
                        let _ = write!(out, "{}.{}.{}.{}", a, b, c, d);
                    } else if crate::drivers::eth_p4::is_link_up() {
                        let _ = out.write_str("DHCP...");
                    } else if crate::drivers::eth_p4::is_ready() {
                        let _ = out.write_str("Link Down");
                    } else {
                        let _ = out.write_str("N/A");
                    }
                }
                #[cfg(not(feature = "drv-eth-p4"))]
                let _ = out.write_str("N/A");
                true
            }
            "eth_state" => {
                #[cfg(feature = "drv-eth-p4")]
                {
                    if !crate::drivers::eth_p4::is_ready() {
                        let _ = out.write_str("N/A");
                    } else {
                        let (up, speed, full) = crate::drivers::eth_p4::link_info();
                        let dup = if full { "Full" } else { "Half" };
                        if up {
                            if let Some([a, b, c, d]) = crate::drivers::eth_p4::ip_addr() {
                                let _ = write!(out, "{}M {} · {}.{}.{}.{}", speed, dup, a, b, c, d);
                            } else {
                                let _ = write!(out, "{}M {} (DHCP...)", speed, dup);
                            }
                        } else {
                            let _ = out.write_str("Unplugged");
                        }
                    }
                }
                #[cfg(not(feature = "drv-eth-p4"))]
                let _ = out.write_str("N/A");
                true
            }
            "eth_mac" => {
                #[cfg(feature = "drv-eth-p4")]
                {
                    if crate::drivers::eth_p4::is_ready() {
                        let m = crate::drivers::eth_p4::mac_addr();
                        let _ = write!(
                            out,
                            "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                            m[0], m[1], m[2], m[3], m[4], m[5]
                        );
                    } else {
                        let _ = out.write_str("N/A");
                    }
                }
                #[cfg(not(feature = "drv-eth-p4"))]
                let _ = out.write_str("N/A");
                true
            }
            "wifi_saved" => {
                let cfg = crate::kernel::config::current();
                let s = cfg.ssid_str();
                let _ = out.write_str(if s.is_empty() { "None" } else { s });
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if let Some(rest) = cmd.strip_prefix("fetch:") {
            let rest = rest.trim();
            let has_scheme = (rest.len() >= 7 && rest.as_bytes()[..7].eq_ignore_ascii_case(b"http://"))
                || (rest.len() >= 8 && rest.as_bytes()[..8].eq_ignore_ascii_case(b"https://"));
            let (target_key, url_tok) = if has_scheme {
                ("", rest)
            } else {
                match rest.split_once(':') {
                    Some((tk, u)) => (tk.trim(), u.trim()),
                    None => ("", rest),
                }
            };
            let mut ubuf = [0u8; app_vm::MAX_STR_LEN];
            let mut tbuf = super::StackBuf::<160>::new();
            let url = super::resolve_or_expand_arg(url_tok, &mut ubuf, &mut tbuf);
            #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
            let Some(target) = crate::drivers::wireless::http::parse_url(url, false) else {
                return Some("Invalid URL");
            };
            #[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
            let Some(tr) = dispatch_http_get(&target.host, target.port, &target.path, target.use_tls) else {
                return Some("Network offline or HTTP busy");
            };
            #[cfg(not(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3")))]
            let tr: NetTransport = {
                let _ = url;
                return Some("Network offline or HTTP busy");
            };
            FETCH_TRANSPORT.store(tr as u8, Ordering::Relaxed);
            FETCH_STATE.with(|fs| {
                let kb = target_key.as_bytes();
                let kl = kb.len().min(app_vm::MAX_KEY_LEN);
                fs.target_key[..kl].copy_from_slice(&kb[..kl]);
                fs.target_len = kl;
                fs.status = "Loading...";
                fs.body_len = 0;
            });
            FETCH_ACTIVE.store(true, Ordering::Relaxed);
            if !target_key.is_empty() {
                app_vm::set_str(target_key, "Loading...");
            }
            return Some("Fetching...");
        }
        if let Some(rest) = cmd.strip_prefix("connect:") {
            if let Some((ssid_key, pass_key)) = rest.split_once(':') {
                let mut sb = [0u8; app_vm::MAX_STR_LEN];
                let mut pb = [0u8; app_vm::MAX_STR_LEN];
                let ssid = super::resolve_arg(ssid_key, &mut sb);
                let pass = match app_vm::read_str(pass_key, &mut pb) {
                    Some(pl) => core::str::from_utf8(&pb[..pl]).unwrap_or(""),
                    None => pass_key,
                };
                if ssid.is_empty() {
                    return Some("Tap an AP or enter SSID first");
                }
                crate::kprintln!("wifi: connecting to '{}' (pass_len={})...", ssid, pass.len());
                #[cfg(feature = "chip-esp32p4")]
                {
                    return match crate::drivers::wifi::connect(ssid, pass) {
                        Ok(()) => {
                            crate::kernel::config::set_wifi_credentials(ssid, pass);
                            Some("Connected & saved Wi-Fi")
                        }
                        Err(e) => Some(e),
                    };
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    return if crate::drivers::wifi_s3::request_connect(ssid, pass) {
                        Some("Connecting to Wi-Fi...")
                    } else {
                        Some("Invalid SSID/password")
                    };
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                return Some("No Wi-Fi driver");
            }
        }
        match cmd {
            "scan" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    return match crate::drivers::wifi::request_scan_async() {
                        Ok(()) => Some("Scanning Wi-Fi..."),
                        Err(e) => Some(e),
                    };
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    return if crate::drivers::wifi_s3::request_scan() {
                        Some("Scanning Wi-Fi...")
                    } else {
                        Some("Wi-Fi not ready")
                    };
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                Some("No Wi-Fi driver")
            }
            "disconnect" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    let _ = crate::drivers::wifi::disconnect();
                    return Some("Wi-Fi disconnected");
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    let _ = crate::drivers::wifi_s3::request_disconnect();
                    return Some("Disconnecting...");
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                Some("No Wi-Fi driver")
            }
            "refresh" => {
                #[cfg(feature = "chip-esp32p4")]
                {
                    return if crate::drivers::wifi::refresh_connection_info().is_some() {
                        Some("Wi-Fi link refreshed")
                    } else {
                        Some("Not connected")
                    };
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    return if crate::drivers::wifi_s3::connection_info().is_some() {
                        Some("Wi-Fi link refreshed")
                    } else {
                        Some("Not connected")
                    };
                }
                #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
                Some("No Wi-Fi driver")
            }
            "forget" => {
                crate::kernel::config::set_wifi_credentials("", "");
                #[cfg(feature = "chip-esp32p4")]
                {
                    let _ = crate::drivers::wifi::disconnect();
                }
                #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
                {
                    let _ = crate::drivers::wifi_s3::request_disconnect();
                }
                Some("Cleared saved Wi-Fi")
            }
            "reconnect" => Some(if reconnect_saved() {
                "Reconnecting saved Wi-Fi"
            } else {
                "Wi-Fi reconnect skipped"
            }),
            "wifi" => super::sys::open_rn_app("wifi"),
            "ble" => super::sys::open_rn_app("bluetooth"),
            "store" => super::sys::open_rn_app("store"),
            _ => None,
        }
    }
}

#[cfg(feature = "chip-esp32p4")]
static WIFI_RECONNECTING: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// Trigger a non-blocking reconnect to the saved Wi-Fi network when auto-connect is enabled.
pub fn reconnect_saved() -> bool {
    let cfg = crate::kernel::config::current();
    if cfg.wifi_enabled == 0 || cfg.wifi_auto == 0 || cfg.ssid_str().is_empty() {
        return false;
    }
    #[cfg(feature = "chip-esp32p4")]
    {
        if matches!(
            crate::drivers::wifi::connect_status(),
            crate::drivers::wifi::ConnectStatus::Connected
                | crate::drivers::wifi::ConnectStatus::Connecting
        ) {
            return false;
        }
        if WIFI_RECONNECTING.swap(true, core::sync::atomic::Ordering::AcqRel) {
            return false;
        }
        let _ = crate::kernel::executor::spawn("wifi-auto", async {
            let cfg = crate::kernel::config::current();
            let ssid = cfg.ssid_str();
            if cfg.wifi_enabled != 0 && cfg.wifi_auto != 0 && !ssid.is_empty() {
                let _ = crate::drivers::wifi::connect(ssid, cfg.pass_str());
            }
            WIFI_RECONNECTING.store(false, core::sync::atomic::Ordering::Release);
        });
        return true;
    }
    #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
    {
        if matches!(
            crate::drivers::wifi_s3::connect_status(),
            crate::drivers::wifi_s3::ConnectStatus::Connected
                | crate::drivers::wifi_s3::ConnectStatus::Connecting
        ) {
            return false;
        }
        return crate::drivers::wifi_s3::request_connect_no_save(cfg.ssid_str(), cfg.pass_str());
    }
    #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
    false
}
