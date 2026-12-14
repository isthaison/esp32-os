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
MAX_CODE_SIZE = 3968
VALID_OPCODES = {
    "H", "C", "CARD", "STAT", "TEXT", "CHIP", "BROW", "BTN",
    "V", "VIEW", "G", "DOCK", "L", "P", "BAR", "T", "TOG", "B", "ON",
    "COL", "ROW", "END", "SPACER", "STATE", "MEMO", "EFFECT", "TIMER",
    "IF", "ELSE", "ENDIF",
    "SLD", "INP", "ICON", "SCR", "ENDSCR",
}
VALID_STATIC_ACTIONS = {"inc0", "dec0", "reset0", "inc1", "dec1", "toggle0", "toggle1", "home"}
VALID_ACTION_PREFIXES = ("toast:", "beep:", "ble:", "cam:", "display:", "fs:", "locale:", "net:", "notify:", "pkg:", "power:", "sys:", "nav:")
VALID_LIST_SOURCES = {"wifi_aps", "ble_devices", "pkg_remote", "pkg_installed", "fs_files", "sd_files", "tasks", "services"}
ID_RE = re.compile(r"^[A-Za-z0-9_-]{1,24}$")


def _is_valid_action(act: str, defined_events: set[str]) -> bool:
    if not act:
        return True
    return (
        act in VALID_STATIC_ACTIONS
        or act in defined_events
        or act.startswith(VALID_ACTION_PREFIXES)
    )


def validate_eapp_text(app_name: str, text: str) -> list[str]:
    errors: list[str] = []
    lines = [
        (lineno, raw_line.strip())
        for lineno, raw_line in enumerate(text.splitlines(), start=1)
        if raw_line.strip() and not raw_line.strip().startswith("#")
    ]
    defined_events: set[str] = set()
    defined_screens: set[str] = set()
    for lineno, line in lines:
        parts = line.split("|")
        if parts[0] == "ON" and len(parts) >= 3 and parts[1]:
            defined_events.add(parts[1])
        elif parts[0] == "SCR":
            if len(parts) < 2 or not parts[1]:
                errors.append(f"{app_name}:app.eapp:{lineno}: SCR requires SCR|name|title|[sub]")
            elif parts[1] in defined_screens:
                errors.append(f"{app_name}:app.eapp:{lineno}: duplicate screen name '{parts[1]}'")
            else:
                defined_screens.add(parts[1])

    in_screen = False
    nest_depth = 0
    if_depth = 0
    nav_refs: list[tuple[int, str]] = []

    def check_nav_target(lineno: int, act: str) -> None:
        if act.startswith("nav:"):
            target = act[4:]
            if target != "back":
                nav_refs.append((lineno, target))

    for lineno, line in lines:
        parts = line.split("|")
        op = parts[0]
        if op not in VALID_OPCODES:
            errors.append(f"{app_name}:app.eapp:{lineno}: unknown opcode '{op}'")
            continue
        if op == "SCR":
            if in_screen:
                errors.append(f"{app_name}:app.eapp:{lineno}: nested SCR without ENDSCR")
            in_screen = True
            nest_depth = 0
            if_depth = 0
        elif op == "ENDSCR":
            if not in_screen:
                errors.append(f"{app_name}:app.eapp:{lineno}: ENDSCR without matching SCR")
            if nest_depth != 0:
                errors.append(f"{app_name}:app.eapp:{lineno}: unclosed COL/ROW before ENDSCR (depth={nest_depth})")
            if if_depth != 0:
                errors.append(f"{app_name}:app.eapp:{lineno}: unclosed IF before ENDSCR (depth={if_depth})")
            in_screen = False
            nest_depth = 0
            if_depth = 0
        elif op == "IF":
            if len(parts) < 2 or not parts[1].strip():
                errors.append(f"{app_name}:app.eapp:{lineno}: IF requires IF|<cond>")
            if_depth += 1
        elif op == "ELSE":
            if if_depth <= 0:
                errors.append(f"{app_name}:app.eapp:{lineno}: stray ELSE without matching IF")
        elif op == "ENDIF":
            if if_depth <= 0:
                errors.append(f"{app_name}:app.eapp:{lineno}: stray ENDIF without matching IF")
            else:
                if_depth -= 1
        elif op in ("ROW", "COL"):
            nest_depth += 1
            if len(parts) >= 9 and parts[8]:
                if not _is_valid_action(parts[8], defined_events):
                    errors.append(f"{app_name}:app.eapp:{lineno}: unknown container action '{parts[8]}'")
                else:
                    check_nav_target(lineno, parts[8])
        elif op == "END":
            if nest_depth <= 0:
                errors.append(f"{app_name}:app.eapp:{lineno}: stray END without matching COL/ROW")
            else:
                nest_depth -= 1
        elif op == "B":
            if len(parts) < 3:
                errors.append(f"{app_name}:app.eapp:{lineno}: B requires B|label|action")
            elif not _is_valid_action(parts[2], defined_events):
                errors.append(f"{app_name}:app.eapp:{lineno}: unknown action '{parts[2]}'")
            else:
                check_nav_target(lineno, parts[2])
        elif op == "BTN":
            if len(parts) < 3:
                errors.append(f"{app_name}:app.eapp:{lineno}: BTN requires BTN|label|action|...")
            elif not _is_valid_action(parts[2], defined_events):
                errors.append(f"{app_name}:app.eapp:{lineno}: unknown action '{parts[2]}'")
            else:
                check_nav_target(lineno, parts[2])
        elif op == "L":
            if len(parts) < 2 or parts[1] not in VALID_LIST_SOURCES:
                src = parts[1] if len(parts) >= 2 else ""
                errors.append(f"{app_name}:app.eapp:{lineno}: unknown List source '{src}'")
        elif op == "STATE":
            if len(parts) < 2 or "=" not in parts[1]:
                errors.append(f"{app_name}:app.eapp:{lineno}: STATE requires STATE|key=val")
            else:
                k = parts[1].split("=", 1)[0].strip()
                if not k or len(k.encode("utf-8")) > 16:
                    errors.append(f"{app_name}:app.eapp:{lineno}: STATE key '{k}' must be 1..16 bytes")
        elif op == "MEMO":
            if len(parts) < 2 or "=" not in parts[1]:
                errors.append(f"{app_name}:app.eapp:{lineno}: MEMO requires MEMO|key=expr")
            else:
                k, expr = parts[1].split("=", 1)
                k, expr = k.strip(), expr.strip()
                if not k or len(k.encode("utf-8")) > 16:
                    errors.append(f"{app_name}:app.eapp:{lineno}: MEMO key '{k}' must be 1..16 bytes")
                if not expr or len(expr.encode("utf-8")) > 48:
                    errors.append(f"{app_name}:app.eapp:{lineno}: MEMO expr '{expr}' must be 1..48 bytes")
        elif op == "EFFECT":
            if len(parts) < 3 or not parts[1] or not parts[2]:
                errors.append(f"{app_name}:app.eapp:{lineno}: EFFECT requires EFFECT|deps|stmt;...")
            else:
                for st in parts[2].split(";"):
                    s = st.strip()
                    if " then " in s:
                        s = s.split(" then ", 1)[1].strip()
                    check_nav_target(lineno, s)
        elif op == "TIMER":
            if len(parts) < 3 or not parts[1].isdigit() or not parts[2]:
                errors.append(f"{app_name}:app.eapp:{lineno}: TIMER requires TIMER|<ms>|stmt;...")
            else:
                for st in parts[2].split(";"):
                    s = st.strip()
                    if " then " in s:
                        s = s.split(" then ", 1)[1].strip()
                    check_nav_target(lineno, s)
        elif op == "ON":
            if len(parts) < 3 or not parts[1] or not parts[2]:
                errors.append(f"{app_name}:app.eapp:{lineno}: ON requires ON|event|stmt;...")
            else:
                for st in parts[2].split(";"):
                    s = st.strip()
                    if " then " in s:
                        s = s.split(" then ", 1)[1].strip()
                    check_nav_target(lineno, s)

    if in_screen:
        errors.append(f"{app_name}:app.eapp: unclosed SCR (missing ENDSCR)")
    if nest_depth != 0:
        errors.append(f"{app_name}:app.eapp: unclosed COL/ROW at EOF (depth={nest_depth})")
    if if_depth != 0:
        errors.append(f"{app_name}:app.eapp: unclosed IF at EOF (depth={if_depth})")
    for lineno, target in nav_refs:
        if target not in defined_screens:
            errors.append(f"{app_name}:app.eapp:{lineno}: nav:{target} references unknown screen '{target}'")
    return errors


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

    errors.extend(validate_eapp_text(app_dir.name, text))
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
    tsx_template = (
        'import {\n'
        '  useState,\n'
        '  SafeAreaView,\n'
        '  View,\n'
        '  Text,\n'
        '  TouchableOpacity,\n'
        '  Card,\n'
        '  StyleSheet,\n'
        '  NativeModules,\n'
        '} from "@esp32-os/react-native";\n\n'
        f"export default function {title.replace(' ', '')}App() {{\n"
        f"  const [count, setCount] = useState(0);\n\n"
        f"  return (\n"
        f'    <SafeAreaView title="{title}" subtitle="React Native for ESP32-OS">\n'
        f"      <View style={{styles.container}}>\n"
        f'        <Card title="Status" body="Count: {{count}} | Board: {{board}}" />\n'
        f"        <View style={{styles.row}}>\n"
        f'          <TouchableOpacity variant="primary" onPress={{() => setCount(count + 1)}}>\n'
        f"            <Text>+1</Text>\n"
        f"          </TouchableOpacity>\n"
        f'          <TouchableOpacity variant="secondary" onPress={{() => setCount(0)}}>\n'
        f"            <Text>Reset</Text>\n"
        f"          </TouchableOpacity>\n"
        f'          <TouchableOpacity variant="secondary" onPress={{() => NativeModules.System.goHome()}}>\n'
        f"            <Text>Home</Text>\n"
        f"          </TouchableOpacity>\n"
        f"        </View>\n"
        f"      </View>\n"
        f"    </SafeAreaView>\n"
        f"  );\n"
        f"}}\n\n"
        f"const styles = StyleSheet.create({{\n"
        f'  container: {{ flex: 1, flexDirection: "column", gap: 8 }},\n'
        f'  row: {{ flexDirection: "row", gap: 8, height: 36 }},\n'
        f"}});\n"
    )
    (app_dir / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    (app_dir / "App.tsx").write_text(tsx_template, encoding="utf-8")
    (app_dir / "app.eapp").write_text(compile_tsx_to_eapp(tsx_template), encoding="utf-8")
    print(f"Created React-style community app in {app_dir} (App.tsx + app.eapp)")
    print(f"Next: python3 tools/esp32_app_sdk.py build {app_id}")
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

    if args.target == "all" and INDEX_PATH.is_file():
        try:
            idx_data = json.loads(INDEX_PATH.read_text(encoding="utf-8"))
            idx_ids = {str(a.get("id", "")) for a in idx_data.get("apps", [])}
            dir_ids = {d.name for d in targets}
            for missing in sorted(dir_ids - idx_ids):
                total_errors += 1
                print(f"FAIL: apps/{missing} is not registered in apps/index.json", file=sys.stderr)
            for entry in idx_data.get("apps", []):
                ep = APPS_DIR / str(entry.get("entry", ""))
                if not ep.is_file():
                    total_errors += 1
                    print(f"FAIL: apps/index.json entry '{entry.get('id')}' points to missing '{entry.get('entry')}'", file=sys.stderr)
        except Exception as exc:
            total_errors += 1
            print(f"FAIL: invalid apps/index.json ({exc})", file=sys.stderr)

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


def _push_app_to_board(app_dir: Path, port: str, baud: int, run_after: bool) -> int:
    tsx_path = app_dir / "App.tsx"
    if tsx_path.is_file():
        compiled = compile_tsx_to_eapp(tsx_path.read_text(encoding="utf-8"))
        (app_dir / "app.eapp").write_text(compiled, encoding="utf-8")

    errs = validate_app_dir(app_dir)
    if errs:
        for e in errs:
            print(f"FAIL: {e}", file=sys.stderr)
        return 1

    try:
        import serial  # type: ignore
    except ImportError:
        print("Error: pyserial is required for `push`/`watch` (pip install pyserial)", file=sys.stderr)
        return 1

    manifest = json.loads((app_dir / "manifest.json").read_text(encoding="utf-8"))
    lines = [
        ln.strip()
        for ln in (app_dir / "app.eapp").read_text(encoding="utf-8").splitlines()
        if ln.strip() and not ln.strip().startswith("#")
    ]
    script_escaped = "\\n".join(lines)
    title_token = str(manifest["title"]).replace(" ", "_")
    color_token = str(manifest.get("color", "0x05BF"))
    wire = f"pkg install {manifest['id']} {title_token} {color_token} {script_escaped}\r\n"

    s = serial.Serial()
    s.port = port
    s.baudrate = baud
    s.timeout = 0.1
    s.dtr = False
    s.rts = False
    s.open()
    try:
        s.reset_input_buffer()
        s.write(wire.encode("utf-8"))
        time.sleep(0.6)
        out = s.read_all().decode("utf-8", errors="replace").strip()
        print(out or "(no response)")
        if run_after:
            s.write(f"pkg run {manifest['id']}\r\n".encode("utf-8"))
            time.sleep(0.4)
            print(s.read_all().decode("utf-8", errors="replace").strip())
    finally:
        s.close()
    return 0


def cmd_push(args: argparse.Namespace) -> int:
    return _push_app_to_board(APPS_DIR / args.id, args.port, args.baud, args.run)


def cmd_watch(args: argparse.Namespace) -> int:
    """React Native Fast Refresh: watch App.tsx -> compile -> push & run on board."""
    app_dir = APPS_DIR / args.id
    tsx_path = app_dir / "App.tsx"
    if not tsx_path.is_file():
        print(f"Error: {tsx_path} not found", file=sys.stderr)
        return 1
    print(f"Fast Refresh watching {tsx_path} -> {args.port} (Ctrl+C to stop)")
    last_mtime = 0.0
    try:
        while True:
            mtime = tsx_path.stat().st_mtime
            if mtime != last_mtime:
                last_mtime = mtime
                print(f"[Fast Refresh] Rebuilding & pushing '{args.id}'...")
                _push_app_to_board(app_dir, args.port, args.baud, True)
            time.sleep(0.3)
    except KeyboardInterrupt:
        print("\nStopped Fast Refresh.")
    return 0


def _normalize_expr(expr: str, refs: set[str] | None = None) -> str:
    e = expr.strip()
    # Unwrap Math.floor(x) -> x since app_vm uses integer division
    e = re.sub(r"Math\.floor\(\s*([^()]+)\s*\)", r"\1", e)
    if refs:
        for r in refs:
            e = re.sub(rf"\b{re.escape(r)}\.current\b", r, e)
    e = e.replace("===", "==").replace("!==", "!=")
    e = re.sub(r"\btrue\b", "1", e)
    e = re.sub(r"\bfalse\b", "0", e)
    # Strip whitespace outside of string literals
    out: list[str] = []
    quote: str | None = None
    for ch in e:
        if quote:
            out.append(ch)
            if ch == quote:
                quote = None
        elif ch in ('"', "'"):
            quote = ch
            out.append(ch)
        elif not ch.isspace():
            out.append(ch)
    return "".join(out)


def _split_js_stmts(raw_body: str) -> list[str]:
    """Split JS statements by ';' or newline at brace/paren-depth 0."""
    raw_stmts: list[str] = []
    cur: list[str] = []
    bdepth = 0
    pdepth = 0
    for ch in raw_body:
        if ch == "{":
            bdepth += 1
            cur.append(ch)
        elif ch == "}":
            bdepth = max(0, bdepth - 1)
            cur.append(ch)
        elif ch == "(":
            pdepth += 1
            cur.append(ch)
        elif ch == ")":
            pdepth = max(0, pdepth - 1)
            cur.append(ch)
        elif ch in (";", "\n") and bdepth == 0 and pdepth == 0:
            seg = "".join(cur).strip()
            if seg:
                raw_stmts.append(seg)
            cur.clear()
        else:
            cur.append(ch)
    tail = "".join(cur).strip()
    if tail:
        raw_stmts.append(tail)
    return raw_stmts


def _compile_js_stmt(
    stmt: str,
    setters: dict[str, str],
    refs: set[str] | None = None,
    reducers: dict[str, dict[str, str]] | None = None,
) -> str:
    s = stmt.strip().rstrip(";")
    if not s:
        return ""
    if s in ("Native.home()", "NativeModules.System.goHome()"):
        return "home"
    m = re.match(r'^(?:Native\.toast|Alert\.alert)\(\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"toast:{m.group(1)}"
    m = re.match(r"^(?:Native\.beep|NativeModules\.Audio\.beep)\(\s*(\d+)\s*,\s*(\d+)\s*\)$", s)
    if m:
        return f"beep:{m.group(1)}:{m.group(2)}"
    m = re.match(r'^NativeModules\.Locale\.setLang\(\s*["\'](en|vi|zh)["\']\s*\)$', s)
    if m:
        return f"locale:{m.group(1)}"
    m = re.match(r'^Notifications\.send\(\s*["\']([^"\']+)["\']\s*,\s*(?:["\']([^"\']+)["\']|([a-zA-Z0-9_]+))\s*\)$', s)
    if m:
        body_arg = m.group(2) if m.group(2) is not None else m.group(3)
        return f"notify:push:{m.group(1)}:{body_arg}"
    m = re.match(r'^NativeModules\.Power\.setPin\(\s*(?:["\']([^"\']+)["\']|([a-zA-Z0-9_]+))\s*\)$', s)
    if m:
        pin_arg = m.group(1) if m.group(1) is not None else m.group(2)
        return f"power:pin:{pin_arg}"
    m = re.match(r'^NativeModules\.Net\.connect\(\s*["\']([^"\']+)["\']\s*,\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"net:connect:{m.group(1)}:{m.group(2)}"
    # fetch(url).then(text => setResp(text)) or fetch(url).then(setResp)
    m = re.match(
        r'^fetch\(\s*(?:["\']([^"\']+)["\']|([a-zA-Z0-9_]+))\s*\)\.then\(\s*(?:\(?\s*[a-zA-Z0-9_]+\s*\)?\s*=>\s*([a-zA-Z0-9_]+)\([^)]*\)|([a-zA-Z0-9_]+))\s*\)$',
        s,
    )
    if m:
        url_arg = m.group(1) if m.group(1) is not None else m.group(2)
        setter_fn = m.group(3) or m.group(4)
        target_var = setters.get(setter_fn, setter_fn)
        return f"net:fetch:{target_var}:{url_arg}"
    # fetch(url, "target") or NativeModules.Net.fetch(url, "target")
    m = re.match(
        r'^(?:fetch|NativeModules\.Net\.fetch)\(\s*(?:["\']([^"\']+)["\']|([a-zA-Z0-9_]+))\s*,\s*["\']([^"\']+)["\']\s*\)$',
        s,
    )
    if m:
        url_arg = m.group(1) if m.group(1) is not None else m.group(2)
        return f"net:fetch:{m.group(3)}:{url_arg}"
    # DateTime.setTime(h, m) / DateTime.setDate(y, m, d)
    m = re.match(r"^(?:DateTime|NativeModules\.Locale)\.setTime\(\s*(\d+)\s*,\s*(\d+)\s*\)$", s)
    if m:
        return f"locale:set_time:{m.group(1)}:{m.group(2)}"
    m = re.match(r"^(?:DateTime|NativeModules\.Locale)\.setDate\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*\)$", s)
    if m:
        return f"locale:set_date:{m.group(1)}:{m.group(2)}:{m.group(3)}"
    m = re.match(r'^NativeModules\.App\.open\(\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"sys:app:{m.group(1)}"
    m = re.match(r'^NativeModules\.Fs\.loadSd\(\s*["\']([^"\']+)["\']\s*,\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"fs:sd_load:{m.group(1)}:{m.group(2)}"
    m = re.match(r'^NativeModules\.Fs\.(save|load)\(\s*["\']([^"\']+)["\']\s*,\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"fs:{m.group(1)}:{m.group(2)}:{m.group(3)}"
    m = re.match(r'^NativeModules\.Fs\.remove\(\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"fs:rm:{m.group(1)}"
    rn_map = {
        "NativeModules.Camera.capture()": "cam:capture",
        "NativeModules.Camera.cycleFilter()": "cam:filter",
        "NativeModules.Camera.toggleZoom()": "cam:zoom",
        "NativeModules.Camera.evUp()": "cam:ev+",
        "NativeModules.Camera.evDown()": "cam:ev-",
        "NativeModules.Display.toggleTheme()": "display:theme",
        "NativeModules.Display.cycleAccent()": "display:accent",
        "NativeModules.Display.brightnessUp()": "display:bright+",
        "NativeModules.Display.brightnessDown()": "display:bright-",
        "NativeModules.Locale.tzUp()": "locale:tz+",
        "NativeModules.Locale.tzDown()": "locale:tz-",
        "NativeModules.Locale.toggle24h()": "locale:24h",
        "NativeModules.Locale.sync()": "locale:sync",
        "NativeModules.Locale.nextDay()": "locale:day+",
        "NativeModules.Locale.prevDay()": "locale:day-",
        "DateTime.tzUp()": "locale:tz+",
        "DateTime.tzDown()": "locale:tz-",
        "DateTime.toggle24h()": "locale:24h",
        "DateTime.sync()": "locale:sync",
        "DateTime.nextDay()": "locale:day+",
        "DateTime.prevDay()": "locale:day-",
        "DateTime.toggleAlarm()": "locale:alarm_toggle",
        "DateTime.alarmHourUp()": "locale:alarm_h+",
        "DateTime.alarmHourDown()": "locale:alarm_h-",
        "DateTime.alarmMinUp()": "locale:alarm_m+",
        "DateTime.alarmMinDown()": "locale:alarm_m-",
        "NativeModules.Audio.volumeUp()": "beep:vol+",
        "NativeModules.Audio.volumeDown()": "beep:vol-",
        "NativeModules.Audio.toggleMute()": "beep:mute",
        "NativeModules.Fs.mountSd()": "fs:mount_sd",
        "NativeModules.Ble.toggle()": "ble:toggle",
        "NativeModules.Ble.scan()": "ble:scan",
        "NativeModules.Ble.toggleAdvertise()": "ble:adv",
        "NativeModules.Pkg.sync()": "pkg:sync",
        "NativeModules.Net.scan()": "net:scan",
        "NativeModules.Net.disconnect()": "net:disconnect",
        "NativeModules.Net.openWifi()": "net:wifi",
        "NativeModules.Net.openBle()": "net:ble",
        "NativeModules.Net.openStore()": "net:store",
        "NativeModules.Power.reboot()": "power:reboot",
        "NativeModules.Power.lock()": "power:lock",
        "NativeModules.Power.toggleBootLock()": "power:lock_toggle",
        "Notifications.clear()": "notify:clear",
        "Notifications.open()": "notify:open",
        "NativeModules.Sys.openTasks()": "sys:tasks",
        "NativeModules.Sys.openDashboard()": "sys:dashboard",
        "NativeModules.Sys.openSettings()": "sys:settings",
        "NativeModules.Sys.spawnCounter()": "sys:spawn",
        "NativeModules.Sys.reapTasks()": "sys:reap",
        "NativeModules.Sys.clearRecent()": "sys:clear_recent",
    }
    if s in rn_map:
        return rn_map[s]
    # Support `if (cond) { stmt1; stmt2; }` -> `if cond then s1;if cond then s2`
    m = re.match(r"^if\s*\(([^)]+)\)\s*\{([\s\S]*?)\}$", s)
    if not m:
        m = re.match(r"^if\s*\(([^)]+)\)\s*([^{}]+)$", s)
    if m:
        cond = _normalize_expr(m.group(1), refs)
        subs = [_compile_js_stmt(st, setters, refs, reducers) for st in _split_js_stmts(m.group(2))]
        subs = [sub for sub in subs if sub]
        if subs:
            return ";".join(f"if {cond} then {sub}" for sub in subs)
    m = re.match(r'^navigation\.navigate\(\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"nav:{m.group(1)}"
    if s == "navigation.goBack()":
        return "nav:back"
    m = re.match(r'^NativeModules\.Pkg\.setRepo\(\s*["\']([^"\']+)["\']\s*,\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"pkg:repo:{m.group(1)}:{m.group(2)}"
    m = re.match(r'^NativeModules\.Pkg\.(install|remove|open)\(\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"pkg:{m.group(1)}:{m.group(2)}"
    m = re.match(r'^Native\.([a-zA-Z0-9_]+)\.call\(\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"{m.group(1)}:{m.group(2)}"
    m = re.match(r"^Native\.([a-zA-Z0-9_]+)\.([a-zA-Z0-9_]+)\(\s*\)$", s)
    if m:
        ns, fn = m.group(1), m.group(2)
        alias = {
            "ev_up": "ev+",
            "ev_down": "ev-",
            "bright_up": "bright+",
            "bright_down": "bright-",
            "tz_up": "tz+",
            "tz_down": "tz-",
            "clock24": "24h",
        }
        return f"{ns}:{alias.get(fn, fn)}"
    # Support useRef mutation: `ref.current = expr`
    if refs:
        m = re.match(r"^([a-zA-Z0-9_]+)\.current\s*=\s*(.+)$", s)
        if m and m.group(1) in refs:
            return f"set {m.group(1)}={_normalize_expr(m.group(2), refs)}"
    # Support useReducer dispatch: `dispatch("INC")`
    if reducers:
        m = re.match(r'^([a-zA-Z0-9_]+)\(\s*["\']([^"\']+)["\']\s*\)$', s)
        if m and m.group(1) in reducers:
            act_map = reducers[m.group(1)]
            if m.group(2) in act_map:
                return act_map[m.group(2)]
    # Support useState setter (direct value or functional updater `setX(prev => prev + 1)`)
    m = re.match(r"^([a-zA-Z0-9_]+)\(([\s\S]+)\)$", s)
    if m and m.group(1) in setters:
        var = setters[m.group(1)]
        arg = m.group(2).strip()
        fn_m = re.match(r"^\(?\s*([a-zA-Z0-9_]+)\s*\)?\s*=>\s*([\s\S]+)$", arg)
        if fn_m:
            param, body_expr = fn_m.group(1), fn_m.group(2)
            body_expr = re.sub(rf"\b{re.escape(param)}\b", var, body_expr)
            return f"set {var}={_normalize_expr(body_expr, refs)}"
        return f"set {var}={_normalize_expr(arg, refs)}"
    return s


def _parse_style_obj(obj_str: str) -> dict[str, str]:
    style: dict[str, str] = {}
    for m in re.finditer(r'([a-zA-Z0-9_]+)\s*:\s*(?:["\']([^"\']+)["\']|(-?\d+))', obj_str):
        style[m.group(1)] = m.group(2) if m.group(2) is not None else m.group(3)
    return style


def _parse_stylesheet(tsx_source: str) -> dict[str, dict[str, str]]:
    sheets: dict[str, dict[str, str]] = {}
    m = re.search(r"StyleSheet\.create\(\s*\{([\s\S]*?)\}\s*\)", tsx_source)
    if not m:
        return sheets
    body = m.group(1)
    for entry in re.finditer(r"([a-zA-Z0-9_]+)\s*:\s*\{([^}]*)\}", body):
        sheets[entry.group(1)] = _parse_style_obj(entry.group(2))
    return sheets


def _resolve_style(prop_val: str | None, sheets: dict[str, dict[str, str]]) -> dict[str, str]:
    if not prop_val:
        return {}
    pv = prop_val.strip()
    # Support React Native style arrays: style={[styles.row, styles.tall, { gap: 12 }]}
    if pv.startswith("[") and pv.endswith("]"):
        merged: dict[str, str] = {}
        inner = pv[1:-1]
        for part in re.findall(r"styles\.[a-zA-Z0-9_]+|\{[^}]*\}", inner):
            merged.update(_resolve_style(part, sheets))
        return merged
    if pv.startswith("styles."):
        return dict(sheets.get(pv.split(".", 1)[1], {}))
    if pv.startswith("{"):
        return _parse_style_obj(pv)
    return {}


def _strip_ts_comments(src: str) -> str:
    """Strip JSX `{/* ... */}`, `/* ... */`, and `// ...` comments without touching string literals."""
    out: list[str] = []
    i = 0
    n = len(src)
    quote: str | None = None
    while i < n:
        ch = src[i]
        if quote:
            out.append(ch)
            if ch == "\\" and i + 1 < n:
                out.append(src[i + 1])
                i += 2
                continue
            if ch == quote:
                quote = None
            i += 1
            continue
        if ch in ('"', "'", "`"):
            quote = ch
            out.append(ch)
            i += 1
            continue
        # JSX block comment `{/* ... */}`
        if src[i : i + 3] == "{/*":
            end = src.find("*/}", i + 3)
            i = (end + 3) if end >= 0 else n
            continue
        # C-style block comment `/* ... */`
        if src[i : i + 2] == "/*":
            end = src.find("*/", i + 2)
            i = (end + 2) if end >= 0 else n
            continue
        # Single-line comment `// ...`
        if src[i : i + 2] == "//":
            end = src.find("\n", i + 2)
            i = end if end >= 0 else n
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def _expand_template_literal(s: str) -> str:
    """Convert JS template literal `` `Hello ${name}` `` into ESP32-OS template `Hello {name}`."""
    s = s.strip()
    if len(s) >= 2 and s[0] == "`" and s[-1] == "`":
        inner = s[1:-1]
        return re.sub(r"\$\{([^}]+)\}", lambda m: "{" + m.group(1).strip() + "}", inner)
    return s


def _parse_jsx_props(prop_str: str) -> dict[str, str]:
    props: dict[str, str] = {}
    i = 0
    n = len(prop_str)
    while i < n:
        while i < n and prop_str[i].isspace():
            i += 1
        if i >= n:
            break
        m = re.match(r"([a-zA-Z_][a-zA-Z0-9_]*)", prop_str[i:])
        if not m:
            i += 1
            continue
        key = m.group(1)
        i += m.end()
        j = i
        while j < n and prop_str[j].isspace():
            j += 1
        # Boolean shorthand prop: `<Switch disabled />` -> `{"disabled": "true"}`
        if j >= n or prop_str[j] != "=":
            props[key] = "true"
            i = j
            continue
        i = j + 1
        while i < n and prop_str[i].isspace():
            i += 1
        if i >= n:
            break
        ch = prop_str[i]
        if ch in ('"', "'"):
            start = i + 1
            i += 1
            while i < n:
                if prop_str[i] == "\\" and i + 1 < n:
                    i += 2
                    continue
                if prop_str[i] == ch:
                    break
                i += 1
            props[key] = prop_str[start:i]
            i += 1
        elif ch == "{":
            blk = _extract_balanced_block(prop_str, i, "{", "}")
            if blk:
                val, i = blk
                val = val.strip()
                if val.startswith("`") and val.endswith("`"):
                    val = _expand_template_literal(val)
                props[key] = val
            else:
                break
    return props


def _iter_jsx_tokens(jsx: str):
    """Yield ('tag', closing, tag, raw_props, self_close) or ('text', text)."""
    i = 0
    n = len(jsx)
    while i < n:
        lt = jsx.find("<", i)
        if lt < 0:
            txt = jsx[i:].strip()
            if txt:
                yield ("text", txt)
            break
        if lt > i:
            txt = jsx[i:lt].strip()
            if txt:
                yield ("text", txt)
        # Transparent JSX Fragments: `<>` and `</>`
        if jsx[lt : lt + 2] == "<>":
            i = lt + 2
            continue
        if jsx[lt : lt + 3] == "</>":
            i = lt + 3
            continue
        i = lt + 1
        if i >= n:
            break
        closing = jsx[i] == "/"
        if closing:
            i += 1
        m = re.match(r"([A-Z][A-Za-z0-9_.]*)", jsx[i:])
        if not m:
            continue
        tag = m.group(1)
        i += m.end()
        prop_start = i
        brace_depth = 0
        quote: str | None = None
        while i < n:
            ch = jsx[i]
            if quote:
                if ch == "\\" and i + 1 < n:
                    i += 2
                    continue
                if ch == quote:
                    quote = None
            elif ch in ('"', "'", "`"):
                quote = ch
            elif ch == "{":
                brace_depth += 1
            elif ch == "}":
                brace_depth = max(0, brace_depth - 1)
            elif ch == ">" and brace_depth == 0:
                raw_props = jsx[prop_start:i]
                self_close = raw_props.rstrip().endswith("/")
                if self_close:
                    raw_props = raw_props.rstrip()[:-1]
                if tag not in ("Fragment", "React.Fragment"):
                    yield ("tag", closing, tag, raw_props, self_close)
                i += 1
                break
            i += 1
        else:
            break


def _extract_balanced_block(src: str, open_idx: int, open_ch: str, close_ch: str) -> tuple[str, int] | None:
    """Extract balanced delimited block while ignoring delimiters inside string/template literals."""
    if open_idx >= len(src) or src[open_idx] != open_ch:
        return None
    depth = 1
    i = open_idx + 1
    n = len(src)
    quote: str | None = None
    while i < n and depth > 0:
        ch = src[i]
        if quote:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == quote:
                quote = None
            i += 1
            continue
        if ch in ('"', "'", "`"):
            quote = ch
        elif ch == open_ch:
            depth += 1
        elif ch == close_ch:
            depth -= 1
        i += 1
    if depth != 0:
        return None
    return src[open_idx + 1 : i - 1], i


def _unwrap_parens(s: str) -> str:
    s = s.strip()
    while s.startswith("(") and s.endswith(")"):
        blk = _extract_balanced_block(s, 0, "(", ")")
        if blk and blk[1] == len(s):
            s = blk[0].strip()
        else:
            break
    return s


def _strip_quotes(s: str) -> str:
    s = s.strip()
    if len(s) >= 2 and ((s[0] == '"' and s[-1] == '"') or (s[0] == "'" and s[-1] == "'")):
        return s[1:-1]
    return s


def _split_top_level_ternary(expr: str) -> tuple[str, str, str] | None:
    """Split `cond ? a : b` at top level (ignoring nested parens/braces/brackets/quotes)."""
    pdepth = bdepth = kdepth = 0
    quote: str | None = None
    q_pos = -1
    nested_q = 0
    for i, ch in enumerate(expr):
        if quote:
            if ch == quote:
                quote = None
            continue
        if ch in ('"', "'"):
            quote = ch
        elif ch == "(":
            pdepth += 1
        elif ch == ")":
            pdepth = max(0, pdepth - 1)
        elif ch == "{":
            bdepth += 1
        elif ch == "}":
            bdepth = max(0, bdepth - 1)
        elif ch == "[":
            kdepth += 1
        elif ch == "]":
            kdepth = max(0, kdepth - 1)
        elif pdepth == 0 and bdepth == 0 and kdepth == 0:
            if ch == "?":
                if q_pos < 0:
                    q_pos = i
                else:
                    nested_q += 1
            elif ch == ":" and q_pos >= 0:
                if nested_q > 0:
                    nested_q -= 1
                else:
                    return expr[:q_pos].strip(), expr[q_pos + 1 : i].strip(), expr[i + 1 :].strip()
    return None


def _split_top_level_jsx_and(expr: str) -> tuple[str, str] | None:
    """Split `cond && <Element>...</Element>` at the top-level `&&` right before JSX."""
    pdepth = bdepth = kdepth = 0
    quote: str | None = None
    n = len(expr)
    i = 0
    while i < n - 1:
        ch = expr[i]
        if quote:
            if ch == quote:
                quote = None
            i += 1
            continue
        if ch in ('"', "'"):
            quote = ch
        elif ch == "(":
            pdepth += 1
        elif ch == ")":
            pdepth = max(0, pdepth - 1)
        elif ch == "{":
            bdepth += 1
        elif ch == "}":
            bdepth = max(0, bdepth - 1)
        elif ch == "[":
            kdepth += 1
        elif ch == "]":
            kdepth = max(0, kdepth - 1)
        elif pdepth == 0 and bdepth == 0 and kdepth == 0 and expr[i : i + 2] == "&&":
            rhs = _unwrap_parens(expr[i + 2 :])
            if re.match(r"^<(?:[A-Z]|>)", rhs):
                return expr[:i].strip(), rhs
            i += 2
            continue
        i += 1
    return None


def _expand_jsx_conditionals(jsx: str, refs: set[str]) -> str:
    """Expand JSX `{cond && <El/>}`, `{cond ? <A/> : <B/>}`, `{cond ? "A" : "B"}`, and `` {`tpl ${x}`} ``."""
    out: list[str] = []
    i = 0
    n = len(jsx)
    while i < n:
        ch = jsx[i]
        # Skip complete JSX tags (including `<>`/`</>`) verbatim so prop expressions are untouched
        if ch == "<" and i + 1 < n and (jsx[i + 1].isupper() or jsx[i + 1] in ("/", ">")):
            j = i + 1
            bdepth = 0
            quote: str | None = None
            while j < n:
                c = jsx[j]
                if quote:
                    if c == "\\" and j + 1 < n:
                        j += 2
                        continue
                    if c == quote:
                        quote = None
                elif c in ('"', "'", "`"):
                    quote = c
                elif c == "{":
                    bdepth += 1
                elif c == "}":
                    bdepth = max(0, bdepth - 1)
                elif c == ">" and bdepth == 0:
                    j += 1
                    break
                j += 1
            out.append(jsx[i:j])
            i = j
            continue
        if ch == "{":
            blk = _extract_balanced_block(jsx, i, "{", "}")
            if blk:
                inner, after = blk
                s = inner.strip()
                if s.startswith("`") and s.endswith("`"):
                    out.append(_expand_template_literal(s))
                    i = after
                    continue
                tern = _split_top_level_ternary(s)
                if tern:
                    cond, t_br, f_br = tern
                    t_u = _unwrap_parens(t_br)
                    f_u = _unwrap_parens(f_br)
                    cond_n = _normalize_expr(cond, refs).replace('"', "'")
                    if re.search(r"<(?:[A-Z]|>)", t_u) or re.search(r"<(?:[A-Z]|>)", f_u):
                        t_exp = _expand_jsx_conditionals(t_u, refs)
                        f_exp = _expand_jsx_conditionals(f_u, refs)
                        if f_u in ("null", "false", "undefined"):
                            out.append(f'<If cond="{cond_n}">{t_exp}</If>')
                        elif t_u in ("null", "false", "undefined"):
                            out.append(f'<If cond="{cond_n}"><Else />{f_exp}</If>')
                        else:
                            out.append(f'<If cond="{cond_n}">{t_exp}<Else />{f_exp}</If>')
                    else:
                        out.append(f"{{{cond_n}?{_strip_quotes(t_u)}:{_strip_quotes(f_u)}}}")
                    i = after
                    continue
                and_res = _split_top_level_jsx_and(s)
                if and_res:
                    cond, elem = and_res
                    cond_n = _normalize_expr(cond, refs).replace('"', "'")
                    elem_exp = _expand_jsx_conditionals(elem, refs)
                    out.append(f'<If cond="{cond_n}">{elem_exp}</If>')
                    i = after
                    continue
                out.append(jsx[i:after])
                i = after
                continue
        out.append(ch)
        i += 1
    return "".join(out)


HOST_COMPONENTS = {
    "Navigator", "Screen", "SafeAreaView", "ScrollView", "View", "Col", "Row",
    "TouchableOpacity", "Pressable", "Text", "Card", "Stat", "StatRow",
    "NativeView", "Switch", "ProgressBar", "Slider", "TextInput", "List",
    "AppGrid", "Dock", "RecentList", "Spacer", "Chip", "Button", "If", "Else",
    "Fragment", "React.Fragment",
}


def _extract_top_level_return_jsx(body: str) -> str | None:
    """Find the top-level `return (...)` inside a component function body (brace-depth 0)."""
    depth = 0
    quote: str | None = None
    i = 0
    n = len(body)
    while i < n:
        ch = body[i]
        if quote:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == quote:
                quote = None
            i += 1
            continue
        if ch in ('"', "'", "`"):
            quote = ch
            i += 1
            continue
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth = max(0, depth - 1)
        elif depth == 0 and body[i : i + 6] == "return" and (i == 0 or not body[i - 1].isalnum()):
            j = i + 6
            while j < n and body[j].isspace():
                j += 1
            if j < n and body[j] == "(":
                blk = _extract_balanced_block(body, j, "(", ")")
                if blk:
                    return blk[0]
        i += 1
    return None


def _extract_default_component_body(src: str) -> str:
    """Extract the body of `export default function ... { ... }` (or full source fallback)."""
    m = re.search(r"export\s+default\s+function\s+[A-Za-z0-9_]*\s*\([^)]*\)\s*(?::\s*[^{]+)?\{", src)
    if m:
        blk = _extract_balanced_block(src, m.end() - 1, "{", "}")
        if blk:
            return blk[0]
    return src


def _collect_local_components(src: str) -> dict[str, tuple[list[str], str]]:
    """Collect local helper components `function Foo({a, b}) { return (...); }` and `const Foo = ({a, b}) => (...)`."""
    comps: dict[str, tuple[list[str], str]] = {}
    # 1. `function Foo({ a, b }: ...) { return (...); }` (excluding `export default function`)
    for m in re.finditer(
        r"(?<!default\s)function\s+([A-Z][A-Za-z0-9_]*)\s*\(([^)]*)\)\s*(?::\s*[^{]+)?\{",
        src,
    ):
        name, raw_params = m.group(1), m.group(2)
        if name in HOST_COMPONENTS:
            continue
        blk = _extract_balanced_block(src, m.end() - 1, "{", "}")
        if not blk:
            continue
        ret = _extract_top_level_return_jsx(blk[0])
        if ret:
            pm = re.search(r"\{([^}]*)\}", raw_params)
            pnames = [p.split("=")[0].split(":")[0].strip() for p in (pm.group(1).split(",") if pm else []) if p.strip()]
            comps[name] = (pnames, ret.strip())
    # 2. `const Foo = ({ a, b }: ...) => (...)` or `=> { return (...); }`
    for m in re.finditer(
        r"const\s+([A-Z][A-Za-z0-9_]*)\s*=\s*\(([^)]*)\)\s*(?::\s*[^=]+)?=>\s*([({])",
        src,
    ):
        name, raw_params, opener = m.group(1), m.group(2), m.group(3)
        if name in HOST_COMPONENTS or name in comps:
            continue
        closer = ")" if opener == "(" else "}"
        blk = _extract_balanced_block(src, m.end() - 1, opener, closer)
        if not blk:
            continue
        ret = blk[0] if opener == "(" else _extract_top_level_return_jsx(blk[0])
        if ret:
            pm = re.search(r"\{([^}]*)\}", raw_params)
            pnames = [p.split("=")[0].split(":")[0].strip() for p in (pm.group(1).split(",") if pm else []) if p.strip()]
            comps[name] = (pnames, ret.strip())
    return comps


def _inline_local_components(jsx: str, comps: dict[str, tuple[list[str], str]]) -> str:
    """Expand `<LocalComp prop="v" />` and `<LocalComp ...>children</LocalComp>` into their JSX bodies."""
    if not comps:
        return jsx
    for _ in range(4):
        changed = False
        out: list[str] = []
        i = 0
        n = len(jsx)
        while i < n:
            if jsx[i] == "<" and i + 1 < n and jsx[i + 1].isupper():
                tm = re.match(r"([A-Z][A-Za-z0-9_]*)", jsx[i + 1 :])
                if tm and tm.group(1) in comps:
                    name = tm.group(1)
                    j = i + 1 + tm.end()
                    bdepth = 0
                    quote: str | None = None
                    while j < n:
                        c = jsx[j]
                        if quote:
                            if c == "\\" and j + 1 < n:
                                j += 2
                                continue
                            if c == quote:
                                quote = None
                        elif c in ('"', "'", "`"):
                            quote = c
                        elif c == "{":
                            bdepth += 1
                        elif c == "}":
                            bdepth = max(0, bdepth - 1)
                        elif c == ">" and bdepth == 0:
                            break
                        j += 1
                    if j < n:
                        raw_props = jsx[i + 1 + tm.end() : j]
                        self_close = raw_props.rstrip().endswith("/")
                        if self_close:
                            raw_props = raw_props.rstrip()[:-1]
                        children = ""
                        after = j + 1
                        if not self_close:
                            close_tag = f"</{name}>"
                            cend = jsx.find(close_tag, after)
                            if cend >= 0:
                                children = jsx[after:cend]
                                after = cend + len(close_tag)
                        props = _parse_jsx_props(raw_props)
                        _, template = comps[name]
                        expanded = template
                        for pk, pv in props.items():
                            # Substitute `{pk}` in JSX text/attrs; wrap bare identifiers when passed via `{expr}`
                            expanded = expanded.replace(f"{{{pk}}}", pv)
                        expanded = expanded.replace("{children}", children)
                        out.append(expanded)
                        i = after
                        changed = True
                        continue
            out.append(jsx[i])
            i += 1
        jsx = "".join(out)
        if not changed:
            break
    return jsx


def compile_tsx_to_eapp(tsx_source: str) -> str:
    """Compile a React Native App.tsx component into compact ESP32-OS .eapp."""
    tsx_source = _strip_ts_comments(tsx_source)
    comp_body = _extract_default_component_body(tsx_source)
    local_comps = _collect_local_components(tsx_source)
    out_lines: list[str] = []
    handlers: list[str] = []
    setters: dict[str, str] = {}
    refs: set[str] = set()
    reducers: dict[str, dict[str, str]] = {}
    named_handlers: dict[str, str] = {}
    handler_cache: dict[str, str] = {}
    sheets = _parse_stylesheet(tsx_source)
    ev_idx = 0

    def compile_body(raw_body: str) -> list[str]:
        compiled: list[str] = []
        for st in _split_js_stmts(raw_body):
            c = _compile_js_stmt(st, setters, refs, reducers)
            if c:
                compiled.append(c)
        return compiled

    # 1. useState(number | "string" | boolean)
    for m in re.finditer(
        r'const\s*\[\s*([a-zA-Z0-9_]+)\s*,\s*([a-zA-Z0-9_]+)\s*\]\s*=\s*useState\(\s*(-?\d+|"[^"]*"|true|false)\s*\)',
        tsx_source,
    ):
        var, setter, init = m.group(1), m.group(2), m.group(3)
        if init == "true":
            init = "1"
        elif init == "false":
            init = "0"
        setters[setter] = var
        out_lines.append(f"STATE|{var}={init}")

    # 1b. useReducer((state, action) => { ... }, init)
    for m in re.finditer(
        r"const\s*\[\s*([a-zA-Z0-9_]+)\s*,\s*([a-zA-Z0-9_]+)\s*\]\s*=\s*useReducer\(\s*\(\s*([a-zA-Z0-9_]+)(?:\s*:\s*[^,)]+)?\s*,\s*([a-zA-Z0-9_]+)(?:\s*:\s*[^)]+)?\s*\)\s*=>\s*\{",
        tsx_source,
    ):
        var, dispatch_fn, st_param, act_param = m.group(1), m.group(2), m.group(3), m.group(4)
        blk = _extract_balanced_block(tsx_source, m.end() - 1, "{", "}")
        if not blk:
            continue
        rbody, rafter = blk
        init_m = re.match(r'\s*,\s*(-?\d+|"[^"]*"|true|false)\s*\)', tsx_source[rafter:])
        if not init_m:
            continue
        init = init_m.group(1)
        if init == "true":
            init = "1"
        elif init == "false":
            init = "0"
        out_lines.append(f"STATE|{var}={init}")
        act_map: dict[str, str] = {}
        # Match `if (action === "INC") return expr;` and `case "INC": return expr;`
        pat_if = rf'if\s*\(\s*{re.escape(act_param)}\s*===?\s*["\']([^"\']+)["\']\s*\)\s*\{{?\s*return\s+([^;}}\n]+)'
        pat_case = r'case\s+["\']([^"\']+)["\']\s*:\s*return\s+([^;}\n]+)'
        for pat in (pat_if, pat_case):
            for am in re.finditer(pat, rbody):
                act_name = am.group(1)
                ret_expr = re.sub(rf"\b{re.escape(st_param)}\b", var, am.group(2).strip())
                act_map[act_name] = f"set {var}={_normalize_expr(ret_expr, refs)}"
        reducers[dispatch_fn] = act_map

    # 2. useRef(number | "string" | boolean)
    for m in re.finditer(
        r'const\s+([a-zA-Z0-9_]+)\s*=\s*useRef\(\s*(-?\d+|"[^"]*"|true|false)\s*\)',
        tsx_source,
    ):
        var, init = m.group(1), m.group(2)
        if init == "true":
            init = "1"
        elif init == "false":
            init = "0"
        refs.add(var)
        out_lines.append(f"STATE|{var}={init}")

    # 3. useMemo(() => expr, [deps])
    for m in re.finditer(
        r"const\s+([a-zA-Z0-9_]+)\s*=\s*useMemo\(\s*\(\s*\)\s*=>\s*([^,\n]+?)\s*,\s*\[[^\]]*\]\s*\)",
        tsx_source,
    ):
        var = m.group(1)
        expr = _normalize_expr(m.group(2), refs)
        out_lines.append(f"MEMO|{var}={expr}")

    # 4. useCallback(() => { ... } | () => expr, [deps])
    for m in re.finditer(r"const\s+([a-zA-Z0-9_]+)\s*=\s*useCallback\(\s*\(\s*\)\s*=>\s*", comp_body):
        rest_idx = m.end()
        if rest_idx < len(comp_body) and comp_body[rest_idx] == "{":
            blk = _extract_balanced_block(comp_body, rest_idx, "{", "}")
            if blk:
                named_handlers[m.group(1)] = blk[0]
        else:
            em = re.match(r"([^,\n]+?)\s*,\s*\[", comp_body[rest_idx:])
            if em:
                named_handlers[m.group(1)] = em.group(1).strip()

    # 5. Collect named arrow handlers: `const handleSnap = () => { ... };` or `const fn = () => expr;`
    for m in re.finditer(
        r"const\s+([a-zA-Z0-9_]+)\s*=\s*\(\s*\)\s*=>\s*",
        comp_body,
    ):
        if m.group(1) not in named_handlers:
            rest_idx = m.end()
            if rest_idx < len(comp_body) and comp_body[rest_idx] == "{":
                blk = _extract_balanced_block(comp_body, rest_idx, "{", "}")
                if blk:
                    named_handlers[m.group(1)] = blk[0]
            else:
                em = re.match(r"([^;\n]+)", comp_body[rest_idx:])
                if em:
                    named_handlers[m.group(1)] = em.group(1).strip()

    # 6. useInterval(() => { ... }, ms)
    for m in re.finditer(r"useInterval\(\s*\(\s*\)\s*=>\s*\{", tsx_source):
        blk = _extract_balanced_block(tsx_source, m.end() - 1, "{", "}")
        if blk:
            body, after = blk
            ms_m = re.match(r"\s*,\s*(\d+)\s*\)", tsx_source[after:])
            if ms_m:
                stmts = compile_body(body)
                if stmts:
                    handlers.append(f"TIMER|{ms_m.group(1)}|{';'.join(stmts)}")

    # 7. useEffect(() => { ...; return () => { ... }; }, [deps]) — supports mount ([]), unmount cleanup, dep list ([a,b]), wildcard, and setInterval(...)
    for m in re.finditer(r"useEffect\(\s*\(\s*\)\s*=>\s*\{", tsx_source):
        blk = _extract_balanced_block(tsx_source, m.end() - 1, "{", "}")
        if not blk:
            continue
        body, after = blk
        si_m = re.search(r"setInterval\(\s*\(\s*\)\s*=>\s*\{", body)
        if si_m:
            si_blk = _extract_balanced_block(body, si_m.end() - 1, "{", "}")
            if si_blk:
                si_body, si_after = si_blk
                ms_m = re.match(r"\s*,\s*(\d+)\s*\)", body[si_after:])
                if ms_m:
                    stmts = compile_body(si_body)
                    if stmts:
                        handlers.append(f"TIMER|{ms_m.group(1)}|{';'.join(stmts)}")
            continue
        cl_m = re.search(r"return\s*\(\s*\)\s*=>\s*\{", body)
        if cl_m:
            cl_blk = _extract_balanced_block(body, cl_m.end() - 1, "{", "}")
            if cl_blk:
                cl_body, cl_after = cl_blk
                cl_stmts = compile_body(cl_body)
                if cl_stmts:
                    handlers.append(f"EFFECT|unmount|{';'.join(cl_stmts)}")
                body = body[: cl_m.start()] + body[cl_after:]
        deps_m = re.match(r"\s*,\s*\[([^\]]*)\]\s*\)", tsx_source[after:])
        if deps_m:
            deps_raw = [d.strip() for d in deps_m.group(1).split(",") if d.strip()]
            deps_tok = ",".join(deps_raw) if deps_raw else "mount"
        else:
            deps_tok = "*"
        stmts = compile_body(body)
        if stmts:
            handlers.append(f"EFFECT|{deps_tok}|{';'.join(stmts)}")

    jsx = _extract_top_level_return_jsx(comp_body)
    if jsx is None:
        ret_m = re.search(r"return\s*\(([\s\S]*)\)\s*;", comp_body)
        jsx = ret_m.group(1) if ret_m else comp_body
    jsx = _inline_local_components(jsx, local_comps)
    for r in refs:
        jsx = jsx.replace(f"{{{r}.current}}", f"{{{r}}}")
    jsx = _expand_jsx_conditionals(jsx, refs)

    def compile_on_press(on_press: str) -> str:
        nonlocal ev_idx
        op = on_press.strip()
        if op in named_handlers:
            raw_body = named_handlers[op]
        else:
            body_m = re.match(r"^\(\s*\)\s*=>\s*\{?([\s\S]*?)\}?$", op)
            raw_body = body_m.group(1) if body_m else op
        stmts = compile_body(raw_body)
        if len(stmts) == 1 and not stmts[0].startswith(("set ", "if ")):
            return stmts[0]
        joined = ";".join(stmts)
        if joined in handler_cache:
            return handler_cache[joined]
        ev_idx += 1
        action = f"ev{ev_idx}"
        handler_cache[joined] = action
        handlers.append(f"ON|{action}|{joined}")
        return action

    pending_touchable: dict[str, str] | None = None
    touchable_containers = 0
    in_named_screen = False
    in_text = False
    text_scale = "1"
    text_style: dict[str, str] = {}
    text_buf: list[str] = []

    def emit_container(op: str, st: dict[str, str], default_h: str, action: str = "") -> str:
        gap = st.get("gap", "8")
        flex = st.get("flex", "0")
        h = st.get("height", default_h)
        w = st.get("width", "0")
        pad = st.get("padding", "0")
        bg = st.get("backgroundColor", "")
        rad = st.get("borderRadius", "0")
        fields = [op, gap, flex, h, w, pad, bg, rad, action]
        while len(fields) > 4 and fields[-1] in ("", "0"):
            fields.pop()
        return "|".join(fields)

    def emit_text(joined: str, scale: str, st: dict[str, str]) -> str:
        txt = joined.replace("&gt;", ">").replace("&lt;", "<").replace("&amp;", "&")
        col = st.get("color", "")
        align = st.get("textAlign", "")
        flex = st.get("flex", "0")
        w = st.get("width", "0")
        fields = ["TEXT", txt, scale, col, align, flex, w]
        while len(fields) > 3 and fields[-1] in ("", "0"):
            fields.pop()
        return "|".join(fields)

    for tok in _iter_jsx_tokens(jsx):
        if tok[0] == "text":
            if in_text:
                text_buf.append(tok[1])
            continue

        _, closing, tag, raw_props, self_close = tok
        if closing:
            if tag == "If":
                out_lines.append("ENDIF")
            elif tag == "Screen" and in_named_screen:
                in_named_screen = False
                out_lines.append("ENDSCR")
            elif tag in ("Col", "Row", "View", "ScrollView"):
                out_lines.append("END")
            elif tag == "Text":
                in_text = False
                joined = " ".join(text_buf).strip()
                text_buf.clear()
                if pending_touchable is not None:
                    pending_touchable["label"] = joined or "OK"
                elif joined:
                    out_lines.append(emit_text(joined, text_scale, text_style))
                text_style = {}
            elif tag in ("TouchableOpacity", "Pressable"):
                if pending_touchable is not None:
                    out_lines.append(
                        f"BTN|{pending_touchable.get('label', 'OK')}|{pending_touchable['action']}"
                        f"|{pending_touchable['variant']}|{pending_touchable['flex']}"
                    )
                    pending_touchable = None
                elif touchable_containers > 0:
                    touchable_containers -= 1
                    out_lines.append("END")
            continue

        p = _parse_jsx_props(raw_props)
        st = _resolve_style(p.get("style"), sheets)

        if tag == "If":
            out_lines.append(f"IF|{p.get('cond', '1')}")
        elif tag == "Else":
            out_lines.append("ELSE")
        elif tag == "Navigator":
            if p.get("icon"):
                out_lines.append(f"ICON|{p['icon']}")
        elif tag == "Screen" and p.get("name"):
            in_named_screen = True
            out_lines.append(f"SCR|{p['name']}|{p.get('title', p['name'])}|{p.get('subtitle', '')}")
        elif tag in ("Screen", "SafeAreaView"):
            if p.get("icon"):
                out_lines.append(f"ICON|{p['icon']}")
            out_lines.append(f"H|{p.get('title', 'App')}|{p.get('subtitle', 'EspApp')}")
        elif tag == "Col":
            st_c = dict(st)
            if "gap" in p: st_c["gap"] = p["gap"]
            if "flex" in p: st_c["flex"] = p["flex"]
            if "height" in p: st_c["height"] = p["height"]
            out_lines.append(emit_container("COL", st_c, "0"))
        elif tag == "Row":
            st_r = dict(st)
            if "gap" in p: st_r["gap"] = p["gap"]
            if "flex" in p: st_r["flex"] = p["flex"]
            if "height" in p: st_r["height"] = p["height"]
            out_lines.append(emit_container("ROW", st_r, "36"))
        elif tag in ("View", "ScrollView"):
            is_row = st.get("flexDirection") == "row"
            op = "ROW" if is_row else "COL"
            default_h = "36" if is_row else "0"
            out_lines.append(emit_container(op, st, default_h))
        elif tag == "Card":
            out_lines.append(f"CARD|{p.get('title', 'Info')}|{p.get('body', '')}|{p.get('flex', st.get('flex', '0'))}")
        elif tag in ("Stat", "StatRow"):
            out_lines.append(
                f"STAT|{p.get('label1', '')}|{p.get('value1', '')}|{p.get('label2', '')}|{p.get('value2', '')}"
            )
        elif tag == "Text":
            if self_close:
                out_lines.append(emit_text(p.get("text", ""), p.get("scale", "1"), st))
            else:
                in_text = True
                fs = int(st.get("fontSize", "14"))
                text_scale = "2" if fs >= 20 else "1"
                text_style = st
                text_buf.clear()
        elif tag == "NativeView":
            out_lines.append(f"VIEW|{p.get('provider', '')}|{p.get('flex', st.get('flex', '1'))}")
        elif tag == "AppGrid":
            out_lines.append(f"G|apps|{p.get('flex', st.get('flex', '1'))}")
        elif tag == "Dock":
            out_lines.append(f"DOCK|{p.get('apps', 'wifi,store,files,settings')}")
        elif tag == "RecentList":
            out_lines.append(f"G|recent|{p.get('flex', st.get('flex', '1'))}")
        elif tag == "List":
            out_lines.append(
                f"L|{p.get('source', 'wifi_aps')}|{p.get('onSelect', '')}|{p.get('flex', st.get('flex', '1'))}"
            )
        elif tag == "Switch":
            out_lines.append(f"TOG|{p.get('label', 'Switch')}|{p.get('state', '0')}")
        elif tag in ("Progress", "ProgressBar"):
            out_lines.append(f"BAR|{p.get('label', 'Progress')}|{p.get('state', '0')}|{p.get('max', '100')}")
        elif tag == "Slider":
            out_lines.append(
                f"SLD|{p.get('label', 'Slider')}|{p.get('state', '0')}|{p.get('min', '0')}|{p.get('max', '100')}|{p.get('onValueChange', '')}"
            )
        elif tag == "TextInput":
            out_lines.append(
                f"INP|{p.get('label', 'Input')}|{p.get('state', 'text')}|{p.get('placeholder', 'Type here...')}"
            )
        elif tag == "Spacer":
            out_lines.append(f"SPACER|{p.get('flex', '1')}")
        elif tag == "Button":
            action = compile_on_press(p.get("onPress", ""))
            out_lines.append(f"BTN|{p.get('title', 'OK')}|{action}|{p.get('variant', 'primary')}|{p.get('flex', '1')}")
        elif tag in ("TouchableOpacity", "Pressable"):
            action = compile_on_press(p.get("onPress", ""))
            is_styled_container = any(
                k in st for k in ("flexDirection", "backgroundColor", "padding", "borderRadius")
            )
            if is_styled_container:
                is_row = st.get("flexDirection") == "row"
                op = "ROW" if is_row else "COL"
                default_h = "36" if is_row else "0"
                out_lines.append(emit_container(op, st, default_h, action))
                if self_close:
                    out_lines.append("END")
                else:
                    touchable_containers += 1
            else:
                pending_touchable = {
                    "label": p.get("title", "OK"),
                    "action": action,
                    "variant": p.get("variant", "primary"),
                    "flex": p.get("flex", st.get("flex", "1")),
                }
                if self_close:
                    out_lines.append(
                        f"BTN|{pending_touchable['label']}|{pending_touchable['action']}"
                        f"|{pending_touchable['variant']}|{pending_touchable['flex']}"
                    )
                    pending_touchable = None
        if self_close and tag in ("Col", "Row", "View", "ScrollView"):
            out_lines.append("END")

    return "\n".join(out_lines + handlers) + "\n"


def cmd_build(args: argparse.Namespace) -> int:
    targets = (
        [APPS_DIR / args.target]
        if args.target != "all"
        else sorted(p for p in APPS_DIR.iterdir() if p.is_dir() and (p / "App.tsx").is_file())
    )
    if not targets:
        print("No App.tsx sources found under apps/", file=sys.stderr)
        return 1
    rc = 0
    for app_dir in targets:
        tsx_path = app_dir / "App.tsx"
        if not tsx_path.is_file():
            print(f"SKIP: {app_dir.name} (no App.tsx)")
            continue
        compiled = compile_tsx_to_eapp(tsx_path.read_text(encoding="utf-8"))
        out_path = app_dir / "app.eapp"
        out_path.write_text(compiled, encoding="utf-8")
        errs = validate_app_dir(app_dir)
        if errs:
            rc = 1
            for e in errs:
                print(f"FAIL: {e}", file=sys.stderr)
        else:
            print(f"BUILT: {app_dir.name}/App.tsx -> app.eapp ({len(compiled.encode('utf-8'))} B)")
    return rc


def cmd_test(_args: argparse.Namespace) -> int:
    """Run built-in unit tests for the React Native TSX -> .eapp compiler."""
    sample = """
import { useState, SafeAreaView, ScrollView, View, Text, TouchableOpacity, Pressable, Slider, TextInput, Dock, StyleSheet, NativeModules, Alert } from "@esp32-os/react-native";

export default function TestApp() {
  const [n, setN] = useState(5);
  const [msg, setMsg] = useState("ok");
  const handleBump = () => {
    setN(n + 1);
    if (n >= 10) { Alert.alert("Max"); }
  };
  return (
    <SafeAreaView title="Test" subtitle="Unit" icon="camera">
      <ScrollView style={[styles.col, { gap: 6 }]}>
        <TextInput label="Msg" state="msg" placeholder="Enter" />
        <List source="wifi_aps" onSelect="msg" />
        <List source="tasks" />
        <TouchableOpacity style={styles.cardRow} onPress={() => NativeModules.App.open("wifi")}>
          <View style={[styles.badge, { backgroundColor: "#007AFF" }]}><Text style={styles.badgeTxt}>W</Text></View>
          <Text style={styles.title}>Wi-Fi</Text>
          <Text style={styles.val}>{wifi_ssid}</Text>
        </TouchableOpacity>
        <AppGrid />
        <RecentList />
        <Dock apps="wifi,store,files,settings" />
        <Slider label="Level" state="n" min={0} max={20} onValueChange="display:bright" />
        <View style={[styles.row, styles.tall]}>
          <Pressable variant="primary" onPress={handleBump}><Text>Bump</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.System.goHome()}><Text>Home</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Ble.scan()}><Text>BLE</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Pkg.sync()}><Text>Sync</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Pkg.setRepo("msg", "8088")}><Text>Repo</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Audio.toggleMute()}><Text>Mute</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Sys.reapTasks()}><Text>Reap</Text></Pressable>
          <Pressable variant="danger" onPress={() => NativeModules.Sys.clearRecent()}><Text>Clear</Text></Pressable>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, flexDirection: "column", gap: 8 },
  row: { flexDirection: "row", gap: 8 },
  tall: { height: 42 },
  cardRow: { flexDirection: "row", height: 44, padding: 8, gap: 10, backgroundColor: "card", borderRadius: 14 },
  badge: { width: 28, height: 28, borderRadius: 7 },
  badgeTxt: { color: "white", textAlign: "center" },
  title: { flex: 1 },
  val: { color: "muted", textAlign: "right", width: 120 },
});
"""
    out = compile_tsx_to_eapp(sample)
    expected_snippets = [
        "STATE|n=5",
        'STATE|msg="ok"',
        "ICON|camera",
        "H|Test|Unit",
        "COL|6|1|0",
        "INP|Msg|msg|Enter",
        "L|wifi_aps|msg|1",
        "L|tasks||1",
        "ROW|10|0|44|0|8|card|14|sys:app:wifi",
        "COL|8|0|28|28|0|#007AFF|7",
        "TEXT|W|1|white|center",
        "TEXT|Wi-Fi|1|||1",
        "TEXT|{wifi_ssid}|1|muted|right|0|120",
        "G|apps|1",
        "G|recent|1",
        "DOCK|wifi,store,files,settings",
        "SLD|Level|n|0|20|display:bright",
        "ROW|8|0|42",
        "BTN|Bump|ev1|primary|1",
        "BTN|Home|home|secondary|1",
        "BTN|BLE|ble:scan|secondary|1",
        "BTN|Sync|pkg:sync|secondary|1",
        "BTN|Repo|pkg:repo:msg:8088|secondary|1",
        "BTN|Mute|beep:mute|secondary|1",
        "BTN|Reap|sys:reap|secondary|1",
        "BTN|Clear|sys:clear_recent|danger|1",
        "ON|ev1|set n=n+1;if n>=10 then toast:Max",
    ]
    failed = [s for s in expected_snippets if s not in out]
    if failed:
        print("COMPILER TEST FAILED. Missing:", failed, file=sys.stderr)
        print("Output:\n" + out, file=sys.stderr)
        return 1

    multi_sample = """
import { Navigator, Screen, View, Text, TouchableOpacity, navigation } from "@esp32-os/react-native";
export default function MultiApp() {
  return (
    <Navigator initial="main" icon="control">
      <Screen name="main" title="Settings">
        <TouchableOpacity variant="primary" onPress={() => navigation.navigate("about")}><Text>About</Text></TouchableOpacity>
      </Screen>
      <Screen name="about" title="About">
        <TouchableOpacity variant="secondary" onPress={() => navigation.goBack()}><Text>Back</Text></TouchableOpacity>
      </Screen>
    </Navigator>
  );
}
"""
    mout = compile_tsx_to_eapp(multi_sample)
    multi_expected = [
        "ICON|control",
        "SCR|main|Settings|",
        "BTN|About|nav:about|primary|1",
        "ENDSCR",
        "SCR|about|About|",
        "BTN|Back|nav:back|secondary|1",
    ]
    mfailed = [s for s in multi_expected if s not in mout]
    if mfailed:
        print("MULTI-SCREEN TEST FAILED. Missing:", mfailed, file=sys.stderr)
        print("Output:\n" + mout, file=sys.stderr)
        return 1

    # Validator tests: valid multi-screen passes; bad nav / unclosed SCR / unbalanced END fail
    hooks_sample = """
import { useState, useEffect, useMemo, useCallback, useRef, useInterval, SafeAreaView, View, Text, TouchableOpacity, NativeModules, Alert } from "@esp32-os/react-native";
export default function HooksApp() {
  const [secs, setSecs] = useState(60);
  const [running, setRunning] = useState(false);
  const ticks = useRef(0);
  const mins = useMemo(() => Math.floor(secs / 60), [secs]);
  const toggleRun = useCallback(() => {
    setRunning(r => !r);
    ticks.current = ticks.current + 1;
  }, [running]);
  useEffect(() => {
    NativeModules.Fs.load("note.txt", "note");
    return () => {
      NativeModules.Fs.save("note.txt", "note");
    };
  }, []);
  useEffect(() => {
    if (secs <= 0) {
      setRunning(false);
      Alert.alert("Done");
    }
  }, [secs]);
  useInterval(() => {
    if (running == 1) { setSecs(s => s - 1); }
  }, 1000);
  return (
    <SafeAreaView title="Hooks" icon="bell">
      <View>
        <Text>{mins}m ({ticks.current})</Text>
        <TouchableOpacity variant="primary" onPress={toggleRun}><Text>Toggle</Text></TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={toggleRun}><Text>Toggle 2</Text></TouchableOpacity>
      </View>
    </SafeAreaView>
  );
}
"""
    hout = compile_tsx_to_eapp(hooks_sample)
    hooks_expected = [
        "STATE|secs=60",
        "STATE|running=0",
        "STATE|ticks=0",
        "MEMO|mins=secs/60",
        "TEXT|{mins}m ({ticks})|1",
        "BTN|Toggle|ev1|primary|1",
        "BTN|Toggle 2|ev1|secondary|1",
        "TIMER|1000|if running==1 then set secs=secs-1",
        "EFFECT|mount|fs:load:note.txt:note",
        "EFFECT|unmount|fs:save:note.txt:note",
        "EFFECT|secs|if secs<=0 then set running=0;if secs<=0 then toast:Done",
        "ON|ev1|set running=!running;set ticks=ticks+1",
    ]
    hfailed = [s for s in hooks_expected if s not in hout]
    if hfailed:
        print("HOOKS TEST FAILED. Missing:", hfailed, file=sys.stderr)
        print("Output:\n" + hout, file=sys.stderr)
        return 1

    cond_sample = """
import { useState, SafeAreaView, View, Text, TouchableOpacity } from "@esp32-os/react-native";
export default function CondApp() {
  const [running, setRunning] = useState(false);
  const [secs, setSecs] = useState(0);
  return (
    <SafeAreaView title="Cond" icon="bell">
      <View>
        <Text>{running ? "Focusing" : "Paused"}</Text>
        {secs === 0 && (
          <View>
            <Text>Done!</Text>
          </View>
        )}
        {running ? (
          <TouchableOpacity variant="secondary" onPress={() => setRunning(false)}>
            <Text>Pause</Text>
          </TouchableOpacity>
        ) : (
          <TouchableOpacity variant="primary" onPress={() => setRunning(true)}>
            <Text>Start</Text>
          </TouchableOpacity>
        )}
      </View>
    </SafeAreaView>
  );
}
"""
    cout = compile_tsx_to_eapp(cond_sample)
    cond_expected = [
        "TEXT|{running?Focusing:Paused}|1",
        "IF|secs==0",
        "TEXT|Done!|1",
        "ENDIF",
        "IF|running",
        "BTN|Pause|ev1|secondary|1",
        "ELSE",
        "BTN|Start|ev2|primary|1",
    ]
    cfailed = [s for s in cond_expected if s not in cout]
    if cfailed:
        print("CONDITIONAL JSX TEST FAILED. Missing:", cfailed, file=sys.stderr)
        print("Output:\n" + cout, file=sys.stderr)
        return 1

    reducer_sample = """
import { useReducer, useState, SafeAreaView, View, Text, TouchableOpacity } from "@esp32-os/react-native";
export default function ReducerApp() {
  const [count, dispatch] = useReducer((s, a) => {
    if (a === "INC") return s + 1;
    if (a === "RESET") return 0;
    return s;
  }, 0);
  const [note, setNote] = useState("hi");
  return (
    <SafeAreaView title="Red" icon="control">
      <View>
        <Text>{count} {note}</Text>
        <TouchableOpacity variant="primary" onPress={() => dispatch("INC")}><Text>+</Text></TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={() => { dispatch("RESET"); setNote(""); }}><Text>R</Text></TouchableOpacity>
      </View>
    </SafeAreaView>
  );
}
"""
    rout = compile_tsx_to_eapp(reducer_sample)
    reducer_expected = [
        "STATE|count=0",
        'STATE|note="hi"',
        "ON|ev1|set count=count+1",
        'ON|ev2|set count=0;set note=""',
    ]
    rfailed = [s for s in reducer_expected if s not in rout]
    if rfailed:
        print("REDUCER TEST FAILED. Missing:", rfailed, file=sys.stderr)
        print("Output:\n" + rout, file=sys.stderr)
        return 1

    parser_sample = """
import { useState, useCallback, SafeAreaView, View, Text, TouchableOpacity, StyleSheet, Alert } from "@esp32-os/react-native";

// Local reusable helper component with typed destructured props
function MetricRow({ label, value }: { label: string; value: string }) {
  return (
    <View style={styles.row}>
      <Text style={styles.lbl}>{label}</Text>
      <Text style={styles.val}>{value}</Text>
    </View>
  );
}

const CardBox = ({ children }: { children?: any }) => (
  <View style={styles.card}>{children}</View>
);

export default function ParserApp() {
  /* Block comment with { stray } braces */
  const [n, setN] = useState(1);
  const inc = useCallback(() => setN(n + 1), [n]);
  return (
    <SafeAreaView title="Parser" subtitle={`v${n}`} icon="gear">
      {/* JSX comment that must not appear in output */}
      <CardBox>
        <MetricRow label="Board" value="{board}" />
        {n > 0 && (
          <>
            <Text>{`Count: ${n}`}</Text>
            <TouchableOpacity variant="primary" onPress={() => Alert.alert("OK {done}")}>
              <Text>Notify</Text>
            </TouchableOpacity>
          </>
        )}
        <TouchableOpacity variant="secondary" onPress={inc}>
          <Text>Inc</Text>
        </TouchableOpacity>
      </CardBox>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  card: { flex: 1, gap: 6 },
  row: { flexDirection: "row", height: 40 },
  lbl: { flex: 1 },
  val: { color: "muted", textAlign: "right" },
});
"""
    pout = compile_tsx_to_eapp(parser_sample)
    parser_expected = [
        "H|Parser|v{n}",
        "TEXT|Board|1||",
        "TEXT|{board}|1|muted|right",
        "IF|n>0",
        "TEXT|Count: {n}|1",
        "BTN|Notify|toast:OK {done}|primary|1",
        "ENDIF",
        "BTN|Inc|ev1|secondary|1",
        "ON|ev1|set n=n+1",
    ]
    pfailed = [s for s in parser_expected if s not in pout]
    if pfailed or "JSX comment" in pout:
        print("PARSER TEST FAILED. Missing:", pfailed, file=sys.stderr)
        print("Output:\n" + pout, file=sys.stderr)
        return 1

    fetch_dt_sample = """
import { useState, SafeAreaView, View, Text, TouchableOpacity, fetch, DateTime } from "@esp32-os/react-native";
export default function FetchDtApp() {
  const [url, setUrl] = useState("http://192.168.1.10:8088/index.json");
  const [resp, setResp] = useState("Ready");
  return (
    <SafeAreaView title="FetchDT" subtitle="{date}" icon="globe">
      <View>
        <Text>{datetime} ({fetch_status})</Text>
        <Text>{resp}</Text>
        <TouchableOpacity variant="primary" onPress={() => fetch("http://example.com/api").then(t => setResp(t))}>
          <Text>Fetch Literal</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={() => fetch(url, "resp")}>
          <Text>Fetch Var</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={() => DateTime.sync()}>
          <Text>Sync</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={() => DateTime.setTime(9, 30)}>
          <Text>Set 9:30</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={() => DateTime.setDate(2026, 12, 14)}>
          <Text>Set Date</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={() => DateTime.toggleAlarm()}>
          <Text>Alarm {alarm_time}</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={() => Notifications.send("OS", "Hello")}>
          <Text>Notify</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={() => NativeModules.Fs.loadSd("fname", "content")}>
          <Text>Read SD</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="danger" onPress={() => NativeModules.Power.lock()}>
          <Text>Lock</Text>
        </TouchableOpacity>
      </View>
    </SafeAreaView>
  );
}
"""
    fout = compile_tsx_to_eapp(fetch_dt_sample)
    fetch_dt_expected = [
        "H|FetchDT|{date}",
        "TEXT|{datetime} ({fetch_status})|1",
        "BTN|Fetch Literal|net:fetch:resp:http://example.com/api|primary|1",
        "BTN|Fetch Var|net:fetch:resp:url|secondary|1",
        "BTN|Sync|locale:sync|secondary|1",
        "BTN|Set 9:30|locale:set_time:9:30|secondary|1",
        "BTN|Set Date|locale:set_date:2026:12:14|secondary|1",
        "BTN|Alarm {alarm_time}|locale:alarm_toggle|secondary|1",
        "BTN|Notify|notify:push:OS:Hello|secondary|1",
        "BTN|Read SD|fs:sd_load:fname:content|secondary|1",
        "BTN|Lock|power:lock|danger|1",
    ]
    ffailed = [s for s in fetch_dt_expected if s not in fout]
    if ffailed:
        print("FETCH/DATETIME TEST FAILED. Missing:", ffailed, file=sys.stderr)
        print("Output:\n" + fout, file=sys.stderr)
        return 1

    val_checks = [
        ("valid_multi", len(validate_eapp_text("multi", mout)) == 0),
        ("valid_hooks", len(validate_eapp_text("hooks", hout)) == 0),
        ("valid_cond", len(validate_eapp_text("cond", cout)) == 0),
        ("valid_reducer", len(validate_eapp_text("reducer", rout)) == 0),
        ("valid_parser", len(validate_eapp_text("parser", pout)) == 0),
        ("valid_fetch_dt", len(validate_eapp_text("fetch_dt", fout)) == 0),
        ("bad_nav_target", any("unknown screen 'missing'" in e for e in validate_eapp_text("bad", "SCR|main|M|\nBTN|Go|nav:missing|primary|1\nENDSCR\n"))),
        ("unclosed_scr", any("unclosed SCR" in e for e in validate_eapp_text("bad", "SCR|main|M|\nTEXT|Hi|1\n"))),
        ("unbalanced_col", any("unclosed COL/ROW" in e for e in validate_eapp_text("bad", "H|T|S\nCOL|8|1|0\nTEXT|Hi|1\n"))),
        ("bad_timer", any("TIMER requires" in e for e in validate_eapp_text("bad", "H|T|S\nTIMER|abc|set x=1\n"))),
        ("unclosed_if", any("unclosed IF" in e for e in validate_eapp_text("bad", "H|T|S\nIF|x>0\nTEXT|Hi|1\n"))),
        ("stray_else", any("stray ELSE" in e for e in validate_eapp_text("bad", "H|T|S\nELSE\nTEXT|Hi|1\n"))),
        ("stray_endif", any("stray ENDIF" in e for e in validate_eapp_text("bad", "H|T|S\nENDIF\n"))),
    ]
    vfailed = [name for name, ok in val_checks if not ok]
    if vfailed:
        print("VALIDATOR TEST FAILED:", vfailed, file=sys.stderr)
        return 1

    total_asserts = len(expected_snippets) + len(multi_expected) + len(hooks_expected) + len(cond_expected) + len(reducer_expected) + len(parser_expected) + len(fetch_dt_expected) + len(val_checks)
    print(f"COMPILER TEST PASSED ({total_asserts} assertions OK)")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="ESP32-OS Community App SDK CLI")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_build = sub.add_parser("build", help="Compile React-style App.tsx -> app.eapp")
    p_build.add_argument("target", nargs="?", default="all")
    p_build.set_defaults(func=cmd_build)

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

    p_push = sub.add_parser("push", help="Build & install a local app to a connected board via serial")
    p_push.add_argument("id", help="App id under apps/<id>")
    p_push.add_argument("--port", default="/dev/ttyUSB0")
    p_push.add_argument("--baud", type=int, default=115200)
    p_push.add_argument("--run", action="store_true", help="Launch app immediately after install")
    p_push.set_defaults(func=cmd_push)

    p_watch = sub.add_parser("watch", help="Fast Refresh: watch App.tsx and auto-push to board")
    p_watch.add_argument("id", help="App id under apps/<id>")
    p_watch.add_argument("--port", default="/dev/ttyUSB0")
    p_watch.add_argument("--baud", type=int, default=115200)
    p_watch.set_defaults(func=cmd_watch)

    p_test = sub.add_parser("test", help="Run unit tests for the React Native TSX -> .eapp compiler")
    p_test.set_defaults(func=cmd_test)

    args = parser.parse_args()
    return int(args.func(args))


if __name__ == "__main__":
    raise SystemExit(main())
