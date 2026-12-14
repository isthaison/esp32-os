//! AW9523B 16-bit I2C GPIO expander & LED driver (`0x58`..`0x5B`).
//!
//! Used on M5Stack CoreS3 and ESP32-P4-EYE boards for LCD/touch/camera reset
//! and power-rail enables.

use crate::drivers::i2c_bus;
use crate::kernel::sync::Mutex;

pub const DEFAULT_ADDR: u8 = 0x58;

const REG_INPUT_P0: u8 = 0x00;
const REG_INPUT_P1: u8 = 0x01;
const REG_OUTPUT_P0: u8 = 0x02;
const REG_OUTPUT_P1: u8 = 0x03;
const REG_DIR_P0: u8 = 0x04;
const REG_DIR_P1: u8 = 0x05;
const REG_CHIP_ID: u8 = 0x10;
const EXPECTED_CHIP_ID: u8 = 0x23;

struct AwState {
    addr: u8,
    out_p0: u8,
    out_p1: u8,
    dir_p0: u8,
    dir_p1: u8,
}

static STATE: Mutex<Option<AwState>> = Mutex::new(None);

/// Probe AW9523B at `addr` (chip ID `0x23`) and initialise port cache.
pub fn init(addr: u8) -> Result<(), &'static str> {
    let mut id = [0u8; 1];
    i2c_bus::write_read(addr, &[REG_CHIP_ID], &mut id)
        .map_err(|_| "AW9523B did not respond on I2C0")?;
    if id[0] != EXPECTED_CHIP_ID {
        return Err("unexpected AW9523B chip ID");
    }
    STATE.with(|slot| {
        *slot = Some(AwState {
            addr,
            out_p0: 0x00,
            out_p1: 0x00,
            dir_p0: 0xFF,
            dir_p1: 0xFF,
        });
    });
    Ok(())
}

/// Configure direction (`output = true`) and initial level for pin `0..=15`.
pub fn set_pin(pin: u8, output: bool, high: bool) -> Result<(), &'static str> {
    if pin >= 16 {
        return Err("AW9523B pin out of range (0..15)");
    }
    STATE.with(|slot| {
        let s = slot.as_mut().ok_or("AW9523B not initialised")?;
        let (port1, bit) = (pin >= 8, pin & 7);
        let mask = 1u8 << bit;
        if !port1 {
            if output {
                s.dir_p0 &= !mask;
            } else {
                s.dir_p0 |= mask;
            }
            if high {
                s.out_p0 |= mask;
            } else {
                s.out_p0 &= !mask;
            }
            i2c_bus::write(s.addr, &[REG_OUTPUT_P0, s.out_p0]).map_err(|_| "AW9523B write err")?;
            i2c_bus::write(s.addr, &[REG_DIR_P0, s.dir_p0]).map_err(|_| "AW9523B dir err")?;
        } else {
            if output {
                s.dir_p1 &= !mask;
            } else {
                s.dir_p1 |= mask;
            }
            if high {
                s.out_p1 |= mask;
            } else {
                s.out_p1 &= !mask;
            }
            i2c_bus::write(s.addr, &[REG_OUTPUT_P1, s.out_p1]).map_err(|_| "AW9523B write err")?;
            i2c_bus::write(s.addr, &[REG_DIR_P1, s.dir_p1]).map_err(|_| "AW9523B dir err")?;
        }
        Ok(())
    })
}

/// Read both 8-bit input ports `(P0, P1)`.
pub fn read_ports() -> Result<(u8, u8), &'static str> {
    let addr = STATE
        .with(|slot| slot.as_ref().map(|s| s.addr))
        .ok_or("AW9523B not initialised")?;
    let mut p0 = [0u8; 1];
    let mut p1 = [0u8; 1];
    i2c_bus::write_read(addr, &[REG_INPUT_P0], &mut p0).map_err(|_| "AW9523B read err")?;
    i2c_bus::write_read(addr, &[REG_INPUT_P1], &mut p1).map_err(|_| "AW9523B read err")?;
    Ok((p0[0], p1[0]))
}
