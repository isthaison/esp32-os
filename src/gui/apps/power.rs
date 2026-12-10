//! Battery, Charging & Power Management App (responsive from 320x170 T-Display-S3 to 1024x600).

use core::fmt::Write;

use super::super::canvas::{Canvas, FmtBuf};
use super::super::components::{self, ButtonStyle};
use super::super::screens::{Frame, FOOTER, MARGIN};
use super::super::theme;
use super::super::{mark_dirty, set_enabled, show_toast};
use crate::drivers::power;
use crate::kernel::{sync::Mutex, time};

static REBOOT_ARM_UNTIL: Mutex<u64> = Mutex::new(0);
static LAST_SAMPLE_MS: Mutex<u64> = Mutex::new(0);

struct Layout {
    bat_card: (i32, i32, i32, i32),
    ctrl_card: (i32, i32, i32, i32),
    eco_btn: (i32, i32, i32, i32),
    sleep_btn: (i32, i32, i32, i32),
    reboot_btn: (i32, i32, i32, i32),
}

fn geometry(width: i32, height: i32) -> Layout {
    let compact = height < 240;
    let top = super::super::screens::top_bar_h(height) + if compact { 4 } else { 8 };
    let avail_h = (height - FOOTER - top - if compact { 4 } else { 6 }).max(90);

    if compact && width < 400 {
        let card = (MARGIN, top, width - 2 * MARGIN, avail_h);
        let button_x = MARGIN + card.2 / 2 + 8;
        let button_w = MARGIN + card.2 - 10 - button_x;
        let button_h = 24;
        let gap = 4;
        let stack_h = 3 * button_h + 2 * gap;
        let button_y = top + (avail_h - stack_h) / 2;
        return Layout {
            bat_card: card,
            ctrl_card: (0, 0, 0, 0),
            eco_btn: (button_x, button_y, button_w, button_h),
            sleep_btn: (button_x, button_y + button_h + gap, button_w, button_h),
            reboot_btn: (
                button_x,
                button_y + 2 * (button_h + gap),
                button_w,
                button_h,
            ),
        };
    }

    // Wide screens use a side-by-side battery and controls layout.
    if height < 240 || width >= 640 {
        let gap = 8;
        let lw = (width - 2 * MARGIN - gap) / 2;
        let rw = width - 2 * MARGIN - gap - lw;
        let lx = MARGIN;
        let rx = MARGIN + lw + gap;
        let btn_h = ((avail_h - 46) / 3).clamp(20, 48);
        let bgap = 5;
        // Centre the three control buttons vertically in the card.
        let stack_h = 3 * btn_h + 2 * bgap;
        let by0 = top + (avail_h - stack_h) / 2;

        return Layout {
            bat_card: (lx, top, lw, avail_h),
            ctrl_card: (rx, top, rw, avail_h),
            eco_btn: (rx + 10, by0, rw - 20, btn_h),
            sleep_btn: (rx + 10, by0 + btn_h + bgap, rw - 20, btn_h),
            reboot_btn: (rx + 10, by0 + 2 * (btn_h + bgap), rw - 20, btn_h),
        };
    }

    // Square / vertical screens (e.g. 480x480, 480x320): stacked 2 cards.
    let cw = width - 2 * MARGIN;
    let gap = 8;
    let h1 = (avail_h * 46 / 100).clamp(96, 170);
    let h2 = (avail_h - h1 - gap).clamp(96, 190);
    let y2 = top + h1 + gap;
    let btn_h = ((h2 - 52) / 3).clamp(28, 44);
    let stack_h = 3 * btn_h + 2 * 8;
    let by0 = y2 + (h2 - stack_h) / 2;

    Layout {
        bat_card: (MARGIN, top, cw, h1),
        ctrl_card: (MARGIN, y2, cw, h2),
        eco_btn: (MARGIN + 12, by0, cw - 24, btn_h),
        sleep_btn: (MARGIN + 12, by0 + btn_h + 8, cw - 24, btn_h),
        reboot_btn: (MARGIN + 12, by0 + 2 * (btn_h + 8), cw - 24, btn_h),
    }
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    // Refresh battery ADC once per second while Power app is open.
    let do_sample = LAST_SAMPLE_MS.with(|t| {
        if frame.now_ms.saturating_sub(*t) >= 1000 {
            *t = frame.now_ms;
            true
        } else {
            false
        }
    });
    let st = if do_sample {
        power::sample()
    } else {
        power::status()
    };

    let l = geometry(canvas.width(), canvas.height());
    let (bx, by, bw, bh) = l.bat_card;
    let bat_col = if st.charging || !st.has_battery_adc {
        theme::BLUE
    } else if st.battery_pct >= 50 {
        theme::GREEN
    } else if st.battery_pct >= 20 {
        theme::AMBER
    } else {
        theme::RED
    };

    if canvas.height() < 240 && canvas.width() < 400 {
        draw_compact(canvas, frame, l, st, bat_col);
        return;
    }

    // 1. Battery & Charging Card
    components::card(canvas, bx, by, bw, bh, "BATTERY & POWER", bat_col, false);

    let mut pct_txt = FmtBuf::<12>::new();
    if st.has_battery_adc {
        let _ = write!(pct_txt, "{}%", st.battery_pct);
    } else {
        let _ = write!(pct_txt, "USB");
    }
    let pct_scale = if bh >= 130 { 3 } else { 2 };
    canvas.text(bx + 12, by + 30, pct_txt.as_str(), pct_scale, bat_col);

    let state_lbl = if st.charging {
        "CHARGING"
    } else if st.has_battery_adc {
        "ON BATTERY"
    } else {
        "USB POWER"
    };
    canvas.text_right(bx + bw - 12, by + 36, state_lbl, 1, bat_col);

    let bar_y = by + if pct_scale == 3 { 64 } else { 52 };
    if st.has_battery_adc && bar_y + 12 <= by + bh - 8 {
        components::progress_bar(canvas, bx + 12, bar_y, bw - 24, 10, st.battery_pct, bat_col);
    }

    let mut row = bar_y + 18;
    if row + 12 <= by + bh - 6 {
        let mut v_txt = FmtBuf::<16>::new();
        let _ = write!(
            v_txt,
            "{}.{:02} V",
            st.battery_mv / 1000,
            (st.battery_mv % 1000) / 10
        );
        components::info_row(canvas, bx, bw, row, "VOLTAGE", v_txt.as_str());
        row += 16;
    }
    if row + 12 <= by + bh - 6 {
        let src = if st.has_battery_adc {
            "GPIO4 ADC (1:2)"
        } else {
            "USB 5V Rail"
        };
        components::info_row(canvas, bx, bw, row, "SOURCE", src);
        row += 16;
    }
    if row + 12 <= by + bh - 6 {
        let mut bri = FmtBuf::<12>::new();
        let _ = write!(bri, "{}%", frame.brightness);
        components::info_row(canvas, bx, bw, row, "BACKLIGHT", bri.as_str());
    }

    // 2. Power Controls Card
    let (cx, cy, cw, ch) = l.ctrl_card;
    components::card(canvas, cx, cy, cw, ch, "POWER CONTROLS", theme::accent(), false);

    components::button(
        canvas,
        l.eco_btn,
        if st.power_save { "ECO MODE: ON" } else { "ECO MODE: OFF" },
        ButtonStyle::Toggle(st.power_save),
        components::is_pressed(frame.press_pos, l.eco_btn, 3),
    );
    components::button(
        canvas,
        l.sleep_btn,
        "SCREEN SLEEP",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, l.sleep_btn, 3),
    );
    let armed = REBOOT_ARM_UNTIL.with(|until| frame.now_ms < *until);
    components::button(
        canvas,
        l.reboot_btn,
        if armed { "CONFIRM REBOOT" } else { "REBOOT DEVICE" },
        ButtonStyle::Danger,
        components::is_pressed(frame.press_pos, l.reboot_btn, 3),
    );
}

fn draw_compact(
    canvas: &mut Canvas,
    frame: &Frame,
    layout: Layout,
    status: power::PowerStatus,
    battery_color: theme::Color,
) {
    let (x, y, w, h) = layout.bat_card;
    let left_w = w / 2 - 18;
    components::card(canvas, x, y, w, h, "BATTERY & POWER", battery_color, false);

    let mut percent = FmtBuf::<12>::new();
    if status.has_battery_adc {
        let _ = write!(percent, "{}%", status.battery_pct);
    } else {
        let _ = write!(percent, "USB");
    }
    canvas.text(x + 12, y + 30, percent.as_str(), 2, battery_color);

    let state = if status.charging {
        "CHARGING"
    } else if status.has_battery_adc {
        "ON BATTERY"
    } else {
        "USB POWER"
    };
    canvas.text(x + 12, y + 50, state, 1, theme::text_dim());

    if status.has_battery_adc {
        components::progress_bar(
            canvas,
            x + 12,
            y + 64,
            left_w,
            8,
            status.battery_pct,
            battery_color,
        );
    }

    let mut value = FmtBuf::<16>::new();
    if status.has_battery_adc {
        let _ = write!(
            value,
            "{}.{:02}V",
            status.battery_mv / 1000,
            (status.battery_mv % 1000) / 10
        );
        components::info_row(canvas, x + 6, left_w + 12, y + 79, "VOLT", value.as_str());
    } else {
        components::info_row(canvas, x + 6, left_w + 12, y + 79, "SOURCE", "USB 5V");
    }
    value.reset();
    let _ = write!(value, "{}%", frame.brightness);
    components::info_row(canvas, x + 6, left_w + 12, y + 95, "LIGHT", value.as_str());

    components::button(
        canvas,
        layout.eco_btn,
        if status.power_save {
            "ECO ON"
        } else {
            "ECO OFF"
        },
        ButtonStyle::Toggle(status.power_save),
        components::is_pressed(frame.press_pos, layout.eco_btn, 3),
    );
    components::button(
        canvas,
        layout.sleep_btn,
        "DISPLAY OFF",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, layout.sleep_btn, 3),
    );
    let armed = REBOOT_ARM_UNTIL.with(|until| frame.now_ms < *until);
    components::button(
        canvas,
        layout.reboot_btn,
        if armed { "CONFIRM" } else { "REBOOT" },
        ButtonStyle::Danger,
        components::is_pressed(frame.press_pos, layout.reboot_btn, 3),
    );
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let l = geometry(width, height);

    if in_rect(x, y, l.eco_btn) {
        let on = power::toggle_power_save();
        show_toast(if on { "Eco mode ON (30% light)" } else { "Eco mode OFF" });
        mark_dirty();
        return;
    }

    if in_rect(x, y, l.sleep_btn) {
        let _ = set_enabled(false);
        show_toast("Display paused");
        return;
    }

    if in_rect(x, y, l.reboot_btn) {
        let now = time::millis();
        let do_reboot = REBOOT_ARM_UNTIL.with(|until| {
            if now < *until {
                true
            } else {
                *until = now + 3000;
                false
            }
        });
        if do_reboot {
            power::reboot();
        } else {
            show_toast("Tap again to reboot");
            mark_dirty();
        }
    }
}

fn in_rect(x: i32, y: i32, r: (i32, i32, i32, i32)) -> bool {
    x >= r.0 - 4 && x < r.0 + r.2 + 4 && y >= r.1 - 4 && y < r.1 + r.3 + 4
}
