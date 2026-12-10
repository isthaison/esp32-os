//! Hardware drivers and device-abstraction traits for the kernel.
//!
//! Boards enable `drv-*` capability features in `Cargo.toml` rather than
//! gating drivers on specific board names, so new boards and vendors can reuse
//! existing drivers via [`DisplayDevice`] and [`TouchDevice`].

pub mod button;
pub mod camera;
pub mod console;
pub mod i2c_bus;
pub mod power;

#[cfg(feature = "drv-touch-goodix")]
pub mod touch;

#[cfg(feature = "drv-touch-ft5x06")]
pub mod touch_ft5x06;

#[cfg(feature = "drv-touch-cst816")]
pub mod touch_cst816;

#[cfg(feature = "drv-ch422g")]
pub mod ch422g;

#[cfg(feature = "drv-tca9554")]
pub mod tca9554;

#[cfg(feature = "drv-gc9503")]
pub mod gc9503;

#[cfg(feature = "drv-s3-rgb")]
pub mod display_s3_rgb;

#[cfg(feature = "drv-st7789-i80")]
pub mod display_st7789_i80;

#[cfg(feature = "drv-audio-es8311")]
pub mod audio;

#[cfg(feature = "drv-audio-es7210")]
pub mod es7210;

#[cfg(feature = "drv-wifi-s3")]
pub mod wifi_s3;

#[cfg(feature = "drv-wifi-s3")]
pub mod net_s3;

#[cfg(feature = "drv-ble-s3")]
pub mod ble_s3;

#[cfg(any(feature = "chip-esp32s3", feature = "chip-esp32p4"))]
pub mod usb_remote;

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

/// A 2D touch event in panel pixel coordinates.
#[derive(Clone, Copy)]
pub struct TouchPoint {
    pub x: u16,
    pub y: u16,
}

/// Common interface for RGB565 framebuffer displays (MIPI-DSI, RGB `LCD_CAM`, SPI, ...).
pub trait DisplayDevice: Send {
    /// Active panel width in pixels.
    fn width(&self) -> usize;
    /// Active panel height in pixels.
    fn height(&self) -> usize;
    /// Wait for the next safe frame boundary (if double-buffered).
    fn wait_vsync(&mut self);
    /// Mutable RGB565 pixel buffer for the next frame.
    fn framebuffer(&mut self) -> &mut [u16];
    /// Commit the drawn frame to the panel.
    fn present(&mut self);
    /// Switch the panel backlight on after the first frame is ready.
    fn backlight_on(&mut self);
    /// Adjust display brightness (`10..=100`%).
    fn set_brightness(&mut self, _pct: u8) {}
}

/// Common interface for capacitive/resistive touch controllers.
pub trait TouchDevice: Send {
    /// Poll for a new press event. Held fingers should not repeat.
    fn poll(&mut self) -> Result<Option<TouchPoint>, &'static str>;
}
