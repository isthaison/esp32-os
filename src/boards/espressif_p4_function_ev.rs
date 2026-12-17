//! Espressif ESP32-P4-Function-EV-Board (7" 1024x600 MIPI-DSI + GT911 + ES8311 + ESP32-C6).

use super::{
    AudioProfile, Board, C6Profile, ConsoleKind, DisplayProfile, EthernetProfile, PanelKind,
    TouchProfile, UartPins,
};

pub const BOARD: Board = Board {
    name: "ESP32-P4-Function-EV-Board",
    short_name: "P4-Function-EV",
    manufacturer: "Espressif",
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
        backlight: 26,
        backlight_inverted: false,
        panel: PanelKind::Ek79007,
        reset: 27,
        pixel_clock_mhz: 48,
        hsw: 10,
        hbp: 120,
        hfp: 120,
        vsw: 1,
        vbp: 20,
        vfp: 10,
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
        super::ExpansionPin { port: "J1", label: "GPIO2", gpio: 2, kind: "GPIO" },
        super::ExpansionPin { port: "J1", label: "GPIO3", gpio: 3, kind: "GPIO" },
        super::ExpansionPin { port: "J1", label: "GPIO4", gpio: 4, kind: "GPIO" },
        super::ExpansionPin { port: "J1", label: "GPIO5", gpio: 5, kind: "GPIO" },
        super::ExpansionPin { port: "J1", label: "GPIO6", gpio: 6, kind: "GPIO" },
        super::ExpansionPin { port: "J1", label: "GPIO20", gpio: 20, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J1", label: "GPIO21", gpio: 21, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J1", label: "GPIO22", gpio: 22, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J1", label: "GPIO23", gpio: 23, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J1", label: "GPIO32", gpio: 32, kind: "GPIO" },
        super::ExpansionPin { port: "J1", label: "GPIO33", gpio: 33, kind: "GPIO" },
    ],
    notes: "USB-UART on CP2102N; 7\" MIPI-DSI panel with GT911 touch (I2C GPIO7/8); ES8311 audio; ESP32-C6 coprocessor",
};

pub fn bring_up_board(flush_console: fn()) {
    super::p4_common::bring_up(&BOARD, flush_console);
}
