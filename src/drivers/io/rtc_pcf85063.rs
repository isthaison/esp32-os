//! PCF85063A / PCF8563 I2C Real-Time Clock (RTC) driver (`0x51`).
//!
//! Present on Waveshare ESP32-P4-WIFI6-Touch-LCD-7B, Waveshare ESP32-P4-NANO,
//! and similar boards with a coin-cell-backed RTC on `I2C0`.

use crate::drivers::i2c_bus;
use crate::kernel::sync::Mutex;
use crate::kernel::time::DateTime;

pub const DEFAULT_ADDR: u8 = 0x51;

const REG_CTRL1: u8 = 0x00;
const REG_SECONDS: u8 = 0x04;

static RTC_ADDR: Mutex<Option<u8>> = Mutex::new(None);

fn bcd_to_bin(v: u8) -> u8 {
    (v & 0x0F) + ((v >> 4) * 10)
}

fn bin_to_bcd(v: u8) -> u8 {
    ((v / 10) << 4) | (v % 10)
}

/// Probe for a PCF85063 RTC at `addr` (default `0x51`) and verify it responds.
pub fn init(addr: u8) -> Result<(), &'static str> {
    let mut buf = [0u8; 1];
    i2c_bus::write_read(addr, &[REG_CTRL1], &mut buf)
        .map_err(|_| "PCF85063 RTC not detected on I2C0")?;
    RTC_ADDR.with(|slot| *slot = Some(addr));
    Ok(())
}

pub fn is_ready() -> bool {
    RTC_ADDR.with(|slot| slot.is_some())
}

/// Read the current date/time from the hardware RTC.
pub fn read_datetime() -> Result<DateTime, &'static str> {
    let addr = RTC_ADDR.with(|slot| *slot).ok_or("RTC not initialised")?;
    let mut regs = [0u8; 7];
    i2c_bus::write_read(addr, &[REG_SECONDS], &mut regs).map_err(|_| "RTC I2C read failed")?;
    if (regs[0] & 0x80) != 0 {
        return Err("RTC oscillator stopped (battery unset)");
    }
    let second = bcd_to_bin(regs[0] & 0x7F);
    let minute = bcd_to_bin(regs[1] & 0x7F);
    let hour = bcd_to_bin(regs[2] & 0x3F);
    let day = bcd_to_bin(regs[3] & 0x3F);
    let weekday = regs[4] & 0x07;
    let month = bcd_to_bin(regs[5] & 0x1F);
    let year = 2000u16 + bcd_to_bin(regs[6]) as u16;
    if second > 59
        || minute > 59
        || hour > 23
        || !(1..=31).contains(&day)
        || !(1..=12).contains(&month)
        || !(2000..=2099).contains(&year)
    {
        return Err("RTC date/time out of range");
    }
    Ok(DateTime {
        year,
        month,
        day,
        weekday,
        hour,
        minute,
        second,
    })
}

/// Write a UTC date/time to the hardware RTC.
pub fn write_datetime(dt: DateTime) -> Result<(), &'static str> {
    let addr = RTC_ADDR.with(|slot| *slot).ok_or("RTC not initialised")?;
    if dt.year < 2000 || dt.year > 2099 {
        return Err("RTC year must be 2000..=2099");
    }
    let payload = [
        REG_SECONDS,
        bin_to_bcd(dt.second.min(59)),
        bin_to_bcd(dt.minute.min(59)),
        bin_to_bcd(dt.hour.min(23)),
        bin_to_bcd(dt.day.clamp(1, 31)),
        dt.weekday % 7,
        bin_to_bcd(dt.month.clamp(1, 12)),
        bin_to_bcd((dt.year - 2000) as u8),
    ];
    i2c_bus::write(addr, &payload).map_err(|_| "RTC I2C write failed")
}

/// If a PCF85063 RTC is present and kernel wall time is synced, persist UTC time to it.
pub fn sync_from_wall() {
    if is_ready() {
        if let Some(dt) = crate::kernel::time::utc_datetime() {
            let _ = write_datetime(dt);
        }
    }
}
