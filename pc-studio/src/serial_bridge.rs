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

pub fn decode_frame_rgba(line: &str, upscale: usize) -> Result<DecodedFrame, String> {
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
    let b64 = parts.next().ok_or("Missing base64 data")?.trim();

    let rle = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| format!("Base64 decode error: {e}"))?;

    let out_w = if upscale > 0 { upscale } else { w };
    let out_h = if upscale > 0 { upscale } else { h };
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
    port_name: String,
    uart_mode: bool,
    port: Box<dyn SerialPort>,
}

#[derive(Clone)]
pub struct SerialBridge {
    inner: Arc<Mutex<Option<ActiveSerial>>>,
}

impl SerialBridge {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
        }
    }

    pub fn connected_info(&self) -> Option<(String, bool)> {
        let guard = self.inner.lock().unwrap();
        guard.as_ref().map(|s| (s.port_name.clone(), s.uart_mode))
    }

    pub fn disconnect(&self) {
        let mut guard = self.inner.lock().unwrap();
        *guard = None;
    }

    pub fn connect(&self, port_name: &str) -> Result<String, String> {
        self.disconnect();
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
        let probe = read_available(&mut *sp);
        let uart_mode = !probe.contains("\"os\":\"esp32-os\"");
        let mode_str = if uart_mode { "UART" } else { "USB-JTAG" };
        let mut guard = self.inner.lock().unwrap();
        *guard = Some(ActiveSerial {
            port_name: port_name.to_string(),
            uart_mode,
            port: sp,
        });
        Ok(format!("Connected to {port_name} ({mode_str})"))
    }

    pub fn send_remote(&self, cmd: &str, wait_ms: u64) -> Result<String, String> {
        let mut guard = self.inner.lock().unwrap();
        let Some(active) = guard.as_mut() else {
            return Err("Not connected to any serial port".into());
        };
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
        let mut guard = self.inner.lock().unwrap();
        let Some(active) = guard.as_mut() else {
            return Err("Not connected to any serial port".into());
        };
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
        let line = {
            let mut guard = self.inner.lock().unwrap();
            let Some(active) = guard.as_mut() else {
                return Err("Not connected".into());
            };
            let wire = if active.uart_mode {
                "remote FRAME\r"
            } else {
                "FRAME\r\n"
            };
            let _ = active.port.clear(serialport::ClearBuffer::Input);
            active
                .port
                .write_all(wire.as_bytes())
                .map_err(|e| format!("Write FRAME failed: {e}"))?;
            let _ = active.port.flush();

            let mut buf = String::new();
            let mut tmp = [0u8; 8192];
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut found = None;
            while Instant::now() < deadline {
                match active.port.read(&mut tmp) {
                    Ok(n) if n > 0 => {
                        buf.push_str(&String::from_utf8_lossy(&tmp[..n]));
                        let start = buf.find("FRAME565 ").or_else(|| buf.find("FRAME332 "));
                        if let Some(idx) = start {
                            if let Some(rel_nl) = buf[idx..].find('\n') {
                                found = Some(buf[idx..idx + rel_nl].trim().to_string());
                                break;
                            }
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
        decode_frame_rgba(&line, 480)
    }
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
