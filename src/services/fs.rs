//! Flash filesystem OS service (`fs:*`, `{fs_files}`, `{fs_free}`, `{apps_count}`).

use core::fmt::Write;

use crate::kernel::{app_vm, pkg, storage};

use super::OsService;

pub struct FsService;

fn preview_to_str_state(key: &str, raw: &[u8]) {
    let valid = super::utf8_prefix(raw);
    let mut out = super::StackBuf::<{ app_vm::MAX_STR_LEN }>::new();
    let mut prev_space = true;
    let mut tmp = [0u8; 4];
    for ch in valid.chars() {
        let mapped = if ch == '\r' || ch == '\n' || ch == '\t' || ch == ' ' {
            if prev_space {
                continue;
            }
            prev_space = true;
            ' '
        } else if (ch as u32) < 0x20 || ch == '\u{7f}' {
            continue;
        } else {
            prev_space = false;
            ch
        };
        let _ = out.write_str(mapped.encode_utf8(&mut tmp));
    }
    app_vm::set_str(key, out.as_str().trim_end());
}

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
                        expanded.push_str(super::utf8_prefix(&vbuf[..n]));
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
                let sd_size = crate::drivers::sdcard::file_size(file).unwrap_or(0) as usize;
                let mut buf = [0u8; app_vm::MAX_STR_LEN];
                return match crate::drivers::sdcard::read_file(file, &mut buf) {
                    Ok(n) => {
                        preview_to_str_state(key, &buf[..n]);
                        Some(if sd_size > app_vm::MAX_STR_LEN {
                            "Loaded SD preview"
                        } else {
                            "Loaded from SD card"
                        })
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
        fn sanitize_flash_name(raw: &str, out: &mut [u8; storage::MAX_NAME_LEN]) -> usize {
            let mut len = 0usize;
            for &b in raw.trim().as_bytes() {
                if len >= out.len() {
                    break;
                }
                let mapped = if (0x21..=0x7E).contains(&b) && b != b'/' {
                    b
                } else {
                    b'_'
                };
                out[len] = mapped;
                len += 1;
            }
            len
        }
        fn strip_eapp_ext(file: &str) -> &str {
            let b = file.as_bytes();
            if b.len() > 5 && b[b.len() - 5..].eq_ignore_ascii_case(b".eapp") {
                &file[..file.len() - 5]
            } else if b.len() > 4 && b[b.len() - 4..].eq_ignore_ascii_case(b".eap") {
                &file[..file.len() - 4]
            } else {
                file
            }
        }
        fn sanitize_pkg_id(stem: &str, out: &mut [u8; pkg::MAX_ID_LEN]) -> usize {
            let mut len = 0usize;
            let mut prev_sep = true;
            for &b in stem.as_bytes() {
                if len >= out.len() {
                    break;
                }
                if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
                    out[len] = b.to_ascii_lowercase();
                    len += 1;
                    prev_sep = false;
                } else if !prev_sep {
                    out[len] = b'-';
                    len += 1;
                    prev_sep = true;
                }
            }
            while len > 0 && out[len - 1] == b'-' {
                len -= 1;
            }
            if len == 0 {
                let fb = b"sdapp";
                out[..fb.len()].copy_from_slice(fb);
                return fb.len();
            }
            len
        }
        if let Some(arg) = cmd.strip_prefix("sd_import:") {
            let mut fbuf = [0u8; app_vm::MAX_STR_LEN];
            let file = super::resolve_arg(arg, &mut fbuf);
            if file.is_empty() || file.starts_with("Tap ") {
                return Some("Select an SD file first");
            }
            let mut dst_buf = [0u8; storage::MAX_NAME_LEN];
            let dst_len = sanitize_flash_name(file, &mut dst_buf);
            let dst = core::str::from_utf8(&dst_buf[..dst_len]).unwrap_or("sd_file");
            return match sd_read_checked(file, storage::MAX_FILE_SIZE, "File exceeds 4 KiB /home limit") {
                Ok(buf) => match storage::write(dst, &buf) {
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
            let stem = strip_eapp_ext(file).trim();
            let mut id_buf = [0u8; pkg::MAX_ID_LEN];
            let id_len = sanitize_pkg_id(stem, &mut id_buf);
            let id = core::str::from_utf8(&id_buf[..id_len]).unwrap_or("sdapp");
            let mut title_len = stem.len().min(pkg::MAX_TITLE_LEN);
            while title_len > 0 && !stem.is_char_boundary(title_len) {
                title_len -= 1;
            }
            let title = if title_len > 0 { &stem[..title_len] } else { id };
            return match pkg::install(id, title, 0x05BF, &buf[..n]) {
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
                return match storage::read_prefix(file, &mut buf) {
                    Ok((n, total)) => {
                        preview_to_str_state(key, &buf[..n]);
                        Some(if total > app_vm::MAX_STR_LEN {
                            "Loaded Flash preview"
                        } else {
                            "Loaded from Flash"
                        })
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
