//! Espressif ESP32-P4-Function-EV-Board (7" 1024x600 MIPI-DSI + GT911 + ES8311 + ESP32-C6).

use alloc::boxed::Box;
use esp_hal::peripherals::{DMA_CH0, I2C0, I2S0, MIPI_DSI, PSRAM, VDMA_CH0};

use crate::drivers;
use crate::gui;

use super::{
    AudioProfile, Board, C6Profile, ConsoleKind, DisplayProfile, PanelKind, TouchProfile, UartPins,
};

pub const BOARD: Board = Board {
    name: "ESP32-P4-Function-EV-Board",
    short_name: "P4-Function-EV",
    manufacturer: "Espressif",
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
        backlight: 26,
        backlight_inverted: false,
        panel: PanelKind::Ek79007,
        reset: 27,
        pixel_clock_mhz: 48,
        hsw: 10,
        hbp: 120,
        hfp: 120,
        vsw: 1,
        vbp: 20,
        vfp: 10,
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
    notes: "USB-UART on CP2102N; 7\" MIPI-DSI panel with GT911 touch (I2C GPIO7/8); ES8311 audio; ESP32-C6 coprocessor",
};

pub fn bring_up_board(flush_console: fn()) {
    let profile = BOARD
        .display
        .expect("the ESP32-P4 board profile must declare its panel");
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

    match drivers::display::Display::init(
        unsafe { PSRAM::steal() },
        unsafe { MIPI_DSI::steal() },
        unsafe { VDMA_CH0::steal() },
        profile,
    ) {
        Ok(display) => {
            crate::kernel::service::register(
                "display",
                "driver",
                crate::kernel::service::ServiceState::Running,
                "MIPI-DSI 1024x600",
            );
            let touch: Option<Box<dyn drivers::TouchDevice>> = match BOARD.touch {
                Some(profile) => match drivers::touch::Touch::init(profile) {
                    Ok(touch) => {
                        kprintln!(
                            "touch: GT911 ready on I2C GPIO{}/GPIO{}",
                            profile.sda,
                            profile.scl
                        );
                        crate::kernel::service::register(
                            "touch",
                            "input",
                            crate::kernel::service::ServiceState::Running,
                            "GT911 I2C0",
                        );
                        Some(Box::new(touch))
                    }
                    Err(reason) => {
                        kprintln!("touch: unavailable ({})", reason);
                        crate::kernel::service::register(
                            "touch",
                            "input",
                            crate::kernel::service::ServiceState::Failed,
                            reason,
                        );
                        None
                    }
                },
                None => None,
            };
            gui::start(Box::new(display), touch);
            kprintln!("display: video streaming from PSRAM framebuffers");
        }
        Err(reason) => {
            crate::kernel::service::register(
                "display",
                "driver",
                crate::kernel::service::ServiceState::Failed,
                reason,
            );
            kprintln!(
                "display: unavailable ({}); continuing with the serial console",
                reason
            );
        }
    }
    flush_console();

    if let Some(audio_cfg) = BOARD.audio {
        match drivers::audio::init(
            unsafe { I2S0::steal() },
            unsafe { DMA_CH0::steal() },
            audio_cfg,
        ) {
            Ok(info) => {
                crate::kernel::service::register(
                    "audio",
                    "driver",
                    crate::kernel::service::ServiceState::Running,
                    "ES8311 I2S0",
                );
                kprintln!(
                    "audio: ES8311 ({:#04x}{:02x}) ready at {} Hz (vol {}%)",
                    info.chip_id[0],
                    info.chip_id[1],
                    info.sample_rate,
                    info.volume
                );
            }
            Err(reason) => {
                crate::kernel::service::register(
                    "audio",
                    "driver",
                    crate::kernel::service::ServiceState::Failed,
                    reason,
                );
                kprintln!("audio: unavailable ({})", reason);
            }
        }
    }

    #[cfg(feature = "drv-camera-p4")]
    match drivers::camera::init() {
        Ok(cam) => {
            kprintln!(
                "camera: {} ready on I2C0 ({:#04x}, id={:#06x}, {}x{}; run 'camera csi' to stream)",
                cam.sensor_name,
                cam.i2c_addr,
                cam.chip_id,
                cam.width,
                cam.height
            );
        }
        Err(reason) => kprintln!("camera: {} (preview simulation active)", reason),
    }

    if let Some(c6_cfg) = BOARD.c6 {
        kprintln!("c6: initialising ESP32-C6 SDIO link (Slot 1)...");
        flush_console();
        match drivers::c6_link::init(c6_cfg) {
            Ok(card) => {
                crate::kernel::service::register(
                    "c6-sdio",
                    "bus",
                    crate::kernel::service::ServiceState::Running,
                    "ESP32-C6 SDIO Slot1",
                );
                kprintln!(
                    "c6: SDIO ready (RCA={:#06x} MANFID={:#06x}:{:#06x} {}-bit {} kHz)",
                    card.rca,
                    card.manfid,
                    card.prodid,
                    card.bus_width,
                    card.clock_khz
                );
                match drivers::wifi::start_sta() {
                    Ok(()) => {
                        kprintln!("wifi: ESP32-C6 station mode started");
                        crate::kernel::service::register(
                            "wifi",
                            "net",
                            crate::kernel::service::ServiceState::Running,
                            "C6 STA",
                        );
                        #[cfg(feature = "drv-net-c6")]
                        if let Err(reason) = drivers::net_c6::init() {
                            kprintln!("net: C6 TCP/IP init failed ({})", reason);
                        } else {
                            crate::kernel::service::register(
                                "net",
                                "net",
                                crate::kernel::service::ServiceState::Running,
                                "C6 TCP/IP",
                            );
                        }
                    }
                    Err(reason) => {
                        crate::kernel::service::register(
                            "wifi",
                            "net",
                            crate::kernel::service::ServiceState::Failed,
                            reason,
                        );
                        kprintln!("wifi: C6 station start failed ({})", reason);
                    }
                }
                match drivers::ble::reset() {
                    Ok(()) => {
                        crate::kernel::service::register(
                            "ble",
                            "net",
                            crate::kernel::service::ServiceState::Running,
                            "C6 HCI",
                        );
                        kprintln!("ble: ESP32-C6 HCI reset ready");
                    }
                    Err(reason) => {
                        crate::kernel::service::register(
                            "ble",
                            "net",
                            crate::kernel::service::ServiceState::Failed,
                            reason,
                        );
                        kprintln!("ble: HCI unavailable ({})", reason);
                    }
                }
            }
            Err(reason) => {
                crate::kernel::service::register(
                    "c6-sdio",
                    "bus",
                    crate::kernel::service::ServiceState::Failed,
                    reason,
                );
                kprintln!("c6: SDIO unavailable ({})", reason);
            }
        }
    }
    flush_console();
}
