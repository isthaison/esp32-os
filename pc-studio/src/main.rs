mod mcp;
mod serial_bridge;
mod store_server;

use std::collections::BTreeSet;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Color32, ColorImage, Pos2, RichText, Sense, TextureHandle, TextureOptions, Vec2,
};
use serial_bridge::{DecodedFrame, PortEntry, SerialBridge};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    AppStore,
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
    store_state: store_server::StoreServerState,
    store_catalog: Vec<store_server::StoreAppItem>,
    store_filter: String,
    ports: Vec<PortEntry>,
    selected_port: String,
    last_port_scan: Instant,
    connecting_ports: Arc<Mutex<BTreeSet<String>>>,
    profile_sync_key: Option<(String, String)>,
    tab: Tab,
    board: String,
    baud_rate: String,
    release_build: bool,
    auto_refresh: bool,
    last_frame_req: Instant,
    frame_busy: Arc<AtomicBool>,
    pending_frame: Arc<Mutex<Option<(String, DecodedFrame)>>>,
    textures: std::collections::BTreeMap<String, TextureHandle>,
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

        // Start embedded Rust HTTP MCP Server (:8765) and App Store HTTP Server (:8088) automatically on launch.
        mcp::spawn_http_server(mcp_state.clone(), mcp::DEFAULT_MCP_PORT);
        let store_state = store_server::StoreServerState::new(
            repo_root.join("apps"),
            store_server::DEFAULT_STORE_PORT,
            logs.clone(),
        );
        store_server::spawn_store_server(store_state.clone());
        let store_catalog = store_state.load_catalog();

        let default_board = if cfg!(windows) {
            "s3-lcd-ev-v1-5"
        } else {
            "p4-function-ev"
        };

        let mut app = Self {
            repo_root,
            bridge,
            mcp_state,
            store_state,
            store_catalog,
            store_filter: String::new(),
            ports,
            selected_port,
            last_port_scan: Instant::now() - Duration::from_secs(3),
            connecting_ports: Arc::new(Mutex::new(BTreeSet::new())),
            profile_sync_key: None,
            tab: Tab::AppStore,
            board: default_board.into(),
            baud_rate: "921600".into(),
            release_build: false,
            auto_refresh: true,
            last_frame_req: Instant::now() - Duration::from_secs(2),
            frame_busy: Arc::new(AtomicBool::new(false)),
            pending_frame: Arc::new(Mutex::new(None)),
            textures: std::collections::BTreeMap::new(),
            drag_start: None,
            shell_input: String::new(),
            mcp_port_str: mcp::DEFAULT_MCP_PORT.to_string(),
            logs,
            build_running: Arc::new(AtomicBool::new(false)),
            flash_progress: Arc::new(Mutex::new(FlashProgress::idle())),
        };

        app.refresh_ports();
        app
    }

    fn log(&self, msg: impl Into<String>) {
        self.mcp_state.log(msg);
    }

    fn refresh_ports(&mut self) {
        let ports = serial_bridge::list_ports();
        let old_names: Vec<String> = self.ports.iter().map(|p| p.port.clone()).collect();
        let new_names: Vec<String> = ports.iter().map(|p| p.port.clone()).collect();
        let changed = old_names != new_names;
        self.ports = ports;

        let present: BTreeSet<&str> = self.ports.iter().map(|p| p.port.as_str()).collect();
        for (port, _, _, _) in self.bridge.connected_boards() {
            if !present.contains(port.as_str()) {
                self.bridge.disconnect_port(&port);
                self.textures.remove(&port);
                self.log(format!("Board disconnected: {port}"));
            }
        }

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
        self.last_port_scan = Instant::now();
        if changed {
            self.log(format!("Detected {} serial port(s).", self.ports.len()));
        }
        self.connect_all_boards();
    }

    fn connect_selected(&mut self) {
        let port = self.selected_port.clone();
        if self
            .bridge
            .connected_boards()
            .iter()
            .any(|(connected, _, _, _)| connected == &port)
        {
            self.bridge.select_active(&port);
        } else {
            self.connect_port_async(port);
        }
    }

    fn connect_port_async(&self, port: String) {
        if self
            .bridge
            .connected_boards()
            .iter()
            .any(|(connected, _, _, _)| connected == &port)
        {
            return;
        }
        let inserted = match self.connecting_ports.lock() {
            Ok(mut pending) => pending.insert(port.clone()),
            Err(_) => {
                self.log("Could not track pending serial connection: lock poisoned.");
                return;
            }
        };
        if !inserted {
            return;
        }
        let bridge = self.bridge.clone();
        let state = self.mcp_state.clone();
        let connecting = self.connecting_ports.clone();
        std::thread::spawn(move || {
            match bridge.connect(&port) {
                Ok(msg) => {
                    state.log(msg);
                    let lan_ip = store_server::detect_lan_ip();
                    let _ = bridge.send_shell_to(
                        &port,
                        &format!("pkg repo {lan_ip} 8088 /"),
                        200,
                    );
                }
                Err(err) => state.log(err),
            }
            if let Ok(mut pending) = connecting.lock() {
                pending.remove(&port);
            } else {
                state.log(format!(
                    "Could not clear pending connection for {port}: lock poisoned."
                ));
            }
        });
    }

    fn connect_all_boards(&mut self) {
        let targets = self
            .ports
            .iter()
            .filter(|p| p.kind == "USB" || p.kind == "UART")
            .map(|p| p.port.clone())
            .collect::<Vec<_>>();
        for port in targets {
            self.connect_port_async(port);
        }
    }

    fn sync_selected_board(&mut self) {
        let boards = self.bridge.connected_boards();
        if boards.is_empty() {
            self.profile_sync_key = None;
            return;
        }
        if !boards
            .iter()
            .any(|(port, _, _, _)| port == &self.selected_port)
        {
            self.selected_port = boards[0].0.clone();
        }
        if let Some((port, label, _, _)) = boards
            .iter()
            .find(|(port, _, _, _)| port == &self.selected_port)
        {
            self.bridge.select_active(port);
            let key = (port.clone(), label.clone());
            if self.profile_sync_key.as_ref() != Some(&key) {
                self.profile_sync_key = Some(key);
                if let Some(profile) = board_profile_from_label(label) {
                    self.board = profile.to_string();
                    self.log(format!(
                        "Detected {label} on {port}; selected firmware profile {profile}."
                    ));
                } else {
                    self.log(format!(
                        "Could not identify a firmware profile for {label} on {port}; select one manually."
                    ));
                }
            }
        }
    }

    fn activate_board_tab(&mut self, port: &str, label: &str) {
        if self.bridge.select_active(port) {
            self.selected_port = port.to_string();
            self.profile_sync_key = None;
            self.sync_selected_board();
            self.trigger_frame_capture();
            self.log(format!("Active board -> {port} ({label})"));
        }
    }

    fn trigger_frame_capture(&mut self) {
        let port = self.selected_port.clone();
        if !self
            .bridge
            .connected_boards()
            .iter()
            .any(|(connected, _, _, _)| connected == &port)
        {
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
            if let Ok(frame) = bridge
                .capture_frame_fast_from(&port)
                .or_else(|_| bridge.capture_frame_from(&port))
            {
                if let Ok(mut g) = slot.lock() {
                    *g = Some((port, frame));
                }
            }
            busy.store(false, Ordering::SeqCst);
        });
    }

    fn send_remote_async(&mut self, cmd: String) {
        let port = self.selected_port.clone();
        if !self
            .bridge
            .connected_boards()
            .iter()
            .any(|(connected, _, _, _)| connected == &port)
        {
            self.log("Not connected to board.");
            return;
        }
        let bridge = self.bridge.clone();
        let state = self.mcp_state.clone();
        std::thread::spawn(move || match bridge.send_remote_to(&port, &cmd, 150) {
            Ok(resp) if !resp.is_empty() => state.log(resp),
            Err(e) => state.log(format!("Remote err: {e}")),
            _ => {}
        });
    }

    fn send_shell_async(&mut self, cmd: String) {
        if cmd.trim().is_empty() {
            return;
        }
        let port = self.selected_port.clone();
        if !self
            .bridge
            .connected_boards()
            .iter()
            .any(|(connected, _, _, _)| connected == &port)
        {
            self.log("Not connected. Click Connect first.");
            return;
        }
        let bridge = self.bridge.clone();
        let state = self.mcp_state.clone();
        std::thread::spawn(move || match bridge.send_shell_to(&port, &cmd, 380) {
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
        let Some((feature, target, chip)) = firmware_profile(&self.board) else {
            self.log(format!("Unknown board profile: {}", self.board));
            self.build_running.store(false, Ordering::SeqCst);
            return;
        };
        let prev_port = self.bridge.connected_info().map(|(p, _)| p);
        if do_flash {
            self.bridge.disconnect_port(&self.selected_port);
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
            let elf = format!("{target_dir}\\{target}\\{prof}\\esp32-os");

            let mut parts = vec![
                "$env:PATH = \"$env:USERPROFILE\\.cargo\\bin;$env:PATH\"".to_string(),
                "if (Test-Path \"$env:USERPROFILE\\export-esp.ps1\") { . \"$env:USERPROFILE\\export-esp.ps1\" | Out-Null }".to_string(),
            ];
            if do_build {
                parts.push(format!(
                    "cargo build --target {target} --no-default-features --features {feature} --target-dir \"{target_dir}\"{rel_flag} 2>&1"
                ));
                parts.push("if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }".into());
            }
            if do_flash {
                let part_path = repo_root.join("partitions").join(format!("{board}.csv"));
                let part_arg = if part_path.exists() {
                    format!(" --partition-table \"{}\"", part_path.display())
                } else {
                    String::new()
                };
                parts.push(format!(
                    "espflash flash --chip {chip} --port {port} --baud {baud}{part_arg} --non-interactive \"{elf}\" 2>&1"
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
                                    update_progress_from_line(
                                        &prog, &line, do_build, do_flash, &port,
                                    );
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
            if do_flash {
                std::thread::sleep(Duration::from_millis(1200));
                match bridge.connect(&port) {
                    Ok(msg) => state.log(msg),
                    Err(err) => state.log(format!("Reconnect {port} failed: {err}")),
                }
                if let Some(active) = prev_port {
                    bridge.select_active(&active);
                }
            }
            running.store(false, Ordering::SeqCst);
        });
    }
}

pub(crate) fn firmware_profile(board: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match board {
        "s3-devkitc-1" => Some(("board-s3-devkitc-1", "xtensa-esp32s3-none-elf", "esp32s3")),
        "waveshare-s3-lcd-4-3" => Some((
            "board-waveshare-s3-lcd-4-3",
            "xtensa-esp32s3-none-elf",
            "esp32s3",
        )),
        "s3-lcd-ev-v1-5" => Some(("board-s3-lcd-ev-v1-5", "xtensa-esp32s3-none-elf", "esp32s3")),
        "t-display-s3-touch" => Some((
            "board-lilygo-t-display-s3-touch",
            "xtensa-esp32s3-none-elf",
            "esp32s3",
        )),
        "p4-function-ev" => Some((
            "board-p4-function-ev",
            "riscv32imafc-unknown-none-elf",
            "esp32p4",
        )),
        "waveshare-p4-7b" => Some((
            "board-waveshare-p4-7b",
            "riscv32imafc-unknown-none-elf",
            "esp32p4",
        )),
        "guition-jc1060p470" => Some((
            "board-guition-jc1060p470",
            "riscv32imafc-unknown-none-elf",
            "esp32p4",
        )),
        "sunton-s3-8048s043" => Some((
            "board-sunton-s3-8048s043",
            "xtensa-esp32s3-none-elf",
            "esp32s3",
        )),
        "s3-box-3" => Some(("board-esp32-s3-box-3", "xtensa-esp32s3-none-elf", "esp32s3")),
        _ => None,
    }
}

pub(crate) fn board_profile_from_label(label: &str) -> Option<&'static str> {
    let label = label.to_ascii_lowercase();
    if label.contains("t-display-s3") {
        Some("t-display-s3-touch")
    } else if label.contains("s3-lcd-ev") {
        Some("s3-lcd-ev-v1-5")
    } else if label.contains("p4-7b") || label.contains("ws-p4") || label.contains("p4-wifi6") {
        Some("waveshare-p4-7b")
    } else if label.contains("jc1060") || label.contains("guition") {
        Some("guition-jc1060p470")
    } else if label.contains("8048s043") || label.contains("sunton") {
        Some("sunton-s3-8048s043")
    } else if label.contains("box-3") || label.contains("box3") || label.contains("s3-box") {
        Some("s3-box-3")
    } else if label.contains("p4-function-ev") {
        Some("p4-function-ev")
    } else if label.contains("ws-s3-lcd") || label.contains("waveshare") {
        Some("waveshare-s3-lcd-4-3")
    } else if label.contains("s3-devkitc") {
        Some("s3-devkitc-1")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{board_profile_from_label, firmware_profile};

    #[test]
    fn detected_board_names_select_matching_firmware_profiles() {
        assert_eq!(
            board_profile_from_label("T-Display-S3"),
            Some("t-display-s3-touch")
        );
        assert_eq!(
            board_profile_from_label("S3-LCD-EV-1.5"),
            Some("s3-lcd-ev-v1-5")
        );
        assert_eq!(
            board_profile_from_label("WS-S3-LCD-4.3"),
            Some("waveshare-s3-lcd-4-3")
        );
        assert_eq!(
            board_profile_from_label("S3-DevKitC-1"),
            Some("s3-devkitc-1")
        );
        assert_eq!(
            board_profile_from_label("P4-Function-EV"),
            Some("p4-function-ev")
        );
        assert_eq!(
            board_profile_from_label("WS-P4-7B"),
            Some("waveshare-p4-7b")
        );
        assert_eq!(
            board_profile_from_label("S3-8048S043"),
            Some("sunton-s3-8048s043")
        );
        assert_eq!(
            board_profile_from_label("JC1060P470"),
            Some("guition-jc1060p470")
        );
        assert_eq!(board_profile_from_label("S3-BOX-3"), Some("s3-box-3"));
    }

    #[test]
    fn unknown_board_name_keeps_manual_profile_selection_available() {
        assert_eq!(board_profile_from_label("Unknown BLE Board"), None);
    }

    #[test]
    fn every_selectable_board_has_a_firmware_profile() {
        for board in [
            "s3-devkitc-1",
            "waveshare-s3-lcd-4-3",
            "s3-lcd-ev-v1-5",
            "t-display-s3-touch",
            "p4-function-ev",
            "waveshare-p4-7b",
            "guition-jc1060p470",
            "sunton-s3-8048s043",
            "s3-box-3",
        ] {
            assert!(
                firmware_profile(board).is_some(),
                "missing profile: {board}"
            );
        }
        assert_eq!(
            firmware_profile("s3-box-3"),
            Some(("board-esp32-s3-box-3", "xtensa-esp32s3-none-elf", "esp32s3"))
        );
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
        if self.last_port_scan.elapsed() >= Duration::from_secs(2) {
            self.refresh_ports();
        }
        self.sync_selected_board();

        // Upload any freshly decoded LCD frame to GPU texture.
        if let Ok(mut slot) = self.pending_frame.lock() {
            if let Some((port, decoded)) = slot.take() {
                let img = ColorImage::from_rgba_unmultiplied(
                    [decoded.width, decoded.height],
                    &decoded.rgba,
                );
                if self
                    .bridge
                    .connected_boards()
                    .iter()
                    .any(|(connected, _, _, _)| connected == &port)
                {
                    self.textures.insert(
                        port.clone(),
                        ctx.load_texture(format!("esp32_lcd_{port}"), img, TextureOptions::NEAREST),
                    );
                }
            }
        }

        // Auto-refresh live LCD mirror every 1.2s.
        if self.auto_refresh
            && self
                .bridge
                .connected_boards()
                .iter()
                .any(|(port, _, _, _)| port == &self.selected_port)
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
                let old_port = self.selected_port.clone();
                egui::ComboBox::from_id_salt("port_combo")
                    .selected_text(&self.selected_port)
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for p in &self.ports {
                            let lbl = format!("[{}] {} - {}", p.kind, p.port, p.desc);
                            ui.selectable_value(&mut self.selected_port, p.port.clone(), lbl);
                        }
                    });
                if self.selected_port != old_port {
                    self.profile_sync_key = None;
                    self.connect_selected();
                }

                if ui.button("Scan").clicked() {
                    self.refresh_ports();
                }

                if ui.button("Connect").clicked() {
                    self.connect_selected();
                }
                if ui.button("Connect All").clicked() {
                    self.connect_all_boards();
                }

                let boards = self.bridge.connected_boards();
                if !boards.is_empty() && ui.button("Disconnect All").clicked() {
                    self.bridge.disconnect_all();
                    self.textures.clear();
                    self.profile_sync_key = None;
                    self.log("Disconnected all boards.");
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some((port, uart)) = self.bridge.connected_info() {
                        let mode = if uart { "UART" } else { "USB-JTAG" };
                        ui.label(
                            RichText::new(format!(
                                "Active: {port} ({mode}) | {} board(s)",
                                boards.len()
                            ))
                            .color(Color32::from_rgb(48, 209, 88)),
                        );
                    } else {
                        ui.label(
                            RichText::new("Disconnected").color(Color32::from_rgb(255, 159, 10)),
                        );
                    }
                    ui.separator();
                    let store_ok = self.store_state.running.load(Ordering::Relaxed);
                    let store_lbl = format!(
                        "Store {}:{} ({} apps)",
                        self.store_state.lan_ip,
                        self.store_state.port,
                        self.store_catalog.len()
                    );
                    ui.label(
                        RichText::new(store_lbl).color(if store_ok {
                            Color32::from_rgb(10, 132, 255)
                        } else {
                            Color32::from_rgb(255, 69, 58)
                        }),
                    );
                });
            });

            // Each connected board gets its own tab and retains its latest frame.
            let boards = self.bridge.connected_boards();
            if !boards.is_empty() {
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Board tabs:")
                            .small()
                            .color(Color32::from_rgb(148, 163, 184)),
                    );
                    for (port, label, uart, is_active) in boards {
                        let mode = if uart { "UART" } else { "USB" };
                        if ui
                            .selectable_label(is_active, format!("{label} · {port} ({mode})"))
                            .clicked()
                        {
                            self.activate_board_tab(&port, &label);
                        }
                        if ui
                            .small_button("×")
                            .on_hover_text(format!("Disconnect {port}"))
                            .clicked()
                        {
                            self.bridge.disconnect_port(&port);
                            self.textures.remove(&port);
                            if self.selected_port == port {
                                self.profile_sync_key = None;
                            }
                            self.log(format!("Disconnected {port}."));
                        }
                    }
                });
            }
        });

        // Left panel: Live GUI Mirror auto-fitted to the connected board's native resolution
        let native_size = self
            .textures
            .get(&self.selected_port)
            .map(|texture| texture.size_vec2())
            .unwrap_or(Vec2::new(480.0, 480.0));
        let default_panel_w = if native_size.x > native_size.y * 1.3 {
            760.0
        } else {
            500.0
        };

        egui::SidePanel::left("gui_mirror")
            .resizable(true)
            .default_width(default_panel_w)
            .min_width(340.0)
            .show(ctx, |ui| {
                let texture = self.textures.get(&self.selected_port).cloned();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if let Some(tex) = &texture {
                            let size = tex.size();
                            format!("{} · LCD ({}x{})", self.selected_port, size[0], size[1])
                        } else {
                            format!("{} · LCD", self.selected_port)
                        })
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

                // Fit the board's native LCD resolution cleanly inside the panel while preserving exact aspect ratio.
                let avail_w = ui.available_width().max(200.0);
                let avail_h = (ui.available_height() - 68.0).max(160.0);
                let scale = (avail_w / native_size.x)
                    .min(avail_h / native_size.y)
                    .clamp(0.2, 2.0);
                let display_size = Vec2::new(
                    (native_size.x * scale).round(),
                    (native_size.y * scale).round(),
                );

                let (img_rect, resp) =
                    ui.allocate_exact_size(display_size, Sense::click_and_drag());
                ui.painter()
                    .rect_filled(img_rect, 4.0, Color32::from_rgb(8, 12, 18));
                if let Some(tex) = self.textures.get(&self.selected_port) {
                    ui.painter().image(
                        tex.id(),
                        img_rect,
                        egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    ui.painter().text(
                        img_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Connect to board to mirror & control LCD",
                        egui::FontId::proportional(15.0),
                        Color32::from_rgb(120, 136, 156),
                    );
                }

                // Scale-aware mapping keeps remote touch coordinates 1:1 with native LCD pixels.
                let map_pt = |p: Pos2| -> (i32, i32) {
                    (
                        ((p.x - img_rect.left()) / scale)
                            .floor()
                            .clamp(0.0, native_size.x - 1.0) as i32,
                        ((p.y - img_rect.top()) / scale)
                            .floor()
                            .clamp(0.0, native_size.y - 1.0) as i32,
                    )
                };

                if resp.drag_started() {
                    self.drag_start = resp.interact_pointer_pos();
                }
                if resp.drag_stopped() {
                    if let (Some(p0), Some(p1)) =
                        (self.drag_start.take(), resp.interact_pointer_pos())
                    {
                        let (x0, y0) = map_pt(p0);
                        let (x1, y1) = map_pt(p1);
                        if (x1 - x0).abs() < 12 && (y1 - y0).abs() < 12 {
                            self.send_remote_async(format!("TAP {x1} {y1}"));
                        } else {
                            self.send_remote_async(format!("SWIPE {x0} {y0} {x1} {y1}"));
                        }
                    }
                } else if resp.clicked() {
                    if let Some(p) = resp.interact_pointer_pos() {
                        let (x, y) = map_pt(p);
                        self.send_remote_async(format!("TAP {x} {y}"));
                    }
                }

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for (lbl, cmd) in [
                        ("Home", "svc call sys app:launcher"),
                        ("Switcher", "svc call sys app:switcher"),
                        ("Wi-Fi", "svc call net wifi"),
                        ("Bluetooth", "svc call net ble"),
                        ("App Store", "svc call net store"),
                        ("Files", "svc call sys app:files"),
                        ("Control", "svc call sys app:control"),
                        ("Camera", "svc call sys app:camera"),
                        ("Settings", "svc call sys settings"),
                    ] {
                        if ui.button(lbl).clicked() {
                            self.send_shell_async(cmd.to_string());
                        }
                    }
                });
            });

        // Right panel: Tabs + Output Log
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::AppStore, "App Store (:8088)");
                ui.selectable_value(&mut self.tab, Tab::BuildFlash, "Build & Flash");
                ui.selectable_value(&mut self.tab, Tab::SerialShell, "Serial Shell");
                ui.selectable_value(&mut self.tab, Tab::McpServer, "MCP Server (:8765)");
            });
            ui.separator();

            match self.tab {
                Tab::AppStore => {
                    ui.horizontal_wrapped(|ui| {
                        let reqs = self.store_state.request_count.load(Ordering::Relaxed);
                        ui.label(
                            RichText::new(format!(
                                "HTTP Store: http://{}:{}  |  {} apps  |  {} requests",
                                self.store_state.lan_ip,
                                self.store_state.port,
                                self.store_catalog.len(),
                                reqs
                            ))
                            .strong()
                            .color(Color32::from_rgb(10, 132, 255)),
                        );
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.button("Sync Repo to Board").clicked() {
                            let ip = self.store_state.lan_ip.clone();
                            let port = self.store_state.port;
                            self.send_shell_async(format!("pkg repo {ip} {port} /"));
                            self.send_shell_async("pkg update".into());
                        }
                        if ui.button("Rebuild All RN Apps").clicked() {
                            let repo = self.repo_root.clone();
                            let logs = self.logs.clone();
                            std::thread::spawn(move || {
                                let py = if cfg!(windows) { "python" } else { "python3" };
                                let out = Command::new(py)
                                    .args(["tools/esp32_app_sdk.py", "build", "all"])
                                    .current_dir(&repo)
                                    .output();
                                if let Ok(mut g) = logs.lock() {
                                    match out {
                                        Ok(o) => g.push(format!(
                                            "[SDK] build all (exit={:?}): {}",
                                            o.status.code(),
                                            String::from_utf8_lossy(&o.stdout).lines().count()
                                        )),
                                        Err(e) => g.push(format!("[SDK] build error: {e}")),
                                    }
                                }
                            });
                        }
                        if ui.button("Reload Catalog").clicked() {
                            self.store_catalog = self.store_state.load_catalog();
                        }
                        ui.label("Filter:");
                        ui.text_edit_singleline(&mut self.store_filter);
                    });
                    ui.separator();
                    let filter_lc = self.store_filter.to_lowercase();
                    let catalog = self.store_catalog.clone();
                    egui::ScrollArea::vertical()
                        .id_salt("store_catalog_scroll")
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for app in &catalog {
                                if !filter_lc.is_empty()
                                    && !app.id.to_lowercase().contains(&filter_lc)
                                    && !app.title.to_lowercase().contains(&filter_lc)
                                {
                                    continue;
                                }
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&app.title).strong());
                                    ui.label(
                                        RichText::new(format!("[{}]", app.category))
                                            .small()
                                            .color(Color32::from_rgb(142, 142, 147)),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("Open").clicked() {
                                                self.send_shell_async(format!(
                                                    "svc call sys app:{}",
                                                    app.id
                                                ));
                                            }
                                            if ui.small_button("Install").clicked() {
                                                self.send_shell_async(format!(
                                                    "pkg install {}",
                                                    app.id
                                                ));
                                            }
                                        },
                                    );
                                });
                                if !app.description.is_empty() {
                                    ui.label(
                                        RichText::new(&app.description)
                                            .small()
                                            .color(Color32::from_rgb(156, 163, 175)),
                                    );
                                }
                                ui.separator();
                            }
                        });
                }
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
                                    "waveshare-p4-7b",
                                    "guition-jc1060p470",
                                    "sunton-s3-8048s043",
                                    "s3-box-3",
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

fn apply_esp32_os_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    let bg = Color32::from_rgb(12, 18, 26); // #0C121A (esp32-os bg)
    let chrome = Color32::from_rgb(17, 24, 34); // #111822 (esp32-os chrome)
    let surface = Color32::from_rgb(22, 31, 43); // #161F2B (esp32-os surface)
    let surface_hi = Color32::from_rgb(30, 42, 58); // #1E2A3A (esp32-os surface_hi)
    let border = Color32::from_rgb(38, 53, 71); // #263547 (esp32-os border)
    let accent = Color32::from_rgb(45, 212, 191); // #2DD4BF (esp32-os teal)
    let accent_dark = Color32::from_rgb(14, 96, 89); // #0E6059
    let text = Color32::from_rgb(230, 237, 243); // #E6EDF3

    v.panel_fill = bg;
    v.window_fill = chrome;
    v.extreme_bg_color = Color32::from_rgb(8, 12, 18);
    v.faint_bg_color = surface;
    v.selection.bg_fill = accent_dark;
    v.selection.stroke = egui::Stroke::new(1.0_f32, accent);
    v.window_rounding = egui::Rounding::same(12.0);
    v.window_shadow = egui::epaint::Shadow::NONE;
    v.popup_shadow = egui::epaint::Shadow::NONE;

    v.widgets.noninteractive.bg_fill = surface;
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, border);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, text);
    v.widgets.noninteractive.rounding = egui::Rounding::same(8.0);

    v.widgets.inactive.bg_fill = surface_hi;
    v.widgets.inactive.weak_bg_fill = surface_hi;
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, border);
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, text);
    v.widgets.inactive.rounding = egui::Rounding::same(8.0);

    v.widgets.hovered.bg_fill = accent_dark;
    v.widgets.hovered.weak_bg_fill = accent_dark;
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, accent);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.hovered.rounding = egui::Rounding::same(8.0);

    v.widgets.active.bg_fill = accent;
    v.widgets.active.weak_bg_fill = accent;
    v.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, bg);
    v.widgets.active.rounding = egui::Rounding::same(8.0);

    ctx.set_visuals(v);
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
            apply_esp32_os_theme(&cc.egui_ctx);
            Ok(Box::new(StudioApp::new(repo_root)))
        }),
    )
}
