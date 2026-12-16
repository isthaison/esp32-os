//! Shared ESP32-S3 RGB LCD Device-Tree-driven hardware bring-up.
//!
//! Covers ESP32-S3 boards with a 16-bit parallel RGB565 `LCD_CAM` panel,
//! shared I2C0 bus, optional CH422G IO expander, and GT911 capacitive touch.
//! Every subsystem reports its lifecycle state into [`crate::kernel::service`].

use alloc::boxed::Box;
use esp_hal::peripherals::{DMA_CH0, I2C0, LCD_CAM, PSRAM};

use crate::boards::{Board, report_service};
use crate::drivers;
use crate::gui;

/// Bring up an ESP32-S3 RGB LCD [`Board`] from its declarative manifest.
pub fn bring_up_rgb(board: &Board, flush_console: fn()) {
    let cfg = crate::kernel::config::load();
    crate::kernel::service::register(
        "storage",
        "block",
        crate::kernel::service::ServiceState::Running,
        "NVS Flash 0xE000",
    );
    gui::theme::set_mode(if cfg.theme_mode != 0 {
        gui::theme::ThemeMode::Light
    } else {
        gui::theme::ThemeMode::Dark
    });
    gui::theme::set_accent(match cfg.accent {
        1 => gui::theme::AccentPreset::Teal,
        2 => gui::theme::AccentPreset::Violet,
        3 => gui::theme::AccentPreset::Green,
        4 => gui::theme::AccentPreset::Amber,
        _ => gui::theme::AccentPreset::Blue,
    });
    gui::i18n::set_lang(match cfg.lang {
        1 => gui::i18n::Language::Vi,
        2 => gui::i18n::Language::Zh,
        _ => gui::i18n::Language::En,
    });

    let mut touch: Option<Box<dyn drivers::TouchDevice>> = None;

    if let Some(touch_cfg) = board.touch {
        let i2c_res =
            drivers::i2c_bus::init(unsafe { I2C0::steal() }, touch_cfg.sda, touch_cfg.scl, 400);
        report_service("i2c0", "bus", "I2C0 400kHz", &i2c_res);
        if let Err(reason) = i2c_res {
            kprintln!("i2c0: init failed ({})", reason);
        } else {
            #[cfg(feature = "drv-ch422g")]
            {
                let io_res = drivers::ch422g::init();
                report_service("ch422g", "io", "CH422G I2C0", &io_res);
                match io_res {
                    Ok(()) => {
                        kprintln!("ch422g: IO expander ready (LCD/TP reset released)");
                        // Waveshare ESP32-S3-Touch-LCD-4.3 MicroSD: SCK=12, MOSI=11, MISO=13, CS=CH422G EXIO4.
                        let sd_res = drivers::sdcard::init(drivers::sdcard::SdCardProfile {
                            sck: 12,
                            mosi: 11,
                            miso: 13,
                            cs: 0,
                            ldo4_3v3: false,
                            ch422g_cs: true,
                        });
                        report_service("sdcard", "storage", "External /sd (FAT32)", &sd_res);
                        match sd_res {
                            Ok(sd) => kprintln!(
                                "sdcard: mounted /sd ({} {} MiB, {}, {} files)",
                                if sd.sdhc { "SDHC/XC" } else { "SDSC" },
                                sd.capacity_mib,
                                sd.fs_kind,
                                sd.file_count
                            ),
                            Err(reason) => kprintln!(
                                "sdcard: {} (insert card & run 'svc call fs mount_sd')",
                                reason
                            ),
                        }
                    }
                    Err(reason) => kprintln!("ch422g: unavailable ({})", reason),
                }
            }

            let t_res = drivers::touch::Touch::init(touch_cfg);
            report_service("touch", "input", "GT911 I2C0", &t_res);
            match t_res {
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

    if let Some(rgb_cfg) = board.rgb_display {
        let disp_res = drivers::display_s3_rgb::S3RgbDisplay::init(
            unsafe { PSRAM::steal() },
            unsafe { LCD_CAM::steal() },
            unsafe { DMA_CH0::steal() },
            rgb_cfg,
        );
        report_service("display", "driver", "RGB565 LCD_CAM", &disp_res);
        match disp_res {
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
