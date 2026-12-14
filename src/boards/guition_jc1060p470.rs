//! Guition JC1060P470C_I_W (ESP32-P4 + ESP32-C6, 7" 1024x600 IPS).
//!
//! Public pin map from Guition's demo repository
//! (`JC1060P470C_I_W-GUITION-ESP32-P4_ESP32-C6`):
//!
//! - JD9165BA MIPI-DSI panel, reset GPIO27, backlight GPIO23 (active high)
//! - DPI timing: 56 MHz, 40/160/160 horizontal, 10/23/12 vertical
//! - GT911 touch on I2C0 SDA7/SCL8 (no dedicated reset line)
//! - ES8311 on the shared I2C0 bus, I2S MCLK13/BCLK12/WS10/DOUT9/DIN11,
//!   speaker PA on GPIO20
//! - ESP32-C6 over SDIO using the Espressif P4 reference wiring
//! - BOOT button GPIO35, status LED GPIO26

use alloc::boxed::Box;
use esp_hal::peripherals::{DMA_CH0, I2C0, I2S0, MIPI_DSI, PSRAM, VDMA_CH0};

use crate::drivers;
use crate::gui;

use super::{
    AudioProfile, Board, C6Profile, ConsoleKind, DisplayProfile, LedKind, PanelKind, TouchProfile,
    UartPins,
};

pub const BOARD: Board = Board {
    name: "Guition JC1060P470C_I_W",
    short_name: "JC1060P470",
    manufacturer: "Guition",
    chip: "ESP32-P4",
    console: ConsoleKind::Uart,
    uart: Some(UartPins { tx: 37, rx: 38 }),
    led: Some(LedKind::Mono(26)),
    button: Some(35),
    flash_mb: 16,
    psram_mb: 32,
    display: Some(DisplayProfile {
        width: 1024,
        height: 600,
        backlight: 23,
        panel: PanelKind::Jd9165,
        backlight_inverted: false,
        reset: 27,
        pixel_clock_mhz: 56,
        hsw: 40,
        hbp: 160,
        hfp: 160,
        vsw: 10,
        vbp: 23,
        vfp: 12,
    }),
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
        pa_ctrl: Some(20),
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
    notes: "7\" 1024x600 JD9165BA MIPI-DSI; GT911 touch (I2C GPIO7/8); ES8311 audio (PA GPIO20); ESP32-C6 over SDIO; BOOT GPIO35",
};

pub fn bring_up_board(flush_console: fn()) {
    let profile = BOARD
        .display
        .expect("the Guition JC1060P470 profile must declare its panel");
    kprintln!(
        "display: initialising {}x{} MIPI-DSI panel...",
        profile.width,
        profile.height
    );
    flush_console();

    if let Some(touch_cfg) = BOARD.touch {
        if let Err(reason) =
            drivers::i2c_bus::init(unsafe { I2C0::steal() }, touch_cfg.sda, touch_cfg.scl, 400)
        {
            kprintln!("i2c0: init failed ({})", reason);
        }
    }

    let disp_res = drivers::display::Display::init(
        unsafe { PSRAM::steal() },
        unsafe { MIPI_DSI::steal() },
        unsafe { VDMA_CH0::steal() },
        profile,
    );
    crate::boards::report_service("display", "driver", "MIPI-DSI 1024x600", &disp_res);
    match disp_res {
        Ok(display) => {
            let touch: Option<Box<dyn drivers::TouchDevice>> = match BOARD.touch {
                Some(profile) => {
                    let t_res = drivers::touch::Touch::init(profile);
                    crate::boards::report_service("touch", "input", "GT911 I2C0", &t_res);
                    match t_res {
                        Ok(touch) => {
                            kprintln!(
                                "touch: GT911 ready on I2C GPIO{}/GPIO{}",
                                profile.sda,
                                profile.scl
                            );
                            Some(Box::new(touch))
                        }
                        Err(reason) => {
                            kprintln!("touch: unavailable ({})", reason);
                            None
                        }
                    }
                }
                None => None,
            };
            gui::start(Box::new(display), touch);
            kprintln!("display: video streaming from PSRAM framebuffers");
        }
        Err(reason) => kprintln!(
            "display: unavailable ({}); continuing with the serial console",
            reason
        ),
    }
    flush_console();

    if let Some(audio_cfg) = BOARD.audio {
        let res = drivers::audio::init(
            unsafe { I2S0::steal() },
            unsafe { DMA_CH0::steal() },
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

    if let Some(c6_cfg) = BOARD.c6 {
        kprintln!("c6: initialising ESP32-C6 SDIO link (Slot 1)...");
        flush_console();
        let c6_res = drivers::c6_link::init(c6_cfg);
        crate::boards::report_service("c6-sdio", "bus", "ESP32-C6 SDIO Slot1", &c6_res);
        match c6_res {
            Ok(card) => {
                kprintln!(
                    "c6: SDIO ready (RCA={:#06x} MANFID={:#06x}:{:#06x} {}-bit {} kHz)",
                    card.rca,
                    card.manfid,
                    card.prodid,
                    card.bus_width,
                    card.clock_khz
                );
                let wifi_res = drivers::wifi::start_sta();
                crate::boards::report_service("wifi", "net", "C6 STA", &wifi_res);
                match wifi_res {
                    Ok(()) => kprintln!("wifi: ESP32-C6 station mode started"),
                    Err(reason) => kprintln!("wifi: C6 station start failed ({})", reason),
                }
                let ble_res = drivers::ble::reset();
                crate::boards::report_service("ble", "net", "C6 HCI", &ble_res);
                match ble_res {
                    Ok(()) => kprintln!("ble: ESP32-C6 HCI reset ready"),
                    Err(reason) => kprintln!("ble: HCI unavailable ({})", reason),
                }
            }
            Err(reason) => kprintln!("c6: SDIO unavailable ({})", reason),
        }
    }
    flush_console();
}
