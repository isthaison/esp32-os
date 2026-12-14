//! Espressif ESP32-S3-LCD-EV-Board-MB_V1.5 (ESP32-S3-WROOM-1-N16R16V).
//!
//! Auto-detects Sub-board 2 (480x480 GC9503CV + FT5x06 @ 0x38) vs
//! Sub-board 3 (800x480 ST7262 + GT1151 @ 0x14), plus TCA9554 and ES8311 audio.

use alloc::boxed::Box;
use esp_hal::peripherals::{
    BT, DMA_CH0, DMA_CH1, FROM_CPU_INTR0, I2C0, I2S0, LCD_CAM, PSRAM, TIMG1, USB_DEVICE, WIFI,
};

use crate::drivers;
use crate::gui;

use super::{AudioProfile, Board, ConsoleKind, RgbDisplayProfile, TouchProfile, UartPins};

pub const BOARD: Board = Board {
    name: "ESP32-S3-LCD-EV-Board-MB_V1.5",
    short_name: "S3-LCD-EV-1.5",
    manufacturer: "Espressif",
    chip: "ESP32-S3",
    console: ConsoleKind::Uart,
    uart: Some(UartPins { tx: 43, rx: 44 }),
    led: None,
    button: Some(0),
    flash_mb: 16,
    psram_mb: 16,
    display: None,
    spi_display: None,
    rgb_display: Some(RgbDisplayProfile {
        width: 800,
        height: 480,
        pclk_mhz: 18,
        vsync: 3,
        hsync: 46,
        de: 17,
        pclk: 9,
        // B3..B7, G2..G7, R3..R7 for MB_V1.5 (N16R16V: DATA6=GPIO8, DATA7=GPIO18).
        data: [10, 11, 12, 13, 14, 21, 8, 18, 45, 38, 39, 40, 41, 42, 2, 1],
        hsw: 40,
        hbp: 40,
        hfp: 48,
        vsw: 23,
        vbp: 32,
        vfp: 13,
        backlight: None,
    }),
    touch: Some(TouchProfile {
        sda: 47,
        scl: 48,
        address: 0x14,
        reset: None,
    }),
    audio: Some(AudioProfile {
        codec_addr: 0x18,
        mclk: 5,
        bclk: 16,
        ws: 7,
        dout: 6,
        din: 15,
        pa_ctrl: None, // Controlled via TCA9554 IO0
    }),
    expansion_pins: &[
        super::ExpansionPin { port: "Header", label: "GPIO4", gpio: 4, kind: "GPIO/ADC" },
        super::ExpansionPin { port: "USB/IO", label: "GPIO19", gpio: 19, kind: "GPIO" },
        super::ExpansionPin { port: "USB/IO", label: "GPIO20", gpio: 20, kind: "GPIO" },
    ],
    notes: "N16R16V; RGB LCD (LCD_CAM); TCA9554 + FT5x06/GT1151 touch (GPIO47/48); ES8311 audio; 16MB Octal PSRAM",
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
    let mut use_gc9503_480x480 = false;

    if let Some(touch_cfg) = BOARD.touch {
        if let Err(reason) =
            drivers::i2c_bus::init(unsafe { I2C0::steal() }, touch_cfg.sda, touch_cfg.scl, 400)
        {
            kprintln!("i2c0: init failed ({})", reason);
        } else {
            match drivers::tca9554::init() {
                Ok(()) => kprintln!("tca9554: IO expander ready"),
                Err(reason) => kprintln!("tca9554: unavailable ({})", reason),
            }

            if let Ok(ft) =
                drivers::touch_ft5x06::Ft5x06Touch::init(drivers::touch_ft5x06::DEFAULT_ADDR)
            {
                kprintln!(
                    "touch: FT5x06 ready on I2C GPIO{}/GPIO{} ({:#04x})",
                    touch_cfg.sda,
                    touch_cfg.scl,
                    drivers::touch_ft5x06::DEFAULT_ADDR
                );
                crate::kernel::service::register(
                    "touch",
                    "input",
                    crate::kernel::service::ServiceState::Running,
                    "FT5x06 I2C0",
                );
                touch = Some(Box::new(ft));
                use_gc9503_480x480 = true;
            }

            if touch.is_none() {
                let res = drivers::touch::Touch::init(touch_cfg);
                crate::boards::report_service("touch", "input", "GT911 I2C0", &res);
                match res {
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
    }

    if let Some(mut rgb_cfg) = BOARD.rgb_display {
        if use_gc9503_480x480 {
            rgb_cfg.width = 480;
            rgb_cfg.height = 480;
            rgb_cfg.pclk_mhz = 8;
            rgb_cfg.hsw = 10;
            rgb_cfg.hbp = 10;
            rgb_cfg.hfp = 20;
            rgb_cfg.vsw = 10;
            rgb_cfg.vbp = 10;
            rgb_cfg.vfp = 10;
            match drivers::gc9503::init_panel(rgb_cfg.vsync) {
                Ok(()) => kprintln!("lcd: GC9503CV 480x480 initialised via 3-wire SPI"),
                Err(reason) => kprintln!("lcd: GC9503CV init failed ({})", reason),
            }
        }
        let res = drivers::display_s3_rgb::S3RgbDisplay::init(
            unsafe { PSRAM::steal() },
            unsafe { LCD_CAM::steal() },
            unsafe { DMA_CH0::steal() },
            rgb_cfg,
        );
        crate::boards::report_service("display", "driver", "RGB565 LCD_CAM", &res);
        match res {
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

    if let Some(btn_pin) = BOARD.button {
        crate::kernel::executor::spawn("button", drivers::button::task(btn_pin));
        kprintln!("button: GPIO{} ready", btn_pin);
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
                if let Err(reason) = net_res {
                    kprintln!("net: unavailable ({})", reason);
                } else {
                    kprintln!("net: smoltcp DHCP/DNS/TCP ready");
                }
                if cfg.wifi_enabled != 0 && cfg.wifi_auto != 0 && cfg.wifi_ssid_len > 0 {
                    let ssid = cfg.ssid_str();
                    let pass = cfg.pass_str();
                    if !ssid.is_empty() && drivers::wifi_s3::request_connect_no_save(ssid, pass) {
                        kprintln!("wifi: auto-connecting to '{}'...", ssid);
                    }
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

    drivers::usb_remote::init(unsafe { USB_DEVICE::steal() });
    kprintln!("usb: USB-Serial-JTAG remote control ready");

    flush_console();
}
