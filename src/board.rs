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

/// 16-bit RGB565 parallel LCD wired to `LCD_CAM` (e.g. Waveshare ESP32-S3-Touch-LCD-4.3).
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
#[cfg(feature = "chip-esp32p4")]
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
    #[cfg(feature = "chip-esp32p4")]
    /// Onboard I2S audio codec (speaker + mic), if the board has one.
    pub audio: Option<AudioProfile>,
    #[cfg(feature = "chip-esp32p4")]
    /// Onboard ESP32-C6 SDIO coprocessor, if the board has one.
    pub c6: Option<C6Profile>,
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
    rgb_display: None,
    touch: None,
    notes: "N16R8 module; BOOT button on GPIO0, RGB LED on GPIO48",
};

#[cfg(feature = "board-waveshare-s3-lcd-4-3")]
pub const BOARD: Board = Board {
    name: "Waveshare ESP32-S3-Touch-LCD-4.3",
    short_name: "WS-S3-LCD-4.3",
    manufacturer: "Waveshare",
    chip: "ESP32-S3",
    console: ConsoleKind::UsbSerialJtag,
    uart: Some(UartPins { tx: 43, rx: 44 }),
    led: None,
    button: None,
    flash_mb: 16,
    psram_mb: 8,
    display: None,
    rgb_display: Some(RgbDisplayProfile {
        width: 800,
        height: 480,
        pclk_mhz: 16,
        vsync: 3,
        hsync: 46,
        de: 5,
        pclk: 7,
        // B3..B7, G2..G7, R3..R7 per Waveshare ESP32-S3-Touch-LCD-4.3 schematic.
        data: [14, 38, 18, 17, 10, 39, 0, 45, 48, 47, 21, 1, 2, 42, 41, 40],
        hsw: 4,
        hbp: 8,
        hfp: 8,
        vsw: 4,
        vbp: 8,
        vfp: 8,
    }),
    touch: Some(TouchProfile {
        sda: 8,
        scl: 9,
        address: 0x5D,
    }),
    notes: "4.3\" 800x480 16-bit RGB LCD (LCD_CAM); CH422G I2C expander + GT911 touch (GPIO8/9); 8MB Octal PSRAM",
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
    audio: Some(AudioProfile {
        codec_addr: 0x18,
        mclk: 13,
        bclk: 12,
        ws: 10,
        dout: 9,
        din: 11,
        pa_ctrl: Some(53),
    }),
    c6: Some(C6Profile {
        clk: 18,
        cmd: 19,
        d0: 14,
        d1: 15,
        d2: 16,
        d3: 17,
        reset: 54,
    }),
    notes: "USB-UART on CP2102N; 7\" MIPI-DSI panel with GT911 touch (I2C GPIO7/8); ES8311 audio; ESP32-C6 coprocessor",
};
