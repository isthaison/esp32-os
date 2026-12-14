//! Sandboxed host screen for dynamically installed `.eapp` packages (`EspPkg v1`).
//!
//! Provides standard UI widgets (`H`, `C`, `P`, `T`, `V|camera`, `B`) plus safe
//! OS capability bridges (`cam:*`, `sys:*`, `beep:*`, `toast:*`) so Camera,
//! Settings sub-apps, Alarm, and community apps run dynamically from Flash `/apps`
//! without being compiled into firmware.

use core::fmt::Write;

use crate::drivers::camera::{self, CameraFilter};
use crate::kernel::{config, heap, pkg, time};

use super::super::canvas::{Canvas, FmtBuf};
use super::super::components::{self, ButtonStyle, TextAlign, TextProps, TextStyle};
use super::super::i18n::{self, Language};
use super::super::screens::{FOOTER, MARGIN, top_bar_h};
use super::super::theme::{self, AccentPreset, ThemeMode};
use super::super::{Screen, brightness, mark_dirty, set_brightness, set_screen, show_toast};

fn format_body(raw: &str, vars: [i32; 4], out: &mut FmtBuf<96>) {
    let mut rest = raw;
    while !rest.is_empty() {
        if let Some(pos) = rest.find('{') {
            let _ = out.write_str(&rest[..pos]);
            let after = &rest[pos + 1..];
            if let Some(end) = after.find('}') {
                let tag = &after[..end];
                match tag {
                    "var0" => {
                        let _ = write!(out, "{}", vars[0]);
                    }
                    "var1" => {
                        let _ = write!(out, "{}", vars[1]);
                    }
                    "uptime" => {
                        let _ = write!(out, "{}", time::seconds());
                    }
                    "board" => {
                        let _ = out.write_str(crate::board::BOARD.short_name);
                    }
                    "heap" => {
                        let st = heap::stats();
                        let _ = write!(out, "{} / {} B", st.used, st.total);
                    }
                    "clock" => {
                        if let Some((h, m, s)) = time::wall_hms() {
                            time::format_clock(out, h, m, Some(s));
                        } else {
                            let s = time::seconds();
                            let _ = write!(out, "{:02}:{:02}:{:02}", (s / 3600) % 24, (s / 60) % 60, s % 60);
                        }
                    }
                    "tz" => {
                        let _ = write!(out, "UTC{:+}", time::tz_offset_hours());
                    }
                    "24h" => {
                        let _ = out.write_str(if time::use_24h() { "24H" } else { "12H" });
                    }
                    "theme" => {
                        let mode = match theme::mode() {
                            ThemeMode::Dark => "Dark",
                            ThemeMode::Light => "Light",
                        };
                        let _ = out.write_str(mode);
                    }
                    "brightness" => {
                        let _ = write!(out, "{}%", brightness());
                    }
                    "lang" => {
                        let code = match i18n::lang() {
                            Language::En => "English (EN)",
                            Language::Vi => "Tieng Viet (VI)",
                            Language::Zh => "Zhongwen (ZH)",
                        };
                        let _ = out.write_str(code);
                    }
                    "battery" => {
                        let st = crate::drivers::power::status();
                        let _ = write!(
                            out,
                            "{}% ({})",
                            st.battery_pct,
                            if st.charging { "Charging" } else { "Battery/USB" }
                        );
                    }
                    "cam" => {
                        let info = camera::info();
                        let f = match info.filter {
                            CameraFilter::Normal => "Normal",
                            CameraFilter::Mono => "Mono",
                            CameraFilter::Warm => "Warm",
                            CameraFilter::Cool => "Cool",
                        };
                        let _ = write!(
                            out,
                            "{} | {} | {} | EV{:+} | #{}",
                            info.sensor_name,
                            f,
                            if info.zoom_2x { "2x" } else { "1x" },
                            info.exposure,
                            info.photos_taken
                        );
                    }
                    "ip" => {
                        #[cfg(feature = "drv-net-c6")]
                        let ip = crate::drivers::net_c6::ip_addr();
                        #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                        let ip = crate::drivers::net_s3::ip_addr();
                        #[cfg(not(any(feature = "drv-net-c6", feature = "drv-wifi-s3")))]
                        let ip: Option<[u8; 4]> = None;
                        if let Some([a, b, c, d]) = ip {
                            let _ = write!(out, "{}.{}.{}.{}", a, b, c, d);
                        } else {
                            let _ = out.write_str("offline");
                        }
                    }
                    _ => {
                        let _ = write!(out, "{{{}}}", tag);
                    }
                }
                rest = &after[end + 1..];
                continue;
            }
        }
        let _ = out.write_str(rest);
        break;
    }
}

fn draw_camera_viewfinder(canvas: &mut Canvas, rect: (i32, i32, i32, i32), now_ms: u64) {
    let info = camera::info();
    let (vx, vy, vw, vh) = rect;

    #[cfg(feature = "drv-camera-p4")]
    if info.hw_ready {
        if let Ok(raw) = crate::drivers::cam_csi::capture_raw8() {
            let dst_w = (vw - 4).max(1) as usize;
            let dst_h = (vh - 4).max(1) as usize;
            let src_w = crate::drivers::cam_csi::WIDTH as usize;
            let src_h = crate::drivers::cam_csi::HEIGHT as usize;
            let ev_shift = (info.exposure as i32) * 18;
            let (x_off, y_off, span_w, span_h) = if info.zoom_2x {
                (src_w / 4, src_h / 4, src_w / 2, src_h / 2)
            } else {
                (0, 0, src_w, src_h)
            };
            for dy in (0..dst_h).step_by(2) {
                let sy = (y_off + (dy * span_h) / dst_h).min(src_h - 2) & !1;
                let row0 = sy * src_w;
                let row1 = (sy + 1) * src_w;
                let bh = if dy + 1 < dst_h { 2 } else { 1 };
                for dx in (0..dst_w).step_by(2) {
                    let sx = (x_off + (dx * span_w) / dst_w).min(src_w - 2) & !1;
                    let b0 = raw[row0 + sx] as i32;
                    let g0 = raw[row0 + sx + 1] as i32;
                    let g1 = raw[row1 + sx] as i32;
                    let r0 = raw[row1 + sx + 1] as i32;
                    let mut r = r0 + ev_shift;
                    let mut g = ((g0 + g1) >> 1) + ev_shift;
                    let mut b = b0 + ev_shift;
                    match info.filter {
                        CameraFilter::Normal => {}
                        CameraFilter::Mono => {
                            let l = (r + g + b) / 3;
                            r = l;
                            g = l;
                            b = l;
                        }
                        CameraFilter::Warm => {
                            r += 24;
                            g += 8;
                            b -= 12;
                        }
                        CameraFilter::Cool => {
                            r -= 12;
                            b += 24;
                        }
                    }
                    let col = theme::rgb(
                        r.clamp(0, 255) as u8,
                        g.clamp(0, 255) as u8,
                        b.clamp(0, 255) as u8,
                    );
                    let bw = if dx + 1 < dst_w { 2 } else { 1 };
                    canvas.fill_rect(vx + 2 + dx as i32, vy + 2 + dy as i32, bw, bh, col);
                }
            }
            canvas.round_rect_stroke(vx, vy, vw, vh, 10, theme::border());
            return;
        }
    }

    // Synthetic live viewfinder fallback for boards without CSI hardware
    let ev_shift = (info.exposure as i32) * 18;
    let bands = 10;
    let band_h = (vh / bands).max(1);
    let phase = ((now_ms / 180) % 24) as i32;
    for b in 0..bands {
        let r = (24 + b * 6 + ev_shift).clamp(0, 255) as u8;
        let g = (34 + b * 8 + ev_shift).clamp(0, 255) as u8;
        let bl = (52 + b * 10 + ev_shift).clamp(0, 255) as u8;
        let y0 = vy + b * band_h;
        let bh = if b == bands - 1 { vy + vh - y0 } else { band_h };
        canvas.fill_rect(vx + 2, y0, vw - 4, bh, theme::rgb(r, g, bl));
    }
    let scan_y = vy + 16 + ((phase * (vh - 32).max(1)) / 24);
    canvas.hline(vx + 10, scan_y, vw - 20, theme::accent());
    canvas.round_rect_stroke(vx, vy, vw, vh, 10, theme::border());
}

fn button_rect(index: usize, total: usize, width: i32, y: i32) -> (i32, i32, i32, i32) {
    let cols = if width >= 640 && total >= 3 {
        total.min(4)
    } else {
        2.min(total.max(1))
    };
    let gap = 10;
    let avail = width - 2 * MARGIN;
    let bw = (avail - gap * (cols as i32 - 1)) / cols as i32;
    let col = (index % cols) as i32;
    let row = (index / cols) as i32;
    (MARGIN + col * (bw + gap), y + row * 40, bw, 32)
}

pub fn draw(canvas: &mut Canvas, frame: &super::super::screens::Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let mut code = [0u8; pkg::MAX_CODE_SIZE];
    let Some((title_buf, title_len, code_len, vars)) = pkg::active_snapshot(&mut code) else {
        components::screen_header(
            canvas,
            MARGIN,
            top_bar_h(height) + 20,
            "App Host",
            "No installed app active",
        );
        return;
    };

    let fallback_title = core::str::from_utf8(&title_buf[..title_len.min(pkg::MAX_TITLE_LEN)])
        .unwrap_or("App");
    let script = core::str::from_utf8(&code[..code_len]).unwrap_or("");

    let mut y = top_bar_h(height) + if height < 240 { 8 } else { 20 };
    let mut header_drawn = false;
    let mut btn_specs: [(&str, &str); 8] = [("", ""); 8];
    let mut btn_count = 0usize;

    for line in script.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split('|');
        match parts.next() {
            Some("H") => {
                let t = parts.next().unwrap_or(fallback_title);
                let sub = parts.next().unwrap_or("Installed EspApp");
                components::screen_header(canvas, MARGIN, y, t, sub);
                y += if height < 240 { 32 } else { 52 };
                header_drawn = true;
            }
            Some("C") => {
                if !header_drawn {
                    components::screen_header(canvas, MARGIN, y, fallback_title, "EspApp");
                    y += 52;
                    header_drawn = true;
                }
                let card_title = parts.next().unwrap_or("Info");
                let raw_body = parts.next().unwrap_or("");
                let mut body = FmtBuf::<96>::new();
                format_body(raw_body, vars, &mut body);
                let ch = if height < 240 { 44 } else { 60 };
                components::card(
                    canvas,
                    MARGIN,
                    y,
                    width - 2 * MARGIN,
                    ch,
                    card_title,
                    theme::accent(),
                    false,
                );
                components::text(
                    canvas,
                    MARGIN + 16,
                    y + if height < 240 { 22 } else { 30 },
                    body.as_str(),
                    TextProps {
                        align: TextAlign::Left,
                        ..TextProps::new(TextStyle::Body)
                    },
                );
                y += ch + 8;
            }
            Some("V") => {
                let kind = parts.next().unwrap_or("camera");
                if kind == "camera" {
                    let vh = (height - FOOTER - y - 110).clamp(80, 280);
                    draw_camera_viewfinder(canvas, (MARGIN, y, width - 2 * MARGIN, vh), frame.now_ms);
                    y += vh + 10;
                }
            }
            Some("P") => {
                let label = parts.next().unwrap_or("Progress");
                let var_idx = parts.next().and_then(|s| s.parse::<usize>().ok()).unwrap_or(0).min(3);
                let max_val = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(100).max(1);
                let val = vars[var_idx].clamp(0, max_val);
                let bar_w = width - 2 * MARGIN;
                canvas.text(MARGIN, y, label, 1, theme::text_dim());
                let track_y = y + 12;
                canvas.round_rect(MARGIN, track_y, bar_w, 12, 6, theme::surface_hi());
                let fill_w = (bar_w * val / max_val).clamp(0, bar_w);
                if fill_w > 0 {
                    canvas.round_rect(MARGIN, track_y, fill_w, 12, 6, theme::accent());
                }
                y += 32;
            }
            Some("T") => {
                let label = parts.next().unwrap_or("Switch");
                let var_idx = parts.next().and_then(|s| s.parse::<usize>().ok()).unwrap_or(0).min(3);
                let on = vars[var_idx] != 0;
                let row_w = width - 2 * MARGIN;
                canvas.round_rect(MARGIN, y, row_w, 34, 8, theme::surface_hi());
                canvas.text(MARGIN + 12, y + 13, label, 1, theme::text());
                let sw_rect = (MARGIN + row_w - 58, y + 6, 46, 22);
                components::toggle_switch(
                    canvas,
                    sw_rect,
                    on,
                    components::is_pressed(frame.press_pos, sw_rect, 4),
                );
                y += 42;
            }
            Some("B") => {
                if btn_count < btn_specs.len() {
                    let label = parts.next().unwrap_or("OK");
                    let action = parts.next().unwrap_or("");
                    btn_specs[btn_count] = (label, action);
                    btn_count += 1;
                }
            }
            _ => {}
        }
    }

    if !header_drawn {
        components::screen_header(canvas, MARGIN, y, fallback_title, "EspApp");
        y += 52;
    }

    let rows = if btn_count == 0 {
        0
    } else {
        let cols = if width >= 640 && btn_count >= 3 {
            btn_count.min(4)
        } else {
            2.min(btn_count.max(1))
        };
        (btn_count + cols - 1) / cols
    };
    let btn_block_h = (rows as i32 * 40).max(40);
    let btn_y = y.min(height - FOOTER - btn_block_h - 4);
    for (idx, (label, action)) in btn_specs[..btn_count].iter().enumerate() {
        let rect = button_rect(idx, btn_count, width, btn_y);
        let style = if *action == "home" {
            ButtonStyle::Secondary
        } else if *action == "sys:reboot" {
            ButtonStyle::Danger
        } else {
            ButtonStyle::Primary
        };
        components::button(
            canvas,
            rect,
            label,
            style,
            components::is_pressed(frame.press_pos, rect, 4),
        );
    }
}

fn dispatch_action(action: &str) {
    if action == "home" {
        set_screen(Screen::Apps);
        return;
    }
    if let Some(msg) = action.strip_prefix("toast:") {
        show_toast(msg);
        return;
    }
    if let Some(spec) = action.strip_prefix("beep:") {
        #[cfg(feature = "drv-audio-es8311")]
        {
            let mut p = spec.split(':');
            let freq = p.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(880);
            let ms = p.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(180);
            let _ = crate::drivers::audio::play_tone(freq, ms);
        }
        #[cfg(not(feature = "drv-audio-es8311"))]
        let _ = spec;
        return;
    }
    match action {
        "cam:capture" => {
            let n = camera::capture_photo();
            let mut msg = FmtBuf::<28>::new();
            let _ = write!(msg, "Captured photo #{}", n);
            show_toast(msg.as_str());
        }
        "cam:filter" => {
            let _ = camera::cycle_filter();
            show_toast("Camera filter cycled");
        }
        "cam:zoom" => {
            let z = camera::toggle_zoom();
            show_toast(if z { "Zoom 2x" } else { "Zoom 1x" });
        }
        "cam:ev+" => {
            let _ = camera::adjust_exposure(1);
            show_toast("Exposure +");
        }
        "cam:ev-" => {
            let _ = camera::adjust_exposure(-1);
            show_toast("Exposure -");
        }
        "sys:theme" => {
            let next = match theme::mode() {
                ThemeMode::Dark => ThemeMode::Light,
                ThemeMode::Light => ThemeMode::Dark,
            };
            theme::set_mode(next);
            let cfg = config::current();
            config::set_theme(if matches!(next, ThemeMode::Dark) { 0 } else { 1 }, cfg.accent);
            show_toast("Theme updated");
        }
        "sys:accent" => {
            let next = match theme::accent_preset() {
                AccentPreset::Teal => AccentPreset::Blue,
                AccentPreset::Blue => AccentPreset::Violet,
                AccentPreset::Violet => AccentPreset::Green,
                AccentPreset::Green => AccentPreset::Amber,
                AccentPreset::Amber => AccentPreset::Teal,
            };
            theme::set_accent(next);
            let cfg = config::current();
            config::set_theme(cfg.theme_mode, next as u8);
            show_toast("Accent updated");
        }
        "sys:bright+" => {
            let b = set_brightness(brightness().saturating_add(15));
            let mut msg = FmtBuf::<24>::new();
            let _ = write!(msg, "Brightness {}%", b);
            show_toast(msg.as_str());
        }
        "sys:bright-" => {
            let b = set_brightness(brightness().saturating_sub(15));
            let mut msg = FmtBuf::<24>::new();
            let _ = write!(msg, "Brightness {}%", b);
            show_toast(msg.as_str());
        }
        "sys:lang:en" => {
            i18n::set_lang(Language::En);
            config::set_lang(0);
            show_toast("Language: English");
        }
        "sys:lang:vi" => {
            i18n::set_lang(Language::Vi);
            config::set_lang(1);
            show_toast("Language: Tieng Viet");
        }
        "sys:lang:zh" => {
            i18n::set_lang(Language::Zh);
            config::set_lang(2);
            show_toast("Language: Zhongwen");
        }
        "sys:tz+" => {
            let tz = (time::tz_offset_hours() + 1).clamp(-12, 14);
            time::set_tz_offset_hours(tz);
            config::set_clock_prefs(tz, time::use_24h());
            show_toast("Timezone +1h");
        }
        "sys:tz-" => {
            let tz = (time::tz_offset_hours() - 1).clamp(-12, 14);
            time::set_tz_offset_hours(tz);
            config::set_clock_prefs(tz, time::use_24h());
            show_toast("Timezone -1h");
        }
        "sys:24h" => {
            let next = !time::use_24h();
            time::set_use_24h(next);
            config::set_clock_prefs(time::tz_offset_hours(), next);
            show_toast(if next { "24-hour clock" } else { "12-hour clock" });
        }
        "sys:reboot" => {
            show_toast("Rebooting...");
            crate::platform::reboot();
        }
        _ => {
            if let Some(msg) = pkg::exec_action(action) {
                show_toast(msg);
            }
        }
    }
    mark_dirty();
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let mut code = [0u8; pkg::MAX_CODE_SIZE];
    let Some((_, _, code_len, _)) = pkg::active_snapshot(&mut code) else {
        return;
    };
    let script = core::str::from_utf8(&code[..code_len]).unwrap_or("");

    let mut cur_y = top_bar_h(height) + if height < 240 { 8 } else { 20 };
    let mut header_drawn = false;
    let mut actions: [&str; 8] = [""; 8];
    let mut btn_count = 0usize;

    for line in script.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split('|');
        match parts.next() {
            Some("H") => {
                cur_y += if height < 240 { 32 } else { 52 };
                header_drawn = true;
            }
            Some("C") => {
                if !header_drawn {
                    cur_y += 52;
                    header_drawn = true;
                }
                let ch = if height < 240 { 44 } else { 60 };
                cur_y += ch + 8;
            }
            Some("V") => {
                let kind = parts.next().unwrap_or("camera");
                if kind == "camera" {
                    let vh = (height - FOOTER - cur_y - 110).clamp(80, 280);
                    cur_y += vh + 10;
                }
            }
            Some("P") => {
                cur_y += 32;
            }
            Some("T") => {
                let _label = parts.next();
                let var_idx = parts.next().and_then(|s| s.parse::<usize>().ok()).unwrap_or(0).min(3);
                let row_w = width - 2 * MARGIN;
                let row_rect = (MARGIN, cur_y, row_w, 34);
                if components::hit_rect(x, y, row_rect, 4) {
                    let act = if var_idx == 1 { "toggle1" } else { "toggle0" };
                    let _ = pkg::exec_action(act);
                    mark_dirty();
                    return;
                }
                cur_y += 42;
            }
            Some("B") => {
                if btn_count < actions.len() {
                    let _label = parts.next();
                    actions[btn_count] = parts.next().unwrap_or("");
                    btn_count += 1;
                }
            }
            _ => {}
        }
    }
    if !header_drawn {
        cur_y += 52;
    }

    let rows = if btn_count == 0 {
        0
    } else {
        let cols = if width >= 640 && btn_count >= 3 {
            btn_count.min(4)
        } else {
            2.min(btn_count.max(1))
        };
        (btn_count + cols - 1) / cols
    };
    let btn_block_h = (rows as i32 * 40).max(40);
    let btn_y = cur_y.min(height - FOOTER - btn_block_h - 4);
    for (idx, action) in actions[..btn_count].iter().enumerate() {
        let rect = button_rect(idx, btn_count, width, btn_y);
        if components::hit_rect(x, y, rect, 4) {
            dispatch_action(action);
            return;
        }
    }
}
