//! System & scheduler OS service (`sys:*`, `{tasks}`, `{services}`, `{heap_pct}`).

use core::fmt::Write;

use crate::kernel::{app_vm, dmesg, executor, heap, pkg, service, storage};

use super::OsService;

pub struct SysService;

/// Return `true` if `name` is an essential kernel/driver task that must not be terminated.
pub fn is_protected_task(name: &str) -> bool {
    matches!(
        name,
        "gui"
            | "shell"
            | "net"
            | "net-c6"
            | "eth-p4"
            | "wifi"
            | "wifi-auto"
            | "ble"
            | "idle"
            | "touch"
            | "button"
            | "usb-remote"
            | "heartbeat"
            | "housekeeping"
    )
}

/// Terminate user task `id` unless it is an essential OS driver/kernel task.
pub fn kill_task(id: u32) -> Result<&'static str, &'static str> {
    let tasks = executor::EXECUTOR.task_info();
    if let Some(t) = tasks.iter().find(|t| t.id == id) {
        if is_protected_task(t.name) {
            return Err("Protected system task");
        }
    }
    if executor::EXECUTOR.kill(id) {
        Ok("Task terminated")
    } else {
        Err("Task already finished")
    }
}

/// Launch any React Native app by ID (installed in Flash `/apps` or built-in system `.eapp`).
pub fn open_rn_app(app_id: &str) -> Option<&'static str> {
    if pkg::launch(app_id).is_ok() {
        #[cfg(feature = "has-display")]
        {
            crate::gui::set_screen(crate::gui::Screen::AppHost);
            crate::gui::trigger_transition(crate::gui::anim::TransitionKind::AppOpen);
        }
        return None;
    }
    if app_id != "store" && pkg::launch("store").is_ok() {
        #[cfg(feature = "has-display")]
        {
            crate::gui::set_screen(crate::gui::Screen::AppHost);
            crate::gui::trigger_transition(crate::gui::anim::TransitionKind::AppOpen);
        }
    }
    Some("Install app from Store")
}

impl OsService for SysService {
    fn name(&self) -> &'static str {
        "sys"
    }

    fn kind(&self) -> &'static str {
        "system"
    }

    fn detail(&self) -> &'static str {
        "App launcher, tasks & heap"
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "tasks" => {
                let n = executor::EXECUTOR.task_info().len();
                let _ = write!(out, "{} tasks", n);
                true
            }
            "services" => {
                let n = service::count();
                let _ = write!(out, "{} svcs", n);
                true
            }
            "heap_pct" => {
                let st = heap::stats();
                let pct = if st.total == 0 { 0 } else { (st.used * 100) / st.total };
                let _ = write!(out, "{}%", pct);
                true
            }
            "recent_count" => {
                let (_, n) = pkg::recent_list();
                let _ = write!(out, "{}", n);
                true
            }
            "ram_free" => {
                let st = heap::stats();
                let free_kib = st.total.saturating_sub(st.used) / 1024;
                let _ = write!(out, "{} KiB free", free_kib);
                true
            }
            "os_ver" => {
                let _ = out.write_str("esp32-os 0.1.0");
                true
            }
            "dmesg_used" => {
                let (used, cap) = dmesg::stats();
                let _ = write!(out, "{}/{} B", used, cap);
                true
            }
            "dmesg_pct" => {
                let (used, cap) = dmesg::stats();
                let pct = if cap == 0 { 0 } else { (used * 100) / cap };
                let _ = write!(out, "{}%", pct);
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if let Some(app_id) = cmd.strip_prefix("app:") {
            return open_rn_app(app_id);
        }
        if let Some(arg) = cmd.strip_prefix("kill:") {
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let raw = super::resolve_arg(arg, &mut buf);
            let id_str = raw.strip_prefix('#').unwrap_or(raw).split_whitespace().next().unwrap_or("");
            let Ok(id) = id_str.parse::<u32>() else {
                return Some("Select a task first");
            };
            return Some(match kill_task(id) {
                Ok(msg) | Err(msg) => msg,
            });
        }
        match cmd {
            "tasks" => open_rn_app("tasks"),
            "dashboard" => open_rn_app("sysmon"),
            "settings" => open_rn_app("settings"),
            "spawn" => {
                #[cfg(feature = "has-display")]
                crate::gui::spawn_counter_app();
                None
            }
            "reap" => {
                let n = executor::EXECUTOR.reap();
                if n > 0 {
                    Some("Reaped finished tasks")
                } else {
                    Some("No finished tasks")
                }
            }
            "clear_recent" => {
                pkg::recent_clear();
                Some("Cleared recent apps")
            }
            "clear_dmesg" => {
                dmesg::clear();
                #[cfg(feature = "has-display")]
                crate::gui::mark_dirty();
                Some("Cleared kernel log")
            }
            "save_dmesg" => {
                let mut raw = alloc::string::String::new();
                dmesg::dump(&mut raw);
                let b = raw.as_bytes();
                let mut start = b.len().saturating_sub(storage::MAX_FILE_SIZE);
                if start > 0 {
                    if let Some(nl) = b[start..].iter().position(|&c| c == b'\n') {
                        start += nl + 1;
                    }
                }
                let tail = &b[start..];
                match storage::write("dmesg.log", tail) {
                    Ok(()) => Some("Saved /home/dmesg.log"),
                    Err(e) => Some(e),
                }
            }
            _ => None,
        }
    }
}
