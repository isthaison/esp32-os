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
