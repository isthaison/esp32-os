//! Sunton ESP32-8048S043C (ESP32-S3, 4.3" 800x480 RGB565 + GT911).
//!
//! Pin map from the public `platformio-espressif32-sunton` board definition
//! (`esp32-8048S043C.json`):
//!
//! - RGB data B0..B4 = 45,48,47,21,14
//! - RGB data G0..G5 = 5,6,7,15,16,4
//! - RGB data R0..R4 = 8,3,46,9,1
//! - HSYNC 39, VSYNC 41, DE 40, PCLK 42, backlight GPIO2
//! - GT911 on I2C SDA19/SCL20, reset GPIO38, address 0x5D
//! - 16 MB flash, 8 MB octal PSRAM

use alloc::boxed::Box;
use esp_hal::peripherals::{DMA_CH0, I2C0, LCD_CAM, PSRAM};

use crate::drivers;
use crate::gui;

use super::{Board, ConsoleKind, RgbDisplayProfile, TouchProfile};

pub const BOARD: Board = Board {
    name: "Sunton ESP32-8048S043C",
    short_name: "S3-8048S043",
    manufacturer: "Sunton",
    chip: "ESP32-S3",
    console: ConsoleKind::UsbSerialJtag,
    uart: None,
    led: None,
    button: None,
    flash_mb: 16,
    psram_mb: 8,
    display: None,
    rgb_display: Some(RgbDisplayProfile {
        width: 800,
        height: 480,
        pclk_mhz: 12,
        vsync: 41,
        hsync: 39,
        de: 40,
        pclk: 42,
        // B0..B4, G0..G5, R0..R4.
        data: [45, 48, 47, 21, 14, 5, 6, 7, 15, 16, 4, 8, 3, 46, 9, 1],
        hsw: 4,
        hbp: 8,
        hfp: 8,
        vsw: 4,
        vbp: 8,
        vfp: 8,
        backlight: Some(2),
    }),
    touch: Some(TouchProfile {
        sda: 19,
        scl: 20,
        address: 0x5D,
        reset: Some(38),
    }),
    notes: "4.3\" 800x480 16-bit RGB LCD (LCD_CAM, ST7262); GT911 touch (I2C GPIO19/20, reset GPIO38); 8MB Octal PSRAM",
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
                        "touch: GT911 ready on I2C GPIO{}/GPIO{} (reset GPIO{:?})",
                        touch_cfg.sda,
                        touch_cfg.scl,
                        touch_cfg.reset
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
