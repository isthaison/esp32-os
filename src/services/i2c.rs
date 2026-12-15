//! Shared I2C0 bus scanner & device registry OS service (`i2c:*`, `{i2c_count}`, `{i2c_summary}`).

use core::fmt::Write;

use crate::drivers::i2c_bus;
use crate::kernel::app_vm;
use crate::kernel::sync::Mutex;

use super::OsService;

pub const MAX_I2C_DEVS: usize = 16;

struct I2cCache {
    addrs: [u8; MAX_I2C_DEVS],
    count: usize,
    scanned: bool,
    last_reg: Option<(u8, u8, u8)>,
}

static CACHE: Mutex<I2cCache> = Mutex::new(I2cCache {
    addrs: [0; MAX_I2C_DEVS],
    count: 0,
    scanned: false,
    last_reg: None,
});

/// Parse a 7-bit I2C address or 8-bit register/value (accepts `0x18`, `24`, or `"0x18 ES8311"`).
fn parse_u8_token(s: &str) -> Option<u8> {
    let tok = s.trim().split_whitespace().next()?;
    if let Some(hex) = tok.strip_prefix("0x").or_else(|| tok.strip_prefix("0X")) {
        u8::from_str_radix(hex, 16).ok()
    } else {
        tok.parse::<u8>().ok()
    }
}

/// Resolve an I2C address from a literal (`"0x18"`, `"24"`) or an `app_vm` state key.
fn resolve_addr(arg: &str) -> Option<u8> {
    let mut buf = [0u8; app_vm::MAX_STR_LEN];
    let raw = match app_vm::read_str(arg.trim(), &mut buf) {
        Some(n) => core::str::from_utf8(&buf[..n]).unwrap_or("").trim(),
        None => arg.trim(),
    };
    let addr = parse_u8_token(raw)?;
    if (0x08..=0x77).contains(&addr) {
        Some(addr)
    } else {
        None
    }
}

/// Read a single 8-bit register from a 7-bit I2C device and cache `(addr, reg, val)`.
pub fn read_reg(addr: u8, reg: u8) -> Result<u8, &'static str> {
    if !i2c_bus::is_ready() {
        return Err("I2C0 bus not ready");
    }
    let mut out = [0u8; 1];
    i2c_bus::write_read(addr, &[reg], &mut out).map_err(|_| "I2C read NACK/timeout")?;
    CACHE.with(|c| c.last_reg = Some((addr, reg, out[0])));
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
    Ok(out[0])
}

/// Write a single 8-bit register value to a 7-bit I2C device.
pub fn write_reg(addr: u8, reg: u8, val: u8) -> Result<(), &'static str> {
    if !i2c_bus::is_ready() {
        return Err("I2C0 bus not ready");
    }
    i2c_bus::write(addr, &[reg, val]).map_err(|_| "I2C write NACK/timeout")?;
    CACHE.with(|c| c.last_reg = Some((addr, reg, val)));
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
    Ok(())
}

/// Identify well-known onboard and expansion I2C chips by 7-bit address.
pub fn identify(addr: u8) -> &'static str {
    match addr {
        0x14 | 0x5D => "GT911 / GT1151 Touch",
        0x15 => "CST816S Touch",
        0x18 => "ES8311 Audio Codec",
        0x20..=0x23 | 0x25..=0x27 => "TCA9554 / PCF8574 IO",
        0x24 => "CH422G / IO Expander",
        0x30 => "SC2336 CSI Camera",
        0x36 => "OV5647 / OV2640 Camera",
        0x38 => "FT5x06 Touch / AHT20",
        0x3C | 0x3D => "SSD1306 OLED",
        0x40 => "ES7210 Mic / INA219",
        0x44 | 0x45 => "SHT3x Temp/Hum",
        0x48..=0x4B => "ADS1115 / TMP102",
        0x50 | 0x52..=0x57 => "AT24Cxx EEPROM",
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
            "i2c_last" => {
                match CACHE.with(|c| c.last_reg) {
                    Some((addr, reg, val)) => {
                        let _ = write!(out, "0x{:02X}[0x{:02X}] = 0x{:02X} ({})", addr, reg, val, val);
                    }
                    None => {
                        let _ = out.write_str("Select device & Read Reg");
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if let Some(rest) = cmd.strip_prefix("read:") {
            let mut parts = rest.split(':');
            let addr_arg = parts.next().unwrap_or("");
            let reg_arg = parts.next().unwrap_or("0");
            let Some(addr) = resolve_addr(addr_arg) else {
                return Some("Select an I2C device");
            };
            let reg = parse_u8_token(reg_arg).unwrap_or(0);
            return match read_reg(addr, reg) {
                Ok(_) => Some("I2C reg read OK"),
                Err(e) => Some(e),
            };
        }
        if let Some(rest) = cmd.strip_prefix("write:") {
            let mut parts = rest.split(':');
            let addr_arg = parts.next().unwrap_or("");
            let reg_arg = parts.next().unwrap_or("0");
            let val_arg = parts.next().unwrap_or("0");
            let Some(addr) = resolve_addr(addr_arg) else {
                return Some("Select an I2C device");
            };
            let reg = parse_u8_token(reg_arg).unwrap_or(0);
            let val = parse_u8_token(val_arg).unwrap_or(0);
            return match write_reg(addr, reg, val) {
                Ok(()) => Some("I2C reg written"),
                Err(e) => Some(e),
            };
        }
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
