//! Shared ESP32-P4 Device-Tree-driven hardware bring-up.
//!
//! Instead of duplicating peripheral initialization in every ESP32-P4 board
//! module, each board declares a static [`Board`] manifest and delegates its
//! bring-up here. Every subsystem reports its lifecycle state into
//! [`crate::kernel::service`].

#[cfg(feature = "has-display")]
use alloc::boxed::Box;
use esp_hal::peripherals::{DMA_CH0, I2C0, I2S0};
#[cfg(feature = "has-display")]
use esp_hal::peripherals::{MIPI_DSI, PSRAM, VDMA_CH0};

use crate::boards::{Board, report_service};
use crate::drivers;
#[cfg(feature = "has-display")]
use crate::gui;

/// Bring up all peripherals declared by an ESP32-P4 [`Board`] manifest.
pub fn bring_up(board: &Board, flush_console: fn()) {
    let _cfg = crate::boards::init_nvs_storage();

    // 1. Shared I2C0 bus (touch, audio codec, camera sensor, optional RTC).
    let (sda, scl) = match board.touch {
        Some(t) => (t.sda, t.scl),
        None => (7, 8),
    };
    let i2c_res = drivers::i2c_bus::init(unsafe { I2C0::steal() }, sda, scl, 400);
    report_service("i2c0", "bus", "I2C0 400kHz", &i2c_res);
    if let Err(reason) = i2c_res {
        kprintln!("i2c0: init failed ({})", reason);
    } else if drivers::rtc_pcf85063::init(drivers::rtc_pcf85063::DEFAULT_ADDR).is_ok() {
        report_service("rtc", "driver", "PCF85063 0x51", &Ok(()));
        match drivers::rtc_pcf85063::read_datetime() {
            Ok(dt) if dt.year >= 2024 => {
                crate::kernel::time::set_utc_datetime(
                    dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second,
                );
                kprintln!(
                    "rtc: PCF85063 synced clock {:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
                    dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
                );
            }
            Ok(_) => kprintln!("rtc: PCF85063 ready at 0x51 (unset)"),
            Err(e) => kprintln!("rtc: PCF85063 present at 0x51 ({})", e),
        }
    }

    // 2. Onboard ES8311 I2S audio codec.
    if let Some(audio_cfg) = board.audio {
        let res = drivers::audio::init(
            unsafe { I2S0::steal() },
            unsafe { DMA_CH0::steal() },
            audio_cfg,
        );
        report_service("audio", "driver", "ES8311 I2S0", &res);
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

    // 4. Optional MIPI-CSI camera sensor (SC2336).
    #[cfg(feature = "drv-camera-p4")]
    {
        let cam_res = drivers::camera::init();
        report_service("camera", "driver", "SC2336 MIPI-CSI", &cam_res);
        match cam_res {
            Ok(cam) => kprintln!(
                "camera: {} ready on I2C0 ({:#04x}, id={:#06x}, {}x{}; run 'camera csi' to stream)",
                cam.sensor_name,
                cam.i2c_addr,
                cam.chip_id,
                cam.width,
                cam.height
            ),
            Err(reason) => kprintln!("camera: {} (preview simulation active)", reason),
        }
    }

    // 5. Onboard ESP32-C6 SDIO coprocessor (Wi-Fi STA, TCP/IP, BLE HCI).
    if let Some(c6_cfg) = board.c6 {
        kprintln!("c6: initialising ESP32-C6 SDIO link (Slot 1)...");
        flush_console();
        let c6_res = drivers::c6_link::init(c6_cfg);
        report_service("c6-sdio", "bus", "ESP32-C6 SDIO Slot1", &c6_res);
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
                report_service("wifi", "net", "C6 STA", &wifi_res);
                match wifi_res {
                    Ok(()) => {
                        kprintln!("wifi: ESP32-C6 station mode started");
                        #[cfg(feature = "drv-net-c6")]
                        {
                            let net_res = drivers::net_c6::init();
                            report_service("net", "net", "C6 TCP/IP", &net_res);
                            if let Err(reason) = net_res {
                                kprintln!("net: C6 TCP/IP init failed ({})", reason);
                            }
                        }
                    }
                    Err(reason) => kprintln!("wifi: C6 station start failed ({})", reason),
                }
                let ble_res = drivers::ble::reset();
                report_service("ble", "net", "C6 HCI", &ble_res);
                let cfg = crate::kernel::config::current();
                match ble_res {
                    Ok(()) => {
                        kprintln!("ble: ESP32-C6 HCI reset ready");
                        if cfg.ble_enabled == 0 {
                            drivers::ble::set_enabled(false);
                        } else if cfg.ble_discoverable != 0 {
                            let _ = drivers::ble::set_discoverable(true);
                        }
                    }
                    Err(reason) => kprintln!("ble: HCI unavailable ({})", reason),
                }
                // Auto-connect to saved Wi-Fi asynchronously after C6 BLE & net tasks are ready.
                if cfg.wifi_enabled != 0 && cfg.wifi_auto != 0 && !cfg.ssid_str().is_empty() {
                    let _ = crate::kernel::executor::spawn("wifi-auto", async {
                        crate::kernel::time::sleep_ms(1500).await;
                        let cfg = crate::kernel::config::current();
                        let ssid = cfg.ssid_str();
                        if cfg.wifi_enabled != 0 && cfg.wifi_auto != 0 && !ssid.is_empty() {
                            kprintln!("wifi: auto-connecting to saved '{}'...", ssid);
                            if let Err(e) = drivers::wifi::connect(ssid, cfg.pass_str()) {
                                kprintln!("wifi: auto-connect failed ({})", e);
                            }
                        }
                    });
                }
            }
            Err(reason) => kprintln!("c6: SDIO unavailable ({})", reason),
        }
    }

    // 6. External MicroSD card slot (ESP32-P4 Slot 0 pins: CLK=43, CMD=44, D0=39, D3=42).
    //    Keep LDO_VO4 untouched during display boot so MIPI-DSI LDO_VO3 / EK79007 stays rock-solid;
    //    LDO_VO4 can be enabled on demand via `svc call fs mount_sd`.
    let sd_res = drivers::sdcard::init(drivers::sdcard::SdCardProfile {
        sck: 43,
        mosi: 44,
        miso: 39,
        cs: 42,
        ldo4_3v3: false,
        ch422g_cs: false,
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
        Err(reason) => kprintln!("sdcard: {} (insert card & run 'svc call fs mount_sd')", reason),
    }

    // 7. MIPI-DSI panel + GT911 touch + GUI compositor (initialises PSRAM and registers
    //    the PSRAM heap, so keep it before Ethernet TCP/IP).
    #[cfg(feature = "has-display")]
    if let Some(profile) = board.display {
        kprintln!(
            "display: initialising {}x{} MIPI-DSI panel...",
            profile.width,
            profile.height
        );
        flush_console();

        let disp_res = drivers::display::Display::init(
            unsafe { PSRAM::steal() },
            unsafe { MIPI_DSI::steal() },
            unsafe { VDMA_CH0::steal() },
            profile,
        );
        report_service("display", "driver", "MIPI-DSI 1024x600", &disp_res);
        match disp_res {
            Ok(display) => {
                let touch: Option<Box<dyn drivers::TouchDevice>> = match board.touch {
                    Some(tcfg) => {
                        let t_res = drivers::touch::Touch::init(tcfg);
                        report_service("touch", "input", "GT911 I2C0", &t_res);
                        match t_res {
                            Ok(touch) => {
                                kprintln!(
                                    "touch: GT911 ready on I2C GPIO{}/GPIO{}",
                                    tcfg.sda,
                                    tcfg.scl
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
    }

    // 8. Wired RMII Ethernet (IP101GRI PHY on RJ45-equipped P4 boards).
    //    Brought up after Display/PSRAM so EMAC DMA never contends with PSRAM calibration
    //    and TCP socket buffers can allocate from the PSRAM heap.
    #[cfg(feature = "drv-eth-p4")]
    if let Some(eth_cfg) = board.ethernet {
        let eth_res = drivers::eth_p4::init(eth_cfg);
        report_service("eth", "net", "EMAC RMII IP101", &eth_res);
        match eth_res {
            Ok(info) => kprintln!(
                "eth: RMII MAC {:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X} (MDC={} MDIO={} PHY={:?})",
                info.mac[0],
                info.mac[1],
                info.mac[2],
                info.mac[3],
                info.mac[4],
                info.mac[5],
                eth_cfg.mdc,
                eth_cfg.mdio,
                info.phy_addr
            ),
            Err(reason) => kprintln!("eth: unavailable ({})", reason),
        }
    }

    flush_console();
}
