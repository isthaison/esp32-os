//! Waveshare ESP32-P4-NANO
//! (headless ESP32-P4 + ESP32-C6 SDIO + ES8311 audio + PCF85063 RTC + SC2336 MIPI-CSI).
//!
//! Pin map:
//! - UART0 TX=37, RX=38, BOOT=35
//! - I2C0 SDA=7, SCL=8 (ES8311 0x18, PCF85063 RTC 0x51, SC2336 camera 0x30)
//! - ES8311 I2S MCLK=13, BCLK=12, WS=10, DOUT=9, DIN=11, PA=53
//! - ESP32-C6 SDIO Slot 1 (CLK=18, CMD=19, D0..D3=14..17, RST=54)

use super::{AudioProfile, Board, C6Profile, ConsoleKind, EthernetProfile, UartPins};

pub const BOARD: Board = Board {
    name: "Waveshare ESP32-P4-NANO",
    short_name: "WS-P4-NANO",
    manufacturer: "Waveshare",
    chip: "ESP32-P4",
    console: ConsoleKind::Uart,
    uart: Some(UartPins { tx: 37, rx: 38 }),
    led: None,
    button: None,
    flash_mb: 16,
    psram_mb: 32,
    display: None,
    spi_display: None,
    touch: None,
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
    ethernet: Some(EthernetProfile {
        phy_addr: Some(1),
        phy_reset: Some(51),
        mdc: 31,
        mdio: 52,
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
        super::ExpansionPin { port: "Header", label: "GPIO23", gpio: 23, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Header", label: "GPIO32", gpio: 32, kind: "GPIO" },
        super::ExpansionPin { port: "Header", label: "GPIO33", gpio: 33, kind: "GPIO" },
    ],
    notes: "ESP32-P4-NANO; I2C0 (GPIO7/8); ES8311 audio (PA GPIO53); PCF85063 RTC (0x51); ESP32-C6 SDIO; BOOT GPIO35",
};

pub fn bring_up_board(flush_console: fn()) {
    super::p4_common::bring_up(&BOARD, flush_console);
}
