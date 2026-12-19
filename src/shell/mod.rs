//! An interactive shell on the serial console.
//!
//! The shell is polled from the kernel main loop, not run as a task: it is part
//! of the kernel's "user interface". Commands can spawn tasks, inspect the
//! scheduler and the heap, and crash the kernel on purpose.

use alloc::vec::Vec;

use crate::drivers::console;
use crate::kernel::{VERSION, executor, heap, time};

const MAX_LINE: usize = 256;

static SHELL: crate::kernel::sync::Mutex<Shell> = crate::kernel::sync::Mutex::new(Shell::new());

pub struct Shell {
    line: [u8; MAX_LINE],
    len: usize,
    skip_lf: bool,
    escape: u8,
    cwd: [u8; 32],
    cwd_len: usize,
}

impl Shell {
    const fn new() -> Self {
        let mut cwd = [0u8; 32];
        cwd[0] = b'/';
        Self {
            line: [0; MAX_LINE],
            len: 0,
            skip_lf: false,
            escape: 0,
            cwd,
            cwd_len: 1,
        }
    }

    fn push(&mut self, byte: u8) {
        if self.len < MAX_LINE {
            self.line[self.len] = byte;
            self.len += 1;
        }
    }

    fn take_line(&mut self) -> Option<Vec<u8>> {
        if self.len == 0 {
            return None;
        }
        let line = self.line[..self.len].to_vec();
        self.len = 0;
        Some(line)
    }
}

/// Print the shell prompt.
pub fn prompt() {
    console::print_fmt(format_args!("\r\n\x1b[32m{}\x1b[0m> ", crate::kernel::NAME));
}

/// Print a short banner at boot.
pub fn banner() {
    let board = &crate::board::BOARD;
    console::print_fmt(format_args!(
        "\r\n\x1b[36m{} {}\x1b[0m - bare-metal {} kernel\r\n\
         Board: {} ({})\r\n\
         Type 'help' for a list of commands.\r\n",
        crate::kernel::NAME,
        VERSION,
        board.chip,
        board.name,
        board.manufacturer,
    ));
}

/// Consume a byte from the UART.
pub fn feed_byte(byte: u8) {
    // Ignore ANSI escape sequences (arrow keys, ...) so they do not end up in
    // the command line.
    if SHELL.with(|shell| shell.escape) > 0 {
        SHELL.with(|shell| shell.escape -= 1);
        return;
    }

    match byte {
        b'\x1b' => {
            SHELL.with(|shell| shell.escape = 2);
            return;
        }
        b'\r' => {
            SHELL.with(|shell| shell.skip_lf = true);
            submit();
        }
        b'\n' => {
            let skip = SHELL.with(|shell| {
                if shell.skip_lf {
                    shell.skip_lf = false;
                    true
                } else {
                    false
                }
            });
            if !skip {
                submit();
            }
        }
        0x08 | 0x7f => {
            let removed = SHELL.with(|shell| {
                if shell.len > 0 {
                    shell.len -= 1;
                    true
                } else {
                    false
                }
            });
            if removed {
                console::print_fmt(format_args!("\x08 \x08"));
            }
        }
        b if b.is_ascii_graphic() || b == b' ' => {
            SHELL.with(|shell| {
                shell.skip_lf = false;
                shell.push(b);
            });
            console::write_byte(b);
        }
        b'\t' => {
            // TAB cycles the GUI screens without disturbing the shell line.
            #[cfg(feature = "has-display")]
            crate::gui::next_screen();
        }
        _ => {}
    }
}

fn submit() {
    let line = SHELL.with(|shell| shell.take_line());
    console::print_fmt(format_args!("\r\n"));
    if let Some(line) = line {
        if let Ok(text) = core::str::from_utf8(&line) {
            execute(text.trim());
        }
    }
    prompt();
}

/// Poll the console for bytes and run commands.
pub fn poll() {
    while let Some(byte) = console::read_byte() {
        feed_byte(byte);
    }
}

fn execute(line: &str) {
    let mut parts: [&str; 8] = [""; 8];
    let mut count = 0;
    for token in line.split_whitespace() {
        if count == parts.len() {
            break;
        }
        parts[count] = token;
        count += 1;
    }

    let args = &parts[..count];
    let Some(command) = args.first().copied() else {
        return;
    };

    match command {
        "help" | "?" => cmd_help(),
        "version" | "ver" => console::print_fmt(format_args!(
            "{} {} (bare-metal, no_std)\r\n",
            crate::kernel::NAME,
            VERSION
        )),
        "tasks" | "ps" => cmd_tasks(),
        "services" | "svc" => cmd_services(args),
        "ls" => cmd_ls(args),
        "cd" => cmd_cd(args),
        "pwd" => cmd_pwd(),
        "df" => cmd_df(),
        "cat" => cmd_cat(args),
        "write" => cmd_write(args),
        "cp" => cmd_cp(args),
        "rm" => cmd_rm(args),
        "pkg" => cmd_pkg(args),
        "dmesg" => cmd_cat(&["cat", "/var/log/dmesg"]),
        "uname" => cmd_uname(args),
        "board" => cmd_board(),
        "mem" | "heap" | "free" => cmd_mem(),
        "uptime" => cmd_uptime(),
        "time" => cmd_time(args),
        "ui" => cmd_ui(args),
        "kbd" => cmd_kbd(args),
        "i2c" => cmd_i2c(args),
        "led" => cmd_led(args),
        "rtc" => cmd_rtc(args),
        "audio" => cmd_audio(args),
        "camera" | "cam" => cmd_camera(args),
        "c6" => cmd_c6(args),
        "eth" => cmd_eth(args),
        "wifi" => cmd_wifi(args),
        "net" => cmd_net(args),
        "config" => cmd_config(args),
        "notify" => cmd_notify(args),
        "lock" => cmd_lock(args),
        "alarm" => cmd_alarm(args),
        "gpio" => cmd_gpio(args),
        "remote" => cmd_remote(args),
        "lang" => cmd_lang(args),
        "ble" | "bt" => cmd_ble(args),
        "echo" => console::print_fmt(format_args!(
            "{}\r\n",
            args.get(1..).unwrap_or(&[]).join(" ")
        )),
        "sleep" => cmd_sleep(args),
        "demo" | "spawn" => cmd_demo(args),
        "kill" => cmd_kill(args),
        "clear" | "cls" => console::print_fmt(format_args!("\x1b[2J\x1b[H")),
        "reboot" | "reset" => {
            console::print_fmt(format_args!("Rebooting...\r\n"));
            crate::platform::reboot();
        }
        "panic" => panic!("panic requested from the shell"),
        "" => {}
        other => console::print_fmt(format_args!("Unknown command '{}'. Try 'help'.\r\n", other)),
    }
}

fn cmd_help() {
    console::print_fmt(format_args!(
        "Commands:\r\n\
         \x20 help              show this help\r\n\
         \x20 version           kernel version\r\n\
         \x20 tasks | ps        list scheduler tasks\r\n\
         \x20 services | svc    list registered kernel/driver services\r\n\
         \x20 ls [path]         list VFS directory (/, /proc, /etc, /dev, /var, /home)\r\n\
         \x20 cd [dir] | pwd    change or print working directory\r\n\
         \x20 df                show flash filesystem usage\r\n\
         \x20 cat <path>        read VFS or /home/<file>\r\n\
         \x20 write <path> <tx> write persistent file under /home/<name>\r\n\
         \x20 cp <src> <dst>    copy /sd, /home or VFS file into /home/<dst>\r\n\
         \x20 rm <path>         delete /home/<name> or uninstall /apps/<id>\r\n\
         \x20 pkg <subcmd>      apps: repo|update|search|install|push-begin|list|run|remove\r\n\
         \x20 notify <subcmd>   alerts: list|push <title> <body>|dnd [on|off]|clear\r\n\
         \x20 lock [subcmd]     lock screen: now|unlock|boot [on|off]|autolock <secs>\r\n\
         \x20 alarm [subcmd]    daily alarm: status|set <h> <m>|on|off|snooze|dismiss|test\r\n\
         \x20 gpio [subcmd]     expansion ports: list|high <n>|low <n>|toggle <n>|read <n>|off\r\n\
         \x20 dmesg             print kernel boot & driver log (/var/log/dmesg)\r\n\
         \x20 uname [-a]        print kernel, chip, and board identity\r\n\
         \x20 board             board and chip information\r\n\
         \x20 mem | heap        heap usage\r\n\
         \x20 uptime            time since boot\r\n\
         \x20 echo <text>       print text back\r\n\
         \x20 sleep <ms>        spawn a task that sleeps, then prints\r\n\
         \x20 demo [n] [ms]     spawn n counter tasks (default 3, 1000 ms)\r\n\
         \x20 kill <id>         stop a task\r\n\
         \x20 ui [screen]      show the GUI: status|on|off|next|1-8\r\n\
         \x20 remote <cmd>     remote control: PING|STATE|FRAME|SCREEN|TAP|SWIPE|KEY\r\n\
         \x20 kbd <cmd|text>   external keyboard input: <text>|bs|enter|esc\r\n\
         \x20 audio <cmd>       speaker & mic: status|beep|tone|vol|mic|echo\r\n\
         \x20 camera <cmd>      MIPI-CSI camera: status|info|csi|link\r\n\
         \x20 c6 <cmd>          ESP32-C6 SDIO link: status|reset|ota\r\n\
         \x20 eth [cmd]         RMII Ethernet (P4): status|sync\r\n\
         \x20 wifi <cmd>        Wi-Fi via C6: status|init|mac|scan|connect|disconnect\r\n\
         \x20 ble <cmd>         BLE via C6 HCI: status|reset|addr|scan\r\n\
         \x20 clear             clear the screen\r\n\
         \x20 reboot            reset the chip\r\n\
         \x20 panic             trigger a kernel panic (test)\r\n"
    ));
}

fn cmd_tasks() {
    let tasks = executor::EXECUTOR.task_info();
    console::print_fmt(format_args!(
        "{:>3}  {:<16} {:<9} {:>8}\r\n",
        "ID", "NAME", "STATE", "POLLS"
    ));
    for task in tasks.iter() {
        console::print_fmt(format_args!(
            "{:>3}  {:<16} {:<9} {:>8}\r\n",
            task.id, task.name, task.state, task.polls
        ));
    }
    console::print_fmt(format_args!(
        "{} tasks, {} alive, {} spawned total\r\n",
        tasks.len(),
        executor::EXECUTOR.alive(),
        executor::EXECUTOR.spawned()
    ));
}

fn cmd_services(args: &[&str]) {
    if args.get(1).copied() == Some("call") {
        let action = if args.len() >= 3 && args[2].contains(':') {
            args[2..].join(" ")
        } else if args.len() >= 4 {
            alloc::format!("{}:{}", args[2], args[3..].join(" "))
        } else {
            console::print_fmt(format_args!(
                "usage: svc call <service>:<cmd> | svc call <service> <cmd>\r\n"
            ));
            return;
        };
        match crate::services::dispatch(action.as_str()) {
            Some(Some(msg)) => console::print_fmt(format_args!("ok: {}\r\n", msg)),
            Some(None) => console::print_fmt(format_args!("ok\r\n")),
            None => console::print_fmt(format_args!("unknown service action '{}'\r\n", action)),
        }
        return;
    }
    if args.get(1).copied() == Some("get") {
        if let Some(tag) = args.get(2) {
            let mut out = alloc::string::String::new();
            if crate::services::resolve_var(tag, &mut out) {
                console::print_fmt(format_args!("{} = {}\r\n", tag, out));
            } else {
                console::print_fmt(format_args!("unknown service var '{}'\r\n", tag));
            }
            return;
        }
    }
    let services = crate::kernel::service::list();
    console::print_fmt(format_args!(
        "{:<14} {:<10} {:<9} {}\r\n",
        "UNIT", "KIND", "STATE", "DETAIL"
    ));
    let mut count = 0usize;
    for entry in services.iter().flatten() {
        count += 1;
        console::print_fmt(format_args!(
            "{:<14} {:<10} {:<9} {}\r\n",
            entry.name,
            entry.kind,
            entry.state.as_str(),
            entry.detail
        ));
    }
    console::print_fmt(format_args!("{} services registered\r\n", count));
}

fn current_cwd() -> alloc::string::String {
    SHELL.with(|s| {
        let slice = &s.cwd[..s.cwd_len.min(s.cwd.len())];
        alloc::string::String::from(core::str::from_utf8(slice).unwrap_or("/"))
    })
}

fn set_cwd(path: &str) {
    SHELL.with(|s| {
        let n = path.len().min(s.cwd.len());
        s.cwd[..n].copy_from_slice(&path.as_bytes()[..n]);
        s.cwd_len = n;
    });
}

fn cmd_pwd() {
    let cwd = current_cwd();
    console::print_fmt(format_args!("{}\r\n", cwd));
}

fn cmd_cd(args: &[&str]) {
    let target = args.get(1).copied().unwrap_or("/");
    let cwd = current_cwd();
    let resolved = crate::kernel::vfs::resolve_path(&cwd, target);
    if crate::kernel::vfs::is_dir(&resolved) {
        set_cwd(&resolved);
    } else {
        console::print_fmt(format_args!("cd: {}: not a directory\r\n", target));
    }
}

fn cmd_df() {
    let (files, bytes, offset) = crate::kernel::storage::stats();
    let total_bytes = crate::kernel::storage::MAX_FILES * crate::kernel::storage::MAX_FILE_SIZE;
    let avail_bytes = total_bytes.saturating_sub(bytes);
    console::print_fmt(format_args!(
        "{:<12} {:>7} {:>7} {:>7} {:<8} {}\r\n",
        "FILESYSTEM", "SIZE", "USED", "AVAIL", "FILES", "MOUNT"
    ));
    console::print_fmt(format_args!(
        "{:<12} {:>6}B {:>6}B {:>6}B {:>2}/{:<5} /home [Internal] ({:#X})\r\n",
        "espfs",
        total_bytes,
        bytes,
        avail_bytes,
        files,
        crate::kernel::storage::MAX_FILES,
        offset
    ));
    let sd = crate::drivers::sdcard::info();
    if sd.mounted {
        console::print_fmt(format_args!(
            "{:<12} {:>5}MB {:>7} {:>7} {:>2}       /sd   [External] ({}, {})\r\n",
            "sdcard",
            sd.capacity_mib,
            "-",
            "-",
            sd.file_count,
            sd.fs_kind,
            sd.label_str()
        ));
    } else {
        console::print_fmt(format_args!(
            "{:<12} {:>7} {:>7} {:>7} {:<8} /sd   [External] (not mounted)\r\n",
            "sdcard", "-", "-", "-", "-"
        ));
    }
    console::print_fmt(format_args!(
        "{:<12} {:>6}B {:>6}B {:>6}B {:<8} /etc/config (0xE000)\r\n",
        "nvs-cfg",
        4096,
        core::mem::size_of::<crate::kernel::config::OsConfig>(),
        4096 - core::mem::size_of::<crate::kernel::config::OsConfig>(),
        "1/1"
    ));
}

fn cmd_ls(args: &[&str]) {
    let cwd = current_cwd();
    let resolved = match args.get(1).copied() {
        Some(p) => crate::kernel::vfs::resolve_path(&cwd, p),
        None => cwd,
    };
    if resolved == "/apps" {
        let entries = crate::kernel::pkg::list();
        let mut count = 0usize;
        for entry in entries.iter() {
            count += 1;
            console::print_fmt(format_args!(
                "{:<16} {:<16} {:>4} B\r\n",
                entry.id_str(),
                entry.title_str(),
                entry.code_len
            ));
        }
        if count == 0 {
            console::print_fmt(format_args!("(no apps installed)\r\n"));
        }
        return;
    }
    if resolved == "/home" {
        let entries = crate::kernel::storage::list();
        let mut count = 0usize;
        for entry in entries.iter().flatten() {
            count += 1;
            console::print_fmt(format_args!(
                "{:<24} {:>5} B\r\n",
                entry.name_str(),
                entry.size
            ));
        }
        if count == 0 {
            console::print_fmt(format_args!("(empty)\r\n"));
        }
        return;
    }
    if resolved == "/sd" {
        if !crate::drivers::sdcard::info().mounted {
            let _ = crate::drivers::sdcard::remount();
        }
        let sd = crate::drivers::sdcard::info();
        if !sd.mounted {
            console::print_fmt(format_args!("(sd card not mounted)\r\n"));
            return;
        }
        let (files, count) = crate::drivers::sdcard::list();
        if count == 0 {
            console::print_fmt(format_args!("(empty)\r\n"));
            return;
        }
        for entry in files[..count].iter().flatten() {
            if entry.is_dir {
                console::print_fmt(format_args!("{:<24} {:>7}\r\n", entry.name_str(), "<DIR>"));
            } else {
                console::print_fmt(format_args!("{:<24} {:>5} B\r\n", entry.name_str(), entry.size));
            }
        }
        return;
    }
    match crate::kernel::vfs::list_dir(&resolved) {
        Some(entries) => {
            for (i, name) in entries.iter().enumerate() {
                if i > 0 {
                    console::print_fmt(format_args!("  "));
                }
                console::print_fmt(format_args!("{}", name));
            }
            console::print_fmt(format_args!("\r\n"));
        }
        None => console::print_fmt(format_args!("ls: cannot access '{}': no such directory\r\n", resolved)),
    }
}

fn cmd_cat(args: &[&str]) {
    struct CrlfConsole;
    impl core::fmt::Write for CrlfConsole {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            let mut first = true;
            for part in s.split('\n') {
                if !first {
                    console::print_fmt(format_args!("\r\n"));
                    while console::has_pending() {
                        console::flush();
                    }
                }
                first = false;
                if !part.is_empty() {
                    console::print_fmt(format_args!("{}", part));
                }
            }
            Ok(())
        }
    }

    let Some(arg) = args.get(1).copied() else {
        console::print_fmt(format_args!("usage: cat <path> (try 'ls /proc' or 'ls /etc')\r\n"));
        return;
    };
    let cwd = current_cwd();
    let resolved = crate::kernel::vfs::resolve_path(&cwd, arg);
    let mut out = CrlfConsole;
    if let Err(err) = crate::kernel::vfs::read_file(&resolved, &mut out) {
        console::print_fmt(format_args!("cat: {}: {}\r\n", resolved, err));
    }
}

fn cmd_write(args: &[&str]) {
    let Some(arg) = args.get(1).copied() else {
        console::print_fmt(format_args!("usage: write /home/<name> <text>\r\n"));
        return;
    };
    let cwd = current_cwd();
    let resolved = crate::kernel::vfs::resolve_path(&cwd, arg);
    let content = args.get(2..).unwrap_or(&[]).join(" ");
    match crate::kernel::vfs::write_file(&resolved, content.as_bytes()) {
        Ok(()) => console::print_fmt(format_args!("wrote {} bytes to {}\r\n", content.len(), resolved)),
        Err(err) => console::print_fmt(format_args!("write: {}: {}\r\n", resolved, err)),
    }
}

fn cmd_cp(args: &[&str]) {
    let (Some(src_arg), Some(dst_arg)) = (args.get(1).copied(), args.get(2).copied()) else {
        console::print_fmt(format_args!("usage: cp <src> /home/<name>\r\n"));
        return;
    };
    let cwd = current_cwd();
    let src = crate::kernel::vfs::resolve_path(&cwd, src_arg);
    let dst = crate::kernel::vfs::resolve_path(&cwd, dst_arg);
    match crate::kernel::vfs::copy_file(&src, &dst) {
        Ok(n) => console::print_fmt(format_args!("copied {} -> {} ({} B)\r\n", src, dst, n)),
        Err(err) => console::print_fmt(format_args!("cp: {}\r\n", err)),
    }
}

fn cmd_rm(args: &[&str]) {
    let Some(arg) = args.get(1).copied() else {
        console::print_fmt(format_args!("usage: rm /home/<name>\r\n"));
        return;
    };
    let cwd = current_cwd();
    let resolved = crate::kernel::vfs::resolve_path(&cwd, arg);
    match crate::kernel::vfs::remove_file(&resolved) {
        Ok(()) => console::print_fmt(format_args!("removed {}\r\n", resolved)),
        Err(err) => console::print_fmt(format_args!("rm: {}: {}\r\n", resolved, err)),
    }
}

fn cmd_pkg(args: &[&str]) {
    use crate::kernel::pkg;

    fn pkg_scheme(use_tls: bool) -> &'static str {
        if use_tls { "https" } else { "http" }
    }

    let sub = args.get(1).copied().unwrap_or("list");
    match sub {
        "list" | "ls" => {
            let entries = pkg::list();
            let mut count = 0usize;
            console::print_fmt(format_args!("{:<16} {:<16} {:>6}\r\n", "ID", "TITLE", "SIZE"));
            for e in entries.iter() {
                count += 1;
                console::print_fmt(format_args!(
                    "{:<16} {:<16} {:>5}B\r\n",
                    e.id_str(),
                    e.title_str(),
                    e.code_len
                ));
            }
            console::print_fmt(format_args!("{} installed apps\r\n", count));
        }
        "repo" => {
            if let Some(target) = args.get(2).copied() {
                match pkg::set_repo_from_spec(target, args.get(3).copied(), args.get(4).copied()) {
                    Ok((host, port, base, use_tls)) => console::print_fmt(format_args!(
                        "pkg: repo set to {}://{}:{}{}\r\n",
                        pkg_scheme(use_tls),
                        host,
                        port,
                        base
                    )),
                    Err(e) => console::print_fmt(format_args!("pkg: {}\r\n", e)),
                }
            } else {
                let (host, port, base, use_tls) = pkg::repo_info();
                console::print_fmt(format_args!(
                    "pkg: repo {}://{}:{}{}\r\n",
                    pkg_scheme(use_tls),
                    host,
                    port,
                    base
                ));
            }
        }
        "update" => match pkg::spawn_update() {
            Ok(()) => {
                let (host, port, base, use_tls) = pkg::repo_info();
                console::print_fmt(format_args!(
                    "pkg: syncing {}://{}:{}{}index.json...\r\n",
                    pkg_scheme(use_tls),
                    host,
                    port,
                    base
                ));
            }
            Err(e) => console::print_fmt(format_args!("pkg: update error: {}\r\n", e)),
        },
        "search" | "catalog" => {
            let (remote, count, msg) = pkg::remote_catalog();
            if count == 0 {
                console::print_fmt(format_args!("pkg: {} (run 'pkg update')\r\n", msg));
                return;
            }
            console::print_fmt(format_args!("{:<12} {:<12} {}\r\n", "ID", "TITLE", "DESCRIPTION"));
            for item in remote.iter() {
                let mark = if pkg::is_installed(item.id_str()) { "[installed] " } else { "" };
                console::print_fmt(format_args!(
                    "{:<12} {:<12} {}{}\r\n",
                    item.id_str(),
                    item.title_str(),
                    mark,
                    item.desc_str()
                ));
            }
        }
        "fetch" => {
            let (Some(id), Some(title), Some(host), Some(port_s), Some(path)) = (
                args.get(2).copied(),
                args.get(3).copied(),
                args.get(4).copied(),
                args.get(5).copied(),
                args.get(6).copied(),
            ) else {
                console::print_fmt(format_args!(
                    "usage: pkg fetch <id> <title> <host> <port> <path>\r\n"
                ));
                return;
            };
            let port = port_s.parse::<u16>().unwrap_or(80);
            match pkg::spawn_fetch(id, title, host, port, path) {
                Ok(()) => console::print_fmt(format_args!(
                    "pkg: fetching {}://{}:{}{} -> /apps/{}...\r\n",
                    pkg_scheme(port == 443),
                    host,
                    port,
                    path,
                    id
                )),
                Err(e) => console::print_fmt(format_args!("pkg: fetch error: {}\r\n", e)),
            }
        }
        "install" => {
            let Some(id) = args.get(2).copied() else {
                console::print_fmt(format_args!(
                    "usage: pkg install <id>   OR   pkg install <id> <title> <script_lines_with_;>\r\n"
                ));
                return;
            };
            if args.len() == 3 {
                match pkg::spawn_install_remote(id) {
                    Ok(()) => console::print_fmt(format_args!("pkg: downloading '{}' from repo...\r\n", id)),
                    Err(e) => console::print_fmt(format_args!("pkg: error: {}\r\n", e)),
                }
                return;
            }
            let title = args.get(3).copied().unwrap_or(id);
            let (color, script_start) = match args.get(4).copied().and_then(|s| {
                s.strip_prefix("0x")
                    .or_else(|| s.strip_prefix("0X"))
                    .and_then(|hex| u16::from_str_radix(hex, 16).ok())
            }) {
                Some(c) => (c, 5usize),
                None => (0x05DF, 4usize),
            };
            let raw = args.get(script_start..).unwrap_or(&[]).join(" ");
            let script = if raw.contains("\\n") {
                raw.replace("\\n", "\n")
            } else {
                raw.replace(';', "\n")
            };
            match pkg::install(id, title, color, script.as_bytes()) {
                Ok(()) => {
                    #[cfg(feature = "has-display")]
                    crate::gui::mark_dirty();
                    console::print_fmt(format_args!("pkg: installed '{}' ({} B)\r\n", id, script.len()));
                }
                Err(e) => console::print_fmt(format_args!("pkg: error: {}\r\n", e)),
            }
        }
        "remove" | "rm" | "uninstall" => {
            let Some(id) = args.get(2).copied() else {
                console::print_fmt(format_args!("usage: pkg remove <id>\r\n"));
                return;
            };
            match pkg::remove(id) {
                Ok(()) => {
                    #[cfg(feature = "has-display")]
                    crate::gui::mark_dirty();
                    console::print_fmt(format_args!("pkg: removed '{}'\r\n", id));
                }
                Err(e) => console::print_fmt(format_args!("pkg: error: {}\r\n", e)),
            }
        }
        "run" => {
            let Some(id) = args.get(2).copied() else {
                console::print_fmt(format_args!("usage: pkg run <id>\r\n"));
                return;
            };
            match pkg::launch(id) {
                Ok(entry) => {
                    #[cfg(feature = "has-display")]
                    crate::gui::set_screen(crate::gui::Screen::AppHost);
                    console::print_fmt(format_args!("pkg: running '{}'\r\n", entry.title_str()));
                }
                Err(e) => console::print_fmt(format_args!("pkg: error: {}\r\n", e)),
            }
        }
        "push-begin" => {
            let Some(id) = args.get(2).copied() else {
                console::print_fmt(format_args!(
                    "usage: pkg push-begin <id> [0xCOLOR] [title...]\r\n"
                ));
                return;
            };
            let (color, title_start) = match args.get(3).copied().and_then(|s| {
                s.strip_prefix("0x")
                    .or_else(|| s.strip_prefix("0X"))
                    .and_then(|hex| u16::from_str_radix(hex, 16).ok())
            }) {
                Some(c) => (c, 4usize),
                None => (0x05BF, 3usize),
            };
            let title_owned = args.get(title_start..).unwrap_or(&[]).join(" ");
            let title = if title_owned.is_empty() { id } else { title_owned.as_str() };
            match pkg::push_begin(id, title, color) {
                Ok(()) => console::print_fmt(format_args!("pkg: push-begin '{}' OK\r\n", id)),
                Err(e) => console::print_fmt(format_args!("pkg: push-begin error: {}\r\n", e)),
            }
        }
        "push-chunk" => {
            let Some(hex) = args.get(2).copied() else {
                console::print_fmt(format_args!("usage: pkg push-chunk <hex>\r\n"));
                return;
            };
            match pkg::push_chunk_hex(hex) {
                Ok(total) => console::print_fmt(format_args!("pkg: chunk OK ({} B)\r\n", total)),
                Err(e) => console::print_fmt(format_args!("pkg: chunk error: {}\r\n", e)),
            }
        }
        "push-commit" => {
            let do_launch = args.get(2).copied() != Some("no-run");
            match pkg::push_commit(do_launch) {
                Ok((id, len)) => {
                    #[cfg(feature = "has-display")]
                    {
                        if do_launch {
                            crate::gui::set_screen(crate::gui::Screen::AppHost);
                        }
                        crate::gui::mark_dirty();
                    }
                    console::print_fmt(format_args!("pkg: reloaded '{}' ({} B)\r\n", id, len));
                }
                Err(e) => console::print_fmt(format_args!("pkg: commit error: {}\r\n", e)),
            }
        }
        _ => console::print_fmt(format_args!(
            "usage: pkg list | install <id> | push-begin/chunk/commit | remove <id> | run <id>\r\n"
        )),
    }
}

fn cmd_uname(args: &[&str]) {
    let flag = args.get(1).copied().unwrap_or("-s");
    match flag {
        "-a" => console::print_fmt(format_args!(
            "{} {} {} {} bare-metal no_std\r\n",
            crate::kernel::NAME,
            crate::board::BOARD.short_name,
            VERSION,
            crate::board::BOARD.chip
        )),
        "-r" => console::print_fmt(format_args!("{}\r\n", VERSION)),
        "-m" => console::print_fmt(format_args!("{}\r\n", crate::board::BOARD.chip)),
        "-n" => console::print_fmt(format_args!("{}\r\n", crate::board::BOARD.short_name)),
        _ => console::print_fmt(format_args!("{}\r\n", crate::kernel::NAME)),
    }
}

fn cmd_board() {
    use crate::board::LedKind;

    let board = &crate::board::BOARD;
    console::print_fmt(format_args!(
        "{} ({})\r\n\
         \x20 chip      {}\r\n\
         \x20 console   {}\r\n",
        board.name,
        board.manufacturer,
        board.chip,
        board.console.as_str(),
    ));

    match board.uart {
        Some(pins) => console::print_fmt(format_args!(
            "  uart0     TX=GPIO{} RX=GPIO{}\r\n",
            pins.tx, pins.rx
        )),
        None => console::print_fmt(format_args!("  uart0     not exposed on this board\r\n")),
    }

    match board.led {
        Some(LedKind::Rgb(pin)) => {
            console::print_fmt(format_args!("  led       RGB (WS2812) on GPIO{}\r\n", pin))
        }
        Some(LedKind::Mono(pin)) => {
            console::print_fmt(format_args!("  led       mono on GPIO{}\r\n", pin))
        }
        None => console::print_fmt(format_args!("  led       none\r\n")),
    }

    match board.button {
        Some(pin) => console::print_fmt(format_args!("  button    GPIO{}\r\n", pin)),
        None => console::print_fmt(format_args!("  button    none\r\n")),
    }

    console::print_fmt(format_args!(
        "  flash     {} MiB\r\n  psram     {} MiB\r\n",
        board.flash_mb, board.psram_mb
    ));
    match board.display {
        Some(panel) => console::print_fmt(format_args!(
            "  display   {}x{} MIPI-DSI (reset GPIO{}, backlight GPIO{})\r\n",
            panel.width, panel.height, panel.reset, panel.backlight
        )),
        None => console::print_fmt(format_args!("  display   none\r\n")),
    }
    #[cfg(feature = "chip-esp32p4")]
    match board.ethernet {
        Some(eth) => console::print_fmt(format_args!(
            "  ethernet  RMII 100M (MDC=GPIO{}, MDIO=GPIO{}, RST={:?}, PHY={:?})\r\n",
            eth.mdc, eth.mdio, eth.phy_reset, eth.phy_addr
        )),
        None => console::print_fmt(format_args!("  ethernet  none\r\n")),
    }
    console::print_fmt(format_args!("  notes     {}\r\n", board.notes));
}

fn cmd_mem() {
    let stats = heap::stats();
    let pct = if stats.total > 0 {
        (stats.used * 100 / stats.total) as u32
    } else {
        0
    };
    console::print_fmt(format_args!(
        "sram : {} / {} bytes used ({}%), {} free | peak={} | allocs={} frees={} oom={}\r\n",
        stats.used,
        stats.total,
        pct,
        stats.free,
        stats.peak_used,
        stats.allocs,
        stats.frees,
        stats.oom_count
    ));
    if let Some(psram) = heap::psram_stats() {
        let p_pct = if psram.total > 0 {
            (psram.used * 100 / psram.total) as u32
        } else {
            0
        };
        console::print_fmt(format_args!(
            "psram: {} / {} KiB used ({}%), {} KiB free @ {:#010x}\r\n",
            psram.used / 1024,
            psram.total / 1024,
            p_pct,
            psram.free / 1024,
            psram.base
        ));
    }
}

fn cmd_uptime() {
    let ms = time::millis();
    console::print_fmt(format_args!(
        "up {}d {:02}:{:02}:{:02}.{:03}  ({} ticks @ {} Hz)\r\n",
        ms / 86_400_000,
        (ms / 3_600_000) % 24,
        (ms / 60_000) % 60,
        (ms / 1000) % 60,
        ms % 1000,
        time::ticks(),
        time::TICK_HZ
    ));
}

fn cmd_time(args: &[&str]) {
    match args.get(1).copied() {
        Some("set") => {
            let Some(hms) = args.get(2).copied() else {
                console::print_fmt(format_args!("usage: time set HH:MM:SS\r\n"));
                return;
            };
            let mut parts = hms.split(':');
            let (Some(h), Some(m), Some(s)) = (
                parts.next().and_then(|v| v.parse::<u8>().ok()),
                parts.next().and_then(|v| v.parse::<u8>().ok()),
                parts.next().and_then(|v| v.parse::<u8>().ok()),
            ) else {
                console::print_fmt(format_args!("invalid time format (use HH:MM:SS)\r\n"));
                return;
            };
            if h >= 24 || m >= 60 || s >= 60 {
                console::print_fmt(format_args!("time out of range\r\n"));
                return;
            }
            time::set_wall_hms(h, m, s);
            crate::drivers::rtc_pcf85063::sync_from_wall();
            #[cfg(feature = "has-display")]
            crate::gui::mark_dirty();
            console::print_fmt(format_args!("time: set to {:02}:{:02}:{:02}\r\n", h, m, s));
        }
        Some("clear") => {
            time::clear_wall_time();
            #[cfg(feature = "has-display")]
            crate::gui::mark_dirty();
            console::print_fmt(format_args!("time: cleared (showing uptime)\r\n"));
        }
        _ => match time::wall_hms() {
            Some((h, m, s)) => {
                console::print_fmt(format_args!("time: {:02}:{:02}:{:02} (synced)\r\n", h, m, s));
            }
            None => console::print_fmt(format_args!(
                "time: not synced (use 'time set HH:MM:SS')\r\n"
            )),
        },
    }
}

fn parse_u64(text: &str) -> Option<u64> {
    text.parse::<u64>().ok()
}

fn cmd_sleep(args: &[&str]) {
    let ms = args
        .get(1)
        .and_then(|value| parse_u64(value))
        .unwrap_or(1000);
    executor::spawn("sleeper", crate::apps::sleeper(ms));
    console::print_fmt(format_args!("spawned a task that sleeps for {} ms\r\n", ms));
}

fn cmd_demo(args: &[&str]) {
    let count = args
        .get(1)
        .and_then(|value| parse_u64(value))
        .unwrap_or(3)
        .min(16) as usize;
    let interval = args
        .get(2)
        .and_then(|value| parse_u64(value))
        .unwrap_or(1000);

    for index in 0..count {
        executor::spawn("demo", crate::apps::counter(index as u32 + 1, interval));
    }
    console::print_fmt(format_args!(
        "spawned {} counter task(s) with {} ms interval\r\n",
        count, interval
    ));
}

fn cmd_kill(args: &[&str]) {
    let Some(id) = args.get(1).and_then(|value| parse_u64(value)) else {
        console::print_fmt(format_args!("usage: kill <id>\r\n"));
        return;
    };
    match crate::services::sys::kill_task(id as u32) {
        Ok(_) => console::print_fmt(format_args!("task {} aborted\r\n", id)),
        Err(reason) => console::print_fmt(format_args!("kill {}: {}\r\n", id, reason)),
    }
}

fn parse_hex_or_dec(s: &str) -> Option<u8> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u8::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<u8>().ok()
    }
}

fn cmd_i2c(args: &[&str]) {
    if args.get(1).copied() == Some("read") {
        let Some(addr) = args.get(2).and_then(|s| parse_hex_or_dec(s)) else {
            console::print_fmt(format_args!("usage: i2c read <addr> <reg> [len]\r\n"));
            return;
        };
        let reg = args.get(3).and_then(|s| parse_hex_or_dec(s)).unwrap_or(0);
        let len = args
            .get(4)
            .and_then(|s| parse_hex_or_dec(s))
            .unwrap_or(8)
            .clamp(1, 32) as usize;
        let mut buf = [0u8; 32];
        match crate::drivers::i2c_bus::write_read(addr, &[reg], &mut buf[..len]) {
            Ok(()) => {
                console::print_fmt(format_args!("i2c {:#04x}[{:#04x}..]:", addr, reg));
                for b in &buf[..len] {
                    console::print_fmt(format_args!(" {:02x}", b));
                }
                console::print_fmt(format_args!("\r\n"));
            }
            Err(_) => console::print_fmt(format_args!("i2c read {:#04x} failed\r\n", addr)),
        }
        return;
    }

    let addrs = crate::drivers::i2c_bus::scan();
    console::print_fmt(format_args!("i2c0 scan:"));
    for addr in &addrs {
        console::print_fmt(format_args!(" {:#04x}", addr));
    }
    if addrs.is_empty() {
        console::print_fmt(format_args!(" (none)"));
    }
    console::print_fmt(format_args!("\r\n"));
}

fn cmd_led(args: &[&str]) {
    use crate::drivers::led;
    if !led::is_ready() {
        console::print_fmt(format_args!("led: no status LED on this board\r\n"));
        return;
    }
    let res = match args.get(1).copied().unwrap_or("toggle") {
        "on" => led::on().map(|_| "led: ON"),
        "off" => led::off().map(|_| "led: OFF"),
        "toggle" => match led::toggle() {
            Ok(on) => {
                console::print_fmt(format_args!("led: {}\r\n", if on { "ON" } else { "OFF" }));
                return;
            }
            Err(e) => Err(e),
        },
        "rgb" => {
            let r = args.get(2).and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
            let g = args.get(3).and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
            let b = args.get(4).and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
            led::set_rgb(r, g, b).map(|_| "led: RGB updated")
        }
        _ => {
            console::print_fmt(format_args!("usage: led [on|off|toggle|rgb <r> <g> <b>]\r\n"));
            return;
        }
    };
    match res {
        Ok(msg) => console::print_fmt(format_args!("{}\r\n", msg)),
        Err(e) => console::print_fmt(format_args!("led: {}\r\n", e)),
    }
}

fn cmd_rtc(args: &[&str]) {
    use crate::drivers::rtc_pcf85063;
    match args.get(1).copied().unwrap_or("status") {
        "probe" | "init" => match rtc_pcf85063::init(rtc_pcf85063::DEFAULT_ADDR) {
            Ok(()) => console::print_fmt(format_args!("rtc: PCF85063 ready at 0x51\r\n")),
            Err(e) => console::print_fmt(format_args!("rtc: {}\r\n", e)),
        },
        "status" => match rtc_pcf85063::read_datetime() {
            Ok(dt) => console::print_fmt(format_args!(
                "rtc: {:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC\r\n",
                dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
            )),
            Err(e) => console::print_fmt(format_args!("rtc: {}\r\n", e)),
        },
        "save" => {
            if let Some(dt) = crate::kernel::time::utc_datetime() {
                match rtc_pcf85063::write_datetime(dt) {
                    Ok(()) => console::print_fmt(format_args!(
                        "rtc: saved {:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC\r\n",
                        dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
                    )),
                    Err(e) => console::print_fmt(format_args!("rtc: {}\r\n", e)),
                }
            } else {
                console::print_fmt(format_args!("rtc: wall clock not synced\r\n"));
            }
        }
        _ => console::print_fmt(format_args!("usage: rtc [probe|status|save]\r\n")),
    }
}

/// `ui` shell command: inspect and drive the graphical interface.
#[cfg(feature = "has-display")]
fn cmd_ui(args: &[&str]) {
    use crate::gui::{self, Screen};

    let arg = args.get(1).copied().unwrap_or("status");
    match arg {
        "status" => {
            let (screen, enabled, frames) = gui::status();
            let (t_ready, t_down, t_samples, t_errs, t_last) = gui::touch_debug();
            console::print_fmt(format_args!(
                "ui: screen {}/{} ({}) | rendering {} | {} frames | draw={}ms | touch={} down={} samples={} errs={} last={:?}\r\n",
                screen.index() + 1,
                Screen::ALL.len(),
                screen.name(),
                if enabled { "on" } else { "off" },
                frames,
                gui::last_draw_ms(),
                t_ready,
                t_down,
                t_samples,
                t_errs,
                t_last
            ));
            #[cfg(feature = "chip-esp32p4")]
            {
                let h = esp_hal::peripherals::MIPI_DSI_HOST::regs();
                let b = esp_hal::peripherals::MIPI_DSI_BRIDGE::regs();
                let v = esp_hal::peripherals::VDMA::regs();
                let c0 = v.ch(0);
                console::print_fmt(format_args!(
                    "dsi: int_st0={:#010x} int_st1={:#010x} phy_st={:#010x} brg_raw={:#010x}\r\n\
                     dsi2: mode={:#x} vid={:#x} brg_en={:#x} dpi_misc={:#x}\r\n\
                     vdma0: chen0={:#x} sar={:#010x} bts={:#x} ist={:#x} isr_cnt={}\r\n",
                    h.int_st0().read().bits(),
                    h.int_st1().read().bits(),
                    h.phy_status().read().bits(),
                    b.int_raw().read().bits(),
                    h.mode_cfg().read().bits(),
                    h.vid_mode_cfg().read().bits(),
                    b.en().read().bits(),
                    b.dpi_misc_config().read().bits(),
                    v.chen0().read().bits(),
                    c0.sar0().read().bits(),
                    c0.block_ts0().read().bits(),
                    c0.intstatus0().read().bits(),
                    esp_hal::mipi_dsi::dpi::vdma_isr_count(),
                ));
            }
            #[cfg(feature = "drv-s3-rgb")]
            {
                let (isr, frames, presents, eof) = crate::drivers::display::s3_rgb::stats();
                let (lcd_user, lcd_misc, dma_st) = crate::drivers::display::s3_rgb::regs_diag();
                console::print_fmt(format_args!(
                    "s3_rgb: isr={} scanout_frames={} presents={} eof={:#010x}\r\n\
                     s3_rgb2: lcd_user={:#010x} lcd_misc={:#010x} dma_out_state={:#010x}\r\n",
                    isr, frames, presents, eof, lcd_user, lcd_misc, dma_st,
                ));
            }
        }
        "on" | "enable" => {
            gui::set_enabled(true);
            console::print_fmt(format_args!("ui: rendering enabled\r\n"));
        }
        "off" | "disable" => {
            gui::set_enabled(false);
            console::print_fmt(format_args!(
                "ui: rendering paused (the panel keeps the last frame)\r\n"
            ));
        }
        #[cfg(feature = "chip-esp32p4")]
        "testbar" => {
            let h = esp_hal::peripherals::MIPI_DSI_HOST::regs();
            let now_on = !h.vid_mode_cfg().read().vpg_en().bit_is_set();
            h.vid_mode_cfg().modify(|_, w| w.vpg_en().bit(now_on));
            console::print_fmt(format_args!(
                "dsi: hardware color-bar test pattern {}\r\n",
                if now_on { "ON" } else { "OFF" }
            ));
        }
        "next" | "cycle" => {
            gui::next_screen();
            let (screen, _, _) = gui::status();
            console::print_fmt(format_args!(
                "ui: screen {} ({})\r\n",
                screen.index() + 1,
                screen.name()
            ));
        }
        "bright" | "brightness" => {
            if let Some(pct) = args.get(2).and_then(|s| s.parse::<u8>().ok()) {
                let b = gui::set_brightness(pct);
                console::print_fmt(format_args!("ui: brightness {}%\r\n", b));
            } else {
                console::print_fmt(format_args!("ui: brightness {}%\r\n", gui::brightness()));
            }
        }
        "tap" => {
            let x = args.get(2).and_then(|s| s.parse::<u16>().ok());
            let y = args.get(3).and_then(|s| s.parse::<u16>().ok());
            match (x, y) {
                (Some(x), Some(y)) => {
                    let acted = gui::inject_tap(x, y);
                    let (screen, _, _) = gui::status();
                    console::print_fmt(format_args!(
                        "ui: tap ({}, {}) acted={} -> screen {} ({})\r\n",
                        x,
                        y,
                        acted,
                        screen.index() + 1,
                        screen.name()
                    ));
                }
                _ => console::print_fmt(format_args!("usage: ui tap <x> <y>\r\n")),
            }
        }
        "swipe" => {
            let x0 = args.get(2).and_then(|s| s.parse::<u16>().ok());
            let y0 = args.get(3).and_then(|s| s.parse::<u16>().ok());
            let x1 = args.get(4).and_then(|s| s.parse::<u16>().ok());
            let y1 = args.get(5).and_then(|s| s.parse::<u16>().ok());
            match (x0, y0, x1, y1) {
                (Some(x0), Some(y0), Some(x1), Some(y1)) => {
                    let acted = gui::inject_swipe(x0, y0, x1, y1);
                    let (screen, _, _) = gui::status();
                    console::print_fmt(format_args!(
                        "ui: swipe ({},{})->({},{}) acted={} -> screen {} ({})\r\n",
                        x0,
                        y0,
                        x1,
                        y1,
                        acted,
                        screen.index() + 1,
                        screen.name()
                    ));
                }
                _ => console::print_fmt(format_args!("usage: ui swipe <x0> <y0> <x1> <y1>\r\n")),
            }
        }
        other => match Screen::from_arg(other) {
            Some(screen) => {
                gui::set_screen(screen);
                console::print_fmt(format_args!(
                    "ui: screen {} ({})\r\n",
                    screen.index() + 1,
                    screen.name()
                ));
            }
            None => console::print_fmt(format_args!(
                "usage: ui [status|on|off|next|1|2|3|4|5|dashboard|tasks|control|about|apps]\r\n"
            )),
        },
    }
}

/// `ui` shell command on boards without a display.
#[cfg(not(feature = "has-display"))]
fn cmd_ui(_args: &[&str]) {
    console::print_fmt(format_args!(
        "ui: this board has no display\r\n"
    ));
}

#[cfg(feature = "drv-audio-es8311")]
fn cmd_audio(args: &[&str]) {
    use crate::drivers::audio;

    let sub = args.get(1).copied().unwrap_or("status");
    match sub {
        "status" => match audio::info() {
            Some(info) => console::print_fmt(format_args!(
                "audio: ES8311 (id={:#04x}{:02x}) | {} Hz 16-bit I2S | vol {}% | PA GPIO{:?}\r\n",
                info.chip_id[0], info.chip_id[1], info.sample_rate, info.volume, info.pa_pin
            )),
            None => console::print_fmt(format_args!("audio: not initialised\r\n")),
        },
        "beep" => match audio::play_tone(880, 250) {
            Ok(()) => console::print_fmt(format_args!("audio: beep 880 Hz (250 ms)\r\n")),
            Err(e) => console::print_fmt(format_args!("audio: beep failed ({})\r\n", e)),
        },
        "say" => {
            let text = args.get(2..).unwrap_or(&[]).join(" ");
            let msg = if text.is_empty() {
                "Chao buoi sang! Da 5 gio sang roi, thuc day thoi!"
            } else {
                text.as_str()
            };
            match audio::speak_text(msg) {
                Ok(()) => console::print_fmt(format_args!("audio: spoke '{}'\r\n", msg)),
                Err(e) => console::print_fmt(format_args!("audio: speak failed ({})\r\n", e)),
            }
        }
        "wav" => {
            let file = args.get(2).copied().unwrap_or("alarm.wav");
            match crate::services::audio::play_sd_wav(file) {
                Ok(n) => console::print_fmt(format_args!("audio: played /sd/{} ({} B)\r\n", file, n)),
                Err(e) => console::print_fmt(format_args!("audio: wav error ({})\r\n", e)),
            }
        }
        "tone" => {
            let hz = args.get(2).and_then(|s| s.parse::<u32>().ok()).unwrap_or(440);
            let ms = args.get(3).and_then(|s| s.parse::<u32>().ok()).unwrap_or(400);
            match audio::play_tone(hz, ms) {
                Ok(()) => console::print_fmt(format_args!("audio: tone {} Hz ({} ms)\r\n", hz, ms)),
                Err(e) => console::print_fmt(format_args!("audio: tone failed ({})\r\n", e)),
            }
        }
        "vol" | "volume" => {
            let Some(v) = args.get(2).and_then(|s| s.parse::<u8>().ok()) else {
                console::print_fmt(format_args!("usage: audio vol <0-100>\r\n"));
                return;
            };
            match audio::set_volume(v) {
                Ok(actual) => {
                    crate::kernel::config::set_volume(actual);
                    console::print_fmt(format_args!("audio: volume {}% (saved)\r\n", actual));
                }
                Err(e) => console::print_fmt(format_args!("audio: vol failed ({})\r\n", e)),
            }
        }
        "mic" => {
            let ms = args.get(2).and_then(|s| s.parse::<u32>().ok()).unwrap_or(500);
            match audio::record_stats(ms) {
                Ok(st) => {
                    let bars = ((st.rms as usize) * 20 / 4000).min(20);
                    let mut meter = [b'.'; 20];
                    for b in meter.iter_mut().take(bars) {
                        *b = b'#';
                    }
                    let meter_str = core::str::from_utf8(&meter).unwrap_or("");
                    console::print_fmt(format_args!(
                        "audio: mic {} samples | peak={} rms={} dc={} [{}]\r\n",
                        st.samples, st.peak, st.rms, st.dc_offset, meter_str
                    ));
                }
                Err(e) => console::print_fmt(format_args!("audio: mic failed ({})\r\n", e)),
            }
        }
        "echo" => {
            let ms = args.get(2).and_then(|s| s.parse::<u32>().ok()).unwrap_or(800);
            console::print_fmt(format_args!("audio: recording {} ms...\r\n", ms));
            console::flush();
            match audio::echo(ms) {
                Ok(st) => console::print_fmt(format_args!(
                    "audio: played back {} samples (peak={}, rms={})\r\n",
                    st.samples, st.peak, st.rms
                )),
                Err(e) => console::print_fmt(format_args!("audio: echo failed ({})\r\n", e)),
            }
        }
        _ => console::print_fmt(format_args!(
            "usage: audio [status|beep|tone <hz> <ms>|vol <0-100>|mic [ms]|echo [ms]]\r\n"
        )),
    }
}

#[cfg(not(feature = "drv-audio-es8311"))]
fn cmd_audio(_args: &[&str]) {
    console::print_fmt(format_args!("audio: not supported on this board\r\n"));
}

#[cfg(feature = "drv-camera-p4")]
fn print_csi_status(st: &crate::drivers::cam_csi::CsiStatus) {
    console::print_fmt(format_args!(
        "csi: host v{:08x} | stop-state samples {}x | d0 active {}/{} d1 active {}/{} | link {}\r\n",
        st.version,
        st.samples,
        st.data0_active,
        st.samples,
        st.data1_active,
        st.samples,
        if st.link_alive() { "ALIVE" } else { "idle" }
    ));
    console::print_fmt(format_args!(
        "csi: int_main={:#010x} int_phy={:#010x} int_phy_fatal={:#010x}\r\n",
        st.int_st_main, st.int_st_phy, st.int_st_phy_fatal
    ));
}

#[cfg(feature = "drv-camera-p4")]
fn cmd_camera(args: &[&str]) {
    use crate::drivers::{cam_csi, camera};

    match args.get(1).copied().unwrap_or("status") {
        "status" | "info" => {
            let cam = camera::info();
            console::print_fmt(format_args!(
                "camera: {} on I2C0 {:#04x} | {}x{} | hw_ready={} | exposure {:+} EV | zoom {} | filter {} | photos {}\r\n",
                cam.sensor_name,
                cam.i2c_addr,
                cam.width,
                cam.height,
                cam.hw_ready,
                cam.exposure,
                if cam.zoom_2x { "2x" } else { "1x" },
                cam.filter.label(),
                cam.photos_taken
            ));
        }
        "csi" => match cam_csi::start() {
            Ok(st) => {
                console::print_fmt(format_args!(
                    "csi: SC2336 {}x{} RAW8, {} lanes @ {} Mbps\r\n",
                    cam_csi::WIDTH,
                    cam_csi::HEIGHT,
                    cam_csi::LANES,
                    cam_csi::LANE_MBPS
                ));
                print_csi_status(&st);
            }
            Err(reason) => console::print_fmt(format_args!("csi: bring-up failed ({})\r\n", reason)),
        },
        "link" => print_csi_status(&cam_csi::sample_link()),
        "capture" | "snap" => match cam_csi::capture_raw8() {
            Ok(raw) => {
                let mut sum: u32 = 0;
                let mut min = 255u8;
                let mut max = 0u8;
                let mut count: u32 = 0;
                for &p in raw.iter().step_by(16) {
                    sum += p as u32;
                    min = min.min(p);
                    max = max.max(p);
                    count += 1;
                }
                let avg = if count > 0 { sum / count } else { 0 };
                console::print_fmt(format_args!(
                    "camera: captured {} bytes | min={} max={} avg={} | head={:02x} {:02x} {:02x} {:02x}\r\n",
                    raw.len(), min, max, avg, raw[0], raw[1], raw[2], raw[3]
                ));
            }
            Err(reason) => console::print_fmt(format_args!("camera: capture failed ({})\r\n", reason)),
        },
        _ => console::print_fmt(format_args!("usage: camera [status|info|csi|link]\r\n")),
    }
}

#[cfg(not(feature = "drv-camera-p4"))]
fn cmd_camera(_args: &[&str]) {
    console::print_fmt(format_args!("camera: not supported on this board\r\n"));
}

#[cfg(feature = "chip-esp32p4")]
fn cmd_c6(args: &[&str]) {
    use crate::drivers::{c6_link, wifi};

    match args.get(1).copied().unwrap_or("status") {
        "status" => match c6_link::status() {
            Some(st) => {
                console::print_fmt(format_args!(
                    "c6: SDIO up | RCA={:#06x} MANFID={:#06x}:{:#06x} {}-bit {} kHz | tx={} rx={} (tx_bufs={} rx_bytes={})\r\n",
                    st.card.rca,
                    st.card.manfid,
                    st.card.prodid,
                    st.card.bus_width,
                    st.card.clock_khz,
                    st.tx_packets,
                    st.rx_packets,
                    st.tx_avail_bufs,
                    st.rx_avail_bytes
                ));
                if let Ok(fw) = wifi::get_fw_version() {
                    console::print_fmt(format_args!(
                        "c6: ESP-Hosted FW v{}.{}.{}\r\n",
                        fw.major, fw.minor, fw.patch
                    ));
                }
            }
            None => console::print_fmt(format_args!("c6: SDIO link down\r\n")),
        },
        "reset" => match c6_link::reset() {
            Ok(card) => console::print_fmt(format_args!(
                "c6: reset ok (RCA={:#06x} MANFID={:#06x}:{:#06x} {} kHz)\r\n",
                card.rca, card.manfid, card.prodid, card.clock_khz
            )),
            Err(e) => console::print_fmt(format_args!("c6: reset failed ({})\r\n", e)),
        },
        _ => console::print_fmt(format_args!("usage: c6 [status|reset]\r\n")),
    }
}

#[cfg(not(feature = "chip-esp32p4"))]
fn cmd_c6(_args: &[&str]) {
    console::print_fmt(format_args!("c6: not present on this board\r\n"));
}

#[cfg(feature = "chip-esp32p4")]
fn cmd_wifi(args: &[&str]) {
    use crate::drivers::{c6_link, wifi};

    if !c6_link::is_ready() {
        console::print_fmt(format_args!(
            "wifi: C6 SDIO link is down; check ESP-Hosted firmware and stable 5 V power\r\n"
        ));
        return;
    }
    match args.get(1).copied().unwrap_or("status") {
        "status" => {
            if let Ok(fw) = wifi::get_fw_version() {
                console::print_fmt(format_args!(
                    "wifi: C6 ESP-Hosted FW v{}.{}.{}\r\n",
                    fw.major, fw.minor, fw.patch
                ));
            }
            if let Ok(m) = wifi::get_mac() {
                console::print_fmt(format_args!(
                    "wifi: STA MAC {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} | ready={}\r\n",
                    m[0], m[1], m[2], m[3], m[4], m[5],
                    wifi::is_ready()
                ));
            }
            if let Some(info) = wifi::refresh_connection_info() {
                let ssid = core::str::from_utf8(&info.ssid[..info.ssid_len as usize]).unwrap_or("?");
                console::print_fmt(format_args!(
                    "wifi: connected to '{}' (ch {} bssid {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} rssi {:?} dBm)\r\n",
                    ssid,
                    info.channel,
                    info.bssid[0], info.bssid[1], info.bssid[2],
                    info.bssid[3], info.bssid[4], info.bssid[5],
                    info.rssi
                ));
            } else {
                console::print_fmt(format_args!(
                    "wifi: state={:?}\r\n",
                    match wifi::connect_status() {
                        wifi::ConnectStatus::Idle => "idle",
                        wifi::ConnectStatus::Connecting => "connecting",
                        wifi::ConnectStatus::Connected => "connected",
                        wifi::ConnectStatus::Disconnecting => "disconnecting",
                        wifi::ConnectStatus::Failed => "failed",
                    }
                ));
            }
        }
        "init" | "start" => match wifi::start_sta() {
            Ok(()) => console::print_fmt(format_args!("wifi: STA started\r\n")),
            Err(e) => console::print_fmt(format_args!("wifi: start failed ({})\r\n", e)),
        },
        "mac" => match wifi::get_mac() {
            Ok(m) => console::print_fmt(format_args!(
                "wifi: STA MAC {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}\r\n",
                m[0], m[1], m[2], m[3], m[4], m[5]
            )),
            Err(e) => console::print_fmt(format_args!("wifi: mac failed ({})\r\n", e)),
        },
        "scan" => {
            console::print_fmt(format_args!("wifi: scanning...\r\n"));
            console::flush();
            match wifi::scan(12) {
                Ok(aps) => {
                    console::print_fmt(format_args!("wifi: {} APs found\r\n", aps.len()));
                    for ap in aps {
                        console::print_fmt(format_args!(
                            "  ch {:2} | {:4} dBm | {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} | {}\r\n",
                            ap.channel,
                            ap.rssi,
                            ap.bssid[0], ap.bssid[1], ap.bssid[2], ap.bssid[3], ap.bssid[4], ap.bssid[5],
                            ap.ssid
                        ));
                    }
                }
                Err(e) => console::print_fmt(format_args!("wifi: scan failed ({})\r\n", e)),
            }
        }
        "connect" => {
            let Some(ssid) = args.get(2).copied() else {
                console::print_fmt(format_args!("usage: wifi connect <ssid> [password]\r\n"));
                return;
            };
            let pass = args.get(3).copied().unwrap_or("");
            match wifi::connect(ssid, pass) {
                Ok(()) => {
                    crate::kernel::config::set_wifi_credentials(ssid, pass);
                    console::print_fmt(format_args!("wifi: connecting to '{}' (saved)...\r\n", ssid));
                }
                Err(e) => console::print_fmt(format_args!("wifi: connect failed ({})\r\n", e)),
            }
        }
        "disconnect" => match wifi::disconnect() {
            Ok(()) => console::print_fmt(format_args!("wifi: disconnected\r\n")),
            Err(e) => console::print_fmt(format_args!("wifi: disconnect failed ({})\r\n", e)),
        },
        _ => console::print_fmt(format_args!(
            "usage: wifi [status|init|mac|scan|connect <ssid> [pass]|disconnect]\r\n"
        )),
    }
}

#[cfg(feature = "drv-wifi-s3")]
fn cmd_wifi(args: &[&str]) {
    use crate::drivers::wifi_s3;

    match args.get(1).copied().unwrap_or("status") {
        "status" => {
            let (aps, count) = wifi_s3::aps();
            let _ = aps;
            console::print_fmt(format_args!(
                "wifi: S3 esp-radio ready={} scanning={} cached_aps={}\r\n",
                wifi_s3::is_ready(),
                wifi_s3::is_scanning(),
                count
            ));
        }
        "scan" => {
            if wifi_s3::request_scan() {
                console::print_fmt(format_args!(
                    "wifi: async scan started (run 'wifi list' in ~2s)\r\n"
                ));
            } else {
                console::print_fmt(format_args!("wifi: driver not ready\r\n"));
            }
        }
        "list" | "aps" => {
            let (aps, count) = wifi_s3::aps();
            console::print_fmt(format_args!("wifi: {} APs cached\r\n", count));
            for ap in aps.iter().take(count) {
                console::print_fmt(format_args!(
                    "  ch {:2} | {:4} dBm | {}\r\n",
                    ap.channel,
                    ap.rssi,
                    ap.ssid_str()
                ));
            }
        }
        "connect" => {
            let Some(ssid) = args.get(2).copied() else {
                console::print_fmt(format_args!("usage: wifi connect <ssid> [password]\r\n"));
                return;
            };
            let pass = args.get(3).copied().unwrap_or("");
            if wifi_s3::request_connect(ssid, pass) {
                console::print_fmt(format_args!("wifi: connecting to '{}'...\r\n", ssid));
            } else {
                console::print_fmt(format_args!("wifi: invalid parameters or not ready\r\n"));
            }
        }
        _ => console::print_fmt(format_args!(
            "usage: wifi [status|scan|list|connect <ssid> [pass]]\r\n"
        )),
    }
}

#[cfg(feature = "drv-eth-p4")]
fn cmd_eth(args: &[&str]) {
    use crate::drivers::eth_p4;

    match args.get(1).copied().unwrap_or("status") {
        "status" | "info" => {
            if !eth_p4::is_ready() {
                console::print_fmt(format_args!("eth: not initialized (no PHY or disabled)\r\n"));
                return;
            }
            let (up, speed, full) = eth_p4::link_info();
            let mac = eth_p4::mac_addr();
            let (tx, rx) = eth_p4::pkt_counts();
            console::print_fmt(format_args!(
                "eth: link={} ({} Mbps {})\r\n  mac: {:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}\r\n",
                if up { "UP" } else { "DOWN" },
                speed,
                if full { "full-duplex" } else { "half-duplex" },
                mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
            ));
            match eth_p4::ip_addr() {
                Some([a, b, c, d]) => console::print_fmt(format_args!(
                    "  ipv4: {}.{}.{}.{} (DHCP)\r\n",
                    a, b, c, d
                )),
                None => console::print_fmt(format_args!(
                    "  ipv4: {}\r\n",
                    if up { "acquiring DHCP..." } else { "none" }
                )),
            }
            console::print_fmt(format_args!("  pkts: TX {} / RX {}\r\n", tx, rx));
        }
        "sync" => {
            if eth_p4::request_time_sync() {
                console::print_fmt(format_args!("eth: syncing wall-clock UTC time...\r\n"));
            } else {
                console::print_fmt(format_args!("eth: offline or HTTP busy\r\n"));
            }
        }
        _ => console::print_fmt(format_args!("usage: eth [status|sync]\r\n")),
    }
}

#[cfg(not(feature = "drv-eth-p4"))]
fn cmd_eth(_args: &[&str]) {
    console::print_fmt(format_args!("eth: wired Ethernet not present on this board\r\n"));
}

#[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
fn cmd_wifi(_args: &[&str]) {
    console::print_fmt(format_args!("wifi: not implemented on this board yet\r\n"));
}

fn cmd_lang(args: &[&str]) {
    #[cfg(feature = "has-display")]
    {
        use crate::gui::i18n::{self, Language};
        match args.get(1).copied() {
            Some("en") => {
                i18n::set_lang(Language::En);
                crate::kernel::config::set_lang(0);
                crate::gui::mark_dirty();
                console::print_fmt(format_args!("lang: English\r\n"));
            }
            Some("vi") => {
                i18n::set_lang(Language::Vi);
                crate::kernel::config::set_lang(1);
                crate::gui::mark_dirty();
                console::print_fmt(format_args!("lang: Tiếng Việt\r\n"));
            }
            Some("zh") => {
                i18n::set_lang(Language::Zh);
                crate::kernel::config::set_lang(2);
                crate::gui::mark_dirty();
                console::print_fmt(format_args!("lang: 中文\r\n"));
            }
            _ => console::print_fmt(format_args!(
                "lang: {:?} (usage: lang en|vi|zh)\r\n",
                i18n::lang() as u8
            )),
        }
    }
    #[cfg(not(feature = "has-display"))]
    {
        let _ = args;
        console::print_fmt(format_args!("lang: no display\r\n"));
    }
}

fn cmd_remote(args: &[&str]) {
    if args.len() <= 1 || args.get(1).copied() == Some("info") {
        #[cfg(feature = "chip-esp32s3")]
        {
            let (ready, rx) = crate::drivers::usb_remote::stats();
            console::print_fmt(format_args!(
                "remote: usb_jtag={} rx_cmds={} (usage: remote <PING|STATE|SCREEN|TAP|SWIPE|BRI|VOL|THEME|BEEP>)\r\n",
                ready, rx
            ));
        }
        #[cfg(feature = "chip-esp32p4")]
        console::print_fmt(format_args!(
            "remote: shell transport ready (usage: remote <PING|STATE|FRAME|SCREEN|TAP|SWIPE|BRI|VOL|THEME|BEEP>)\r\n"
        ));
        return;
    }
    let line = args[1..].join(" ");
    let resp = crate::drivers::usb_remote::handle_command(&line);
    console::write_str_blocking(&resp);
    console::write_str_blocking("\r\n");
}

fn cmd_config(args: &[&str]) {
    if args.get(1).copied() == Some("reset") {
        crate::kernel::config::reset();
        console::print_fmt(format_args!("config: reset to defaults\r\n"));
        return;
    }
    let c = crate::kernel::config::current();
    let ssid = if c.wifi_ssid_len > 0 { c.ssid_str() } else { "<none>" };
    console::print_fmt(format_args!(
        "config: wifi={} auto={} ssid='{}' | ble={} disc={} | theme={} accent={} bri={}% vol={}% | lock={} autolock={}s dnd={}\r\n",
        c.wifi_enabled != 0,
        c.wifi_auto != 0,
        ssid,
        c.ble_enabled != 0,
        c.ble_discoverable != 0,
        c.theme_mode,
        c.accent,
        c.brightness,
        c.volume,
        c.lock_enabled != 0,
        c.auto_lock_secs,
        c.dnd_enabled != 0
    ));
}

fn cmd_notify(args: &[&str]) {
    use crate::services::notify;
    match args.get(1).copied().unwrap_or("list") {
        "list" => {
            let (items, count) = notify::snapshot();
            console::print_fmt(format_args!(
                "notify: {} alerts ({} unread) | dnd={}\r\n",
                count,
                notify::unread_count(),
                if notify::is_dnd() { "on" } else { "off" }
            ));
            for (i, it) in items[..count].iter().enumerate() {
                console::print_fmt(format_args!(
                    "  [{}] {} {} — {}\r\n",
                    i + 1,
                    it.time_str(),
                    it.title_str(),
                    it.body_str()
                ));
            }
        }
        "push" => {
            let Some(title) = args.get(2).copied() else {
                console::print_fmt(format_args!("usage: notify push <title> <body...>\r\n"));
                return;
            };
            let body = args.get(3..).unwrap_or(&[]).join(" ");
            notify::push(title, if body.is_empty() { title } else { body.as_str() });
            console::print_fmt(format_args!("notify: pushed '{}'\r\n", title));
        }
        "dnd" => {
            let on = match args.get(2).copied() {
                Some("on" | "1" | "true") => {
                    crate::kernel::config::set_dnd(true);
                    true
                }
                Some("off" | "0" | "false") => {
                    crate::kernel::config::set_dnd(false);
                    false
                }
                _ => notify::toggle_dnd(),
            };
            #[cfg(feature = "has-display")]
            crate::gui::mark_dirty();
            console::print_fmt(format_args!("notify: dnd={}\r\n", if on { "on" } else { "off" }));
        }
        "clear" => {
            notify::clear_all();
            console::print_fmt(format_args!("notify: cleared\r\n"));
        }
        "speak" => {
            let res = notify::speak_latest();
            console::print_fmt(format_args!("notify: {}\r\n", res));
        }
        _ => console::print_fmt(format_args!(
            "usage: notify list | push <title> <body...> | dnd [on|off] | speak | clear\r\n"
        )),
    }
}

fn cmd_lock(args: &[&str]) {
    match args.get(1).copied().unwrap_or("now") {
        "now" | "on" => {
            #[cfg(feature = "has-display")]
            crate::gui::set_locked(true);
            console::print_fmt(format_args!("lock: screen locked\r\n"));
        }
        "unlock" | "off" => {
            #[cfg(feature = "has-display")]
            crate::gui::set_locked(false);
            console::print_fmt(format_args!("lock: screen unlocked\r\n"));
        }
        "boot" => {
            let cfg = crate::kernel::config::current();
            let next = match args.get(2).copied() {
                Some("on" | "1") => true,
                Some("off" | "0") => false,
                _ => cfg.lock_enabled == 0,
            };
            crate::kernel::config::set_lock(next, cfg.pin);
            console::print_fmt(format_args!("lock: boot_lock={}\r\n", next));
        }
        "autolock" => {
            if let Some(secs) = args.get(2).and_then(|s| s.parse::<u8>().ok()) {
                crate::kernel::config::set_auto_lock(secs);
                #[cfg(feature = "has-display")]
                crate::gui::note_activity();
                console::print_fmt(format_args!("lock: autolock={}s\r\n", secs));
            } else {
                let cur = crate::kernel::config::current().auto_lock_secs;
                console::print_fmt(format_args!("lock: autolock={}s (usage: lock autolock <0..255>)\r\n", cur));
            }
        }
        "pin" => {
            let raw = args.get(2).copied().unwrap_or("");
            let pb = raw.as_bytes();
            if pb.len() == 4 && pb.iter().all(|b| b.is_ascii_digit()) {
                let cfg = crate::kernel::config::current();
                let pin = [pb[0] - b'0', pb[1] - b'0', pb[2] - b'0', pb[3] - b'0'];
                crate::kernel::config::set_lock(cfg.lock_enabled != 0, pin);
                console::print_fmt(format_args!("lock: PIN updated\r\n"));
            } else {
                console::print_fmt(format_args!("usage: lock pin <4 digits>\r\n"));
            }
        }
        _ => console::print_fmt(format_args!(
            "usage: lock now | unlock | boot [on|off] | autolock <secs> | pin <4digits>\r\n"
        )),
    }
}

fn cmd_alarm(args: &[&str]) {
    use crate::services::locale;
    let cfg = crate::kernel::config::current();
    match args.get(1).copied().unwrap_or("status") {
        "status" => console::print_fmt(format_args!(
            "alarm: {:02}:{:02} | armed={} | ringing={}\r\n",
            cfg.alarm_hour,
            cfg.alarm_min,
            locale::is_alarm_armed(),
            locale::is_alarm_ringing()
        )),
        "set" => {
            if let (Some(h), Some(m)) = (
                args.get(2).and_then(|s| s.parse::<u8>().ok()),
                args.get(3).and_then(|s| s.parse::<u8>().ok()),
            ) {
                locale::alarm_set(h, m, true);
                console::print_fmt(format_args!("alarm: set {:02}:{:02} (armed)\r\n", h % 24, m % 60));
            } else {
                console::print_fmt(format_args!("usage: alarm set <hour 0..23> <min 0..59>\r\n"));
            }
        }
        "on" => {
            locale::alarm_set(cfg.alarm_hour, cfg.alarm_min, true);
            console::print_fmt(format_args!("alarm: armed {:02}:{:02}\r\n", cfg.alarm_hour, cfg.alarm_min));
        }
        "off" => {
            locale::alarm_set(cfg.alarm_hour, cfg.alarm_min, false);
            locale::alarm_dismiss();
            console::print_fmt(format_args!("alarm: off\r\n"));
        }
        "snooze" => {
            let mins = args.get(2).and_then(|s| s.parse::<u8>().ok()).unwrap_or(5);
            locale::alarm_snooze(mins);
            console::print_fmt(format_args!("alarm: snoozed +{}m\r\n", mins));
        }
        "dismiss" => {
            locale::alarm_dismiss();
            console::print_fmt(format_args!("alarm: dismissed\r\n"));
        }
        "test" => {
            locale::trigger_alarm_now();
            console::print_fmt(format_args!("alarm: ringing test triggered\r\n"));
        }
        "msg" => {
            if args.get(2).copied() == Some("clear") {
                match crate::kernel::storage::remove("alarm.txt") {
                    Ok(()) => console::print_fmt(format_args!("alarm: custom voice cleared (using default TTS)\r\n")),
                    Err(e) => console::print_fmt(format_args!("alarm: {}\r\n", e)),
                }
            } else if args.len() >= 3 {
                let text = args[2..].join(" ");
                match crate::kernel::storage::write("alarm.txt", text.as_bytes()) {
                    Ok(()) => console::print_fmt(format_args!("alarm: saved custom voice '{}'\r\n", text)),
                    Err(e) => console::print_fmt(format_args!("alarm: {}\r\n", e)),
                }
            } else {
                let mut buf = [0u8; 128];
                match crate::kernel::storage::read("alarm.txt", &mut buf) {
                    Ok(n) => {
                        let s = core::str::from_utf8(&buf[..n]).unwrap_or("");
                        console::print_fmt(format_args!("alarm msg: {}\r\n", s));
                    }
                    Err(_) => console::print_fmt(format_args!("alarm msg: (default dynamic TTS)\r\n")),
                }
            }
        }
        _ => console::print_fmt(format_args!(
            "usage: alarm status | set <h> <m> | on | off | snooze [m] | dismiss | test | msg [<text>|clear]\r\n"
        )),
    }
}

fn cmd_gpio(args: &[&str]) {
    use crate::drivers::gpio_ports::{self, PinMode};
    match args.get(1).copied().unwrap_or("list") {
        "list" | "ls" | "status" => {
            let pins = gpio_ports::list();
            console::print_fmt(format_args!(
                "gpio: {} expansion pins on {}\r\n",
                pins.len(),
                crate::board::BOARD.short_name
            ));
            for p in pins {
                match gpio_ports::state(p.gpio) {
                    Some(s) if s.mode == PinMode::Analog => console::print_fmt(format_args!(
                        "  {:8} {:7} GPIO{:<2}  {:10}  ADC {} ({}mV)\r\n",
                        p.port, p.label, p.gpio, p.kind, s.adc_raw, s.adc_mv
                    )),
                    Some(s) if s.mode == PinMode::Pwm => console::print_fmt(format_args!(
                        "  {:8} {:7} GPIO{:<2}  {:10}  PWM {}% (1kHz)\r\n",
                        p.port, p.label, p.gpio, p.kind, s.pwm_duty
                    )),
                    Some(s) if s.mode == PinMode::Output && s.high => console::print_fmt(format_args!(
                        "  {:8} {:7} GPIO{:<2}  {:10}  OUT HIGH\r\n",
                        p.port, p.label, p.gpio, p.kind
                    )),
                    Some(s) if s.mode == PinMode::Output => console::print_fmt(format_args!(
                        "  {:8} {:7} GPIO{:<2}  {:10}  OUT LOW\r\n",
                        p.port, p.label, p.gpio, p.kind
                    )),
                    Some(s) if s.mode == PinMode::Input && s.high => console::print_fmt(format_args!(
                        "  {:8} {:7} GPIO{:<2}  {:10}  IN HIGH\r\n",
                        p.port, p.label, p.gpio, p.kind
                    )),
                    Some(s) if s.mode == PinMode::Input => console::print_fmt(format_args!(
                        "  {:8} {:7} GPIO{:<2}  {:10}  IN LOW\r\n",
                        p.port, p.label, p.gpio, p.kind
                    )),
                    _ => console::print_fmt(format_args!(
                        "  {:8} {:7} GPIO{:<2}  {:10}  IDLE\r\n",
                        p.port, p.label, p.gpio, p.kind
                    )),
                }
            }
        }
        "high" | "on" | "1" => {
            if let Some(pin) = args.get(2).and_then(|s| s.parse::<u8>().ok()) {
                match gpio_ports::write(pin, true) {
                    Ok(_) => console::print_fmt(format_args!("gpio: GPIO{} -> HIGH\r\n", pin)),
                    Err(e) => console::print_fmt(format_args!("gpio: {}\r\n", e)),
                }
            } else {
                console::print_fmt(format_args!("usage: gpio high <gpio>\r\n"));
            }
        }
        "low" | "off_pin" | "0" => {
            if let Some(pin) = args.get(2).and_then(|s| s.parse::<u8>().ok()) {
                match gpio_ports::write(pin, false) {
                    Ok(_) => console::print_fmt(format_args!("gpio: GPIO{} -> LOW\r\n", pin)),
                    Err(e) => console::print_fmt(format_args!("gpio: {}\r\n", e)),
                }
            } else {
                console::print_fmt(format_args!("usage: gpio low <gpio>\r\n"));
            }
        }
        "toggle" => {
            if let Some(pin) = args.get(2).and_then(|s| s.parse::<u8>().ok()) {
                match gpio_ports::toggle(pin) {
                    Ok(h) => console::print_fmt(format_args!("gpio: GPIO{} -> {}\r\n", pin, if h { "HIGH" } else { "LOW" })),
                    Err(e) => console::print_fmt(format_args!("gpio: {}\r\n", e)),
                }
            } else {
                console::print_fmt(format_args!("usage: gpio toggle <gpio>\r\n"));
            }
        }
        "read" | "in" | "digital" => {
            if let Some(pin) = args.get(2).and_then(|s| s.parse::<u8>().ok()) {
                match gpio_ports::read(pin) {
                    Ok(h) => console::print_fmt(format_args!("gpio: GPIO{} digital = {} ({})\r\n", pin, if h { 1 } else { 0 }, if h { "HIGH" } else { "LOW" })),
                    Err(e) => console::print_fmt(format_args!("gpio: {}\r\n", e)),
                }
            } else {
                console::print_fmt(format_args!("usage: gpio read <gpio>\r\n"));
            }
        }
        "adc" | "analog" => {
            if let Some(pin) = args.get(2).and_then(|s| s.parse::<u8>().ok()) {
                match gpio_ports::read_analog(pin) {
                    Ok((raw, mv)) => {
                        let pct = ((raw as u32) * 100) / 4095;
                        console::print_fmt(format_args!(
                            "gpio: GPIO{} analog = {}/4095 ({} mV, {}%)\r\n",
                            pin, raw, mv, pct
                        ));
                    }
                    Err(e) => console::print_fmt(format_args!("gpio: {}\r\n", e)),
                }
            } else {
                console::print_fmt(format_args!("usage: gpio adc <gpio>\r\n"));
            }
        }
        "pwm" => {
            if let (Some(pin), Some(duty)) = (
                args.get(2).and_then(|s| s.parse::<u8>().ok()),
                args.get(3).and_then(|s| s.parse::<u8>().ok()),
            ) {
                match gpio_ports::set_pwm(pin, duty) {
                    Ok(d) => console::print_fmt(format_args!("gpio: GPIO{} PWM 1kHz duty={}% \r\n", pin, d)),
                    Err(e) => console::print_fmt(format_args!("gpio: {}\r\n", e)),
                }
            } else {
                console::print_fmt(format_args!("usage: gpio pwm <gpio> <duty 0..100>\r\n"));
            }
        }
        "off" | "all_off" => {
            gpio_ports::all_off();
            console::print_fmt(format_args!("gpio: all expansion outputs LOW\r\n"));
        }
        _ => console::print_fmt(format_args!(
            "usage: gpio list | high <n> | low <n> | toggle <n> | read <n> | adc <n> | pwm <n> <0..100> | off\r\n"
        )),
    }
}

#[cfg(any(feature = "drv-wifi-s3", feature = "drv-net-c6", feature = "drv-eth-p4"))]
static SHELL_NET_TRANSPORT: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

#[cfg(any(feature = "drv-wifi-s3", feature = "drv-net-c6", feature = "drv-eth-p4"))]
fn cmd_net(args: &[&str]) {
    use core::sync::atomic::Ordering;

    match args.get(1).copied().unwrap_or("status") {
        "status" => {
            match (
                crate::services::net::active_transport(),
                crate::services::net::active_ip(),
            ) {
                (Some(tr), Some(ip)) => console::print_fmt(format_args!(
                    "net: online via {} (IP {}.{}.{}.{})\r\n",
                    tr.name(),
                    ip[0],
                    ip[1],
                    ip[2],
                    ip[3]
                )),
                _ => console::print_fmt(format_args!("net: offline (no DHCP IP)\r\n")),
            }
            #[cfg(feature = "drv-eth-p4")]
            if crate::drivers::eth_p4::is_ready() {
                let (up, speed, full) = crate::drivers::eth_p4::link_info();
                let (tx, rx) = crate::drivers::eth_p4::pkt_counts();
                let link = if up { "UP" } else { "DOWN" };
                let dup = if full { "FD" } else { "HD" };
                console::print_fmt(format_args!(
                    "  eth: {} {}M/{} tx={} rx={}\r\n",
                    link, speed, dup, tx, rx
                ));
            }
            #[cfg(feature = "drv-net-c6")]
            {
                let (tx, rx) = crate::drivers::net_c6::pkt_counts();
                let st = if crate::drivers::net_c6::ip_addr().is_some() {
                    "online"
                } else {
                    "offline"
                };
                console::print_fmt(format_args!("  wifi-c6: {} tx={} rx={}\r\n", st, tx, rx));
            }
        }
        "get" => {
            let parsed = if let Some(path) = args.get(3).copied() {
                let host = args.get(2).copied().unwrap_or("clients3.google.com");
                crate::drivers::wireless::http::RedirectTarget {
                    host: alloc::string::String::from(host),
                    port: 80,
                    path: alloc::string::String::from(path),
                    use_tls: false,
                }
            } else {
                let raw = args
                    .get(2)
                    .copied()
                    .unwrap_or("http://clients3.google.com/generate_204");
                let Some(t) = crate::drivers::wireless::http::parse_url(raw, false) else {
                    console::print_fmt(format_args!("net: invalid URL '{}'\r\n", raw));
                    return;
                };
                t
            };
            if let Some(tr) = crate::services::net::dispatch_http_get(
                &parsed.host,
                parsed.port,
                &parsed.path,
                parsed.use_tls,
            ) {
                SHELL_NET_TRANSPORT.store(tr as u8, Ordering::Release);
                let scheme = if parsed.use_tls { "https" } else { "http" };
                console::print_fmt(format_args!(
                    "net: fetching {}://{}:{}{} via {}\r\n",
                    scheme,
                    parsed.host,
                    parsed.port,
                    parsed.path,
                    tr.name()
                ));
            } else {
                console::print_fmt(format_args!("net: offline or busy\r\n"));
            }
        }
        "resp" => {
            let Some(tr) =
                crate::services::net::NetTransport::from_u8(SHELL_NET_TRANSPORT.load(Ordering::Acquire))
            else {
                console::print_fmt(format_args!("net: idle\r\n"));
                return;
            };
            match crate::services::net::poll_http(tr) {
                None => console::print_fmt(format_args!("net: busy ({})...\r\n", tr.name())),
                Some(Err(err)) => {
                    SHELL_NET_TRANSPORT.store(0, Ordering::Release);
                    console::print_fmt(format_args!("net: error ({})\r\n", err));
                }
                Some(Ok(body)) => {
                    SHELL_NET_TRANSPORT.store(0, Ordering::Release);
                    let preview =
                        core::str::from_utf8(&body[..body.len().min(320)]).unwrap_or("<binary>");
                    console::print_fmt(format_args!("net: {} bytes\r\n{}\r\n", body.len(), preview));
                }
            }
        }
        _ => console::print_fmt(format_args!(
            "usage: net [status|get <url | host path>|resp]\r\n"
        )),
    }
}

#[cfg(not(any(feature = "drv-wifi-s3", feature = "drv-net-c6", feature = "drv-eth-p4")))]
fn cmd_net(_args: &[&str]) {
    console::print_fmt(format_args!("net: not implemented on this board yet\r\n"));
}

#[cfg(feature = "chip-esp32p4")]
fn cmd_ble(args: &[&str]) {
    use crate::drivers::{ble, c6_link};

    if !c6_link::is_ready() {
        console::print_fmt(format_args!(
            "ble: C6 SDIO link is down; check ESP-Hosted firmware and stable 5 V power\r\n"
        ));
        return;
    }
    match args.get(1).copied().unwrap_or("status") {
        "status" => match ble::read_local_version() {
            Ok(v) => console::print_fmt(format_args!(
                "ble: HCI v{} LMP v{} mfr={:#06x}\r\n",
                v.hci_ver, v.lmp_ver, v.manufacturer
            )),
            Err(e) => console::print_fmt(format_args!("ble: status failed ({})\r\n", e)),
        },
        "reset" => match ble::reset() {
            Ok(()) => console::print_fmt(format_args!("ble: HCI reset ok\r\n")),
            Err(e) => console::print_fmt(format_args!("ble: reset failed ({})\r\n", e)),
        },
        "addr" => match ble::read_bd_addr() {
            Ok(a) => console::print_fmt(format_args!(
                "ble: BD_ADDR {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}\r\n",
                a[0], a[1], a[2], a[3], a[4], a[5]
            )),
            Err(e) => console::print_fmt(format_args!("ble: addr failed ({})\r\n", e)),
        },
        "scan" => {
            let ms = args.get(2).and_then(|s| s.parse::<u32>().ok()).unwrap_or(1500);
            console::print_fmt(format_args!("ble: scanning {} ms...\r\n", ms));
            console::flush();
            match ble::scan(ms) {
                Ok(devs) => {
                    console::print_fmt(format_args!("ble: {} devices found\r\n", devs.len()));
                    for d in devs {
                        let mut label = crate::services::StackBuf::<40>::new();
                        if !d.name.is_empty() || d.manufacturer_id.is_some() {
                            let nm = (!d.name.is_empty()).then_some(d.name.as_str());
                            crate::services::ble::format_device_label(
                                &mut label,
                                nm,
                                d.manufacturer_id,
                                &d.addr,
                            );
                        }
                        console::print_fmt(format_args!(
                            "  {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} | {:4} dBm | {}\r\n",
                            d.addr[0], d.addr[1], d.addr[2], d.addr[3], d.addr[4], d.addr[5],
                            d.rssi,
                            if label.as_str().is_empty() { "<unnamed>" } else { label.as_str() }
                        ));
                    }
                }
                Err(e) => console::print_fmt(format_args!("ble: scan failed ({})\r\n", e)),
            }
        }
        _ => console::print_fmt(format_args!("usage: ble [status|reset|addr|scan [ms]]\r\n")),
    }
}

#[cfg(feature = "drv-ble-s3")]
fn cmd_ble(args: &[&str]) {
    use crate::drivers::ble_s3;

    match args.get(1).copied().unwrap_or("status") {
        "status" => console::print_fmt(format_args!(
            "ble: ready={} enabled={} scanning={} disc={}\r\n",
            ble_s3::is_ready(),
            ble_s3::is_enabled(),
            ble_s3::is_scanning(),
            ble_s3::is_discoverable()
        )),
        "addr" => {
            let a = ble_s3::bd_addr();
            console::print_fmt(format_args!(
                "ble: BD_ADDR {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}\r\n",
                a[0], a[1], a[2], a[3], a[4], a[5]
            ));
        }
        "scan" => {
            if ble_s3::request_scan() {
                console::print_fmt(format_args!("ble: scan started (run 'ble list' after ~2.5s)\r\n"));
            } else {
                console::print_fmt(format_args!("ble: driver not ready\r\n"));
            }
        }
        "list" => {
            let (devs, count) = ble_s3::devices();
            console::print_fmt(format_args!("ble: {} devices found\r\n", count));
            for d in devs[..count].iter() {
                let mut label = crate::services::StackBuf::<40>::new();
                if d.has_real_name || d.manufacturer_id.is_some() {
                    let nm = d.has_real_name.then(|| d.name_str());
                    crate::services::ble::format_device_label(
                        &mut label,
                        nm,
                        d.manufacturer_id,
                        &d.addr,
                    );
                }
                console::print_fmt(format_args!(
                    "  {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} | {:4} dBm | {}\r\n",
                    d.addr[0],
                    d.addr[1],
                    d.addr[2],
                    d.addr[3],
                    d.addr[4],
                    d.addr[5],
                    d.rssi,
                    if label.as_str().is_empty() {
                        "<unnamed>"
                    } else {
                        label.as_str()
                    }
                ));
            }
        }
        _ => console::print_fmt(format_args!("usage: ble [status|addr|scan|list]\r\n")),
    }
}

#[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
fn cmd_ble(_args: &[&str]) {
    console::print_fmt(format_args!("ble: not implemented on this board yet\r\n"));
}

#[cfg(feature = "has-display")]
fn cmd_kbd(args: &[&str]) {
    use crate::gui;
    use crate::kernel::input::{self, InputEvent};

    let Some(first) = args.get(1).copied() else {
        console::print_fmt(format_args!(
            "usage: kbd <text> | kbd bs | kbd enter | kbd esc\r\n"
        ));
        return;
    };

    let active = gui::has_active_text_input();
    match first {
        "bs" | "backspace" => input::push(InputEvent::KeyBackspace),
        "enter" | "submit" => input::push(InputEvent::KeyEnter),
        "esc" | "cancel" => input::push(InputEvent::KeyEsc),
        _ => {
            let text = args[1..].join(" ");
            for &b in text.as_bytes() {
                input::push(InputEvent::KeyChar(b));
            }
        }
    }

    if active {
        console::print_fmt(format_args!("kbd: ok\r\n"));
    } else {
        console::print_fmt(format_args!("kbd: no active input field\r\n"));
    }
}

#[cfg(not(feature = "has-display"))]
fn cmd_kbd(_args: &[&str]) {
    console::print_fmt(format_args!("kbd: display/gui is not enabled\r\n"));
}
