//! Espressif ESP32-S3-BOX-3 (2.4" 320x240 SPI LCD + GT911 + ES8311/ES7210).
//!
//! Pin map from Espressif's public BSP header (`esp-box-3` `bsp/esp-box-3.h`):
//!
//! - LCD SPI: SCLK 7, MOSI 6, CS 5, DC 4, RST 48, backlight 47 (LEDC PWM)
//! - Panel: 2.4" 320x240 ILI9342C (some batches ship an ST7789, switch
//!   `PanelKind` in the manifest below if the panel stays blank)
//! - GT911 touch: I2C SDA 8 / SCL 18, INT 3, address 0x5D
//! - ES8311 speaker codec + ES7210 mic ADC: MCLK 2, BCLK 17, WS 45,
//!   DOUT 15, DIN 16, speaker PA enable 46
//! - 16 MB flash, 8 MB octal PSRAM, native Wi-Fi + BLE

use alloc::boxed::Box;
use esp_hal::peripherals::{BT, DMA_CH1, FROM_CPU_INTR0, I2C0, I2S0, PSRAM, SPI3, TIMG1, WIFI};

use crate::drivers;
use crate::gui;

use super::{
    AudioProfile, Board, ConsoleKind, SpiDisplayProfile, SpiPanelKind, TouchProfile, UartPins,
};

/// GT911 strap address used by the ESP32-S3-BOX-3.
const TOUCH_ADDR: u8 = 0x5D;
/// Speaker power-amplifier enable.
const PA_CTRL: u8 = 46;

pub const BOARD: Board = Board {
    name: "Espressif ESP32-S3-BOX-3",
    short_name: "S3-BOX-3",
    manufacturer: "Espressif",
    chip: "ESP32-S3",
    console: ConsoleKind::UsbSerialJtag,
    uart: Some(UartPins { tx: 43, rx: 44 }),
    led: None,
    button: Some(0),
    flash_mb: 16,
    psram_mb: 8,
    display: None,
    spi_display: Some(SpiDisplayProfile {
        width: 320,
        height: 240,
        panel: SpiPanelKind::Ili9342,
        sclk: 7,
        mosi: 6,
        cs: 5,
        dc: 4,
        reset: 48,
        reset_active_high: true,
        backlight: 47,
        spi_mhz: 40,
    }),
    rgb_display: None,
    touch: Some(TouchProfile {
        sda: 8,
        scl: 18,
        address: TOUCH_ADDR,
        reset: None,
    }),
    audio: Some(AudioProfile {
        codec_addr: 0x18,
        mclk: 2,
        bclk: 17,
        ws: 45,
        dout: 15,
        din: 16,
        pa_ctrl: Some(PA_CTRL),
    }),
    expansion_pins: &[
        super::ExpansionPin { port: "Pmod", label: "GPIO10", gpio: 10, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Pmod", label: "GPIO11", gpio: 11, kind: "GPIO/SPI" },
        super::ExpansionPin { port: "Pmod", label: "GPIO12", gpio: 12, kind: "GPIO/SPI" },
        super::ExpansionPin { port: "Pmod", label: "GPIO13", gpio: 13, kind: "GPIO/SPI" },
        super::ExpansionPin { port: "Pmod", label: "GPIO14", gpio: 14, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "Pmod", label: "GPIO21", gpio: 21, kind: "GPIO" },
    ],
    notes: "2.4\" 320x240 ILI9342C/ST7789 SPI LCD (SCLK7/MOSI6/CS5/DC4/RST48/BL47); GT911 touch (I2C8/18, INT3); ES8311 speaker + ES7210 mics; 8MB Octal PSRAM; Wi-Fi + BLE",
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
    let mut display: Option<Box<dyn drivers::DisplayDevice>> = None;

    // The LCD reset line is shared with the touch controller, so the panel must
    // be reset before the GT911 is probed.
    if let Some(touch_cfg) = BOARD.touch {
        let i2c_res =
            drivers::i2c_bus::init(unsafe { I2C0::steal() }, touch_cfg.sda, touch_cfg.scl, 400);
        crate::boards::report_service("i2c0", "bus", "I2C0 400kHz", &i2c_res);
        if let Err(reason) = i2c_res {
            kprintln!("i2c0: init failed ({})", reason);
        }
    }

    if let Some(disp_cfg) = BOARD.spi_display {
        let disp_res = drivers::display_st7789_spi::St7789SpiDisplay::init(
            disp_cfg,
            unsafe { PSRAM::steal() },
            unsafe { SPI3::steal() },
        );
        crate::boards::report_service("display", "driver", "ST7789/ILI9342 SPI", &disp_res);
        match disp_res {
            Ok(disp) => {
                display = Some(Box::new(disp));
                kprintln!(
                    "display: {}x{} RGB565 SPI panel ready ({} MHz)",
                    disp_cfg.width,
                    disp_cfg.height,
                    disp_cfg.spi_mhz
                );
            }
            Err(reason) => kprintln!("display: SPI panel unavailable ({})", reason),
        }
    }

    if let Some(touch_cfg) = BOARD.touch {
        let t_res = drivers::touch::Touch::init(touch_cfg);
        crate::boards::report_service("touch", "input", "GT911 I2C0", &t_res);
        match t_res {
            Ok(t) => {
                kprintln!(
                    "touch: GT911 ready on I2C GPIO{}/GPIO{} ({:#04x})",
                    touch_cfg.sda,
                    touch_cfg.scl,
                    touch_cfg.address
                );
                touch = Some(Box::new(t));
            }
            Err(reason) => kprintln!("touch: GT911 unavailable ({})", reason),
        }
    }

    if let Some(disp) = display {
        gui::start(disp, touch);
    }

    if let Some(audio_cfg) = BOARD.audio {
        let res = drivers::audio::init(
            unsafe { I2S0::steal() },
            unsafe { DMA_CH1::steal() },
            audio_cfg,
        );
        crate::boards::report_service("audio", "driver", "ES8311 I2S0", &res);
        match res {
            Ok(info) => kprintln!(
                "audio: ES8311 ({:#04x}{:02x}) ready at {} Hz (vol {}%)",
                info.chip_id[0],
                info.chip_id[1],
                info.sample_rate,
                info.volume
            ),
            Err(reason) => kprintln!("audio: unavailable ({})", reason),
        }
    }

    #[cfg(feature = "drv-audio-es7210")]
    match drivers::es7210::init(drivers::es7210::DEFAULT_ADDR) {
        Ok(()) => kprintln!(
            "audio: ES7210 mic ADC ready ({:#04x})",
            drivers::es7210::DEFAULT_ADDR
        ),
        Err(reason) => kprintln!("audio: ES7210 unavailable ({})", reason),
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
