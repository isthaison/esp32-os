//! Waveshare ESP32-S3-Touch-LCD-7 (7" 800x480 RGB565 + CH422G + GT911).
//!
//! Shares the 16-bit RGB LCD_CAM + CH422G IO expander + GT911 touch topology
//! with the 4.3" Waveshare panel, tuned for the 7" panel timings (16 MHz PCLK,
//! HSW 4 / HBP 8 / HFP 8, VSW 4 / VBP 8 / VFP 8).

use super::{Board, ConsoleKind, RgbDisplayProfile, TouchProfile, UartPins};

pub const BOARD: Board = Board {
    name: "Waveshare ESP32-S3-Touch-LCD-7",
    short_name: "WS-S3-LCD-7",
    manufacturer: "Waveshare",
    chip: "ESP32-S3",
    console: ConsoleKind::UsbSerialJtag,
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
        pclk_mhz: 16,
        vsync: 3,
        hsync: 46,
        de: 5,
        pclk: 7,
        data: [14, 38, 18, 17, 10, 39, 0, 45, 48, 47, 21, 1, 2, 42, 41, 40],
        hsw: 4,
        hbp: 8,
        hfp: 8,
        vsw: 4,
        vbp: 8,
        vfp: 8,
        backlight: None,
    }),
    touch: Some(TouchProfile {
        sda: 8,
        scl: 9,
        address: 0x5D,
        reset: None,
    }),
    expansion_pins: &[
        super::ExpansionPin { port: "Sensor", label: "GPIO6", gpio: 6, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "CAN/IO", label: "GPIO15", gpio: 15, kind: "GPIO/CAN" },
        super::ExpansionPin { port: "CAN/IO", label: "GPIO16", gpio: 16, kind: "GPIO/CAN" },
    ],
    notes: "7\" 800x480 16-bit RGB LCD (LCD_CAM); CH422G IO expander + GT911 touch (GPIO8/9); 8MB Octal PSRAM",
};

pub fn bring_up_board(flush_console: fn()) {
    super::s3_common::bring_up_rgb(&BOARD, flush_console);
}
