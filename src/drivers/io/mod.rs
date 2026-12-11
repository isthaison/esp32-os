//! Board I/O, expanders, power, console, and USB remote transport.

pub mod button;
pub mod console;
pub mod power;

#[cfg(feature = "drv-ch422g")]
pub mod ch422g;

#[cfg(feature = "drv-tca9554")]
pub mod tca9554;

#[cfg(any(feature = "chip-esp32s3", feature = "chip-esp32p4"))]
pub mod usb_remote;
