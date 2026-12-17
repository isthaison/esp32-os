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
                let (used, _, _) = storage::stats();
                let _ = write!(out, "{}/{} files", used, storage::MAX_FILES);
                true
            }
            "int_storage" => {
                let (used, _, _) = storage::stats();
                let _ = write!(
                    out,
                    "Flash: {}/{} files ({} apps)",
                    used,
                    storage::MAX_FILES,
                    pkg::count()
                );
                true
            }
            "ext_storage" | "sd_storage" => {
                let sd = crate::drivers::sdcard::info();
                if sd.mounted {
                    if sd.capacity_mib >= 1024 {
                        let _ = write!(
                            out,
                            "SD: {}.{} GiB ({}, {} files)",
                            sd.capacity_mib / 1024,
                            ((sd.capacity_mib % 1024) * 10) / 1024,
                            sd.fs_kind,
                            sd.file_count
                        );
                    } else {
                        let _ = write!(out, "SD: {} MiB ({}, {} files)", sd.capacity_mib, sd.fs_kind, sd.file_count);
                    }
                } else {
                    let _ = out.write_str("No SD Card");
                }
                true
            }
            "fs_free" => {
                let (_, used_b, _) = storage::stats();
                let total_b = storage::MAX_FILES * storage::MAX_FILE_SIZE;
                let free_b = total_b.saturating_sub(used_b);
                let _ = write!(out, "{} KiB", free_b / 1024);
                true
            }
            "apps_count" => {
                let _ = write!(out, "{}", pkg::count());
                true
            }
            "fs_list" => {
                let files = storage::list();
                let mut shown = 0usize;
                for entry in files.iter().flatten() {
                    if shown >= 5 {
                        let _ = out.write_str(", ...");
                        break;
                    }
                    if shown > 0 {
                        let _ = out.write_str(", ");
                    }
                    let _ = write!(out, "{}({}B)", entry.name_str(), entry.size);
                    shown += 1;
                }
                if shown == 0 {
                    let _ = out.write_str("No files in /home");
                }
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if cmd == "mount_sd" {
            return match crate::drivers::sdcard::remount() {
                Ok(_) => Some("SD card mounted (/sd)"),
                Err(e) => Some(e),
            };
        }
        if let Some(rest) = cmd.strip_prefix("append:") {
            if let Some((file_arg, payload)) = rest.split_once(':') {
                let mut fbuf = [0u8; app_vm::MAX_STR_LEN];
                let file = super::resolve_arg(file_arg, &mut fbuf);
                if file.is_empty() {
                    return Some("Enter a filename first");
                }
                let mut expanded = alloc::string::String::new();
                if payload.contains('{') {
                    super::expand_vars(payload, &mut expanded);
                } else {
                    let mut vbuf = [0u8; app_vm::MAX_STR_LEN];
                    if let Some(n) = app_vm::read_str(payload.trim(), &mut vbuf) {
                        if let Ok(s) = core::str::from_utf8(&vbuf[..n]) {
                            expanded.push_str(s);
                        }
                    } else {
                        expanded.push_str(payload);
                    }
                }
                return match storage::append_line(file, expanded.as_bytes()) {
                    Ok(()) => Some("Appended to Flash"),
                    Err(e) => Some(e),
                };
            }
        }
        if let Some(rest) = cmd.strip_prefix("save:") {
            if let Some((file_arg, key)) = rest.split_once(':') {
                let mut fbuf = [0u8; app_vm::MAX_STR_LEN];
                let file = super::resolve_arg(file_arg, &mut fbuf);
                if file.is_empty() {
                    return Some("Enter a filename first");
                }
                let mut buf = [0u8; app_vm::MAX_STR_LEN];
                let len = app_vm::read_str(key, &mut buf).unwrap_or(0);
                return match storage::write(file, &buf[..len]) {
                    Ok(()) => Some("Saved to Flash"),
                    Err(e) => Some(e),
                };
            }
        }
        if let Some(rest) = cmd.strip_prefix("sd_load:") {
            if let Some((file_arg, key)) = rest.split_once(':') {
                let mut fbuf = [0u8; app_vm::MAX_STR_LEN];
                let file = super::resolve_arg(file_arg, &mut fbuf);
                if file.is_empty() {
                    return Some("Select an SD file first");
                }
                let mut buf = [0u8; app_vm::MAX_STR_LEN];
                return match crate::drivers::sdcard::read_file(file, &mut buf) {
                    Ok(n) => {
                        let txt = core::str::from_utf8(&buf[..n]).unwrap_or("");
                        app_vm::set_str(key, txt);
                        Some("Loaded from SD card")
                    }
                    Err(e) => {
                        app_vm::set_str(key, "");
                        Some(e)
                    }
                };
            }
        }
        fn sd_read_checked(
            file: &str,
            max_bytes: usize,
            too_big_msg: &'static str,
        ) -> Result<alloc::vec::Vec<u8>, &'static str> {
            if let Some(sz) = crate::drivers::sdcard::file_size(file) {
                if (sz as usize) > max_bytes {
                    return Err(too_big_msg);
                }
            }
            crate::drivers::sdcard::read_file_bounded(file, max_bytes)
        }
        if let Some(arg) = cmd.strip_prefix("sd_import:") {
            let mut fbuf = [0u8; app_vm::MAX_STR_LEN];
            let file = super::resolve_arg(arg, &mut fbuf);
            if file.is_empty() {
                return Some("Select an SD file first");
            }
            return match sd_read_checked(file, storage::MAX_FILE_SIZE, "File exceeds 4 KiB /home limit") {
                Ok(buf) => match storage::write(file, &buf) {
                    Ok(()) => Some("Imported to /home"),
                    Err(e) => Some(e),
                },
                Err(e) => Some(e),
            };
        }
        if let Some(arg) = cmd.strip_prefix("sd_install:") {
            let mut fbuf = [0u8; app_vm::MAX_STR_LEN];
            let file = super::resolve_arg(arg, &mut fbuf);
            if file.is_empty() || file.starts_with("Tap ") {
                return Some("Select an .eapp file first");
            }
            let buf = match sd_read_checked(file, pkg::MAX_CODE_SIZE, ".eapp exceeds 3968 B limit") {
                Ok(b) if !b.is_empty() => b,
                Ok(_) => return Some("Empty .eapp file"),
                Err(e) => return Some(e),
            };
            let n = buf.len();
            // Strip `.eapp` / `.EAPP` extension and lowercase FAT 8.3 names cleanly
            let stem = file
                .strip_suffix(".eapp")
                .or_else(|| file.strip_suffix(".EAPP"))
                .unwrap_or(file);
            let mut id_buf = [0u8; pkg::MAX_ID_LEN];
            let mut id_len = 0usize;
            for &b in stem.as_bytes() {
                if id_len >= pkg::MAX_ID_LEN {
                    break;
                }
                id_buf[id_len] = b.to_ascii_lowercase();
                id_len += 1;
            }
            let id = core::str::from_utf8(&id_buf[..id_len]).unwrap_or("sdapp");
            return match pkg::install(id, id, 0x05BF, &buf[..n]) {
                Ok(()) => {
                    app_vm::reset();
                    let _ = pkg::launch(id);
                    #[cfg(feature = "has-display")]
                    {
                        crate::gui::set_screen(crate::gui::Screen::AppHost);
                        crate::gui::mark_dirty();
                    }
                    Some("Installed & launched app")
                }
                Err(e) => Some(e),
            };
        }
        if let Some(rest) = cmd.strip_prefix("load:") {
            if let Some((file_arg, key)) = rest.split_once(':') {
                let mut fbuf = [0u8; app_vm::MAX_STR_LEN];
                let file = super::resolve_arg(file_arg, &mut fbuf);
                if file.is_empty() {
                    return Some("Select a file first");
                }
                let mut buf = [0u8; app_vm::MAX_STR_LEN];
                return match storage::read(file, &mut buf) {
                    Ok(n) => {
                        let txt = core::str::from_utf8(&buf[..n]).unwrap_or("");
                        app_vm::set_str(key, txt);
                        Some("Loaded from Flash")
                    }
                    Err(e) => {
                        app_vm::set_str(key, "");
                        Some(e)
                    }
                };
            }
        }
        if let Some(arg) = cmd.strip_prefix("rm:") {
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let name = super::resolve_arg(arg, &mut buf);
            if name.is_empty() {
                return Some("Select a file first");
            }
            return match storage::remove(name) {
                Ok(()) => Some("File removed"),
                Err(e) => Some(e),
            };
        }
        None
    }
}
