//! GUI App Store & Package Manager (zero bundled app code).
//!
//! - `INSTALLED`: lists apps stored in Flash `/apps` with OPEN and REMOVE.
//! - `DISCOVER`: lists apps synced dynamically from `<repo>/index.json` over HTTP
//!   with DOWNLOAD (fetches `.eapp` on demand into Flash `/apps`).

use core::fmt::Write;
use core::sync::atomic::{AtomicU8, Ordering};

use crate::kernel::pkg;

use super::super::canvas::{Canvas, FmtBuf, truncate};
use super::super::components::{self, ButtonStyle, TextAlign, TextProps, TextStyle};
use super::super::screens::{FOOTER, Frame, MARGIN, top_bar_h};
use super::super::{Screen, set_screen, show_toast, theme};

/// 0 = INSTALLED, 1 = DISCOVER (remote repo)
static STORE_TAB: AtomicU8 = AtomicU8::new(0);

fn row_geometry(height: i32) -> (i32, i32, i32) {
    let compact = height < 240;
    let start_y = top_bar_h(height) + if compact { 32 } else { 76 };
    let row_h = if compact { 30 } else { 50 };
    let gap = if compact { 4 } else { 8 };
    (start_y, row_h, gap)
}

fn header_rects(width: i32, height: i32) -> ((i32, i32, i32, i32), (i32, i32, i32, i32)) {
    let compact = height < 240;
    let title_y = top_bar_h(height) + if compact { 4 } else { 20 };
    let sync_w = 62;
    let sync_rect = (width - MARGIN - sync_w, title_y + 2, sync_w, 22);
    let tab_w = 84;
    let tab_rect = (sync_rect.0 - tab_w - 6, title_y + 2, tab_w, 22);
    (tab_rect, sync_rect)
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    let compact = height < 240;
    let narrow = width < 640;
    let tab = STORE_TAB.load(Ordering::Relaxed);
    let discover = tab == 1;

    let title_y = top_bar_h(height) + if compact { 4 } else { 20 };
    if compact {
        canvas.text(MARGIN, title_y + 4, "Store", 1, theme::text());
    } else {
        components::screen_header(
            canvas,
            MARGIN,
            title_y,
            "App Store",
            if discover {
                "Remote repo apps (downloaded on demand)"
            } else {
                "Installed Flash /apps packages"
            },
        );
    }

    let (tab_rect, sync_rect) = header_rects(width, height);
    components::chip(
        canvas,
        tab_rect,
        if discover { "INSTALLED" } else { "DISCOVER" },
        discover,
        components::is_pressed(frame.press_pos, tab_rect, 4),
    );
    components::button(
        canvas,
        sync_rect,
        "SYNC",
        ButtonStyle::Secondary,
        components::is_pressed(frame.press_pos, sync_rect, 4),
    );

    let (start_y, row_h, gap) = row_geometry(height);
    let row_w = width - 2 * MARGIN;
    let bh = if compact { 22 } else { 28 };

    if !discover {
        let installed = pkg::list();
        let mut drawn = 0usize;
        for entry in installed.iter().flatten() {
            let ry = start_y + (drawn as i32) * (row_h + gap);
            if ry + row_h > height - FOOTER - 22 {
                break;
            }
            drawn += 1;
            canvas.round_rect(MARGIN, ry, row_w, row_h, 10, theme::surface());
            canvas.round_rect_stroke(MARGIN, ry, row_w, row_h, 10, theme::accent());

            let dot_s = if compact { 14 } else { 24 };
            let dot_y = ry + (row_h - dot_s) / 2;
            canvas.round_rect(MARGIN + 10, dot_y, dot_s, dot_s, 6, theme::Color(entry.color));

            let tx = MARGIN + 10 + dot_s + 10;
            if compact {
                canvas.text(tx, ry + (row_h - 8) / 2, truncate(entry.title_str(), 12), 1, theme::text());
            } else {
                canvas.text(tx, ry + 11, entry.title_str(), 1, theme::text());
                let mut meta = FmtBuf::<40>::new();
                let _ = write!(meta, "/apps/{} ({} B)", entry.id_str(), entry.code_len);
                canvas.text(tx, ry + 28, meta.as_str(), 1, theme::text_dim());
            }

            let by = ry + (row_h - bh) / 2;
            let rm_w = if narrow { 56 } else { 72 };
            let op_w = if narrow { 52 } else { 64 };
            let rm_rect = (MARGIN + row_w - rm_w - 8, by, rm_w, bh);
            let op_rect = (rm_rect.0 - op_w - 6, by, op_w, bh);
            components::button(
                canvas,
                op_rect,
                "OPEN",
                ButtonStyle::Success,
                components::is_pressed(frame.press_pos, op_rect, 4),
            );
            components::button(
                canvas,
                rm_rect,
                "REMOVE",
                ButtonStyle::Danger,
                components::is_pressed(frame.press_pos, rm_rect, 4),
            );
        }
        if drawn == 0 {
            components::card(
                canvas,
                MARGIN,
                start_y,
                row_w,
                70,
                "NO APPS INSTALLED",
                theme::accent(),
                false,
            );
            canvas.text(
                MARGIN + 14,
                start_y + 34,
                "Tap DISCOVER + SYNC or use 'pkg fetch' / esp32_app_sdk.py push",
                1,
                theme::text_dim(),
            );
        }
    } else {
        let (remote, remote_count, sync_msg) = pkg::remote_catalog();
        if remote_count == 0 {
            components::card(
                canvas,
                MARGIN,
                start_y,
                row_w,
                78,
                "REMOTE REPOSITORY",
                theme::accent(),
                false,
            );
            canvas.text(MARGIN + 14, start_y + 32, sync_msg, 1, theme::text());
            let (host, port, base) = pkg::repo_info();
            let mut url = FmtBuf::<64>::new();
            let _ = write!(url, "http://{}:{}{}", host, port, base);
            canvas.text(MARGIN + 14, start_y + 50, url.as_str(), 1, theme::text_dim());
        } else {
            let mut drawn = 0usize;
            for item in remote.iter().flatten() {
                let ry = start_y + (drawn as i32) * (row_h + gap);
                if ry + row_h > height - FOOTER - 22 {
                    break;
                }
                drawn += 1;
                let installed = pkg::is_installed(item.id_str());
                canvas.round_rect(MARGIN, ry, row_w, row_h, 10, theme::surface());
                canvas.round_rect_stroke(
                    MARGIN,
                    ry,
                    row_w,
                    row_h,
                    10,
                    if installed { theme::accent() } else { theme::border() },
                );

                let dot_s = if compact { 14 } else { 24 };
                let dot_y = ry + (row_h - dot_s) / 2;
                canvas.round_rect(MARGIN + 10, dot_y, dot_s, dot_s, 6, theme::Color(item.color));

                let tx = MARGIN + 10 + dot_s + 10;
                if compact {
                    canvas.text(tx, ry + (row_h - 8) / 2, truncate(item.title_str(), 12), 1, theme::text());
                } else {
                    canvas.text(tx, ry + 11, item.title_str(), 1, theme::text());
                    canvas.text(
                        tx,
                        ry + 28,
                        truncate(item.desc_str(), if narrow { 20 } else { 40 }),
                        1,
                        theme::text_dim(),
                    );
                }

                let by = ry + (row_h - bh) / 2;
                if installed {
                    let op_w = 64;
                    let op_rect = (MARGIN + row_w - op_w - 8, by, op_w, bh);
                    components::button(
                        canvas,
                        op_rect,
                        "OPEN",
                        ButtonStyle::Success,
                        components::is_pressed(frame.press_pos, op_rect, 4),
                    );
                } else {
                    let dl_w = if narrow { 72 } else { 88 };
                    let dl_rect = (MARGIN + row_w - dl_w - 8, by, dl_w, bh);
                    components::button(
                        canvas,
                        dl_rect,
                        "GET",
                        ButtonStyle::Primary,
                        components::is_pressed(frame.press_pos, dl_rect, 4),
                    );
                }
            }
        }
    }

    if !compact {
        let mut foot = FmtBuf::<72>::new();
        let _ = write!(
            foot,
            "{}/{} apps in Flash (/apps) | zero apps bundled in firmware",
            pkg::count(),
            pkg::MAX_PACKAGES
        );
        components::text(
            canvas,
            MARGIN,
            height - FOOTER - 20,
            foot.as_str(),
            TextProps {
                align: TextAlign::Left,
                ..TextProps::new(TextStyle::Caption)
            },
        );
    }
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    let compact = height < 240;
    let narrow = width < 640;
    let (tab_rect, sync_rect) = header_rects(width, height);

    if components::hit_rect(x, y, tab_rect, 4) {
        let next = if STORE_TAB.load(Ordering::Relaxed) == 0 { 1 } else { 0 };
        STORE_TAB.store(next, Ordering::Relaxed);
        if next == 1 && pkg::remote_catalog().1 == 0 {
            let _ = pkg::spawn_update();
        }
        return;
    }
    if components::hit_rect(x, y, sync_rect, 4) {
        STORE_TAB.store(1, Ordering::Relaxed);
        match pkg::spawn_update() {
            Ok(()) => show_toast("Syncing repo..."),
            Err(e) => show_toast(e),
        }
        return;
    }

    let (start_y, row_h, gap) = row_geometry(height);
    let row_w = width - 2 * MARGIN;
    let bh = if compact { 22 } else { 28 };
    let discover = STORE_TAB.load(Ordering::Relaxed) == 1;

    if !discover {
        let installed = pkg::list();
        let mut drawn = 0usize;
        for entry in installed.iter().flatten() {
            let ry = start_y + (drawn as i32) * (row_h + gap);
            if ry + row_h > height - FOOTER - 22 {
                break;
            }
            drawn += 1;
            let by = ry + (row_h - bh) / 2;
            let rm_w = if narrow { 56 } else { 72 };
            let op_w = if narrow { 52 } else { 64 };
            let rm_rect = (MARGIN + row_w - rm_w - 8, by, rm_w, bh);
            let op_rect = (rm_rect.0 - op_w - 6, by, op_w, bh);
            if components::hit_rect(x, y, op_rect, 4) {
                if pkg::launch(entry.id_str()).is_ok() {
                    set_screen(Screen::AppHost);
                }
                return;
            }
            if components::hit_rect(x, y, rm_rect, 4) {
                if pkg::remove(entry.id_str()).is_ok() {
                    show_toast("App removed");
                }
                return;
            }
        }
    } else {
        let (remote, _, _) = pkg::remote_catalog();
        let mut drawn = 0usize;
        for item in remote.iter().flatten() {
            let ry = start_y + (drawn as i32) * (row_h + gap);
            if ry + row_h > height - FOOTER - 22 {
                break;
            }
            drawn += 1;
            let by = ry + (row_h - bh) / 2;
            if pkg::is_installed(item.id_str()) {
                let op_w = 64;
                let op_rect = (MARGIN + row_w - op_w - 8, by, op_w, bh);
                if components::hit_rect(x, y, op_rect, 4) {
                    if pkg::launch(item.id_str()).is_ok() {
                        set_screen(Screen::AppHost);
                    }
                    return;
                }
            } else {
                let dl_w = if narrow { 72 } else { 88 };
                let dl_rect = (MARGIN + row_w - dl_w - 8, by, dl_w, bh);
                if components::hit_rect(x, y, dl_rect, 4) {
                    match pkg::spawn_install_remote(item.id_str()) {
                        Ok(()) => show_toast("Downloading app..."),
                        Err(e) => show_toast(e),
                    }
                    return;
                }
            }
        }
    }
}
