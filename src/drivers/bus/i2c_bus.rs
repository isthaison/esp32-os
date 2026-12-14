//! Shared blocking I2C0 bus for onboard peripherals (touch, audio codec, IO expander).

use esp_hal::gpio::AnyPin;
use esp_hal::i2c::master::{Config, Error, I2c};
use esp_hal::peripherals::I2C0;
use esp_hal::time::Rate;

use crate::kernel::sync::Mutex;

static I2C0_BUS: Mutex<Option<I2c<'static, esp_hal::Blocking>>> = Mutex::new(None);

/// Initialise the shared I2C0 master bus once.
pub fn init(
    peripheral: I2C0<'static>,
    sda: u8,
    scl: u8,
    freq_khz: u32,
) -> Result<(), &'static str> {
    let i2c = I2c::new(
        peripheral,
        Config::default().with_frequency(Rate::from_khz(freq_khz)),
    )
    .map_err(|_| "invalid I2C0 configuration")?
    .with_sda(unsafe { AnyPin::steal(sda) })
    .with_scl(unsafe { AnyPin::steal(scl) });

    I2C0_BUS.with(|slot| *slot = Some(i2c));
    Ok(())
}

/// Return whether the shared I2C0 master bus has been initialised.
pub fn is_ready() -> bool {
    I2C0_BUS.with(|slot| slot.is_some())
}

/// Run a closure with exclusive access to the shared I2C0 master.
pub fn with<R>(f: impl FnOnce(&mut I2c<'static, esp_hal::Blocking>) -> R) -> Option<R> {
    I2C0_BUS.with(|slot| slot.as_mut().map(f))
}

/// Write bytes to a 7-bit I2C device address.
pub fn write(addr: u8, bytes: &[u8]) -> Result<(), Error> {
    with(|i2c| i2c.write(addr, bytes)).unwrap_or(Err(Error::Timeout))
}

/// Write then read from a 7-bit I2C device address.
pub fn write_read(addr: u8, write_bytes: &[u8], read_buf: &mut [u8]) -> Result<(), Error> {
    with(|i2c| i2c.write_read(addr, write_bytes, read_buf)).unwrap_or(Err(Error::Timeout))
}

/// Probe whether a 7-bit I2C address ACKs on the shared bus.
pub fn probe(addr: u8) -> bool {
    let mut dummy = [0u8; 1];
    write_read(addr, &[], &mut dummy).is_ok() || write(addr, &[]).is_ok()
}

/// Scan standard 7-bit I2C addresses (`0x08..=0x77`) and return those that ACK.
pub fn scan() -> alloc::vec::Vec<u8> {
    let mut found = alloc::vec::Vec::new();
    for addr in 0x08u8..=0x77u8 {
        if probe(addr) {
            found.push(addr);
        }
    }
    found
}
