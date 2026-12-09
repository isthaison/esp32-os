//! A small mirror of the serial console for the GUI's log panel.
//!
//! The console driver feeds every byte it transmits here (see
//! `drivers::console`), so the panel shows exactly what a serial terminal would
//! show - including the shell prompt and typed characters. ANSI escape
//! sequences and carriage returns are stripped; text is split into lines.
//!
//! The ring is fixed-size (no allocation), and the partial line that has not
//! been terminated by `\n` yet is shown as the newest line.

use crate::kernel::sync::Mutex;

const COLS: usize = 120;
const ROWS: usize = 48;
/// Maximum number of lines [`with_recent`] can hand out at once.
pub const MAX_LINES: usize = 16;

struct Log {
    rows: [[u8; COLS]; ROWS],
    lens: [u8; ROWS],
    /// Index of the slot where the next committed line will be stored.
    next: usize,
    /// Number of valid committed lines (saturates at `ROWS`).
    count: usize,
    current: [u8; COLS],
    current_len: usize,
    escape: u8,
}

impl Log {
    const fn new() -> Self {
        Self {
            rows: [[0; COLS]; ROWS],
            lens: [0; ROWS],
            next: 0,
            count: 0,
            current: [0; COLS],
            current_len: 0,
            escape: 0,
        }
    }

    fn commit(&mut self) {
        let index = self.next;
        let len = self.current_len.min(COLS);
        self.rows[index][..len].copy_from_slice(&self.current[..len]);
        self.lens[index] = len as u8;
        self.next = (self.next + 1) % ROWS;
        if self.count < ROWS {
            self.count += 1;
        }
        self.current_len = 0;
    }

    fn push(&mut self, byte: u8) {
        // Drop ANSI CSI sequences (colours, cursor movement) entirely.
        match self.escape {
            1 => {
                self.escape = if byte == b'[' { 2 } else { 0 };
                return;
            }
            2 => {
                if (0x40..=0x7E).contains(&byte) {
                    self.escape = 0;
                }
                return;
            }
            _ => {}
        }

        match byte {
            b'\x1b' => self.escape = 1,
            b'\r' => {}
            b'\n' => self.commit(),
            0x08 => {
                if self.current_len > 0 {
                    self.current_len -= 1;
                }
            }
            byte if byte >= 0x20 => {
                if self.current_len < COLS {
                    self.current[self.current_len] = byte;
                    self.current_len += 1;
                }
            }
            _ => {}
        }
    }
}

static LOG: Mutex<Log> = Mutex::new(Log::new());

/// Feed one transmitted byte into the mirror.
pub fn push_byte(byte: u8) {
    LOG.with(|log| log.push(byte));
}

/// Throw away everything captured so far (used by the `clear` command).
pub fn clear() {
    LOG.with(|log| {
        log.count = 0;
        log.next = 0;
        log.current_len = 0;
    });
}

/// Call `f` with the newest `max` lines (oldest first).
///
/// The pending, not-yet-terminated line is included as the last entry when it
/// is non-empty.
pub fn with_recent<R>(max: usize, f: impl FnOnce(&[&[u8]]) -> R) -> R {
    LOG.with(|log| {
        let mut views: [&[u8]; MAX_LINES] = [&[]; MAX_LINES];

        let pending = log.current_len > 0;
        let total = log.count + if pending { 1 } else { 0 };
        let take = max.min(MAX_LINES).min(total);
        let first = total - take;

        for (slot, logical) in (first..total).enumerate() {
            if logical < log.count {
                let index = (log.next + ROWS - log.count + logical) % ROWS;
                let len = log.lens[index] as usize;
                views[slot] = &log.rows[index][..len];
            } else {
                views[slot] = &log.current[..log.current_len];
            }
        }

        f(&views[..take])
    })
}
