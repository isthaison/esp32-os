//! LilyGO T-Display-S3 Touch (ESP32-S3R8, 1.9" 320x170 ST7789V 8-bit 8080 LCD + CST816S Touch).

use alloc::boxed::Box;
use esp_hal::peripherals::{ADC1, BT, FROM_CPU_INTR0, GPIO4, I2C0, PSRAM, TIMG1, WIFI};

use crate::drivers;
use crate::gui;

use super::{Board, ConsoleKind, TouchProfile};

const CST816_RST_GPIO: u8 = 21;

pub const BOARD: Board = Board {
    name: "LilyGO T-Display-S3 Touch",
    short_name: "T-Display-S3",
    manufacturer: "LilyGO",
    chip: "ESP32-S3",
    console: ConsoleKind::UsbSerialJtag,
    uart: None,
    led: None,
    button: Some(0),
    flash_mb: 16,
    psram_mb: 8,
    display: None,
    spi_display: None,
    rgb_display: None,
    touch: Some(TouchProfile {
        sda: 18,
        scl: 17,
        address: drivers::touch_cst816::DEFAULT_ADDR,
        reset: None,
    }),
    expansion_pins: &[
        super::ExpansionPin { port: "Header", label: "GPIO1", gpio: 1, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Header", label: "GPIO2", gpio: 2, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Header", label: "GPIO3", gpio: 3, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Header", label: "GPIO10", gpio: 10, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Header", label: "GPIO11", gpio: 11, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Header", label: "GPIO12", gpio: 12, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Header", label: "GPIO13", gpio: 13, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Qwiic", label: "GPIO16", gpio: 16, kind: "GPIO" },
    ],
    notes: "ESP32-S3R8; 1.9\" 320x170 ST7789V 8-bit i80 LCD (PWR=GPIO15, BL=GPIO38); CST816S touch (GPIO18/17, RST=21); Wi-Fi + BLE + USB-JTAG",
};

pub fn bring_up_board(flush_console: fn()) {
    let cfg = crate::kernel::config::load();
    gui::theme::set_mode(if cfg.theme_mode != 0 {
        gui::theme::ThemeMode::Light
    } else {
        gui::theme::ThemeMode::Dark
    });
    gui::theme::set_accent(match cfg.accent {
        1 => gui::theme::AccentPreset::Blue,
        2 => gui::theme::AccentPreset::Violet,
        3 => gui::theme::AccentPreset::Green,
        4 => gui::theme::AccentPreset::Amber,
        _ => gui::theme::AccentPreset::Teal,
    });
    gui::i18n::set_lang(match cfg.lang {
        1 => gui::i18n::Language::Vi,
        2 => gui::i18n::Language::Zh,
        _ => gui::i18n::Language::En,
    });

    let mut touch: Option<Box<dyn drivers::TouchDevice>> = None;
    if let Some(touch_cfg) = BOARD.touch {
        let i2c_res =
            drivers::i2c_bus::init(unsafe { I2C0::steal() }, touch_cfg.sda, touch_cfg.scl, 400);
        crate::boards::report_service("i2c0", "bus", "I2C0 400kHz", &i2c_res);
        if let Err(reason) = i2c_res {
            kprintln!("i2c0: init failed ({})", reason);
        } else {
            let t_res = drivers::touch_cst816::Cst816Touch::init(
                touch_cfg.address,
                CST816_RST_GPIO,
                320,
                170,
            );
            crate::boards::report_service("touch", "input", "CST816S I2C0", &t_res);
            match t_res {
                Ok(t) => {
                    kprintln!(
                        "touch: CST816S ready on I2C GPIO{}/GPIO{} ({:#04x})",
                        touch_cfg.sda,
                        touch_cfg.scl,
                        touch_cfg.address
                    );
                    touch = Some(Box::new(t));
                }
                Err(reason) => kprintln!("touch: CST816S unavailable ({})", reason),
            }
        }
    }

    let disp_res = drivers::display_st7789_i80::St7789I80Display::init(unsafe { PSRAM::steal() });
    crate::boards::report_service("display", "driver", "ST7789V 320x170", &disp_res);
    match disp_res {
        Ok(disp) => {
            gui::start(Box::new(disp), touch);
            kprintln!("display: ST7789V 320x170 8-bit i80 RGB565 ready");
        }
        Err(reason) => kprintln!("display: ST7789V init failed ({})", reason),
    }

    #[cfg(feature = "drv-battery-adc")]
    {
        let st = drivers::power::init_t_display_battery(unsafe { ADC1::steal() }, unsafe {
            GPIO4::steal()
        });
        kprintln!(
            "power: battery {}% ({}.{:02}V, {})",
            st.battery_pct,
            st.battery_mv / 1000,
            (st.battery_mv % 1000) / 10,
            if st.charging { "charging" } else { "battery" }
        );
    }

    if let Some(pin) = BOARD.button {
        crate::kernel::executor::spawn("button", drivers::button::task(pin));
        kprintln!("button: GPIO{} ready", pin);
    }

    #[cfg(feature = "drv-wifi-s3")]
    {
        let res = drivers::wifi_s3::init(
            unsafe { TIMG1::steal() },
            unsafe { FROM_CPU_INTR0::steal() },
            unsafe { WIFI::steal() },
        );
        crate::boards::report_service("wifi", "net", "S3 Radio STA", &res);
        match res {
            Ok(()) => {
                kprintln!("wifi: ESP32-S3 radio STA ready");
                let net_res = drivers::net_s3::init();
                crate::boards::report_service("net", "net", "smoltcp TCP/IP", &net_res);
                match net_res {
                    Ok(()) => kprintln!("net: smoltcp DHCP/DNS/TCP ready"),
                    Err(reason) => kprintln!("net: unavailable ({})", reason),
                }
                if cfg.wifi_enabled != 0 && cfg.wifi_auto != 0 && cfg.wifi_ssid_len > 0 {
                    kprintln!("wifi: auto-connecting to '{}'...", cfg.ssid_str());
                    let _ =
                        drivers::wifi_s3::request_connect_no_save(cfg.ssid_str(), cfg.pass_str());
                }
            }
            Err(reason) => kprintln!("wifi: unavailable ({})", reason),
        }
    }

    #[cfg(feature = "drv-ble-s3")]
    {
        let res = drivers::ble_s3::init(unsafe { BT::steal() });
        crate::boards::report_service("ble", "net", "S3 BLE HCI", &res);
        match res {
            Ok(()) => {
                drivers::ble_s3::set_enabled(cfg.ble_enabled != 0);
                drivers::ble_s3::set_discoverable(cfg.ble_discoverable != 0);
                kprintln!(
                    "ble: ESP32-S3 BLE HCI ready (on={}, disc={})",
                    cfg.ble_enabled != 0,
                    cfg.ble_discoverable != 0
                );
            }
            Err(reason) => kprintln!("ble: unavailable ({})", reason),
        }
    }

    flush_console();
}
