//! Waveshare ESP32-P4-NANO
//! (headless ESP32-P4 + ESP32-C6 SDIO + ES8311 audio + PCF85063 RTC + SC2336 MIPI-CSI).
//!
//! Pin map:
//! - UART0 TX=37, RX=38, BOOT=35
//! - I2C0 SDA=7, SCL=8 (ES8311 0x18, PCF85063 RTC 0x51, SC2336 camera 0x30)
//! - ES8311 I2S MCLK=13, BCLK=12, WS=10, DOUT=9, DIN=11, PA=53
//! - ESP32-C6 SDIO Slot 1 (CLK=18, CMD=19, D0..D3=14..17, RST=54)

use esp_hal::peripherals::{DMA_CH0, I2C0, I2S0};

use crate::drivers;

use super::{AudioProfile, Board, C6Profile, ConsoleKind, UartPins};

pub const BOARD: Board = Board {
    name: "Waveshare ESP32-P4-NANO",
    short_name: "WS-P4-NANO",
    manufacturer: "Waveshare",
    chip: "ESP32-P4",
    console: ConsoleKind::Uart,
    uart: Some(UartPins { tx: 37, rx: 38 }),
    led: None,
    button: Some(35),
    flash_mb: 16,
    psram_mb: 32,
    display: None,
    touch: None,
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
    notes: "ESP32-P4-NANO; I2C0 (GPIO7/8); ES8311 audio (PA GPIO53); PCF85063 RTC (0x51); ESP32-C6 SDIO; BOOT GPIO35",
};

pub fn bring_up_board(flush_console: fn()) {
    if let Err(reason) = drivers::i2c_bus::init(unsafe { I2C0::steal() }, 7, 8, 400) {
        kprintln!("i2c0: init failed ({})", reason);
    } else if drivers::rtc_pcf85063::init(drivers::rtc_pcf85063::DEFAULT_ADDR).is_ok() {
        kprintln!("rtc: PCF85063 ready at 0x51");
    }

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

    #[cfg(feature = "drv-camera-p4")]
    match drivers::camera::init() {
        Ok(cam) => kprintln!(
            "camera: {} ready on I2C0 ({:#04x}, id={:#06x}, {}x{}; run 'camera csi' to stream)",
            cam.sensor_name,
            cam.i2c_addr,
            cam.chip_id,
            cam.width,
            cam.height
        ),
        Err(reason) => kprintln!("camera: unavailable ({})", reason),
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
                    Err(reason) => kprintln!("ble: C6 HCI reset failed ({})", reason),
                }
            }
            Err(reason) => kprintln!("c6: unavailable ({})", reason),
        }
    }
}
