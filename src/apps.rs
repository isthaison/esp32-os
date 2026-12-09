//! Kernel tasks: the programs the scheduler runs.
//!
//! These are plain `async fn`s. They demonstrate that tasks are independent,
//! can sleep, and can be spawned and killed at runtime from the shell.

use crate::kernel::time;

/// Background task: prints the uptime every five seconds.
pub async fn heartbeat() {
    let mut beat = 0u32;
    loop {
        beat += 1;
        kprintln!(
            "\x1b[90m[heartbeat] beat={} uptime={}s ticks={}\x1b[0m",
            beat,
            time::seconds(),
            time::ticks(),
        );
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
