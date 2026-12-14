//! Board I/O, expanders, power, console, and USB remote transport.

pub mod button;
pub mod console;
pub mod gpio_ports;
pub mod led;
pub mod power;
pub mod rtc_pcf85063;

#[cfg(feature = "drv-aw9523")]
pub mod aw9523;

#[cfg(feature = "drv-ch422g")]
pub mod ch422g;

#[cfg(feature = "drv-tca9554")]
pub mod tca9554;

#[cfg(any(feature = "chip-esp32s3", feature = "chip-esp32p4"))]
pub mod usb_remote;
