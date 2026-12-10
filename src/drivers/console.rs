//! Buffered serial console.
//!
//! The console can run on either a classic UART or the chip's native
//! USB-Serial-JTAG peripheral (selected by the board profile). Tasks print by
//! *enqueueing* bytes into a ring buffer; the kernel loop flushes the buffer to
//! the hardware whenever it has room. This keeps the time spent with interrupts
//! disabled short, which matters because output at 115200 baud is slow compared
//! to the CPU.

use core::fmt;

use esp_hal::Blocking;
use esp_hal::uart::{Config as UartConfig, Uart};
use esp_hal::usb::usb_serial_jtag::UsbSerialJtag;

use crate::kernel::sync::Mutex;

const TX_CAPACITY: usize = 1024;
/// Maximum number of bytes pushed into the hardware FIFO per flush call.
const FLUSH_BUDGET: usize = 64;

enum Transport {
    Uart(Uart<'static, Blocking>),
    UsbSerialJtag(UsbSerialJtag<'static, Blocking>),
}

impl Transport {
    fn can_write(&mut self) -> bool {
        match self {
            Transport::Uart(uart) => uart.write_ready(),
            // The JTAG FIFO is small; probe it per byte instead.
            Transport::UsbSerialJtag(_) => true,
        }
    }

    /// Try to push one byte without blocking. Returns `false` if the hardware
    /// FIFO is full.
    fn try_write(&mut self, byte: u8) -> bool {
        match self {
            Transport::Uart(uart) => uart.write(&[byte]).is_ok(),
            Transport::UsbSerialJtag(jtag) => jtag.write_byte_nb(byte).is_ok(),
        }
    }

    /// Kick the transmitter so partially filled packets do not sit around.
    fn flush(&mut self) {
        if let Transport::UsbSerialJtag(jtag) = self {
            let _ = jtag.flush_tx_nb();
        }
    }

    fn read(&mut self) -> Option<u8> {
        match self {
            Transport::Uart(uart) => {
                if !uart.read_ready() {
                    return None;
                }
                let mut buffer = [0u8; 1];
                match uart.read_buffered(&mut buffer) {
                    Ok(1) => Some(buffer[0]),
                    _ => None,
                }
            }
            Transport::UsbSerialJtag(jtag) => jtag.read_byte().ok(),
        }
    }
}

struct Console {
    transport: Transport,
    tx: [u8; TX_CAPACITY],
    head: usize,
    tail: usize,
}

impl Console {
    fn new(transport: Transport) -> Self {
        Self {
            transport,
            tx: [0; TX_CAPACITY],
            head: 0,
            tail: 0,
        }
    }

    fn push(&mut self, byte: u8) {
        let next = (self.head + 1) % TX_CAPACITY;
        if next != self.tail {
            self.tx[self.head] = byte;
            self.head = next;
        }
    }

    fn write_out(&mut self, budget: usize) {
        for _ in 0..budget {
            if self.head == self.tail || !self.transport.can_write() {
                break;
            }
            let byte = self.tx[self.tail];
            if !self.transport.try_write(byte) {
                break;
            }
            self.tail = (self.tail + 1) % TX_CAPACITY;
        }
        self.transport.flush();
    }
}

impl fmt::Write for Console {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for &byte in text.as_bytes() {
            self.push(byte);
            mirror(byte);
        }
        Ok(())
    }
}

/// Copy one transmitted byte into the GUI's console mirror (if compiled in).
#[inline]
fn mirror(byte: u8) {
    #[cfg(feature = "has-display")]
    crate::gui::log::push_byte(byte);
    #[cfg(not(feature = "has-display"))]
    let _ = byte;
}

static CONSOLE: Mutex<Option<Console>> = Mutex::new(None);

/// Initialise the console on UART0.
pub fn init_uart(uart: Uart<'static, Blocking>) {
    CONSOLE.with(|slot| *slot = Some(Console::new(Transport::Uart(uart))));
}

/// Initialise the console on the native USB-Serial-JTAG peripheral.
pub fn init_usb_serial_jtag(jtag: UsbSerialJtag<'static, Blocking>) {
    CONSOLE.with(|slot| *slot = Some(Console::new(Transport::UsbSerialJtag(jtag))));
}

/// Format and enqueue text. Never touches the hardware directly.
pub fn print_fmt(args: fmt::Arguments) {
    CONSOLE.with(|slot| {
        if let Some(console) = slot {
            let _ = fmt::Write::write_fmt(console, args);
        }
    });
}

/// Enqueue a single byte (used to echo typed characters).
pub fn write_byte(byte: u8) {
    CONSOLE.with(|slot| {
        if let Some(console) = slot {
            console.push(byte);
            mirror(byte);
            console.write_out(8);
        }
    });
}

/// Push as much pending output to the hardware as the FIFO allows.
pub fn flush() {
    CONSOLE.with(|slot| {
        if let Some(console) = slot {
            console.write_out(FLUSH_BUDGET);
        }
    });
}

/// Write a large string reliably over the serial port (draining the TX ring buffer as needed).
pub fn write_str_blocking(s: &str) {
    for chunk in s.as_bytes().chunks(256) {
        while has_pending() {
            flush();
        }
        CONSOLE.with(|slot| {
            if let Some(console) = slot {
                for &b in chunk {
                    console.push(b);
                }
            }
        });
    }
    while has_pending() {
        flush();
    }
}

/// True if there is still output waiting to be transmitted.
pub fn has_pending() -> bool {
    CONSOLE.with(|slot| {
        slot.as_ref()
            .is_some_and(|console| console.head != console.tail)
    })
}

/// Read one received byte, if any. Non-blocking.
pub fn read_byte() -> Option<u8> {
    CONSOLE.with(|slot| slot.as_mut().and_then(|console| console.transport.read()))
}

/// Default UART configuration for the serial console.
pub fn default_config() -> UartConfig {
    UartConfig::default()
}
