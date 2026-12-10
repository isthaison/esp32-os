//! Board profiles and per-board hardware bring-up.
//!
//! Each supported board lives in its own module under `src/boards/`:
//! - `espressif_s3_devkitc_1`
//! - `waveshare_s3_lcd_4_3`
//! - `espressif_s3_lcd_ev_v1_5`
//! - `espressif_p4_function_ev`
//!
//! Adding a new board from any manufacturer only requires:
//! 1. Adding a feature in `Cargo.toml` that enables its chip + `drv-*` capabilities.
//! 2. Creating a new file in `src/boards/` with `pub const BOARD: Board` and `bring_up`.

#[cfg(feature = "board-s3-devkitc-1")]
mod espressif_s3_devkitc_1;
#[cfg(feature = "board-s3-devkitc-1")]
pub use espressif_s3_devkitc_1::{BOARD, bring_up_board};

#[cfg(feature = "board-waveshare-s3-lcd-4-3")]
mod waveshare_s3_lcd_4_3;
#[cfg(feature = "board-waveshare-s3-lcd-4-3")]
pub use waveshare_s3_lcd_4_3::{BOARD, bring_up_board};

#[cfg(feature = "board-s3-lcd-ev-v1-5")]
mod espressif_s3_lcd_ev_v1_5;
#[cfg(feature = "board-s3-lcd-ev-v1-5")]
pub use espressif_s3_lcd_ev_v1_5::{BOARD, bring_up_board};

#[cfg(feature = "board-lilygo-t-display-s3-touch")]
mod lilygo_t_display_s3_touch;
#[cfg(feature = "board-lilygo-t-display-s3-touch")]
pub use lilygo_t_display_s3_touch::{BOARD, bring_up_board};

#[cfg(feature = "board-p4-function-ev")]
mod espressif_p4_function_ev;
#[cfg(feature = "board-p4-function-ev")]
pub use espressif_p4_function_ev::{BOARD, bring_up_board};

/// Which serial peripheral carries the console.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ConsoleKind {
    /// Classic UART0 with external TX/RX pins.
    Uart,
    /// The USB-Serial-JTAG peripheral built into the chip (native USB).
    UsbSerialJtag,
}

impl ConsoleKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            ConsoleKind::Uart => "UART0",
            ConsoleKind::UsbSerialJtag => "USB-Serial-JTAG",
        }
    }
}

/// UART0 pin assignment.
#[derive(Clone, Copy)]
pub struct UartPins {
    pub tx: u8,
    pub rx: u8,
}

/// MIPI-DSI display wired to the board, if any.
#[derive(Clone, Copy)]
pub struct DisplayProfile {
    /// Active width in pixels.
    pub width: u16,
    /// Active height in pixels.
    pub height: u16,
    /// Backlight-enable GPIO (driven high to light the panel).
    pub backlight: u8,
    /// Panel reset GPIO (active-low).
    pub reset: u8,
}

/// 16-bit RGB565 parallel LCD wired to `LCD_CAM` (ESP32-S3).
#[cfg(feature = "chip-esp32s3")]
#[derive(Clone, Copy)]
pub struct RgbDisplayProfile {
    pub width: u16,
    pub height: u16,
    pub pclk_mhz: u32,
    pub vsync: u8,
    pub hsync: u8,
    pub de: u8,
    pub pclk: u8,
    /// B3..B7 (0..5), G2..G7 (5..11), R3..R7 (11..16).
    pub data: [u8; 16],
    pub hsw: u16,
    pub hbp: u16,
    pub hfp: u16,
    pub vsw: u16,
    pub vbp: u16,
    pub vfp: u16,
}

/// Capacitive touch controller connected over I2C.
#[derive(Clone, Copy)]
pub struct TouchProfile {
    /// I2C SDA GPIO.
    pub sda: u8,
    /// I2C SCL GPIO.
    pub scl: u8,
    /// 7-bit I2C address.
    pub address: u8,
}

/// Onboard ES8311 I2S audio codec + speaker PA.
#[cfg(feature = "drv-audio-es8311")]
#[derive(Clone, Copy)]
pub struct AudioProfile {
    /// 7-bit I2C address of the ES8311 codec (0x18).
    pub codec_addr: u8,
    pub mclk: u8,
    pub bclk: u8,
    pub ws: u8,
    pub dout: u8,
    pub din: u8,
    /// Optional speaker power-amplifier enable GPIO (active-high).
    pub pa_ctrl: Option<u8>,
}

/// Onboard ESP32-C6 wireless coprocessor connected via SDHOST Slot 1 (SDIO).
#[cfg(feature = "chip-esp32p4")]
#[derive(Clone, Copy)]
pub struct C6Profile {
    pub clk: u8,
    pub cmd: u8,
    pub d0: u8,
    pub d1: u8,
    pub d2: u8,
    pub d3: u8,
    /// Active-low reset / EN pin to the ESP32-C6.
    pub reset: u8,
}

/// User-controllable LED.
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum LedKind {
    /// Addressable RGB LED (WS2812-style), driven through RMT.
    Rgb(u8),
    /// Plain on/off LED on a GPIO.
    Mono(u8),
}

/// Static description of a supported board.
pub struct Board {
    /// Human-readable board name.
    pub name: &'static str,
    /// Short board name, for tight UI layouts.
    pub short_name: &'static str,
    /// Board vendor.
    pub manufacturer: &'static str,
    /// SoC family, e.g. `ESP32-S3`.
    pub chip: &'static str,
    /// Console transport used by the kernel shell.
    pub console: ConsoleKind,
    /// UART0 pins, if the board exposes them.
    pub uart: Option<UartPins>,
    /// User LED, if any.
    pub led: Option<LedKind>,
    /// BOOT / user button GPIO, if any.
    pub button: Option<u8>,
    /// Nominal flash size in MiB.
    pub flash_mb: u16,
    /// Nominal PSRAM size in MiB (0 if the board has none).
    pub psram_mb: u16,
    /// MIPI-DSI panel, if the board has one.
    pub display: Option<DisplayProfile>,
    #[cfg(feature = "chip-esp32s3")]
    /// Parallel 16-bit RGB565 panel (`LCD_CAM`), if the board has one.
    pub rgb_display: Option<RgbDisplayProfile>,
    /// Touch controller, if the board has one.
    pub touch: Option<TouchProfile>,
    #[cfg(feature = "drv-audio-es8311")]
    /// Onboard I2S audio codec (speaker + mic), if the board has one.
    pub audio: Option<AudioProfile>,
    #[cfg(feature = "chip-esp32p4")]
    /// Onboard ESP32-C6 SDIO coprocessor, if the board has one.
    pub c6: Option<C6Profile>,
    /// Free-form notes shown by the `board` shell command.
    pub notes: &'static str,
}
