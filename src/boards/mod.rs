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

#[cfg(feature = "chip-esp32p4")]
pub mod p4_common;

#[cfg(all(feature = "chip-esp32s3", feature = "drv-s3-rgb"))]
pub mod s3_common;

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

#[cfg(feature = "board-waveshare-p4-7b")]
mod waveshare_p4_7b;
#[cfg(feature = "board-waveshare-p4-7b")]
pub use waveshare_p4_7b::{BOARD, bring_up_board};

#[cfg(feature = "board-guition-jc1060p470")]
mod guition_jc1060p470;
#[cfg(feature = "board-guition-jc1060p470")]
pub use guition_jc1060p470::{BOARD, bring_up_board};

#[cfg(feature = "board-sunton-s3-8048s043")]
mod sunton_s3_8048s043;
#[cfg(feature = "board-sunton-s3-8048s043")]
pub use sunton_s3_8048s043::{BOARD, bring_up_board};

#[cfg(feature = "board-waveshare-p4-nano")]
mod waveshare_p4_nano;
#[cfg(feature = "board-waveshare-p4-nano")]
pub use waveshare_p4_nano::{BOARD, bring_up_board};

#[cfg(feature = "board-waveshare-s3-lcd-7")]
mod waveshare_s3_lcd_7;
#[cfg(feature = "board-waveshare-s3-lcd-7")]
pub use waveshare_s3_lcd_7::{BOARD, bring_up_board};

#[cfg(feature = "board-crowpanel-s3-7")]
mod crowpanel_s3_7;
#[cfg(feature = "board-crowpanel-s3-7")]
pub use crowpanel_s3_7::{BOARD, bring_up_board};

#[cfg(feature = "board-esp32-s3-box-3")]
mod esp32_s3_box_3;
#[cfg(feature = "board-esp32-s3-box-3")]
pub use esp32_s3_box_3::{BOARD, bring_up_board};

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

/// Panel controller used by a MIPI-DSI board profile.
///
/// Both supported panels are 1024x600 RGB565, but they need different vendor
/// register sequences before the DSI video stream starts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    /// EK79007 (Espressif ESP32-P4-Function-EV, Waveshare P4 7B).
    Ek79007,
    /// JD9165BA (Guition JC1060P470C, 7" 1024x600 IPS).
    Jd9165,
}

/// MIPI-DSI display wired to the board, if any.
#[derive(Clone, Copy)]
pub struct DisplayProfile {
    /// Active width in pixels.
    pub width: u16,
    /// Active height in pixels.
    pub height: u16,
    /// Backlight PWM GPIO.
    pub backlight: u8,
    /// Panel controller and its vendor init sequence.
    pub panel: PanelKind,
    /// Set when the backlight driver is active-low (duty is inverted).
    pub backlight_inverted: bool,
    /// Panel reset GPIO (active-low).
    pub reset: u8,
    /// DPI pixel clock in MHz.
    pub pixel_clock_mhz: u16,
    /// Horizontal sync pulse width, in pixels.
    pub hsw: u16,
    /// Horizontal back porch, in pixels.
    pub hbp: u16,
    /// Horizontal front porch, in pixels.
    pub hfp: u16,
    /// Vertical sync pulse width, in lines.
    pub vsw: u16,
    /// Vertical back porch, in lines.
    pub vbp: u16,
    /// Vertical front porch, in lines.
    pub vfp: u16,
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
    /// Optional plain GPIO backlight-enable pin (driven high after the first
    /// frame). Boards that gate the backlight through an I/O expander leave
    /// this as `None` and handle it during expander init.
    pub backlight: Option<u8>,
}

/// Controller used by a SPI LCD panel profile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpiPanelKind {
    /// Sitronix ST7789 (2.4" 320x240 modules).
    St7789,
    /// Ilitek ILI9342C (ESP32-S3-BOX-3 default 2.4" 320x240 panel).
    Ili9342,
}

/// SPI-attached RGB565 LCD panel (ST7789 / ILI9342C).
///
/// The panel data path is a plain 4-wire SPI link (SCLK/MOSI/CS/DC); the
/// backlight is driven with LEDC PWM on `backlight`.
#[derive(Clone, Copy)]
pub struct SpiDisplayProfile {
    /// Active width in pixels (landscape orientation).
    pub width: u16,
    /// Active height in pixels (landscape orientation).
    pub height: u16,
    /// Controller family and its init sequence.
    pub panel: SpiPanelKind,
    /// SPI clock GPIO.
    pub sclk: u8,
    /// SPI MOSI GPIO.
    pub mosi: u8,
    /// Chip-select GPIO (driven manually, active low).
    pub cs: u8,
    /// Data/command select GPIO (low = command).
    pub dc: u8,
    /// Panel reset GPIO (active low).
    pub reset: u8,
    /// Set when the panel reset line is active-high (ESP32-S3-BOX-3).
    pub reset_active_high: bool,
    /// Backlight PWM GPIO (active high).
    pub backlight: u8,
    /// SPI bus clock in MHz.
    pub spi_mhz: u32,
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
    /// Optional active-low reset GPIO. When present the driver pulses it
    /// before probing so panels whose reset is wired to the SoC come up.
    pub reset: Option<u8>,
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

/// Onboard 10/100 Mbps RMII Ethernet PHY (e.g. IP101GRI on ESP32-P4).
#[cfg(feature = "chip-esp32p4")]
#[derive(Clone, Copy)]
pub struct EthernetProfile {
    /// Optional fixed MDIO PHY address (`None` = auto-discover `0..=31`).
    pub phy_addr: Option<u8>,
    /// Optional active-low PHY hardware reset GPIO (e.g. GPIO51 on P4-Function-EV).
    pub phy_reset: Option<u8>,
    /// MDIO clock GPIO (e.g. GPIO31).
    pub mdc: u8,
    /// MDIO data GPIO (e.g. GPIO52).
    pub mdio: u8,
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

/// An exposed user/expansion GPIO pin on a board header or port.
#[derive(Clone, Copy)]
pub struct ExpansionPin {
    /// Physical connector/header name (e.g. `"J1"`, `"Grove"`, `"Pmod"`, `"Header"`).
    pub port: &'static str,
    /// Silkscreen or logical pin label (e.g. `"GPIO2"`, `"D0"`, `"IO4"`).
    pub label: &'static str,
    /// SoC GPIO number.
    pub gpio: u8,
    /// Function/capability hint (e.g. `"GPIO"`, `"GPIO/ADC"`, `"I2C/GPIO"`).
    pub kind: &'static str,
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
    /// SPI RGB565 panel (ST7789 / ILI9342C), if the board has one.
    pub spi_display: Option<SpiDisplayProfile>,
    /// Touch controller, if the board has one.
    pub touch: Option<TouchProfile>,
    #[cfg(feature = "drv-audio-es8311")]
    /// Onboard I2S audio codec (speaker + mic), if the board has one.
    pub audio: Option<AudioProfile>,
    #[cfg(feature = "chip-esp32p4")]
    /// Onboard ESP32-C6 SDIO coprocessor, if the board has one.
    pub c6: Option<C6Profile>,
    #[cfg(feature = "chip-esp32p4")]
    /// Onboard RMII Ethernet PHY (IP101GRI), if the board has an RJ45 port.
    pub ethernet: Option<EthernetProfile>,
    /// Safe user-accessible expansion header / port GPIO pins for `GpioService`.
    pub expansion_pins: &'static [ExpansionPin],
    /// Free-form notes shown by the `board` shell command.
    pub notes: &'static str,
}

/// Load persisted NVS configuration, register the `"storage"` kernel service,
/// and apply saved theme/accent/language settings when a display is present.
pub fn init_nvs_storage() -> crate::kernel::config::OsConfig {
    let cfg = crate::kernel::config::load();
    crate::kernel::service::register(
        "storage",
        "block",
        crate::kernel::service::ServiceState::Running,
        "NVS Flash 0xE000",
    );
    #[cfg(feature = "has-display")]
    crate::gui::apply_saved_appearance(&cfg);
    cfg
}

/// Record the outcome of a board driver bring-up in the kernel service registry.
#[allow(dead_code)]
pub fn report_service<T>(
    name: &'static str,
    kind: &'static str,
    ok_detail: &'static str,
    res: &Result<T, &'static str>,
) {
    match res {
        Ok(_) => crate::kernel::service::register(
            name,
            kind,
            crate::kernel::service::ServiceState::Running,
            ok_detail,
        ),
        Err(reason) => crate::kernel::service::register(
            name,
            kind,
            crate::kernel::service::ServiceState::Failed,
            reason,
        ),
    }
}
