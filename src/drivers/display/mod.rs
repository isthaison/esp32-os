//! Display panel controllers (MIPI-DSI, RGB LCD_CAM, I80, SPI/init bridges).

#[cfg(feature = "chip-esp32p4")]
pub mod p4_dsi;

#[cfg(feature = "drv-s3-rgb")]
pub mod s3_rgb;

#[cfg(feature = "drv-st7789-i80")]
pub mod st7789_i80;

#[cfg(feature = "drv-st7789-spi")]
pub mod st7789_spi;

#[cfg(feature = "drv-gc9503")]
pub mod gc9503;

#[cfg(feature = "chip-esp32p4")]
pub use p4_dsi::*;
