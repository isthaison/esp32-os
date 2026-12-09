//! Drivers for the kernel.

pub mod console;

#[cfg(feature = "chip-esp32p4")]
pub mod display;

#[cfg(feature = "chip-esp32p4")]
pub mod touch;
