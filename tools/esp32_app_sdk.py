#!/usr/bin/env python3
"""ESP32-OS Community App SDK CLI (`EspPkg v1` / `EspApp v1`).

Commands:
  new <id> <title>           Scaffold a new community app under apps/<id>/
  validate [app_id|all]      Validate manifest.json & app.eapp against EspPkg v1 rules
  list                       List apps registered in apps/index.json
  serve [--port 8088]        Serve apps/ over HTTP so boards can run `pkg fetch`
  push <id> [--port /dev/ttyUSB0]  Install apps/<id>/ onto a connected board via serial
"""

from __future__ import annotations

import argparse
import functools
import http.server
import json
import os
import re
import socket
import sys
import time
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
APPS_DIR = REPO_ROOT / "apps"
INDEX_PATH = APPS_DIR / "index.json"

MAX_ID_LEN = 24
MAX_TITLE_LEN = 24
MAX_CODE_SIZE = 2048
VALID_OPCODES = {"H", "C", "CARD", "STAT", "CHIP", "BROW", "V", "VIEW", "P", "BAR", "T", "TOG", "B", "ON"}
VALID_STATIC_ACTIONS = {"inc0", "dec0", "reset0", "inc1", "dec1", "toggle0", "toggle1", "home"}
VALID_ACTION_PREFIXES = ("toast:", "beep:", "cam:", "display:", "locale:", "power:")
ID_RE = re.compile(r"^[A-Za-z0-9_-]{1,24}$")


def validate_app_dir(app_dir: Path) -> list[str]:
    errors: list[str] = []
    manifest_path = app_dir / "manifest.json"
    code_path = app_dir / "app.eapp"

    if not manifest_path.is_file():
        return [f"{app_dir.name}: missing manifest.json"]
    if not code_path.is_file():
        return [f"{app_dir.name}: missing app.eapp"]

    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except Exception as exc:
        return [f"{app_dir.name}: invalid manifest.json ({exc})"]

    app_id = str(manifest.get("id", ""))
    title = str(manifest.get("title", ""))
    if not ID_RE.match(app_id):
        errors.append(f"{app_dir.name}: invalid id '{app_id}' (must match [A-Za-z0-9_-]{{1,24}})")
    if not title or len(title.encode("utf-8")) > MAX_TITLE_LEN:
        errors.append(f"{app_dir.name}: title must be 1..{MAX_TITLE_LEN} UTF-8 bytes")

    code_bytes = code_path.read_bytes()
    if not (1 <= len(code_bytes) <= MAX_CODE_SIZE):
        errors.append(f"{app_dir.name}: app.eapp size {len(code_bytes)} B outside 1..{MAX_CODE_SIZE} B")

    try:
        text = code_bytes.decode("utf-8")
    except UnicodeDecodeError as exc:
        errors.append(f"{app_dir.name}: app.eapp is not valid UTF-8 ({exc})")
        return errors

    for lineno, raw_line in enumerate(text.splitlines(), start=1):
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split("|")
        op = parts[0]
        if op not in VALID_OPCODES:
            errors.append(f"{app_dir.name}:app.eapp:{lineno}: unknown opcode '{op}'")
            continue
        if op == "B":
            if len(parts) < 3:
                errors.append(f"{app_dir.name}:app.eapp:{lineno}: button requires B|label|action")
            else:
                act = parts[2]
                if (
                    act not in VALID_STATIC_ACTIONS
                    and not act.startswith(VALID_ACTION_PREFIXES)
                ):
                    errors.append(f"{app_dir.name}:app.eapp:{lineno}: unknown action '{act}'")
    return errors


def cmd_new(args: argparse.Namespace) -> int:
    app_id = args.id
    title = args.title
    if not ID_RE.match(app_id):
        print(f"Error: invalid id '{app_id}' (use alphanumeric, '-', '_'; max 24 chars)", file=sys.stderr)
        return 1
    app_dir = APPS_DIR / app_id
    if app_dir.exists():
        print(f"Error: {app_dir} already exists", file=sys.stderr)
        return 1
    app_dir.mkdir(parents=True, exist_ok=True)
    manifest = {
        "id": app_id,
        "title": title[:MAX_TITLE_LEN],
        "version": "1.0.0",
        "author": args.author,
        "category": args.category,
        "color": args.color,
        "description": args.description or f"{title} app for esp32-os",
    }
    (app_dir / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    (app_dir / "app.eapp").write_text(
        f"# {title} (EspApp v1)\n"
        f"H|{title}|Community EspApp package\n"
        f"C|Status|Count: {{var0}} | Board: {{board}}\n"
        f"B|+1|inc0\n"
        f"B|RESET|reset0\n"
        f"B|HOME|home\n",
        encoding="utf-8",
    )
    print(f"Created community app template in {app_dir}")
    print(f"Next: python3 tools/esp32_app_sdk.py validate {app_id}")
    return 0


def cmd_validate(args: argparse.Namespace) -> int:
    targets: list[Path] = []
    if args.target == "all":
        for p in sorted(APPS_DIR.iterdir()):
            if p.is_dir():
                targets.append(p)
    else:
        targets.append(APPS_DIR / args.target)

    total_errors = 0
    for d in targets:
        errs = validate_app_dir(d)
        if errs:
            total_errors += len(errs)
            for e in errs:
                print(f"FAIL: {e}", file=sys.stderr)
        else:
            size = (d / "app.eapp").stat().st_size
            print(f"OK:   {d.name} ({size} B)")
    return 1 if total_errors else 0


def cmd_list(_args: argparse.Namespace) -> int:
    if not INDEX_PATH.is_file():
        print("No apps/index.json found.", file=sys.stderr)
        return 1
    data = json.loads(INDEX_PATH.read_text(encoding="utf-8"))
    print(f"{'ID':<14} {'TITLE':<14} {'VER':<8} {'CATEGORY':<14} DESCRIPTION")
    for app in data.get("apps", []):
        print(
            f"{app['id']:<14} {app['title']:<14} {app['version']:<8} "
            f"{app.get('category', '-'):<14} {app.get('description', '')}"
        )
    return 0


def _local_ip() -> str:
    try:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.connect(("8.8.8.8", 80))
        ip = s.getsockname()[0]
        s.close()
        return ip
    except Exception:
        return "127.0.0.1"


def cmd_serve(args: argparse.Namespace) -> int:
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(APPS_DIR))
    server = http.server.ThreadingHTTPServer(("0.0.0.0", args.port), handler)
    ip = _local_ip()
    print(f"Serving ESP32-OS Community App Repo ({APPS_DIR}) at http://{ip}:{args.port}/")
    print("Install on your board over Wi-Fi:")
    print(f"  pkg fetch pomodoro Pomodoro {ip} {args.port} /pomodoro/app.eapp")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\nStopped.")
    return 0


def cmd_push(args: argparse.Namespace) -> int:
    app_dir = APPS_DIR / args.id
    errs = validate_app_dir(app_dir)
    if errs:
        for e in errs:
            print(f"FAIL: {e}", file=sys.stderr)
        return 1

    try:
        import serial  # type: ignore
    except ImportError:
        print("Error: pyserial is required for `push` (pip install pyserial)", file=sys.stderr)
        return 1

    manifest = json.loads((app_dir / "manifest.json").read_text(encoding="utf-8"))
    lines = [
        ln.strip()
        for ln in (app_dir / "app.eapp").read_text(encoding="utf-8").splitlines()
        if ln.strip() and not ln.strip().startswith("#")
    ]
    script_inline = ";".join(lines)
    title_token = str(manifest["title"]).replace(" ", "_")
    wire = f"pkg install {manifest['id']} {title_token} {script_inline}\r\n"

    s = serial.Serial()
    s.port = args.port
    s.baudrate = args.baud
    s.timeout = 0.1
    s.dtr = False
    s.rts = False
    s.open()
    try:
        s.reset_input_buffer()
        s.write(wire.encode("utf-8"))
        time.sleep(0.8)
        out = s.read_all().decode("utf-8", errors="replace").strip()
        print(out or "(no response)")
        if args.run:
            s.write(f"pkg run {manifest['id']}\r\n".encode("utf-8"))
            time.sleep(0.4)
            print(s.read_all().decode("utf-8", errors="replace").strip())
    finally:
        s.close()
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="ESP32-OS Community App SDK CLI")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_new = sub.add_parser("new", help="Scaffold a new community app")
    p_new.add_argument("id", help="App identifier (e.g. weather)")
    p_new.add_argument("title", help="Display title (max 24 B)")
    p_new.add_argument("--author", default="community")
    p_new.add_argument("--category", default="utility")
    p_new.add_argument("--color", default="0x05BF")
    p_new.add_argument("--description", default="")
    p_new.set_defaults(func=cmd_new)

    p_val = sub.add_parser("validate", help="Validate one app or all apps")
    p_val.add_argument("target", nargs="?", default="all")
    p_val.set_defaults(func=cmd_validate)

    p_list = sub.add_parser("list", help="List apps in apps/index.json")
    p_list.set_defaults(func=cmd_list)

    p_serve = sub.add_parser("serve", help="Serve apps/ over HTTP for Wi-Fi `pkg fetch`")
    p_serve.add_argument("--port", type=int, default=8088)
    p_serve.set_defaults(func=cmd_serve)

    p_push = sub.add_parser("push", help="Install a local app to a connected board via serial")
    p_push.add_argument("id", help="App id under apps/<id>")
    p_push.add_argument("--port", default="/dev/ttyUSB0")
    p_push.add_argument("--baud", type=int, default=115200)
    p_push.add_argument("--run", action="store_true", help="Launch app immediately after install")
    p_push.set_defaults(func=cmd_push)

    args = parser.parse_args()
    return int(args.func(args))


if __name__ == "__main__":
    raise SystemExit(main())
