//! Sandboxed host screen for dynamically installed `.app` packages (`EspPkg v1`).

use core::fmt::Write;

use crate::kernel::{heap, pkg, time};

use super::super::canvas::{Canvas, FmtBuf};
use super::super::components::{self, ButtonStyle, TextAlign, TextProps, TextStyle};
use super::super::screens::{FOOTER, MARGIN, top_bar_h};
use super::super::{Screen, set_screen, show_toast, theme};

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

    let mut y = top_bar_h(height) + if height < 240 { 8 } else { 22 };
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
                y += if height < 240 { 32 } else { 54 };
                header_drawn = true;
            }
            Some("C") => {
                if !header_drawn {
                    components::screen_header(canvas, MARGIN, y, fallback_title, "EspApp");
                    y += 54;
                    header_drawn = true;
                }
                let card_title = parts.next().unwrap_or("Info");
                let raw_body = parts.next().unwrap_or("");
                let mut body = FmtBuf::<96>::new();
                format_body(raw_body, vars, &mut body);
                let ch = if height < 240 { 44 } else { 62 };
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
                    y + if height < 240 { 22 } else { 32 },
                    body.as_str(),
                    TextProps {
                        align: TextAlign::Left,
                        ..TextProps::new(TextStyle::Body)
                    },
                );
                y += ch + 10;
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
        y += 54;
    }

    let btn_y = y.min(height - FOOTER - 44);
    for (idx, (label, action)) in btn_specs[..btn_count].iter().enumerate() {
        let rect = button_rect(idx, btn_count, width, btn_y);
        let style = if *action == "home" {
            ButtonStyle::Secondary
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

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let mut code = [0u8; pkg::MAX_CODE_SIZE];
    let Some((_, _, code_len, _)) = pkg::active_snapshot(&mut code) else {
        return;
    };
    let script = core::str::from_utf8(&code[..code_len]).unwrap_or("");

    let mut cur_y = top_bar_h(height) + if height < 240 { 8 } else { 22 };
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
                cur_y += if height < 240 { 32 } else { 54 };
                header_drawn = true;
            }
            Some("C") => {
                if !header_drawn {
                    cur_y += 54;
                    header_drawn = true;
                }
                let ch = if height < 240 { 44 } else { 62 };
                cur_y += ch + 10;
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
        cur_y += 54;
    }

    let btn_y = cur_y.min(height - FOOTER - 44);
    for (idx, action) in actions[..btn_count].iter().enumerate() {
        let rect = button_rect(idx, btn_count, width, btn_y);
        if components::hit_rect(x, y, rect, 4) {
            if *action == "home" {
                set_screen(Screen::Apps);
            } else if let Some(msg) = action.strip_prefix("toast:") {
                show_toast(msg);
            } else if let Some(spec) = action.strip_prefix("beep:") {
                #[cfg(feature = "drv-audio-es8311")]
                {
                    let mut p = spec.split(':');
                    let freq = p.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(880);
                    let ms = p.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(180);
                    let _ = crate::drivers::audio::play_tone(freq, ms);
                }
                #[cfg(not(feature = "drv-audio-es8311"))]
                let _ = spec;
            } else if let Some(msg) = pkg::exec_action(action) {
                show_toast(msg);
            }
            return;
        }
    }
}
