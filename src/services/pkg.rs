//! Package Manager & App Store OS service (`pkg:*`, `{pkg_count}`, `{pkg_installed}`, `{pkg_remote}`, `{pkg_repo}`, `{pkg_status}`).

use core::fmt::Write;

use crate::kernel::{app_vm, pkg};

use super::OsService;

pub struct PkgService;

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
                let (host, port, base, use_tls) = pkg::repo_info();
                let scheme = if use_tls { "https" } else { "http" };
                let def_port = if use_tls { 443 } else { 80 };
                if port == def_port {
                    let _ = write!(out, "{}://{}{}", scheme, host, base);
                } else {
                    let _ = write!(out, "{}://{}:{}{}", scheme, host, port, base);
                }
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
        fn with_app_id(
            arg: &str,
            f: impl FnOnce(&str) -> Option<&'static str>,
        ) -> Option<&'static str> {
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let id = super::resolve_arg(arg, &mut buf);
            if id.is_empty() || id.starts_with("Tap ") {
                return Some("Select an app first");
            }
            f(id)
        }
        if cmd == "sync" {
            return match pkg::spawn_update() {
                Ok(()) => Some("Syncing remote repo..."),
                Err(e) => Some(e),
            };
        }
        if let Some(rest) = cmd.strip_prefix("repo:") {
            let has_scheme = (rest.len() >= 7 && rest.as_bytes()[..7].eq_ignore_ascii_case(b"http://"))
                || (rest.len() >= 8 && rest.as_bytes()[..8].eq_ignore_ascii_case(b"https://"));
            let (host_arg, port_arg) = if has_scheme {
                (rest, "")
            } else {
                rest.split_once(':').unwrap_or((rest, ""))
            };
            let mut hbuf = [0u8; app_vm::MAX_STR_LEN];
            let mut pbuf = [0u8; app_vm::MAX_STR_LEN];
            let host = super::resolve_arg(host_arg, &mut hbuf);
            let port_s = super::resolve_arg(port_arg, &mut pbuf);
            let port_opt = (!port_s.trim().is_empty()).then_some(port_s);
            return match pkg::set_repo_from_spec(host, port_opt, None) {
                Ok(_) => Some("Repo server saved"),
                Err(e) => Some(e),
            };
        }
        if let Some(arg) = cmd.strip_prefix("install:") {
            return with_app_id(arg, |id| match pkg::spawn_install_remote(id) {
                Ok(()) => Some("Downloading app..."),
                Err(e) => Some(e),
            });
        }
        if let Some(arg) = cmd.strip_prefix("remove:") {
            return with_app_id(arg, |id| match pkg::remove(id) {
                Ok(()) => Some("App removed"),
                Err(e) => Some(e),
            });
        }
        if let Some(arg) = cmd.strip_prefix("open:") {
            return with_app_id(arg, super::sys::open_rn_app);
        }
        None
    }
}
