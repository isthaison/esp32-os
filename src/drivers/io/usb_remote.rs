//! USB Remote Control protocol over native `USB_DEVICE` (`UsbSerialJtag`) and USB-UART shell.

use alloc::string::String;
#[cfg(feature = "chip-esp32s3")]
use alloc::vec::Vec;
use core::fmt::Write;

#[cfg(feature = "chip-esp32s3")]
use esp_hal::Blocking;
#[cfg(feature = "chip-esp32s3")]
use esp_hal::peripherals::USB_DEVICE;
#[cfg(feature = "chip-esp32s3")]
use esp_hal::usb::usb_serial_jtag::UsbSerialJtag;

use crate::board::BOARD;
#[cfg(feature = "chip-esp32s3")]
use crate::kernel::executor;
use crate::kernel::heap;
use crate::kernel::sync::Mutex;
use crate::kernel::time;

struct RemoteStats {
    usb_ready: bool,
    rx_cmds: u32,
}

static STATS: Mutex<RemoteStats> = Mutex::new(RemoteStats {
    usb_ready: false,
    rx_cmds: 0,
});

/// Initialise the native USB-Serial-JTAG remote control task.
#[cfg(feature = "chip-esp32s3")]
pub fn init(usb: USB_DEVICE<'static>) {
    let jtag = UsbSerialJtag::new(usb);
    STATS.with(|s| s.usb_ready = true);
    executor::spawn("usb-remote", usb_remote_task(jtag));
}

#[cfg(feature = "chip-esp32s3")]
pub fn stats() -> (bool, u32) {
    STATS.with(|s| (s.usb_ready, s.rx_cmds))
}

#[cfg(feature = "chip-esp32s3")]
async fn usb_remote_task(mut jtag: UsbSerialJtag<'static, Blocking>) {
    let mut line: Vec<u8> = Vec::with_capacity(128);
    loop {
        let mut got_any = false;
        while let Ok(b) = jtag.read_byte() {
            got_any = true;
            if b == b'\r' || b == b'\n' {
                if !line.is_empty() {
                    if let Ok(cmd) = core::str::from_utf8(&line) {
                        let resp = handle_command(cmd.trim());
                        write_jtag(&mut jtag, resp.as_bytes());
                        write_jtag(&mut jtag, b"\r\n");
                    }
                    line.clear();
                }
            } else if line.len() < 240 {
                line.push(b);
            }
        }
        time::sleep_ms(if got_any { 2 } else { 5 }).await;
    }
}

#[cfg(feature = "chip-esp32s3")]
fn write_jtag(jtag: &mut UsbSerialJtag<'static, Blocking>, data: &[u8]) {
    for &b in data {
        let mut spins = 0u32;
        while jtag.write_byte_nb(b).is_err() {
            let _ = jtag.flush_tx_nb();
            spins += 1;
            if spins > 2000 {
                break;
            }
        }
    }
    let _ = jtag.flush_tx_nb();
}

/// Execute a remote control command and return a JSON response line.
pub fn handle_command(line: &str) -> String {
    STATS.with(|s| s.rx_cmds = s.rx_cmds.wrapping_add(1));

    let mut parts = line.split_whitespace();
    let Some(cmd) = parts.next() else {
        return String::from("{\"ok\":false,\"err\":\"empty\"}");
    };

    match cmd.to_ascii_uppercase().as_str() {
        "PING" => {
            let mut out = String::new();
            let _ = write!(
                out,
                "{{\"ok\":true,\"os\":\"esp32-os\",\"board\":\"{}\",\"chip\":\"{}\"}}",
                BOARD.short_name, BOARD.chip
            );
            out
        }
        "STATE" | "STATUS" => build_state_json(),
        "FRAME_FAST" => {
            #[cfg(feature = "has-display")]
            {
                let mut out = String::new();
                out.push_str("                                ");
                let (w, h) = crate::gui::encode_frame_rle_base64_rgb332_fast(&mut out);
                if w == 0 || h == 0 || out.len() <= 32 {
                    return String::from("{\"ok\":false,\"err\":\"no frame\"}");
                }
                let header = alloc::format!("FRAME332 {} {} ", w, h);
                out.replace_range(..32, &header);
                out
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false,\"err\":\"no display\"}")
        }
        "FRAME" => {
            #[cfg(feature = "has-display")]
            {
                let mut out = String::new();
                out.push_str("                                ");
                let (w, h) = crate::gui::encode_frame_rle_base64_rgb565(&mut out);
                if w == 0 || h == 0 || out.len() <= 32 {
                    return String::from("{\"ok\":false,\"err\":\"no frame\"}");
                }
                let header = alloc::format!("FRAME565 {} {} ", w, h);
                out.replace_range(..32, &header);
                out
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false,\"err\":\"no display\"}")
        }
        "SCREEN" => {
            #[cfg(feature = "has-display")]
            {
                if let Some(arg) = parts.next() {
                    if let Some(s) = crate::gui::Screen::from_arg(arg) {
                        crate::gui::set_screen(s);
                        let (buf, len) = crate::kernel::pkg::active_id();
                        let app = core::str::from_utf8(&buf[..len]).unwrap_or(s.name());
                        return alloc::format!(
                            "{{\"ok\":true,\"screen\":\"{}\",\"app\":\"{}\"}}",
                            s.name(),
                            app
                        );
                    }
                }
                String::from("{\"ok\":false,\"err\":\"invalid screen\"}")
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false,\"err\":\"no display\"}")
        }
        "TAP" => {
            #[cfg(feature = "has-display")]
            {
                let x = parts.next().and_then(|s| s.parse::<u16>().ok());
                let y = parts.next().and_then(|s| s.parse::<u16>().ok());
                if let (Some(x), Some(y)) = (x, y) {
                    let acted = crate::gui::inject_tap(x, y);
                    return alloc::format!("{{\"ok\":true,\"acted\":{}}}", acted);
                }
                String::from("{\"ok\":false,\"err\":\"usage: TAP <x> <y>\"}")
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false,\"err\":\"no display\"}")
        }
        "SWIPE" => {
            #[cfg(feature = "has-display")]
            {
                let x0 = parts.next().and_then(|s| s.parse::<u16>().ok());
                let y0 = parts.next().and_then(|s| s.parse::<u16>().ok());
                let x1 = parts.next().and_then(|s| s.parse::<u16>().ok());
                let y1 = parts.next().and_then(|s| s.parse::<u16>().ok());
                if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (x0, y0, x1, y1) {
                    let acted = crate::gui::inject_swipe(x0, y0, x1, y1);
                    return alloc::format!("{{\"ok\":true,\"acted\":{}}}", acted);
                }
                String::from("{\"ok\":false,\"err\":\"usage: SWIPE <x0> <y0> <x1> <y1>\"}")
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false,\"err\":\"no display\"}")
        }
        "KEY" => {
            #[cfg(feature = "has-display")]
            {
                let rest = line.splitn(2, ' ').nth(1).unwrap_or("");
                let ok = crate::gui::type_external_text(rest);
                alloc::format!("{{\"ok\":{}}}", ok)
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false,\"err\":\"no display\"}")
        }
        "KEY_BS" => {
            #[cfg(feature = "has-display")]
            {
                let ok = crate::gui::handle_external_key(
                    crate::gui::components::KeyboardEvent::Backspace,
                );
                alloc::format!("{{\"ok\":{}}}", ok)
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false}")
        }
        "KEY_ENTER" => {
            #[cfg(feature = "has-display")]
            {
                let ok =
                    crate::gui::handle_external_key(crate::gui::components::KeyboardEvent::Submit);
                alloc::format!("{{\"ok\":{}}}", ok)
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false}")
        }
        "KEY_ESC" => {
            #[cfg(feature = "has-display")]
            {
                let ok = crate::gui::cancel_external_input();
                alloc::format!("{{\"ok\":{}}}", ok)
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false}")
        }
        "BRI" | "BRIGHTNESS" => {
            #[cfg(feature = "has-display")]
            {
                if let Some(v) = parts.next().and_then(|s| s.parse::<u8>().ok()) {
                    let applied = crate::gui::set_brightness(v);
                    return alloc::format!("{{\"ok\":true,\"brightness\":{}}}", applied);
                }
                String::from("{\"ok\":false,\"err\":\"usage: BRI <10-100>\"}")
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false}")
        }
        "VOL" | "VOLUME" => {
            #[cfg(feature = "drv-audio-es8311")]
            {
                if let Some(v) = parts.next().and_then(|s| s.parse::<u8>().ok()) {
                    let ok = crate::drivers::audio::set_volume(v.min(100)).is_ok();
                    return alloc::format!("{{\"ok\":{},\"volume\":{}}}", ok, v.min(100));
                }
                String::from("{\"ok\":false,\"err\":\"usage: VOL <0-100>\"}")
            }
            #[cfg(not(feature = "drv-audio-es8311"))]
            String::from("{\"ok\":false,\"err\":\"no audio\"}")
        }
        "BEEP" => {
            #[cfg(feature = "drv-audio-es8311")]
            {
                let ok = crate::drivers::audio::play_tone(880, 120).is_ok();
                alloc::format!("{{\"ok\":{}}}", ok)
            }
            #[cfg(not(feature = "drv-audio-es8311"))]
            String::from("{\"ok\":false}")
        }
        "THEME" => {
            #[cfg(feature = "has-display")]
            {
                use crate::gui::theme::{self, AccentPreset, ThemeMode};
                let mode_arg = parts.next().unwrap_or("dark");
                let mode = if mode_arg.eq_ignore_ascii_case("light") {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                };
                theme::set_mode(mode);
                if let Some(acc) = parts.next() {
                    let preset = match acc.to_ascii_lowercase().as_str() {
                        "blue" => AccentPreset::Blue,
                        "violet" => AccentPreset::Violet,
                        "green" => AccentPreset::Green,
                        "amber" => AccentPreset::Amber,
                        _ => AccentPreset::Teal,
                    };
                    theme::set_accent(preset);
                }
                crate::kernel::config::set_theme(mode as u8, theme::accent_preset() as u8);
                crate::gui::mark_dirty();
                alloc::format!(
                    "{{\"ok\":true,\"theme\":{},\"accent\":{}}}",
                    mode as u8,
                    theme::accent_preset() as u8
                )
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false}")
        }
        "REBOOT" => {
            crate::platform::reboot();
        }
        "LANG" => {
            #[cfg(feature = "has-display")]
            {
                use crate::gui::i18n::{self, Language};
                let l = match parts.next().unwrap_or("en").to_ascii_lowercase().as_str() {
                    "vi" => Language::Vi,
                    "zh" => Language::Zh,
                    _ => Language::En,
                };
                i18n::set_lang(l);
                crate::kernel::config::set_lang(l as u8);
                crate::gui::mark_dirty();
                alloc::format!("{{\"ok\":true,\"lang\":{}}}", l as u8)
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false}")
        }
        _ => String::from("{\"ok\":false,\"err\":\"unknown cmd\"}"),
    }
}

fn build_state_json() -> String {
    let h = heap::stats();
    let heap_pct = if h.total == 0 { 0 } else { (h.used * 100) / h.total };
    let up = time::millis();
    let cfg = crate::kernel::config::current();
    let (app_buf, app_len) = crate::kernel::pkg::active_id();
    let active_app = core::str::from_utf8(&app_buf[..app_len]).unwrap_or("launcher");

    #[cfg(feature = "drv-net-c6")]
    let ip_opt = crate::drivers::net_c6::ip_addr();
    #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
    let ip_opt = crate::drivers::net_s3::ip_addr();
    #[cfg(not(any(feature = "drv-net-c6", feature = "drv-wifi-s3")))]
    let ip_opt: Option<[u8; 4]> = None;

    let ip_str = match ip_opt {
        Some(ip) => alloc::format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]),
        None => String::new(),
    };

    #[cfg(feature = "drv-audio-es8311")]
    let vol = crate::drivers::audio::info().map(|i| i.volume).unwrap_or(0);
    #[cfg(not(feature = "drv-audio-es8311"))]
    let vol = 0u8;

    #[cfg(feature = "has-display")]
    let (bri, draw_ms, touch_ready) = (
        crate::gui::brightness(),
        crate::gui::last_draw_ms(),
        crate::gui::touch_debug().0,
    );
    #[cfg(not(feature = "has-display"))]
    let (bri, draw_ms, touch_ready) = (cfg.brightness, 0u32, false);

    alloc::format!(
        "{{\"ok\":true,\"board\":\"{}\",\"chip\":\"{}\",\"app\":\"{}\",\"uptime_ms\":{},\"heap_used\":{},\"heap_total\":{},\"heap_pct\":{},\"draw_ms\":{},\"touch_ready\":{},\"wifi\":{},\"ip\":\"{}\",\"ble\":{},\"disc\":{},\"theme\":{},\"accent\":{},\"bri\":{},\"vol\":{}}}",
        BOARD.short_name,
        BOARD.chip,
        active_app,
        up,
        h.used,
        h.total,
        heap_pct,
        draw_ms,
        touch_ready,
        cfg.wifi_enabled != 0,
        ip_str,
        cfg.ble_enabled != 0,
        cfg.ble_discoverable != 0,
        cfg.theme_mode,
        cfg.accent,
        bri,
        vol
    )
}
