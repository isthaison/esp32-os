use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use serde_json::{Value, json};

use crate::firmware_profile;
use crate::serial_bridge::{self, SerialBridge};

pub const DEFAULT_MCP_PORT: u16 = 8765;

#[derive(Clone)]
pub struct McpServerState {
    pub bridge: SerialBridge,
    pub repo_root: PathBuf,
    pub logs: Arc<Mutex<Vec<String>>>,
    pub request_count: Arc<AtomicU64>,
    pub running: Arc<AtomicBool>,
}

impl McpServerState {
    pub fn log(&self, msg: impl Into<String>) {
        let s = msg.into();
        if let Ok(mut guard) = self.logs.lock() {
            guard.push(s);
            if guard.len() > 400 {
                let drain = guard.len() - 400;
                guard.drain(0..drain);
            }
        }
    }

    pub fn tools_spec() -> Value {
        json!([
            {
                "name": "list_ports",
                "description": "List connected ESP32-S3 USB-JTAG and UART COM ports.",
                "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
            },
            {
                "name": "build_firmware",
                "description": "Build esp32-os firmware for a target board profile.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "board": { "type": "string", "description": "Board profile (default: s3-lcd-ev-v1-5)" },
                        "release": { "type": "boolean", "description": "Build in release mode" }
                    },
                    "additionalProperties": false
                }
            },
            {
                "name": "flash_firmware",
                "description": "Build and flash esp32-os firmware via tools/flash.ps1 (auto-releases Studio COM port).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "mode": { "type": "string", "enum": ["usb", "uart", "auto"] },
                        "board": {
                            "type": "string",
                            "enum": ["s3-devkitc-1", "waveshare-s3-lcd-4-3", "s3-lcd-ev-v1-5", "t-display-s3-touch", "p4-function-ev", "waveshare-p4-7b", "guition-jc1060p470", "sunton-s3-8048s043", "s3-box-3"]
                        },
                        "port": { "type": "string" },
                        "release": { "type": "boolean" },
                        "skip_build": { "type": "boolean" }
                    },
                    "additionalProperties": false
                }
            },
            {
                "name": "serial_command",
                "description": "Execute a shell command on esp32-os (mem, ui status, ui alarm, ui maps, wifi scan, ble list, config).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string" },
                        "wait_ms": { "type": "integer" },
                        "port": { "type": "string", "description": "Connected board COM port; defaults to the active board" }
                    },
                    "required": ["command"],
                    "additionalProperties": false
                }
            },
            {
                "name": "device_state",
                "description": "Query live JSON telemetry from a connected esp32-os board (remote STATE). Optionally target a specific connected COM port.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "port": { "type": "string", "description": "Connected board COM port, e.g. COM5; defaults to the active board" } },
                    "additionalProperties": false
                }
            },
            {
                "name": "ui_interact",
                "description": "Control a connected ESP32-OS GUI remotely: tap, swipe, screen, key, key_enter, key_bs, key_esc. Optionally target a specific connected COM port.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "port": { "type": "string", "description": "Connected board COM port; defaults to the active board" },
                        "action": { "type": "string", "enum": ["tap", "swipe", "screen", "key", "key_enter", "key_bs", "key_esc"] },
                        "x": { "type": "integer" },
                        "y": { "type": "integer" },
                        "x2": { "type": "integer" },
                        "y2": { "type": "integer" },
                        "screen": { "type": "string" },
                        "text": { "type": "string" }
                    },
                    "required": ["action"],
                    "additionalProperties": false
                }
            },
            {
                "name": "capture_screen",
                "description": "Capture a native-resolution PNG screenshot of a connected board LCD. Optionally target a specific connected COM port.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "port": { "type": "string", "description": "Connected board COM port; defaults to the active board" },
                        "save_path": { "type": "string" }
                    },
                    "additionalProperties": false
                }
            }
        ])
    }

    pub fn handle_jsonrpc(&self, req: &Value) -> Option<Value> {
        self.request_count.fetch_add(1, Ordering::Relaxed);
        let id = req.get("id").cloned();
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        if id.is_none() && method.starts_with("notifications/") {
            return None;
        }
        let id_val = id.unwrap_or(Value::Null);

        match method {
            "initialize" => {
                let ver = params
                    .get("protocolVersion")
                    .and_then(|v| v.as_str())
                    .unwrap_or("2024-11-05");
                self.log(format!("[MCP] initialize ({ver})"));
                Some(json!({
                    "jsonrpc": "2.0",
                    "id": id_val,
                    "result": {
                        "protocolVersion": ver,
                        "capabilities": { "tools": { "listChanged": false } },
                        "serverInfo": { "name": "esp32-os-studio-rust-mcp", "version": "1.0.0" }
                    }
                }))
            }
            "ping" => Some(json!({ "jsonrpc": "2.0", "id": id_val, "result": {} })),
            "tools/list" => {
                self.log("[MCP] tools/list");
                Some(json!({
                    "jsonrpc": "2.0",
                    "id": id_val,
                    "result": { "tools": Self::tools_spec() }
                }))
            }
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                self.log(format!("[MCP] tools/call {name}"));
                let (content, is_err) = self.call_tool(name, &args);
                Some(json!({
                    "jsonrpc": "2.0",
                    "id": id_val,
                    "result": { "content": content, "isError": is_err }
                }))
            }
            _ => Some(json!({
                "jsonrpc": "2.0",
                "id": id_val,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            })),
        }
    }

    fn ensure_connected(&self) -> Result<String, String> {
        if let Some((port, _)) = self.bridge.connected_info() {
            return Ok(port);
        }
        let ports = serial_bridge::list_ports();
        let best = ports
            .iter()
            .find(|p| p.kind == "UART")
            .or_else(|| ports.iter().find(|p| p.kind == "USB"))
            .or_else(|| ports.first())
            .ok_or("No ESP32-S3 COM port detected")?;
        let msg = self.bridge.connect(&best.port)?;
        self.log(format!("[MCP] {msg}"));
        Ok(best.port.clone())
    }

    fn ensure_port_connected(&self, port: &str) -> Result<String, String> {
        if self
            .bridge
            .connected_boards()
            .iter()
            .any(|(connected, _, _, _)| connected == port)
        {
            return Ok(port.to_string());
        }
        if !serial_bridge::list_ports()
            .iter()
            .any(|entry| entry.port == port)
        {
            return Err(format!("Serial port {port} is not available"));
        }
        let msg = self.bridge.connect(port)?;
        self.log(format!("[MCP] {msg}"));
        Ok(port.to_string())
    }

    fn target_port(&self, args: &Value) -> Result<String, String> {
        match args.get("port").and_then(|v| v.as_str()) {
            Some(port) => self.ensure_port_connected(port),
            None => self.ensure_connected(),
        }
    }

    fn call_tool(&self, name: &str, args: &Value) -> (Value, bool) {
        match name {
            "list_ports" => {
                let ports = serial_bridge::list_ports();
                let active = self.bridge.connected_info().map(|(p, _)| p);
                let txt = serde_json::to_string_pretty(&json!({
                    "ports": ports,
                    "connected_port": active,
                    "connected_boards": self.bridge.connected_boards()
                }))
                .unwrap_or_default();
                (json!([{ "type": "text", "text": txt }]), false)
            }
            "build_firmware" => {
                let board = args
                    .get("board")
                    .and_then(|v| v.as_str())
                    .unwrap_or("s3-lcd-ev-v1-5");
                let Some((feature, target, _chip)) = firmware_profile(board) else {
                    return (
                        json!([{ "type": "text", "text": format!("Unknown board profile: {board}") }]),
                        true,
                    );
                };
                let rel = args
                    .get("release")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let rel_flag = if rel { " --release" } else { "" };
                let target_dir = std::env::var("LOCALAPPDATA")
                    .map(|d| format!("{d}\\esp32-os-target"))
                    .unwrap_or_else(|_| "target".into());
                let ps = format!(
                    "$env:PATH = \"$env:USERPROFILE\\.cargo\\bin;$env:PATH\"; \
                     if (Test-Path \"$env:USERPROFILE\\export-esp.ps1\") {{ . \"$env:USERPROFILE\\export-esp.ps1\" | Out-Null }}; \
                     cargo build --target {target} --no-default-features --features {feature} --target-dir \"{target_dir}\"{rel_flag}"
                );
                match Command::new("powershell")
                    .args(["-NoProfile", "-Command", &ps])
                    .current_dir(&self.repo_root)
                    .output()
                {
                    Ok(out) => {
                        let code = out.status.code().unwrap_or(-1);
                        let combined = format!(
                            "exit_code={code}\n{}\n{}",
                            String::from_utf8_lossy(&out.stdout),
                            String::from_utf8_lossy(&out.stderr)
                        );
                        (
                            json!([{ "type": "text", "text": combined.trim() }]),
                            code != 0,
                        )
                    }
                    Err(e) => (
                        json!([{ "type": "text", "text": format!("Spawn failed: {e}") }]),
                        true,
                    ),
                }
            }
            "flash_firmware" => {
                let prev_port = self.bridge.connected_info().map(|(p, _)| p);
                let mode = args.get("mode").and_then(|v| v.as_str()).unwrap_or("usb");
                let board = args
                    .get("board")
                    .and_then(|v| v.as_str())
                    .unwrap_or("s3-lcd-ev-v1-5");
                if firmware_profile(board).is_none() {
                    return (
                        json!([{ "type": "text", "text": format!("Unknown board profile: {board}") }]),
                        true,
                    );
                }
                let flash_port = args
                    .get("port")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .or_else(|| prev_port.clone());
                if let Some(port) = &flash_port {
                    self.bridge.disconnect_port(port);
                }
                std::thread::sleep(Duration::from_millis(200));

                let release = args
                    .get("release")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let skip_build = args
                    .get("skip_build")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);

                #[cfg(windows)]
                let res = {
                    let mut cmd = Command::new("powershell");
                    cmd.args([
                        "-NoProfile",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-File",
                        &self
                            .repo_root
                            .join("tools")
                            .join("flash.ps1")
                            .to_string_lossy(),
                        "-Mode",
                        mode,
                        "-Board",
                        board,
                    ])
                    .current_dir(&self.repo_root);
                    if let Some(p) = flash_port.as_deref() {
                        cmd.args(["-Port", p]);
                    }
                    if release {
                        cmd.arg("-Release");
                    }
                    if skip_build {
                        cmd.arg("-SkipBuild");
                    }
                    cmd.output()
                };

                #[cfg(not(windows))]
                let res = {
                    let (feature, target, chip) = firmware_profile(board).unwrap();
                    let profile_dir = if release { "release" } else { "debug" };
                    let rel_flag = if release { "--release" } else { "" };
                    let toolchain = if chip == "esp32p4" { "+nightly" } else { "+esp" };
                    let port_arg = flash_port
                        .as_deref()
                        .map(|p| format!("--port {p}"))
                        .unwrap_or_default();
                    let target_dir = resolve_cargo_target_dir(&self.repo_root);
                    let elf = format!("{target_dir}/{target}/{profile_dir}/esp32-os");
                    let part_csv = format!("partitions/{board}.csv");
                    let part_arg = if self.repo_root.join(&part_csv).exists() {
                        format!("--partition-table {part_csv}")
                    } else {
                        String::new()
                    };
                    let extra_flash = if chip == "esp32p4" {
                        let bl = format!("{target_dir}/bootloader-p4-v01.bin");
                        let bl_arg = if std::path::Path::new(&bl).exists() {
                            format!("--bootloader {bl}")
                        } else {
                            String::new()
                        };
                        format!("--min-chip-rev 0.0 {bl_arg} {part_arg}")
                    } else {
                        part_arg
                    };
                    let build_step = if skip_build {
                        String::new()
                    } else if chip == "esp32p4" {
                        format!(
                            "cargo {toolchain} build --target {target} --no-default-features --features {feature} {rel_flag} && "
                        )
                    } else {
                        format!(
                            "source ~/export-esp.sh 2>/dev/null || true; cargo {toolchain} build --target {target} --no-default-features --features {feature} {rel_flag} && "
                        )
                    };
                    let script = format!(
                        "{build_step}espflash flash --chip {chip} {port_arg} --baud 460800 --non-interactive {extra_flash} {elf}"
                    );
                    Command::new("bash")
                        .args(["-lc", &script])
                        .current_dir(&self.repo_root)
                        .output()
                };
                if let Some(p) = &flash_port {
                    std::thread::sleep(Duration::from_millis(800));
                    if let Err(e) = self.bridge.connect(p) {
                        self.log(format!("[MCP] Reconnect {p} failed: {e}"));
                    }
                }
                if let Some(active) = prev_port {
                    self.bridge.select_active(&active);
                }
                match res {
                    Ok(out) => {
                        let code = out.status.code().unwrap_or(-1);
                        let combined = format!(
                            "exit_code={code}\n{}\n{}",
                            String::from_utf8_lossy(&out.stdout),
                            String::from_utf8_lossy(&out.stderr)
                        );
                        (
                            json!([{ "type": "text", "text": combined.trim() }]),
                            code != 0,
                        )
                    }
                    Err(e) => (
                        json!([{ "type": "text", "text": format!("Flash failed: {e}") }]),
                        true,
                    ),
                }
            }
            "serial_command" => {
                let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
                let wait_ms = args.get("wait_ms").and_then(|v| v.as_u64()).unwrap_or(450);
                let port = match self.target_port(args) {
                    Ok(port) => port,
                    Err(e) => return (json!([{ "type": "text", "text": e }]), true),
                };
                match self.bridge.send_shell_to(&port, cmd, wait_ms) {
                    Ok(out) => (json!([{ "type": "text", "text": out }]), false),
                    Err(e) => (json!([{ "type": "text", "text": e }]), true),
                }
            }
            "device_state" => {
                let port = match self.target_port(args) {
                    Ok(port) => port,
                    Err(e) => return (json!([{ "type": "text", "text": e }]), true),
                };
                match self.bridge.send_remote_to(&port, "STATE", 260) {
                    Ok(out) => (json!([{ "type": "text", "text": out }]), false),
                    Err(e) => (json!([{ "type": "text", "text": e }]), true),
                }
            }
            "ui_interact" => {
                let port = match self.target_port(args) {
                    Ok(port) => port,
                    Err(e) => return (json!([{ "type": "text", "text": e }]), true),
                };
                let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
                let wire = match action {
                    "tap" => format!(
                        "TAP {} {}",
                        args.get("x").and_then(|v| v.as_i64()).unwrap_or(240),
                        args.get("y").and_then(|v| v.as_i64()).unwrap_or(240)
                    ),
                    "swipe" => format!(
                        "SWIPE {} {} {} {}",
                        args.get("x").and_then(|v| v.as_i64()).unwrap_or(240),
                        args.get("y").and_then(|v| v.as_i64()).unwrap_or(400),
                        args.get("x2").and_then(|v| v.as_i64()).unwrap_or(240),
                        args.get("y2").and_then(|v| v.as_i64()).unwrap_or(120)
                    ),
                    "screen" => format!(
                        "SCREEN {}",
                        args.get("screen")
                            .and_then(|v| v.as_str())
                            .unwrap_or("dashboard")
                    ),
                    "key" => format!(
                        "KEY {}",
                        args.get("text").and_then(|v| v.as_str()).unwrap_or("")
                    ),
                    "key_enter" => "KEY_ENTER".into(),
                    "key_bs" => "KEY_BS".into(),
                    "key_esc" => "KEY_ESC".into(),
                    other => {
                        return (
                            json!([{ "type": "text", "text": format!("Unknown action: {other}") }]),
                            true,
                        );
                    }
                };
                match self.bridge.send_remote_to(&port, &wire, 220) {
                    Ok(out) => (json!([{ "type": "text", "text": out }]), false),
                    Err(e) => (json!([{ "type": "text", "text": e }]), true),
                }
            }
            "capture_screen" => {
                let port = match self.target_port(args) {
                    Ok(port) => port,
                    Err(e) => return (json!([{ "type": "text", "text": e }]), true),
                };
                match self
                    .bridge
                    .capture_frame_from(&port)
                    .and_then(|f| serial_bridge::encode_rgba_png(&f))
                {
                    Ok(png_bytes) => {
                        if let Some(path) = args.get("save_path").and_then(|v| v.as_str()) {
                            let _ = std::fs::write(path, &png_bytes);
                        }
                        let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
                        (
                            json!([
                                { "type": "text", "text": format!("Captured native-resolution PNG ({} bytes)", png_bytes.len()) },
                                { "type": "image", "data": b64, "mimeType": "image/png" }
                            ]),
                            false,
                        )
                    }
                    Err(e) => (json!([{ "type": "text", "text": e }]), true),
                }
            }
            _ => (
                json!([{ "type": "text", "text": format!("Unknown tool: {name}") }]),
                true,
            ),
        }
    }
}

pub fn spawn_http_server(state: McpServerState, port: u16) {
    state.running.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        let addr = format!("127.0.0.1:{port}");
        let Ok(listener) = TcpListener::bind(&addr) else {
            state.log(format!("[MCP] Failed to bind http://{addr}"));
            state.running.store(false, Ordering::SeqCst);
            return;
        };
        let _ = listener.set_nonblocking(true);
        state.log(format!(
            "[MCP] Rust HTTP MCP server listening on http://{addr}/mcp"
        ));

        while state.running.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let st = state.clone();
                    std::thread::spawn(move || handle_http_client(stream, &st));
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => break,
            }
        }
        state.log("[MCP] HTTP server stopped.");
    });
}

fn handle_http_client(mut stream: TcpStream, state: &McpServerState) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut header_buf = Vec::new();
    let mut byte = [0u8; 1];
    while header_buf.len() < 8192 {
        match stream.read(&mut byte) {
            Ok(1) => {
                header_buf.push(byte[0]);
                if header_buf.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            _ => return,
        }
    }
    let header_str = String::from_utf8_lossy(&header_buf);
    let mut lines = header_str.lines();
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");

    let mut content_len = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
    }

    if method == "OPTIONS" {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Accept\r\nContent-Length: 0\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if method == "GET" && (path == "/" || path == "/health") {
        let body = json!({
            "status": "ok",
            "server": "esp32-os-studio-rust-mcp",
            "endpoint": "/mcp",
            "requests": state.request_count.load(Ordering::Relaxed)
        })
        .to_string();
        write_json_resp(&mut stream, 200, "OK", &body);
        return;
    }

    if method == "POST" && (path == "/mcp" || path == "/") {
        let mut body = vec![0u8; content_len.min(1024 * 1024)];
        if content_len > 0 && stream.read_exact(&mut body).is_err() {
            return;
        }
        match serde_json::from_slice::<Value>(&body) {
            Ok(req) => match state.handle_jsonrpc(&req) {
                Some(resp) => write_json_resp(&mut stream, 200, "OK", &resp.to_string()),
                None => write_json_resp(&mut stream, 202, "Accepted", ""),
            },
            Err(e) => {
                let err = json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":format!("{e}")}}).to_string();
                write_json_resp(&mut stream, 400, "Bad Request", &err);
            }
        }
        return;
    }

    write_json_resp(
        &mut stream,
        404,
        "Not Found",
        "{\"error\":\"Use POST /mcp or GET /health\"}",
    );
}

fn write_json_resp(stream: &mut TcpStream, code: u16, reason: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

#[cfg(not(windows))]
fn resolve_cargo_target_dir(repo_root: &std::path::Path) -> String {
    if let Ok(cfg) = std::fs::read_to_string(repo_root.join(".cargo").join("config.toml")) {
        for line in cfg.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("target-dir") {
                if let Some((_, val)) = rest.split_once('=') {
                    let clean = val.trim().trim_matches('"').trim_matches('\'');
                    if !clean.is_empty() {
                        return clean.to_string();
                    }
                }
            }
        }
    }
    "target".to_string()
}

pub fn run_stdio_server(state: McpServerState) {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in BufReader::new(stdin.lock()).lines().flatten() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(req) = serde_json::from_str::<Value>(trimmed) {
            if let Some(resp) = state.handle_jsonrpc(&req) {
                let _ = writeln!(stdout, "{resp}");
                let _ = stdout.flush();
            }
        }
    }
}
