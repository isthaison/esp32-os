//! Flash filesystem OS service (`fs:*`, `{fs_files}`, `{fs_free}`, `{apps_count}`).

use core::fmt::Write;

use crate::kernel::{app_vm, pkg, storage};

use super::OsService;

pub struct FsService;

impl OsService for FsService {
    fn name(&self) -> &'static str {
        "fs"
    }

    fn kind(&self) -> &'static str {
        "storage"
    }

    fn detail(&self) -> &'static str {
        "Flash /home & /apps storage"
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "fs_files" => {
                let (used, total, _) = storage::stats();
                let _ = write!(out, "{}/{} files", used, total);
                true
            }
            "fs_free" => {
                let (_, _, free_b) = storage::stats();
                let _ = write!(out, "{} KiB", free_b / 1024);
                true
            }
            "apps_count" => {
                let _ = write!(out, "{}", pkg::count());
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if let Some(rest) = cmd.strip_prefix("save:") {
            if let Some((file, key)) = rest.split_once(':') {
                let mut buf = [0u8; app_vm::MAX_STR_LEN];
                let len = app_vm::read_str(key, &mut buf).unwrap_or(0);
                return match storage::write(file, &buf[..len]) {
                    Ok(()) => Some("Saved to Flash"),
                    Err(e) => Some(e),
                };
            }
        }
        if let Some(rest) = cmd.strip_prefix("load:") {
            if let Some((file, key)) = rest.split_once(':') {
                let mut buf = [0u8; app_vm::MAX_STR_LEN];
                return match storage::read(file, &mut buf) {
                    Ok(n) => {
                        let txt = core::str::from_utf8(&buf[..n]).unwrap_or("");
                        app_vm::set_str(key, txt);
                        Some("Loaded from Flash")
                    }
                    Err(e) => Some(e),
                };
            }
        }
        if let Some(name) = cmd.strip_prefix("rm:") {
            return match storage::remove(name) {
                Ok(()) => Some("File removed"),
                Err(e) => Some(e),
            };
        }
        None
    }
}
