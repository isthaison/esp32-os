#!/usr/bin/env python3
"""Automatically capture live UI showcase screenshots from connected ESP32-P4 / ESP32-S3 boards
via the ESP32-OS PC Studio MCP server (http://127.0.0.1:8765/mcp), save them to docs/screenshots/,
and rebuild the GitHub Pages showcase site (docs/index.html).

Usage:
  python3 tools/capture_showcase.py --p4 /dev/ttyUSB1 --s3 /dev/ttyACM3
  python3 tools/capture_showcase.py --p4 /dev/ttyUSB1
"""

from __future__ import annotations

import argparse
import base64
import json
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SHOTS_DIR = REPO_ROOT / "docs" / "screenshots"
DEFAULT_MCP_URL = "http://127.0.0.1:8765/mcp"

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


def mcp_call(url: str, name: str, arguments: dict) -> dict:
    payload = json.dumps({
        "jsonrpc": "2.0",
        "id": int(time.time() * 1000) % 1_000_000,
        "method": "tools/call",
        "params": {"name": name, "arguments": arguments},
    }).encode("utf-8")
    req = urllib.request.Request(
        url,
        data=payload,
        headers={"Content-Type": "application/json", "Accept": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode("utf-8"))


def capture_board(url: str, port: str, shots: list[tuple[str, str]]) -> None:
    SHOTS_DIR.mkdir(parents=True, exist_ok=True)
    for filename, cmd in shots:
        print(f"[{port}] {cmd} -> {filename}")
        mcp_call(url, "serial_command", {"port": port, "command": cmd})
        time.sleep(0.5)
        res = mcp_call(url, "capture_screen", {"port": port})
        content = res.get("result", {}).get("content", [])
        saved = False
        for item in content:
            if item.get("type") == "image" and item.get("data"):
                out_path = SHOTS_DIR / filename
                out_path.write_bytes(base64.b64decode(item["data"]))
                print(f"  saved {out_path.relative_to(REPO_ROOT)} ({out_path.stat().st_size} B)")
                saved = True
                break
        if not saved:
            print(f"  WARN: no image data returned for {filename}", file=sys.stderr)
    # Return board cleanly to Home Screen
    mcp_call(url, "serial_command", {"port": port, "command": "svc call sys app:launcher"})


def main() -> int:
    parser = argparse.ArgumentParser(description="Capture ESP32-OS UI showcase screenshots")
    parser.add_argument("--mcp-url", default=DEFAULT_MCP_URL, help="PC Studio MCP endpoint URL")
    parser.add_argument("--p4", default="", help="ESP32-P4 serial port (e.g. /dev/ttyUSB1)")
    parser.add_argument("--s3", default="", help="ESP32-S3 serial port (e.g. /dev/ttyACM3)")
    parser.add_argument("--no-build-pages", action="store_true", help="Skip rebuilding docs/index.html")
    args = parser.parse_args()

    if not args.p4 and not args.s3:
        ports_res = mcp_call(args.mcp_url, "list_ports", {})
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

    if args.p4:
        capture_board(args.mcp_url, args.p4, P4_SHOTS)
    if args.s3:
        capture_board(args.mcp_url, args.s3, S3_SHOTS)

    if not args.no_build_pages:
        subprocess.run([sys.executable, str(REPO_ROOT / "tools" / "build_pages.py")], check=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
