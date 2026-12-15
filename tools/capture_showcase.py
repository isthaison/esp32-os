#!/usr/bin/env python3
"""Automatically capture live UI showcase screenshots from connected ESP32-P4 / ESP32-S3 boards
via ESP32-OS PC Studio HTTP MCP (http://127.0.0.1:8765/mcp) with automatic standalone
`Esp32McpCore` fallback when PC Studio is not running, save them to `docs/screenshots/`,
and rebuild the GitHub Pages showcase site (`docs/index.html`).

Usage:
  python3 tools/capture_showcase.py
  python3 tools/capture_showcase.py --p4 /dev/ttyUSB1 --s3 /dev/ttyACM3
  python3 tools/capture_showcase.py --p4 /dev/ttyUSB1 --no-build-pages
"""

from __future__ import annotations

import argparse
import base64
import json
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SHOTS_DIR = REPO_ROOT / "docs" / "screenshots"
DEFAULT_MCP_URL = "http://127.0.0.1:8765/mcp"

# Allow importing sibling tools/esp32_os_mcp.py for standalone fallback
if str(REPO_ROOT / "tools") not in sys.path:
    sys.path.insert(0, str(REPO_ROOT / "tools"))

P4_SHOTS = [
    ("home-p4.png", "svc call sys app:launcher"),
    ("settings-p4.png", "svc call sys settings"),
    ("control-p4.png", "svc call sys app:control"),
    ("calc-p4.png", "svc call sys app:calc"),
]

S3_SHOTS = [
    ("home-s3.png", "svc call sys app:launcher"),
    ("store-s3.png", "svc call sys app:store"),
]


class McpClient:
    """Calls PC Studio HTTP MCP when running, or falls back transparently to `Esp32McpCore`."""

    def __init__(self, url: str) -> None:
        self.url = url
        self._core = None
        self._use_http = self._probe_http()
        mode = f"PC Studio HTTP MCP ({url})" if self._use_http else "standalone Esp32McpCore"
        print(f"MCP transport: {mode}")

    def _probe_http(self) -> bool:
        try:
            payload = json.dumps({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/list",
                "params": {},
            }).encode("utf-8")
            req = urllib.request.Request(
                self.url,
                data=payload,
                headers={"Content-Type": "application/json", "Accept": "application/json"},
                method="POST",
            )
            with urllib.request.urlopen(req, timeout=1.5) as resp:
                return resp.status == 200
        except Exception:
            return False

    def call(self, name: str, arguments: dict) -> dict:
        req_obj = {
            "jsonrpc": "2.0",
            "id": int(time.time() * 1000) % 1_000_000,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        }
        if self._use_http:
            req = urllib.request.Request(
                self.url,
                data=json.dumps(req_obj).encode("utf-8"),
                headers={"Content-Type": "application/json", "Accept": "application/json"},
                method="POST",
            )
            with urllib.request.urlopen(req, timeout=30) as resp:
                return json.loads(resp.read().decode("utf-8"))
        if self._core is None:
            import esp32_os_mcp

            self._core = esp32_os_mcp.Esp32McpCore()
        return self._core.handle_jsonrpc(req_obj) or {}

    def close(self) -> None:
        if self._core is not None:
            try:
                self._core._close_cached_serial()
            except Exception:
                pass


def wait_board_ready(client: McpClient, port: str, timeout_s: float = 8.0) -> None:
    """Wait until the board finishes booting into the GUI (handles CP2102N auto-reset on open)."""
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        res = client.call("serial_command", {"port": port, "command": "ui status", "wait_ms": 600})
        txt = "".join(c.get("text", "") for c in res.get("result", {}).get("content", []))
        if "apphost" in txt and "rendering on" in txt:
            return
        time.sleep(0.8)


def capture_board(client: McpClient, port: str, shots: list[tuple[str, str]]) -> int:
    SHOTS_DIR.mkdir(parents=True, exist_ok=True)
    wait_board_ready(client, port)
    ok_count = 0
    for filename, cmd in shots:
        print(f"[{port}] {cmd} -> {filename}")
        client.call("serial_command", {"port": port, "command": cmd, "wait_ms": 500})
        time.sleep(0.7)
        saved = False
        for attempt in range(2):
            res = client.call("capture_screen", {"port": port})
            content = res.get("result", {}).get("content", [])
            for item in content:
                if item.get("type") == "image" and item.get("data"):
                    out_path = SHOTS_DIR / filename
                    out_path.write_bytes(base64.b64decode(item["data"]))
                    print(f"  saved {out_path.relative_to(REPO_ROOT)} ({out_path.stat().st_size} B)")
                    saved = True
                    ok_count += 1
                    break
            if saved:
                break
            if attempt == 0:
                print(f"  retrying capture for {filename}...")
                time.sleep(0.8)
        if not saved:
            print(f"  WARN: no image data returned for {filename}", file=sys.stderr)
    # Return board cleanly to Home Screen
    client.call("serial_command", {"port": port, "command": "svc call sys app:launcher", "wait_ms": 400})
    return ok_count


def main() -> int:
    parser = argparse.ArgumentParser(description="Capture ESP32-OS UI showcase screenshots")
    parser.add_argument("--mcp-url", default=DEFAULT_MCP_URL, help="PC Studio MCP endpoint URL")
    parser.add_argument("--p4", default="", help="ESP32-P4 serial port (e.g. /dev/ttyUSB1)")
    parser.add_argument("--s3", default="", help="ESP32-S3 serial port (e.g. /dev/ttyACM3)")
    parser.add_argument("--no-build-pages", action="store_true", help="Skip rebuilding docs/index.html")
    args = parser.parse_args()

    client = McpClient(args.mcp_url)
    try:
        if not args.p4 and not args.s3:
            ports_res = client.call("list_ports", {})
            txt = "".join(c.get("text", "") for c in ports_res.get("result", {}).get("content", []))
            try:
                data = json.loads(txt)
                for p in data.get("ports", []):
                    if p.get("kind") == "UART" and not args.p4:
                        args.p4 = p["port"]
                    elif p.get("kind") == "USB" and not args.s3:
                        args.s3 = p["port"]
            except Exception:
                pass

        total = 0
        if args.p4:
            total += capture_board(client, args.p4, P4_SHOTS)
        if args.s3:
            total += capture_board(client, args.s3, S3_SHOTS)
        if total == 0:
            print("ERROR: no screenshots captured (check board connections)", file=sys.stderr)
            return 1
        print(f"Captured {total} live screenshots successfully.")
    finally:
        client.close()

    if not args.no_build_pages:
        subprocess.run([sys.executable, str(REPO_ROOT / "tools" / "build_pages.py")], check=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
