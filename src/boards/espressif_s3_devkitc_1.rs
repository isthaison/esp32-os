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
    notes: "N16R8 module; BOOT button on GPIO0, RGB LED on GPIO48",
};

pub fn bring_up_board(_flush_console: fn()) {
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
