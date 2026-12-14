//! Flash filesystem capability provider (`fs:*`, `{fs_files}`, `{fs_free}`, `{apps_count}`).

use core::fmt::Write;

use crate::kernel::{pkg, storage};

use super::AppProvider;
use super::super::canvas::FmtBuf;

pub struct FsProvider;

impl AppProvider for FsProvider {
    fn namespace(&self) -> &'static str {
        "fs"
    }

    fn resolve_var(&self, tag: &str, out: &mut FmtBuf<96>) -> bool {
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

    fn handle_action(&self, cmd: &str) -> Option<&'static str> {
        if let Some(name) = cmd.strip_prefix("rm:") {
            return match storage::remove(name) {
                Ok(()) => Some("File removed"),
                Err(e) => Some(e),
            };
        }
        None
    }
}
