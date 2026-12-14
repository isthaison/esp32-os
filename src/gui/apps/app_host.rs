//! Generic sandboxed UI runtime for dynamically installed `.eapp` packages (`EspPkg v1`).
//!
//! `AppHost` is strictly a generic standard-UI layout & event container — it has
//! ZERO app-specific or hardware-specific logic. Each `.eapp` designs its own UI
//! using composable ESP32-OS Standard UI widgets (`H`, `C`/`CARD`, `STAT`, `CHIP`,
//! `BROW`, `VIEW`, `P`/`BAR`, `T`/`TOG`, `B`) and its own `ON|<event>|<steps>`
//! handlers, while hardware/OS capabilities live in independent providers under
//! [`super::super::providers`].

use core::fmt::Write;

use crate::kernel::pkg;

use super::super::canvas::{Canvas, FmtBuf};
use super::super::components::{self, ButtonStyle, TextAlign, TextProps, TextStyle};
use super::super::providers;
use super::super::screens::{FOOTER, MARGIN, top_bar_h};
use super::super::theme;
use super::super::{Screen, mark_dirty, set_screen, show_toast};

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
                    _ => {
                        if !providers::resolve_var(tag, out) {
                            let _ = write!(out, "{{{}}}", tag);
                        }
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

fn button_block_height(btn_count: usize, width: i32) -> i32 {
    if btn_count == 0 {
        return 0;
    }
    let cols = if width >= 640 && btn_count >= 3 {
        btn_count.min(4)
    } else {
        2.min(btn_count.max(1))
    };
    let rows = (btn_count + cols - 1) / cols;
    (rows as i32 * 40).max(40)
}

fn inline_row_rect(index: usize, total: usize, width: i32, y: i32, h: i32) -> (i32, i32, i32, i32) {
    let count = total.max(1) as i32;
    let gap = 8;
    let avail = width - 2 * MARGIN;
    let bw = (avail - gap * (count - 1)) / count;
    (MARGIN + index as i32 * (bw + gap), y, bw, h)
}

fn parse_btn_style(style_opt: Option<&str>, action: &str) -> ButtonStyle {
    match style_opt {
        Some("secondary") => ButtonStyle::Secondary,
        Some("danger") => ButtonStyle::Danger,
        Some("primary") => ButtonStyle::Primary,
        _ => {
            if action == "home" {
                ButtonStyle::Secondary
            } else if action == "power:reboot" {
                ButtonStyle::Danger
            } else {
                ButtonStyle::Primary
            }
        }
    }
}

fn view_height(height: i32, y: i32, pct_str: Option<&str>) -> i32 {
    let avail = (height - FOOTER - y - 16).max(80);
    if let Some(pct) = pct_str.and_then(|s| s.parse::<i32>().ok()) {
        ((avail * pct.clamp(20, 80)) / 100).clamp(72, 320)
    } else {
        (avail - 100).clamp(80, 260)
    }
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

    let mut y = top_bar_h(height) + if height < 240 { 6 } else { 18 };
    let mut header_drawn = false;
    let mut btn_specs: [(&str, &str); 8] = [("", ""); 8];
    let mut btn_count = 0usize;

    for line in script.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("ON|") {
            continue;
        }
        let mut parts = line.split('|');
        match parts.next() {
            Some("H") => {
                let t = parts.next().unwrap_or(fallback_title);
                let sub = parts.next().unwrap_or("Installed EspApp");
                components::screen_header(canvas, MARGIN, y, t, sub);
                y += if height < 240 { 30 } else { 50 };
                header_drawn = true;
            }
            Some("C" | "CARD") => {
                if !header_drawn {
                    components::screen_header(canvas, MARGIN, y, fallback_title, "EspApp");
                    y += 50;
                    header_drawn = true;
                }
                let card_title = parts.next().unwrap_or("Info");
                let raw_body = parts.next().unwrap_or("");
                let mut body = FmtBuf::<96>::new();
                format_body(raw_body, vars, &mut body);
                let ch = if height < 240 { 42 } else { 58 };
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
                    y + if height < 240 { 20 } else { 28 },
                    body.as_str(),
                    TextProps {
                        align: TextAlign::Left,
                        ..TextProps::new(TextStyle::Body)
                    },
                );
                y += ch + 8;
            }
            Some("STAT") => {
                let l1 = parts.next().unwrap_or("");
                let v1_raw = parts.next().unwrap_or("");
                let l2 = parts.next().unwrap_or("");
                let v2_raw = parts.next().unwrap_or("");
                let mut v1 = FmtBuf::<96>::new();
                let mut v2 = FmtBuf::<96>::new();
                format_body(v1_raw, vars, &mut v1);
                format_body(v2_raw, vars, &mut v2);
                let gap = 10;
                let cw = (width - 2 * MARGIN - gap) / 2;
                let ch = if height < 240 { 40 } else { 56 };
                components::card(canvas, MARGIN, y, cw, ch, l1, theme::accent(), false);
                canvas.text(MARGIN + 12, y + if height < 240 { 20 } else { 30 }, v1.as_str(), 1, theme::text());
                components::card(canvas, MARGIN + cw + gap, y, cw, ch, l2, theme::BLUE, false);
                canvas.text(MARGIN + cw + gap + 12, y + if height < 240 { 20 } else { 30 }, v2.as_str(), 1, theme::text());
                y += ch + 8;
            }
            Some("V" | "VIEW") => {
                let kind = parts.next().unwrap_or("");
                let vh = view_height(height, y, parts.next());
                if providers::draw_view(kind, canvas, (MARGIN, y, width - 2 * MARGIN, vh), frame.now_ms) {
                    y += vh + 8;
                }
            }
            Some("CHIP") => {
                // CHIP|Label1|act1|Label2|act2...
                let mut items: [(&str, &str); 4] = [("", ""); 4];
                let mut count = 0usize;
                while count < 4 {
                    let Some(lbl) = parts.next() else { break };
                    let act = parts.next().unwrap_or("");
                    items[count] = (lbl, act);
                    count += 1;
                }
                for (idx, (lbl, _)) in items[..count].iter().enumerate() {
                    let rect = inline_row_rect(idx, count, width, y, 30);
                    let pressed = components::is_pressed(frame.press_pos, rect, 4);
                    components::chip(canvas, rect, lbl, idx == 0, pressed);
                }
                y += 38;
            }
            Some("BROW") => {
                // BROW|Label1:act1[:style]|Label2:act2[:style]...
                let mut items: [(&str, &str, Option<&str>); 4] = [("", "", None); 4];
                let mut count = 0usize;
                while count < 4 {
                    let Some(token) = parts.next() else { break };
                    let mut sp = token.splitn(3, ':');
                    let lbl = sp.next().unwrap_or("OK");
                    let rest = sp.next().unwrap_or("");
                    // Support actions containing ':' (e.g. "Capture=cam:capture" or "Capture|cam:capture")
                    // Using '=' separator inside BROW: Label=action or Label=action=style
                    let (label, action, style) = if let Some((l, r)) = token.split_once('=') {
                        if let Some((a, s)) = r.rsplit_once('=') {
                            (l, a, Some(s))
                        } else {
                            (l, r, None)
                        }
                    } else {
                        (lbl, rest, sp.next())
                    };
                    items[count] = (label, action, style);
                    count += 1;
                }
                for (idx, (lbl, act, sty)) in items[..count].iter().enumerate() {
                    let rect = inline_row_rect(idx, count, width, y, 34);
                    let pressed = components::is_pressed(frame.press_pos, rect, 4);
                    components::button(canvas, rect, lbl, parse_btn_style(*sty, act), pressed);
                }
                y += 42;
            }
            Some("P" | "BAR") => {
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
            Some("T" | "TOG") => {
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
        y += 50;
    }

    if btn_count > 0 {
        let btn_y = y.min(height - FOOTER - button_block_height(btn_count, width) - 4);
        for (idx, (label, action)) in btn_specs[..btn_count].iter().enumerate() {
            let rect = button_rect(idx, btn_count, width, btn_y);
            components::button(
                canvas,
                rect,
                label,
                parse_btn_style(None, action),
                components::is_pressed(frame.press_pos, rect, 4),
            );
        }
    }
}

fn exec_single_step(step: &str) {
    let step = step.trim();
    if step.is_empty() {
        return;
    }
    if step == "home" {
        set_screen(Screen::Apps);
        return;
    }
    if let Some(msg) = step.strip_prefix("toast:") {
        show_toast(msg);
        return;
    }
    if let Some(toast) = providers::dispatch_action(step) {
        if let Some(msg) = toast {
            show_toast(msg);
        }
        return;
    }
    if let Some(msg) = pkg::exec_action(step) {
        show_toast(msg);
    }
}

/// Dispatch an action: first check per-app `ON|<name>|<step1>;<step2>`
/// handlers defined inside the `.eapp` itself, otherwise execute directly.
fn dispatch_action(script: &str, action: &str) {
    for line in script.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("ON|") {
            if let Some((ev, body)) = rest.split_once('|') {
                if ev == action {
                    for step in body.split(';') {
                        exec_single_step(step);
                    }
                    mark_dirty();
                    return;
                }
            }
        }
    }
    exec_single_step(action);
    mark_dirty();
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let mut code = [0u8; pkg::MAX_CODE_SIZE];
    let Some((_, _, code_len, _)) = pkg::active_snapshot(&mut code) else {
        return;
    };
    let script = core::str::from_utf8(&code[..code_len]).unwrap_or("");

    let mut cur_y = top_bar_h(height) + if height < 240 { 6 } else { 18 };
    let mut header_drawn = false;
    let mut actions: [&str; 8] = [""; 8];
    let mut btn_count = 0usize;

    for line in script.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("ON|") {
            continue;
        }
        let mut parts = line.split('|');
        match parts.next() {
            Some("H") => {
                cur_y += if height < 240 { 30 } else { 50 };
                header_drawn = true;
            }
            Some("C" | "CARD") => {
                if !header_drawn {
                    cur_y += 50;
                    header_drawn = true;
                }
                let ch = if height < 240 { 42 } else { 58 };
                cur_y += ch + 8;
            }
            Some("STAT") => {
                let ch = if height < 240 { 40 } else { 56 };
                cur_y += ch + 8;
            }
            Some("V" | "VIEW") => {
                let _kind = parts.next();
                let vh = view_height(height, cur_y, parts.next());
                cur_y += vh + 8;
            }
            Some("CHIP") => {
                let mut acts: [&str; 4] = [""; 4];
                let mut count = 0usize;
                while count < 4 {
                    let Some(_lbl) = parts.next() else { break };
                    acts[count] = parts.next().unwrap_or("");
                    count += 1;
                }
                for (idx, act) in acts[..count].iter().enumerate() {
                    let rect = inline_row_rect(idx, count, width, cur_y, 30);
                    if components::hit_rect(x, y, rect, 4) {
                        dispatch_action(script, act);
                        return;
                    }
                }
                cur_y += 38;
            }
            Some("BROW") => {
                let mut acts: [&str; 4] = [""; 4];
                let mut count = 0usize;
                while count < 4 {
                    let Some(token) = parts.next() else { break };
                    let action = if let Some((_, r)) = token.split_once('=') {
                        if let Some((a, _)) = r.rsplit_once('=') { a } else { r }
                    } else {
                        token.split(':').nth(1).unwrap_or("")
                    };
                    acts[count] = action;
                    count += 1;
                }
                for (idx, act) in acts[..count].iter().enumerate() {
                    let rect = inline_row_rect(idx, count, width, cur_y, 34);
                    if components::hit_rect(x, y, rect, 4) {
                        dispatch_action(script, act);
                        return;
                    }
                }
                cur_y += 42;
            }
            Some("P" | "BAR") => {
                cur_y += 32;
            }
            Some("T" | "TOG") => {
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
        cur_y += 50;
    }

    if btn_count > 0 {
        let btn_y = cur_y.min(height - FOOTER - button_block_height(btn_count, width) - 4);
        for (idx, action) in actions[..btn_count].iter().enumerate() {
            let rect = button_rect(idx, btn_count, width, btn_y);
            if components::hit_rect(x, y, rect, 4) {
                dispatch_action(script, action);
                return;
            }
        }
    }
}
