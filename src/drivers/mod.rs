//! Drivers for the kernel.

pub mod console;
pub mod i2c_bus;
pub mod touch;

#[cfg(feature = "board-waveshare-s3-lcd-4-3")]
pub mod ch422g;

#[cfg(feature = "board-waveshare-s3-lcd-4-3")]
pub mod display_s3_rgb;

#[cfg(feature = "chip-esp32p4")]
pub mod audio;

#[cfg(feature = "chip-esp32p4")]
pub mod ble;

#[cfg(feature = "chip-esp32p4")]
pub mod c6_link;

#[cfg(feature = "chip-esp32p4")]
pub mod display;

#[cfg(feature = "chip-esp32p4")]
pub mod sdio_host;

#[cfg(feature = "chip-esp32p4")]
pub mod wifi;
