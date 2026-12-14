//! Shared I2C0 bus scanner & device registry OS service (`i2c:*`, `{i2c_count}`, `{i2c_summary}`).

use core::fmt::Write;

use crate::drivers::i2c_bus;
use crate::kernel::sync::Mutex;

use super::OsService;

pub const MAX_I2C_DEVS: usize = 16;

struct I2cCache {
    addrs: [u8; MAX_I2C_DEVS],
    count: usize,
    scanned: bool,
}

static CACHE: Mutex<I2cCache> = Mutex::new(I2cCache {
    addrs: [0; MAX_I2C_DEVS],
    count: 0,
    scanned: false,
});

/// Identify well-known onboard and expansion I2C chips by 7-bit address.
pub fn identify(addr: u8) -> &'static str {
    match addr {
        0x14 | 0x5D => "GT911 / GT1151 Touch",
        0x15 => "CST816S Touch",
        0x18 => "ES8311 Audio Codec",
        0x20..=0x27 => "TCA9554 / PCF8574 IO",
        0x38 => "FT5x06 Touch / AHT20",
        0x3C | 0x3D => "SSD1306 OLED",
        0x40 => "ES7210 Mic / INA219",
        0x44 | 0x45 => "SHT3x Temp/Hum",
        0x48..=0x4B => "ADS1115 / TMP102",
        0x51 => "PCF85063 RTC",
        0x58..=0x5B => "AW9523 IO Expander",
        0x68 | 0x69 => "MPU6050 / DS3231",
        0x76 | 0x77 => "BME280 / BMP280",
        _ => "I2C Device",
    }
}

/// Scan `0x08..=0x77` on the shared I2C0 bus and cache discovered addresses.
pub fn scan_and_cache() -> usize {
    if !i2c_bus::is_ready() {
        return 0;
    }
    let found = i2c_bus::scan();
    let count = found.len().min(MAX_I2C_DEVS);
    CACHE.with(|c| {
        c.addrs = [0; MAX_I2C_DEVS];
        for (i, &addr) in found.iter().take(MAX_I2C_DEVS).enumerate() {
            c.addrs[i] = addr;
        }
        c.count = count;
        c.scanned = true;
    });
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
    count
}

/// Return `(addrs, count, scanned)` from the last I2C0 bus scan.
pub fn cached() -> ([u8; MAX_I2C_DEVS], usize, bool) {
    CACHE.with(|c| (c.addrs, c.count, c.scanned))
}

pub struct I2cService;

impl OsService for I2cService {
    fn name(&self) -> &'static str {
        "i2c"
    }

    fn kind(&self) -> &'static str {
        "hardware"
    }

    fn detail(&self) -> &'static str {
        "I2C0 bus scanner & sensors"
    }

    fn is_available(&self) -> bool {
        i2c_bus::is_ready()
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "i2c_count" => {
                let (_, count, scanned) = cached();
                if scanned {
                    let _ = write!(out, "{} devs", count);
                } else {
                    let _ = out.write_str("Not scanned");
                }
                true
            }
            "i2c_summary" => {
                let (addrs, count, scanned) = cached();
                if !scanned {
                    let _ = out.write_str("Tap Scan I2C");
                } else if count == 0 {
                    let _ = out.write_str("0 devices found");
                } else {
                    let _ = write!(out, "{} devs (", count);
                    let show = count.min(3);
                    for i in 0..show {
                        if i > 0 {
                            let _ = out.write_str(", ");
                        }
                        let _ = write!(out, "0x{:02X}", addrs[i]);
                    }
                    if count > show {
                        let _ = out.write_str(", ..");
                    }
                    let _ = out.write_str(")");
                }
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        match cmd {
            "scan" => {
                if !i2c_bus::is_ready() {
                    return Some("I2C0 bus not ready");
                }
                let _ = scan_and_cache();
                Some("I2C0 scan complete")
            }
            _ => None,
        }
    }
}
