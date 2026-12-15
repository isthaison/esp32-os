use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use serde::Serialize;
use serialport::{SerialPort, SerialPortType};

#[derive(Clone, Debug, Serialize)]
pub struct PortEntry {
    pub port: String,
    pub desc: String,
    pub kind: String,
}

pub fn list_ports() -> Vec<PortEntry> {
    let mut out = Vec::new();
    if let Ok(ports) = serialport::available_ports() {
        for p in ports {
            let (kind, desc) = match p.port_type {
                SerialPortType::UsbPort(u) => {
                    let kind = match u.vid {
                        0x303A => "USB",
                        0x10C4 | 0x1A86 | 0x0403 => "UART",
                        _ => "COM",
                    };
                    let desc = u
                        .product
                        .unwrap_or_else(|| format!("VID:{:04X} PID:{:04X}", u.vid, u.pid));
                    (kind.to_string(), desc)
                }
                _ => ("COM".to_string(), p.port_name.clone()),
            };
            out.push(PortEntry {
                port: p.port_name,
                desc,
                kind,
            });
        }
    }
    out.sort_by(|a, b| a.port.cmp(&b.port));
    out
}

pub struct DecodedFrame {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub fn decode_frame_rgba(line: &str, max_dim: usize) -> Result<DecodedFrame, String> {
    let mut parts = line.trim().splitn(4, ' ');
    let tag = parts.next().unwrap_or("");
    if tag != "FRAME565" && tag != "FRAME332" {
        return Err(format!("Unknown frame tag: {tag}"));
    }
    let w: usize = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or("Invalid frame width")?;
    let h: usize = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or("Invalid frame height")?;
    let pixels = w.checked_mul(h).ok_or("Frame dimensions overflow")?;
    if w == 0 || h == 0 || w > 2048 || h > 2048 || pixels > 4_194_304 {
        return Err(format!("Unsupported frame dimensions: {w}x{h}"));
    }
    let b64 = parts.next().ok_or("Missing base64 data")?.trim();

    let rle = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| format!("Base64 decode error: {e}"))?;

    // Preserve aspect ratio when scaling into max_dim x max_dim box.
    let (out_w, out_h) = if max_dim > 0 && w > 0 && h > 0 {
        if w >= h {
            (max_dim, ((h * max_dim) / w).max(1))
        } else {
            (((w * max_dim) / h).max(1), max_dim)
        }
    } else {
        (w, h)
    };
    let mut rgba = vec![0u8; out_w * out_h * 4];

    if tag == "FRAME565" {
        let mut raw = Vec::with_capacity(w * h);
        for tri in rle.chunks_exact(3) {
            let count = tri[0] as usize;
            let px = (tri[1] as u16) | ((tri[2] as u16) << 8);
            for _ in 0..count {
                if raw.len() < w * h {
                    raw.push(px);
                }
            }
        }
        raw.resize(w * h, 0);
        for oy in 0..out_h {
            let sy = oy * h / out_h;
            for ox in 0..out_w {
                let sx = ox * w / out_w;
                let px = raw[sy * w + sx];
                let r = (((px >> 11) & 0x1F) as u16 * 255 / 31) as u8;
                let g = (((px >> 5) & 0x3F) as u16 * 255 / 63) as u8;
                let b = ((px & 0x1F) as u16 * 255 / 31) as u8;
                let idx = (oy * out_w + ox) * 4;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = 255;
            }
        }
    } else {
        let mut raw = Vec::with_capacity(w * h);
        for pair in rle.chunks_exact(2) {
            let count = pair[0] as usize;
            let val = pair[1];
            for _ in 0..count {
                if raw.len() < w * h {
                    raw.push(val);
                }
            }
        }
        raw.resize(w * h, 0);
        for oy in 0..out_h {
            let sy = oy * h / out_h;
            for ox in 0..out_w {
                let sx = ox * w / out_w;
                let px = raw[sy * w + sx];
                let r = (((px >> 5) & 0x07) as u16 * 255 / 7) as u8;
                let g = (((px >> 2) & 0x07) as u16 * 255 / 7) as u8;
                let b = ((px & 0x03) as u16 * 255 / 3) as u8;
                let idx = (oy * out_w + ox) * 4;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = 255;
            }
        }
    }

    Ok(DecodedFrame {
        width: out_w,
        height: out_h,
        rgba,
    })
}

pub fn encode_rgba_png(frame: &DecodedFrame) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, frame.width as u32, frame.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG header err: {e}"))?;
        writer
            .write_image_data(&frame.rgba)
            .map_err(|e| format!("PNG write err: {e}"))?;
    }
    Ok(buf)
}

struct ActiveSerial {
    uart_mode: bool,
    port: Box<dyn SerialPort>,
}

struct MultiSerial {
    conns: BTreeMap<String, Arc<Mutex<ActiveSerial>>>,
    board_info: BTreeMap<String, (String, bool)>,
    active: Option<String>,
}

/// Thread-safe multi-board serial connection pool shared between GUI and MCP server.
#[derive(Clone)]
pub struct SerialBridge {
    inner: Arc<Mutex<MultiSerial>>,
}

impl SerialBridge {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(MultiSerial {
                conns: BTreeMap::new(),
                board_info: BTreeMap::new(),
                active: None,
            })),
        }
    }

    /// Return `(active_port_name, uart_mode)` for the currently focused board.
    pub fn connected_info(&self) -> Option<(String, bool)> {
        let g = self.inner.lock().unwrap();
        let key = g.active.as_ref()?;
        let (_, uart_mode) = g.board_info.get(key)?;
        Some((key.clone(), *uart_mode))
    }

    /// Return all connected boards as `(port, board_label, uart_mode, is_active)`.
    pub fn connected_boards(&self) -> Vec<(String, String, bool, bool)> {
        let g = self.inner.lock().unwrap();
        g.board_info
            .iter()
            .map(|(port, (label, uart_mode))| {
                (
                    port.clone(),
                    label.clone(),
                    *uart_mode,
                    g.active.as_deref() == Some(port.as_str()),
                )
            })
            .collect()
    }

    pub fn select_active(&self, port_name: &str) -> bool {
        let mut g = self.inner.lock().unwrap();
        if g.conns.contains_key(port_name) {
            g.active = Some(port_name.to_string());
            true
        } else {
            false
        }
    }

    pub fn disconnect_port(&self, port_name: &str) {
        let mut g = self.inner.lock().unwrap();
        g.conns.remove(port_name);
        g.board_info.remove(port_name);
        if g.active.as_deref() == Some(port_name) {
            g.active = g.conns.keys().next().cloned();
        }
    }

    pub fn disconnect_all(&self) {
        let mut g = self.inner.lock().unwrap();
        g.conns.clear();
        g.board_info.clear();
        g.active = None;
    }

    /// Connect to `port_name` (keeping any other connected boards open) and focus it.
    pub fn connect(&self, port_name: &str) -> Result<String, String> {
        {
            let mut g = self.inner.lock().unwrap();
            if g.conns.contains_key(port_name) {
                g.active = Some(port_name.to_string());
                return Ok(format!("Switched focus to {port_name}"));
            }
        }
        let mut sp = serialport::new(port_name, 115_200)
            .timeout(Duration::from_millis(40))
            .open()
            .map_err(|e| format!("Open {port_name} failed: {e}"))?;
        let _ = sp.write_data_terminal_ready(false);
        let _ = sp.write_request_to_send(false);
        let _ = sp.clear(serialport::ClearBuffer::Input);
        let _ = sp.write_all(b"PING\r\n");
        let _ = sp.flush();
        std::thread::sleep(Duration::from_millis(180));
        let mut probe = read_available(&mut *sp);
        let uart_mode = !probe.contains("\"os\":\"esp32-os\"");
        if uart_mode {
            let _ = sp.clear(serialport::ClearBuffer::Input);
            let _ = sp.write_all(b"remote PING\r");
            let _ = sp.flush();
            std::thread::sleep(Duration::from_millis(180));
            probe = read_available(&mut *sp);
        }
        let board_label = extract_board_name(&probe).unwrap_or_else(|| {
            if uart_mode {
                "UART Board".into()
            } else {
                "USB Board".into()
            }
        });
        let mode_str = if uart_mode { "UART" } else { "USB-JTAG" };

        let mut g = self.inner.lock().unwrap();
        if g.conns.contains_key(port_name) {
            g.active = Some(port_name.to_string());
            return Ok(format!("Switched focus to {port_name}"));
        }
        g.conns.insert(
            port_name.to_string(),
            Arc::new(Mutex::new(ActiveSerial {
                uart_mode,
                port: sp,
            })),
        );
        g.board_info
            .insert(port_name.to_string(), (board_label.clone(), uart_mode));
        g.active = Some(port_name.to_string());
        Ok(format!("Connected {port_name} ({board_label}, {mode_str})"))
    }

    pub fn send_remote(&self, cmd: &str, wait_ms: u64) -> Result<String, String> {
        let port_name = {
            let g = self
                .inner
                .lock()
                .map_err(|_| "Serial bridge lock poisoned")?;
            g.active.clone().ok_or("No active board connected")?
        };
        self.send_remote_to(&port_name, cmd, wait_ms)
    }

    pub fn send_remote_to(
        &self,
        port_name: &str,
        cmd: &str,
        wait_ms: u64,
    ) -> Result<String, String> {
        let conn = {
            let g = self
                .inner
                .lock()
                .map_err(|_| "Serial bridge lock poisoned")?;
            g.conns
                .get(port_name)
                .cloned()
                .ok_or_else(|| format!("Board {port_name} is not connected"))?
        };
        let mut active = conn.lock().map_err(|_| "Serial port lock poisoned")?;
        let wire = if active.uart_mode {
            format!("remote {cmd}\r")
        } else {
            format!("{cmd}\r\n")
        };
        let _ = active.port.clear(serialport::ClearBuffer::Input);
        active
            .port
            .write_all(wire.as_bytes())
            .map_err(|e| format!("Write failed: {e}"))?;
        let _ = active.port.flush();
        std::thread::sleep(Duration::from_millis(wait_ms.clamp(60, 15_000)));
        Ok(read_available(&mut *active.port).trim().to_string())
    }

    pub fn send_shell(&self, cmd: &str, wait_ms: u64) -> Result<String, String> {
        let port_name = {
            let g = self
                .inner
                .lock()
                .map_err(|_| "Serial bridge lock poisoned")?;
            g.active.clone().ok_or("No active board connected")?
        };
        self.send_shell_to(&port_name, cmd, wait_ms)
    }

    pub fn send_shell_to(
        &self,
        port_name: &str,
        cmd: &str,
        wait_ms: u64,
    ) -> Result<String, String> {
        let conn = {
            let g = self
                .inner
                .lock()
                .map_err(|_| "Serial bridge lock poisoned")?;
            g.conns
                .get(port_name)
                .cloned()
                .ok_or_else(|| format!("Board {port_name} is not connected"))?
        };
        let mut active = conn.lock().map_err(|_| "Serial port lock poisoned")?;
        let wire = format!("{cmd}\r");
        let _ = active.port.clear(serialport::ClearBuffer::Input);
        active
            .port
            .write_all(wire.as_bytes())
            .map_err(|e| format!("Write failed: {e}"))?;
        let _ = active.port.flush();
        std::thread::sleep(Duration::from_millis(wait_ms.clamp(80, 15_000)));
        Ok(read_available(&mut *active.port).trim().to_string())
    }

    pub fn capture_frame(&self) -> Result<DecodedFrame, String> {
        let port_name = {
            let g = self
                .inner
                .lock()
                .map_err(|_| "Serial bridge lock poisoned")?;
            g.active.clone().ok_or("Not connected")?
        };
        self.capture_frame_from(&port_name)
    }

    pub fn capture_frame_from(&self, port_name: &str) -> Result<DecodedFrame, String> {
        self.capture_frame_impl(port_name, false)
    }

    /// Fast 2x-downsampled RGB332 preview for interactive live screen mirroring (~20x faster).
    pub fn capture_frame_fast_from(&self, port_name: &str) -> Result<DecodedFrame, String> {
        self.capture_frame_impl(port_name, true)
    }

    fn capture_frame_impl(&self, port_name: &str, fast: bool) -> Result<DecodedFrame, String> {
        let line = {
            let conn = {
                let g = self
                    .inner
                    .lock()
                    .map_err(|_| "Serial bridge lock poisoned")?;
                g.conns
                    .get(port_name)
                    .cloned()
                    .ok_or_else(|| format!("Board {port_name} is not connected"))?
            };
            let mut active = conn.lock().map_err(|_| "Serial port lock poisoned")?;
            let wire = match (active.uart_mode, fast) {
                (true, true) => "remote FRAME_FAST\r",
                (true, false) => "remote FRAME\r",
                (false, true) => "FRAME_FAST\r\n",
                (false, false) => "FRAME\r\n",
            };
            let _ = active.port.clear(serialport::ClearBuffer::Input);
            active
                .port
                .write_all(wire.as_bytes())
                .map_err(|e| format!("Write FRAME failed: {e}"))?;
            let _ = active.port.flush();

            let mut buf = String::new();
            let mut tmp = [0u8; 8192];
            let mut deadline = Instant::now() + Duration::from_secs(5);
            let mut max_line_bytes = 65_536usize;
            let mut transfer_deadline_set = false;
            let mut found = None;
            while Instant::now() < deadline {
                match active.port.read(&mut tmp) {
                    Ok(n) if n > 0 => {
                        buf.push_str(&String::from_utf8_lossy(&tmp[..n]));
                        let start = buf.find("FRAME565 ").or_else(|| buf.find("FRAME332 "));
                        if let Some(idx) = start {
                            if !transfer_deadline_set {
                                let mut fields = buf[idx..].splitn(4, ' ');
                                let _tag = fields.next();
                                let dimensions = fields
                                    .next()
                                    .and_then(|w| w.parse::<usize>().ok())
                                    .zip(fields.next().and_then(|h| h.parse::<usize>().ok()));
                                if let Some((w, h)) = dimensions {
                                    let pixels =
                                        w.checked_mul(h).ok_or("Frame dimensions overflow")?;
                                    if w == 0
                                        || h == 0
                                        || w > 2048
                                        || h > 2048
                                        || pixels > 4_194_304
                                    {
                                        return Err(format!(
                                            "Unsupported frame dimensions: {w}x{h}"
                                        ));
                                    }
                                    max_line_bytes = pixels.saturating_mul(4).saturating_add(128);
                                    let transfer_secs = if active.uart_mode {
                                        ((pixels.saturating_mul(4).saturating_mul(10) + 115_199)
                                            / 115_200)
                                            .saturating_add(10)
                                    } else {
                                        60
                                    };
                                    deadline = Instant::now()
                                        + Duration::from_secs(transfer_secs.min(300) as u64);
                                    transfer_deadline_set = true;
                                }
                            }
                            if let Some(rel_nl) = buf[idx..].find('\n') {
                                found = Some(buf[idx..idx + rel_nl].trim().to_string());
                                break;
                            }
                        }
                        if buf.len() > max_line_bytes {
                            return Err(format!(
                                "Frame response exceeded the {} byte limit",
                                max_line_bytes
                            ));
                        }
                    }
                    _ => std::thread::sleep(Duration::from_millis(8)),
                }
            }
            found.ok_or_else(|| {
                format!(
                    "Timeout waiting for FRAME565/FRAME332 (got {} bytes)",
                    buf.len()
                )
            })?
        };
        decode_frame_rgba(&line, 0)
    }
}

fn extract_board_name(probe: &str) -> Option<String> {
    let key = "\"board\":\"";
    let pos = probe.find(key)?;
    let rest = &probe[pos + key.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn read_available(port: &mut dyn SerialPort) -> String {
    let mut out = String::new();
    let mut tmp = [0u8; 4096];
    for _ in 0..8 {
        match port.read(&mut tmp) {
            Ok(n) if n > 0 => out.push_str(&String::from_utf8_lossy(&tmp[..n])),
            _ => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{decode_frame_rgba, extract_board_name};

    #[test]
    fn frame_decode_preserves_native_panel_dimensions() {
        for (width, height) in [(320, 170), (800, 480), (1024, 600)] {
            let frame = decode_frame_rgba(&format!("FRAME565 {width} {height} AQD4"), 0).unwrap();
            assert_eq!((frame.width, frame.height), (width, height));
            assert_eq!(&frame.rgba[..4], &[255, 0, 0, 255]);
            assert_eq!(frame.rgba.len(), width * height * 4);
        }
    }

    #[test]
    fn frame_decode_rejects_unreasonable_dimensions() {
        assert!(decode_frame_rgba("FRAME565 65535 65535 AQD4", 0).is_err());
    }

    #[test]
    fn board_name_is_detected_from_shell_remote_ping_response() {
        let response = "remote PING\r\n{\"ok\":true,\"os\":\"esp32-os\",\"board\":\"T-Display-S3\",\"chip\":\"ESP32-S3\"}\r\nesp32-os>";
        assert_eq!(
            extract_board_name(response).as_deref(),
            Some("T-Display-S3")
        );
    }
}
