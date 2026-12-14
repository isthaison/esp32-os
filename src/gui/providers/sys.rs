//! System & scheduler telemetry provider (`sys:*`, `{tasks}`, `{services}`, `{heap_pct}`).

use core::fmt::Write;

use crate::kernel::{executor, heap, service};

use super::AppProvider;
use super::super::canvas::FmtBuf;
use super::super::{Screen, set_screen, spawn_counter_app};

pub struct SysProvider;

impl AppProvider for SysProvider {
    fn namespace(&self) -> &'static str {
        "sys"
    }

    fn resolve_var(&self, tag: &str, out: &mut FmtBuf<96>) -> bool {
        match tag {
            "tasks" => {
                let n = executor::EXECUTOR.task_info().len();
                let _ = write!(out, "{} tasks", n);
                true
            }
            "services" => {
                let n = service::list().len();
                let _ = write!(out, "{} svcs", n);
                true
            }
            "heap_pct" => {
                let st = heap::stats();
                let pct = if st.total == 0 { 0 } else { (st.used * 100) / st.total };
                let _ = write!(out, "{}%", pct);
                true
            }
            _ => false,
        }
    }

    fn handle_action(&self, cmd: &str) -> Option<&'static str> {
        if let Some(app_id) = cmd.strip_prefix("app:") {
            if crate::kernel::pkg::launch(app_id).is_ok() {
                set_screen(Screen::AppHost);
                return None;
            }
            set_screen(Screen::Store);
            return Some("Install app from Store");
        }
        match cmd {
            "tasks" => {
                if crate::kernel::pkg::launch("tasks").is_ok() {
                    set_screen(Screen::AppHost);
                    None
                } else {
                    set_screen(Screen::Store);
                    Some("Install 'tasks' from Store")
                }
            }
            "dashboard" => {
                if crate::kernel::pkg::launch("sysmon").is_ok() {
                    set_screen(Screen::AppHost);
                    None
                } else {
                    set_screen(Screen::Store);
                    Some("Install 'sysmon' from Store")
                }
            }
            "settings" => {
                if crate::kernel::pkg::launch("settings").is_ok() {
                    set_screen(Screen::AppHost);
                    None
                } else {
                    set_screen(Screen::Store);
                    Some("Install 'settings' from Store")
                }
            }
            "spawn" => {
                spawn_counter_app();
                None
            }
            _ => None,
        }
    }
}
