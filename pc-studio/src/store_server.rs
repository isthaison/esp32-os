//! Embedded HTTP App Store Server (`0.0.0.0:8088`) inside ESP32-OS PC Studio.
//!
//! Serves `apps/index.json` and `apps/<id>/app.eapp` directly from the workspace
//! so connected ESP32-P4 / ESP32-S3 boards can sync and install React Native apps
//! over Wi-Fi without launching any external web server.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub const DEFAULT_STORE_PORT: u16 = 8088;

#[derive(Clone)]
pub struct StoreAppItem {
    pub id: String,
    pub title: String,
    pub category: String,
    pub description: String,
}

#[derive(Clone)]
pub struct StoreServerState {
    pub apps_dir: PathBuf,
    pub port: u16,
    pub lan_ip: String,
    pub running: Arc<AtomicBool>,
    pub request_count: Arc<AtomicU64>,
    pub logs: Arc<Mutex<Vec<String>>>,
}

impl StoreServerState {
    pub fn new(apps_dir: PathBuf, port: u16, logs: Arc<Mutex<Vec<String>>>) -> Self {
        Self {
            apps_dir,
            port,
            lan_ip: detect_lan_ip(),
            running: Arc::new(AtomicBool::new(false)),
            request_count: Arc::new(AtomicU64::new(0)),
            logs,
        }
    }

    pub fn log(&self, msg: impl Into<String>) {
        if let Ok(mut guard) = self.logs.lock() {
            guard.push(msg.into());
            if guard.len() > 400 {
                let drain = guard.len() - 400;
                guard.drain(0..drain);
            }
        }
    }

    pub fn load_catalog(&self) -> Vec<StoreAppItem> {
        let index_path = self.apps_dir.join("index.json");
        let Ok(raw) = fs::read_to_string(index_path) else {
            return Vec::new();
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return Vec::new();
        };
        let Some(arr) = val.get("apps").and_then(|v| v.as_array()) else {
            return Vec::new();
        };
        arr.iter()
            .filter_map(|item| {
                let id = item.get("id")?.as_str()?.to_string();
                let title = item.get("title").and_then(|v| v.as_str()).unwrap_or(&id).to_string();
                let category = item.get("category").and_then(|v| v.as_str()).unwrap_or("app").to_string();
                let description = item.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
                Some(StoreAppItem {
                    id,
                    title,
                    category,
                    description,
                })
            })
            .collect()
    }
}

pub fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".into()
}

pub fn spawn_store_server(state: StoreServerState) {
    std::thread::spawn(move || {
        let bind_addr = format!("0.0.0.0:{}", state.port);
        match TcpListener::bind(&bind_addr) {
            Ok(listener) => {
                state.running.store(true, Ordering::Relaxed);
                state.log(format!(
                    "[Store] App Store HTTP server listening on http://{}:{} ({})",
                    state.lan_ip,
                    state.port,
                    state.apps_dir.display()
                ));
                for stream in listener.incoming().flatten() {
                    let st = state.clone();
                    std::thread::spawn(move || handle_client(stream, &st));
                }
            }
            Err(e) => {
                state.running.store(false, Ordering::Relaxed);
                state.log(format!("[Store] Failed to bind {bind_addr}: {e}"));
            }
        }
    });
}

fn handle_client(mut stream: TcpStream, state: &StoreServerState) {
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).is_err() {
        return;
    }
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0];
    let raw_path = parts[1].split('?').next().unwrap_or("/");
    let rel = raw_path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.json" } else { rel };

    // Prevent directory traversal
    if rel.contains("..") || rel.contains('\\') {
        let _ = write_http(&mut stream, "400 Bad Request", "text/plain", b"Bad Request");
        return;
    }

    state.request_count.fetch_add(1, Ordering::Relaxed);
    let target = state.apps_dir.join(rel);
    if method != "GET" && method != "HEAD" {
        let _ = write_http(&mut stream, "405 Method Not Allowed", "text/plain", b"Method Not Allowed");
        return;
    }

    match fs::read(&target) {
        Ok(bytes) => {
            let ct = content_type_for(&target);
            state.log(format!("[Store] 200 GET /{rel} ({} B)", bytes.len()));
            let body = if method == "HEAD" { &[][..] } else { &bytes[..] };
            let _ = write_http(&mut stream, "200 OK", ct, body);
        }
        Err(_) => {
            state.log(format!("[Store] 404 GET /{rel}"));
            let _ = write_http(&mut stream, "404 Not Found", "text/plain", b"Not Found");
        }
    }
}

fn content_type_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("json") => "application/json",
        Some("eapp") => "text/plain; charset=utf-8",
        Some("tsx") | Some("ts") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn write_http(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) -> std::io::Result<()> {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        body.len()
    );
    stream.write_all(hdr.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}
