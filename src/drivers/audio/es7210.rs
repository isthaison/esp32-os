//! ES7210 4-channel audio ADC driver over the shared I2C0 bus.
//!
//! Used for the dual onboard microphones on boards like the
//! ESP32-S3-LCD-EV-Board (7-bit I2C address `0x41`, `0x82 >> 1`).

use esp_hal::delay::Delay;

use crate::drivers::i2c_bus;
use crate::kernel::sync::Mutex;

pub const DEFAULT_ADDR: u8 = 0x41;

static READY: Mutex<bool> = Mutex::new(false);

fn write_reg(addr: u8, reg: u8, val: u8) -> Result<(), &'static str> {
    i2c_bus::write(addr, &[reg, val]).map_err(|_| "ES7210 I2C write failed")
}

/// Returns `true` if the ES7210 ADC has been initialised.
pub fn is_ready() -> bool {
    READY.with(|r| *r)
}

/// Initialise the ES7210 in 16-bit I2S Philips slave mode at 16 kHz (MCLK = 4.096 MHz)
/// with MIC1 and MIC2 enabled.
pub fn init(addr: u8) -> Result<(), &'static str> {
    let delay = Delay::new();

    // Software reset & release.
    write_reg(addr, 0x00, 0xFF)?;
    delay.delay_millis(10);
    write_reg(addr, 0x00, 0x41)?;

    // Clock off while configuring; set state machine timers & HPF.
    write_reg(addr, 0x01, 0x3F)?;
    write_reg(addr, 0x09, 0x30)?;
    write_reg(addr, 0x0A, 0x30)?;
    write_reg(addr, 0x23, 0x2A)?;
    write_reg(addr, 0x22, 0x0A)?;
    write_reg(addr, 0x20, 0x0A)?;
    write_reg(addr, 0x21, 0x2A)?;

    // Slave mode, analog VMID (3.3V), 16-bit I2S Philips.
    write_reg(addr, 0x08, 0x00)?;
    write_reg(addr, 0x40, 0x43)?;
    write_reg(addr, 0x11, 0x60)?;

    // MCLK = 4.096 MHz, LRCK = 16 kHz (doubler=1, adc_div=1, osr=0x20, lrck_div=256).
    write_reg(addr, 0x02, 0x81)?;
    write_reg(addr, 0x03, 0x00)?;
    write_reg(addr, 0x04, 0x01)?;
    write_reg(addr, 0x05, 0x00)?;
    write_reg(addr, 0x07, 0x20)?;

    // Power up MIC1 & MIC2 (+24 dB gain); keep MIC3 & MIC4 powered down.
    write_reg(addr, 0x06, 0x00)?;
    write_reg(addr, 0x47, 0x08)?;
    write_reg(addr, 0x48, 0x08)?;
    write_reg(addr, 0x49, 0x08)?;
    write_reg(addr, 0x4A, 0x08)?;
    write_reg(addr, 0x43, 0x18)?; // MIC1 enable + gain
    write_reg(addr, 0x44, 0x18)?; // MIC2 enable + gain
    write_reg(addr, 0x4B, 0x00)?; // MIC1/2 bias on
    write_reg(addr, 0x4C, 0xFF)?; // MIC3/4 bias off

    // Enable ADC clocks and sync.
    write_reg(addr, 0x01, 0x00)?;
    write_reg(addr, 0x00, 0x71)?;
    write_reg(addr, 0x00, 0x41)?;

    READY.with(|r| *r = true);
    Ok(())
}
