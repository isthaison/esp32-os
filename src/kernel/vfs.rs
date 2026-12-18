//! Lightweight Ubuntu/Linux-style Virtual Filesystem (`/proc`, `/etc`, `/dev`).
//!
//! Provides a uniform, read-only hierarchical view of kernel state, board
//! hardware manifests, and device nodes without needing a block filesystem.
//! Future LittleFS/FAT mounts on the `storage` partition can attach under
//! `/var` or `/home` alongside these virtual trees.

use alloc::string::String;
use alloc::vec;
use core::fmt::Write;

use crate::board::{BOARD, ConsoleKind};
use crate::kernel::{NAME, VERSION, config, dmesg, events, executor, heap, input, pkg, service, storage, time};

const ROOT_ENTRIES: &[&str] = &["proc/", "etc/", "dev/", "var/", "home/", "apps/", "sd/"];
const PROC_ENTRIES: &[&str] = &["version", "uptime", "meminfo", "cpuinfo", "tasks", "services", "events"];
const ETC_ENTRIES: &[&str] = &["os-release", "board", "hostname", "config"];
const DEV_ENTRIES: &[&str] = &["console", "input", "fb0", "flash0"];
const VAR_ENTRIES: &[&str] = &["log/"];
const VAR_LOG_ENTRIES: &[&str] = &["dmesg"];

fn normalize(path: &str) -> &str {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "/" {
        "/"
    } else {
        trimmed.trim_end_matches('/')
    }
}

/// Check whether `path` is a valid VFS directory.
pub fn is_dir(path: &str) -> bool {
    matches!(
        normalize(path),
        "/" | "/proc" | "/etc" | "/dev" | "/var" | "/var/log" | "/home" | "/apps" | "/sd"
    )
}

/// Resolve a relative or absolute path against `cwd` (handles `.` and `..`).
pub fn resolve_path(cwd: &str, input: &str) -> String {
    let trimmed = input.trim();
    let mut parts: alloc::vec::Vec<&str> = alloc::vec::Vec::new();
    if !trimmed.starts_with('/') {
        for seg in normalize(cwd).split('/') {
            if !seg.is_empty() {
                parts.push(seg);
            }
        }
    }
    for seg in trimmed.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    if parts.is_empty() {
        String::from("/")
    } else {
        let mut out = String::new();
        for p in parts {
            out.push('/');
            out.push_str(p);
        }
        out
    }
}

/// List entries in a virtual directory.
pub fn list_dir(path: &str) -> Option<&'static [&'static str]> {
    match normalize(path) {
        "/" => Some(ROOT_ENTRIES),
        "/proc" | "proc" => Some(PROC_ENTRIES),
        "/etc" | "etc" => Some(ETC_ENTRIES),
        "/dev" | "dev" => Some(DEV_ENTRIES),
        "/var" | "var" => Some(VAR_ENTRIES),
        "/var/log" | "var/log" => Some(VAR_LOG_ENTRIES),
        _ => None,
    }
}

/// Read a virtual file into `out`.
pub fn read_file<W: Write>(path: &str, out: &mut W) -> Result<(), &'static str> {
    match normalize(path) {
        "/proc/version" | "proc/version" => {
            let _ = writeln!(out, "{} {} (bare-metal no_std, {})", NAME, VERSION, BOARD.chip);
            Ok(())
        }
        "/proc/uptime" | "proc/uptime" => {
            let ms = time::millis();
            let _ = writeln!(
                out,
                "{}.{:03}s ({} ticks @ {} Hz)",
                ms / 1000,
                ms % 1000,
                time::ticks(),
                time::TICK_HZ
            );
            Ok(())
        }
        "/proc/meminfo" | "proc/meminfo" => {
            let stats = heap::stats();
            let _ = writeln!(out, "HeapTotal:   {:>8} B", stats.total);
            let _ = writeln!(out, "HeapUsed:    {:>8} B", stats.used);
            let _ = writeln!(out, "HeapFree:    {:>8} B", stats.free);
            let _ = writeln!(out, "FlashSize:   {:>8} MiB", BOARD.flash_mb);
            let _ = writeln!(out, "PsramSize:   {:>8} MiB", BOARD.psram_mb);
            Ok(())
        }
        "/proc/cpuinfo" | "proc/cpuinfo" => {
            let arch = if cfg!(feature = "chip-esp32p4") {
                "riscv32imafc"
            } else {
                "xtensa-esp32s3"
            };
            let _ = writeln!(out, "chip        : {}", BOARD.chip);
            let _ = writeln!(out, "arch        : {}", arch);
            let _ = writeln!(out, "board       : {} ({})", BOARD.name, BOARD.manufacturer);
            let _ = writeln!(out, "flash       : {} MiB", BOARD.flash_mb);
            let _ = writeln!(out, "psram       : {} MiB", BOARD.psram_mb);
            let _ = writeln!(
                out,
                "features    : display={} touch={} audio={} wifi={} ble={} eth={} camera={}",
                cfg!(feature = "has-display"),
                BOARD.touch.is_some(),
                cfg!(feature = "drv-audio-es8311"),
                cfg!(any(feature = "drv-wifi-s3", feature = "chip-esp32p4")),
                cfg!(any(feature = "drv-ble-s3", feature = "chip-esp32p4")),
                cfg!(feature = "drv-eth-p4"),
                cfg!(feature = "drv-camera-p4"),
            );
            Ok(())
        }
        "/proc/tasks" | "proc/tasks" => {
            for t in executor::EXECUTOR.task_info() {
                let _ = writeln!(out, "{:>3}  {:<16} {:<9} {}", t.id, t.name, t.state, t.polls);
            }
            Ok(())
        }
        "/proc/services" | "proc/services" => {
            for entry in service::list().iter().flatten() {
                let _ = writeln!(
                    out,
                    "{:<14} {:<10} {:<9} {}",
                    entry.name,
                    entry.kind,
                    entry.state.as_str(),
                    entry.detail
                );
            }
            Ok(())
        }
        "/proc/events" | "proc/events" => {
            let (ring, head, total) = events::snapshot();
            let _ = writeln!(out, "total_events={}", total);
            for i in 0..events::EVENT_HISTORY {
                if let Some(rec) = ring[(head + i) % events::EVENT_HISTORY] {
                    match rec.event {
                        events::KernelEvent::ServiceState { name, state } => {
                            let _ = writeln!(
                                out,
                                "[{:>6}.{:03}] service {} -> {}",
                                rec.uptime_ms / 1000,
                                rec.uptime_ms % 1000,
                                name,
                                state
                            );
                        }
                        events::KernelEvent::ConfigSaved => {
                            let _ = writeln!(
                                out,
                                "[{:>6}.{:03}] config saved to flash",
                                rec.uptime_ms / 1000,
                                rec.uptime_ms % 1000
                            );
                        }
                        events::KernelEvent::WifiConnected => {
                            let _ = writeln!(out, "[{:>6}.{:03}] wifi connected", rec.uptime_ms / 1000, rec.uptime_ms % 1000);
                        }
                        events::KernelEvent::WifiDisconnected => {
                            let _ = writeln!(out, "[{:>6}.{:03}] wifi disconnected", rec.uptime_ms / 1000, rec.uptime_ms % 1000);
                        }
                        events::KernelEvent::TimeSynced => {
                            let _ = writeln!(out, "[{:>6}.{:03}] time synced", rec.uptime_ms / 1000, rec.uptime_ms % 1000);
                        }
                    }
                }
            }
            Ok(())
        }
        "/etc/os-release" | "etc/os-release" => {
            let _ = writeln!(out, "NAME=\"{}\"", NAME);
            let _ = writeln!(out, "VERSION=\"{}\"", VERSION);
            let _ = writeln!(out, "ID=esp32os");
            let _ = writeln!(out, "ARCH={}", BOARD.chip);
            let _ = writeln!(out, "BOARD=\"{}\"", BOARD.short_name);
            Ok(())
        }
        "/etc/board" | "etc/board" => {
            let _ = writeln!(out, "name: {}", BOARD.name);
            let _ = writeln!(out, "manufacturer: {}", BOARD.manufacturer);
            let _ = writeln!(out, "chip: {}", BOARD.chip);
            let _ = writeln!(out, "flash_mb: {}", BOARD.flash_mb);
            let _ = writeln!(out, "psram_mb: {}", BOARD.psram_mb);
            let _ = writeln!(out, "notes: {}", BOARD.notes);
            Ok(())
        }
        "/etc/hostname" | "etc/hostname" => {
            let _ = writeln!(out, "{}", BOARD.short_name);
            Ok(())
        }
        "/etc/config" | "etc/config" => {
            let cfg = config::current();
            let _ = writeln!(out, "wifi_enabled={}", cfg.wifi_enabled);
            let _ = writeln!(out, "wifi_auto={}", cfg.wifi_auto);
            let _ = writeln!(out, "wifi_ssid={}", cfg.ssid_str());
            let _ = writeln!(out, "ble_enabled={}", cfg.ble_enabled);
            let _ = writeln!(out, "ble_discoverable={}", cfg.ble_discoverable);
            let _ = writeln!(out, "theme_mode={}", cfg.theme_mode);
            let _ = writeln!(out, "accent={}", cfg.accent);
            let _ = writeln!(out, "brightness={}", cfg.brightness);
            let _ = writeln!(out, "lang={}", cfg.lang);
            let _ = writeln!(out, "tz_offset_hours={}", cfg.tz_offset_hours);
            let _ = writeln!(out, "use_24h={}", cfg.use_24h);
            let _ = writeln!(
                out,
                "alarm={} {:02}:{:02}",
                cfg.alarm_enabled, cfg.alarm_hour, cfg.alarm_min
            );
            Ok(())
        }
        "/var/log/dmesg" | "var/log/dmesg" => {
            dmesg::dump(out);
            Ok(())
        }
        "/dev/console" | "dev/console" => {
            let kind = match BOARD.console {
                ConsoleKind::Uart => "uart0",
                ConsoleKind::UsbSerialJtag => "usb-serial-jtag",
            };
            let _ = writeln!(out, "transport={} baud=115200", kind);
            Ok(())
        }
        "/dev/input" | "dev/input" => {
            let _ = writeln!(
                out,
                "pending={} dropped={}",
                input::pending(),
                input::dropped()
            );
            Ok(())
        }
        "/dev/fb0" | "dev/fb0" => {
            if let Some(d) = BOARD.display {
                let _ = writeln!(out, "mipi-dsi {}x{} rgb565", d.width, d.height);
            } else if let Some(spi) = BOARD.spi_display {
                let _ = writeln!(out, "spi-lcd {}x{} rgb565", spi.width, spi.height);
            } else {
                #[cfg(feature = "chip-esp32s3")]
                if let Some(rgb) = BOARD.rgb_display {
                    let _ = writeln!(out, "rgb565-lcd {}x{}", rgb.width, rgb.height);
                    return Ok(());
                }
                let _ = writeln!(out, "none");
            }
            Ok(())
        }
        "/dev/flash0" | "dev/flash0" => {
            let (files, bytes, offset) = storage::stats();
            let _ = writeln!(
                out,
                "size={}MiB config_offset=0x0000E000 storage_partition={:#010X} home_files={}/{} home_bytes={}",
                BOARD.flash_mb,
                offset,
                files,
                storage::MAX_FILES,
                bytes
            );
            Ok(())
        }
        other => {
            if let Some(name) = strip_home_prefix(other) {
                let mut buf = vec![0u8; storage::MAX_FILE_SIZE];
                let len = storage::read(name, &mut buf)?;
                write_text_or_binary(out, &buf[..len]);
                return Ok(());
            }
            if let Some(name) = strip_sd_prefix(other) {
                let buf = crate::drivers::sdcard::read_file_bounded(name, storage::MAX_FILE_SIZE)?;
                write_text_or_binary(out, &buf);
                if let Some(sz) = crate::drivers::sdcard::file_size(name) {
                    if (sz as usize) > buf.len() {
                        let _ = writeln!(out, "... (truncated to {} of {} B)", buf.len(), sz);
                    }
                }
                return Ok(());
            }
            if let Some(id) = strip_apps_prefix(other) {
                let mut buf = vec![0u8; pkg::MAX_CODE_SIZE];
                let (entry, len) = pkg::read_code(id, &mut buf)?;
                let _ = writeln!(
                    out,
                    "# app={} title=\"{}\" bytes={}",
                    entry.id_str(),
                    entry.title_str(),
                    len
                );
                write_text_or_binary(out, &buf[..len]);
                return Ok(());
            }
            Err("no such file")
        }
    }
}

fn write_text_or_binary<W: Write>(out: &mut W, data: &[u8]) {
    let text_opt = match core::str::from_utf8(data) {
        Ok(t) => Some(t),
        // Preserve valid UTF-8 prefix when a bounded 4 KiB read splits a trailing codepoint.
        Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 => {
            core::str::from_utf8(&data[..e.valid_up_to()]).ok()
        }
        Err(_) => None,
    };
    if let Some(text) = text_opt {
        let _ = write!(out, "{}", text);
        if !text.ends_with('\n') {
            let _ = writeln!(out);
        }
    } else {
        let _ = writeln!(out, "<binary {} bytes>", data.len());
    }
}

/// Extract filename from `/sd/<name>` or `sd/<name>`.
pub fn strip_sd_prefix(path: &str) -> Option<&str> {
    let p = normalize(path);
    p.strip_prefix("/sd/").or_else(|| p.strip_prefix("sd/"))
}

/// Extract filename from `/home/<name>` or `home/<name>`.
pub fn strip_home_prefix(path: &str) -> Option<&str> {
    let p = normalize(path);
    p.strip_prefix("/home/").or_else(|| p.strip_prefix("home/"))
}

/// Extract package id from `/apps/<id>` or `apps/<id>`.
pub fn strip_apps_prefix(path: &str) -> Option<&str> {
    let p = normalize(path);
    p.strip_prefix("/apps/").or_else(|| p.strip_prefix("apps/"))
}

/// Write a file under `/home/<name>`.
pub fn write_file(path: &str, data: &[u8]) -> Result<(), &'static str> {
    let name = strip_home_prefix(path).ok_or("writable path must be under /home/<name>")?;
    storage::write(name, data)
}

/// Copy a readable VFS, `/home/<name>`, or `/sd/<name>` file into `/home/<dst>` (max 4096 B).
pub fn copy_file(src: &str, dst: &str) -> Result<usize, &'static str> {
    let dst_name = strip_home_prefix(dst).ok_or("destination must be under /home/<name>")?;
    let s = normalize(src);
    if let Some(name) = strip_home_prefix(s) {
        let mut buf = vec![0u8; storage::MAX_FILE_SIZE];
        let n = storage::read(name, &mut buf)?;
        storage::write(dst_name, &buf[..n])?;
        return Ok(n);
    }
    if let Some(name) = strip_sd_prefix(s) {
        if let Some(sz) = crate::drivers::sdcard::file_size(name) {
            if (sz as usize) > storage::MAX_FILE_SIZE {
                return Err("source exceeds 4096 B flash limit");
            }
        }
        let buf = crate::drivers::sdcard::read_file_bounded(name, storage::MAX_FILE_SIZE + 1)?;
        if buf.len() > storage::MAX_FILE_SIZE {
            return Err("source exceeds 4096 B flash limit");
        }
        storage::write(dst_name, &buf)?;
        return Ok(buf.len());
    }
    let mut text = String::new();
    read_file(s, &mut text)?;
    if text.len() > storage::MAX_FILE_SIZE {
        return Err("source exceeds 4096 B flash limit");
    }
    storage::write(dst_name, text.as_bytes())?;
    Ok(text.len())
}

/// Delete a file under `/home/<name>` or uninstall `/apps/<id>`.
pub fn remove_file(path: &str) -> Result<(), &'static str> {
    if let Some(id) = strip_apps_prefix(path) {
        return pkg::remove(id);
    }
    let name = strip_home_prefix(path).ok_or("path must be under /home/<name> or /apps/<id>")?;
    storage::remove(name)
}
