//! Espressif ESP32-S3-DevKitC-1 (N16R8).

use super::{Board, ConsoleKind, LedKind, UartPins};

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
    spi_display: None,
    rgb_display: None,
    touch: None,
    expansion_pins: &[
        super::ExpansionPin { port: "J1", label: "GPIO4", gpio: 4, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J1", label: "GPIO5", gpio: 5, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J1", label: "GPIO6", gpio: 6, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J1", label: "GPIO7", gpio: 7, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J3", label: "GPIO15", gpio: 15, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J3", label: "GPIO16", gpio: 16, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J3", label: "GPIO17", gpio: 17, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "J3", label: "GPIO18", gpio: 18, kind: "GPIO/ADC" },
    ],
    notes: "N16R8 module; BOOT button on GPIO0, RGB LED on GPIO48",
};

pub fn bring_up_board(_flush_console: fn()) {
    let _cfg = crate::boards::init_nvs_storage();
    if let Some(btn_pin) = BOARD.button {
        crate::kernel::executor::spawn("button", crate::drivers::button::task(btn_pin));
        crate::kernel::service::register(
            "button",
            "input",
            crate::kernel::service::ServiceState::Running,
            "GPIO0 BOOT",
        );
    }
}
