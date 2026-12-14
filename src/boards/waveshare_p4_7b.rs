//! Waveshare ESP32-P4-WIFI6-Touch-LCD-7B
//! (7" 1024x600 MIPI-DSI EK79007 + GT911 + ES8311 + ESP32-C6).
//!
//! Pin map extracted from Waveshare's public `esp_board_manager` board
//! definition (`waveshare_boards/boards/esp32_p4_wifi6_touch_lcd_7b`):
//!
//! - panel reset GPIO33, backlight GPIO32 (PWM, active low on the module)
//! - GT911 on I2C0 SDA7/SCL8, reset GPIO23, addresses 0x5D / 0x14
//! - ES8311 on I2C0 0x18, I2S MCLK13/BCLK12/WS10/DOUT9/DIN11, PA GPIO53
//! - ESP32-C6 via SDIO (esp_hosted P4 defaults) with reset GPIO54

use alloc::boxed::Box;
use esp_hal::peripherals::{DMA_CH0, I2C0, I2S0, MIPI_DSI, PSRAM, VDMA_CH0};

use crate::drivers;
use crate::gui;

use super::{
    AudioProfile, Board, C6Profile, ConsoleKind, DisplayProfile, PanelKind, TouchProfile, UartPins,
};

pub const BOARD: Board = Board {
    name: "Waveshare ESP32-P4-WIFI6-Touch-LCD-7B",
    short_name: "WS-P4-7B",
    manufacturer: "Waveshare",
    chip: "ESP32-P4",
    console: ConsoleKind::Uart,
    uart: Some(UartPins { tx: 37, rx: 38 }),
    led: None,
    button: None,
    flash_mb: 16,
    psram_mb: 32,
    display: Some(DisplayProfile {
        width: 1024,
        height: 600,
        backlight: 32,
        // The module drives the backlight gate through an active-low FET.
        backlight_inverted: true,
        panel: PanelKind::Ek79007,
        reset: 33,
        pixel_clock_mhz: 52,
        hsw: 10,
        hbp: 160,
        hfp: 160,
        vsw: 1,
        vbp: 23,
        vfp: 12,
    }),
    touch: Some(TouchProfile {
        sda: 7,
        scl: 8,
        address: 0x5D,
        reset: Some(23),
    }),
    audio: Some(AudioProfile {
        codec_addr: 0x18,
        mclk: 13,
        bclk: 12,
        ws: 10,
        dout: 9,
        din: 11,
        pa_ctrl: Some(53),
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
    notes: "7\" 1024x600 MIPI-DSI EK79007; GT911 touch (I2C GPIO7/8, reset GPIO23); ES8311 audio; ESP32-C6 over SDIO",
};

pub fn bring_up_board(flush_console: fn()) {
    let profile = BOARD
        .display
        .expect("the Waveshare P4 7B profile must declare its panel");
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
                                "touch: GT911 ready on I2C GPIO{}/GPIO{} (reset GPIO{:?})",
                                profile.sda,
                                profile.scl,
                                profile.reset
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
