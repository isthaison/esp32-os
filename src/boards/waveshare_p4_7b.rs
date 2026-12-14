//! Waveshare ESP32-P4-WIFI6-Touch-LCD-7B
//! (7" 1024x600 MIPI-DSI EK79007 + GT911 + ES8311 + ESP32-C6).
//!
//! Pin map extracted from Waveshare's public `esp_board_manager` board
//! definition (`waveshare_boards/boards/esp32_p4_wifi6_touch_lcd_7b`):
//!
//! - panel reset GPIO33, backlight GPIO32 (PWM, active low on the module)
//! - GT911 on I2C0 SDA7/SCL8, reset GPIO23, addresses 0x5D / 0x14
//! - ES8311 on I2C0 0x18, I2S MCLK13/BCLK12/WS10/DOUT9/DIN11, PA GPIO53
//! - ESP32-C6 via SDIO (esp_hosted P4 defaults) with reset GPIO54

use super::{
    AudioProfile, Board, C6Profile, ConsoleKind, DisplayProfile, PanelKind, TouchProfile, UartPins,
};

pub const BOARD: Board = Board {
    name: "Waveshare ESP32-P4-WIFI6-Touch-LCD-7B",
    short_name: "WS-P4-7B",
    manufacturer: "Waveshare",
    chip: "ESP32-P4",
    console: ConsoleKind::Uart,
    uart: Some(UartPins { tx: 37, rx: 38 }),
    led: None,
    button: None,
    flash_mb: 16,
    psram_mb: 32,
    display: Some(DisplayProfile {
        width: 1024,
        height: 600,
        backlight: 32,
        // The module drives the backlight gate through an active-low FET.
        backlight_inverted: true,
        panel: PanelKind::Ek79007,
        reset: 33,
        pixel_clock_mhz: 52,
        hsw: 10,
        hbp: 160,
        hfp: 160,
        vsw: 1,
        vbp: 23,
        vfp: 12,
    }),
    spi_display: None,
    touch: Some(TouchProfile {
        sda: 7,
        scl: 8,
        address: 0x5D,
        reset: Some(23),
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
    expansion_pins: &[
        super::ExpansionPin { port: "Header", label: "GPIO2", gpio: 2, kind: "GPIO" },
        super::ExpansionPin { port: "Header", label: "GPIO3", gpio: 3, kind: "GPIO" },
        super::ExpansionPin { port: "Header", label: "GPIO4", gpio: 4, kind: "GPIO" },
        super::ExpansionPin { port: "Header", label: "GPIO5", gpio: 5, kind: "GPIO" },
        super::ExpansionPin { port: "Header", label: "GPIO6", gpio: 6, kind: "GPIO" },
        super::ExpansionPin { port: "Header", label: "GPIO20", gpio: 20, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Header", label: "GPIO21", gpio: 21, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Header", label: "GPIO22", gpio: 22, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Header", label: "GPIO32", gpio: 32, kind: "GPIO" },
        super::ExpansionPin { port: "Header", label: "GPIO33", gpio: 33, kind: "GPIO" },
    ],
    notes: "7\" 1024x600 MIPI-DSI EK79007; GT911 touch (I2C GPIO7/8, reset GPIO23); ES8311 audio; ESP32-C6 over SDIO",
};

pub fn bring_up_board(flush_console: fn()) {
    super::p4_common::bring_up(&BOARD, flush_console);
}
