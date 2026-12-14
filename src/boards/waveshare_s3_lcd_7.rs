//! Waveshare ESP32-S3-Touch-LCD-7 (7" 800x480 RGB565 + CH422G + GT911).
//!
//! Shares the 16-bit RGB LCD_CAM + CH422G IO expander + GT911 touch topology
//! with the 4.3" Waveshare panel, tuned for the 7" panel timings (16 MHz PCLK,
//! HSW 4 / HBP 8 / HFP 8, VSW 4 / VBP 8 / VFP 8).

use alloc::boxed::Box;
use esp_hal::peripherals::{DMA_CH0, I2C0, LCD_CAM, PSRAM};

use crate::drivers;
use crate::gui;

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
    notes: "7\" 800x480 16-bit RGB LCD (LCD_CAM); CH422G IO expander + GT911 touch (GPIO8/9); 8MB Octal PSRAM",
};

pub fn bring_up_board(flush_console: fn()) {
    let mut touch: Option<Box<dyn drivers::TouchDevice>> = None;

    if let Some(touch_cfg) = BOARD.touch {
        if let Err(reason) =
            drivers::i2c_bus::init(unsafe { I2C0::steal() }, touch_cfg.sda, touch_cfg.scl, 400)
        {
            kprintln!("i2c0: init failed ({})", reason);
        } else {
            match drivers::ch422g::init() {
                Ok(()) => kprintln!("ch422g: IO expander ready (LCD/TP reset released)"),
                Err(reason) => kprintln!("ch422g: unavailable ({})", reason),
            }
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
