//! Guition JC1060P470C_I_W (ESP32-P4 + ESP32-C6, 7" 1024x600 IPS).
//!
//! Public pin map from Guition's demo repository
//! (`JC1060P470C_I_W-GUITION-ESP32-P4_ESP32-C6`):
//!
//! - JD9165BA MIPI-DSI panel, reset GPIO27, backlight GPIO23 (active high)
//! - DPI timing: 56 MHz, 40/160/160 horizontal, 10/23/12 vertical
//! - GT911 touch on I2C0 SDA7/SCL8 (no dedicated reset line)
//! - ES8311 on the shared I2C0 bus, I2S MCLK13/BCLK12/WS10/DOUT9/DIN11,
//!   speaker PA on GPIO20
//! - ESP32-C6 over SDIO using the Espressif P4 reference wiring
//! - BOOT button GPIO35, status LED GPIO26

use super::{
    AudioProfile, Board, C6Profile, ConsoleKind, DisplayProfile, LedKind, PanelKind, TouchProfile,
    UartPins,
};

pub const BOARD: Board = Board {
    name: "Guition JC1060P470C_I_W",
    short_name: "JC1060P470",
    manufacturer: "Guition",
    chip: "ESP32-P4",
    console: ConsoleKind::Uart,
    uart: Some(UartPins { tx: 37, rx: 38 }),
    led: Some(LedKind::Mono(26)),
    button: Some(35),
    flash_mb: 16,
    psram_mb: 32,
    display: Some(DisplayProfile {
        width: 1024,
        height: 600,
        backlight: 23,
        panel: PanelKind::Jd9165,
        backlight_inverted: false,
        reset: 27,
        pixel_clock_mhz: 56,
        hsw: 40,
        hbp: 160,
        hfp: 160,
        vsw: 10,
        vbp: 23,
        vfp: 12,
    }),
    spi_display: None,
    touch: Some(TouchProfile {
        sda: 7,
        scl: 8,
        address: 0x5D,
        reset: None,
    }),
    audio: Some(AudioProfile {
        codec_addr: 0x18,
        mclk: 13,
        bclk: 12,
        ws: 10,
        dout: 9,
        din: 11,
        pa_ctrl: Some(20),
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
        super::ExpansionPin { port: "J1", label: "GPIO2", gpio: 2, kind: "GPIO" },
        super::ExpansionPin { port: "J1", label: "GPIO3", gpio: 3, kind: "GPIO" },
        super::ExpansionPin { port: "J1", label: "GPIO4", gpio: 4, kind: "GPIO" },
        super::ExpansionPin { port: "J1", label: "GPIO5", gpio: 5, kind: "GPIO" },
        super::ExpansionPin { port: "J1", label: "GPIO6", gpio: 6, kind: "GPIO" },
        super::ExpansionPin { port: "J1", label: "GPIO21", gpio: 21, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J1", label: "GPIO22", gpio: 22, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J1", label: "GPIO23", gpio: 23, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J1", label: "GPIO32", gpio: 32, kind: "GPIO" },
        super::ExpansionPin { port: "J1", label: "GPIO33", gpio: 33, kind: "GPIO" },
    ],
    notes: "7\" 1024x600 JD9165BA MIPI-DSI; GT911 touch (I2C GPIO7/8); ES8311 audio (PA GPIO20); ESP32-C6 over SDIO; BOOT GPIO35",
};

pub fn bring_up_board(flush_console: fn()) {
    super::p4_common::bring_up(&BOARD, flush_console);
}
