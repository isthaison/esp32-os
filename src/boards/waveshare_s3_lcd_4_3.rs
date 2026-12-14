//! Waveshare ESP32-S3-Touch-LCD-4.3 (800x480 RGB565 + CH422G + GT911).

use super::{Board, ConsoleKind, RgbDisplayProfile, TouchProfile, UartPins};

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
    spi_display: None,
    rgb_display: Some(RgbDisplayProfile {
        width: 800,
        height: 480,
        // 14 MHz PCLK (lowest ST7262 lock freq) + full porches eliminates Octal PSRAM DMA drift on 800x480.
        pclk_mhz: 14,
        vsync: 3,
        hsync: 46,
        de: 5,
        pclk: 7,
        // B3..B7, G2..G7, R3..R7 per Waveshare ESP32-S3-Touch-LCD-4.3 schematic.
        data: [14, 38, 18, 17, 10, 39, 0, 45, 48, 47, 21, 1, 2, 42, 41, 40],
        hsw: 4,
        hbp: 88,
        hfp: 40,
        vsw: 4,
        vbp: 32,
        vfp: 13,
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
    notes: "4.3\" 800x480 16-bit RGB LCD (LCD_CAM); CH422G I2C expander + GT911 touch (GPIO8/9); 8MB Octal PSRAM",
};

pub fn bring_up_board(flush_console: fn()) {
    super::s3_common::bring_up_rgb(&BOARD, flush_console);
}
