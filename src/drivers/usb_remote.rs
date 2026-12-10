//! USB Remote Control protocol over native `USB_DEVICE` (`UsbSerialJtag`) and USB-UART shell.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use esp_hal::Blocking;
use esp_hal::peripherals::USB_DEVICE;
use esp_hal::usb::usb_serial_jtag::UsbSerialJtag;

use crate::board::BOARD;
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
pub fn init(usb: USB_DEVICE<'static>) {
    let jtag = UsbSerialJtag::new(usb);
    STATS.with(|s| s.usb_ready = true);
    executor::spawn("usb-remote", usb_remote_task(jtag));
}

pub fn stats() -> (bool, u32) {
    STATS.with(|s| (s.usb_ready, s.rx_cmds))
}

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
        time::sleep_ms(if got_any { 5 } else { 20 }).await;
    }
}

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
        "FRAME" => {
            #[cfg(feature = "has-display")]
            {
                let mut rle: Vec<u8> = Vec::with_capacity(8192);
                let (w, h) = crate::gui::encode_frame_rle_rgb565(&mut rle);
                if w == 0 || h == 0 || rle.is_empty() {
                    return String::from("{\"ok\":false,\"err\":\"no frame\"}");
                }
                let mut out = String::with_capacity(32 + rle.len() * 4 / 3 + 8);
                let _ = write!(out, "FRAME565 {} {} ", w, h);
                encode_base64(&rle, &mut out);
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
                        return alloc::format!("{{\"ok\":true,\"screen\":\"{}\"}}", s.name());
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
                let ok = crate::gui::handle_external_key(crate::gui::components::KeyboardEvent::Backspace);
                alloc::format!("{{\"ok\":{}}}", ok)
            }
            #[cfg(not(feature = "has-display"))]
            String::from("{\"ok\":false}")
        }
        "KEY_ENTER" => {
            #[cfg(feature = "has-display")]
            {
                let ok = crate::gui::handle_external_key(crate::gui::components::KeyboardEvent::Submit);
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
    let up = time::millis();
    let cfg = crate::kernel::config::current();

    #[cfg(feature = "drv-wifi-s3")]
    let ip_str = match crate::drivers::net_s3::ip_addr() {
        Some(ip) => alloc::format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]),
        None => String::new(),
    };
    #[cfg(not(feature = "drv-wifi-s3"))]
    let ip_str = String::new();

    #[cfg(feature = "drv-audio-es8311")]
    let vol = crate::drivers::audio::info().map(|i| i.volume).unwrap_or(0);
    #[cfg(not(feature = "drv-audio-es8311"))]
    let vol = 0u8;

    #[cfg(feature = "has-display")]
    let bri = crate::gui::brightness();
    #[cfg(not(feature = "has-display"))]
    let bri = cfg.brightness;

    alloc::format!(
        "{{\"ok\":true,\"uptime_ms\":{},\"heap_used\":{},\"heap_total\":{},\"wifi\":{},\"ip\":\"{}\",\"ble\":{},\"disc\":{},\"theme\":{},\"accent\":{},\"bri\":{},\"vol\":{}}}",
        up,
        h.used,
        h.total,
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

fn encode_base64(input: &[u8], out: &mut String) {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TBL[((n >> 18) & 63) as usize] as char);
        out.push(TBL[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TBL[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TBL[(n & 63) as usize] as char } else { '=' });
    }
}
