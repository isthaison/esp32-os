//! Kernel tasks: the programs the scheduler runs.
//!
//! These are plain `async fn`s. They demonstrate that tasks are independent,
//! can sleep, and can be spawned and killed at runtime from the shell.

use crate::kernel::time;

/// Background task: prints uptime, heap, display DMA & touch health every five seconds.
pub async fn heartbeat() {
    let mut beat = 0u32;
    let mut prev_isr = 0u32;
    #[cfg(feature = "drv-s3-rgb")]
    let mut prev_frames = 0u32;
    #[cfg(not(feature = "drv-s3-rgb"))]
    let prev_frames = 0u32;
    loop {
        beat += 1;
        let hs = crate::kernel::heap::stats();
        #[cfg(feature = "drv-s3-rgb")]
        {
            let (isr, frames, presents, _) = crate::drivers::display::s3_rgb::stats();
            let d_isr = isr.wrapping_sub(prev_isr);
            let d_frames = frames.wrapping_sub(prev_frames);
            prev_isr = isr;
            prev_frames = frames;
            #[cfg(feature = "has-display")]
            let (_, _, gui_frames) = crate::gui::status();
            #[cfg(not(feature = "has-display"))]
            let gui_frames = 0u64;
            #[cfg(feature = "has-display")]
            let (_, t_down, t_samples, t_errs, _) = crate::gui::touch_debug();
            #[cfg(not(feature = "has-display"))]
            let (t_down, t_samples, t_errs) = (false, 0u32, 0u32);
            kprintln!(
                "\x1b[90m[heartbeat] beat={} up={}s heap={}/{}K rgb_isr={}(+{}) lcd_fps={} gui={} touch={}/e{} down={}\x1b[0m",
                beat,
                time::seconds(),
                hs.used / 1024,
                hs.total / 1024,
                isr,
                d_isr,
                d_frames / 5,
                gui_frames,
                t_samples,
                t_errs,
                t_down as u8,
            );
            if beat > 1 && d_isr == 0 {
                let (u, m, st) = crate::drivers::display::s3_rgb::regs_diag();
                kprintln!(
                    "\x1b[31m[heartbeat] WARN: S3 RGB DMA ISR stalled! isr={} frames={} presents={} user={:#x} misc={:#x} dma_st={:#x}\x1b[0m",
                    isr,
                    frames,
                    presents,
                    u,
                    m,
                    st,
                );
            }
        }
        #[cfg(all(feature = "chip-esp32p4", feature = "has-display"))]
        {
            let isr = esp_hal::mipi_dsi::dpi::vdma_isr_count();
            let d_isr = isr.wrapping_sub(prev_isr);
            prev_isr = isr;
            let _ = prev_frames;
            let (_, _, gui_frames) = crate::gui::status();
            let (_, t_down, t_samples, t_errs, _) = crate::gui::touch_debug();
            kprintln!(
                "\x1b[90m[heartbeat] beat={} up={}s heap={}/{}K dsi_isr={}(+{}) gui={} touch={}/e{} down={}\x1b[0m",
                beat,
                time::seconds(),
                hs.used / 1024,
                hs.total / 1024,
                isr,
                d_isr,
                gui_frames,
                t_samples,
                t_errs,
                t_down as u8,
            );
            if beat > 1 && d_isr == 0 {
                kprintln!(
                    "\x1b[31m[heartbeat] WARN: P4 DSI VDMA ISR stalled! isr={}\x1b[0m",
                    isr,
                );
            }
        }
        #[cfg(not(any(feature = "drv-s3-rgb", all(feature = "chip-esp32p4", feature = "has-display"))))]
        {
            let _ = (prev_isr, prev_frames);
            kprintln!(
                "\x1b[90m[heartbeat] beat={} up={}s ticks={} heap={}/{}K\x1b[0m",
                beat,
                time::seconds(),
                time::ticks(),
                hs.used / 1024,
                hs.total / 1024,
            );
        }
        time::sleep(time::TICK_HZ * 5).await;
    }
}

/// A counter task spawned from the shell (`demo`).
pub async fn counter(index: u32, interval_ms: u64) {
    let mut count = 0u32;
    loop {
        count += 1;
        kprintln!(
            "[demo {}] count={} uptime={}ms",
            index,
            count,
            time::millis()
        );
        time::sleep_ms(interval_ms).await;
    }
}

/// Spawned from `sleep <ms>`: sleeps once, then reports.
pub async fn sleeper(ms: u64) {
    kprintln!("[sleeper] sleeping for {} ms ...", ms);
    time::sleep_ms(ms).await;
    kprintln!(
        "[sleeper] woke up after {} ms (uptime {} ms)",
        ms,
        time::millis()
    );
}

/// Idle task: periodically reclaims finished tasks.
pub async fn housekeeping() {
    loop {
        // Reap finished tasks so their memory is returned to the heap.
        crate::kernel::executor::EXECUTOR.reap();
        time::sleep(time::TICK_HZ * 30).await;
    }
}
