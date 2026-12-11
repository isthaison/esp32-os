//! Shared peripheral buses (I2C, SDIO host, ...).

pub mod i2c_bus;

#[cfg(feature = "chip-esp32p4")]
pub mod sdio_host;
