//! Kernel message ring buffer (`dmesg` / `/var/log/dmesg`).
//!
//! Captures every byte written through the kernel console into a fixed 4 KiB
//! circular buffer so boot and driver diagnostics can be inspected later via
//! `dmesg` or `cat /var/log/dmesg` on both display and headless boards.

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, Ordering};

use super::sync::Mutex;

const CAPACITY: usize = 4096;

struct Ring {
    buf: [u8; CAPACITY],
    head: usize,
    len: usize,
}

impl Ring {
    const fn new() -> Self {
        Self {
            buf: [0; CAPACITY],
            head: 0,
            len: 0,
        }
    }

    fn push(&mut self, byte: u8) {
        self.buf[self.head] = byte;
        self.head = (self.head + 1) % CAPACITY;
        if self.len < CAPACITY {
            self.len += 1;
        }
    }
}

static DMESG: Mutex<Ring> = Mutex::new(Ring::new());
static DUMPING: AtomicBool = AtomicBool::new(false);

/// Record a byte emitted by the kernel console.
#[inline]
pub fn push_byte(byte: u8) {
    if DUMPING.load(Ordering::Relaxed) {
        return;
    }
    DMESG.with(|r| r.push(byte));
}

/// Dump the buffered kernel log into `out` without holding the ring lock
/// across `Write` calls (prevents re-entrant deadlock when `out` writes to
/// the console).
pub fn dump<W: Write>(out: &mut W) {
    DUMPING.store(true, Ordering::Relaxed);
    let (start, total) = DMESG.with(|r| {
        if r.len == 0 {
            (0, 0)
        } else {
            ((r.head + CAPACITY - r.len) % CAPACITY, r.len)
        }
    });

    let mut offset = 0usize;
    let mut chunk = [0u8; 128];
    while offset < total {
        let n = (total - offset).min(chunk.len());
        DMESG.with(|r| {
            for (i, dst) in chunk[..n].iter_mut().enumerate() {
                *dst = r.buf[(start + offset + i) % CAPACITY];
            }
        });
        for &b in &chunk[..n] {
            if b == b'\r' {
                continue;
            }
            if b == b'\n' || (0x20..=0x7E).contains(&b) || b == b'\t' {
                let _ = out.write_char(b as char);
            }
        }
        offset += n;
    }
    DUMPING.store(false, Ordering::Relaxed);
}

/// Return up to `max_lines` most recent non-empty kernel log lines (newest first),
/// stripping ANSI escape sequences so they render cleanly in on-device UI lists.
pub fn recent_lines(max_lines: usize) -> alloc::vec::Vec<alloc::string::String> {
    use alloc::string::String;
    use alloc::vec::Vec;

    let mut raw = String::new();
    dump(&mut raw);

    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines().rev() {
        let mut clean = String::new();
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == 0x1B && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                i += 2;
                while i < bytes.len() && !(bytes[i] >= b'@' && bytes[i] <= b'~') {
                    i += 1;
                }
                i = (i + 1).min(bytes.len());
                continue;
            }
            let b = bytes[i];
            if (0x20..=0x7E).contains(&b) {
                clean.push(b as char);
            }
            i += 1;
        }
        let trimmed = clean.trim();
        if !trimmed.is_empty() {
            lines.push(String::from(trimmed));
            if lines.len() >= max_lines {
                break;
            }
        }
    }
    lines
}

/// Clear the kernel message ring buffer.
pub fn clear() {
    DMESG.with(|r| {
        r.head = 0;
        r.len = 0;
    });
}

/// Return `(used_bytes, capacity_bytes)` for the `dmesg` ring buffer.
pub fn stats() -> (usize, usize) {
    DMESG.with(|r| (r.len, CAPACITY))
}
