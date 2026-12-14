"""
ESP32-OS MCP Server (Model Context Protocol — JSON-RPC 2.0)
-----------------------------------------------------------
Supports:
  1. Streamable HTTP transport:  python tools/esp32_os_mcp.py --http --port 8765
     (Also embedded directly inside ESP32-OS Studio!)
  2. Standard stdio transport:   python tools/esp32_os_mcp.py
     (Auto-proxies to running ESP32-OS Studio on 127.0.0.1:8765 to share COM ports,
      or runs standalone if Studio is not open.)

Tools exposed to coding agents:
  - list_ports
  - check_environment
  - build_firmware
  - flash_firmware
  - serial_command
  - device_state
  - ui_interact
  - capture_screen
"""

import argparse
import base64
import io
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any, Callable, Dict, List, Optional, Tuple

REPO_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
IS_WINDOWS = os.name == "nt"
LOCAL_APPDATA = os.environ.get("LOCALAPPDATA", os.path.expanduser("~"))
TARGET_DIR = (
    os.path.join(LOCAL_APPDATA, "esp32-os-target")
    if IS_WINDOWS
    else os.path.expanduser("~/.cache/esp32-os-target")
)
USER_PROFILE = os.environ.get("USERPROFILE", os.path.expanduser("~"))
CARGO_BIN_DIR = os.path.expanduser("~/.cargo/bin")

# Board profile -> (cargo alias, target triple, chip, extra flash args)
BOARD_PROFILES: Dict[str, Dict[str, Any]] = {
    "p4-function-ev": {
        "alias": "build-p4",
        "target": "riscv32imafc-unknown-none-elf",
        "chip": "esp32p4",
        "bootloader": "bootloader-p4-v01.bin",
        "partition_table": "partitions/p4-function-ev.csv",
        "min_chip_rev": "0.0",
    },
    "p4-7b": {"alias": "build-p4-7b", "target": "riscv32imafc-unknown-none-elf", "chip": "esp32p4"},
    "p4-nano": {"alias": "build-p4-nano", "target": "riscv32imafc-unknown-none-elf", "chip": "esp32p4"},
    "jc1060p470": {"alias": "build-jc1060p470", "target": "riscv32imafc-unknown-none-elf", "chip": "esp32p4"},
    "s3-lcd-ev-v1-5": {"alias": "build-s3-lcd-ev-v1-5", "target": "xtensa-esp32s3-none-elf", "chip": "esp32s3"},
    "waveshare-s3-lcd-4-3": {"alias": "build-s3-lcd-4-3", "target": "xtensa-esp32s3-none-elf", "chip": "esp32s3"},
    "s3-devkitc-1": {"alias": "build-s3", "target": "xtensa-esp32s3-none-elf", "chip": "esp32s3"},
    "t-display-s3-touch": {"alias": "build-t-display-s3-touch", "target": "xtensa-esp32s3-none-elf", "chip": "esp32s3"},
    "s3-8048s043": {"alias": "build-s3-8048s043", "target": "xtensa-esp32s3-none-elf", "chip": "esp32s3"},
    "s3-lcd-7": {"alias": "build-s3-lcd-7", "target": "xtensa-esp32s3-none-elf", "chip": "esp32s3"},
    "crowpanel-s3-7": {"alias": "build-crowpanel-s3-7", "target": "xtensa-esp32s3-none-elf", "chip": "esp32s3"},
    "s3-box-3": {"alias": "build-s3-box-3", "target": "xtensa-esp32s3-none-elf", "chip": "esp32s3"},
}

DEFAULT_MCP_HOST = "127.0.0.1"
DEFAULT_MCP_PORT = 8765
PROTOCOL_VERSION = "2024-11-05"


def detect_serial_ports() -> List[Dict[str, str]]:
    """Detect connected serial ports and classify USB-JTAG (303A) vs UART."""
    ports: List[Dict[str, str]] = []
    try:
        from serial.tools import list_ports

        for p in list_ports.comports():
            hwid = (p.hwid or "").upper()
            desc = p.description or p.device
            if not IS_WINDOWS and p.device.startswith("/dev/ttyS") and (desc == "n/a" or hwid == "N/A"):
                continue
            kind = (
                "USB"
                if "303A" in hwid
                else (
                    "UART"
                    if any(v in hwid for v in ("10C4", "1A86", "0403")) or "TTYUSB" in p.device.upper()
                    else ("USB" if "TTYACM" in p.device.upper() else "COM")
                )
            )
            ports.append({"port": p.device, "desc": desc, "kind": kind})
        return ports
    except Exception:
        pass

    try:
        cmd = [
            "powershell",
            "-NoProfile",
            "-Command",
            "Get-CimInstance Win32_PnPEntity -Filter \"PNPClass='Ports'\" | ForEach-Object { \"$($_.Name)|$($_.DeviceID)\" }",
        ]
        out = subprocess.check_output(cmd, text=True, stderr=subprocess.DEVNULL)
        for line in out.splitlines():
            m = re.search(r"\((COM\d+)\)", line)
            if m:
                dev = m.group(1)
                upper = line.upper()
                kind = (
                    "USB"
                    if "VID_303A" in upper
                    else ("UART" if any(v in upper for v in ("VID_10C4", "VID_1A86", "VID_0403")) else "COM")
                )
                ports.append({"port": dev, "desc": line.split("|")[0].strip(), "kind": kind})
    except Exception:
        pass
    return ports


def decode_frame_to_png(frame_line: str, upscale: int = 480) -> tuple[int, int, bytes]:
    """Decode a 'FRAME565 W H <b64>' or 'FRAME332 W H <b64>' line into (w, h, PNG bytes)."""
    from PIL import Image

    parts = frame_line.strip().split(" ", 3)
    if len(parts) != 4 or parts[0] not in ("FRAME565", "FRAME332"):
        raise ValueError("Invalid FRAME payload")
    kind = parts[0]
    w, h = int(parts[1]), int(parts[2])
    rle = base64.b64decode(parts[3])
    rgb = bytearray(w * h * 3)
    idx = 0
    limit = w * h * 3
    if kind == "FRAME565":
        for j in range(0, len(rle) - 2, 3):
            cnt = rle[j]
            val = rle[j + 1] | (rle[j + 2] << 8)
            r = ((val >> 11) & 0x1F) * 255 // 31
            g = ((val >> 5) & 0x3F) * 255 // 63
            b = (val & 0x1F) * 255 // 31
            for _ in range(cnt):
                if idx >= limit:
                    break
                rgb[idx] = r
                rgb[idx + 1] = g
                rgb[idx + 2] = b
                idx += 3
            if idx >= limit:
                break
    else:
        for j in range(0, len(rle) - 1, 2):
            cnt = rle[j]
            px = rle[j + 1]
            r = ((px >> 5) & 0x07) * 255 // 7
            g = ((px >> 2) & 0x07) * 255 // 7
            b = (px & 0x03) * 255 // 3
            for _ in range(cnt):
                if idx >= limit:
                    break
                rgb[idx] = r
                rgb[idx + 1] = g
                rgb[idx + 2] = b
                idx += 3
            if idx >= limit:
                break
    img = Image.frombytes("RGB", (w, h), bytes(rgb))
    if upscale and w < upscale and h < upscale:
        img = img.resize((upscale, upscale), Image.NEAREST)
    out = io.BytesIO()
    img.save(out, format="PNG")
    return img.width, img.height, out.getvalue()


TOOLS_SPEC: List[Dict[str, Any]] = [
    {
        "name": "list_ports",
        "description": "List connected ESP32-S3 serial ports, classifying native USB-JTAG (VID_303A) and UART bridge ports.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
    },
    {
        "name": "check_environment",
        "description": "Check ESP32-OS development toolchain status (rustup, esp toolchain, export-esp.ps1, espflash, pyserial, pillow, connected ports).",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
    },
    {
        "name": "build_firmware",
        "description": "Build the esp32-os Rust firmware for a target board profile and return compiler output, warnings, and binary size.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "board": {
                    "type": "string",
                    "description": "Board profile (default: p4-function-ev on Linux, s3-lcd-ev-v1-5 on Windows)",
                    "enum": list(BOARD_PROFILES.keys()),
                },
                "release": {"type": "boolean", "description": "Build in release mode (default: false)"},
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "flash_firmware",
        "description": "Build (optional) and flash esp32-os firmware onto the connected board. Uses espflash directly on Linux or tools/flash.ps1 on Windows.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "board": {
                    "type": "string",
                    "description": "Board profile (default: p4-function-ev on Linux, s3-lcd-ev-v1-5 on Windows)",
                    "enum": list(BOARD_PROFILES.keys()),
                },
                "mode": {
                    "type": "string",
                    "description": "Port selection mode: usb (fastest), uart, or auto (default: auto on Linux, usb on Windows)",
                    "enum": ["auto", "usb", "uart"],
                },
                "port": {"type": "string", "description": "Optional explicit serial port (e.g. /dev/ttyUSB0 or COM4)"},
                "baud": {"type": "integer", "description": "Flash baud rate (default: 921600)"},
                "release": {"type": "boolean", "description": "Use release build (default: false)"},
                "skip_build": {"type": "boolean", "description": "Flash existing binary without rebuilding (default: false)"},
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "flash_c6",
        "description": "Flash Espressif's ESP-Hosted-MCU firmware to the ESP32-C6 using the ESP-IDF esptool workflow and automatic serial-port selection.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "port": {"type": "string", "description": "Optional explicit C6 serial port"},
                "baud": {"type": "integer", "description": "Flash baud rate (default: 460800)"},
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "reset_board",
        "description": "Hard-reset the ESP32 board via DTR/RTS pulse and capture its boot log until the shell prompt is ready.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "port": {"type": "string", "description": "Optional serial port (e.g. /dev/ttyUSB0)"},
                "wait_ms": {"type": "integer", "description": "Max milliseconds to wait for boot log (default: 5500, max: 15000)"},
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "serial_command",
        "description": "Send a shell command to esp32-os (e.g. 'camera capture', 'c6 status', 'wifi scan', 'wifi connect SSID PASS', 'net status', 'mem', 'ui camera') and return the serial output.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "command": {"type": "string", "description": "Shell command to execute on the board"},
                "port": {"type": "string", "description": "Optional serial port (uses active Studio port or auto-detects UART/USB)"},
                "wait_ms": {"type": "integer", "description": "Milliseconds to wait for response (default: 600, max: 30000)"},
                "expect_prefix": {"type": "string", "description": "Optional substring/prefix to wait for early completion (e.g. 'esp32-os>' or 'net: DHCP IP')"},
            },
            "required": ["command"],
            "additionalProperties": False,
        },
    },
    {
        "name": "device_state",
        "description": "Query live device telemetry JSON (screen, uptime, Wi-Fi/BLE status, RAM/PSRAM, touch status) via remote STATE.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "port": {"type": "string", "description": "Optional COM port"},
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "ui_interact",
        "description": "Control the ESP32-OS GUI remotely: tap(x,y), swipe(x0,y0,x1,y1), screen(name), key(text), key_enter, key_bs, key_esc.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["tap", "swipe", "screen", "key", "key_enter", "key_bs", "key_esc"],
                    "description": "Remote UI action to perform",
                },
                "x": {"type": "integer", "description": "X coordinate (0..479) for tap or swipe start"},
                "y": {"type": "integer", "description": "Y coordinate (0..479) for tap or swipe start"},
                "x2": {"type": "integer", "description": "End X coordinate for swipe"},
                "y2": {"type": "integer", "description": "End Y coordinate for swipe"},
                "screen": {
                    "type": "string",
                    "description": "Target screen name for action='screen' (dashboard, apps, maps, wifi, bluetooth, theme, language, control, about, system)",
                },
                "text": {"type": "string", "description": "ASCII character or text for action='key'"},
                "port": {"type": "string", "description": "Optional COM port"},
            },
            "required": ["action"],
            "additionalProperties": False,
        },
    },
    {
        "name": "capture_screen",
        "description": "Capture a live screenshot of the ESP32-S3 LCD GUI via FRAME332, decode to PNG, optionally save to disk, and return an image block for visual inspection.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "port": {"type": "string", "description": "Optional COM port"},
                "save_path": {"type": "string", "description": "Optional file path to save the captured PNG"},
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "reload_app",
        "description": "Compile a React Native app (apps/<app>/App.tsx -> app.eapp), validate it, and hot-reload it onto the connected ESP32-OS board over USB serial without flashing firmware.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "app": {"type": "string", "description": "App directory/id under apps/ (e.g. 'piano', 'notes', 'pomodoro', 'calc')"},
                "build": {"type": "boolean", "description": "Compile & validate App.tsx before pushing (default: true)"},
                "launch": {"type": "boolean", "description": "Launch/reload the app immediately on screen after upload (default: true)"},
                "port": {"type": "string", "description": "Optional serial port"},
            },
            "required": ["app"],
            "additionalProperties": False,
        },
    },
]


class Esp32McpCore:
    """Core MCP JSON-RPC dispatcher that can share ESP32-OS Studio's serial bridge or run standalone."""

    def __init__(
        self,
        studio_bridge: Any = None,
        on_log: Optional[Callable[[str], None]] = None,
    ):
        self.studio = studio_bridge
        self.on_log = on_log
        self.request_count = 0
        self._standalone_lock = threading.Lock()
        self._serial_cache: Dict[str, Any] = {}

    def _close_cached_serial(self, port: Optional[str] = None):
        with self._standalone_lock:
            keys = [port] if port else list(self._serial_cache.keys())
            for k in keys:
                s = self._serial_cache.pop(k, None)
                if s is not None:
                    try:
                        s.close()
                    except Exception:
                        pass

    def _log(self, msg: str):
        if self.on_log:
            try:
                self.on_log(msg)
            except Exception:
                pass

    def handle_jsonrpc(self, req: Dict[str, Any]) -> Optional[Dict[str, Any]]:
        """Process a single JSON-RPC 2.0 request dict. Returns None for notifications."""
        self.request_count += 1
        req_id = req.get("id")
        method = req.get("method", "")
        params = req.get("params") or {}

        # Notifications have no id and expect no response.
        if req_id is None and method.startswith("notifications/"):
            return None

        try:
            if method == "initialize":
                client_ver = params.get("protocolVersion", PROTOCOL_VERSION)
                result = {
                    "protocolVersion": client_ver if isinstance(client_ver, str) else PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {"listChanged": False},
                    },
                    "serverInfo": {
                        "name": "esp32-os-mcp",
                        "version": "1.0.0",
                    },
                }
                self._log(f"[MCP] initialize ({client_ver})")
                return {"jsonrpc": "2.0", "id": req_id, "result": result}

            if method == "ping":
                return {"jsonrpc": "2.0", "id": req_id, "result": {}}

            if method == "tools/list":
                self._log("[MCP] tools/list")
                return {"jsonrpc": "2.0", "id": req_id, "result": {"tools": TOOLS_SPEC}}

            if method == "tools/call":
                name = params.get("name", "")
                args = params.get("arguments") or {}
                self._log(f"[MCP] tools/call {name}({json.dumps(args, ensure_ascii=False)[:120]})")
                content, is_error = self._call_tool(name, args)
                return {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {"content": content, "isError": is_error},
                }

            return {
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32601, "message": f"Method not found: {method}"},
            }
        except Exception as exc:
            self._log(f"[MCP] ERROR in {method}: {exc}")
            return {
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32603, "message": str(exc)},
            }

    # ── Serial Transport Helpers ─────────────────────────────────────────────

    def _pick_port(self, preferred: Optional[str] = None, prefer_kind: str = "UART") -> str:
        if preferred:
            return preferred
        if self.studio and getattr(self.studio, "connected_port", None):
            return self.studio.connected_port
        ports = detect_serial_ports()
        for p in ports:
            if p["kind"] == prefer_kind:
                return p["port"]
        for p in ports:
            if p["kind"] in ("USB", "UART"):
                return p["port"]
        if ports:
            return ports[0]["port"]
        raise RuntimeError("No ESP32-S3 COM port detected.")

    def _exec_serial_exchange(
        self,
        cmd: str,
        is_remote: bool = False,
        port: Optional[str] = None,
        wait_s: float = 0.45,
        expect_prefix: Optional[str] = None,
        timeout_s: float = 3.5,
    ) -> str:
        """Send a command using Studio's active serial handle if available, else open transiently."""
        # 1. Reuse ESP32-OS Studio's open connection if no conflicting port is requested.
        if self.studio and getattr(self.studio, "ser", None):
            studio_port = getattr(self.studio, "connected_port", None)
            if not port or port.upper() == (studio_port or "").upper():
                uart_mode = bool(getattr(self.studio, "uart_mode", True))
                wire = (
                    (f"remote {cmd}\r" if uart_mode else f"{cmd}\r\n")
                    if is_remote
                    else f"{cmd}\r"
                )
                with self.studio.serial_lock:
                    ser = self.studio.ser
                    if ser is not None:
                        return self._raw_serial_io(ser, wire, wait_s, expect_prefix, timeout_s)

        # 2. Standalone persistent handle (avoids Linux DTR/RTS reset on open/close).
        import serial

        target_port = self._pick_port(port, prefer_kind="UART" if not is_remote else "USB")
        with self._standalone_lock:
            s = self._serial_cache.get(target_port)
            if s is None or not getattr(s, "is_open", False):
                s = serial.Serial()
                s.port = target_port
                s.baudrate = 115200
                s.timeout = 0.05
                s.dtr = False
                s.rts = False
                s.open()
                if not IS_WINDOWS:
                    try:
                        import termios
                        attrs = termios.tcgetattr(s.fileno())
                        attrs[2] &= ~termios.HUPCL
                        termios.tcsetattr(s.fileno(), termios.TCSANOW, attrs)
                    except Exception:
                        pass
                # If opening the port triggered a boot, wait briefly for prompt if needed.
                time.sleep(0.15)
                self._serial_cache[target_port] = s

            s.reset_input_buffer()
            uart_mode = True
            if is_remote:
                s.write(b"PING\r\n")
                time.sleep(0.18)
                probe = s.read_all().decode("utf-8", errors="replace")
                uart_mode = '"os":"esp32-os"' not in probe
            wire = (
                (f"remote {cmd}\r" if uart_mode else f"{cmd}\r\n")
                if is_remote
                else f"{cmd}\r\n"
            )
            return self._raw_serial_io(s, wire, wait_s, expect_prefix, timeout_s)

    @staticmethod
    def _raw_serial_io(
        ser: Any,
        wire: str,
        wait_s: float,
        expect_prefix: Optional[str],
        timeout_s: float,
    ) -> str:
        ser.reset_input_buffer()
        ser.write(wire.encode("utf-8"))
        if expect_prefix:
            buf = ""
            deadline = time.time() + timeout_s
            while time.time() < deadline:
                chunk = ser.read(4096).decode("utf-8", errors="replace")
                if chunk:
                    buf += chunk
                    idx = buf.find(expect_prefix)
                    if idx != -1:
                        nl = buf.find("\n", idx)
                        if nl != -1:
                            return buf.strip() if expect_prefix == "esp32-os>" else buf[idx:nl].strip()
                else:
                    time.sleep(0.02)
            idx = buf.find(expect_prefix)
            if idx != -1:
                return buf.strip() if expect_prefix == "esp32-os>" else buf[idx:].splitlines()[0].strip()
            return buf.strip()

        time.sleep(max(0.05, min(wait_s, 30.0)))
        return ser.read_all().decode("utf-8", errors="replace").strip()

    @staticmethod
    def _build_linux_env() -> Dict[str, str]:
        env = os.environ.copy()
        cargo_bin = CARGO_BIN_DIR
        if cargo_bin not in env.get("PATH", ""):
            env["PATH"] = f"{cargo_bin}:{env.get('PATH', '')}"
        return env

    def _run_build(self, board: str, release: bool) -> Tuple[int, str]:
        prof = BOARD_PROFILES.get(board)
        if not prof:
            return 1, f"Unknown board profile: {board}"
        rel_flag = " --release" if release else ""
        if IS_WINDOWS:
            ps_cmd = (
                f"$env:PATH = \"$env:USERPROFILE\\.cargo\\bin;$env:PATH\"; "
                f"if (Test-Path \"$env:USERPROFILE\\export-esp.ps1\") {{ . \"$env:USERPROFILE\\export-esp.ps1\" | Out-Null }}; "
                f"cargo {prof['alias']}{rel_flag} --target-dir \"{TARGET_DIR}\""
            )
            res = subprocess.run(
                ["powershell", "-NoProfile", "-Command", ps_cmd],
                cwd=REPO_ROOT,
                capture_output=True,
                text=True,
                timeout=300,
            )
        else:
            if prof["chip"] == "esp32s3":
                cmd = (
                    f"[ -f \"$HOME/export-esp.sh\" ] && . \"$HOME/export-esp.sh\"; "
                    f"cargo +esp {prof['alias']}{rel_flag}"
                )
            else:
                cmd = f"cargo {prof['alias']}{rel_flag}"
            res = subprocess.run(
                ["bash", "-lc", cmd],
                cwd=REPO_ROOT,
                env=self._build_linux_env(),
                capture_output=True,
                text=True,
                timeout=300,
            )
        combined = (res.stdout + "\n" + res.stderr).strip()
        return res.returncode, combined

    # ── Tool Implementations ─────────────────────────────────────────────────

    def _call_tool(self, name: str, args: Dict[str, Any]) -> Tuple[List[Dict[str, Any]], bool]:
        if name == "list_ports":
            ports = detect_serial_ports()
            active = getattr(self.studio, "connected_port", None) if self.studio else None
            payload = {"ports": ports, "studio_connected_port": active}
            return [{"type": "text", "text": json.dumps(payload, indent=2)}], False

        if name == "check_environment":
            rustup_ok = shutil.which("rustup") is not None or os.path.exists(os.path.join(CARGO_BIN_DIR, "rustup"))
            espflash_bin = shutil.which("espflash") or (
                os.path.join(USER_PROFILE, ".cargo", "bin", "espflash.exe")
                if IS_WINDOWS
                else os.path.join(CARGO_BIN_DIR, "espflash")
            )
            espflash_ok = os.path.exists(espflash_bin) or shutil.which("espflash") is not None
            export_ok = os.path.exists(os.path.join(USER_PROFILE, "export-esp.ps1")) if IS_WINDOWS else True
            esp_tc = False
            if rustup_ok:
                try:
                    out = subprocess.check_output(
                        ["rustup", "toolchain", "list"],
                        env=self._build_linux_env() if not IS_WINDOWS else None,
                        text=True,
                        stderr=subprocess.DEVNULL,
                    )
                    esp_tc = ("esp" in out) or ("nightly" in out)
                except Exception:
                    pass
            try:
                import serial  # noqa: F401
                pyserial_ok = True
            except Exception:
                pyserial_ok = False
            try:
                from PIL import Image  # noqa: F401
                pillow_ok = True
            except Exception:
                pillow_ok = False
            info = {
                "os": "windows" if IS_WINDOWS else "linux",
                "repo_root": REPO_ROOT,
                "target_dir": TARGET_DIR,
                "rustup": rustup_ok,
                "esp_toolchain": esp_tc,
                "export_esp": export_ok,
                "espflash": espflash_ok,
                "pyserial": pyserial_ok,
                "pillow": pillow_ok,
                "ports": detect_serial_ports(),
            }
            return [{"type": "text", "text": json.dumps(info, indent=2)}], False

        if name == "build_firmware":
            default_board = "s3-lcd-ev-v1-5" if IS_WINDOWS else "p4-function-ev"
            board = args.get("board", default_board)
            release = bool(args.get("release", False))
            rc, combined = self._run_build(board, release)
            return [{"type": "text", "text": f"exit_code={rc}\n{combined}"}], (rc != 0)

        if name == "flash_firmware":
            default_board = "s3-lcd-ev-v1-5" if IS_WINDOWS else "p4-function-ev"
            board = args.get("board", default_board)
            mode = args.get("mode", "usb" if IS_WINDOWS else "auto")
            port = args.get("port")
            baud = int(args.get("baud", 921600))
            release = bool(args.get("release", False))
            skip_build = bool(args.get("skip_build", False))

            # Pause Studio's serial connection cleanly before flashing.
            was_connected = False
            if self.studio and getattr(self.studio, "ser", None):
                was_connected = True
                try:
                    self.studio.disconnect_serial()
                except Exception:
                    pass
                time.sleep(0.25)

            if IS_WINDOWS:
                ps_args = [
                    "powershell",
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                    os.path.join(REPO_ROOT, "tools", "flash.ps1"),
                    "-Mode",
                    mode,
                ]
                if port:
                    ps_args += ["-Port", str(port)]
                if release:
                    ps_args.append("-Release")
                if skip_build:
                    ps_args.append("-SkipBuild")
                res = subprocess.run(ps_args, cwd=REPO_ROOT, capture_output=True, text=True, timeout=240)
                rc = res.returncode
                combined = (res.stdout + "\n" + res.stderr).strip()
            else:
                prof = BOARD_PROFILES.get(board)
                if not prof:
                    return [{"type": "text", "text": f"Unknown board profile: {board}"}], True
                logs: List[str] = []
                if not skip_build:
                    b_rc, b_out = self._run_build(board, release)
                    logs.append(b_out)
                    if b_rc != 0:
                        return [{"type": "text", "text": f"exit_code={b_rc}\n{b_out}"}], True
                target_port = self._pick_port(port, prefer_kind="UART" if mode == "uart" else ("USB" if mode == "usb" else "UART"))
                self._close_cached_serial(target_port)
                profile_dir = "release" if release else "debug"
                elf_path = os.path.join(TARGET_DIR, prof["target"], profile_dir, "esp32-os")
                espflash_cmd = [
                    "espflash",
                    "flash",
                    "--chip",
                    prof["chip"],
                    "--port",
                    target_port,
                    "--baud",
                    str(baud),
                    "--non-interactive",
                ]
                if prof.get("min_chip_rev"):
                    espflash_cmd += ["--min-chip-rev", str(prof["min_chip_rev"])]
                if prof.get("bootloader"):
                    espflash_cmd += ["--bootloader", os.path.join(TARGET_DIR, prof["bootloader"])]
                if prof.get("partition_table"):
                    espflash_cmd += ["--partition-table", os.path.join(REPO_ROOT, prof["partition_table"])]
                espflash_cmd.append(elf_path)
                res = subprocess.run(
                    espflash_cmd,
                    cwd=REPO_ROOT,
                    env=self._build_linux_env(),
                    capture_output=True,
                    text=True,
                    timeout=180,
                )
                rc = res.returncode
                logs.append((res.stdout + "\n" + res.stderr).strip())
                combined = "\n".join(x for x in logs if x)

            if was_connected and self.studio and rc == 0:
                try:
                    self.studio.root.after(1200, self.studio._auto_connect_on_start)
                except Exception:
                    pass

            return [{"type": "text", "text": f"exit_code={rc}\n{combined}"}], (rc != 0)

        if name == "flash_c6":
            self._close_cached_serial(args.get("port"))
            was_connected = False
            if self.studio and getattr(self.studio, "ser", None):
                was_connected = True
                try:
                    self.studio.disconnect_serial()
                except Exception:
                    pass
                time.sleep(0.25)

            script = os.path.join(REPO_ROOT, "tools", "flash-c6.py")
            command = [
                sys.executable,
                script,
            ]
            if args.get("port"):
                command.append(str(args["port"]))
            if args.get("baud"):
                command.extend(["--baud", str(int(args["baud"]))])

            res = subprocess.run(
                command,
                cwd=REPO_ROOT,
                capture_output=True,
                text=True,
                timeout=240,
            )
            if was_connected and self.studio and res.returncode == 0:
                try:
                    self.studio.root.after(1200, self.studio._auto_connect_on_start)
                except Exception:
                    pass
            combined = (res.stdout + "\n" + res.stderr).strip()
            return [{"type": "text", "text": f"exit_code={res.returncode}\n{combined}"}], (res.returncode != 0)

        if name == "reset_board":
            import serial

            port = args.get("port")
            wait_ms = max(500, min(int(args.get("wait_ms", 5500)), 15000))
            target_port = self._pick_port(port, prefer_kind="UART")
            with self._standalone_lock:
                s = self._serial_cache.get(target_port)
                if s is None or not getattr(s, "is_open", False):
                    s = serial.Serial()
                    s.port = target_port
                    s.baudrate = 115200
                    s.timeout = 0.1
                    s.dtr = False
                    s.rts = False
                    s.open()
                    if not IS_WINDOWS:
                        try:
                            import termios
                            attrs = termios.tcgetattr(s.fileno())
                            attrs[2] &= ~termios.HUPCL
                            termios.tcsetattr(s.fileno(), termios.TCSANOW, attrs)
                        except Exception:
                            pass
                    self._serial_cache[target_port] = s
                s.reset_input_buffer()
                s.dtr = False
                s.rts = True
                time.sleep(0.15)
                s.rts = False
                deadline = time.time() + (wait_ms / 1000.0)
                buf = ""
                while time.time() < deadline:
                    n = s.in_waiting
                    if n:
                        buf += s.read(n).decode("utf-8", errors="replace")
                        if "esp32-os>" in buf and time.time() + 0.5 < deadline:
                            time.sleep(0.3)
                            buf += s.read(s.in_waiting or 0).decode("utf-8", errors="replace")
                            break
                    time.sleep(0.05)
                return [{"type": "text", "text": buf.strip() or "(no boot output)"}], False

        if name == "serial_command":
            cmd = str(args.get("command", "")).strip()
            if not cmd:
                return [{"type": "text", "text": "Error: 'command' is required."}], True
            wait_ms = max(50, min(int(args.get("wait_ms", 600)), 30000))
            expect_prefix = args.get("expect_prefix")
            port = args.get("port")
            out = self._exec_serial_exchange(
                cmd,
                is_remote=False,
                port=port,
                wait_s=wait_ms / 1000.0,
                expect_prefix=expect_prefix,
                timeout_s=wait_ms / 1000.0,
            )
            return [{"type": "text", "text": out or "(no output)"}], False

        if name == "device_state":
            port = args.get("port")
            out = self._exec_serial_exchange("STATE", is_remote=True, port=port, wait_s=0.3)
            return [{"type": "text", "text": out or "(no state returned)"}], False

        if name == "ui_interact":
            action = str(args.get("action", "")).lower()
            port = args.get("port")
            if action == "tap":
                wire = f"TAP {int(args.get('x', 240))} {int(args.get('y', 240))}"
            elif action == "swipe":
                wire = (
                    f"SWIPE {int(args.get('x', 240))} {int(args.get('y', 400))} "
                    f"{int(args.get('x2', 240))} {int(args.get('y2', 120))}"
                )
            elif action == "screen":
                wire = f"SCREEN {args.get('screen', 'dashboard')}"
            elif action == "key":
                wire = f"KEY {args.get('text', '')}"
            elif action == "key_enter":
                wire = "KEY_ENTER"
            elif action == "key_bs":
                wire = "KEY_BS"
            elif action == "key_esc":
                wire = "KEY_ESC"
            else:
                return [{"type": "text", "text": f"Unknown ui_interact action: {action}"}], True

            out = self._exec_serial_exchange(wire, is_remote=True, port=port, wait_s=0.25)
            if self.studio and getattr(self.studio, "ser", None):
                try:
                    self.studio.root.after(100, self.studio.refresh_frame_async)
                except Exception:
                    pass
            return [{"type": "text", "text": out or f"OK ({wire})"}], False

        if name == "capture_screen":
            port = args.get("port")
            save_path = args.get("save_path")
            frame_line = self._exec_serial_exchange(
                "FRAME",
                is_remote=True,
                port=port,
                expect_prefix="FRAME565 ",
                timeout_s=8.0,
            )
            if not (frame_line.startswith("FRAME565 ") or frame_line.startswith("FRAME332 ")):
                return [
                    {"type": "text", "text": f"Failed to capture FRAME from device. Got: {frame_line[:200]}"}
                ], True
            w, h, png_bytes = decode_frame_to_png(frame_line, upscale=480)
            if save_path:
                os.makedirs(os.path.dirname(os.path.abspath(save_path)), exist_ok=True)
                with open(save_path, "wb") as f:
                    f.write(png_bytes)
            b64_png = base64.b64encode(png_bytes).decode("ascii")
            summary = f"Captured {w}x{h} PNG ({len(png_bytes)} bytes)" + (
                f" -> saved to {save_path}" if save_path else ""
            )
            return [
                {"type": "text", "text": summary},
                {"type": "image", "data": b64_png, "mimeType": "image/png"},
            ], False

        if name == "reload_app":
            app_id = str(args.get("app", "")).strip()
            do_build = bool(args.get("build", True))
            do_launch = bool(args.get("launch", True))
            port = args.get("port")
            ok, result = self.reload_app(app_id, build=do_build, launch=do_launch, port=port)
            return [{"type": "text", "text": json.dumps(result, indent=2)}], (not ok)

        return [{"type": "text", "text": f"Unknown tool: {name}"}], True

    @staticmethod
    def list_rn_apps() -> List[str]:
        apps_root = os.path.join(REPO_ROOT, "apps")
        if not os.path.isdir(apps_root):
            return []
        return sorted(
            name
            for name in os.listdir(apps_root)
            if os.path.isfile(os.path.join(apps_root, name, "App.tsx"))
        )

    def reload_app(
        self,
        app_id: str,
        build: bool = True,
        launch: bool = True,
        port: Optional[str] = None,
        on_progress: Optional[Callable[[str], None]] = None,
    ) -> Tuple[bool, Dict[str, Any]]:
        """Compile, validate, and hot-reload a React Native .eapp onto the connected ESP32-OS board."""
        t0 = time.time()
        app_dir = os.path.join(REPO_ROOT, "apps", app_id)
        if not app_id or not os.path.isdir(app_dir):
            return False, {"ok": False, "error": f"App '{app_id}' not found under apps/"}

        def emit(msg: str) -> None:
            self._log(msg)
            if on_progress:
                try:
                    on_progress(msg)
                except Exception:
                    pass

        sdk_py = os.path.join(REPO_ROOT, "tools", "esp32_app_sdk.py")
        if build:
            emit(f"[HotReload] Building {app_id}/App.tsx...")
            for sub in ("build", "validate"):
                res = subprocess.run(
                    [sys.executable, sdk_py, sub, app_id],
                    cwd=REPO_ROOT,
                    capture_output=True,
                    text=True,
                    timeout=30,
                )
                if res.returncode != 0:
                    err = (res.stdout + "\n" + res.stderr).strip()
                    return False, {"ok": False, "app": app_id, "stage": sub, "error": err}

        eapp_path = os.path.join(app_dir, "app.eapp")
        if not os.path.isfile(eapp_path):
            return False, {"ok": False, "app": app_id, "error": f"Missing {eapp_path}"}

        with open(eapp_path, "rb") as f:
            payload = f.read()

        manifest_path = os.path.join(app_dir, "manifest.json")
        pkg_id = app_id
        title = app_id.capitalize()
        color = "0x05BF"
        if os.path.isfile(manifest_path):
            try:
                with open(manifest_path, "r", encoding="utf-8") as mf:
                    meta = json.load(mf)
                pkg_id = str(meta.get("id", pkg_id))[:24]
                title = str(meta.get("title", title))[:24]
                color = str(meta.get("color", color))
            except Exception:
                pass

        emit(f"[HotReload] Pushing '{pkg_id}' ({len(payload)} B) over USB serial...")
        begin_cmd = f"pkg push-begin {pkg_id} {color} {title}"
        resp = self._exec_serial_exchange(
            begin_cmd, is_remote=False, port=port, expect_prefix="pkg: push-begin", timeout_s=3.0
        )
        if "OK" not in resp:
            return False, {
                "ok": False,
                "app": pkg_id,
                "stage": "push-begin",
                "error": resp or "No response from device (check firmware supports pkg push-begin)",
            }

        chunk_bytes = 90  # 180 hex chars -> fits comfortably inside 256-byte shell line buffer
        chunks = 0
        for off in range(0, len(payload), chunk_bytes):
            chunk_hex = payload[off : off + chunk_bytes].hex()
            cresp = self._exec_serial_exchange(
                f"pkg push-chunk {chunk_hex}",
                is_remote=False,
                port=port,
                expect_prefix="pkg: chunk OK",
                timeout_s=3.0,
            )
            if "chunk OK" not in cresp:
                return False, {
                    "ok": False,
                    "app": pkg_id,
                    "stage": f"push-chunk[{chunks}]",
                    "error": cresp or "Chunk upload failed",
                }
            chunks += 1

        commit_cmd = "pkg push-commit" if launch else "pkg push-commit no-run"
        final_resp = self._exec_serial_exchange(
            commit_cmd, is_remote=False, port=port, expect_prefix="pkg: reloaded", timeout_s=4.0
        )
        if "pkg: reloaded" not in final_resp:
            return False, {
                "ok": False,
                "app": pkg_id,
                "stage": "push-commit",
                "error": final_resp or "Commit failed",
            }

        if self.studio and getattr(self.studio, "ser", None):
            try:
                self.studio.root.after(150, self.studio.refresh_frame_async)
            except Exception:
                pass

        elapsed_ms = int((time.time() - t0) * 1000)
        emit(f"[HotReload] Reloaded '{pkg_id}' ({len(payload)} B, {chunks} chunks) in {elapsed_ms} ms")
        return True, {
            "ok": True,
            "app": pkg_id,
            "title": title,
            "bytes": len(payload),
            "chunks": chunks,
            "launched": launch,
            "elapsed_ms": elapsed_ms,
            "device_response": final_resp.strip(),
        }


class Esp32McpHttpServer:
    """Background HTTP JSON-RPC MCP server embeddable in ESP32-OS Studio."""

    def __init__(
        self,
        core: Esp32McpCore,
        host: str = DEFAULT_MCP_HOST,
        port: int = DEFAULT_MCP_PORT,
    ):
        self.core = core
        self.host = host
        self.port = port
        self._httpd: Optional[ThreadingHTTPServer] = None
        self._thread: Optional[threading.Thread] = None

    @property
    def url(self) -> str:
        return f"http://{self.host}:{self.port}/mcp"

    @property
    def running(self) -> bool:
        return self._httpd is not None

    def start(self):
        if self._httpd is not None:
            return
        core = self.core

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, format: str, *args: Any):
                # Silence default stderr spam in GUI mode.
                return

            def _send_json(self, code: int, obj: Any):
                body = json.dumps(obj).encode("utf-8")
                self.send_response(code)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Access-Control-Allow-Origin", "*")
                self.end_headers()
                self.wfile.write(body)

            def do_OPTIONS(self):
                self.send_response(204)
                self.send_header("Access-Control-Allow-Origin", "*")
                self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
                self.send_header("Access-Control-Allow-Headers", "Content-Type, Accept, Mcp-Session-Id")
                self.end_headers()

            def do_GET(self):
                if self.path in ("/", "/health"):
                    self._send_json(
                        200,
                        {
                            "status": "ok",
                            "server": "esp32-os-mcp",
                            "endpoint": "/mcp",
                            "tools": [t["name"] for t in TOOLS_SPEC],
                            "requests": core.request_count,
                        },
                    )
                else:
                    self._send_json(404, {"error": "Use POST /mcp or GET /health"})

            def do_POST(self):
                if self.path not in ("/mcp", "/"):
                    self._send_json(404, {"error": "Not found; POST JSON-RPC 2.0 to /mcp"})
                    return
                length = int(self.headers.get("Content-Length", "0"))
                raw = self.rfile.read(length)
                try:
                    req = json.loads(raw.decode("utf-8"))
                except Exception as exc:
                    self._send_json(
                        400,
                        {"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": f"Parse error: {exc}"}},
                    )
                    return

                if isinstance(req, list):
                    responses = [r for r in (core.handle_jsonrpc(item) for item in req) if r is not None]
                    self._send_json(200, responses)
                else:
                    resp = core.handle_jsonrpc(req)
                    if resp is None:
                        self.send_response(202)
                        self.end_headers()
                    else:
                        self._send_json(200, resp)

        ThreadingHTTPServer.allow_reuse_address = True
        self._httpd = ThreadingHTTPServer((self.host, self.port), Handler)
        self._thread = threading.Thread(target=self._httpd.serve_forever, daemon=True)
        self._thread.start()
        core._log(f"[MCP] HTTP server listening on {self.url}")

    def stop(self):
        if self._httpd is not None:
            try:
                self._httpd.shutdown()
                self._httpd.server_close()
            except Exception:
                pass
            self._httpd = None
            self._thread = None
            self.core._log("[MCP] HTTP server stopped.")


def _try_proxy_to_studio(line: str, url: str) -> Optional[str]:
    """Forward a stdio JSON-RPC line to a running ESP32-OS Studio HTTP MCP server if available."""
    try:
        req = urllib.request.Request(
            url,
            data=line.encode("utf-8"),
            headers={"Content-Type": "application/json", "Accept": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(req, timeout=245) as resp:
            if resp.status == 202:
                return ""
            return resp.read().decode("utf-8")
    except Exception:
        return None


def run_stdio_server(proxy_url: Optional[str] = None):
    """Run MCP server over stdin/stdout (standard for Antigravity, Cursor, Claude Code)."""
    core = Esp32McpCore()
    for raw_line in sys.stdin:
        line = raw_line.strip()
        if not line:
            continue
        if proxy_url:
            proxied = _try_proxy_to_studio(line, proxy_url)
            if proxied is not None:
                if proxied:
                    sys.stdout.write(proxied + "\n")
                    sys.stdout.flush()
                continue
        try:
            req = json.loads(line)
        except Exception as exc:
            err = {"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": f"Parse error: {exc}"}}
            sys.stdout.write(json.dumps(err) + "\n")
            sys.stdout.flush()
            continue
        resp = core.handle_jsonrpc(req)
        if resp is not None:
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()


def build_mcp_config_stdio() -> Dict[str, Any]:
    script_path = os.path.abspath(__file__)
    py_cmd = "python" if IS_WINDOWS else "python3"
    return {
        "mcpServers": {
            "esp32-os": {
                "command": py_cmd,
                "args": [script_path],
            }
        }
    }


def build_mcp_config_http(host: str = DEFAULT_MCP_HOST, port: int = DEFAULT_MCP_PORT) -> Dict[str, Any]:
    return {
        "mcpServers": {
            "esp32-os": {
                "url": f"http://{host}:{port}/mcp",
            }
        }
    }


def main():
    parser = argparse.ArgumentParser(description="ESP32-OS MCP Server for coding agents")
    parser.add_argument("--http", action="store_true", help="Run HTTP JSON-RPC server instead of stdio")
    parser.add_argument("--host", default=DEFAULT_MCP_HOST, help="HTTP bind host (default: 127.0.0.1)")
    parser.add_argument("--port", type=int, default=DEFAULT_MCP_PORT, help="HTTP port (default: 8765)")
    parser.add_argument("--no-proxy", action="store_true", help="Disable auto-proxy to running ESP32-OS Studio")
    args = parser.parse_args()

    if args.http:
        core = Esp32McpCore(on_log=lambda m: print(m, flush=True))
        srv = Esp32McpHttpServer(core, host=args.host, port=args.port)
        srv.start()
        try:
            while True:
                time.sleep(1.0)
        except KeyboardInterrupt:
            srv.stop()
    else:
        proxy = None if args.no_proxy else f"http://{args.host}:{args.port}/mcp"
        run_stdio_server(proxy_url=proxy)


if __name__ == "__main__":
    main()
