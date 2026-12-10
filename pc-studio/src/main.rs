mod mcp;
mod serial_bridge;

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, ColorImage, Pos2, RichText, Sense, TextureHandle, TextureOptions, Vec2};
use serial_bridge::{DecodedFrame, PortEntry, SerialBridge};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    BuildFlash,
    SerialShell,
    McpServer,
}

struct FlashProgress {
    active: bool,
    fraction: f32,
    stage: String,
    started_at: Option<Instant>,
    flash_started_at: Option<Instant>,
    last_ok: Option<bool>,
}

impl FlashProgress {
    fn idle() -> Self {
        Self {
            active: false,
            fraction: 0.0,
            stage: "Ready".into(),
            started_at: None,
            flash_started_at: None,
            last_ok: None,
        }
    }
}

struct StudioApp {
    repo_root: PathBuf,
    bridge: SerialBridge,
    mcp_state: mcp::McpServerState,
    ports: Vec<PortEntry>,
    selected_port: String,
    tab: Tab,
    board: String,
    baud_rate: String,
    release_build: bool,
    auto_refresh: bool,
    last_frame_req: Instant,
    frame_busy: Arc<AtomicBool>,
    pending_frame: Arc<Mutex<Option<DecodedFrame>>>,
    texture: Option<TextureHandle>,
    drag_start: Option<Pos2>,
    shell_input: String,
    mcp_port_str: String,
    logs: Arc<Mutex<Vec<String>>>,
    build_running: Arc<AtomicBool>,
    flash_progress: Arc<Mutex<FlashProgress>>,
}

impl StudioApp {
    fn new(repo_root: PathBuf) -> Self {
        let bridge = SerialBridge::new();
        let logs = Arc::new(Mutex::new(Vec::new()));
        let mcp_state = mcp::McpServerState {
            bridge: bridge.clone(),
            repo_root: repo_root.clone(),
            logs: logs.clone(),
            request_count: Arc::new(AtomicU64::new(0)),
            running: Arc::new(AtomicBool::new(false)),
        };

        let ports = serial_bridge::list_ports();
        let selected_port = ports
            .iter()
            .find(|p| p.kind == "USB")
            .or_else(|| ports.iter().find(|p| p.kind == "UART"))
            .or_else(|| ports.first())
            .map(|p| p.port.clone())
            .unwrap_or_else(|| "COM4".into());

        // Start embedded Rust HTTP MCP Server automatically on launch.
        mcp::spawn_http_server(mcp_state.clone(), mcp::DEFAULT_MCP_PORT);

        let mut app = Self {
            repo_root,
            bridge,
            mcp_state,
            ports,
            selected_port,
            tab: Tab::BuildFlash,
            board: "s3-lcd-ev-v1-5".into(),
            baud_rate: "921600".into(),
            release_build: false,
            auto_refresh: true,
            last_frame_req: Instant::now() - Duration::from_secs(2),
            frame_busy: Arc::new(AtomicBool::new(false)),
            pending_frame: Arc::new(Mutex::new(None)),
            texture: None,
            drag_start: None,
            shell_input: String::new(),
            mcp_port_str: mcp::DEFAULT_MCP_PORT.to_string(),
            logs,
            build_running: Arc::new(AtomicBool::new(false)),
            flash_progress: Arc::new(Mutex::new(FlashProgress::idle())),
        };

        app.log(format!("Detected {} serial port(s).", app.ports.len()));
        if !app.ports.is_empty() {
            app.connect_selected();
        }
        app
    }

    fn log(&self, msg: impl Into<String>) {
        self.mcp_state.log(msg);
    }

    fn refresh_ports(&mut self) {
        self.ports = serial_bridge::list_ports();
        if !self.ports.iter().any(|p| p.port == self.selected_port) {
            if let Some(best) = self
                .ports
                .iter()
                .find(|p| p.kind == "UART" || p.kind == "USB")
                .or_else(|| self.ports.first())
            {
                self.selected_port = best.port.clone();
            }
        }
        self.log(format!("Detected {} serial port(s).", self.ports.len()));
    }

    fn connect_selected(&mut self) {
        let port = self.selected_port.clone();
        let bridge = self.bridge.clone();
        let state = self.mcp_state.clone();
        std::thread::spawn(move || match bridge.connect(&port) {
            Ok(msg) => state.log(msg),
            Err(err) => state.log(err),
        });
    }

    fn trigger_frame_capture(&mut self) {
        if self.bridge.connected_info().is_none() {
            return;
        }
        if self
            .frame_busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        self.last_frame_req = Instant::now();
        let bridge = self.bridge.clone();
        let busy = self.frame_busy.clone();
        let slot = self.pending_frame.clone();
        std::thread::spawn(move || {
            if let Ok(frame) = bridge.capture_frame() {
                if let Ok(mut g) = slot.lock() {
                    *g = Some(frame);
                }
            }
            busy.store(false, Ordering::SeqCst);
        });
    }

    fn send_remote_async(&mut self, cmd: String) {
        if self.bridge.connected_info().is_none() {
            self.log("Not connected to board.");
            return;
        }
        let bridge = self.bridge.clone();
        let state = self.mcp_state.clone();
        std::thread::spawn(move || match bridge.send_remote(&cmd, 150) {
            Ok(resp) if !resp.is_empty() => state.log(resp),
            Err(e) => state.log(format!("Remote err: {e}")),
            _ => {}
        });
    }

    fn send_shell_async(&mut self, cmd: String) {
        if cmd.trim().is_empty() {
            return;
        }
        if self.bridge.connected_info().is_none() {
            self.log("Not connected. Click Connect first.");
            return;
        }
        let bridge = self.bridge.clone();
        let state = self.mcp_state.clone();
        std::thread::spawn(move || match bridge.send_shell(&cmd, 380) {
            Ok(resp) if !resp.is_empty() => state.log(resp),
            Err(e) => state.log(format!("Shell err: {e}")),
            _ => {}
        });
    }

    fn run_build_flash(&mut self, do_build: bool, do_flash: bool) {
        if self
            .build_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            self.log("Build/Flash already running...");
            return;
        }
        let prev_port = self.bridge.connected_info().map(|(p, _)| p);
        if do_flash {
            self.bridge.disconnect();
        }
        let repo_root = self.repo_root.clone();
        let board = self.board.clone();
        let baud = self.baud_rate.clone();
        let rel = self.release_build;
        let port = self.selected_port.clone();
        let running = self.build_running.clone();
        let bridge = self.bridge.clone();
        let state = self.mcp_state.clone();
        let prog = self.flash_progress.clone();

        if let Ok(mut p) = prog.lock() {
            p.active = true;
            p.fraction = 0.04;
            p.stage = if do_build {
                "Building firmware...".into()
            } else {
                format!("Connecting to {port}...")
            };
            p.started_at = Some(Instant::now());
            p.flash_started_at = None;
            p.last_ok = None;
        }

        std::thread::spawn(move || {
            let target_dir = std::env::var("LOCALAPPDATA")
                .map(|d| format!("{d}\\esp32-os-target"))
                .unwrap_or_else(|_| "target".into());
            let rel_flag = if rel { " --release" } else { "" };
            let prof = if rel { "release" } else { "debug" };
            let arch = if board.contains("s3") {
                "xtensa-esp32s3-none-elf"
            } else {
                "riscv32imafc-unknown-none-elf"
            };
            let chip = if board.contains("s3") {
                "esp32s3"
            } else {
                "esp32p4"
            };
            let elf = format!("{target_dir}\\{arch}\\{prof}\\esp32-os");

            let mut parts = vec![
                "$env:PATH = \"$env:USERPROFILE\\.cargo\\bin;$env:PATH\"".to_string(),
                "if (Test-Path \"$env:USERPROFILE\\export-esp.ps1\") { . \"$env:USERPROFILE\\export-esp.ps1\" | Out-Null }".to_string(),
            ];
            if do_build {
                parts.push(format!("cargo build-{board}{rel_flag} --target-dir \"{target_dir}\" 2>&1"));
                parts.push("if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }".into());
            }
            if do_flash {
                parts.push(format!(
                    "espflash flash --chip {chip} --port {port} --baud {baud} --non-interactive \"{elf}\" 2>&1"
                ));
            }
            let ps_cmd = parts.join("; ");
            state.log(format!(">>> {ps_cmd}"));

            let child_res = Command::new("powershell")
                .args(["-NoProfile", "-Command", &ps_cmd])
                .current_dir(&repo_root)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();

            match child_res {
                Ok(mut child) => {
                    if let Some(mut stdout) = child.stdout.take() {
                        let mut buf = [0u8; 512];
                        let mut acc = String::new();
                        while let Ok(n) = stdout.read(&mut buf) {
                            if n == 0 {
                                break;
                            }
                            acc.push_str(&String::from_utf8_lossy(&buf[..n]));
                            while let Some(pos) = acc.find(['\n', '\r']) {
                                let line = acc[..pos].trim().to_string();
                                acc.drain(..=pos);
                                if !line.is_empty() {
                                    state.log(&line);
                                    update_progress_from_line(&prog, &line, do_build, do_flash, &port);
                                }
                            }
                        }
                        if !acc.trim().is_empty() {
                            let line = acc.trim().to_string();
                            state.log(&line);
                            update_progress_from_line(&prog, &line, do_build, do_flash, &port);
                        }
                    }
                    let rc = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
                    state.log(format!("--- Finished (exit {rc}) ---"));
                    if let Ok(mut p) = prog.lock() {
                        p.active = false;
                        p.last_ok = Some(rc == 0);
                        if rc == 0 {
                            p.fraction = 1.0;
                            p.stage = if do_flash {
                                format!("Flash complete on {port}!")
                            } else {
                                "Build succeeded!".into()
                            };
                        } else {
                            p.stage = format!("Failed (exit {rc})");
                        }
                    }
                    if do_flash && rc == 0 {
                        if let Some(p) = prev_port {
                            std::thread::sleep(Duration::from_millis(1200));
                            if let Ok(m) = bridge.connect(&p) {
                                state.log(m);
                            }
                        }
                    }
                }
                Err(e) => {
                    state.log(format!("Process failed: {e}"));
                    if let Ok(mut p) = prog.lock() {
                        p.active = false;
                        p.last_ok = Some(false);
                        p.stage = format!("Error: {e}");
                    }
                }
            }
            running.store(false, Ordering::SeqCst);
        });
    }
}

fn update_progress_from_line(
    prog: &Arc<Mutex<FlashProgress>>,
    line: &str,
    _do_build: bool,
    do_flash: bool,
    port: &str,
) {
    let Ok(mut p) = prog.lock() else {
        return;
    };
    let low = line.to_ascii_lowercase();
    if low.contains("compiling ") {
        let cap = if do_flash { 0.42 } else { 0.92 };
        p.fraction = (p.fraction + 0.04).min(cap);
        p.stage = format!("Compiling: {}", line.trim());
    } else if low.contains("finished ") {
        p.fraction = if do_flash { 0.48 } else { 0.98 };
        p.stage = if do_flash {
            format!("Build OK -> Connecting to {port}...")
        } else {
            "Build finished!".into()
        };
    } else if low.contains("connecting") {
        p.fraction = p.fraction.max(0.52);
        p.stage = format!("Connecting to {port}...");
    } else if low.contains("using flash stub") {
        p.fraction = p.fraction.max(0.58);
        p.stage = "Flash stub loaded...".into();
    } else if low.contains("app/part. size") {
        p.fraction = p.fraction.max(0.64);
        p.flash_started_at = Some(Instant::now());
        p.stage = format!("Writing flash on {port}...");
    } else if low.contains("flashing has completed") {
        p.fraction = 0.99;
        p.stage = "Flashing completed! Rebooting board...".into();
    } else if let Some(pct) = extract_percent(line) {
        if do_flash && p.flash_started_at.is_some() {
            p.fraction = (0.64 + (pct as f32 / 100.0) * 0.35).clamp(0.64, 0.99);
            p.stage = format!("Flashing {port}: {pct}%");
        }
    }
}

fn extract_percent(line: &str) -> Option<u32> {
    let bytes = line.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'%' && i > 0 {
            let mut j = i;
            while j > 0 && bytes[j - 1].is_ascii_digit() {
                j -= 1;
            }
            if j < i {
                if let Ok(v) = line[j..i].parse::<u32>() {
                    if v <= 100 {
                        return Some(v);
                    }
                }
            }
        }
    }
    None
}

impl eframe::App for StudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Upload any freshly decoded LCD frame to GPU texture.
        if let Ok(mut slot) = self.pending_frame.lock() {
            if let Some(decoded) = slot.take() {
                let img = ColorImage::from_rgba_unmultiplied(
                    [decoded.width, decoded.height],
                    &decoded.rgba,
                );
                self.texture = Some(ctx.load_texture(
                    "esp32_lcd",
                    img,
                    TextureOptions::NEAREST,
                ));
            }
        }

        // Auto-refresh live LCD mirror every 1.2s.
        if self.auto_refresh
            && self.bridge.connected_info().is_some()
            && self.last_frame_req.elapsed() >= Duration::from_millis(1200)
        {
            self.trigger_frame_capture();
        }

        // Top toolbar
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("ESP32-OS STUDIO (RUST)")
                        .strong()
                        .size(16.0)
                        .color(Color32::from_rgb(45, 212, 191)),
                );
                ui.separator();

                ui.label("Port:");
                egui::ComboBox::from_id_salt("port_combo")
                    .selected_text(&self.selected_port)
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for p in &self.ports {
                            let lbl = format!("[{}] {} - {}", p.kind, p.port, p.desc);
                            ui.selectable_value(&mut self.selected_port, p.port.clone(), lbl);
                        }
                    });

                if ui.button("Scan").clicked() {
                    self.refresh_ports();
                }

                let conn_info = self.bridge.connected_info();
                if conn_info.is_some() {
                    if ui.button("Disconnect").clicked() {
                        self.bridge.disconnect();
                        self.log("Disconnected.");
                    }
                } else if ui.button("Connect").clicked() {
                    self.connect_selected();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some((port, uart)) = conn_info {
                        let mode = if uart { "UART" } else { "USB-JTAG" };
                        ui.label(
                            RichText::new(format!("Connected: {port} ({mode})"))
                                .color(Color32::from_rgb(52, 211, 153)),
                        );
                    } else {
                        ui.label(RichText::new("Disconnected").color(Color32::from_rgb(251, 191, 36)));
                    }
                });
            });
        });

        // Left panel: Live 480x480 GUI Mirror
        egui::SidePanel::left("gui_mirror")
            .resizable(false)
            .min_width(500.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("LIVE DEVICE GUI (480x480)")
                            .strong()
                            .color(Color32::from_rgb(96, 165, 250)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.checkbox(&mut self.auto_refresh, "Auto 1.2s");
                        if ui.button("Refresh").clicked() {
                            self.trigger_frame_capture();
                        }
                    });
                });

                let (rect, resp) = ui.allocate_exact_size(Vec2::new(480.0, 480.0), Sense::click_and_drag());
                ui.painter().rect_filled(rect, 4.0, Color32::from_rgb(8, 12, 18));
                if let Some(tex) = &self.texture {
                    ui.painter().image(
                        tex.id(),
                        rect,
                        egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Connect to board to mirror & control LCD",
                        egui::FontId::proportional(15.0),
                        Color32::from_rgb(120, 136, 156),
                    );
                }

                // Mouse click -> TAP, drag -> SWIPE
                if resp.drag_started() {
                    self.drag_start = resp.interact_pointer_pos();
                }
                if resp.drag_stopped() {
                    if let (Some(p0), Some(p1)) = (self.drag_start.take(), resp.interact_pointer_pos()) {
                        let x0 = (p0.x - rect.left()).clamp(0.0, 479.0) as i32;
                        let y0 = (p0.y - rect.top()).clamp(0.0, 479.0) as i32;
                        let x1 = (p1.x - rect.left()).clamp(0.0, 479.0) as i32;
                        let y1 = (p1.y - rect.top()).clamp(0.0, 479.0) as i32;
                        if (x1 - x0).abs() < 12 && (y1 - y0).abs() < 12 {
                            self.send_remote_async(format!("TAP {x1} {y1}"));
                        } else {
                            self.send_remote_async(format!("SWIPE {x0} {y0} {x1} {y1}"));
                        }
                    }
                } else if resp.clicked() {
                    if let Some(p) = resp.interact_pointer_pos() {
                        let x = (p.x - rect.left()).clamp(0.0, 479.0) as i32;
                        let y = (p.y - rect.top()).clamp(0.0, 479.0) as i32;
                        self.send_remote_async(format!("TAP {x} {y}"));
                    }
                }

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for (lbl, scr) in [
                        ("Home", "apps"),
                        ("System", "dashboard"),
                        ("Settings", "settings"),
                        ("Maps", "maps"),
                        ("Alarm", "alarm"),
                        ("Time", "time"),
                        ("Wi-Fi", "wifi"),
                        ("BT", "bluetooth"),
                    ] {
                        if ui.button(lbl).clicked() {
                            self.send_remote_async(format!("SCREEN {scr}"));
                        }
                    }
                });
            });

        // Right panel: Tabs + Output Log
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::BuildFlash, "Build & Flash");
                ui.selectable_value(&mut self.tab, Tab::SerialShell, "Serial Shell");
                ui.selectable_value(&mut self.tab, Tab::McpServer, "MCP Server");
            });
            ui.separator();

            match self.tab {
                Tab::BuildFlash => {
                    ui.horizontal(|ui| {
                        ui.label("Board:");
                        egui::ComboBox::from_id_salt("board_combo")
                            .selected_text(&self.board)
                            .show_ui(ui, |ui| {
                                for b in [
                                    "s3-lcd-ev-v1-5",
                                    "t-display-s3-touch",
                                    "waveshare-s3-lcd-4-3",
                                    "s3-devkitc-1",
                                    "p4-function-ev",
                                ] {
                                    ui.selectable_value(&mut self.board, b.to_string(), b);
                                }
                            });
                        ui.label("Baud:");
                        egui::ComboBox::from_id_salt("baud_combo")
                            .selected_text(&self.baud_rate)
                            .width(84.0)
                            .show_ui(ui, |ui| {
                                for b in ["921600", "460800", "115200"] {
                                    ui.selectable_value(&mut self.baud_rate, b.to_string(), b);
                                }
                            });
                        ui.checkbox(&mut self.release_build, "Release");
                    });
                    ui.add_space(6.0);
                    let busy = self.build_running.load(Ordering::Relaxed);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!busy, egui::Button::new("Build Only")).clicked() {
                            self.run_build_flash(true, false);
                        }
                        if ui.add_enabled(!busy, egui::Button::new("Flash Only")).clicked() {
                            self.run_build_flash(false, true);
                        }
                        if ui.add_enabled(!busy, egui::Button::new("Build & Flash")).clicked() {
                            self.run_build_flash(true, true);
                        }
                        if busy {
                            ui.spinner();
                        }
                    });
                    ui.add_space(6.0);
                    if let Ok(mut p) = self.flash_progress.lock() {
                        // Smoothly advance bar while writing flash so UI feels alive even between log lines
                        if p.active {
                            if let Some(fs) = p.flash_started_at {
                                let est = (0.64 + (fs.elapsed().as_secs_f32() / 12.0) * 0.32).min(0.96);
                                if est > p.fraction {
                                    p.fraction = est;
                                }
                            }
                        }
                        let elapsed = p
                            .started_at
                            .map(|s| format!("{:.1}s", s.elapsed().as_secs_f32()))
                            .unwrap_or_default();
                        let label = if elapsed.is_empty() {
                            p.stage.clone()
                        } else {
                            format!("{} ({elapsed})", p.stage)
                        };
                        let bar = egui::ProgressBar::new(p.fraction)
                            .text(label)
                            .show_percentage()
                            .animate(p.active);
                        ui.add(bar);
                    }
                }
                Tab::SerialShell => {
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.shell_input)
                                .hint_text("Type shell command (e.g. mem, ui alarm, wifi scan)..."),
                        );
                        if ui.button("Send").clicked()
                            || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        {
                            let cmd = std::mem::take(&mut self.shell_input);
                            self.send_shell_async(cmd);
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for c in ["help", "mem", "ui status", "ui alarm", "ui maps", "wifi scan", "ble list", "config"] {
                            if ui.button(c).clicked() {
                                self.send_shell_async(c.to_string());
                            }
                        }
                    });
                }
                Tab::McpServer => {
                    let is_up = self.mcp_state.running.load(Ordering::Relaxed);
                    let reqs = self.mcp_state.request_count.load(Ordering::Relaxed);
                    ui.horizontal(|ui| {
                        ui.label("Status:");
                        if is_up {
                            ui.label(
                                RichText::new(format!("RUNNING (http://127.0.0.1:{}/mcp)", self.mcp_port_str))
                                    .color(Color32::from_rgb(52, 211, 153))
                                    .strong(),
                            );
                        } else {
                            ui.label(RichText::new("STOPPED").color(Color32::from_rgb(251, 191, 36)));
                        }
                        ui.separator();
                        ui.label(format!("Requests: {reqs}"));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Port:");
                        ui.add(egui::TextEdit::singleline(&mut self.mcp_port_str).desired_width(60.0));
                        if is_up {
                            if ui.button("Stop MCP").clicked() {
                                self.mcp_state.running.store(false, Ordering::SeqCst);
                            }
                        } else if ui.button("Start MCP").clicked() {
                            let port = self.mcp_port_str.parse().unwrap_or(mcp::DEFAULT_MCP_PORT);
                            mcp::spawn_http_server(self.mcp_state.clone(), port);
                        }
                        if ui.button("Copy HTTP MCP Config").clicked() {
                            let cfg = format!(
                                "{{\n  \"mcpServers\": {{\n    \"esp32-os\": {{\n      \"url\": \"http://127.0.0.1:{}/mcp\"\n    }}\n  }}\n}}",
                                self.mcp_port_str
                            );
                            ctx.copy_text(cfg.clone());
                            self.log(format!("[MCP] Copied HTTP config:\n{cfg}"));
                        }
                        if ui.button("Copy Stdio MCP Config").clicked() {
                            let exe = std::env::current_exe()
                                .map(|p| p.to_string_lossy().replace('\\', "\\\\"))
                                .unwrap_or_else(|_| "esp32-os-studio.exe".into());
                            let cfg = format!(
                                "{{\n  \"mcpServers\": {{\n    \"esp32-os\": {{\n      \"command\": \"{exe}\",\n      \"args\": [\"--stdio\"]\n    }}\n  }}\n}}"
                            );
                            ctx.copy_text(cfg.clone());
                            self.log(format!("[MCP] Copied Stdio config:\n{cfg}"));
                        }
                    });
                    ui.label(
                        RichText::new("Tools: list_ports, build_firmware, flash_firmware, serial_command, device_state, ui_interact, capture_screen")
                            .small()
                            .color(Color32::from_rgb(148, 163, 184)),
                    );
                }
            }

            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new("OUTPUT LOG").strong().small());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Clear").clicked() {
                        if let Ok(mut g) = self.logs.lock() {
                            g.clear();
                        }
                    }
                });
            });

            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if let Ok(g) = self.logs.lock() {
                        for line in g.iter() {
                            ui.label(RichText::new(line).monospace().size(12.0));
                        }
                    }
                });
        });

        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

fn detect_repo_root() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("Cargo.toml").exists() && cwd.join("tools").exists() {
            return cwd;
        }
        if let Some(parent) = cwd.parent() {
            if parent.join("Cargo.toml").exists() && parent.join("tools").exists() {
                return parent.to_path_buf();
            }
        }
    }
    PathBuf::from(r"e:\git\esp32-os")
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let repo_root = detect_repo_root();

    if args.iter().any(|a| a == "--stdio") {
        let state = mcp::McpServerState {
            bridge: SerialBridge::new(),
            repo_root,
            logs: Arc::new(Mutex::new(Vec::new())),
            request_count: Arc::new(AtomicU64::new(0)),
            running: Arc::new(AtomicBool::new(true)),
        };
        mcp::run_stdio_server(state);
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 690.0])
            .with_title("ESP32-OS Studio (Rust) — Remote • Build • Flash • MCP"),
        ..Default::default()
    };

    eframe::run_native(
        "ESP32-OS Studio",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(StudioApp::new(repo_root)))
        }),
    )
}
