//! Control Center app: audio volume, test beep, console log clear & reboot.

use core::fmt::Write;

use crate::board::BOARD;
use crate::kernel::time;

use super::super::canvas::{Canvas, FmtBuf};
use super::super::components::{self, ButtonStyle};
use super::super::icons::{self, Icon};
use super::super::log;
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::{STATE, in_rect, show_toast};

pub struct Layout {
    pub vol_slider: (i32, i32, i32, i32),
    pub vol_down: (i32, i32, i32, i32),
    pub vol_up: (i32, i32, i32, i32),
    pub beep: (i32, i32, i32, i32),
    pub bright_slider: (i32, i32, i32, i32),
    pub bright_down: (i32, i32, i32, i32),
    pub bright_up: (i32, i32, i32, i32),
    pub clear_log: (i32, i32, i32, i32),
    pub reboot: (i32, i32, i32, i32),
}

pub fn geometry(width: i32, height: i32) -> Layout {
    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 6;
        let avail_h = (height - FOOTER - top - 4).max(90);
        let gap = 8;
        let lw = (width - 2 * MARGIN - gap) / 2;
        let rx = MARGIN + lw + gap;
        let rw = width - 2 * MARGIN - gap - lw;
        let bw3 = (lw - 18) / 3;
        let bw2 = (rw - 16) / 2;
        return Layout {
            vol_slider: (MARGIN + 8, top + 28, lw - 16, 20),
            vol_down: (MARGIN + 6, top + 58, bw3, 28),
            vol_up: (MARGIN + 9 + bw3, top + 58, bw3, 28),
            beep: (MARGIN + 12 + 2 * bw3, top + 58, bw3, 28),
            bright_slider: (rx + 8, top + 28, rw - 16, 20),
            bright_down: (rx + 6, top + 54, bw2, 24),
            bright_up: (rx + 10 + bw2, top + 54, bw2, 24),
            clear_log: (rx + 6, top + avail_h - 28, bw2, 24),
            reboot: (rx + 10 + bw2, top + avail_h - 28, bw2, 24),
        };
    }

    let narrow = width < 640;
    let title_y = super::super::screens::top_bar_h(height) + if narrow { 12 } else { 24 };
    let y0 = title_y + if narrow { 40 } else { 58 };
    let avail_w = width - 2 * MARGIN;
    let avail_h = (height - FOOTER - 10 - y0).max(160);
    let audio_h = (avail_h * 44 / 100).clamp(84, 116);
    let btn_h = if audio_h >= 100 { 34 } else { 26 };
    let btn_y = y0 + audio_h - btn_h - 8;
    let btn_w = (avail_w - 48) / 3;
    let sys_y = y0 + audio_h + 8;
    let sys_h = (avail_h - audio_h - 8).max(80);
    let bright_btn_y = sys_y + 46;
    let sys_btn_y = sys_y + sys_h - btn_h - 8;
    let sys_btn_w = (avail_w - 36) / 2;
    let slider_w = avail_w - 52;

    Layout {
        vol_slider: (MARGIN + 36, y0 + 28, slider_w, 20),
        vol_down: (MARGIN + 14, btn_y, btn_w, btn_h),
        vol_up: (MARGIN + 14 + btn_w + 10, btn_y, btn_w, btn_h),
        beep: (MARGIN + 14 + 2 * (btn_w + 10), btn_y, btn_w, btn_h),
        bright_slider: (MARGIN + 36, sys_y + 24, slider_w, 20),
        bright_down: (MARGIN + 14, bright_btn_y, sys_btn_w, btn_h),
        bright_up: (MARGIN + 14 + sys_btn_w + 10, bright_btn_y, sys_btn_w, btn_h),
        clear_log: (MARGIN + 14, sys_btn_y, sys_btn_w, btn_h),
        reboot: (MARGIN + 14 + sys_btn_w + 10, sys_btn_y, sys_btn_w, btn_h),
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let layout = geometry(width, height);
    if height < 240 {
        let top = super::super::screens::top_bar_h(height) + 6;
        let avail_h = (height - FOOTER - top - 4).max(90);
        let gap = 8;
        let lw = (width - 2 * MARGIN - gap) / 2;
        let rx = MARGIN + lw + gap;
        let rw = width - 2 * MARGIN - gap - lw;
        components::card(canvas, MARGIN, top, lw, avail_h, "AUDIO", theme::BLUE, false);
        components::card(canvas, rx, top, rw, avail_h, "BRIGHT & SYS", theme::VIOLET, false);
        let vol_pct = frame.audio_vol.unwrap_or(0);
        components::slider(canvas, layout.vol_slider, vol_pct as u32, 0, 100, theme::BLUE, components::is_pressed(frame.press_pos, layout.vol_slider, 10));
        components::button(canvas, layout.vol_down, "-10", ButtonStyle::Secondary, components::is_pressed(frame.press_pos, layout.vol_down, 3));
        components::button(canvas, layout.vol_up, "+10", ButtonStyle::Secondary, components::is_pressed(frame.press_pos, layout.vol_up, 3));
        components::button(canvas, layout.beep, "BEEP", ButtonStyle::Primary, components::is_pressed(frame.press_pos, layout.beep, 3));
        components::slider(canvas, layout.bright_slider, frame.brightness as u32, 10, 100, theme::AMBER, components::is_pressed(frame.press_pos, layout.bright_slider, 10));
        components::button(canvas, layout.bright_down, "-20%", ButtonStyle::Secondary, components::is_pressed(frame.press_pos, layout.bright_down, 3));
        components::button(canvas, layout.bright_up, "+20%", ButtonStyle::Secondary, components::is_pressed(frame.press_pos, layout.bright_up, 3));
        components::button(canvas, layout.clear_log, "CLR", ButtonStyle::Secondary, components::is_pressed(frame.press_pos, layout.clear_log, 3));
        components::button(canvas, layout.reboot, if frame.reboot_armed { "OK?" } else { "RST" }, ButtonStyle::Danger, components::is_pressed(frame.press_pos, layout.reboot, 3));
        return;
    }

    let narrow = width < 640;
    let title_y = super::super::screens::top_bar_h(height) + if narrow { 12 } else { 24 };
    components::screen_header(
        canvas,
        MARGIN,
        title_y,
        "Control Center",
        "Audio, display & power",
    );

    let avail_w = width - 2 * MARGIN;
    let y0 = title_y + if narrow { 40 } else { 58 };
    let avail_h = (height - FOOTER - 10 - y0).max(160);
    let audio_h = (avail_h * 44 / 100).clamp(84, 116);

    components::card(canvas, MARGIN, y0, avail_w, audio_h, "AUDIO (ES8311)", theme::BLUE, false);
    let mut vol_str = FmtBuf::<24>::new();
    match frame.audio_vol {
        Some(v) => {
            let _ = write!(vol_str, "VOLUME {}%", v);
            canvas.text_right(MARGIN + avail_w - 16, y0 + 14, vol_str.as_str(), 1, theme::GREEN);
        }
        None => {
            canvas.text_right(MARGIN + avail_w - 16, y0 + 14, "UNAVAILABLE", 1, theme::AMBER);
        }
    }
    let vol_pct = frame.audio_vol.unwrap_or(0);
    icons::draw(canvas, MARGIN + 14, y0 + 36, Icon::Volume, 1, theme::BLUE);
    components::slider(
        canvas,
        layout.vol_slider,
        vol_pct as u32,
        0,
        100,
        theme::BLUE,
        components::is_pressed(frame.press_pos, layout.vol_slider, 10),
    );

    components::button(
        canvas,
        layout.vol_down,
        "VOL -10%",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.vol_down, 4),
    );
    components::button(
        canvas,
        layout.vol_up,
        "VOL +10%",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.vol_up, 4),
    );
    components::button(
        canvas,
        layout.beep,
        "BEEP",
        ButtonStyle::Primary,
        components::is_pressed(frame.press_pos, layout.beep, 4),
    );
    icons::draw(canvas, layout.beep.0 + 10, layout.beep.1 + 9, Icon::Bell, 1, theme::accent());

    let sys_y = y0 + audio_h + 8;
    let sys_h = (height - FOOTER - 10 - sys_y).max(80);
    components::card(
        canvas,
        MARGIN,
        sys_y,
        avail_w,
        sys_h,
        "DISPLAY BRIGHTNESS & SYSTEM",
        theme::VIOLET,
        false,
    );
    let mut bri_str = FmtBuf::<16>::new();
    let _ = write!(bri_str, "BRIGHT {}%", frame.brightness);
    canvas.text_right(MARGIN + avail_w - 16, sys_y + 14, bri_str.as_str(), 1, theme::AMBER);
    icons::draw(canvas, MARGIN + 14, sys_y + 34, Icon::Brightness, 1, theme::AMBER);
    components::slider(
        canvas,
        layout.bright_slider,
        frame.brightness as u32,
        10,
        100,
        theme::AMBER,
        components::is_pressed(frame.press_pos, layout.bright_slider, 10),
    );

    components::button(
        canvas,
        layout.bright_down,
        "BRI -20%",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.bright_down, 4),
    );
    components::button(
        canvas,
        layout.bright_up,
        "BRI +20%",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.bright_up, 4),
    );

    components::button(
        canvas,
        layout.clear_log,
        "CLEAR LOG",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.clear_log, 4),
    );
    icons::draw(canvas, layout.clear_log.0 + 12, layout.clear_log.1 + 9, Icon::Trash, 1, theme::text_dim());
    let reboot_lbl = if frame.reboot_armed {
        "CONFIRM"
    } else {
        "REBOOT"
    };
    components::button(
        canvas,
        layout.reboot,
        reboot_lbl,
        if frame.reboot_armed {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Danger
        },
        components::is_pressed(frame.press_pos, layout.reboot, 4),
    );
    icons::draw(
        canvas,
        layout.reboot.0 + 12,
        layout.reboot.1 + 9,
        Icon::Power,
        1,
        if frame.reboot_armed { theme::chrome() } else { theme::RED },
    );

    let info_y = layout.clear_log.1 + layout.clear_log.3 + 16;
    if info_y + 24 < sys_y + sys_h {
        canvas.text(MARGIN + 16, info_y, "BOARD", 1, theme::text_faint());
        canvas.text_right(MARGIN + avail_w - 16, info_y, BOARD.name, 1, theme::text_dim());
        if info_y + 38 < sys_y + sys_h {
            canvas.text(MARGIN + 16, info_y + 18, "MEMORY", 1, theme::text_faint());
            let mut mem = FmtBuf::<32>::new();
            let _ = write!(mem, "{} MiB Flash | {} MiB PSRAM", BOARD.flash_mb, BOARD.psram_mb);
            canvas.text_right(MARGIN + avail_w - 16, info_y + 18, mem.as_str(), 1, theme::text_dim());
        }
    }
}

pub fn on_slider(x: i32, y: i32, width: i32, height: i32) -> bool {
    let layout = geometry(width, height);
    if components::slider_hit(x, y, layout.vol_slider) {
        #[cfg(feature = "drv-audio-es8311")]
        {
            let val = components::slider_value(x, layout.vol_slider, 0, 100) as u8;
            let _ = crate::drivers::audio::set_volume(val);
        }
        return true;
    }
    if components::slider_hit(x, y, layout.bright_slider) {
        let val = components::slider_value(x, layout.bright_slider, 10, 100) as u8;
        super::super::set_brightness(val);
        return true;
    }
    false
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    if on_slider(x, y, width, height) {
        return;
    }
    let layout = geometry(width, height);
    if in_rect(x, y, layout.vol_down) {
        #[cfg(feature = "drv-audio-es8311")]
        if let Some(info) = crate::drivers::audio::info() {
            let next = info.volume.saturating_sub(10);
            if crate::drivers::audio::set_volume(next).is_ok() {
                show_toast("Volume decreased");
            }
        }
    } else if in_rect(x, y, layout.vol_up) {
        #[cfg(feature = "drv-audio-es8311")]
        if let Some(info) = crate::drivers::audio::info() {
            let next = (info.volume + 10).min(100);
            if crate::drivers::audio::set_volume(next).is_ok() {
                show_toast("Volume increased");
            }
        }
    } else if in_rect(x, y, layout.beep) {
        #[cfg(feature = "drv-audio-es8311")]
        {
            if crate::drivers::audio::play_tone(880, 120).is_ok() {
                show_toast("Played 880 Hz beep");
            } else {
                show_toast("Audio not ready");
            }
        }
        #[cfg(not(feature = "drv-audio-es8311"))]
        show_toast("No audio driver");
    } else if in_rect(x, y, layout.bright_down) {
        let next = super::super::brightness().saturating_sub(20).max(20);
        super::super::set_brightness(next);
        show_toast("Brightness decreased");
    } else if in_rect(x, y, layout.bright_up) {
        let next = (super::super::brightness() + 20).min(100);
        super::super::set_brightness(next);
        show_toast("Brightness increased");
    } else if in_rect(x, y, layout.clear_log) {
        log::clear();
        show_toast("Console log cleared");
    } else if in_rect(x, y, layout.reboot) {
        let now = time::millis();
        let armed = STATE.with(|s| {
            if now < s.reboot_armed_until_ms {
                true
            } else {
                s.reboot_armed_until_ms = now + 3000;
                false
            }
        });
        if armed {
            crate::platform::reboot();
        } else {
            show_toast("Tap Reboot again to confirm");
        }
    }
}
