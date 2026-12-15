//! Package Manager & App Store OS service (`pkg:*`, `{pkg_count}`, `{pkg_installed}`, `{pkg_remote}`, `{pkg_repo}`, `{pkg_status}`).

use core::fmt::Write;

use crate::kernel::{app_vm, pkg};

use super::OsService;

pub struct PkgService;

fn resolve_arg<'a>(key_or_lit: &'a str, buf: &'a mut [u8; app_vm::MAX_STR_LEN]) -> &'a str {
    match app_vm::read_str(key_or_lit, buf) {
        Some(n) => core::str::from_utf8(&buf[..n]).unwrap_or("").trim(),
        None => key_or_lit.trim(),
    }
}

impl OsService for PkgService {
    fn name(&self) -> &'static str {
        "pkg"
    }

    fn kind(&self) -> &'static str {
        "package"
    }

    fn detail(&self) -> &'static str {
        "EspPkg Store & Flash /apps"
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "pkg_count" => {
                let _ = write!(out, "{} installed", pkg::count());
                true
            }
            "pkg_installed" => {
                let list = pkg::list();
                let mut shown = 0usize;
                for entry in list.iter() {
                    if shown >= 6 {
                        let _ = out.write_str(", ...");
                        break;
                    }
                    if shown > 0 {
                        let _ = out.write_str(", ");
                    }
                    let _ = out.write_str(entry.id_str());
                    shown += 1;
                }
                if shown == 0 {
                    let _ = out.write_str("None — sync & install apps");
                }
                true
            }
            "pkg_remote" => {
                let (remote, count, status) = pkg::remote_catalog();
                if count == 0 {
                    let _ = out.write_str(status);
                } else {
                    let _ = write!(out, "{}: ", count);
                    for (i, item) in remote.iter().take(6).enumerate() {
                        if i > 0 {
                            let _ = out.write_str(", ");
                        }
                        let _ = out.write_str(item.id_str());
                    }
                }
                true
            }
            "pkg_repo" => {
                let (host, port, base) = pkg::repo_info();
                let _ = write!(out, "{}:{}{}", host, port, base);
                true
            }
            "pkg_status" => {
                let (_, _, status) = pkg::remote_catalog();
                let _ = out.write_str(status);
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if cmd == "sync" {
            return match pkg::spawn_update() {
                Ok(()) => Some("Syncing remote repo..."),
                Err(e) => Some(e),
            };
        }
        if let Some(rest) = cmd.strip_prefix("repo:") {
            let (host_arg, port_arg) = rest.split_once(':').unwrap_or((rest, "8088"));
            let mut hbuf = [0u8; app_vm::MAX_STR_LEN];
            let mut pbuf = [0u8; app_vm::MAX_STR_LEN];
            let host = resolve_arg(host_arg, &mut hbuf);
            let port_s = resolve_arg(port_arg, &mut pbuf);
            if host.is_empty() {
                return Some("Enter repo host IP first");
            }
            let is_official = host.eq_ignore_ascii_case("isthaison.github.io");
            let port = if port_s.is_empty() {
                if is_official { 443 } else { 8088 }
            } else {
                match port_s.parse::<u16>() {
                    Ok(p) if p > 0 => p,
                    _ => return Some("Invalid port (1..65535)"),
                }
            };
            let base = if is_official {
                "/esp32-os/store/"
            } else {
                "/"
            };
            pkg::set_repo(host, port, base);
            return Some("Repo server saved");
        }
        if let Some(arg) = cmd.strip_prefix("install:") {
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let id = resolve_arg(arg, &mut buf);
            if id.is_empty() {
                return Some("Enter app ID first");
            }
            return match pkg::spawn_install_remote(id) {
                Ok(()) => Some("Downloading app..."),
                Err(e) => Some(e),
            };
        }
        if let Some(arg) = cmd.strip_prefix("remove:") {
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let id = resolve_arg(arg, &mut buf);
            if id.is_empty() {
                return Some("Enter app ID first");
            }
            return match pkg::remove(id) {
                Ok(()) => Some("App removed"),
                Err(e) => Some(e),
            };
        }
        if let Some(arg) = cmd.strip_prefix("open:") {
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let id = resolve_arg(arg, &mut buf);
            if id.is_empty() {
                return Some("Enter app ID first");
            }
            return super::sys::open_rn_app(id);
        }
        None
    }
}
