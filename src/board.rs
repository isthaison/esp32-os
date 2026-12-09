//! Board profiles.
//!
//! The kernel itself is board-agnostic; everything that differs between boards
//! lives here: which console to use, which pins carry UART0, and what the
//! board's LED/button/flash/PSRAM configuration looks like.
//!
//! Boards are selected at build time with Cargo features:
//!
//! ```text
//! cargo build-s3   # --features board-s3-devkitc-1
//! cargo build-p4   # --features board-p4-function-ev
//! ```
//!
//! Each board feature also enables the matching chip feature, so enabling two
//! boards (or two chips) is rejected with a compile error in `main.rs`.

/// Which serial peripheral carries the console.
#[derive(Clone, Copy, PartialEq, Eq)]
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

/// Capacitive touch controller connected over I2C.
#[cfg(feature = "chip-esp32p4")]
#[derive(Clone, Copy)]
pub struct TouchProfile {
    /// I2C SDA GPIO.
    pub sda: u8,
    /// I2C SCL GPIO.
    pub scl: u8,
    /// 7-bit I2C address.
    pub address: u8,
}

/// User-controllable LED.
#[derive(Clone, Copy)]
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
    #[cfg(feature = "chip-esp32p4")]
    /// Touch controller, if the board has one.
    pub touch: Option<TouchProfile>,
    /// Free-form notes shown by the `board` shell command.
    pub notes: &'static str,
}

#[cfg(feature = "board-s3-devkitc-1")]
pub const BOARD: Board = Board {
    name: "ESP32-S3-DevKitC-1",
    short_name: "S3-DevKitC-1",
    manufacturer: "Espressif",
    chip: "ESP32-S3",
    console: ConsoleKind::Uart,
    uart: Some(UartPins { tx: 43, rx: 44 }),
    led: Some(LedKind::Rgb(48)),
    button: Some(0),
    flash_mb: 16,
    psram_mb: 8,
    display: None,
    notes: "N16R8 module; BOOT button on GPIO0, RGB LED on GPIO48",
};

#[cfg(feature = "board-p4-function-ev")]
pub const BOARD: Board = Board {
    name: "ESP32-P4-Function-EV-Board",
    short_name: "P4-Function-EV",
    manufacturer: "Espressif",
    chip: "ESP32-P4",
    // The board exposes two USB-C ports: "USB-UART" (CP2102N bridge wired to
    // UART0) and "USB-JTAG" (the chip's native USB-Serial-JTAG). The kernel
    // console defaults to UART0 so it works with the CP2102N port, which is
    // also the port used for flashing.
    console: ConsoleKind::Uart,
    uart: Some(UartPins { tx: 37, rx: 38 }),
    led: None,
    button: None,
    flash_mb: 16,
    psram_mb: 32,
    display: Some(DisplayProfile {
        width: 1024,
        height: 600,
        backlight: 26,
        reset: 27,
    }),
    touch: Some(TouchProfile {
        sda: 7,
        scl: 8,
        address: 0x5D,
    }),
    notes: "USB-UART on CP2102N; 7\" MIPI-DSI panel with GT911 touch (I2C GPIO7/8); ESP32-C6 radio coprocessor",
};
