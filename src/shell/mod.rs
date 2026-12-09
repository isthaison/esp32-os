//! An interactive shell on the serial console.
//!
//! The shell is polled from the kernel main loop, not run as a task: it is part
//! of the kernel's "user interface". Commands can spawn tasks, inspect the
//! scheduler and the heap, and crash the kernel on purpose.

use alloc::vec::Vec;

use crate::drivers::console;
use crate::kernel::{VERSION, executor, heap, time};

const MAX_LINE: usize = 160;

static SHELL: crate::kernel::sync::Mutex<Shell> = crate::kernel::sync::Mutex::new(Shell::new());

pub struct Shell {
    line: [u8; MAX_LINE],
    len: usize,
    skip_lf: bool,
    escape: u8,
}

impl Shell {
    const fn new() -> Self {
        Self {
            line: [0; MAX_LINE],
            len: 0,
            skip_lf: false,
            escape: 0,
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
            #[cfg(feature = "chip-esp32p4")]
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
        "board" => cmd_board(),
        "mem" | "heap" | "free" => cmd_mem(),
        "uptime" => cmd_uptime(),
        "ui" => cmd_ui(args),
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
         \x20 board             board and chip information\r\n\
         \x20 mem | heap        heap usage\r\n\
         \x20 uptime            time since boot\r\n\
         \x20 echo <text>       print text back\r\n\
         \x20 sleep <ms>        spawn a task that sleeps, then prints\r\n\
         \x20 demo [n] [ms]     spawn n counter tasks (default 3, 1000 ms)\r\n\
         \x20 kill <id>         stop a task\r\n\
         \x20 ui [screen]      show the GUI: status|on|off|next|1-4\r\n\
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
        "heap: {} / {} bytes used ({}%), {} bytes free\r\n",
        stats.used, stats.total, pct, stats.free
    ));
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
    if executor::EXECUTOR.kill(id as u32) {
        console::print_fmt(format_args!("task {} aborted\r\n", id));
    } else {
        console::print_fmt(format_args!("no task with id {}\r\n", id));
    }
}

/// `ui` shell command: inspect and drive the graphical interface.
#[cfg(feature = "chip-esp32p4")]
fn cmd_ui(args: &[&str]) {
    use crate::gui::{self, Screen};

    let arg = args.get(1).copied().unwrap_or("status");
    match arg {
        "status" => {
            let (screen, enabled, frames) = gui::status();
            console::print_fmt(format_args!(
                "ui: screen {}/{} ({}) | rendering {} | {} frames drawn\r\n",
                screen.index() + 1,
                Screen::ALL.len(),
                screen.name(),
                if enabled { "on" } else { "off" },
                frames
            ));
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
        "next" | "cycle" => {
            gui::next_screen();
            let (screen, _, _) = gui::status();
            console::print_fmt(format_args!(
                "ui: screen {} ({})\r\n",
                screen.index() + 1,
                screen.name()
            ));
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
                "usage: ui [status|on|off|next|1|2|3|4|dashboard|tasks|about|apps]\r\n"
            )),
        },
    }
}

/// `ui` shell command on boards without a display.
#[cfg(not(feature = "chip-esp32p4"))]
fn cmd_ui(_args: &[&str]) {
    console::print_fmt(format_args!(
        "ui: this board has no display; the GUI is only built for the ESP32-P4\r\n"
    ));
}
