//! Elecrow CrowPanel ESP32-S3 7.0" HMI (800x480 RGB565 + GT911 + Wi-Fi/BLE).
//!
//! Public Elecrow CrowPanel 7.0" v1.x/v2.x pinout:
//! - 16-bit RGB LCD_CAM: DE=41, VSYNC=40, HSYNC=39, PCLK=0, BL=2
//! - Data B3..7=[15,7,6,5,4], G2..7=[9,46,3,8,16,1], R3..7=[14,21,47,48,45]
//! - GT911 capacitive touch on I2C0 SDA=19, SCL=20 (0x5D)

use super::{Board, ConsoleKind, RgbDisplayProfile, TouchProfile, UartPins};

pub const BOARD: Board = Board {
    name: "Elecrow CrowPanel ESP32-S3 7.0\"",
    short_name: "CrowPanel-S3-7",
    manufacturer: "Elecrow",
    chip: "ESP32-S3",
    console: ConsoleKind::Uart,
    uart: Some(UartPins { tx: 43, rx: 44 }),
    led: None,
    button: Some(0),
    flash_mb: 16,
    psram_mb: 8,
    display: None,
    spi_display: None,
    rgb_display: Some(RgbDisplayProfile {
        width: 800,
        height: 480,
        pclk_mhz: 15,
        vsync: 40,
        hsync: 39,
        de: 41,
        pclk: 0,
        data: [15, 7, 6, 5, 4, 9, 46, 3, 8, 16, 1, 14, 21, 47, 48, 45],
        hsw: 4,
        hbp: 43,
        hfp: 8,
        vsw: 4,
        vbp: 12,
        vfp: 8,
        backlight: Some(2),
    }),
    touch: Some(TouchProfile {
        sda: 19,
        scl: 20,
        address: 0x5D,
        reset: None,
    }),
    expansion_pins: &[
        super::ExpansionPin { port: "GPIO_D", label: "GPIO38", gpio: 38, kind: "GPIO" },
        super::ExpansionPin { port: "UART1", label: "GPIO17", gpio: 17, kind: "UART/GPIO" },
        super::ExpansionPin { port: "UART1", label: "GPIO18", gpio: 18, kind: "UART/GPIO" },
    ],
    notes: "7\" 800x480 RGB LCD (LCD_CAM, BL GPIO2); GT911 touch (GPIO19/20); Wi-Fi + BLE",
};

pub fn bring_up_board(flush_console: fn()) {
    super::s3_common::bring_up_rgb(&BOARD, flush_console);
}
