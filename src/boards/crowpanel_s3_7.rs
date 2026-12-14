//! Elecrow CrowPanel ESP32-S3 7.0" HMI (800x480 RGB565 + GT911 + Wi-Fi/BLE).
//!
//! Public Elecrow CrowPanel 7.0" v1.x/v2.x pinout:
//! - 16-bit RGB LCD_CAM: DE=41, VSYNC=40, HSYNC=39, PCLK=0, BL=2
//! - Data B3..7=[15,7,6,5,4], G2..7=[9,46,3,8,16,1], R3..7=[14,21,47,48,45]
//! - GT911 capacitive touch on I2C0 SDA=19, SCL=20 (0x5D)

use alloc::boxed::Box;
use esp_hal::peripherals::{DMA_CH0, I2C0, LCD_CAM, PSRAM};

use crate::drivers;
use crate::gui;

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
    notes: "7\" 800x480 RGB LCD (LCD_CAM, BL GPIO2); GT911 touch (GPIO19/20); Wi-Fi + BLE",
};

pub fn bring_up_board(flush_console: fn()) {
    let mut touch: Option<Box<dyn drivers::TouchDevice>> = None;

    if let Some(touch_cfg) = BOARD.touch {
        if let Err(reason) =
            drivers::i2c_bus::init(unsafe { I2C0::steal() }, touch_cfg.sda, touch_cfg.scl, 400)
        {
            kprintln!("i2c0: init failed ({})", reason);
        } else {
            match drivers::touch::Touch::init(touch_cfg) {
                Ok(t) => {
                    kprintln!(
                        "touch: Goodix ready on I2C GPIO{}/GPIO{} ({:#04x})",
                        touch_cfg.sda,
                        touch_cfg.scl,
                        touch_cfg.address
                    );
                    touch = Some(Box::new(t));
                }
                Err(reason) => kprintln!("touch: unavailable ({})", reason),
            }
        }
    }

    if let Some(rgb_cfg) = BOARD.rgb_display {
        match drivers::display_s3_rgb::S3RgbDisplay::init(
            unsafe { PSRAM::steal() },
            unsafe { LCD_CAM::steal() },
            unsafe { DMA_CH0::steal() },
            rgb_cfg,
        ) {
            Ok(disp) => {
                gui::start(Box::new(disp), touch);
                kprintln!(
                    "display: {}x{} 16-bit RGB565 LCD_CAM streaming from PSRAM ({} MHz)",
                    rgb_cfg.width,
                    rgb_cfg.height,
                    rgb_cfg.pclk_mhz
                );
            }
            Err(reason) => kprintln!("display: unavailable ({})", reason),
        }
    }
    flush_console();
}
