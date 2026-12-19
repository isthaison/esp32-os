//! Shared bare-metal HTTP/1.0 + HTTPS (TLS 1.3) client helpers for ESP32-P4 (`net_c6`)
//! and ESP32-S3 (`net_s3`):
//! - Status line validation (`2xx` OK, `3xx` redirects, `4xx`/`5xx` descriptive errors)
//! - `Location:` redirect parsing (supports relative paths, `http://`, and `https://` upgrades)
//! - `Transfer-Encoding: chunked` decoding
//! - RFC 7231 `Date:` header wall-clock / PCF85063 RTC sync
//! - Generic `embedded-tls` TLS 1.3 blocking request over any `smoltcp::phy::Device`

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;

use embedded_io::{Read as IoRead, Write as IoWrite};
use embedded_tls::blocking::{TlsConnection, TlsContext};
use embedded_tls::{Aes128GcmSha256, TlsConfig, UnsecureProvider};
use rand_core::{CryptoRng, RngCore};
use smoltcp::iface::{Interface, SocketHandle, SocketSet};
use smoltcp::phy::Device;
use smoltcp::socket::{
    dhcpv4,
    dns::{self, GetQueryResultError},
    tcp,
};
use smoltcp::time::Instant;
use smoltcp::wire::{DnsQueryType, IpAddress, Ipv4Address};

use crate::kernel::sync::Mutex;
use crate::kernel::time;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HttpStatus {
    Idle,
    Busy,
    Done,
    Error,
}

/// Maximum automatic HTTP redirect hops before aborting with `"Too many redirects"`.
pub const MAX_REDIRECTS: u8 = 3;

/// Maximum response body size buffered in PSRAM heap (64 KiB).
pub const MAX_HTTP_RX: usize = 64 * 1024;

#[derive(Clone)]
pub struct RedirectTarget {
    pub host: String,
    pub port: u16,
    pub path: String,
    pub use_tls: bool,
}

pub struct HttpRequest {
    pub host: String,
    pub port: u16,
    pub path: String,
    pub use_tls: bool,
    pub post_body: Option<(String, Vec<u8>)>,
    pub redirects: u8,
}

impl From<(RedirectTarget, u8)> for HttpRequest {
    fn from((target, redirects): (RedirectTarget, u8)) -> Self {
        Self {
            host: target.host,
            port: target.port,
            path: target.path,
            use_tls: target.use_tls,
            post_body: None,
            redirects,
        }
    }
}

pub struct PlainTcpConn {
    pub req: HttpRequest,
    tx_buf: Vec<u8>,
    tx_off: usize,
    rx_buf: Vec<u8>,
    deadline_ms: u64,
}

impl PlainTcpConn {
    pub fn new(req: HttpRequest, deadline_ms: u64) -> Self {
        let tx_buf = build_plain_request(&req.host, req.port, req.use_tls, &req.path, req.post_body.as_ref());
        Self {
            req,
            tx_buf,
            tx_off: 0,
            rx_buf: Vec::new(),
            deadline_ms,
        }
    }
}

pub enum PlainTcpStep {
    Pending,
    Done(Vec<u8>),
    Err(&'static str),
}

pub enum ParsedHttp {
    Ok(Vec<u8>),
    /// Redirect that switches non-GET methods (e.g. `301`/`302`/`303`) to `GET`.
    Redirect(RedirectTarget),
    /// Redirect (`307`/`308`) that preserves the original HTTP method and body.
    RedirectPreserve(RedirectTarget),
    Err(&'static str),
}

/// Thread-safe asynchronous HTTP request/response mailbox shared by `net_c6` and `net_s3`.
pub struct HttpMailbox {
    pending: Option<HttpRequest>,
    pub status: HttpStatus,
    pub body: Vec<u8>,
    pub err: &'static str,
}

impl HttpMailbox {
    pub const fn new() -> Self {
        Self {
            pending: None,
            status: HttpStatus::Idle,
            body: Vec::new(),
            err: "",
        }
    }

    pub fn queue(
        &mut self,
        host: &str,
        port: u16,
        path: &str,
        use_tls: bool,
        post_body: Option<(String, Vec<u8>)>,
    ) -> bool {
        if self.status == HttpStatus::Busy {
            return false;
        }
        self.status = HttpStatus::Busy;
        self.body.clear();
        self.err = "";
        self.pending = Some(HttpRequest {
            host: String::from(host),
            port,
            path: String::from(path),
            use_tls,
            post_body,
            redirects: 0,
        });
        true
    }

    pub fn fail(&mut self, err: &'static str) {
        self.status = HttpStatus::Error;
        self.err = err;
        #[cfg(feature = "has-display")]
        crate::gui::mark_dirty();
    }

    pub fn on_disconnect(&mut self) {
        self.pending = None;
        if self.status == HttpStatus::Busy {
            self.fail("Network disconnected");
        }
    }

    pub fn finish_response(&mut self, req: &HttpRequest, raw: &[u8]) {
        let queue_redirect = |this: &mut Self, target: RedirectTarget, preserve_body: bool| {
            if req.redirects >= MAX_REDIRECTS {
                this.fail("Too many redirects");
                return;
            }
            let mut next = HttpRequest::from((target, req.redirects + 1));
            if preserve_body {
                next.post_body = req.post_body.clone();
            }
            this.pending = Some(next);
        };
        match parse_response(raw, &req.host, req.port, req.use_tls, &req.path) {
            ParsedHttp::Ok(body) => {
                self.body = body;
                self.status = HttpStatus::Done;
                #[cfg(feature = "has-display")]
                crate::gui::mark_dirty();
            }
            ParsedHttp::Redirect(target) => queue_redirect(self, target, false),
            ParsedHttp::RedirectPreserve(target) => queue_redirect(self, target, true),
            ParsedHttp::Err(err) => self.fail(err),
        }
    }
}

pub enum ClientPhase {
    Idle,
    Resolving {
        req: HttpRequest,
        query: dns::QueryHandle,
        deadline_ms: u64,
    },
    Connecting(PlainTcpConn),
}

fn connect_or_tls<'b, D: Device>(
    req: HttpRequest,
    ip: IpAddress,
    now_ms: u64,
    phy: &mut D,
    iface: &mut Interface,
    sockets: &mut SocketSet<'b>,
    tcp_handle: SocketHandle,
    mailbox: &Mutex<HttpMailbox>,
) -> ClientPhase {
    let sock = sockets.get_mut::<tcp::Socket>(tcp_handle);
    sock.abort();
    let local_port = 49152 + ((now_ms & 0x3FFF) as u16);
    if sock.connect(iface.context(), (ip, req.port), local_port).is_err() {
        mailbox.with(|m| m.fail("TCP connect failed"));
        return ClientPhase::Idle;
    }
    if req.use_tls {
        let res = run_https_request(
            phy,
            iface,
            sockets,
            tcp_handle,
            &req.host,
            req.port,
            &req.path,
            req.post_body.as_ref(),
        );
        sockets.get_mut::<tcp::Socket>(tcp_handle).abort();
        match res {
            Ok(raw) => mailbox.with(|m| m.finish_response(&req, &raw)),
            Err(err) => mailbox.with(|m| m.fail(err)),
        }
        ClientPhase::Idle
    } else {
        ClientPhase::Connecting(PlainTcpConn::new(req, now_ms + 8000))
    }
}

/// Result of polling `smoltcp`'s DHCPv4 socket for a single tick.
pub enum DhcpOutcome {
    Configured([u8; 4]),
    Deconfigured,
}

/// Poll DHCPv4 events, apply lease IP/router/DNS to `iface` + `dns_handle`, or clear link state on loss.
pub fn poll_dhcp_events(
    phase: &mut ClientPhase,
    iface: &mut Interface,
    sockets: &mut SocketSet<'_>,
    dhcp_handle: SocketHandle,
    dns_handle: SocketHandle,
    tcp_handle: SocketHandle,
    mailbox: &Mutex<HttpMailbox>,
) -> Option<DhcpOutcome> {
    let ev = match sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).poll()? {
        dhcpv4::Event::Configured(cfg) => {
            // Keep 8.8.8.8 as automatic secondary failover when DHCP gives fewer than 2 DNS servers.
            let fallback_dns = IpAddress::Ipv4(Ipv4Address::new(8, 8, 8, 8));
            let mut dns_list = [fallback_dns; 2];
            let mut dns_cnt = 0usize;
            for s in cfg.dns_servers.iter() {
                if s.is_unspecified() {
                    continue;
                }
                let ip = IpAddress::Ipv4(*s);
                if dns_list[..dns_cnt].contains(&ip) {
                    continue;
                }
                if dns_cnt < dns_list.len() {
                    dns_list[dns_cnt] = ip;
                    dns_cnt += 1;
                }
            }
            if dns_cnt == 0 {
                dns_cnt = 1;
            } else if dns_cnt == 1 && dns_list[0] != fallback_dns {
                dns_list[1] = fallback_dns;
                dns_cnt = 2;
            }
            Some((cfg.address, cfg.router, dns_list, dns_cnt))
        }
        dhcpv4::Event::Deconfigured => None,
    };
    if let Some((addr, router, dns_list, dns_cnt)) = ev {
        let octets = addr.address().octets();
        iface.update_ip_addrs(|addrs| {
            addrs.clear();
            let _ = addrs.push(smoltcp::wire::IpCidr::Ipv4(addr));
        });
        if let Some(r) = router {
            let _ = iface.routes_mut().add_default_ipv4_route(r);
        }
        sockets
            .get_mut::<dns::Socket>(dns_handle)
            .update_servers(&dns_list[..dns_cnt]);
        #[cfg(feature = "has-display")]
        crate::gui::mark_dirty();
        crate::kprintln!(
            "net: DHCP IP {}.{}.{}.{}",
            octets[0],
            octets[1],
            octets[2],
            octets[3]
        );
        Some(DhcpOutcome::Configured(octets))
    } else {
        let prev = core::mem::replace(phase, ClientPhase::Idle);
        *phase = clear_link_state(prev, iface, sockets, None, dns_handle, tcp_handle, mailbox);
        Some(DhcpOutcome::Deconfigured)
    }
}

/// Tear down link IP/routes/sockets and fail any in-flight DNS/HTTP request on disconnect or DHCP loss.
pub fn clear_link_state(
    phase: ClientPhase,
    iface: &mut Interface,
    sockets: &mut SocketSet<'_>,
    dhcp_handle: Option<SocketHandle>,
    dns_handle: SocketHandle,
    tcp_handle: SocketHandle,
    mailbox: &Mutex<HttpMailbox>,
) -> ClientPhase {
    if let ClientPhase::Resolving { query, .. } = phase {
        sockets.get_mut::<dns::Socket>(dns_handle).cancel_query(query);
    }
    mailbox.with(|h| h.on_disconnect());
    iface.update_ip_addrs(|addrs| addrs.clear());
    let _ = iface.routes_mut().remove_default_ipv4_route();
    if let Some(dh) = dhcp_handle {
        sockets.get_mut::<dhcpv4::Socket>(dh).reset();
    }
    sockets.get_mut::<tcp::Socket>(tcp_handle).abort();
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
    ClientPhase::Idle
}

/// Advance the non-blocking DNS + HTTP/1.0 + HTTPS TLS 1.3 client state machine.
pub fn step_client<'b, D: Device>(
    phase: ClientPhase,
    now_ms: u64,
    phy: &mut D,
    iface: &mut Interface,
    sockets: &mut SocketSet<'b>,
    dns_handle: SocketHandle,
    tcp_handle: SocketHandle,
    mailbox: &Mutex<HttpMailbox>,
) -> ClientPhase {
    match phase {
        ClientPhase::Idle => {
            let Some(req) = mailbox.with(|m| m.pending.take()) else {
                return ClientPhase::Idle;
            };
            if let Ok(ipv4) = req.host.parse::<Ipv4Address>() {
                return connect_or_tls(
                    req,
                    IpAddress::Ipv4(ipv4),
                    now_ms,
                    phy,
                    iface,
                    sockets,
                    tcp_handle,
                    mailbox,
                );
            }
            let dns_sock = sockets.get_mut::<dns::Socket>(dns_handle);
            match dns_sock.start_query(iface.context(), &req.host, DnsQueryType::A) {
                Ok(query) => ClientPhase::Resolving {
                    req,
                    query,
                    deadline_ms: now_ms + 6000,
                },
                Err(_) => {
                    mailbox.with(|m| m.fail("DNS query failed"));
                    ClientPhase::Idle
                }
            }
        }
        ClientPhase::Resolving {
            req,
            query,
            deadline_ms,
        } => {
            let dns_sock = sockets.get_mut::<dns::Socket>(dns_handle);
            if now_ms > deadline_ms {
                dns_sock.cancel_query(query);
                mailbox.with(|m| m.fail("DNS timeout"));
                return ClientPhase::Idle;
            }
            match dns_sock.get_query_result(query) {
                Ok(addrs) => {
                    if let Some(&ip) = addrs.first() {
                        connect_or_tls(
                            req,
                            ip,
                            now_ms,
                            phy,
                            iface,
                            sockets,
                            tcp_handle,
                            mailbox,
                        )
                    } else {
                        mailbox.with(|m| m.fail("DNS empty result"));
                        ClientPhase::Idle
                    }
                }
                Err(GetQueryResultError::Pending) => ClientPhase::Resolving {
                    req,
                    query,
                    deadline_ms,
                },
                Err(_) => {
                    mailbox.with(|m| m.fail("DNS failed"));
                    ClientPhase::Idle
                }
            }
        }
        ClientPhase::Connecting(mut conn) => {
            let sock = sockets.get_mut::<tcp::Socket>(tcp_handle);
            match step_plain_tcp(&mut conn, sock, now_ms) {
                PlainTcpStep::Pending => ClientPhase::Connecting(conn),
                PlainTcpStep::Done(raw) => {
                    mailbox.with(|m| m.finish_response(&conn.req, &raw));
                    ClientPhase::Idle
                }
                PlainTcpStep::Err(err) => {
                    mailbox.with(|m| m.fail(err));
                    ClientPhase::Idle
                }
            }
        }
    }
}

/// Parse a raw HTTP/1.x response, sync the wall-clock RTC from any `Date:` header,
/// validate the status code, detect `3xx` redirects (relative to `cur_path`), and decode chunked bodies.
pub fn parse_response(
    raw: &[u8],
    cur_host: &str,
    cur_port: u16,
    cur_tls: bool,
    cur_path: &str,
) -> ParsedHttp {
    if raw.is_empty() {
        return ParsedHttp::Err("Empty HTTP response");
    }
    let (hdr_bytes, body_raw) = match split_final_response(raw) {
        HeaderSplit::Final { hdr_bytes, body } => (hdr_bytes, body),
        HeaderSplit::IncompleteHttp => return ParsedHttp::Err("Incomplete HTTP response"),
        HeaderSplit::Headerless => return ParsedHttp::Ok(raw.to_vec()),
    };

    sync_clock_from_http_headers(hdr_bytes);
    let hdr = inspect_headers(hdr_bytes);

    match hdr.status_code {
        Some(code @ (301 | 302 | 303 | 307 | 308)) => {
            if let Some(loc) = hdr.location {
                if let Some(target) = parse_location(loc, cur_host, cur_port, cur_tls, cur_path) {
                    return if matches!(code, 307 | 308) {
                        ParsedHttp::RedirectPreserve(target)
                    } else {
                        ParsedHttp::Redirect(target)
                    };
                }
            }
            ParsedHttp::Err("Invalid HTTP redirect")
        }
        Some(400) => ParsedHttp::Err("HTTP 400 Bad Request"),
        Some(401) => ParsedHttp::Err("HTTP 401 Unauthorized"),
        Some(403) => ParsedHttp::Err("HTTP 403 Forbidden"),
        Some(404) => ParsedHttp::Err("HTTP 404 Not Found"),
        Some(429) => ParsedHttp::Err("HTTP 429 Rate Limited"),
        Some(400..=499) => ParsedHttp::Err("HTTP 4xx Client Error"),
        Some(500) => ParsedHttp::Err("HTTP 500 Server Error"),
        Some(502) => ParsedHttp::Err("HTTP 502 Bad Gateway"),
        Some(503) => ParsedHttp::Err("HTTP 503 Unavailable"),
        Some(500..=599) => ParsedHttp::Err("HTTP 5xx Server Error"),
        Some(204 | 304) => ParsedHttp::Ok(Vec::new()),
        _ if hdr.is_chunked => {
            if raw.len() < MAX_HTTP_RX && !chunked_complete(body_raw) {
                return ParsedHttp::Err("Truncated chunked HTTP body");
            }
            ParsedHttp::Ok(decode_chunked(body_raw))
        }
        _ => {
            if let Some(cl) = hdr.content_length {
                if raw.len() < MAX_HTTP_RX && body_raw.len() < cl {
                    return ParsedHttp::Err("Truncated HTTP body");
                }
                let take = cl.min(body_raw.len());
                ParsedHttp::Ok(body_raw[..take].to_vec())
            } else {
                ParsedHttp::Ok(body_raw.to_vec())
            }
        }
    }
}

enum HeaderSplit<'a> {
    Final { hdr_bytes: &'a [u8], body: &'a [u8] },
    IncompleteHttp,
    Headerless,
}

struct HttpHeaders<'a> {
    status_code: Option<u16>,
    location: Option<&'a str>,
    is_chunked: bool,
    content_length: Option<usize>,
}

fn trim_ascii_bytes(mut b: &[u8]) -> &[u8] {
    while let Some(&first) = b.first() {
        if first.is_ascii_whitespace() {
            b = &b[1..];
        } else {
            break;
        }
    }
    while let Some(&last) = b.last() {
        if last.is_ascii_whitespace() {
            b = &b[..b.len() - 1];
        } else {
            break;
        }
    }
    b
}

fn parse_status_code_bytes(status_line: &[u8]) -> Option<u16> {
    // Expected: "HTTP/1.1 200 OK" or "HTTP/1.0 301 Moved Permanently"
    let line = trim_ascii_bytes(status_line);
    let sp = line.iter().position(|&b| b.is_ascii_whitespace())?;
    let proto = &line[..sp];
    if !proto.starts_with(b"HTTP/") {
        return None;
    }
    let after_proto = trim_ascii_bytes(&line[sp + 1..]);
    let code_end = after_proto
        .iter()
        .position(|&b| b.is_ascii_whitespace())
        .unwrap_or(after_proto.len());
    let code_str = core::str::from_utf8(&after_proto[..code_end]).ok()?;
    code_str.parse::<u16>().ok()
}

/// Skip any leading `1xx` interim responses (e.g. `100 Continue`, `103 Early Hints`)
/// and return the final HTTP header block + body slice.
fn split_final_response(raw: &[u8]) -> HeaderSplit<'_> {
    let mut offset = 0usize;
    while offset < raw.len() {
        let slice = &raw[offset..];
        let Some(rel_pos) = slice.windows(4).position(|w| w == b"\r\n\r\n") else {
            return if offset > 0 || trim_ascii_bytes(slice).starts_with(b"HTTP/") {
                HeaderSplit::IncompleteHttp
            } else {
                HeaderSplit::Headerless
            };
        };
        let hdr_bytes = &slice[..rel_pos];
        let status_line = hdr_bytes.split(|&b| b == b'\n').next().unwrap_or(b"");
        if matches!(parse_status_code_bytes(status_line), Some(100..=199)) {
            offset += rel_pos + 4;
            continue;
        }
        return HeaderSplit::Final {
            hdr_bytes,
            body: &slice[rel_pos + 4..],
        };
    }
    HeaderSplit::IncompleteHttp
}

/// Inspect HTTP response headers byte-wise so non-UTF-8 values in unrelated headers
/// never bypass status checks, redirects, Content-Length, or chunked decoding.
fn inspect_headers(hdr_bytes: &[u8]) -> HttpHeaders<'_> {
    let mut lines = hdr_bytes.split(|&b| b == b'\n');
    let status_line = lines.next().unwrap_or(b"");
    let status_code = parse_status_code_bytes(status_line);
    let mut location: Option<&str> = None;
    let mut is_chunked = false;
    let mut content_length: Option<usize> = None;

    for raw_line in lines {
        let line = trim_ascii_bytes(raw_line);
        let Some(colon) = line.iter().position(|&b| b == b':') else {
            continue;
        };
        let name = trim_ascii_bytes(&line[..colon]);
        let val = trim_ascii_bytes(&line[colon + 1..]);
        if name.eq_ignore_ascii_case(b"location") {
            if let Ok(s) = core::str::from_utf8(val) {
                location = Some(s);
            }
        } else if name.eq_ignore_ascii_case(b"transfer-encoding")
            && contains_ascii_ci(val, b"chunked")
        {
            is_chunked = true;
        } else if name.eq_ignore_ascii_case(b"content-length") {
            if let Ok(s) = core::str::from_utf8(val) {
                if let Ok(n) = s.parse::<usize>() {
                    content_length = Some(n);
                }
            }
        }
    }

    HttpHeaders {
        status_code,
        location,
        is_chunked,
        content_length,
    }
}

fn contains_ascii_ci(hb: &[u8], nb: &[u8]) -> bool {
    if nb.is_empty() || nb.len() > hb.len() {
        return false;
    }
    hb.windows(nb.len()).any(|w| w.eq_ignore_ascii_case(nb))
}

fn strip_prefix_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let pb = prefix.as_bytes();
    let sb = s.as_bytes();
    if sb.len() >= pb.len() && sb[..pb.len()].eq_ignore_ascii_case(pb) {
        Some(&s[pb.len()..])
    } else {
        None
    }
}

/// Parse an absolute URL (`https://...`, `http://...`, or host/port/path) into `(host, port, path, use_tls)`.
/// Strips any `#fragment` and preserves `?query` strings even when `/` is omitted (e.g. `wttr.in?format=3`).
pub fn parse_url(raw: &str, default_tls: bool) -> Option<RedirectTarget> {
    let clean = raw.trim();
    let clean = clean.split_once('#').map_or(clean, |(u, _)| u);
    if clean.is_empty() {
        return None;
    }
    let (use_tls, rest) = if let Some(r) = strip_prefix_ascii_ci(clean, "https://") {
        (true, r)
    } else if let Some(r) = strip_prefix_ascii_ci(clean, "http://") {
        (false, r)
    } else {
        (default_tls, clean)
    };
    parse_authority_and_path(rest, use_tls)
}

fn resolve_relative_path(cur_path: &str, rel: &str) -> String {
    let cur_base = cur_path.split_once('?').map_or(cur_path, |(p, _)| p);
    if rel.starts_with('?') {
        let mut out = String::from(if cur_base.is_empty() { "/" } else { cur_base });
        out.push_str(rel);
        return out;
    }
    let cur_dir = match cur_base.rfind('/') {
        Some(idx) => &cur_base[..=idx],
        None => "/",
    };
    let (rel_path, rel_query) = match rel.find('?') {
        Some(qi) => (&rel[..qi], Some(&rel[qi..])),
        None => (rel, None),
    };
    let mut segs: Vec<&str> = Vec::new();
    for seg in cur_dir.split('/') {
        if !seg.is_empty() && seg != "." {
            segs.push(seg);
        }
    }
    for seg in rel_path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                let _ = segs.pop();
            }
            s => segs.push(s),
        }
    }
    let mut out = String::from("/");
    for (i, seg) in segs.iter().enumerate() {
        if i > 0 {
            out.push('/');
        }
        out.push_str(seg);
    }
    if rel_path.ends_with('/') && !segs.is_empty() {
        out.push('/');
    }
    if let Some(q) = rel_query {
        out.push_str(q);
    }
    out
}

/// Percent-encode spaces, control bytes, and non-ASCII UTF-8 in HTTP request-target paths (RFC 9112)
/// while preserving valid URI delimiters and existing `%XX` sequences.
fn sanitize_request_path(raw: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(raw.len());
    for &b in raw.as_bytes() {
        let safe = (0x21..=0x7E).contains(&b)
            && !matches!(b, b'"' | b'<' | b'>' | b'\\' | b'^' | b'`' | b'{' | b'|' | b'}');
        if safe {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    if out.is_empty() {
        out.push('/');
    }
    out
}

fn parse_location(
    loc: &str,
    cur_host: &str,
    cur_port: u16,
    cur_tls: bool,
    cur_path: &str,
) -> Option<RedirectTarget> {
    let loc = loc.trim();
    let loc = loc.split_once('#').map_or(loc, |(u, _)| u);
    if loc.is_empty() {
        return None;
    }
    if strip_prefix_ascii_ci(loc, "https://").is_some()
        || strip_prefix_ascii_ci(loc, "http://").is_some()
    {
        parse_url(loc, cur_tls)
    } else if let Some(rest) = loc.strip_prefix("//") {
        parse_authority_and_path(rest, cur_tls)
    } else if loc.starts_with('/') {
        Some(RedirectTarget {
            host: String::from(cur_host),
            port: cur_port,
            path: sanitize_request_path(loc),
            use_tls: cur_tls,
        })
    } else {
        Some(RedirectTarget {
            host: String::from(cur_host),
            port: cur_port,
            path: sanitize_request_path(&resolve_relative_path(cur_path, loc)),
            use_tls: cur_tls,
        })
    }
}

fn parse_authority_and_path(rest: &str, use_tls: bool) -> Option<RedirectTarget> {
    let slash_idx = rest.find('/');
    let query_idx = rest.find('?');
    let (authority, path) = match (slash_idx, query_idx) {
        (Some(si), Some(qi)) if qi < si => {
            let mut p = String::from("/");
            p.push_str(&rest[qi..]);
            (&rest[..qi], sanitize_request_path(&p))
        }
        (Some(si), _) => (&rest[..si], sanitize_request_path(&rest[si..])),
        (None, Some(qi)) => {
            let mut p = String::from("/");
            p.push_str(&rest[qi..]);
            (&rest[..qi], sanitize_request_path(&p))
        }
        (None, None) => (rest, String::from("/")),
    };
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (h, after_bracket) = inner.split_once(']')?;
        let port = if let Some(p) = after_bracket.strip_prefix(':') {
            p.parse::<u16>().ok()?
        } else if after_bracket.is_empty() {
            if use_tls { 443 } else { 80 }
        } else {
            return None;
        };
        (h, port)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h, p.parse::<u16>().ok()?),
            None => (authority, if use_tls { 443 } else { 80 }),
        }
    };
    if host.is_empty() || host.bytes().any(|b| b <= 0x20 || b >= 0x7F) || port == 0 {
        return None;
    }
    Some(RedirectTarget {
        host: String::from(host),
        port,
        path,
        use_tls,
    })
}

fn parse_chunk_line(slice: &[u8]) -> Option<(usize, usize)> {
    let rel_end = slice.windows(2).position(|w| w == b"\r\n")?;
    let line = &slice[..rel_end];
    let size_part = match line.iter().position(|&b| b == b';') {
        Some(semi) => &line[..semi],
        None => line,
    };
    let size_str = core::str::from_utf8(size_part).ok()?;
    let chunk_len = usize::from_str_radix(size_str.trim(), 16).ok()?;
    Some((chunk_len, rel_end + 2))
}

fn chunked_complete(data: &[u8]) -> bool {
    let mut i = 0usize;
    while i < data.len() {
        let Some((chunk_len, hdr_len)) = parse_chunk_line(&data[i..]) else {
            return false;
        };
        i += hdr_len;
        if chunk_len == 0 {
            let tail = &data[i..];
            return tail.starts_with(b"\r\n") || tail.windows(4).any(|w| w == b"\r\n\r\n");
        }
        let Some(next_i) = i.checked_add(chunk_len).and_then(|v| v.checked_add(2)) else {
            return false;
        };
        if next_i > data.len() {
            return false;
        }
        i = next_i;
    }
    false
}

/// Return `true` when headers + complete HTTP message framing (204/304, Content-Length, or chunked EOF) have arrived.
pub fn response_complete(raw: &[u8]) -> bool {
    let HeaderSplit::Final { hdr_bytes, body } = split_final_response(raw) else {
        return false;
    };
    let hdr = inspect_headers(hdr_bytes);
    if matches!(hdr.status_code, Some(204 | 304)) {
        return true;
    }
    if hdr.is_chunked {
        chunked_complete(body)
    } else if let Some(cl) = hdr.content_length {
        body.len() >= cl
    } else {
        false
    }
}

/// Decode HTTP/1.1 `Transfer-Encoding: chunked` body.
pub fn decode_chunked(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < data.len() {
        let Some((chunk_len, hdr_len)) = parse_chunk_line(&data[i..]) else {
            break;
        };
        i += hdr_len;
        if chunk_len == 0 {
            break;
        }
        let avail = data.len().saturating_sub(i);
        let take = chunk_len.min(avail);
        out.extend_from_slice(&data[i..i + take]);
        i += take;
        // Skip trailing CRLF after chunk data.
        if i + 2 <= data.len() && &data[i..i + 2] == b"\r\n" {
            i += 2;
        } else if i < data.len() && data[i] == b'\n' {
            i += 1;
        }
    }
    out
}

/// Parse RFC 7231 `Date: Day, DD Mon YYYY HH:MM:SS GMT` header and sync full UTC date & time.
pub fn sync_clock_from_http_headers(hdr_bytes: &[u8]) {
    for raw_line in hdr_bytes.split(|&b| b == b'\n') {
        let Ok(trimmed) = core::str::from_utf8(trim_ascii_bytes(raw_line)) else {
            continue;
        };
        let Some(rest) = strip_prefix_ascii_ci(trimmed, "date:") else {
            continue;
        };
        let mut day: Option<u8> = None;
        let mut month: Option<u8> = None;
        let mut year: Option<u16> = None;
        let mut hms: Option<(u8, u8, u8)> = None;

        for tok in rest.split_whitespace() {
            let b = tok.as_bytes();
            if b.len() == 8 && b[2] == b':' && b[5] == b':' {
                let d = |i: usize| b[i].wrapping_sub(b'0');
                if d(0) <= 9 && d(1) <= 9 && d(3) <= 9 && d(4) <= 9 && d(6) <= 9 && d(7) <= 9 {
                    let hh = d(0) * 10 + d(1);
                    let mm = d(3) * 10 + d(4);
                    let ss = d(6) * 10 + d(7);
                    if hh < 24 && mm < 60 && ss < 60 {
                        hms = Some((hh, mm, ss));
                    }
                }
            } else if b.len() == 4 && b.iter().all(|c| c.is_ascii_digit()) {
                if let Ok(y) = tok.parse::<u16>() {
                    if (2020..=2099).contains(&y) {
                        year = Some(y);
                    }
                }
            } else if (1..=2).contains(&b.len()) && b.iter().all(|c| c.is_ascii_digit()) {
                if let Ok(dd) = tok.parse::<u8>() {
                    if (1..=31).contains(&dd) && day.is_none() {
                        day = Some(dd);
                    }
                }
            } else if month.is_none() {
                month = match tok {
                    "Jan" => Some(1),
                    "Feb" => Some(2),
                    "Mar" => Some(3),
                    "Apr" => Some(4),
                    "May" => Some(5),
                    "Jun" => Some(6),
                    "Jul" => Some(7),
                    "Aug" => Some(8),
                    "Sep" => Some(9),
                    "Oct" => Some(10),
                    "Nov" => Some(11),
                    "Dec" => Some(12),
                    _ => None,
                };
            }
        }

        if let Some((hh, mm, ss)) = hms {
            let first_sync = !time::is_wall_synced();
            if let (Some(y), Some(mo), Some(da)) = (year, month, day) {
                time::set_utc_datetime(y, mo, da, hh, mm, ss);
            } else {
                time::set_utc_hms(hh, mm, ss);
            }
            crate::drivers::rtc_pcf85063::sync_from_wall();
            if first_sync {
                let tz = time::tz_offset_hours();
                if let Some(dt) = time::wall_datetime() {
                    crate::kprintln!(
                        "time: synced {:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC -> {}, {:02}/{:02}/{:04} {:02}:{:02}:{:02} (UTC{:+})",
                        year.unwrap_or(dt.year),
                        month.unwrap_or(dt.month),
                        day.unwrap_or(dt.day),
                        hh,
                        mm,
                        ss,
                        dt.weekday_str(),
                        dt.day,
                        dt.month,
                        dt.year,
                        dt.hour,
                        dt.minute,
                        dt.second,
                        tz
                    );
                }
            }
            return;
        }
    }
}

struct EspHwRng;

impl RngCore for EspHwRng {
    fn next_u32(&mut self) -> u32 {
        esp_hal::rng::Rng::new().random()
    }

    fn next_u64(&mut self) -> u64 {
        let hi = self.next_u32() as u64;
        let lo = self.next_u32() as u64;
        (hi << 32) | lo
    }

    fn fill_bytes(&mut self, dest: &mut [u8]) {
        let rng = esp_hal::rng::Rng::new();
        for chunk in dest.chunks_mut(4) {
            let v = rng.random().to_le_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

impl CryptoRng for EspHwRng {}

#[derive(Debug, Clone, Copy)]
struct SmolIoErr(embedded_io::ErrorKind);

impl core::fmt::Display for SmolIoErr {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl core::error::Error for SmolIoErr {}

impl embedded_io::Error for SmolIoErr {
    fn kind(&self) -> embedded_io::ErrorKind {
        self.0
    }
}

struct SmoltcpTlsStream<'a, 'b, D: Device> {
    phy: &'a mut D,
    iface: &'a mut Interface,
    sockets: &'a mut SocketSet<'b>,
    handle: SocketHandle,
    deadline_ms: u64,
}

impl<'a, 'b, D: Device> SmoltcpTlsStream<'a, 'b, D> {
    fn poll_net(&mut self) {
        let ts = Instant::from_millis(time::millis() as i64);
        self.iface.poll(ts, self.phy, self.sockets);
    }
}

impl<'a, 'b, D: Device> embedded_io::ErrorType for SmoltcpTlsStream<'a, 'b, D> {
    type Error = SmolIoErr;
}

impl<'a, 'b, D: Device> IoRead for SmoltcpTlsStream<'a, 'b, D> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        let delay = esp_hal::delay::Delay::new();
        loop {
            self.poll_net();
            let sock = self.sockets.get_mut::<tcp::Socket>(self.handle);
            if sock.can_recv() {
                match sock.recv_slice(buf) {
                    Ok(n) if n > 0 => return Ok(n),
                    Ok(_) => {}
                    Err(_) => return Err(SmolIoErr(embedded_io::ErrorKind::Other)),
                }
            } else if !sock.may_recv() || !sock.is_active() {
                return Ok(0);
            }
            if time::millis() > self.deadline_ms {
                return Err(SmolIoErr(embedded_io::ErrorKind::TimedOut));
            }
            delay.delay_millis(2);
        }
    }
}

impl<'a, 'b, D: Device> IoWrite for SmoltcpTlsStream<'a, 'b, D> {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        let delay = esp_hal::delay::Delay::new();
        loop {
            self.poll_net();
            let sock = self.sockets.get_mut::<tcp::Socket>(self.handle);
            if sock.can_send() {
                match sock.send_slice(buf) {
                    Ok(n) if n > 0 => {
                        self.poll_net();
                        return Ok(n);
                    }
                    Ok(_) => {}
                    Err(_) => return Err(SmolIoErr(embedded_io::ErrorKind::Other)),
                }
            } else if !sock.may_send() || !sock.is_active() {
                return Err(SmolIoErr(embedded_io::ErrorKind::BrokenPipe));
            }
            if time::millis() > self.deadline_ms {
                return Err(SmolIoErr(embedded_io::ErrorKind::TimedOut));
            }
            delay.delay_millis(2);
        }
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        self.poll_net();
        Ok(())
    }
}

/// Format an HTTP/1.0 GET or POST request header block (`Connection: close`),
/// including `:port` in `Host:` whenever `port` differs from the scheme default (RFC 9110 §7.2).
pub fn format_request_head(
    host: &str,
    port: u16,
    use_tls: bool,
    path: &str,
    post_body: Option<&(String, Vec<u8>)>,
) -> String {
    let default_port = if use_tls { 443 } else { 80 };
    let bracketed = host.contains(':') && !host.starts_with('[');
    let mut host_hdr = String::with_capacity(host.len() + 8);
    if bracketed {
        host_hdr.push('[');
        host_hdr.push_str(host);
        host_hdr.push(']');
    } else {
        host_hdr.push_str(host);
    }
    if port != default_port && port != 0 {
        let _ = write!(host_hdr, ":{}", port);
    }

    let mut hdr = String::new();
    if let Some((ct, body)) = post_body {
        let _ = write!(
            hdr,
            "POST {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: esp32-os/0.1\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            path,
            host_hdr,
            ct,
            body.len()
        );
    } else {
        let _ = write!(
            hdr,
            "GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: esp32-os/0.1\r\nAccept: */*\r\nConnection: close\r\n\r\n",
            path, host_hdr
        );
    }
    hdr
}

/// Build complete wire bytes (headers + optional POST body) for plain TCP HTTP requests.
pub fn build_plain_request(
    host: &str,
    port: u16,
    use_tls: bool,
    path: &str,
    post_body: Option<&(String, Vec<u8>)>,
) -> Vec<u8> {
    let mut wire = format_request_head(host, port, use_tls, path, post_body).into_bytes();
    if let Some((_, body)) = post_body {
        wire.extend_from_slice(body);
    }
    wire
}

/// Advance a plain TCP HTTP/1.0 request over a non-blocking `smoltcp` TCP socket.
pub fn step_plain_tcp(conn: &mut PlainTcpConn, sock: &mut tcp::Socket, now_ms: u64) -> PlainTcpStep {
    if now_ms > conn.deadline_ms {
        sock.abort();
        return PlainTcpStep::Err("HTTP timeout");
    }
    if conn.tx_off < conn.tx_buf.len() && sock.can_send() {
        if let Ok(n) = sock.send_slice(&conn.tx_buf[conn.tx_off..]) {
            conn.tx_off += n;
        }
    }
    while sock.can_recv() {
        let mut tmp = [0u8; 512];
        match sock.recv_slice(&mut tmp) {
            Ok(n) if n > 0 => {
                let cap = MAX_HTTP_RX.saturating_sub(conn.rx_buf.len());
                let take = n.min(cap);
                if take > 0 {
                    conn.rx_buf.extend_from_slice(&tmp[..take]);
                }
            }
            _ => break,
        }
    }
    let tx_done = conn.tx_off >= conn.tx_buf.len();
    if tx_done
        && (response_complete(&conn.rx_buf)
            || (!sock.may_recv() && !sock.can_recv() && sock.state() != tcp::State::SynSent))
    {
        sock.close();
        return PlainTcpStep::Done(core::mem::take(&mut conn.rx_buf));
    }
    if !conn.rx_buf.is_empty() && conn.rx_buf.len() >= MAX_HTTP_RX {
        sock.close();
        return PlainTcpStep::Done(core::mem::take(&mut conn.rx_buf));
    }
    if !sock.is_active() {
        if !conn.rx_buf.is_empty() {
            sock.close();
            return PlainTcpStep::Done(core::mem::take(&mut conn.rx_buf));
        }
        sock.abort();
        return PlainTcpStep::Err(if conn.tx_off == 0 {
            "TCP connection refused"
        } else {
            "Empty HTTP response"
        });
    }
    PlainTcpStep::Pending
}

/// Perform a blocking HTTPS (TLS 1.3) GET or POST request over an already-initiated
/// `smoltcp` TCP socket and return the raw HTTP response bytes (headers + body).
pub fn run_https_request<'b, D: Device>(
    phy: &mut D,
    iface: &mut Interface,
    sockets: &mut SocketSet<'b>,
    tcp_handle: SocketHandle,
    host: &str,
    port: u16,
    path: &str,
    post_body: Option<&(String, Vec<u8>)>,
) -> Result<Vec<u8>, &'static str> {
    let deadline_ms = time::millis() + 14_000;
    let delay = esp_hal::delay::Delay::new();

    // Wait for TCP handshake to complete.
    loop {
        let ts = Instant::from_millis(time::millis() as i64);
        iface.poll(ts, phy, sockets);
        let sock = sockets.get_mut::<tcp::Socket>(tcp_handle);
        if sock.may_send() {
            break;
        }
        if !sock.is_active() {
            return Err("TLS TCP closed");
        }
        if time::millis() > deadline_ms {
            return Err("TLS TCP timeout");
        }
        delay.delay_millis(2);
    }

    // Allocate 16 KiB TLS record buffers in PSRAM (> 4 KiB routes to PSRAM heap).
    let mut read_buf = vec![0u8; 16_384];
    let mut write_buf = vec![0u8; 16_384];

    let stream = SmoltcpTlsStream {
        phy,
        iface,
        sockets,
        handle: tcp_handle,
        deadline_ms,
    };

    let config = TlsConfig::new()
        .with_server_name(host)
        .enable_rsa_signatures();
    let mut tls = TlsConnection::new(stream, &mut read_buf, &mut write_buf);
    tls.open(TlsContext::new(
        &config,
        UnsecureProvider::new::<Aes128GcmSha256>(EspHwRng),
    ))
    .map_err(|_| "TLS handshake failed")?;

    let hdr = format_request_head(host, port, true, path, post_body);
    if let Some((_, body)) = post_body {
        tls.write_all(hdr.as_bytes())
            .map_err(|_| "TLS write hdr failed")?;
        tls.write_all(body).map_err(|_| "TLS write body failed")?;
    } else {
        tls.write_all(hdr.as_bytes())
            .map_err(|_| "TLS write failed")?;
    }
    let _ = tls.flush();

    let mut rx_buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        match tls.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let cap = MAX_HTTP_RX.saturating_sub(rx_buf.len());
                let take = n.min(cap);
                rx_buf.extend_from_slice(&chunk[..take]);
                if rx_buf.len() >= MAX_HTTP_RX || response_complete(&rx_buf) {
                    break;
                }
            }
            Err(_) => {
                if matches!(split_final_response(&rx_buf), HeaderSplit::Final { .. }) {
                    break;
                }
                return Err("TLS read failed");
            }
        }
    }

    let _ = tls.close();
    Ok(rx_buf)
}
