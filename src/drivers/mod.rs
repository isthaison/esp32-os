//! Hardware drivers and device-abstraction traits for the kernel.
//!
//! Drivers are grouped by subsystem so adding new ESP32 chips, boards, or
//! peripherals stays modular and self-contained:
//! - [`bus`]: shared buses (I2C, SDIO host)
//! - [`audio`]: codecs and microphone arrays (ES8311, ES7210)
//! - [`display`]: panel drivers (MIPI-DSI, RGB LCD_CAM, ST7789 I80, GC9503)
//! - [`touch`]: touch controllers (GT911, CST816, FT5x06)
//! - [`camera`]: camera sensors and MIPI-CSI bring-up
//! - [`wireless`]: Wi-Fi, BLE, and ESP-Hosted coprocessor transports
//! - [`io`]: GPIO expanders, buttons, power, console, and USB remote
//!
//! Top-level re-exports preserve short paths (`drivers::wifi`, `drivers::audio`,
//! etc.) for board bring-up, shell commands, and GUI apps.

pub mod audio;
pub mod bus;
pub mod camera;
pub mod display;
pub mod io;
pub mod storage;
pub mod touch;
pub mod wireless;

// ── Subsystem re-exports ──────────────────────────────────────────────────────

pub use bus::i2c_bus;
#[cfg(feature = "chip-esp32p4")]
pub use bus::sdio_host;

#[cfg(feature = "drv-audio-es7210")]
pub use audio::es7210;
#[cfg(feature = "drv-audio-es8311")]
pub use audio::es8311 as audio_codec;

#[cfg(feature = "drv-gc9503")]
pub use display::gc9503;
#[cfg(feature = "chip-esp32p4")]
pub use display::p4_dsi as display_p4;
#[cfg(feature = "drv-s3-rgb")]
pub use display::s3_rgb as display_s3_rgb;
#[cfg(feature = "drv-st7789-i80")]
pub use display::st7789_i80 as display_st7789_i80;
#[cfg(feature = "drv-st7789-spi")]
pub use display::st7789_spi as display_st7789_spi;

#[cfg(feature = "drv-touch-cst816")]
pub use touch::cst816 as touch_cst816;
#[cfg(feature = "drv-touch-ft5x06")]
pub use touch::ft5x06 as touch_ft5x06;
#[cfg(feature = "drv-touch-goodix")]
pub use touch::gt911 as touch_gt911;

#[cfg(feature = "drv-camera-p4")]
pub use camera::csi as cam_csi;
pub use camera::sc2336 as camera_sc2336;

#[cfg(feature = "chip-esp32p4")]
pub use wireless::ble_c6 as ble;
#[cfg(feature = "drv-ble-s3")]
pub use wireless::ble_s3;
#[cfg(feature = "chip-esp32p4")]
pub use wireless::c6_link;
#[cfg(feature = "drv-eth-p4")]
pub use wireless::eth_p4;
#[cfg(feature = "drv-net-c6")]
pub use wireless::net_c6;
#[cfg(feature = "drv-wifi-s3")]
pub use wireless::net_s3;
#[cfg(feature = "chip-esp32p4")]
pub use wireless::wifi_c6 as wifi;
#[cfg(feature = "drv-wifi-s3")]
pub use wireless::wifi_s3;

#[cfg(feature = "drv-aw9523")]
pub use io::aw9523;
pub use io::button;
#[cfg(feature = "drv-ch422g")]
pub use io::ch422g;
pub use io::console;
pub use io::gpio_ports;
pub use io::led;
pub use io::power;
pub use io::rtc_pcf85063;
pub use storage::sdcard;
#[cfg(feature = "drv-tca9554")]
pub use io::tca9554;
#[cfg(any(feature = "chip-esp32s3", feature = "chip-esp32p4"))]
pub use io::usb_remote;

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
