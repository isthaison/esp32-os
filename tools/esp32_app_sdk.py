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
VALID_ACTION_PREFIXES = ("toast:", "beep:", "ble:", "cam:", "display:", "fs:", "gpio:", "i2c:", "led:", "locale:", "map:", "net:", "notify:", "pkg:", "power:", "sys:", "nav:")
VALID_LIST_SOURCES = {"wifi_aps", "ble_devices", "pkg_remote", "pkg_installed", "fs_files", "sd_files", "tasks", "services", "dmesg", "notifs", "gpio_pins", "i2c_devs"}
VALID_VIEW_PROVIDERS = {"cam", "photo", "map"}
VALID_ICONS = {
    "camera", "volume", "bell", "brightness", "lock", "chip", "play", "stop",
    "info", "trash", "check", "globe", "power", "control", "map", "search",
    "oslogo", "dashboard", "wifi", "bluetooth", "tasks", "folder", "gear",
    "calc", "note",
}
ID_RE = re.compile(r"^[A-Za-z0-9_-]{1,24}$")
_STR_OR_ID = r'(?:["\']([^"\']+)["\']|([a-zA-Z0-9_]+))'
_STR_OR_TPL_OR_ID = r'(?:"([^"]*)"|\'([^\']*)\'|(`[^`]*`)|([a-zA-Z0-9_]+))'


def _arg_val(m: re.Match[str], q_grp: int, id_grp: int | None = None) -> str:
    id_grp = q_grp + 1 if id_grp is None else id_grp
    return m.group(q_grp) if m.group(q_grp) is not None else m.group(id_grp)


def _arg_val_tpl(m: re.Match[str], start_grp: int, refs: set[str] | None = None) -> str:
    dq, sq, bt, ident = m.group(start_grp), m.group(start_grp + 1), m.group(start_grp + 2), m.group(start_grp + 3)
    if bt is not None:
        return _expand_template_literal(bt, refs)
    if dq is not None:
        return dq
    if sq is not None:
        return sq
    return ident or ""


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

    def check_vm_loops(lineno: int, script_body: str) -> None:
        wdepth = 0
        for st in script_body.split(";"):
            s = st.strip()
            if s.startswith("while "):
                wdepth += 1
            elif s == "end":
                if wdepth == 0:
                    errors.append(f"{app_name}:app.eapp:{lineno}: stray 'end' without matching 'while'")
                else:
                    wdepth -= 1
            else:
                if " then " in s:
                    s = s.split(" then ", 1)[1].strip()
                check_nav_target(lineno, s)
        if wdepth > 0:
            errors.append(f"{app_name}:app.eapp:{lineno}: unclosed 'while' loop ({wdepth} missing 'end')")

    for lineno, line in lines:
        parts = line.split("|")
        op = parts[0]
        if op not in VALID_OPCODES:
            errors.append(f"{app_name}:app.eapp:{lineno}: unknown opcode '{op}'")
            continue
        if op in {"TEXT", "BTN", "H", "BAR", "SLD", "ON", "TIMER", "EFFECT", "IF", "MEMO"}:
            if "===" in line or "!==" in line:
                errors.append(
                    f"{app_name}:app.eapp:{lineno}: uncompiled JS strict equality ('===' / '!==') in '{op}'"
                )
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
        elif op in ("V", "VIEW"):
            if len(parts) < 2 or parts[1] not in VALID_VIEW_PROVIDERS:
                prov = parts[1] if len(parts) >= 2 else ""
                errors.append(f"{app_name}:app.eapp:{lineno}: unknown NativeView provider '{prov}'")
        elif op == "ICON":
            if len(parts) < 2 or parts[1] not in VALID_ICONS:
                icon_name = parts[1] if len(parts) >= 2 else ""
                errors.append(f"{app_name}:app.eapp:{lineno}: unknown Icon '{icon_name}'")
        elif op == "TOG":
            if len(parts) < 3 or not parts[2]:
                errors.append(f"{app_name}:app.eapp:{lineno}: TOG requires TOG|label|state_key|[action]")
            else:
                if len(parts[2].encode("utf-8")) > 16:
                    errors.append(f"{app_name}:app.eapp:{lineno}: TOG state_key '{parts[2]}' must be 1..16 bytes")
                if len(parts) >= 4 and parts[3]:
                    if not _is_valid_action(parts[3], defined_events):
                        errors.append(f"{app_name}:app.eapp:{lineno}: unknown Switch action '{parts[3]}'")
                    else:
                        check_nav_target(lineno, parts[3])
        elif op in ("P", "BAR"):
            if len(parts) < 4 or not parts[2]:
                errors.append(f"{app_name}:app.eapp:{lineno}: BAR requires BAR|label|state_key|max")
            else:
                try:
                    if int(parts[3]) <= 0:
                        errors.append(f"{app_name}:app.eapp:{lineno}: BAR max must be > 0 (got '{parts[3]}')")
                except ValueError:
                    errors.append(f"{app_name}:app.eapp:{lineno}: BAR max must be an integer (got '{parts[3]}')")
        elif op == "SLD":
            if len(parts) < 5 or not parts[2]:
                errors.append(f"{app_name}:app.eapp:{lineno}: SLD requires SLD|label|state_key|min|max|[on_change]")
            else:
                try:
                    s_min = int(parts[3])
                    s_max = int(parts[4])
                    if s_max <= s_min:
                        errors.append(f"{app_name}:app.eapp:{lineno}: SLD max ({s_max}) must be > min ({s_min})")
                except ValueError:
                    errors.append(f"{app_name}:app.eapp:{lineno}: SLD min/max must be integers")
                if len(parts) >= 6 and parts[5]:
                    if not _is_valid_action(parts[5], defined_events):
                        errors.append(f"{app_name}:app.eapp:{lineno}: unknown Slider action '{parts[5]}'")
                    else:
                        check_nav_target(lineno, parts[5])
        elif op == "INP":
            if len(parts) < 3 or not parts[2] or len(parts[2].encode("utf-8")) > 16:
                sk = parts[2] if len(parts) >= 3 else ""
                errors.append(f"{app_name}:app.eapp:{lineno}: INP requires INP|label|state_key|[placeholder] with 1..16 B state_key (got '{sk}')")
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
                check_vm_loops(lineno, parts[2])
        elif op == "TIMER":
            if len(parts) < 3 or not parts[1].isdigit() or not parts[2]:
                errors.append(f"{app_name}:app.eapp:{lineno}: TIMER requires TIMER|<ms>|stmt;...")
            else:
                check_vm_loops(lineno, parts[2])
        elif op == "ON":
            if len(parts) < 3 or not parts[1] or not parts[2]:
                errors.append(f"{app_name}:app.eapp:{lineno}: ON requires ON|event|stmt;...")
            else:
                check_vm_loops(lineno, parts[2])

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


_VALID_SLATE_RADII = {7, 14, 16}
_FORBIDDEN_HEX_COLORS = {"#14B8A6", "#8A5CF6", "#333333", "#1E1E1E", "#222222"}
_TOUCH_TARGET_KEYS = {"row", "infoRow", "statusRow", "ledCard", "banner", "actions", "card"}


def validate_design_system(app_name: str, tsx_source: str) -> list[str]:
    """Validate an app's StyleSheet.create rules against the ESP32-OS Tactile Slate standard."""
    errors: list[str] = []
    sheets = _parse_stylesheet(tsx_source)
    for cls_name, props in sheets.items():
        bg = props.get("backgroundColor", "")
        if bg.upper() in _FORBIDDEN_HEX_COLORS:
            errors.append(
                f"{app_name}: style '{cls_name}' uses off-spec hex '{bg}' (use semantic tokens or iOS palette)"
            )
        rad_s = props.get("borderRadius")
        h_s = props.get("height")
        if rad_s is not None:
            try:
                rad = int(rad_s)
                capsule = int(h_s) // 2 if h_s is not None and int(h_s) > 0 else None
                if rad not in _VALID_SLATE_RADII and rad != capsule:
                    errors.append(
                        f"{app_name}: style '{cls_name}' borderRadius={rad} violates Tactile Slate (allowed: 7, 14, 16, or capsule height/2)"
                    )
                if bg == "card" and rad not in (14, 16):
                    errors.append(
                        f"{app_name}: card style '{cls_name}' borderRadius={rad} should be 14 (row) or 16 (hero/tile)"
                    )
            except ValueError:
                errors.append(f"{app_name}: style '{cls_name}' has non-integer borderRadius '{rad_s}'")
        if cls_name in _TOUCH_TARGET_KEYS and h_s is not None:
            try:
                if int(h_s) < 42:
                    errors.append(
                        f"{app_name}: interactive style '{cls_name}' height={h_s} < 42 px minimum touch target"
                    )
            except ValueError:
                pass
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
    elif app_id != app_dir.name:
        errors.append(f"{app_dir.name}: manifest id '{app_id}' does not match directory name '{app_dir.name}'")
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

    tsx_path = app_dir / "App.tsx"
    if tsx_path.is_file():
        tsx_text = tsx_path.read_text(encoding="utf-8")
        try:
            expected_eapp = compile_tsx_to_eapp(tsx_text, base_dir=app_dir)
        except Exception as exc:
            errors.append(f"{app_dir.name}: App.tsx failed to compile ({exc})")
        else:
            if text != expected_eapp:
                errors.append(
                    f"{app_dir.name}: app.eapp is out of sync with App.tsx (run esp32_app_sdk.py build {app_dir.name})"
                )
        errors.extend(validate_design_system(app_dir.name, tsx_text))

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
    fn_name = "".join(ch for ch in title.title() if ch.isalnum()) or "Custom"
    if fn_name[0].isdigit():
        fn_name = "App" + fn_name
    tsx_template = (
        'import {\n'
        '  useState,\n'
        '  SafeAreaView,\n'
        '  ScrollView,\n'
        '  View,\n'
        '  Text,\n'
        '  TouchableOpacity,\n'
        '  StyleSheet,\n'
        '  NativeModules,\n'
        '} from "@esp32-os/react-native";\n\n'
        f"export default function {fn_name}App() {{\n"
        f"  const [count, setCount] = useState(0);\n\n"
        f"  return (\n"
        f'    <SafeAreaView title="{title}" subtitle="{{board}}" icon="control">\n'
        f"      <ScrollView style={{styles.col}}>\n"
        f"        <View style={{styles.hero}}>\n"
        f'          <Text style={{styles.heroSub}}>{{os_ver}} - {{clock}}</Text>\n'
        f"          <Text style={{styles.heroNum}}>{{count}}</Text>\n"
        f"        </View>\n"
        f"        <View style={{styles.actions}}>\n"
        f'          <TouchableOpacity variant="primary" onPress={{() => setCount((c) => c + 1)}}>\n'
        f"            <Text>+1</Text>\n"
        f"          </TouchableOpacity>\n"
        f'          <TouchableOpacity variant="secondary" onPress={{() => setCount(0)}}>\n'
        f"            <Text>Reset</Text>\n"
        f"          </TouchableOpacity>\n"
        f'          <TouchableOpacity variant="secondary" onPress={{() => NativeModules.System.goHome()}}>\n'
        f"            <Text>Home</Text>\n"
        f"          </TouchableOpacity>\n"
        f"        </View>\n"
        f"      </ScrollView>\n"
        f"    </SafeAreaView>\n"
        f"  );\n"
        f"}}\n\n"
        f"const styles = StyleSheet.create({{\n"
        f'  col: {{ flex: 1, gap: 8 }},\n'
        f'  hero: {{ height: 96, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 16 }},\n'
        f'  heroSub: {{ color: "muted", textAlign: "center" }},\n'
        f'  heroNum: {{ fontSize: 26, textAlign: "center", flex: 1, color: "accent" }},\n'
        f'  actions: {{ flexDirection: "row", gap: 8, height: 44 }},\n'
        f"}});\n"
    )
    (app_dir / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    (app_dir / "App.tsx").write_text(tsx_template, encoding="utf-8")
    (app_dir / "app.eapp").write_text(compile_tsx_to_eapp(tsx_template), encoding="utf-8")
    print(f"Created Tactile Slate React Native app in {app_dir} (App.tsx + app.eapp)")
    print(f"Hot-reload to board: python3 tools/esp32_app_sdk.py reload {app_id}  (or watch {app_id})")
    print(f"Next: python3 tools/esp32_app_sdk.py build {app_id}")
    return 0


def validate_index_sync(
    targets: list[Path],
    index_path: Path = INDEX_PATH,
    apps_dir: Path = APPS_DIR,
) -> list[str]:
    """Verify apps/index.json has 1:1 parity with app directories and manifests."""
    errors: list[str] = []
    if not index_path.is_file():
        return errors
    try:
        idx_data = json.loads(index_path.read_text(encoding="utf-8"))
    except Exception as exc:
        return [f"invalid {index_path.name} ({exc})"]

    seen_ids: set[str] = set()
    by_id: dict[str, dict] = {}
    for entry in idx_data.get("apps", []):
        eid = str(entry.get("id", ""))
        if eid in seen_ids:
            errors.append(f"{index_path.name} contains duplicate id '{eid}'")
        else:
            seen_ids.add(eid)
            by_id[eid] = entry
        ep = apps_dir / str(entry.get("entry", ""))
        if not ep.is_file():
            errors.append(
                f"{index_path.name} entry '{eid}' points to missing '{entry.get('entry')}'"
            )

    dir_map = {d.name: d for d in targets}
    for missing in sorted(set(dir_map) - set(by_id)):
        errors.append(f"apps/{missing} is not registered in {index_path.name}")
    for extra in sorted(set(by_id) - set(dir_map)):
        errors.append(f"{index_path.name} entry '{extra}' has no matching directory in apps/")

    for eid, entry in sorted(by_id.items()):
        app_dir = dir_map.get(eid)
        if not app_dir:
            continue
        mpath = app_dir / "manifest.json"
        if not mpath.is_file():
            continue
        try:
            manifest = json.loads(mpath.read_text(encoding="utf-8"))
        except Exception:
            continue
        for field in ("title", "version", "author", "category", "color", "description"):
            if field in manifest and manifest.get(field) != entry.get(field):
                errors.append(
                    f"{index_path.name} '{eid}.{field}' out of sync with manifest.json"
                )
        m_entry = manifest.get("entry")
        if m_entry is not None:
            norm_entry = f"{eid}/{m_entry}" if m_entry == "app.eapp" else m_entry
            if norm_entry != entry.get("entry"):
                errors.append(
                    f"{index_path.name} '{eid}.entry' out of sync with manifest.json"
                )
    return errors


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

    if args.target == "all":
        for idx_err in validate_index_sync(targets):
            total_errors += 1
            print(f"FAIL: {idx_err}", file=sys.stderr)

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


def _try_studio_mcp_reload(app_id: str, launch: bool, port: str | None) -> tuple[bool, str] | None:
    """If ESP32-OS PC Studio is running on 127.0.0.1:8765, hot-reload via its HTTP MCP bridge."""
    import urllib.request

    payload = json.dumps(
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "reload_app",
                "arguments": {
                    "app": app_id,
                    "build": False,
                    "launch": launch,
                    **({"port": port} if port and port != "auto" else {}),
                },
            },
        }
    ).encode("utf-8")
    req = urllib.request.Request(
        "http://127.0.0.1:8765/mcp",
        data=payload,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=20.0) as resp:
            data = json.loads(resp.read().decode("utf-8", errors="replace"))
        result = data.get("result", {})
        texts = [c.get("text", "") for c in result.get("content", []) if c.get("type") == "text"]
        is_err = bool(result.get("isError")) or "error" in data
        return (not is_err), ("\n".join(texts) or json.dumps(data))
    except Exception:
        return None


def _push_app_to_board(app_dir: Path, port: str, baud: int, run_after: bool) -> int:
    tsx_path = app_dir / "App.tsx"
    if tsx_path.is_file():
        compiled = compile_tsx_to_eapp(tsx_path.read_text(encoding="utf-8"), base_dir=app_dir)
        (app_dir / "app.eapp").write_text(compiled, encoding="utf-8")

    errs = validate_app_dir(app_dir)
    if errs:
        for e in errs:
            print(f"FAIL: {e}", file=sys.stderr)
        return 1

    # 1. Prefer ESP32-OS PC Studio's embedded HTTP MCP bridge when running (shares open serial port).
    studio_res = _try_studio_mcp_reload(app_dir.name, run_after, None if port == "auto" else port)
    if studio_res is not None:
        ok, msg = studio_res
        print(msg)
        return 0 if ok else 1

    # 2. Fallback to direct chunked USB serial protocol (`pkg push-begin` / `push-chunk` / `push-commit`).
    try:
        import serial  # type: ignore
    except ImportError:
        print("Error: pyserial is required for `push`/`reload`/`watch` (pip install pyserial)", file=sys.stderr)
        return 1

    manifest = json.loads((app_dir / "manifest.json").read_text(encoding="utf-8"))
    payload = (app_dir / "app.eapp").read_bytes()
    pkg_id = str(manifest["id"])[:24]
    title = str(manifest.get("title", pkg_id))[:24]
    color = str(manifest.get("color", "0x05BF"))

    def send_expect(s, cmd: str, expect: str, timeout_s: float = 3.0) -> str:
        s.reset_input_buffer()
        s.write((cmd + "\r\n").encode("utf-8"))
        buf = ""
        deadline = time.time() + timeout_s
        while time.time() < deadline:
            chunk = s.read(256)
            if chunk:
                buf += chunk.decode("utf-8", errors="replace")
                if expect in buf:
                    break
            else:
                time.sleep(0.01)
        return buf.strip()

    t0 = time.time()
    s = serial.Serial()
    s.port = port
    s.baudrate = baud
    s.timeout = 0.05
    s.dtr = False
    s.rts = False
    s.open()
    try:
        resp = send_expect(s, f"pkg push-begin {pkg_id} {color} {title}", "pkg: push-begin")
        if "OK" not in resp:
            print(f"FAIL (push-begin): {resp or '(no response)'}", file=sys.stderr)
            return 1
        chunks = 0
        for off in range(0, len(payload), 90):
            hx = payload[off : off + 90].hex()
            cresp = send_expect(s, f"pkg push-chunk {hx}", "pkg: chunk OK")
            if "chunk OK" not in cresp:
                print(f"FAIL (chunk {chunks}): {cresp or '(no response)'}", file=sys.stderr)
                return 1
            chunks += 1
        commit_cmd = "pkg push-commit" if run_after else "pkg push-commit no-run"
        final_resp = send_expect(s, commit_cmd, "pkg: reloaded", timeout_s=4.0)
        if "pkg: reloaded" not in final_resp:
            print(f"FAIL (commit): {final_resp or '(no response)'}", file=sys.stderr)
            return 1
        elapsed_ms = int((time.time() - t0) * 1000)
        print(f"RELOADED: '{pkg_id}' ({len(payload)} B, {chunks} chunks) in {elapsed_ms} ms")
    finally:
        s.close()
    return 0


def cmd_push(args: argparse.Namespace) -> int:
    return _push_app_to_board(APPS_DIR / args.id, args.port, args.baud, args.run)


def cmd_reload(args: argparse.Namespace) -> int:
    return _push_app_to_board(APPS_DIR / args.id, args.port, args.baud, not args.no_run)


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
    # Expand backtick template literals outside quotes into double-quoted "{var}" strings
    if "`" in e:
        tpl_out: list[str] = []
        quote: str | None = None
        i = 0
        en = len(e)
        while i < en:
            ch = e[i]
            if quote:
                tpl_out.append(ch)
                if ch == "\\" and i + 1 < en:
                    tpl_out.append(e[i + 1])
                    i += 2
                    continue
                if ch == quote:
                    quote = None
                i += 1
            elif ch in ('"', "'"):
                quote = ch
                tpl_out.append(ch)
                i += 1
            elif ch == "`":
                j = i + 1
                while j < en:
                    if e[j] == "\\" and j + 1 < en:
                        j += 2
                        continue
                    if e[j] == "`":
                        break
                    j += 1
                if j < en:
                    expanded = _expand_template_literal(e[i : j + 1], refs)
                    tpl_out.append('"' + expanded.replace('"', "'") + '"')
                    i = j + 1
                else:
                    tpl_out.append(ch)
                    i += 1
            else:
                tpl_out.append(ch)
                i += 1
        e = "".join(tpl_out)
    e = e.replace("===", "==").replace("!==", "!=")
    e = re.sub(r"\btrue\b", "1", e)
    e = re.sub(r"\bfalse\b", "0", e)
    # Strip whitespace outside of string literals
    out: list[str] = []
    quote = None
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
    """Split JS statements by ';' or newline at brace/paren/bracket-depth 0 (quote-aware)."""
    raw_stmts: list[str] = []
    cur: list[str] = []
    bdepth = 0
    pdepth = 0
    kdepth = 0
    quote: str | None = None
    i = 0
    n = len(raw_body)
    while i < n:
        ch = raw_body[i]
        if quote:
            cur.append(ch)
            if ch == "\\" and i + 1 < n:
                cur.append(raw_body[i + 1])
                i += 2
                continue
            if ch == quote:
                quote = None
            i += 1
            continue
        if ch in ('"', "'", "`"):
            quote = ch
            cur.append(ch)
        elif ch == "{":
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
        elif ch == "[":
            kdepth += 1
            cur.append(ch)
        elif ch == "]":
            kdepth = max(0, kdepth - 1)
            cur.append(ch)
        elif ch in (";", "\n") and bdepth == 0 and pdepth == 0 and kdepth == 0:
            seg = "".join(cur).strip()
            if seg:
                raw_stmts.append(seg)
            cur.clear()
        else:
            cur.append(ch)
        i += 1
    tail = "".join(cur).strip()
    if tail:
        raw_stmts.append(tail)
    # Merge multiline `do { ... }\nwhile (cond)`, `if (...) { ... }\nelse ...`, and `.method(...)` chains
    merged: list[str] = []
    for st in raw_stmts:
        if merged and re.match(r"^do\s*\{[\s\S]*\}$", merged[-1]) and re.match(r"^while\s*\(", st):
            merged[-1] = merged[-1] + " " + st
        elif merged and re.match(r"^if\s*\(", merged[-1]) and re.match(r"^else\b", st):
            merged[-1] = merged[-1] + " " + st
        elif merged and st.startswith("."):
            merged[-1] = merged[-1] + st
        else:
            merged.append(st)
    return merged


def _inject_for_continue_step(stmts: list[str], step: str) -> list[str]:
    """Ensure `continue` inside a lowered `for` loop executes the loop step before jumping."""
    if not step:
        return stmts
    out: list[str] = []
    for s in stmts:
        if s == "continue":
            out.append(step)
            out.append("continue")
        elif s.startswith("if ") and s.endswith(" then continue"):
            cond = s[3 : -len(" then continue")]
            out.append(f"if {cond} then {step}")
            out.append(s)
        else:
            out.append(s)
    return out


def _compile_js_stmt(
    stmt: str,
    setters: dict[str, str],
    refs: set[str] | None = None,
    reducers: dict[str, dict[str, str]] | None = None,
    const_arrays: dict[str, list] | None = None,
    named_handlers: dict[str, str] | None = None,
    depth: int = 0,
    param_handlers: dict[str, tuple[list[str], str]] | None = None,
) -> str:
    s = stmt.strip().rstrip(";")
    if not s or depth > 6:
        return ""
    if s in ("break", "continue"):
        return s

    def flatten_vm_stmts(compiled_list: list[str]) -> list[str]:
        """Split `;`-joined sub-statements (preserving `while ...;...;end` blocks intact)."""
        flat: list[str] = []
        for item in compiled_list:
            wdepth = 0
            buf: list[str] = []
            for part in item.split(";"):
                p = part.strip()
                if not p:
                    continue
                if p.startswith("while "):
                    wdepth += 1
                    buf.append(p)
                elif p == "end" and wdepth > 0:
                    wdepth -= 1
                    buf.append(p)
                    if wdepth == 0:
                        flat.append(";".join(buf))
                        buf.clear()
                elif wdepth > 0:
                    buf.append(p)
                else:
                    flat.append(p)
            if buf:
                flat.append(";".join(buf))
        return flat

    def compile_sub_block(raw_block: str) -> list[str]:
        res: list[str] = []
        for sub in _split_js_stmts(raw_block):
            c = _compile_js_stmt(
                sub, setters, refs, reducers, const_arrays, named_handlers, depth + 1, param_handlers
            )
            if c:
                res.append(c)
        return flatten_vm_stmts(res)

    # 1. `do { body } while (cond)`
    if re.match(r"^do\s*\{", s):
        brace_idx = s.find("{")
        blk = _extract_balanced_block(s, brace_idx, "{", "}")
        if blk:
            body_src, after = blk
            wm = re.match(r"^\s*while\s*\(", s[after:])
            if wm:
                cblk = _extract_balanced_block(s, after + wm.end() - 1, "(", ")")
                if cblk:
                    cond = _normalize_expr(cblk[0], refs)
                    sub_stmts = compile_sub_block(body_src)
                    if sub_stmts:
                        joined = ";".join(sub_stmts)
                        return f"{joined};while {cond};{joined};end"

    # 2. `while (cond) { body }` or `while (cond) stmt`
    wm = re.match(r"^while\s*\(", s)
    if wm:
        cblk = _extract_balanced_block(s, wm.end() - 1, "(", ")")
        if cblk:
            cond = _normalize_expr(cblk[0], refs)
            rest = s[cblk[1] :].strip()
            if rest.startswith("{"):
                bblk = _extract_balanced_block(rest, 0, "{", "}")
                body_src = bblk[0] if bblk else rest[1:-1]
            else:
                body_src = rest
            sub_stmts = compile_sub_block(body_src)
            if sub_stmts:
                return f"while {cond};{';'.join(sub_stmts)};end"

    # 3. `for (...) { body }` — handles both `for (const x of ARR)` and C-style `for (let i = 0; i < n; i++)`
    fm = re.match(r"^for\s*\(", s)
    if fm:
        hblk = _extract_balanced_block(s, fm.end() - 1, "(", ")")
        if hblk:
            header, after = hblk
            rest = s[after:].strip()
            if rest.startswith("{"):
                bblk = _extract_balanced_block(rest, 0, "{", "}")
                body_src = bblk[0] if bblk else rest[1:-1]
            else:
                body_src = rest
            # 3a. `for (const item of EXPR)` or `for (const { a, b } of EXPR)` (compile-time unroll)
            of_m = re.match(r"^(?:const|let|var)\s+(\{[^}]+\}|[A-Za-z_][A-Za-z0-9_]*)\s+of\s+([\s\S]+)$", header.strip())
            if of_m and const_arrays is not None:
                lhs, iter_expr = of_m.group(1).strip(), of_m.group(2).strip()
                items = _resolve_iterable_expr(iter_expr, const_arrays)
                if items is not None:
                    unrolled: list[str] = []
                    for idx, val in enumerate(items):
                        bindings: dict[str, object] = {}
                        if lhs.startswith("{") and isinstance(val, dict):
                            for entry in _split_top_level_commas(lhs[1:-1]):
                                k = entry.split("=")[0].split(":")[0].strip()
                                if k in val:
                                    bindings[k] = val[k]
                        else:
                            bindings[lhs] = val
                        sub_body = _subst_js_expr(body_src, bindings, None, idx)
                        unrolled.extend(compile_sub_block(sub_body))
                    return ";".join(unrolled)
            # 3b. C-style runtime `for (init; cond; step)` -> `init;while cond;body;step;end`
            hparts = header.split(";")
            if len(hparts) == 3:
                init_src, cond_src, step_src = (p.strip() for p in hparts)
                init_c = _compile_js_stmt(init_src, setters, refs, reducers, const_arrays, named_handlers, depth + 1, param_handlers) if init_src else ""
                cond_c = _normalize_expr(cond_src, refs) if cond_src else "1"
                step_c = _compile_js_stmt(step_src, setters, refs, reducers, const_arrays, named_handlers, depth + 1, param_handlers) if step_src else ""
                body_stmts = compile_sub_block(body_src)
                body_stmts = _inject_for_continue_step(body_stmts, step_c)
                seq: list[str] = []
                if init_c:
                    seq.append(init_c)
                seq.append(f"while {cond_c}")
                seq.extend(body_stmts)
                if step_c:
                    seq.append(step_c)
                seq.append("end")
                return ";".join(seq)

    # 4. `EXPR.forEach((item, idx) => { body })` (compile-time unroll)
    fe_m = re.search(r"\.forEach\s*\(", s)
    if fe_m and s.endswith(")") and const_arrays is not None:
        fblk = _extract_balanced_block(s, fe_m.end() - 1, "(", ")")
        if fblk and fblk[1] == len(s):
            iter_expr = s[: fe_m.start()].strip()
            items = _resolve_iterable_expr(iter_expr, const_arrays)
            cb_raw = fblk[0].strip()
            # Extract arrow callback without stripping `{ ... }` block body
            arrow_pos = -1
            pdepth = bdepth = kdepth = 0
            q: str | None = None
            for idx_c in range(len(cb_raw) - 1):
                c = cb_raw[idx_c]
                if q:
                    if c == q and (idx_c == 0 or cb_raw[idx_c - 1] != "\\"):
                        q = None
                    continue
                if c in ('"', "'", "`"):
                    q = c
                elif c == "(":
                    pdepth += 1
                elif c == ")":
                    pdepth = max(0, pdepth - 1)
                elif c == "{":
                    bdepth += 1
                elif c == "}":
                    bdepth = max(0, bdepth - 1)
                elif c == "[":
                    kdepth += 1
                elif c == "]":
                    kdepth = max(0, kdepth - 1)
                elif pdepth == 0 and bdepth == 0 and kdepth == 0 and cb_raw[idx_c : idx_c + 2] == "=>":
                    arrow_pos = idx_c
                    break
            if items is not None and arrow_pos > 0:
                lhs_p = _unwrap_parens(cb_raw[:arrow_pos].strip())
                rhs_p = cb_raw[arrow_pos + 2 :].strip()
                if rhs_p.startswith("{") and rhs_p.endswith("}"):
                    rblk = _extract_balanced_block(rhs_p, 0, "{", "}")
                    if rblk and rblk[1] == len(rhs_p):
                        rhs_p = rblk[0]
                params = _split_top_level_commas(lhs_p)
                if params:
                    first = params[0].strip()
                    idx_name: str | None = None
                    if len(params) >= 2:
                        cand = params[1].split(":")[0].split("=")[0].strip()
                        if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", cand) and cand != "_":
                            idx_name = cand
                    unrolled_fe: list[str] = []
                    for idx, val in enumerate(items):
                        bindings = {}
                        if first.startswith("{") and isinstance(val, dict):
                            for entry in _split_top_level_commas(first[1:-1]):
                                k = entry.split("=")[0].split(":")[0].strip()
                                if k in val:
                                    bindings[k] = val[k]
                        else:
                            ident = first.split(":")[0].split("=")[0].strip()
                            if ident != "_":
                                bindings[ident] = val
                        sub_body = _subst_js_expr(rhs_p, bindings, idx_name, idx)
                        unrolled_fe.extend(compile_sub_block(sub_body))
                    return ";".join(unrolled_fe)

    if s in ("Native.home()", "NativeModules.System.goHome()"):
        return "home"
    m = re.match(r'^(?:Native\.toast|Alert\.alert)\(\s*(?:"([^"]*)"|\'([^\']*)\'|(`[^`]*`)|([a-zA-Z0-9_]+))\s*\)$', s)
    if m:
        if m.group(1) is not None or m.group(2) is not None:
            return f"toast:{m.group(1) if m.group(1) is not None else m.group(2)}"
        if m.group(3) is not None:
            return f"toast:{_expand_template_literal(m.group(3), refs)}"
        return f"toast:{{{m.group(4)}}}"
    m = re.match(r"^(?:Native\.beep|NativeModules\.Audio\.beep)\(\s*(\d+)\s*,\s*(\d+)\s*\)$", s)
    if m:
        return f"beep:{m.group(1)}:{m.group(2)}"
    m = re.match(r'^NativeModules\.Audio\.speak\(\s*(?:"([^"]*)"|\'([^\']*)\'|(`[^`]*`))\s*\)$', s)
    if m:
        if m.group(3) is not None:
            return f"beep:say:{_expand_template_literal(m.group(3), refs)}"
        return f"beep:say:{m.group(1) if m.group(1) is not None else m.group(2)}"
    m = re.match(rf'^NativeModules\.Audio\.speakState\(\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"beep:say_state:{_arg_val(m, 1)}"
    m = re.match(r'^NativeModules\.Audio\.playWav\(\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"beep:wav:{m.group(1)}"
    m = re.match(rf'^NativeModules\.Audio\.playWavState\(\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"beep:wav_state:{_arg_val(m, 1)}"
    m = re.match(rf'^NativeModules\.Sys\.killTask\(\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"sys:kill:{_arg_val(m, 1)}"
    m = re.match(rf'^NativeModules\.Ble\.connect\(\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"ble:connect:{_arg_val(m, 1)}"
    m = re.match(r'^NativeModules\.Display\.setAccent\(\s*["\'](teal|blue|violet|green|amber)["\']\s*\)$', s)
    if m:
        return f"display:accent:{m.group(1)}"
    m = re.match(r'^NativeModules\.Led\.setRgb\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*\)$', s)
    if m:
        return f"led:rgb:{m.group(1)}:{m.group(2)}:{m.group(3)}"
    m = re.match(r'^NativeModules\.Led\.setPreset\(\s*["\'](warm|cool|red|green|blue|purple|off)["\']\s*\)$', s)
    if m:
        return f"led:preset:{m.group(1)}"
    m = re.match(r'^NativeModules\.Gpio\.(high|low|toggle|read|readAnalog)\(\s*(?:["\']([a-zA-Z0-9_]+)["\']|(\d+))\s*\)$', s)
    if m:
        op = "adc" if m.group(1) == "readAnalog" else m.group(1)
        arg = m.group(2) if m.group(2) is not None else m.group(3)
        return f"gpio:{op}:{arg}"
    m = re.match(r'^NativeModules\.Gpio\.setPwm\(\s*(?:["\']([a-zA-Z0-9_]+)["\']|(\d+))\s*,\s*([a-zA-Z0-9_]+)\s*\)$', s)
    if m:
        arg = m.group(1) if m.group(1) is not None else m.group(2)
        return f"gpio:pwm:{arg}:{m.group(3)}"
    m = re.match(r'^NativeModules\.I2c\.readReg\(\s*(?:["\']([a-zA-Z0-9_]+)["\']|(0x[0-9a-fA-F]+|\d+))\s*,\s*(0x[0-9a-fA-F]+|\d+)\s*\)$', s)
    if m:
        arg = m.group(1) if m.group(1) is not None else m.group(2)
        return f"i2c:read:{arg}:{m.group(3)}"
    m = re.match(r'^NativeModules\.I2c\.writeReg\(\s*(?:["\']([a-zA-Z0-9_]+)["\']|(0x[0-9a-fA-F]+|\d+))\s*,\s*(0x[0-9a-fA-F]+|\d+)\s*,\s*(0x[0-9a-fA-F]+|\d+)\s*\)$', s)
    if m:
        arg = m.group(1) if m.group(1) is not None else m.group(2)
        return f"i2c:write:{arg}:{m.group(3)}:{m.group(4)}"
    m = re.match(r'^NativeModules\.Locale\.setLang\(\s*["\'](en|vi|zh)["\']\s*\)$', s)
    if m:
        return f"locale:{m.group(1)}"
    m = re.match(
        r'^Notifications\.send\(\s*(?:"([^"]*)"|\'([^\']*)\'|(`[^`]*`))\s*,\s*(?:"([^"]*)"|\'([^\']*)\'|(`[^`]*`)|([a-zA-Z0-9_]+))\s*\)$',
        s,
    )
    if m:
        title_arg = (
            _expand_template_literal(m.group(3), refs)
            if m.group(3) is not None
            else (m.group(1) if m.group(1) is not None else m.group(2))
        )
        body_arg = (
            _expand_template_literal(m.group(6), refs)
            if m.group(6) is not None
            else next((g for g in (m.group(4), m.group(5), m.group(7)) if g is not None), "")
        )
        return f"notify:push:{title_arg}:{body_arg}"
    m = re.match(rf'^Notifications\.dismiss\(\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"notify:dismiss:{_arg_val(m, 1)}"
    m = re.match(r'^NativeModules\.Power\.setAutoLock\(\s*(\d+)\s*\)$', s)
    if m:
        return f"power:autolock:{m.group(1)}"
    m = re.match(r'^NativeModules\.Power\.setPin\(\s*(?:["\']([^"\']+)["\']|([a-zA-Z0-9_]+))\s*\)$', s)
    if m:
        pin_arg = m.group(1) if m.group(1) is not None else m.group(2)
        return f"power:pin:{pin_arg}"
    m = re.match(rf'^NativeModules\.Net\.connect\(\s*{_STR_OR_ID}\s*,\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"net:connect:{_arg_val(m, 1)}:{_arg_val(m, 3)}"
    # fetch(url).then(text => setResp(text)) or fetch(url).then(setResp) (supports `"..."`, `'...'`, `` `...` ``, or state id)
    m = re.match(
        rf'^fetch\(\s*{_STR_OR_TPL_OR_ID}\s*\)\.then\(\s*(?:\(?\s*[a-zA-Z0-9_]+\s*\)?\s*=>\s*([a-zA-Z0-9_]+)\([^)]*\)|([a-zA-Z0-9_]+))\s*\)$',
        s,
    )
    if m:
        url_arg = _arg_val_tpl(m, 1, refs)
        setter_fn = m.group(5) or m.group(6)
        target_var = setters.get(setter_fn, setter_fn)
        return f"net:fetch:{target_var}:{url_arg}"
    # fetch(url, "target") or NativeModules.Net.fetch(url, "target")
    m = re.match(
        rf'^(?:fetch|NativeModules\.Net\.fetch)\(\s*{_STR_OR_TPL_OR_ID}\s*,\s*["\']([^"\']+)["\']\s*\)$',
        s,
    )
    if m:
        url_arg = _arg_val_tpl(m, 1, refs)
        return f"net:fetch:{m.group(5)}:{url_arg}"
    # DateTime.setTime(h, m) / DateTime.setDate(y, m, d)
    m = re.match(r"^(?:DateTime|NativeModules\.Locale)\.setTime\(\s*(\d+)\s*,\s*(\d+)\s*\)$", s)
    if m:
        return f"locale:set_time:{m.group(1)}:{m.group(2)}"
    m = re.match(r"^(?:DateTime|NativeModules\.Locale)\.setAlarm\(\s*(\d+)\s*,\s*(\d+)\s*\)$", s)
    if m:
        return f"locale:alarm_set:{m.group(1)}:{m.group(2)}"
    m = re.match(r"^(?:DateTime|NativeModules\.Locale)\.setDate\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*\)$", s)
    if m:
        return f"locale:set_date:{m.group(1)}:{m.group(2)}:{m.group(3)}"
    m = re.match(r'^NativeModules\.App\.open\(\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"sys:app:{m.group(1)}"
    m = re.match(rf'^NativeModules\.Map\.(go|route)\(\s*{_STR_OR_TPL_OR_ID}\s*\)$', s)
    if m:
        return f"map:{m.group(1)}:{_arg_val_tpl(m, 2, refs)}"
    m = re.match(r'^NativeModules\.Map\.pan\(\s*["\'](north|south|east|west)["\']\s*\)$', s)
    if m:
        return f"map:{m.group(1)}"
    m = re.match(rf'^NativeModules\.Fs\.loadSd\(\s*{_STR_OR_ID}\s*,\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"fs:sd_load:{_arg_val(m, 1)}:{_arg_val(m, 3)}"
    m = re.match(rf'^NativeModules\.Fs\.importSd\(\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"fs:sd_import:{_arg_val(m, 1)}"
    m = re.match(rf'^NativeModules\.Fs\.installSd\(\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"fs:sd_install:{_arg_val(m, 1)}"
    m = re.match(
        rf'^NativeModules\.Fs\.(save|append|load)\(\s*{_STR_OR_TPL_OR_ID}\s*,\s*{_STR_OR_TPL_OR_ID}\s*\)$',
        s,
    )
    if m:
        return f"fs:{m.group(1)}:{_arg_val_tpl(m, 2, refs)}:{_arg_val_tpl(m, 6, refs)}"
    m = re.match(rf'^NativeModules\.Fs\.remove\(\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"fs:rm:{_arg_val(m, 1)}"
    rn_map = {
        "NativeModules.Camera.capture()": "cam:capture",
        "NativeModules.Camera.clear()": "cam:clear",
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
        "DateTime.snoozeAlarm()": "locale:alarm_snooze",
        "DateTime.dismissAlarm()": "locale:alarm_dismiss",
        "DateTime.testAlarm()": "locale:alarm_test",
        "DateTime.alarmHourUp()": "locale:alarm_h+",
        "DateTime.alarmHourDown()": "locale:alarm_h-",
        "DateTime.alarmMinUp()": "locale:alarm_m+",
        "DateTime.alarmMinDown()": "locale:alarm_m-",
        "DateTime.alarmMin1Up()": "locale:alarm_m1+",
        "DateTime.alarmMin1Down()": "locale:alarm_m1-",
        "NativeModules.Audio.volumeUp()": "beep:vol+",
        "NativeModules.Audio.volumeDown()": "beep:vol-",
        "NativeModules.Audio.toggleMute()": "beep:mute",
        "NativeModules.Audio.playAlarmVoice()": "beep:alarm_voice",
        "NativeModules.Audio.testMic()": "beep:mic",
        "NativeModules.Audio.echoTest()": "beep:echo",
        "NativeModules.Fs.mountSd()": "fs:mount_sd",
        "NativeModules.Led.on()": "led:on",
        "NativeModules.Led.off()": "led:off",
        "NativeModules.Led.toggle()": "led:toggle",
        "NativeModules.Gpio.allOff()": "gpio:all_off",
        "NativeModules.I2c.scan()": "i2c:scan",
        "NativeModules.Ble.toggle()": "ble:toggle",
        "NativeModules.Ble.scan()": "ble:scan",
        "NativeModules.Ble.toggleAdvertise()": "ble:adv",
        "NativeModules.Ble.disconnect()": "ble:disconnect",
        "NativeModules.Ble.probeInfo()": "ble:info",
        "NativeModules.Pkg.sync()": "pkg:sync",
        "NativeModules.Net.scan()": "net:scan",
        "NativeModules.Net.disconnect()": "net:disconnect",
        "NativeModules.Net.reconnect()": "net:reconnect",
        "NativeModules.Net.refresh()": "net:refresh",
        "NativeModules.Net.forget()": "net:forget",
        "NativeModules.Net.openWifi()": "net:wifi",
        "NativeModules.Net.openBle()": "net:ble",
        "NativeModules.Net.openStore()": "net:store",
        "NativeModules.Power.reboot()": "power:reboot",
        "NativeModules.Power.lock()": "power:lock",
        "NativeModules.Power.toggleBootLock()": "power:lock_toggle",
        "NativeModules.Power.cycleAutoLock()": "power:autolock_cycle",
        "NativeModules.Power.resetConfig()": "power:reset_cfg",
        "NativeModules.Power.togglePowerSave()": "power:save",
        "NativeModules.Power.sampleBattery()": "power:sample",
        "Notifications.clear()": "notify:clear",
        "Notifications.markRead()": "notify:mark_read",
        "Notifications.open()": "notify:open",
        "Notifications.toggleDnd()": "notify:dnd",
        "Notifications.speakLatest()": "notify:speak",
        "NativeModules.Sys.openTasks()": "sys:tasks",
        "NativeModules.Sys.openDashboard()": "sys:dashboard",
        "NativeModules.Sys.openSettings()": "sys:settings",
        "NativeModules.Sys.spawnCounter()": "sys:spawn",
        "NativeModules.Sys.reapTasks()": "sys:reap",
        "NativeModules.Sys.clearRecent()": "sys:clear_recent",
        "NativeModules.Sys.clearDmesg()": "sys:clear_dmesg",
        "NativeModules.Sys.saveDmesg()": "sys:save_dmesg",
        "NativeModules.Map.zoomIn()": "map:zoom_in",
        "NativeModules.Map.zoomOut()": "map:zoom_out",
        "NativeModules.Map.cycleLayer()": "map:layer",
        "NativeModules.Map.center()": "map:center",
        "NativeModules.Map.clearRoute()": "map:clear_route",
        "NativeModules.Map.refresh()": "map:refresh",
    }
    if s in rn_map:
        return rn_map[s]
    # Support `switch (expr) { case v1: ...; break; default: ...; }`
    sw_m = re.match(r"^switch\s*\(", s)
    if sw_m:
        eblk = _extract_balanced_block(s, sw_m.end() - 1, "(", ")")
        if eblk:
            sw_expr, after_e = eblk
            rest = s[after_e:].strip()
            if rest.startswith("{"):
                bblk = _extract_balanced_block(rest, 0, "{", "}")
                if bblk:
                    sw_body = bblk[0]
                    sw_var = f"_s{depth}"
                    br_var = f"_b{depth}"
                    # Parse `case <val>:` and `default:` sections
                    sections: list[tuple[list[str] | None, str]] = []
                    cur_labels: list[str] | None = None
                    cur_lines: list[str] = []
                    has_active = False
                    for raw_line in _split_js_stmts(sw_body):
                        line = raw_line.strip()
                        while True:
                            cm = re.match(r"^case\s+([^:]+):\s*([\s\S]*)$", line)
                            dm = re.match(r"^default\s*:\s*([\s\S]*)$", line) if not cm else None
                            if cm:
                                if has_active and cur_lines:
                                    sections.append((cur_labels, "\n".join(cur_lines)))
                                    cur_labels = None
                                    cur_lines = []
                                if cur_labels is None:
                                    cur_labels = []
                                cur_labels.append(_normalize_expr(cm.group(1), refs))
                                has_active = True
                                line = cm.group(2).strip()
                                continue
                            if dm:
                                if has_active and cur_lines:
                                    sections.append((cur_labels, "\n".join(cur_lines)))
                                    cur_lines = []
                                cur_labels = None
                                has_active = True
                                line = dm.group(1).strip()
                                continue
                            break
                        if has_active and line and line != "break":
                            cur_lines.append(line)
                    if has_active and cur_lines:
                        sections.append((cur_labels, "\n".join(cur_lines)))
                    if sections:
                        out_seq = [f"set {sw_var}={_normalize_expr(sw_expr, refs)}", f"set {br_var}=0"]
                        branch_id = 0
                        for labels, sec_body in sections:
                            sub_stmts = compile_sub_block(sec_body)
                            if not sub_stmts:
                                continue
                            if labels is not None:
                                branch_id += 1
                                for lbl in labels:
                                    out_seq.append(f"if {br_var}==0&&{sw_var}=={lbl} then set {br_var}={branch_id}")
                                for st in sub_stmts:
                                    out_seq.append(f"if {br_var}=={branch_id} then {st}")
                            else:
                                for st in sub_stmts:
                                    out_seq.append(f"if {br_var}==0 then {st}")
                        return ";".join(out_seq)

    # Support `if (cond) { ... } [else if (cond2) { ... }] [else { ... }]`
    if_m = re.match(r"^if\s*\(", s)
    if if_m:
        branches: list[tuple[str | None, str]] = []
        pos = 0
        sn = len(s)
        ok_chain = True
        while pos < sn:
            rem = s[pos:].lstrip()
            pos = sn - len(rem)
            if not branches:
                hm = re.match(r"^if\s*\(", s[pos:])
                if not hm:
                    ok_chain = False
                    break
                cblk = _extract_balanced_block(s, pos + hm.end() - 1, "(", ")")
                if not cblk:
                    ok_chain = False
                    break
                cond_s, pos = _normalize_expr(cblk[0], refs), cblk[1]
            else:
                em = re.match(r"^else\s+if\s*\(", s[pos:])
                if em:
                    cblk = _extract_balanced_block(s, pos + em.end() - 1, "(", ")")
                    if not cblk:
                        ok_chain = False
                        break
                    cond_s, pos = _normalize_expr(cblk[0], refs), cblk[1]
                else:
                    el_m = re.match(r"^else\b", s[pos:])
                    if not el_m:
                        ok_chain = False
                        break
                    cond_s = None
                    pos += el_m.end()
            rem = s[pos:].lstrip()
            pos = sn - len(rem)
            if pos < sn and s[pos] == "{":
                bblk = _extract_balanced_block(s, pos, "{", "}")
                if not bblk:
                    ok_chain = False
                    break
                body_s, pos = bblk[0], bblk[1]
            else:
                # Single-statement branch up to `else` or end
                el_pos = re.search(r"\belse\b", s[pos:])
                if el_pos:
                    body_s = s[pos : pos + el_pos.start()].strip()
                    pos += el_pos.start()
                else:
                    body_s = s[pos:].strip()
                    pos = sn
            branches.append((cond_s, body_s))
            if cond_s is None:
                break
        if ok_chain and branches:
            if len(branches) == 1 and branches[0][0] is not None:
                cond_s, body_s = branches[0]
                subs = compile_sub_block(body_s)
                if subs:
                    cond_vars = set(re.findall(r"[a-zA-Z_][a-zA-Z0-9_]*", cond_s))
                    mutated_early = False
                    for prev_sub in subs[:-1]:
                        for am in re.finditer(r"\bset\s+([a-zA-Z_][a-zA-Z0-9_]*)=", prev_sub):
                            if am.group(1) in cond_vars:
                                mutated_early = True
                                break
                        if mutated_early:
                            break
                    if mutated_early:
                        br_var = f"_b{depth}"
                        return ";".join(
                            [f"set {br_var}=0", f"if {cond_s} then set {br_var}=1"]
                            + [f"if {br_var}==1 then {sub}" for sub in subs]
                        )
                    return ";".join(f"if {cond_s} then {sub}" for sub in subs)
            else:
                br_var = f"_b{depth}"
                out_seq = [f"set {br_var}=0"]
                for b_idx, (cond_s, body_s) in enumerate(branches, start=1):
                    subs = compile_sub_block(body_s)
                    if cond_s is not None:
                        if b_idx == 1:
                            out_seq.append(f"if {cond_s} then set {br_var}=1")
                        elif "||" in cond_s:
                            tmp_c = f"_c{depth}"
                            out_seq.append(f"set {tmp_c}=0")
                            out_seq.append(f"if {cond_s} then set {tmp_c}=1")
                            out_seq.append(f"if {br_var}==0&&{tmp_c}==1 then set {br_var}={b_idx}")
                        else:
                            out_seq.append(f"if {br_var}==0&&{cond_s} then set {br_var}={b_idx}")
                        for sub in subs:
                            out_seq.append(f"if {br_var}=={b_idx} then {sub}")
                    else:
                        for sub in subs:
                            out_seq.append(f"if {br_var}==0 then {sub}")
                return ";".join(out_seq)
    m = re.match(r'^navigation\.navigate\(\s*["\']([^"\']+)["\']\s*\)$', s)
    if m:
        return f"nav:{m.group(1)}"
    if s == "navigation.goBack()":
        return "nav:back"
    m = re.match(rf'^NativeModules\.Pkg\.setRepo\(\s*{_STR_OR_ID}\s*,\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"pkg:repo:{_arg_val(m, 1)}:{_arg_val(m, 3)}"
    m = re.match(rf'^NativeModules\.Pkg\.setRepo\(\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"pkg:repo:{_arg_val(m, 1)}"
    m = re.match(rf'^NativeModules\.Pkg\.(install|remove|open)\(\s*{_STR_OR_ID}\s*\)$', s)
    if m:
        return f"pkg:{m.group(1)}:{_arg_val(m, 2)}"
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
    # Support useState setter (direct value, template literal, or functional updater `setX(prev => ...)` / `setX((p: T) => { return ...; })`)
    m = re.match(r"^([a-zA-Z0-9_]+)\(([\s\S]+)\)$", s)
    if m and m.group(1) in setters:
        var = setters[m.group(1)]
        arg = m.group(2).strip()
        fn_m = re.match(r"^\(?\s*([a-zA-Z0-9_]+)(?:\s*:\s*[^)]+)?\s*\)?\s*=>\s*([\s\S]+)$", arg)
        if fn_m:
            param, body_expr = fn_m.group(1), fn_m.group(2).strip()
            if body_expr.startswith("{") and body_expr.endswith("}"):
                ret_m = re.fullmatch(r"return\s+([\s\S]+?)\s*;?", body_expr[1:-1].strip())
                if ret_m:
                    body_expr = ret_m.group(1).strip()
            body_expr = re.sub(rf"\b{re.escape(param)}\b", var, body_expr)
            return f"set {var}={_normalize_expr(body_expr, refs)}"
        return f"set {var}={_normalize_expr(arg, refs)}"
    # Support calling local zero-arg or parameterized helper functions `fn(...)`
    m = re.match(r"^([a-zA-Z_][a-zA-Z0-9_]*)\(([\s\S]*)\)$", s)
    if m:
        fname, raw_args = m.group(1), m.group(2).strip()
        if not raw_args and named_handlers and fname in named_handlers:
            return ";".join(compile_sub_block(named_handlers[fname]))
        if param_handlers and fname in param_handlers:
            pnames, hbody = param_handlers[fname]
            call_args = _split_top_level_commas(raw_args) if raw_args else []
            if len(call_args) >= len(pnames):
                bindings: dict[str, object] = {}
                for pn, av in zip(pnames, call_args):
                    av_s = av.strip()
                    if len(av_s) >= 2 and av_s[0] == "`" and av_s[-1] == "`":
                        bindings[pn] = _expand_template_literal(av_s, refs)
                    else:
                        bindings[pn] = _parse_js_value(av_s)
                sub_body = _subst_call_args(hbody, bindings)
                return ";".join(compile_sub_block(sub_body))
    # Support local variable declarations & arithmetic shorthands inside functions/loops:
    # `let i = 0`, `i++`, `i--`, `sum += i`, `i = i + 1`
    m = re.match(r"^(?:let|var|const)\s+([a-zA-Z_][a-zA-Z0-9_]*)(?:\s*:\s*[^=]+)?\s*=\s*(.+)$", s)
    if m:
        return f"set {m.group(1)}={_normalize_expr(m.group(2), refs)}"
    m = re.match(r"^([a-zA-Z_][a-zA-Z0-9_]*)\s*\+\+$|^\+\+\s*([a-zA-Z_][a-zA-Z0-9_]*)$", s)
    if m:
        v = m.group(1) or m.group(2)
        return f"set {v}={v}+1"
    m = re.match(r"^([a-zA-Z_][a-zA-Z0-9_]*)\s*--$|^--\s*([a-zA-Z_][a-zA-Z0-9_]*)$", s)
    if m:
        v = m.group(1) or m.group(2)
        return f"set {v}={v}-1"
    m = re.match(r"^([a-zA-Z_][a-zA-Z0-9_]*)\s*(\+=|-=|\*=|/=|%=)\s*(.+)$", s)
    if m:
        v, op, rhs = m.group(1), m.group(2)[0], _normalize_expr(m.group(3), refs)
        rhs_wrapped = f"({rhs})" if any(c in rhs for c in "+-*/%") else rhs
        return f"set {v}={v}{op}{rhs_wrapped}"
    m = re.match(r"^([a-zA-Z_][a-zA-Z0-9_]*)\s*=\s*(.+)$", s)
    if m:
        return f"set {m.group(1)}={_normalize_expr(m.group(2), refs)}"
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


def _format_jsx_ternary(cond: str, t_br: str, f_br: str, refs: set[str] | None) -> str:
    """Compile a JSX inline ternary `{cond ? t : f}` for Mini-Fabric, keeping quotes on colons/nested `?`."""
    cond_n = _normalize_expr(cond, refs).replace('"', "'")

    def fmt_branch(expr: str) -> str:
        u = _unwrap_parens(expr)
        nested = _split_top_level_ternary(u)
        if nested:
            return _format_jsx_ternary(nested[0], nested[1], nested[2], refs)
        s = _strip_quotes(u)
        if s != u and (":" in s or "?" in s):
            q = "'" if '"' in s else '"'
            return f"{q}{s}{q}"
        return s

    return f"{cond_n}?{fmt_branch(t_br)}:{fmt_branch(f_br)}"


def _expand_template_literal(s: str, refs: set[str] | None = None) -> str:
    """Convert JS template literal `` `Hello ${name}` `` into ESP32-OS template `Hello {name}`."""
    s = s.strip()
    if len(s) >= 2 and s[0] == "`" and s[-1] == "`":
        inner = s[1:-1]
        out: list[str] = []
        i = 0
        n = len(inner)
        while i < n:
            idx = inner.find("${", i)
            if idx < 0:
                out.append(inner[i:])
                break
            out.append(inner[i:idx])
            blk = _extract_balanced_block(inner, idx + 1, "{", "}")
            if not blk:
                out.append(inner[idx:])
                break
            expr, end = blk
            expr_s = expr.strip()
            tern = _split_top_level_ternary(expr_s)
            if tern:
                out.append("{" + _format_jsx_ternary(tern[0], tern[1], tern[2], refs) + "}")
            elif (
                len(expr_s) >= 2
                and ((expr_s[0] == '"' and expr_s[-1] == '"') or (expr_s[0] == "'" and expr_s[-1] == "'"))
            ):
                out.append(_strip_quotes(expr_s))
            elif re.fullmatch(r"-?\d+", expr_s):
                out.append(expr_s)
            else:
                out.append("{" + expr_s + "}")
            i = end
        return "".join(out)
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
        m = re.match(r"([A-Za-z][A-Za-z0-9_.]*)(?=[\s/>])", jsx[i:])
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


def _skip_ts_generic(src: str, idx: int) -> int:
    """Skip optional `<T, ...>` generic argument list, ignoring `=>` arrows and strings."""
    n = len(src)
    while idx < n and src[idx].isspace():
        idx += 1
    if idx >= n or src[idx] != "<":
        return idx
    depth = 1
    i = idx + 1
    quote: str | None = None
    while i < n and depth > 0:
        ch = src[i]
        if quote:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == quote:
                quote = None
        elif ch in ('"', "'", "`"):
            quote = ch
        elif ch == "<":
            depth += 1
        elif ch == ">" and src[i - 1] != "=":
            depth -= 1
        i += 1
    return i if depth == 0 else idx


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
                    out.append(_expand_template_literal(s, refs))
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
                        out.append(f"{{{_format_jsx_ternary(cond, t_br, f_br, refs)}}}")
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
    "NativeView", "Switch", "ProgressBar", "Slider", "TextInput", "List", "FlatList",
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
            elif j < n and body[j] == "<":
                k = j
                bdepth = 0
                q: str | None = None
                while k < n:
                    c = body[k]
                    if q:
                        if c == "\\" and k + 1 < n:
                            k += 2
                            continue
                        if c == q:
                            q = None
                    elif c in ('"', "'", "`"):
                        q = c
                    elif c == "{":
                        bdepth += 1
                    elif c == "}":
                        bdepth = max(0, bdepth - 1)
                    elif c == ";" and bdepth == 0:
                        break
                    k += 1
                return body[j:k].strip()
        i += 1
    return None


def _extract_default_component_body(src: str) -> str:
    """Extract the body of `export default function ... { ... }` or `const App = () => ...; export default App;`."""
    m = re.search(r"export\s+default\s+function\s+[A-Za-z0-9_]*\s*\([^)]*\)\s*(?::\s*[^{]+)?\{", src)
    if m:
        blk = _extract_balanced_block(src, m.end() - 1, "{", "}")
        if blk:
            return blk[0]
    m_def = re.search(r"export\s+default\s+([A-Z][A-Za-z0-9_]*)\s*;?", src)
    if m_def:
        cname = re.escape(m_def.group(1))
        m_fn = re.search(rf"\bfunction\s+{cname}\s*\([^)]*\)\s*(?::\s*[^{{]+)?\{{", src)
        if m_fn:
            blk = _extract_balanced_block(src, m_fn.end() - 1, "{", "}")
            if blk:
                return blk[0]
        m_arr = re.search(rf"\bconst\s+{cname}\s*(?::\s*[^=]+)?=\s*\([^)]*\)\s*(?::\s*[^=]+)?=>\s*\{{", src)
        if m_arr:
            blk = _extract_balanced_block(src, m_arr.end() - 1, "{", "}")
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


class _JsExpr(str):
    """Unquoted JS expression preserved inside parsed const array/object literals (e.g. `styles.p1`)."""


def _split_top_level_commas(s: str) -> list[str]:
    """Split a comma-separated JS list/object/args string at depth 0."""
    parts: list[str] = []
    cur: list[str] = []
    pdepth = bdepth = kdepth = adepth = 0
    quote: str | None = None
    i = 0
    n = len(s)
    while i < n:
        ch = s[i]
        if quote:
            cur.append(ch)
            if ch == "\\" and i + 1 < n:
                cur.append(s[i + 1])
                i += 2
                continue
            if ch == quote:
                quote = None
            i += 1
            continue
        if ch in ('"', "'", "`"):
            quote = ch
            cur.append(ch)
        elif ch == "(":
            pdepth += 1
            cur.append(ch)
        elif ch == ")":
            pdepth = max(0, pdepth - 1)
            cur.append(ch)
        elif ch == "{":
            bdepth += 1
            cur.append(ch)
        elif ch == "}":
            bdepth = max(0, bdepth - 1)
            cur.append(ch)
        elif ch == "[":
            kdepth += 1
            cur.append(ch)
        elif ch == "]":
            kdepth = max(0, kdepth - 1)
            cur.append(ch)
        elif ch == "<" and i + 1 < n and (s[i + 1].isupper() or s[i + 1] == ">"):
            adepth += 1
            cur.append(ch)
        elif ch == ">" and adepth > 0 and (i == 0 or s[i - 1] != "="):
            adepth = max(0, adepth - 1)
            cur.append(ch)
        elif ch == "," and pdepth == 0 and bdepth == 0 and kdepth == 0 and adepth == 0:
            item = "".join(cur).strip()
            if item:
                parts.append(item)
            cur = []
        else:
            cur.append(ch)
        i += 1
    tail = "".join(cur).strip()
    if tail:
        parts.append(tail)
    return parts


def _parse_js_value(raw: str):
    """Parse a JS literal (string, number, bool, null, array, object, or unquoted expr like `styles.p1`)."""
    s = raw.strip()
    if not s:
        return None
    # Strip trailing `as const` / `as Type`
    s = re.sub(r"\s+as\s+[A-Za-z0-9_<>\[\]\s|&]+$", "", s).strip()
    if len(s) >= 2 and ((s[0] == '"' and s[-1] == '"') or (s[0] == "'" and s[-1] == "'")):
        inner = s[1:-1].replace('\\"', '"').replace("\\'", "'").replace("\\\\", "\\")
        return inner
    if s == "true":
        return True
    if s == "false":
        return False
    if s in ("null", "undefined"):
        return None
    if re.fullmatch(r"-?\d+", s):
        return int(s)
    if re.fullmatch(r"-?\d+\.\d+", s):
        return float(s)
    if s.startswith("[") and s.endswith("]"):
        blk = _extract_balanced_block(s, 0, "[", "]")
        if blk and blk[1] == len(s):
            return [_parse_js_value(p) for p in _split_top_level_commas(blk[0])]
    if s.startswith("{") and s.endswith("}"):
        blk = _extract_balanced_block(s, 0, "{", "}")
        if blk and blk[1] == len(s):
            obj: dict[str, object] = {}
            for entry in _split_top_level_commas(blk[0]):
                # Find first top-level `:`
                colon = -1
                q: str | None = None
                for idx, ch in enumerate(entry):
                    if q:
                        if ch == q:
                            q = None
                        continue
                    if ch in ('"', "'"):
                        q = ch
                    elif ch == ":":
                        colon = idx
                        break
                if colon > 0:
                    k = _strip_quotes(entry[:colon].strip())
                    v = _parse_js_value(entry[colon + 1 :])
                    obj[k] = v
            return obj
    return _JsExpr(s)


def _to_js_literal(val) -> str:
    """Serialize a parsed JS value back to JS literal text for prop expressions & nested loops."""
    if isinstance(val, _JsExpr):
        return str(val)
    if isinstance(val, bool):
        return "true" if val else "false"
    if val is None:
        return "null"
    if isinstance(val, (int, float)):
        return str(val)
    if isinstance(val, str):
        return json.dumps(val)
    if isinstance(val, list):
        return "[" + ", ".join(_to_js_literal(x) for x in val) + "]"
    if isinstance(val, dict):
        return "{" + ", ".join(f"{json.dumps(k)}: {_to_js_literal(v)}" for k, v in val.items()) + "}"
    return str(val)


def _to_jsx_text(val) -> str:
    """Render a parsed JS value as plain JSX text."""
    if isinstance(val, _JsExpr):
        return f"{{{val}}}"
    if isinstance(val, bool):
        return "true" if val else "false"
    if val is None:
        return ""
    return str(val)


def _collect_const_arrays(src: str) -> dict[str, list]:
    """Collect static `const ITEMS = [...]` declarations from module and component scope."""
    arrays: dict[str, list] = {}
    for m in re.finditer(r"\bconst\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?::\s*[^=]+)?=\s*\[", src):
        name = m.group(1)
        blk = _extract_balanced_block(src, m.end() - 1, "[", "]")
        if not blk:
            continue
        parsed = _parse_js_value("[" + blk[0] + "]")
        if isinstance(parsed, list):
            arrays[name] = parsed
    return arrays


def _parse_arrow_callback(raw: str) -> tuple[str, list[str], str | None, str] | None:
    """Parse `(item, idx) => body`, `item => body`, or `({ a, b }, idx) => body`.

    Returns `(kind, names, idx_name, body)` where:
      - kind == "ident": names = [item_name]
      - kind == "destruct": names = [prop1, prop2, ...]
    """
    s = _unwrap_parens(raw)
    # Find top-level `=>`
    pdepth = bdepth = kdepth = 0
    quote: str | None = None
    arrow_idx = -1
    i = 0
    n = len(s)
    while i < n - 1:
        ch = s[i]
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
        elif pdepth == 0 and bdepth == 0 and kdepth == 0 and s[i : i + 2] == "=>":
            arrow_idx = i
            break
        i += 1
    if arrow_idx < 0:
        return None
    lhs = s[:arrow_idx].strip()
    rhs = s[arrow_idx + 2 :].strip()
    # Unwrap `{ return (...); }`
    if rhs.startswith("{") and rhs.endswith("}"):
        blk = _extract_balanced_block(rhs, 0, "{", "}")
        if blk and blk[1] == len(rhs):
            inner_ret = _extract_top_level_return_jsx(blk[0])
            if inner_ret is not None:
                rhs = inner_ret.strip()
            else:
                rm = re.search(r"\breturn\s+([\s\S]+?);?\s*$", blk[0].strip())
                if rm:
                    rhs = rm.group(1).strip()
    rhs = _unwrap_parens(rhs)
    # Parse parameter list
    if lhs.startswith("(") and lhs.endswith(")"):
        blk = _extract_balanced_block(lhs, 0, "(", ")")
        if blk and blk[1] == len(lhs):
            lhs = blk[0].strip()
    params = _split_top_level_commas(lhs)
    if not params:
        return None
    first = params[0].strip()
    idx_name: str | None = None
    if len(params) >= 2:
        cand = params[1].split(":")[0].split("=")[0].strip()
        if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", cand) and cand != "_":
            idx_name = cand
    if first.startswith("{"):
        blk = _extract_balanced_block(first, 0, "{", "}")
        if not blk:
            return None
        dnames: list[str] = []
        for entry in _split_top_level_commas(blk[0]):
            k = entry.split("=")[0].split(":")[0].strip()
            if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", k):
                dnames.append(k)
        return ("destruct", dnames, idx_name, rhs)
    ident = first.split(":")[0].split("=")[0].strip()
    if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", ident):
        return None
    return ("ident", [ident], idx_name, rhs)


def _subst_call_args(body: str, bindings: dict[str, object]) -> str:
    """Substitute parameterized helper arguments quote-aware, including `${...}` inside template literals."""
    if not bindings:
        return body
    out: list[str] = []
    chunk: list[str] = []
    i = 0
    n = len(body)
    while i < n:
        ch = body[i]
        if ch in ('"', "'"):
            if chunk:
                out.append(_subst_js_expr("".join(chunk), bindings, None, 0))
                chunk.clear()
            j = i + 1
            while j < n:
                if body[j] == "\\" and j + 1 < n:
                    j += 2
                    continue
                if body[j] == ch:
                    j += 1
                    break
                j += 1
            out.append(body[i:j])
            i = j
        elif ch == "`":
            if chunk:
                out.append(_subst_js_expr("".join(chunk), bindings, None, 0))
                chunk.clear()
            j = i + 1
            while j < n:
                if body[j] == "\\" and j + 1 < n:
                    j += 2
                    continue
                if body[j] == "`":
                    break
                j += 1
            if j < n:
                tpl_inner = body[i + 1 : j]
                tpl_sub = re.sub(
                    r"\$\{([^}]+)\}",
                    lambda m: "${" + _subst_js_expr(m.group(1), bindings, None, 0) + "}",
                    tpl_inner,
                )
                out.append("`" + tpl_sub + "`")
                i = j + 1
            else:
                out.append(ch)
                i += 1
        else:
            chunk.append(ch)
            i += 1
    if chunk:
        out.append(_subst_js_expr("".join(chunk), bindings, None, 0))
    return "".join(out)


def _subst_js_expr(expr: str, bindings: dict[str, object], idx_name: str | None, idx_val: int) -> str:
    """Substitute loop variables inside a JS expression (props, onPress, nested .map() targets)."""
    out = expr
    if idx_name:
        out = re.sub(
            rf"\b{re.escape(idx_name)}\s*\+\s*(\d+)\b",
            lambda m: str(idx_val + int(m.group(1))),
            out,
        )
        out = re.sub(rf"(?<![.\w]){re.escape(idx_name)}\b", str(idx_val), out)
    # Substitute `name.prop` first, then bare `name`
    for name, val in bindings.items():
        if isinstance(val, dict):
            def _repl_prop(m: re.Match, d=val) -> str:
                prop = m.group(1)
                if prop in d:
                    return _to_js_literal(d[prop])
                return m.group(0)

            out = re.sub(rf"(?<![.\w]){re.escape(name)}\.([A-Za-z_][A-Za-z0-9_]*)\b", _repl_prop, out)
        # Bare identifier (avoid matching after `.` or before object key `:` / single-`=` assignment, while allowing `==`/`===`)
        lit = _to_js_literal(val)
        out = re.sub(rf"(?<![.\w]){re.escape(name)}(?!\s*(?::|=(?!=)))(?![A-Za-z0-9_])", lambda _m, r=lit: r, out)
    return out


def _subst_template_text(tpl: str, bindings: dict[str, object], idx_name: str | None, idx_val: int) -> str:
    """Substitute `${...}` placeholders inside a template literal using plain text formatting."""
    def _repl(m: re.Match) -> str:
        inner = m.group(1).strip()
        if idx_name:
            am = re.fullmatch(rf"{re.escape(idx_name)}\s*\+\s*(\d+)", inner)
            if am:
                return str(idx_val + int(am.group(1)))
            if inner == idx_name:
                return str(idx_val)
        for name, val in bindings.items():
            if inner == name:
                return _to_jsx_text(val)
            if isinstance(val, dict) and inner.startswith(name + "."):
                prop = inner[len(name) + 1 :]
                if prop in val:
                    return _to_jsx_text(val[prop])
        return m.group(0)

    return re.sub(r"\$\{([^}]+)\}", _repl, tpl)


def _subst_loop_vars(
    tpl: str,
    kind: str,
    names: list[str],
    item_val,
    idx_name: str | None,
    idx_val: int,
) -> str:
    """Substitute loop item & index bindings across JSX tags, props, and text children."""
    bindings: dict[str, object] = {}
    if kind == "ident":
        if names[0] != "_":
            bindings[names[0]] = item_val
    elif kind == "destruct" and isinstance(item_val, dict):
        for k in names:
            if k in item_val:
                bindings[k] = item_val[k]

    out: list[str] = []
    i = 0
    n = len(tpl)
    while i < n:
        ch = tpl[i]
        # Inside a JSX tag `<Tag ...>`
        if ch == "<" and i + 1 < n and (tpl[i + 1].isupper() or tpl[i + 1] in ("/", ">")):
            j = i + 1
            bdepth = 0
            quote: str | None = None
            while j < n:
                c = tpl[j]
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
            tag_str = tpl[i:j]
            if not tag_str.startswith("</") and tag_str not in ("<>", "</>"):
                # Rewrite `{expr}` inside tag props and drop `key={...}` / `key="..."`
                tag_out: list[str] = []
                k = 0
                tn = len(tag_str)
                while k < tn:
                    km = re.match(r"\s+key\s*=\s*", tag_str[k:])
                    if km:
                        k += km.end()
                        if k < tn and tag_str[k] == "{":
                            blk = _extract_balanced_block(tag_str, k, "{", "}")
                            k = blk[1] if blk else k + 1
                            continue
                        if k < tn and tag_str[k] in ('"', "'"):
                            q = tag_str[k]
                            k += 1
                            while k < tn and tag_str[k] != q:
                                k += 1
                            k = min(tn, k + 1)
                            continue
                    if tag_str[k] == "{":
                        blk = _extract_balanced_block(tag_str, k, "{", "}")
                        if blk:
                            inner, after = blk
                            inner_s = inner.strip()
                            if inner_s.startswith("`") and inner_s.endswith("`"):
                                sub_t = _subst_template_text(inner_s[1:-1], bindings, idx_name, idx_val)
                                tag_out.append("{`" + sub_t + "`}")
                            else:
                                sub_e = _subst_js_expr(inner, bindings, idx_name, idx_val)
                                # If a prop `{item.foo}` became a plain string literal `"bar"`, emit `"bar"` cleanly
                                if (
                                    tag_out
                                    and tag_out[-1].endswith("=")
                                    and len(sub_e.strip()) >= 2
                                    and sub_e.strip()[0] == '"'
                                    and sub_e.strip()[-1] == '"'
                                ):
                                    tag_out.append(sub_e.strip())
                                else:
                                    tag_out.append("{" + sub_e + "}")
                            k = after
                            continue
                    tag_out.append(tag_str[k])
                    k += 1
                out.append("".join(tag_out))
            else:
                out.append(tag_str)
            i = j
            continue

        # JSX expression `{...}` in children/text
        if ch == "{":
            blk = _extract_balanced_block(tpl, i, "{", "}")
            if blk:
                inner, after = blk
                expr = inner.strip()
                # Template literal `{`...`}`
                if expr.startswith("`") and expr.endswith("`"):
                    sub_t = _subst_template_text(expr[1:-1], bindings, idx_name, idx_val)
                    out.append("{`" + sub_t + "`}")
                    i = after
                    continue
                # Direct index `{idx}` or `{idx + 1}`
                if idx_name:
                    am = re.fullmatch(rf"{re.escape(idx_name)}\s*\+\s*(\d+)", expr)
                    if am:
                        out.append(str(idx_val + int(am.group(1))))
                        i = after
                        continue
                    if expr == idx_name:
                        out.append(str(idx_val))
                        i = after
                        continue
                # Direct `{item}` or `{item.prop}`
                matched_direct = False
                for name, val in bindings.items():
                    if expr == name:
                        out.append(_to_jsx_text(val))
                        matched_direct = True
                        break
                    if isinstance(val, dict) and expr.startswith(name + "."):
                        prop = expr[len(name) + 1 :]
                        if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", prop) and prop in val:
                            out.append(_to_jsx_text(val[prop]))
                            matched_direct = True
                            break
                if matched_direct:
                    i = after
                    continue
                # Compound JSX expression: preserve JSX-text context inside nested conditionals & loops
                and_split = _split_top_level_jsx_and(expr)
                if and_split:
                    cond_part, jsx_part = and_split
                    sub_cond = _subst_js_expr(cond_part, bindings, idx_name, idx_val)
                    sub_jsx = _subst_loop_vars(jsx_part, kind, names, item_val, idx_name, idx_val)
                    out.append("{" + sub_cond + " && (" + sub_jsx + ")}")
                    i = after
                    continue
                tern_split = _split_top_level_ternary(expr)
                if tern_split:
                    cond_part, t_part, f_part = tern_split
                    sub_cond = _subst_js_expr(cond_part, bindings, idx_name, idx_val)
                    sub_t = (
                        "(" + _subst_loop_vars(_unwrap_parens(t_part), kind, names, item_val, idx_name, idx_val) + ")"
                        if re.match(r"^<(?:[A-Z]|>)", _unwrap_parens(t_part))
                        else _subst_js_expr(t_part, bindings, idx_name, idx_val)
                    )
                    sub_f = (
                        "(" + _subst_loop_vars(_unwrap_parens(f_part), kind, names, item_val, idx_name, idx_val) + ")"
                        if re.match(r"^<(?:[A-Z]|>)", _unwrap_parens(f_part))
                        else _subst_js_expr(f_part, bindings, idx_name, idx_val)
                    )
                    out.append("{" + sub_cond + " ? " + sub_t + " : " + sub_f + "}")
                    i = after
                    continue
                # Nested `.map(...)` / `.flatMap(...)` inside `{...}`: substitute JS target & recurse on callback body
                nested_m = re.search(r"\.(?:map|flatMap)\s*\(", expr)
                if nested_m and expr.endswith(")"):
                    nblk = _extract_balanced_block(expr, nested_m.end() - 1, "(", ")")
                    if nblk and nblk[1] == len(expr):
                        target_part = _subst_js_expr(expr[: nested_m.start()], bindings, idx_name, idx_val)
                        method_tok = expr[nested_m.start() : nested_m.end()]
                        inner_cb = nblk[0]
                        # Find top-level `=>` in inner callback so inner params stay untouched while body gets JSX-aware subst
                        icb = _parse_arrow_callback(inner_cb)
                        if icb:
                            # Substitute only outer bindings that aren't shadowed by inner callback params
                            inner_shadow = set(icb[1]) | ({icb[2]} if icb[2] else set())
                            outer_kind = kind
                            outer_names = [nm for nm in names if nm not in inner_shadow]
                            outer_idx = idx_name if idx_name not in inner_shadow else None
                            arrow_pos = inner_cb.find("=>")
                            if arrow_pos > 0 and (outer_names or outer_idx):
                                inner_lhs = inner_cb[: arrow_pos + 2]
                                inner_rhs = inner_cb[arrow_pos + 2 :]
                                sub_rhs = _subst_loop_vars(
                                    inner_rhs,
                                    outer_kind if outer_names else "ident",
                                    outer_names if outer_names else ["_"],
                                    item_val,
                                    outer_idx,
                                    idx_val,
                                )
                                out.append("{" + target_part + method_tok + inner_lhs + sub_rhs + ")}")
                                i = after
                                continue
                sub_e = _subst_js_expr(inner, bindings, idx_name, idx_val)
                out.append("{" + sub_e + "}")
                i = after
                continue

        out.append(ch)
        i += 1
    return "".join(out)


def _eval_static_pred(expr: str) -> bool:
    """Safely evaluate a compile-time JS boolean predicate after loop-variable substitution."""
    s = _unwrap_parens(expr)
    if not s:
        return False
    # Split top-level `||`
    for op in ("||", "&&"):
        pdepth = 0
        quote: str | None = None
        i = 0
        n = len(s)
        while i < n - 1:
            c = s[i]
            if quote:
                if c == quote and (i == 0 or s[i - 1] != "\\"):
                    quote = None
                i += 1
                continue
            if c in ('"', "'"):
                quote = c
            elif c == "(":
                pdepth += 1
            elif c == ")":
                pdepth = max(0, pdepth - 1)
            elif pdepth == 0 and s[i : i + 2] == op:
                lhs = _eval_static_pred(s[:i])
                rhs = _eval_static_pred(s[i + 2 :])
                return (lhs or rhs) if op == "||" else (lhs and rhs)
            i += 1
    if s.startswith("!") and not s.startswith("!="):
        return not _eval_static_pred(s[1:])
    for op in ("===", "!==", "==", "!=", ">=", "<=", ">", "<"):
        idx = s.find(op)
        if idx > 0:
            lv = _parse_js_value(s[:idx])
            rv = _parse_js_value(s[idx + len(op) :])
            if op in ("===", "=="):
                return lv == rv
            if op in ("!==", "!="):
                return lv != rv
            try:
                if op == ">=":
                    return lv >= rv
                if op == "<=":
                    return lv <= rv
                if op == ">":
                    return lv > rv
                if op == "<":
                    return lv < rv
            except TypeError:
                return False
    val = _parse_js_value(s)
    return bool(val)


def _resolve_iterable_expr(expr: str, const_arrays: dict[str, list]) -> list | None:
    """Resolve `ITEMS`, `[...]`, and chained `.flatMap()`, `.filter()`, `.slice()`, `.reverse()` to a Python list."""
    s = _unwrap_parens(expr)
    if s in const_arrays:
        return const_arrays[s]
    if s.startswith("[") and s.endswith("]"):
        parsed = _parse_js_value(s)
        if isinstance(parsed, list):
            return parsed
    # Peel outermost trailing `.method(args)` call from right-to-left so arbitrary chains compose
    if s.endswith(")"):
        depth = 0
        quote: str | None = None
        open_p = -1
        for pos in range(len(s) - 1, -1, -1):
            c = s[pos]
            if quote:
                if c == quote and (pos == 0 or s[pos - 1] != "\\"):
                    quote = None
                continue
            if c in ('"', "'", "`"):
                quote = c
            elif c == ")":
                depth += 1
            elif c == "(":
                depth -= 1
                if depth == 0:
                    open_p = pos
                    break
        if open_p > 0:
            prefix = s[:open_p].rstrip()
            arg_src = s[open_p + 1 : -1].strip()
            for method in (".flatMap", ".filter", ".slice", ".reverse"):
                if prefix.endswith(method):
                    base_list = _resolve_iterable_expr(prefix[: -len(method)].strip(), const_arrays)
                    if base_list is None:
                        return None
                    if method == ".reverse":
                        return list(reversed(base_list))
                    if method == ".slice":
                        sargs = _split_top_level_commas(arg_src) if arg_src else []
                        start = int(sargs[0]) if len(sargs) >= 1 and re.fullmatch(r"-?\d+", sargs[0]) else None
                        end = int(sargs[1]) if len(sargs) >= 2 and re.fullmatch(r"-?\d+", sargs[1]) else None
                        return base_list[start:end]
                    cb = _parse_arrow_callback(arg_src)
                    if cb is None:
                        return None
                    kind, names, idx_name, body = cb
                    if method == ".filter":
                        kept: list = []
                        for idx, val in enumerate(base_list):
                            bindings: dict[str, object] = {}
                            if kind == "ident" and names[0] != "_":
                                bindings[names[0]] = val
                            elif kind == "destruct" and isinstance(val, dict):
                                for k in names:
                                    if k in val:
                                        bindings[k] = val[k]
                            sub_pred = _subst_js_expr(body, bindings, idx_name, idx)
                            if _eval_static_pred(sub_pred):
                                kept.append(val)
                        return kept
                    # `.flatMap(cb)`
                    flat: list = []
                    for idx, val in enumerate(base_list):
                        bindings = {}
                        if kind == "ident" and names[0] != "_":
                            bindings[names[0]] = val
                        elif kind == "destruct" and isinstance(val, dict):
                            for k in names:
                                if k in val:
                                    bindings[k] = val[k]
                        proj = body.strip()
                        res = None
                        if proj in bindings:
                            res = bindings[proj]
                        elif "." in proj:
                            root, prop = proj.split(".", 1)
                            if root in bindings and isinstance(bindings[root], dict) and prop in bindings[root]:
                                res = bindings[root][prop]
                        if res is None:
                            sub = _subst_js_expr(proj, bindings, idx_name, idx)
                            res = _parse_js_value(sub)
                        if isinstance(res, list):
                            flat.extend(res)
                        elif res is not None:
                            flat.append(res)
                    return flat
    return None


def _expand_loop_expr(expr: str, const_arrays: dict[str, list]) -> str | None:
    """Expand a single JSX expression `{...}` if it is `.map(...)`, `.flatMap(...)`, or `Array.from(...)`."""
    s = _unwrap_parens(expr)

    # 1. Array.from({ length: N }, (_, i) => (...))
    if s.startswith("Array.from"):
        pm = re.match(r"^Array\.from\s*\(", s)
        if pm:
            blk = _extract_balanced_block(s, pm.end() - 1, "(", ")")
            if blk and blk[1] == len(s):
                args = _split_top_level_commas(blk[0])
                if len(args) >= 2:
                    len_m = re.search(r"length\s*:\s*([A-Za-z0-9_.]+)", args[0])
                    count: int | None = None
                    if len_m:
                        tok = len_m.group(1)
                        if tok.isdigit():
                            count = int(tok)
                        elif tok.endswith(".length"):
                            arr_name = tok[:-7]
                            if arr_name in const_arrays:
                                count = len(const_arrays[arr_name])
                    cb = _parse_arrow_callback(args[1])
                    if count is not None and cb is not None:
                        kind, names, idx_name, body = cb
                        eff_idx = idx_name or (names[0] if kind == "ident" and names[0] != "_" else None)
                        pieces = [
                            _subst_loop_vars(body, kind, names, i, eff_idx, i)
                            for i in range(max(0, count))
                        ]
                        return "\n".join(pieces)

    # 2. `<iterable>.map(cb)` or `<iterable>.flatMap(cb)` (find outermost trailing `.map(` / `.flatMap(`)
    # Walk backwards from trailing `)` to find matching `(`
    if s.endswith(")"):
        # Find the matching `(` for the final `)`
        depth = 0
        quote: str | None = None
        open_p = -1
        for pos in range(len(s) - 1, -1, -1):
            c = s[pos]
            if quote:
                if c == quote and (pos == 0 or s[pos - 1] != "\\"):
                    quote = None
                continue
            if c in ('"', "'", "`"):
                quote = c
            elif c == ")":
                depth += 1
            elif c == "(":
                depth -= 1
                if depth == 0:
                    open_p = pos
                    break
        if open_p > 0:
            prefix = s[:open_p].rstrip()
            cb_src = s[open_p + 1 : -1].strip()
            method: str | None = None
            target_expr = ""
            if prefix.endswith(".map"):
                method = "map"
                target_expr = prefix[:-4].strip()
            elif prefix.endswith(".flatMap"):
                method = "flatMap"
                target_expr = prefix[:-8].strip()
            if method:
                items = _resolve_iterable_expr(target_expr, const_arrays)
                cb = _parse_arrow_callback(cb_src)
                if items is not None and cb is not None:
                    kind, names, idx_name, body = cb
                    pieces: list[str] = []
                    for idx, val in enumerate(items):
                        if method == "flatMap":
                            b = body.strip()
                            if b.startswith("[") and b.endswith("]"):
                                ablk = _extract_balanced_block(b, 0, "[", "]")
                                if ablk and ablk[1] == len(b):
                                    for el in _split_top_level_commas(ablk[0]):
                                        pieces.append(_subst_loop_vars(el, kind, names, val, idx_name, idx))
                                    continue
                            # Nested `.map(...)` / `.flatMap(...)` returned directly from flatMap
                            if not b.startswith("<"):
                                sub_b = _subst_loop_vars("{" + b + "}", kind, names, val, idx_name, idx)
                                pieces.append(sub_b)
                                continue
                        pieces.append(_subst_loop_vars(body, kind, names, val, idx_name, idx))
                    return "\n".join(pieces)
    return None


def _expand_jsx_loops(jsx: str, const_arrays: dict[str, list]) -> str:
    """Compile-time expansion for `.map()`, `.flatMap()`, `Array.from()`, and `<FlatList data={...} />`."""
    for _ in range(4):
        changed = False
        out: list[str] = []
        i = 0
        n = len(jsx)
        while i < n:
            ch = jsx[i]
            # Handle `<FlatList data={...} renderItem={...} />` (keep `<FlatList source="..." />` untouched)
            if ch == "<" and jsx[i : i + 9] == "<FlatList" and (i + 9 >= n or not jsx[i + 9].isalnum()):
                j = i + 9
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
                    raw_props = jsx[i + 9 : j]
                    self_close = raw_props.rstrip().endswith("/")
                    if self_close:
                        raw_props = raw_props.rstrip()[:-1]
                    props = _parse_jsx_props(raw_props)
                    if "data" in props and "renderItem" in props:
                        items = _resolve_iterable_expr(props["data"], const_arrays)
                        cb = _parse_arrow_callback(props["renderItem"])
                        if items is not None and cb is not None:
                            kind, names, idx_name, body = cb
                            pieces: list[str] = []
                            for idx, val in enumerate(items):
                                if kind == "destruct":
                                    # Standard RN: `({ item, index }) => (...)`
                                    item_var = "item" if "item" in names else (names[0] if names else "item")
                                    eff_idx = "index" if "index" in names else idx_name
                                    pieces.append(_subst_loop_vars(body, "ident", [item_var], val, eff_idx, idx))
                                else:
                                    # `info => ...` where `info = { item: val, index: idx }`
                                    pieces.append(
                                        _subst_loop_vars(body, "ident", names, {"item": val, "index": idx}, idx_name, idx)
                                    )
                            expanded = "\n".join(pieces)
                            if "style" in props:
                                expanded = f"<ScrollView style={{{props['style']}}}>\n{expanded}\n</ScrollView>"
                            out.append(expanded)
                            after = j + 1
                            if not self_close:
                                cend = jsx.find("</FlatList>", after)
                                if cend >= 0:
                                    after = cend + len("</FlatList>")
                            i = after
                            changed = True
                            continue
                # Not a static data FlatList (e.g. `<FlatList source="wifi_aps" />`), emit verbatim
                out.append(jsx[i : j + 1])
                i = j + 1
                continue

            # Skip other JSX tags verbatim
            if ch == "<" and i + 1 < n and (jsx[i + 1].isupper() or jsx[i + 1] in ("/", ">")):
                j = i + 1
                bdepth = 0
                quote = None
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
                    expanded = _expand_loop_expr(inner, const_arrays)
                    if expanded is not None:
                        out.append(expanded)
                        i = after
                        changed = True
                        continue

            out.append(ch)
            i += 1
        jsx = "".join(out)
        if not changed:
            break
    return jsx


def _inline_local_ts_imports(tsx_source: str, base_dir: Path | None) -> str:
    """Inline relative local `.ts`/`.tsx` modules (e.g. `import { useBearStore } from './store'`)."""
    if base_dir is None:
        return tsx_source
    chunks: list[str] = []
    seen: set[Path] = set()
    for m in re.finditer(r'^\s*import\s+[\s\S]*?\s+from\s+["\'](\./[^"\']+)["\']\s*;?', tsx_source, re.MULTILINE):
        rel = m.group(1)
        cand_paths = [
            base_dir / rel,
            base_dir / f"{rel}.ts",
            base_dir / f"{rel}.tsx",
            base_dir / rel / "index.ts",
        ]
        for cp in cand_paths:
            if cp.is_file():
                resolved = cp.resolve()
                if resolved not in seen:
                    seen.add(resolved)
                    mod_src = _strip_ts_comments(cp.read_text(encoding="utf-8"))
                    mod_src = re.sub(r"\bexport\s+(?=(?:const|let|var|function|type|interface)\b)", "", mod_src)
                    chunks.append(mod_src)
                break
    if not chunks:
        return tsx_source
    return "\n".join(chunks) + "\n" + tsx_source


def _subst_ident_safe(src: str, ident: str, repl: str) -> str:
    """Replace standalone identifier `ident` with `repl`, skipping string literals and `.prop` accesses."""
    if ident == repl:
        return src
    pat = re.compile(rf'(?:"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\'|(?<![.\w$]){re.escape(ident)}\b)')
    return pat.sub(lambda m: m.group(0) if m.group(0)[0] in ('"', "'") else repl, src)


def _norm_state_init_literal(init: str) -> str:
    init = init.strip()
    if init == "true":
        return "1"
    if init == "false":
        return "0"
    if len(init) >= 2 and init[0] == "'" and init[-1] == "'":
        return f'"{init[1:-1]}"'
    if len(init) >= 2 and init[0] == "`" and init[-1] == "`":
        return '"' + _expand_template_literal(init).replace('"', "'") + '"'
    return init


def _split_first_top_level_colon(entry: str) -> tuple[str, str] | None:
    depth_p = depth_b = depth_k = 0
    quote: str | None = None
    i = 0
    while i < len(entry):
        ch = entry[i]
        if quote:
            if ch == "\\" and i + 1 < len(entry):
                i += 2
                continue
            if ch == quote:
                quote = None
        elif ch in ('"', "'", "`"):
            quote = ch
        elif ch == "(":
            depth_p += 1
        elif ch == ")":
            depth_p = max(0, depth_p - 1)
        elif ch == "{":
            depth_b += 1
        elif ch == "}":
            depth_b = max(0, depth_b - 1)
        elif ch == "[":
            depth_k += 1
        elif ch == "]":
            depth_k = max(0, depth_k - 1)
        elif ch == ":" and depth_p == 0 and depth_b == 0 and depth_k == 0:
            return entry[:i].strip(), entry[i + 1 :].strip()
        i += 1
    return None


def _extract_object_body_from_expr(expr: str) -> str | None:
    s = _unwrap_parens(expr.strip())
    if s.startswith("{") and s.endswith("}"):
        return s[1:-1].strip()
    return None


def _parse_zustand_stores(src: str) -> dict[str, dict]:
    """Parse Zustand `create(...)`, `create<T>()(...)`, and `createStore(...)` declarations."""
    stores: dict[str, dict] = {}
    used_vars: set[str] = set()
    pat = re.compile(r"\b(?:export\s+)?const\s+([a-zA-Z_][a-zA-Z0-9_]*)\s*=\s*(createStore|create)\b")
    for m in pat.finditer(src):
        sname, fn_kind = m.group(1), m.group(2)
        idx = _skip_ts_generic(src, m.end())
        while idx < len(src) and src[idx].isspace():
            idx += 1
        blk = _extract_balanced_block(src, idx, "(", ")")
        if not blk:
            continue
        inner, after = blk
        # Support Zustand curried TS form: `create<State>()((set, get) => ({ ... }))`
        if not inner.strip():
            j = after
            while j < len(src) and src[j].isspace():
                j += 1
            blk2 = _extract_balanced_block(src, j, "(", ")")
            if not blk2:
                continue
            inner, after = blk2
        creator = inner.strip()
        # Extract `(set, get, api) => ({ ... })` or `(set, get) => { return { ... }; }`
        cm = re.match(r"^\(([^)]*)\)\s*(?::\s*[^=]+)?=>\s*([\s\S]+)$", creator)
        if not cm:
            cm_single = re.match(r"^([a-zA-Z_][a-zA-Z0-9_]*)\s*=>\s*([\s\S]+)$", creator)
            if not cm_single:
                continue
            raw_params, body_expr = cm_single.group(1), cm_single.group(2).strip()
        else:
            raw_params, body_expr = cm.group(1), cm.group(2).strip()
        params = [
            p.split("=")[0].split(":")[0].strip()
            for p in _split_top_level_commas(raw_params)
            if p.strip()
        ]
        set_param = params[0] if len(params) >= 1 else "set"
        get_param = params[1] if len(params) >= 2 else "get"

        obj_body = _extract_object_body_from_expr(body_expr)
        if obj_body is None and body_expr.startswith("{") and body_expr.endswith("}"):
            ret_m = re.search(r"\breturn\s+([\s\S]+?)\s*;?\s*$", body_expr[1:-1].strip())
            if ret_m:
                obj_body = _extract_object_body_from_expr(ret_m.group(1))
        if obj_body is None:
            continue

        fields: dict[str, tuple[str, str]] = {}
        actions: dict[str, tuple[list[str], str]] = {}
        prefix = re.sub(r"^use", "", sname)
        prefix = re.sub(r"Store$", "", prefix).lower() or sname.lower()

        for entry in _split_top_level_commas(obj_body):
            entry = entry.strip()
            if not entry:
                continue
            # Method shorthand: `inc(n: number) { ... }`
            meth_m = re.match(r"^([a-zA-Z_][a-zA-Z0-9_]*)\s*\(([^)]*)\)\s*(?::\s*[^{]+)?\{([\s\S]*)\}$", entry)
            if meth_m:
                aname, aparams, abody = meth_m.group(1), meth_m.group(2), meth_m.group(3).strip()
                pnames = [
                    p.split("=")[0].split(":")[0].strip()
                    for p in _split_top_level_commas(aparams)
                    if p.strip()
                ]
                actions[aname] = (pnames, abody)
                continue
            kv = _split_first_top_level_colon(entry)
            if not kv:
                continue
            key, val = kv
            if not re.fullmatch(r"[a-zA-Z_][a-zA-Z0-9_]*", key):
                continue
            # Arrow action: `inc: (n: number) => ...` or `inc: n => ...`
            arr_m = re.match(
                r"^(?:\(([^)]*)\)|([a-zA-Z_][a-zA-Z0-9_]*))\s*(?::\s*[^=]+)?=>\s*([\s\S]+)$",
                val,
            )
            if arr_m:
                aparams = arr_m.group(1) if arr_m.group(1) is not None else arr_m.group(2)
                abody = arr_m.group(3).strip()
                if abody.startswith("{") and abody.endswith("}"):
                    abody = abody[1:-1].strip()
                pnames = [
                    p.split("=")[0].split(":")[0].strip()
                    for p in _split_top_level_commas(aparams)
                    if p.strip()
                ]
                actions[key] = (pnames, abody)
                continue
            # Primitive state field
            if re.fullmatch(r"-?\d+|\"[^\"]*\"|'[^']*'|`[^`]*`|true|false", val):
                vm_var = key if key not in used_vars else f"{prefix}_{key}"
                used_vars.add(vm_var)
                fields[key] = (vm_var, _norm_state_init_literal(val))

        stores[sname] = {
            "name": sname,
            "kind": fn_kind,
            "set_param": set_param,
            "get_param": get_param,
            "fields": fields,
            "actions": actions,
        }
    return stores


def _expand_zustand_set_arg(set_arg: str, store: dict) -> list[str]:
    """Expand a Zustand `set(...)` or `store.setState(...)` payload into JS assignment statements."""
    s = set_arg.strip()
    fn_m = re.match(
        r"^(?:\(\s*([a-zA-Z_][a-zA-Z0-9_]*)(?:\s*:\s*[^)]+)?\s*\)|([a-zA-Z_][a-zA-Z0-9_]*))\s*(?::\s*[^=]+)?=>\s*([\s\S]+)$",
        s,
    )
    obj_body: str | None = None
    if fn_m:
        sparam = fn_m.group(1) or fn_m.group(2)
        fbody = fn_m.group(3).strip()
        obj_body = _extract_object_body_from_expr(fbody)
        if obj_body is None and fbody.startswith("{") and fbody.endswith("}"):
            ret_m = re.fullmatch(r"return\s+([\s\S]+?)\s*;?", fbody[1:-1].strip())
            if ret_m:
                obj_body = _extract_object_body_from_expr(ret_m.group(1))
        if obj_body is not None:
            for fname, (vm_var, _) in store["fields"].items():
                obj_body = re.sub(
                    rf"\b{re.escape(sparam)}\.{re.escape(fname)}\b",
                    vm_var,
                    obj_body,
                )
    else:
        obj_body = _extract_object_body_from_expr(s)
    if obj_body is None:
        return []
    stmts: list[str] = []
    for entry in _split_top_level_commas(obj_body):
        entry = entry.strip()
        if not entry:
            continue
        kv = _split_first_top_level_colon(entry)
        if kv:
            k, v = kv
        else:
            k, v = entry, entry
        if k in store["fields"]:
            vm_var = store["fields"][k][0]
            stmts.append(f"{vm_var} = {v}")
    return stmts


def _replace_call_with_expander(src: str, call_re: re.Pattern[str], expander) -> str:
    out: list[str] = []
    pos = 0
    for m in call_re.finditer(src):
        if m.start() < pos:
            continue
        open_idx = m.end() - 1
        blk = _extract_balanced_block(src, open_idx, "(", ")")
        if not blk:
            continue
        inner, after = blk
        args = _split_top_level_commas(inner)
        repl = expander(args) if args else None
        if repl is None:
            continue
        out.append(src[pos : m.start()])
        out.append(repl)
        pos = after
    out.append(src[pos:])
    return "".join(out)


def _rewrite_zustand_code(
    code: str,
    stores: dict[str, dict],
    active_store: dict | None = None,
    state_aliases: dict[str, str] | None = None,
) -> str:
    """Rewrite Zustand `set(...)`, `get().*`, `store.getState().*`, `store.setState(...)`, and aliases."""
    out = code
    if active_store is not None:
        sp = active_store["set_param"]
        gp = active_store["get_param"]
        sname = active_store["name"]
        for fname, (vm_var, _) in active_store["fields"].items():
            out = re.sub(rf"\b{re.escape(gp)}\(\s*\)\.{re.escape(fname)}\b", vm_var, out)
        for aname in active_store["actions"]:
            out = re.sub(
                rf"\b{re.escape(gp)}\(\s*\)\.{re.escape(aname)}\s*\(",
                f"__z_{sname}_{aname}(",
                out,
            )
        set_re = re.compile(rf"(?<![.\w$]){re.escape(sp)}\s*\(")
        out = _replace_call_with_expander(
            out,
            set_re,
            lambda args, st=active_store: "; ".join(_expand_zustand_set_arg(args[0], st)) or None,
        )

    for sname, st in stores.items():
        for fname, (vm_var, _) in st["fields"].items():
            out = re.sub(rf"\b{re.escape(sname)}\.getState\(\s*\)\.{re.escape(fname)}\b", vm_var, out)
        for aname in st["actions"]:
            out = re.sub(
                rf"\b{re.escape(sname)}\.getState\(\s*\)\.{re.escape(aname)}\s*\(",
                f"__z_{sname}_{aname}(",
                out,
            )
        set_state_re = re.compile(rf"\b{re.escape(sname)}\.setState\s*\(")
        out = _replace_call_with_expander(
            out,
            set_state_re,
            lambda args, st=st: "; ".join(_expand_zustand_set_arg(args[0], st)) or None,
        )

    if state_aliases:
        for local_name, vm_var in state_aliases.items():
            out = _subst_ident_safe(out, local_name, vm_var)
    return out


def _parse_zustand_hook_bindings(
    src: str,
    stores: dict[str, dict],
) -> tuple[dict[str, str], dict[str, tuple[str, str]], list[tuple[str, str]]]:
    """Parse Zustand hook calls in components (`useStoreHook(sel)`, destructuring, `useShallow`, `useStore(api, sel)`).

    Returns `(state_aliases, action_aliases, derived_memos)`.
    """
    state_aliases: dict[str, str] = {}
    action_aliases: dict[str, tuple[str, str]] = {}
    derived_memos: list[tuple[str, str]] = []
    if not stores:
        return state_aliases, action_aliases, derived_memos

    def bind_member(local: str, sname: str, member: str) -> None:
        st = stores[sname]
        if member in st["fields"]:
            vm_var = st["fields"][member][0]
            if local != vm_var:
                state_aliases[local] = vm_var
        elif member in st["actions"]:
            action_aliases[local] = (sname, member)

    def unwrap_shallow(sel: str) -> str:
        s = sel.strip()
        sm = re.match(r"^useShallow\s*\(", s)
        if sm:
            blk = _extract_balanced_block(s, sm.end() - 1, "(", ")")
            if blk:
                return blk[0].strip()
        return s

    def process_binding(lhs: str, sname: str, sel_arg: str) -> None:
        st = stores[sname]
        lhs_s = lhs.strip()
        sel_s = unwrap_shallow(sel_arg)

        # Case 1: No selector -> `const { a, b: alias, inc } = useBearStore()`
        if not sel_s:
            if lhs_s.startswith("{") and lhs_s.endswith("}"):
                for entry in _split_top_level_commas(lhs_s[1:-1]):
                    entry = entry.strip()
                    if not entry:
                        continue
                    kv = _split_first_top_level_colon(entry)
                    if kv:
                        prop, local = kv[0], kv[1].split("=")[0].strip()
                    else:
                        prop = local = entry.split("=")[0].strip()
                    bind_member(local, sname, prop)
            return

        # Parse selector arrow: `(s) => expr` or `s => expr` or `(s) => { return expr; }`
        fm = re.match(
            r"^(?:\(\s*([a-zA-Z_][a-zA-Z0-9_]*)(?:\s*:\s*[^)]+)?\s*\)|([a-zA-Z_][a-zA-Z0-9_]*))\s*(?::\s*[^=]+)?=>\s*([\s\S]+)$",
            sel_s,
        )
        if not fm:
            return
        sparam = fm.group(1) or fm.group(2)
        sbody = fm.group(3).strip()
        if sbody.startswith("{") and sbody.endswith("}"):
            ret_m = re.fullmatch(r"return\s+([\s\S]+?)\s*;?", sbody[1:-1].strip())
            if ret_m:
                sbody = ret_m.group(1).strip()
        sbody_unwrapped = re.sub(r"\s+as\s+const\s*$", "", _unwrap_parens(sbody))

        # Case 2: Tuple destructuring `const [a, inc] = useBearStore(useShallow(s => [s.a, s.inc]))`
        if lhs_s.startswith("[") and lhs_s.endswith("]") and sbody_unwrapped.startswith("[") and sbody_unwrapped.endswith("]"):
            lhs_items = [x.strip() for x in _split_top_level_commas(lhs_s[1:-1])]
            rhs_items = [x.strip() for x in _split_top_level_commas(sbody_unwrapped[1:-1])]
            for l_ident, r_expr in zip(lhs_items, rhs_items):
                rm = re.fullmatch(rf"{re.escape(sparam)}\.([a-zA-Z_][a-zA-Z0-9_]*)", r_expr)
                if l_ident and rm:
                    bind_member(l_ident, sname, rm.group(1))
            return

        # Case 3: Object destructuring with selector `const { a, inc } = useBearStore(useShallow(s => ({ a: s.a, inc: s.inc })))`
        if lhs_s.startswith("{") and lhs_s.endswith("}") and sbody_unwrapped.startswith("{") and sbody_unwrapped.endswith("}"):
            sel_map: dict[str, str] = {}
            for entry in _split_top_level_commas(sbody_unwrapped[1:-1]):
                kv = _split_first_top_level_colon(entry.strip())
                if kv:
                    rm = re.fullmatch(rf"{re.escape(sparam)}\.([a-zA-Z_][a-zA-Z0-9_]*)", kv[1])
                    if rm:
                        sel_map[kv[0]] = rm.group(1)
            for entry in _split_top_level_commas(lhs_s[1:-1]):
                entry = entry.strip()
                if not entry:
                    continue
                kv = _split_first_top_level_colon(entry)
                if kv:
                    prop, local = kv[0], kv[1].split("=")[0].strip()
                else:
                    prop = local = entry.split("=")[0].strip()
                if prop in sel_map:
                    bind_member(local, sname, sel_map[prop])
            return

        # Case 4: Simple identifier binding `const x = useBearStore(s => s.field)` or derived `s => s.a * 2`
        if re.fullmatch(r"[a-zA-Z_][a-zA-Z0-9_]*", lhs_s):
            rm = re.fullmatch(rf"{re.escape(sparam)}\.([a-zA-Z_][a-zA-Z0-9_]*)", sbody_unwrapped)
            if rm:
                bind_member(lhs_s, sname, rm.group(1))
            else:
                expr = sbody_unwrapped
                replaced = False
                for fname, (vm_var, _) in st["fields"].items():
                    new_expr = re.sub(rf"\b{re.escape(sparam)}\.{re.escape(fname)}\b", vm_var, expr)
                    if new_expr != expr:
                        expr = new_expr
                        replaced = True
                if replaced:
                    derived_memos.append((lhs_s, expr))

    # Match `const <lhs> = <storeName>(...)` and `const <lhs> = useStore(<storeName>, ...)`
    store_alt = "|".join(re.escape(s) for s in stores)
    hook_pat = re.compile(
        rf"\bconst\s+(\{{[^}}]*\}}|\[[^\]]*\]|[a-zA-Z_][a-zA-Z0-9_]*)\s*=\s*(?:useStore|({store_alt}))\s*\("
    )
    for m in hook_pat.finditer(src):
        lhs = m.group(1)
        direct_store = m.group(2)
        blk = _extract_balanced_block(src, m.end() - 1, "(", ")")
        if not blk:
            continue
        args = _split_top_level_commas(blk[0])
        if direct_store:
            sel_arg = args[0] if args else ""
            process_binding(lhs, direct_store, sel_arg)
        elif args and args[0].strip() in stores:
            sname = args[0].strip()
            sel_arg = args[1] if len(args) >= 2 else ""
            process_binding(lhs, sname, sel_arg)

    return state_aliases, action_aliases, derived_memos


def compile_tsx_to_eapp(tsx_source: str, base_dir: Path | None = None) -> str:
    """Compile a React Native or ReactJS App.tsx component (with optional Zustand stores) into compact ESP32-OS .eapp."""
    tsx_source = _strip_ts_comments(tsx_source)
    tsx_source = _inline_local_ts_imports(tsx_source, base_dir)
    z_stores = _parse_zustand_stores(tsx_source)
    comp_body = _extract_default_component_body(tsx_source)
    local_comps = _collect_local_components(tsx_source)
    const_arrays = _collect_const_arrays(tsx_source)
    out_lines: list[str] = []
    handlers: list[str] = []
    setters: dict[str, str] = {}
    refs: set[str] = set()
    reducers: dict[str, dict[str, str]] = {}
    named_handlers: dict[str, str] = {}
    param_handlers: dict[str, tuple[list[str], str]] = {}
    handler_cache: dict[str, str] = {}
    sheets = _parse_stylesheet(tsx_source)
    ev_idx = 0

    z_state_aliases, z_action_aliases, z_derived_memos = _parse_zustand_hook_bindings(tsx_source, z_stores)

    def compile_body(raw_body: str) -> list[str]:
        if z_stores:
            raw_body = _rewrite_zustand_code(raw_body, z_stores, state_aliases=z_state_aliases)
        compiled: list[str] = []
        for st in _split_js_stmts(raw_body):
            c = _compile_js_stmt(
                st, setters, refs, reducers, const_arrays, named_handlers, param_handlers=param_handlers
            )
            if c:
                compiled.append(c)
        return compiled

    def _register_handler(name: str, raw_params: str, body: str) -> None:
        pnames = [
            p.split("=")[0].split(":")[0].strip()
            for p in _split_top_level_commas(raw_params)
            if p.strip()
        ]
        if not pnames:
            if name not in named_handlers:
                named_handlers[name] = body
        elif name not in param_handlers:
            param_handlers[name] = (pnames, body)

    # 0. Emit Zustand store STATE declarations & register store actions (and selector aliases)
    for sname, st in z_stores.items():
        for _fname, (vm_var, init) in st["fields"].items():
            out_lines.append(f"STATE|{vm_var}={init}")
        for aname, (pnames, raw_body) in st["actions"].items():
            rewritten = _rewrite_zustand_code(raw_body, z_stores, active_store=st)
            internal_name = f"__z_{sname}_{aname}"
            if not pnames:
                named_handlers[internal_name] = rewritten
            else:
                param_handlers[internal_name] = (pnames, rewritten)
    for local_name, (sname, aname) in z_action_aliases.items():
        internal_name = f"__z_{sname}_{aname}"
        if internal_name in named_handlers:
            named_handlers[local_name] = named_handlers[internal_name]
        elif internal_name in param_handlers:
            param_handlers[local_name] = param_handlers[internal_name]

    def _norm_state_init(init: str) -> str:
        return _norm_state_init_literal(init)

    # 1. useState(number | "string" | 'string' | `tpl` | boolean) with optional <T> generic
    for m in re.finditer(
        r"const\s*\[\s*([a-zA-Z0-9_]+)\s*,\s*([a-zA-Z0-9_]+)\s*\]\s*=\s*useState(?:\s*<[^>]+>)?\(\s*(-?\d+|\"[^\"]*\"|'[^']*'|`[^`]*`|true|false)\s*\)",
        tsx_source,
    ):
        var, setter, init = m.group(1), m.group(2), _norm_state_init(m.group(3))
        setters[setter] = var
        out_lines.append(f"STATE|{var}={init}")

    def _iter_hook_calls(src: str, lhs_pat: str, hook_name: str):
        pat = re.compile(rf"const\s+{lhs_pat}\s*=\s*{hook_name}\b")
        for hm in pat.finditer(src):
            idx = _skip_ts_generic(src, hm.end())
            while idx < len(src) and src[idx].isspace():
                idx += 1
            blk = _extract_balanced_block(src, idx, "(", ")")
            if blk:
                yield hm, _split_top_level_commas(blk[0])

    # 1b. useReducer((state, action) => { ... }, init) with optional <S, A> generics
    for m, args in _iter_hook_calls(tsx_source, r"\[\s*([a-zA-Z0-9_]+)\s*,\s*([a-zA-Z0-9_]+)\s*\]", "useReducer"):
        if len(args) < 2:
            continue
        var, dispatch_fn = m.group(1), m.group(2)
        fn_arg, init_arg = args[0], args[1]
        fn_m = re.match(
            r"^\(\s*([a-zA-Z0-9_]+)(?:\s*:\s*[^,)]+)?\s*,\s*([a-zA-Z0-9_]+)(?:\s*:\s*[^)]+)?\s*\)\s*(?::\s*[^=]+)?=>\s*\{([\s\S]+)\}$",
            fn_arg,
        )
        init_m = re.fullmatch(r"-?\d+|\"[^\"]*\"|'[^']*'|true|false", init_arg)
        if not fn_m or not init_m:
            continue
        st_param, act_param, rbody = fn_m.group(1), fn_m.group(2), fn_m.group(3)
        init = _norm_state_init(init_arg)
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

    # 2. useRef(number | "string" | 'string' | `tpl` | boolean) with optional <T> generic
    for m in re.finditer(
        r"const\s+([a-zA-Z0-9_]+)\s*=\s*useRef(?:\s*<[^>]+>)?\(\s*(-?\d+|\"[^\"]*\"|'[^']*'|`[^`]*`|true|false)\s*\)",
        tsx_source,
    ):
        var, init = m.group(1), _norm_state_init(m.group(2))
        refs.add(var)
        out_lines.append(f"STATE|{var}={init}")

    # 3. useMemo(() => expr | () => { return expr; }, [deps]) with optional <T> generic
    for m, args in _iter_hook_calls(tsx_source, r"([a-zA-Z0-9_]+)", "useMemo"):
        if not args:
            continue
        fn_m = re.match(r"^\(\s*\)\s*(?::\s*[^=]+)?=>\s*([\s\S]+)$", args[0])
        if not fn_m:
            continue
        body_s = fn_m.group(1).strip()
        if body_s.startswith("{") and body_s.endswith("}"):
            ret_m = re.fullmatch(r"return\s+([\s\S]+?)\s*;?", body_s[1:-1].strip())
            if not ret_m:
                continue
            body_s = ret_m.group(1).strip()
        if z_stores:
            body_s = _rewrite_zustand_code(body_s, z_stores, state_aliases=z_state_aliases)
        expr = _normalize_expr(_unwrap_parens(body_s), refs)
        out_lines.append(f"MEMO|{m.group(1)}={expr}")

    # 3b. Zustand derived selectors: `const total = useBearStore(s => s.a + s.b)`
    for m_name, m_expr in z_derived_memos:
        expr = _normalize_expr(m_expr, refs)
        out_lines.append(f"MEMO|{m_name}={expr}")

    # 4. useCallback((...params) => { ... } | => expr, [deps]) with optional <T> generic
    for m, args in _iter_hook_calls(comp_body, r"([a-zA-Z0-9_]+)", "useCallback"):
        if not args:
            continue
        fn_m = re.match(r"^\(([^)]*)\)\s*(?::\s*[^=]+)?=>\s*([\s\S]+)$", args[0])
        if not fn_m:
            continue
        cb_body = fn_m.group(2).strip()
        if cb_body.startswith("{") and cb_body.endswith("}"):
            cb_body = cb_body[1:-1].strip()
        _register_handler(m.group(1), fn_m.group(1), cb_body)

    # 5. Collect named arrow handlers: `const fn = (a: string) => { ... };` or `const fn = () => expr;`
    for m in re.finditer(
        r"const\s+([a-zA-Z0-9_]+)\s*=\s*\(([^)]*)\)\s*(?::\s*[^=]+)?=>\s*",
        comp_body,
    ):
        hname, raw_params = m.group(1), m.group(2)
        if hname.endswith("App") or hname[0].isupper():
            continue
        rest_idx = m.end()
        if rest_idx < len(comp_body) and comp_body[rest_idx] == "{":
            blk = _extract_balanced_block(comp_body, rest_idx, "{", "}")
            if blk:
                _register_handler(hname, raw_params, blk[0])
        else:
            em = re.match(r"([^;\n]+)", comp_body[rest_idx:])
            if em:
                _register_handler(hname, raw_params, em.group(1).strip())

    # 5b. Collect local `function helperName(a: T) { ... }` declarations inside component body
    for m in re.finditer(r"\bfunction\s+([a-z_][a-zA-Z0-9_]*)\s*\(([^)]*)\)\s*(?::\s*[^{]+)?\{", comp_body):
        blk = _extract_balanced_block(comp_body, m.end() - 1, "{", "}")
        if blk:
            _register_handler(m.group(1), m.group(2), blk[0])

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
    jsx = _expand_jsx_loops(jsx, const_arrays)
    jsx = _inline_local_components(jsx, local_comps)
    for r in refs:
        jsx = jsx.replace(f"{{{r}.current}}", f"{{{r}}}")
    if z_stores:
        for sname, st_info in z_stores.items():
            for fname, (vm_var, _) in st_info["fields"].items():
                jsx = jsx.replace(f"{{{sname}.getState().{fname}}}", f"{{{vm_var}}}")
    if z_state_aliases:
        def _rewrite_jsx_expr_aliases(j_src: str) -> str:
            out_j: list[str] = []
            i = 0
            n = len(j_src)
            while i < n:
                if j_src[i] == "{":
                    blk = _extract_balanced_block(j_src, i, "{", "}")
                    if blk:
                        inner, after = blk
                        rewritten = inner
                        for local_name, vm_var in z_state_aliases.items():
                            rewritten = _subst_ident_safe(rewritten, local_name, vm_var)
                        out_j.append("{" + rewritten + "}")
                        i = after
                        continue
                out_j.append(j_src[i])
                i += 1
            return "".join(out_j)
        jsx = _rewrite_jsx_expr_aliases(jsx)
        for local_name, vm_var in z_state_aliases.items():
            jsx = re.sub(
                rf'\b(state|onSelect)\s*=\s*(["\']){re.escape(local_name)}\2',
                rf'\1=\2{vm_var}\2',
                jsx,
            )
    jsx = _expand_jsx_conditionals(jsx, refs)

    def _subst_ident(src: str, ident: str, repl: str) -> str:
        pat = re.compile(rf'(?:"[^"]*"|\'[^\']*\'|\b{re.escape(ident)}\b)')
        return pat.sub(lambda m: m.group(0) if m.group(0)[0] in ('"', "'") else repl, src)

    def compile_on_press(on_press: str, state_var: str | None = None) -> str:
        nonlocal ev_idx
        op = on_press.strip()
        if not op:
            return ""
        if op in named_handlers:
            raw_body = named_handlers[op]
        else:
            body_m = re.match(
                r"^(?:\(\s*([a-zA-Z_][a-zA-Z0-9_]*)?\s*\)|([a-zA-Z_][a-zA-Z0-9_]*))\s*=>\s*([\s\S]+)$",
                op,
            )
            if body_m:
                param = body_m.group(1) or body_m.group(2)
                raw_body = body_m.group(3).strip()
                if raw_body.startswith("{") and raw_body.endswith("}"):
                    raw_body = raw_body[1:-1].strip()
                if param and state_var:
                    raw_body = _subst_ident(raw_body, param, state_var)
            else:
                raw_body = op
        stmts = compile_body(raw_body)
        if len(stmts) == 1 and ";" not in stmts[0] and not stmts[0].startswith(("set ", "if ", "while ")):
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

    HTML_CONTAINERS = ("div", "main", "section", "header", "footer")
    HTML_TEXTS = ("h1", "h2", "h3", "p", "span", "label")
    btn_text_buf: list[str] = []

    for tok in _iter_jsx_tokens(jsx):
        if tok[0] == "text":
            if in_text:
                text_buf.append(tok[1])
            elif pending_touchable is not None:
                btn_text_buf.append(tok[1])
            continue

        _, closing, tag, raw_props, self_close = tok
        if closing:
            if tag == "If":
                out_lines.append("ENDIF")
            elif tag == "Screen" and in_named_screen:
                in_named_screen = False
                out_lines.append("ENDSCR")
            elif tag in ("Col", "Row", "View", "ScrollView") or tag in HTML_CONTAINERS:
                out_lines.append("END")
            elif tag == "Text" or tag in HTML_TEXTS:
                in_text = False
                joined = " ".join(text_buf).strip()
                text_buf.clear()
                if pending_touchable is not None:
                    pending_touchable["label"] = joined or "OK"
                elif joined:
                    out_lines.append(emit_text(joined, text_scale, text_style))
                text_style = {}
            elif tag in ("TouchableOpacity", "Pressable", "button"):
                if pending_touchable is not None:
                    if btn_text_buf and pending_touchable.get("label", "OK") == "OK":
                        pending_touchable["label"] = " ".join(btn_text_buf).strip() or "OK"
                    btn_text_buf.clear()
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
        elif tag in ("View", "ScrollView") or tag in HTML_CONTAINERS:
            is_row = st.get("flexDirection") == "row"
            op = "ROW" if is_row else "COL"
            default_h = "36" if is_row else "0"
            act_prop = p.get("onClick", p.get("onPress", ""))
            action = compile_on_press(act_prop) if act_prop else ""
            out_lines.append(emit_container(op, st, default_h, action))
        elif tag == "Card":
            out_lines.append(f"CARD|{p.get('title', 'Info')}|{p.get('body', '')}|{p.get('flex', st.get('flex', '0'))}")
        elif tag in ("Stat", "StatRow"):
            out_lines.append(
                f"STAT|{p.get('label1', '')}|{p.get('value1', '')}|{p.get('label2', '')}|{p.get('value2', '')}"
            )
        elif tag == "Text" or tag in HTML_TEXTS:
            if self_close:
                out_lines.append(emit_text(p.get("text", ""), p.get("scale", "1"), st))
            else:
                in_text = True
                default_fs = "22" if tag in ("h1", "h2") else "14"
                fs = int(st.get("fontSize", default_fs))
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
        elif tag in ("List", "FlatList"):
            out_lines.append(
                f"L|{p.get('source', 'wifi_aps')}|{p.get('onSelect', '')}|{p.get('flex', st.get('flex', '1'))}"
            )
        elif tag == "Switch":
            action = compile_on_press(p.get("onValueChange", ""), p.get("state"))
            tog = f"TOG|{p.get('label', 'Switch')}|{p.get('state', '0')}"
            if action:
                tog += f"|{action}"
            out_lines.append(tog)
        elif tag in ("Progress", "ProgressBar"):
            out_lines.append(f"BAR|{p.get('label', 'Progress')}|{p.get('state', '0')}|{p.get('max', '100')}")
        elif tag == "Slider":
            raw_ovc = p.get("onValueChange", "").strip()
            if raw_ovc and ("=>" in raw_ovc or "(" in raw_ovc or raw_ovc in named_handlers):
                ovc = compile_on_press(raw_ovc, p.get("state"))
            else:
                ovc = raw_ovc
            out_lines.append(
                f"SLD|{p.get('label', 'Slider')}|{p.get('state', '0')}|{p.get('min', '0')}|{p.get('max', '100')}|{ovc}"
            )
        elif tag in ("TextInput", "input"):
            sec = "|1" if (p.get("secureTextEntry") == "true" or p.get("type") == "password") else ""
            raw_val = p.get("value", "").strip()
            if raw_val.startswith("{") and raw_val.endswith("}"):
                raw_val = raw_val[1:-1].strip()
            state_name = p.get("state") or raw_val or p.get("name") or "text"
            lbl = p.get("label") or p.get("placeholder") or state_name
            out_lines.append(
                f"INP|{lbl}|{state_name}|{p.get('placeholder', 'Type here...')}{sec}"
            )
        elif tag == "Spacer":
            out_lines.append(f"SPACER|{p.get('flex', '1')}")
        elif tag == "Button":
            action = compile_on_press(p.get("onPress", p.get("onClick", "")))
            out_lines.append(f"BTN|{p.get('title', 'OK')}|{action}|{p.get('variant', 'primary')}|{p.get('flex', '1')}")
        elif tag in ("TouchableOpacity", "Pressable", "button"):
            action = compile_on_press(p.get("onPress", p.get("onClick", "")))
            is_styled_container = tag != "button" and any(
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
                btn_text_buf.clear()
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
        if self_close and (tag in ("Col", "Row", "View", "ScrollView") or tag in HTML_CONTAINERS):
            out_lines.append("END")

    has_header = any(ln.startswith(("H|", "SCR|")) for ln in out_lines)
    if not has_header:
        insert_at = 0
        while insert_at < len(out_lines) and out_lines[insert_at].startswith(("STATE|", "MEMO|", "ICON|")):
            insert_at += 1
        app_m = re.search(r"export\s+default\s+function\s+([A-Za-z0-9_]+)", tsx_source)
        title = re.sub(r"App$", "", app_m.group(1)) if app_m else "App"
        out_lines.insert(insert_at, f"H|{title or 'App'}|React")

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
        compiled = compile_tsx_to_eapp(tsx_path.read_text(encoding="utf-8"), base_dir=app_dir)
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
        <TextInput label="Pin" state="msg" placeholder="PIN" secureTextEntry />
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
        <Slider label="PWM" state="n" min={0} max={100} onValueChange={(v) => NativeModules.Gpio.setPwm("msg", v)} />
        <View style={[styles.row, styles.tall]}>
          <Pressable variant="primary" onPress={handleBump}><Text>Bump</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.System.goHome()}><Text>Home</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Ble.scan()}><Text>BLE</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Ble.connect("msg")}><Text>BleConn</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Ble.disconnect()}><Text>BleDisc</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Ble.probeInfo()}><Text>BleInfo</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Pkg.sync()}><Text>Sync</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Pkg.setRepo("msg", "8088")}><Text>Repo</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Audio.toggleMute()}><Text>Mute</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Sys.reapTasks()}><Text>Reap</Text></Pressable>
          <Pressable variant="secondary" onPress={() => Notifications.dismiss("msg")}><Text>NotifDis</Text></Pressable>
          <Pressable variant="secondary" onPress={() => Notifications.markRead()}><Text>NotifRd</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Net.reconnect()}><Text>NetRec</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Net.refresh()}><Text>NetRef</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Net.forget()}><Text>NetFgt</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Sys.clearDmesg()}><Text>ClrDmesg</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Sys.saveDmesg()}><Text>SavDmesg</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Power.togglePowerSave()}><Text>PwrSave</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Power.sampleBattery()}><Text>PwrAdc</Text></Pressable>
          <Pressable variant="danger" onPress={() => NativeModules.Sys.clearRecent()}><Text>Clear</Text></Pressable>
        </View>
        <Switch label="Light" state="n" onValueChange={(v) => { if (v) NativeModules.Led.on(); else NativeModules.Led.off(); }} />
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
        "INP|Pin|msg|PIN|1",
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
        "SLD|PWM|n|0|100|gpio:pwm:msg:n",
        "ROW|8|0|42",
        "BTN|Bump|ev1|primary|1",
        "BTN|Home|home|secondary|1",
        "BTN|BLE|ble:scan|secondary|1",
        "BTN|BleConn|ble:connect:msg|secondary|1",
        "BTN|BleDisc|ble:disconnect|secondary|1",
        "BTN|BleInfo|ble:info|secondary|1",
        "BTN|Sync|pkg:sync|secondary|1",
        "BTN|Repo|pkg:repo:msg:8088|secondary|1",
        "BTN|Mute|beep:mute|secondary|1",
        "BTN|Reap|sys:reap|secondary|1",
        "BTN|NotifDis|notify:dismiss:msg|secondary|1",
        "BTN|NotifRd|notify:mark_read|secondary|1",
        "BTN|NetRec|net:reconnect|secondary|1",
        "BTN|NetRef|net:refresh|secondary|1",
        "BTN|NetFgt|net:forget|secondary|1",
        "BTN|ClrDmesg|sys:clear_dmesg|secondary|1",
        "BTN|SavDmesg|sys:save_dmesg|secondary|1",
        "BTN|PwrSave|power:save|secondary|1",
        "BTN|PwrAdc|power:sample|secondary|1",
        "BTN|Clear|sys:clear_recent|danger|1",
        "TOG|Light|n|ev",
        "if _b0==0 then led:off",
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

    loop_sample = """
import { useState, SafeAreaView, View, Text, TouchableOpacity, FlatList, StyleSheet, NativeModules } from "@esp32-os/react-native";

const PADS = [
  [
    { note: "C5", freq: 523, style: styles.p1 },
    { note: "D5", freq: 587, style: styles.p2 },
  ],
];

const GROUPS = [
  { title: "Sys", items: ["CPU", "RAM"] },
];

const LANGS = [
  { code: "en", name: "English" },
  { code: "vi", name: "Tieng Viet" },
];

export default function LoopApp() {
  const [sel, setSel] = useState("en");
  return (
    <SafeAreaView title="Loops" icon="gear">
      <View>
        {PADS.map((row, r) => (
          <View key={r} style={styles.row}>
            {row.map(({ note, freq, style }) => (
              <TouchableOpacity key={note} style={[styles.pad, style]} onPress={() => NativeModules.Audio.beep(freq, 180)}>
                <Text>{note}</Text>
              </TouchableOpacity>
            ))}
          </View>
        ))}
        {["X", "Y"].map((tag, i) => (
          <Text key={tag}>{`#${i + 1}:${tag}`}</Text>
        ))}
        {GROUPS.flatMap((g, gi) => [
          <Text key={`h${gi}`}>{g.title}</Text>,
          <Text key={`c${gi}`}>Group</Text>,
        ])}
        {GROUPS.flatMap((g) => g.items.map((x) => (
          <Text key={x}>{g.title}-{x}</Text>
        )))}
        {GROUPS.flatMap((g) => g.items).map((x, i) => (
          <Text key={i}>Flat {i + 1}: {x}</Text>
        ))}
        {Array.from({ length: 2 }, (_, i) => (
          <Text key={i}>Step {i + 1}</Text>
        ))}
        <FlatList
          data={LANGS}
          renderItem={({ item, index }) => (
            <TouchableOpacity key={item.code} variant="secondary" onPress={() => NativeModules.Locale.setLang(item.code)}>
              <Text>{index + 1}. {item.name}</Text>
            </TouchableOpacity>
          )}
        />
        <FlatList source="tasks" flex={1} />
        {LANGS.map((item) => (
          <View key={item.code}>
            {sel === item.code && <Text>Active {item.name}</Text>}
          </View>
        ))}
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", gap: 6, height: 48 },
  pad: { flex: 1, borderRadius: 12 },
  p1: { backgroundColor: "#FF5E5E" },
  p2: { backgroundColor: "#FF9F1C" },
});
"""
    lout = compile_tsx_to_eapp(loop_sample)
    loop_expected = [
        "COL|8|1|0|0|0|#FF5E5E|12|beep:523:180",
        "TEXT|C5|1",
        "COL|8|1|0|0|0|#FF9F1C|12|beep:587:180",
        "TEXT|D5|1",
        "TEXT|#1:X|1",
        "TEXT|#2:Y|1",
        "TEXT|Sys|1",
        "TEXT|Group|1",
        "TEXT|Sys-CPU|1",
        "TEXT|Sys-RAM|1",
        "TEXT|Flat 1: CPU|1",
        "TEXT|Flat 2: RAM|1",
        "TEXT|Step 1|1",
        "TEXT|Step 2|1",
        "BTN|1. English|locale:en|secondary|1",
        "BTN|2. Tieng Viet|locale:vi|secondary|1",
        "L|tasks||1",
        "IF|sel=='en'",
        "TEXT|Active English|1",
        "IF|sel=='vi'",
        "TEXT|Active Tieng Viet|1",
    ]
    lfailed = [s for s in loop_expected if s not in lout]
    if lfailed:
        print("LOOP/MAP/FLATMAP TEST FAILED. Missing:", lfailed, file=sys.stderr)
        print("Output:\n" + lout, file=sys.stderr)
        return 1

    fn_loop_sample = """
import { useState, useCallback, SafeAreaView, View, Text, TouchableOpacity, NativeModules } from "@esp32-os/react-native";

const CHORD = [
  { freq: 523, ms: 100 },
  { freq: 659, ms: 100 },
  { freq: 784, ms: 120 },
];

export default function FnLoopApp() {
  const [n, setN] = useState(5);
  const [total, setTotal] = useState(0);

  function computeSum() {
    let acc = 0;
    for (let i = 1; i <= n; i++) {
      if (i === 2) continue;
      if (i === 5) break;
      acc += i;
    }
    setTotal(acc);
  }

  const runWhile = useCallback(() => {
    let k = 0;
    while (k < n) {
      k++;
    }
    setTotal(k);
  }, [n]);

  const runDoWhile = () => {
    let m = 0;
    do {
      m += 2;
    } while (m < 4);
    setTotal(m);
  };

  function playChordForOf() {
    for (const note of CHORD) {
      NativeModules.Audio.beep(note.freq, note.ms);
    }
  }

  return (
    <SafeAreaView title="FnLoops" icon="gear">
      <View>
        <Text>{total}</Text>
        <TouchableOpacity variant="primary" onPress={() => computeSum()}><Text>Sum</Text></TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={runWhile}><Text>While</Text></TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={runDoWhile}><Text>DoWhile</Text></TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={playChordForOf}><Text>ForOf</Text></TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={() => { CHORD.forEach(({ freq, ms }) => NativeModules.Audio.beep(freq, ms)); }}>
          <Text>ForEach</Text>
        </TouchableOpacity>
      </View>
    </SafeAreaView>
  );
}
"""
    fnout = compile_tsx_to_eapp(fn_loop_sample)
    fn_loop_expected = [
        "ON|ev1|set acc=0;set i=1;while i<=n;if i==2 then set i=i+1;if i==2 then continue;if i==5 then break;set acc=acc+i;set i=i+1;end;set total=acc",
        "ON|ev2|set k=0;while k<n;set k=k+1;end;set total=k",
        "ON|ev3|set m=0;set m=m+2;while m<4;set m=m+2;end;set total=m",
        "ON|ev4|beep:523:100;beep:659:100;beep:784:120",
        "BTN|ForOf|ev4|secondary|1",
        "BTN|ForEach|ev4|secondary|1",
    ]
    fnfailed = [s for s in fn_loop_expected if s not in fnout]
    if fnfailed:
        print("FUNCTION LOOP TEST FAILED. Missing:", fnfailed, file=sys.stderr)
        print("Output:\n" + fnout, file=sys.stderr)
        return 1

    flow_pipe_sample = """
import { useState, SafeAreaView, View, Text, TouchableOpacity, NativeModules } from "@esp32-os/react-native";

const ITEMS = [
  { id: 1, name: "Low", freq: 523, active: true },
  { id: 2, name: "Mid", freq: 659, active: false },
  { id: 3, name: "High", freq: 784, active: true },
  { id: 4, name: "Top", freq: 1046, active: true },
];

export default function FlowPipeApp() {
  const [mode, setMode] = useState(0);
  const [out, setOut] = useState(0);

  function classify() {
    if (mode === 0) {
      setMode(1);
      setOut(10);
    } else if (mode === 1) {
      setMode(2);
      setOut(20);
    } else {
      setMode(0);
      setOut(30);
    }
  }

  function runSwitch() {
    switch (mode) {
      case 0:
      case 1:
        setOut(100);
        break;
      case 2:
        setOut(200);
        break;
      default:
        setOut(0);
        break;
    }
  }

  return (
    <SafeAreaView title="FlowPipe" icon="gear">
      <View>
        {ITEMS.filter((x) => x.active && x.freq >= 600).slice(0, 2).reverse().map((x) => (
          <Text key={x.id}>{x.name}:{x.freq}</Text>
        ))}
        <TouchableOpacity variant="primary" onPress={classify}><Text>IfElse</Text></TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={runSwitch}><Text>Switch</Text></TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={() => { ITEMS.filter(({ active }) => active).slice(0, 2).forEach((x) => NativeModules.Audio.beep(x.freq, 90)); }}>
          <Text>PipeForEach</Text>
        </TouchableOpacity>
      </View>
    </SafeAreaView>
  );
}
"""
    fpout = compile_tsx_to_eapp(flow_pipe_sample)
    flow_pipe_expected = [
        "TEXT|Top:1046|1",
        "TEXT|High:784|1",
        "ON|ev1|set _b0=0;if mode==0 then set _b0=1;if _b0==1 then set mode=1;if _b0==1 then set out=10;if _b0==0&&mode==1 then set _b0=2;if _b0==2 then set mode=2;if _b0==2 then set out=20;if _b0==0 then set mode=0;if _b0==0 then set out=30",
        "ON|ev2|set _s0=mode;set _b0=0;if _b0==0&&_s0==0 then set _b0=1;if _b0==0&&_s0==1 then set _b0=1;if _b0==1 then set out=100;if _b0==0&&_s0==2 then set _b0=2;if _b0==2 then set out=200;if _b0==0 then set out=0",
        "ON|ev3|beep:523:90;beep:784:90",
    ]
    # Also verify nested `if (outer) { if (inner) { ... } else { ... } }` prefixes every inner stmt
    nested_if_out = compile_tsx_to_eapp(
        'import { useState, SafeAreaView, TouchableOpacity, Text } from "@esp32-os/react-native";\n'
        'export default function N() {\n'
        '  const [a, setA] = useState(0);\n'
        '  const [b, setB] = useState(0);\n'
        '  return (<SafeAreaView title="N"><TouchableOpacity onPress={() => { if (a <= 0) { if (b === 0) { setB(1); } else { setB(0); } } }}><Text>Go</Text></TouchableOpacity></SafeAreaView>);\n'
        '}\n'
    )
    if "ON|ev1|if a<=0 then set _b1=0;if a<=0 then if b==0 then set _b1=1;if a<=0 then if _b1==1 then set b=1;if a<=0 then if _b1==0 then set b=0" not in nested_if_out:
        print("NESTED IF/ELSE TEST FAILED. Output:\n" + nested_if_out, file=sys.stderr)
        return 1
    fpfailed = [s for s in flow_pipe_expected if s not in fpout]
    if fpfailed or "Mid:659" in fpout or "Low:523" in fpout:
        print("FLOW/PIPELINE TEST FAILED. Missing:", fpfailed, file=sys.stderr)
        print("Output:\n" + fpout, file=sys.stderr)
        return 1

    val_checks = [
        ("valid_multi", len(validate_eapp_text("multi", mout)) == 0),
        ("valid_hooks", len(validate_eapp_text("hooks", hout)) == 0),
        ("valid_cond", len(validate_eapp_text("cond", cout)) == 0),
        ("valid_reducer", len(validate_eapp_text("reducer", rout)) == 0),
        ("valid_parser", len(validate_eapp_text("parser", pout)) == 0),
        ("valid_fetch_dt", len(validate_eapp_text("fetch_dt", fout)) == 0),
        ("valid_loops", len(validate_eapp_text("loops", lout)) == 0),
        ("valid_fn_loops", len(validate_eapp_text("fn_loops", fnout)) == 0),
        ("valid_flow_pipe", len(validate_eapp_text("flow_pipe", fpout)) == 0),
        ("bad_nav_target", any("unknown screen 'missing'" in e for e in validate_eapp_text("bad", "SCR|main|M|\nBTN|Go|nav:missing|primary|1\nENDSCR\n"))),
        ("unclosed_scr", any("unclosed SCR" in e for e in validate_eapp_text("bad", "SCR|main|M|\nTEXT|Hi|1\n"))),
        ("unbalanced_col", any("unclosed COL/ROW" in e for e in validate_eapp_text("bad", "H|T|S\nCOL|8|1|0\nTEXT|Hi|1\n"))),
        ("bad_timer", any("TIMER requires" in e for e in validate_eapp_text("bad", "H|T|S\nTIMER|abc|set x=1\n"))),
        ("unclosed_if", any("unclosed IF" in e for e in validate_eapp_text("bad", "H|T|S\nIF|x>0\nTEXT|Hi|1\n"))),
        ("stray_else", any("stray ELSE" in e for e in validate_eapp_text("bad", "H|T|S\nELSE\nTEXT|Hi|1\n"))),
        ("stray_endif", any("stray ENDIF" in e for e in validate_eapp_text("bad", "H|T|S\nENDIF\n"))),
        ("unclosed_while", any("unclosed 'while'" in e for e in validate_eapp_text("bad", "H|T|S\nON|ev1|while x>0;set x=x-1\n"))),
        ("stray_end", any("stray 'end'" in e for e in validate_eapp_text("bad", "H|T|S\nON|ev1|set x=1;end\n"))),
        ("bad_view_provider", any("unknown NativeView provider" in e for e in validate_eapp_text("bad", "H|T|S\nVIEW|unknown|1\n"))),
        ("valid_icon", len(validate_eapp_text("ok", "ICON|chip\nH|T|S\n")) == 0),
        ("bad_icon", any("unknown Icon" in e for e in validate_eapp_text("bad", "ICON|draw_ms\nH|T|S\n"))),
        ("bad_bar_zero", any("BAR max must be > 0" in e for e in validate_eapp_text("bad", "H|T|S\nBAR|Heap|heap_pct|0\n"))),
        ("bad_sld_range", any("SLD max" in e for e in validate_eapp_text("bad", "H|T|S\nSLD|Lvl|n|100|10\n"))),
        ("bad_inp_key", any("INP requires" in e for e in validate_eapp_text("bad", "H|T|S\nINP|Lbl|key_longer_than_16b|\n"))),
    ]
    vfailed = [name for name, ok in val_checks if not ok]
    if vfailed:
        print("VALIDATOR TEST FAILED:", vfailed, file=sys.stderr)
        return 1

    # Verify audio TTS/WAV state-bound actions compile cleanly
    audio_voice_out = compile_tsx_to_eapp(
        'import { useState, SafeAreaView, TouchableOpacity, Text, NativeModules } from "@esp32-os/react-native";\n'
        'export default function V() {\n'
        '  const [msg, setMsg] = useState("");\n'
        '  return (<SafeAreaView title="V">'
        '<TouchableOpacity onPress={() => NativeModules.Audio.speakState("msg")}><Text>Say</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Audio.playWav("alarm.wav")}><Text>Wav</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Audio.playWavState("msg")}><Text>WavSt</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Sys.killTask("msg")}><Text>Kill</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => Notifications.speakLatest()}><Text>ReadAlert</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Led.toggle()}><Text>LedTog</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Led.setPreset("warm")}><Text>LedWarm</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Led.setRgb(10, 20, 30)}><Text>LedRgb</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Gpio.toggle("msg")}><Text>GpioTog</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Gpio.high(4)}><Text>GpioHi</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Gpio.read("msg")}><Text>GpioRd</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Gpio.readAnalog("msg")}><Text>GpioAdc</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Gpio.setPwm("msg", 50)}><Text>GpioPwm</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Gpio.allOff()}><Text>GpioOff</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.I2c.scan()}><Text>I2cScan</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.I2c.readReg("msg", 0)}><Text>I2cRd</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.I2c.writeReg(0x20, 1, 0xFF)}><Text>I2cWr</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Audio.testMic()}><Text>Mic</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Audio.echoTest()}><Text>Echo</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Pkg.install("msg")}><Text>PkgInst</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Fs.append("sensor.csv", "{clock},{gpio_reading}")}><Text>FsApp</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Camera.clear()}><Text>CamClr</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Map.zoomIn()}><Text>MapZIn</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Map.pan("north")}><Text>MapPan</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Map.go("msg")}><Text>MapGo</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Map.route("msg")}><Text>MapRt</Text></TouchableOpacity>'
        '<TouchableOpacity onPress={() => NativeModules.Map.refresh()}><Text>MapRef</Text></TouchableOpacity>'
        '<NativeView provider="map" />'
        '<NativeView provider="photo" />'
        '</SafeAreaView>);\n'
        '}\n'
    )
    audio_voice_expected = [
        "BTN|Say|beep:say_state:msg|primary|1",
        "BTN|Wav|beep:wav:alarm.wav|primary|1",
        "BTN|WavSt|beep:wav_state:msg|primary|1",
        "BTN|Kill|sys:kill:msg|primary|1",
        "BTN|ReadAlert|notify:speak|primary|1",
        "BTN|LedTog|led:toggle|primary|1",
        "BTN|LedWarm|led:preset:warm|primary|1",
        "BTN|LedRgb|led:rgb:10:20:30|primary|1",
        "BTN|GpioTog|gpio:toggle:msg|primary|1",
        "BTN|GpioHi|gpio:high:4|primary|1",
        "BTN|GpioRd|gpio:read:msg|primary|1",
        "BTN|GpioAdc|gpio:adc:msg|primary|1",
        "BTN|GpioPwm|gpio:pwm:msg:50|primary|1",
        "BTN|GpioOff|gpio:all_off|primary|1",
        "BTN|I2cScan|i2c:scan|primary|1",
        "BTN|I2cRd|i2c:read:msg:0|primary|1",
        "BTN|I2cWr|i2c:write:0x20:1:0xFF|primary|1",
        "BTN|Mic|beep:mic|primary|1",
        "BTN|Echo|beep:echo|primary|1",
        "BTN|PkgInst|pkg:install:msg|primary|1",
        "BTN|FsApp|fs:append:sensor.csv:{clock},{gpio_reading}|primary|1",
        "BTN|CamClr|cam:clear|primary|1",
        "BTN|MapZIn|map:zoom_in|primary|1",
        "BTN|MapPan|map:north|primary|1",
        "BTN|MapGo|map:go:msg|primary|1",
        "BTN|MapRt|map:route:msg|primary|1",
        "BTN|MapRef|map:refresh|primary|1",
        "VIEW|map|1",
        "VIEW|photo|1",
    ]
    avfailed = [s for s in audio_voice_expected if s not in audio_voice_out]
    if avfailed:
        print("AUDIO VOICE TEST FAILED. Missing:", avfailed, file=sys.stderr)
        print("Output:\n" + audio_voice_out, file=sys.stderr)
        return 1

    # 12. Guarded useInterval string inequality, conditional Text flex, and validator JS-leak checks
    guard_tsx = """
import { useState, useInterval, SafeAreaView, View, Text, StyleSheet, NativeModules } from "@esp32-os/react-native";
export default function GuardApp() {
  const [pin, setPin] = useState("Tap a pin");
  const [mode, setMode] = useState(0);
  useInterval(() => {
    if (mode === 1 && pin !== "Tap a pin") {
      NativeModules.Gpio.readAnalog("pin");
    }
  }, 1000);
  return (
    <SafeAreaView title="Guard" icon="tasks">
      <View style={styles.row}>
        <Text style={styles.lbl}>{pin}</Text>
        {mode === 0 && <Text style={styles.val}>Paused</Text>}
        {mode === 1 && <Text style={styles.val}>{pin === "Tap a pin" ? "Pick Pin" : "ADC 1Hz"}</Text>}
      </View>
    </SafeAreaView>
  );
}
const styles = StyleSheet.create({
  row: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  lbl: { flex: 2, color: "accent" },
  val: { flex: 1, color: "muted", textAlign: "right" },
});
"""
    guard_out = compile_tsx_to_eapp(guard_tsx)
    guard_expected = [
        'TEXT|{pin}|1|accent||2',
        'IF|mode==0',
        'TEXT|Paused|1|muted|right|1',
        'IF|mode==1',
        "TEXT|{pin=='Tap a pin'?Pick Pin:ADC 1Hz}|1|muted|right|1",
        'TIMER|1000|if mode==1&&pin!="Tap a pin" then gpio:adc:pin',
    ]
    gfailed = [s for s in guard_expected if s not in guard_out]
    if gfailed:
        print("GUARD TEST FAILED. Missing:", gfailed, file=sys.stderr)
        print("Output:\n" + guard_out, file=sys.stderr)
        return 1

    extra_val_checks = [
        ("guard_valid", guard_out, True),
        ("leak_strict_eq", "TEXT|{a===1?x:y}|1|text", False),
        ("leak_strict_neq", "TIMER|1000|if a!==0 then set a=0", False),
    ]
    for name, src, should_pass in extra_val_checks:
        errs = validate_eapp_text(name, src)
        if should_pass and errs:
            print(f"VALIDATOR TEST FAILED ({name}): unexpected errors {errs}", file=sys.stderr)
            return 1
        if not should_pass and not errs:
            print(f"VALIDATOR TEST FAILED ({name}): expected error but passed", file=sys.stderr)
            return 1

    # 13. Board self-test helper unit checks
    import tempfile
    import board_selftest

    bst_checks = [
        board_selftest._parse_json_line('noise\n{"ok":true,"board":"P4"}\n') == {"ok": True, "board": "P4"},
        board_selftest._parse_json_line("no json here") is None,
        not board_selftest._check_png_non_blank(b"not-a-png")[0],
    ]
    if not all(bst_checks):
        print("BOARD SELFTEST HELPER TEST FAILED:", bst_checks, file=sys.stderr)
        return 1

    # 14. App directory sync & manifest consistency validator checks
    dir_val_checks: list[bool] = []
    with tempfile.TemporaryDirectory() as tmpd:
        d = Path(tmpd) / "demo"
        d.mkdir()
        (d / "manifest.json").write_text('{"id":"wrong_id","title":"Demo"}', encoding="utf-8")
        (d / "App.tsx").write_text(
            'import { SafeAreaView, Text } from "@esp32-os/react-native";\n'
            'export default function Demo() { return <SafeAreaView title="Demo"><Text>Hi</Text></SafeAreaView>; }\n',
            encoding="utf-8",
        )
        compiled_demo = compile_tsx_to_eapp((d / "App.tsx").read_text(encoding="utf-8"))
        (d / "app.eapp").write_text(compiled_demo, encoding="utf-8")
        dir_val_checks.append(any("does not match directory" in e for e in validate_app_dir(d)))

        (d / "manifest.json").write_text('{"id":"demo","title":"Demo"}', encoding="utf-8")
        (d / "app.eapp").write_text("H|Demo\nTEXT|Stale|1\n", encoding="utf-8")
        dir_val_checks.append(any("out of sync with App.tsx" in e for e in validate_app_dir(d)))

        (d / "app.eapp").write_text(compiled_demo, encoding="utf-8")
        dir_val_checks.append(validate_app_dir(d) == [])

        tmp_root = Path(tmpd)
        idx_file = tmp_root / "index.json"
        (d / "manifest.json").write_text(
            '{"id":"demo","title":"Demo","description":"New desc","entry":"demo/app.eapp"}',
            encoding="utf-8",
        )
        idx_file.write_text(
            '{"apps":[{"id":"demo","title":"Demo","description":"Stale desc","entry":"demo/app.eapp"}]}',
            encoding="utf-8",
        )
        dir_val_checks.append(any("demo.description" in e for e in validate_index_sync([d], idx_file, tmp_root)))
        idx_file.write_text(
            '{"apps":[{"id":"demo","title":"Demo","description":"New desc","entry":"demo/app.eapp"}]}',
            encoding="utf-8",
        )
        dir_val_checks.append(validate_index_sync([d], idx_file, tmp_root) == [])
    if not all(dir_val_checks):
        print("DIR VALIDATOR TEST FAILED:", dir_val_checks, file=sys.stderr)
        return 1

    # 15. Tactile Slate design system validator checks
    design_checks = [
        validate_design_system(
            "ok_slate",
            'const styles = StyleSheet.create({ row: { height: 44, backgroundColor: "card", borderRadius: 14 }, badge: { width: 28, height: 28, borderRadius: 7 }, pill: { height: 44, borderRadius: 22 } });',
        ) == [],
        any("borderRadius=12" in e for e in validate_design_system(
            "bad_rad",
            'const styles = StyleSheet.create({ row: { height: 44, backgroundColor: "card", borderRadius: 12 } });',
        )),
        any("off-spec hex" in e for e in validate_design_system(
            "bad_hex",
            'const styles = StyleSheet.create({ card: { height: 44, backgroundColor: "#333333", borderRadius: 14 } });',
        )),
        any("minimum touch target" in e for e in validate_design_system(
            "bad_height",
            'const styles = StyleSheet.create({ row: { height: 32, backgroundColor: "card", borderRadius: 14 } });',
        )),
    ]
    if not all(design_checks):
        print("DESIGN VALIDATOR TEST FAILED:", design_checks, file=sys.stderr)
        return 1

    # 16. State-key argument forwarding & mutating single-branch if-block snapshot
    arg_if_tsx = '''
    import { useState, SafeAreaView, View, TouchableOpacity, Text, NativeModules, Notifications } from "@esp32-os/react-native";
    export default function ArgIfTest() {
      const [armed, setArmed] = useState(1);
      const [count, setCount] = useState(0);
      const [pkgId, setPkgId] = useState("calc");
      const [host, setHost] = useState("repo.local");
      const [port, setPort] = useState("8088");
      const [sdFile, setSdFile] = useState("note.txt");
      const [addr, setAddr] = useState("AA:BB:CC:DD:EE:FF");
      const [alertId, setAlertId] = useState("Alert");
      function trigger() {
        if (armed === 1) {
          setArmed(0);
          setCount(count + 1);
        }
      }
      return (
        <SafeAreaView title="T">
          <View>
            <TouchableOpacity onPress={trigger}><Text>Go</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => NativeModules.Pkg.install(pkgId)}><Text>Inst</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => NativeModules.Pkg.setRepo(host, port)}><Text>Repo</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => NativeModules.Fs.installSd(sdFile)}><Text>Sd</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => NativeModules.Ble.connect(addr)}><Text>Ble</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => Notifications.dismiss(alertId)}><Text>Dis</Text></TouchableOpacity>
          </View>
        </SafeAreaView>
      );
    }
    '''
    arg_if_out = compile_tsx_to_eapp(arg_if_tsx)
    arg_if_expected = [
        "set _b0=0;if armed==1 then set _b0=1;if _b0==1 then set armed=0;if _b0==1 then set count=count+1",
        "|pkg:install:pkgId|",
        "|pkg:repo:host:port|",
        "|fs:sd_install:sdFile|",
        "|ble:connect:addr|",
        "|notify:dismiss:alertId|",
    ]
    for exp in arg_if_expected:
        if exp not in arg_if_out:
            print(f"ARG/IF TEST FAILED: missing '{exp}' in:\n{arg_if_out}", file=sys.stderr)
            return 1

    # 17. Ternary branches with colons, nested ternaries, and template-literal ternaries
    tern_tsx = '''
    import { useState, SafeAreaView, View, Text } from "@esp32-os/react-native";
    export default function TernTest() {
      const [armed, setArmed] = useState(1);
      const [mode, setMode] = useState(0);
      return (
        <SafeAreaView title="Tern">
          <View>
            <Text>{armed ? "Time: 07:00" : "Off"}</Text>
            <Text>{mode === 1 ? "Low" : mode === 2 ? "Med: 50%" : "High"}</Text>
            <Text>{`Next: ${armed === 1 ? "07:00" : "Off"}`}</Text>
          </View>
        </SafeAreaView>
      );
    }
    '''
    tern_out = compile_tsx_to_eapp(tern_tsx)
    tern_expected = [
        'TEXT|{armed?"Time: 07:00":Off}|1',
        'TEXT|{mode==1?Low:mode==2?"Med: 50%":High}|1',
        'TEXT|Next: {armed==1?"07:00":Off}|1',
    ]
    for exp in tern_expected:
        if exp not in tern_out:
            print(f"TERNARY TEST FAILED: missing '{exp}' in:\n{tern_out}", file=sys.stderr)
            return 1
    tern_val_errs = validate_eapp_text("tern_test", tern_out)
    if tern_val_errs:
        print("TERNARY VALIDATOR FAILED:", tern_val_errs, file=sys.stderr)
        return 1

    # 18. Dynamic Alert.alert / Notifications.send / Audio.speak templates & typed/single-quoted useState/useRef
    dyn_tpl_tsx = '''
    import { useState, useRef, SafeAreaView, View, TouchableOpacity, Text, NativeModules, Notifications, Alert } from "@esp32-os/react-native";
    export default function DynTplTest() {
      const [count, setCount] = useState<number>(3);
      const [msg, setMsg] = useState<string>('ready');
      const refVal = useRef<number>(7);
      return (
        <SafeAreaView title="Dyn">
          <View>
            <TouchableOpacity onPress={() => Alert.alert(msg)}><Text>A1</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => Alert.alert(`Count: ${count}`)}><Text>A2</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => Notifications.send(`Alert ${count}`, `Ref ${refVal.current}`)}><Text>N1</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => NativeModules.Audio.speak(`Level ${count}`)}><Text>S1</Text></TouchableOpacity>
          </View>
        </SafeAreaView>
      );
    }
    '''
    dyn_tpl_out = compile_tsx_to_eapp(dyn_tpl_tsx)
    dyn_tpl_expected = [
        "STATE|count=3",
        'STATE|msg="ready"',
        "STATE|refVal=7",
        "|toast:{msg}|",
        "|toast:Count: {count}|",
        "|notify:push:Alert {count}:Ref {refVal}|",
        "|beep:say:Level {count}|",
    ]
    for exp in dyn_tpl_expected:
        if exp not in dyn_tpl_out:
            print(f"DYN TEMPLATE TEST FAILED: missing '{exp}' in:\n{dyn_tpl_out}", file=sys.stderr)
            return 1
    dyn_val_errs = validate_eapp_text("dyn_tpl_test", dyn_tpl_out)
    if dyn_val_errs:
        print("DYN TEMPLATE VALIDATOR FAILED:", dyn_val_errs, file=sys.stderr)
        return 1

    # 19. NativeModules.Pkg.setRepo 1-arg URL/official shortcut & 2-arg host+port
    pkg_repo_tsx = '''
    import { useState, SafeAreaView, View, TouchableOpacity, Text, NativeModules } from "@esp32-os/react-native";
    export default function PkgRepoTest() {
      const [host, setHost] = useState("https://example.com:8443/store/");
      const [port, setPort] = useState("");
      return (
        <SafeAreaView title="Repo">
          <View>
            <TouchableOpacity onPress={() => NativeModules.Pkg.setRepo("official")}><Text>Off</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => NativeModules.Pkg.setRepo("https://my.host/store/")}><Text>Url</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => NativeModules.Pkg.setRepo(host, port)}><Text>Save</Text></TouchableOpacity>
          </View>
        </SafeAreaView>
      );
    }
    '''
    pkg_repo_out = compile_tsx_to_eapp(pkg_repo_tsx)
    pkg_repo_expected = [
        "|pkg:repo:official|",
        "|pkg:repo:https://my.host/store/|",
        "|pkg:repo:host:port|",
    ]
    for exp in pkg_repo_expected:
        if exp not in pkg_repo_out:
            print(f"PKG REPO TEST FAILED: missing '{exp}' in:\n{pkg_repo_out}", file=sys.stderr)
            return 1
    pkg_repo_errs = validate_eapp_text("pkg_repo_test", pkg_repo_out)
    if pkg_repo_errs:
        print("PKG REPO VALIDATOR FAILED:", pkg_repo_errs, file=sys.stderr)
        return 1

    # 20. GitHub Pages board CLI aliases match .cargo/config.toml
    import build_pages
    cargo_cfg = (REPO_ROOT / ".cargo" / "config.toml").read_text(encoding="utf-8")
    cargo_aliases = set(re.findall(r'^(flash-[a-z0-9-]+)\s*=', cargo_cfg, re.MULTILINE))
    board_cli_checks = []
    for board_meta in build_pages.BOARDS:
        cli_cmd = board_meta.get("cli", "")
        m_alias = re.search(r'\b(flash-[a-z0-9-]+)\b', cli_cmd)
        if not m_alias or m_alias.group(1) not in cargo_aliases:
            print(f"BOARD CLI TEST FAILED: invalid cli '{cli_cmd}' for board '{board_meta.get('id')}'", file=sys.stderr)
            return 1
        if board_meta.get("tag") == "s3" and "cargo +esp " not in cli_cmd:
            print(f"BOARD CLI TEST FAILED: S3 board '{board_meta.get('id')}' missing 'cargo +esp' in '{cli_cmd}'", file=sys.stderr)
            return 1
        board_cli_checks.append(True)

    # 21. Typed hooks (<T> generics with `=>` arrows, block-return useMemo, multi-arg inline useCallback)
    typed_hooks_tsx = '''
    import { useState, useMemo, useCallback, useReducer, SafeAreaView, View, TouchableOpacity, Text, NativeModules } from "@esp32-os/react-native";
    export default function TypedHooksTest() {
      const [count, dispatch] = useReducer<number, "INC" | "DEC">((s, a) => {
        if (a === "INC") return s + 1;
        return s - 1;
      }, 2);
      const [step, setStep] = useState<number>(3);
      const doubled = useMemo<number>(() => {
        return count * 2;
      }, [count]);
      const nextStep = useMemo(() => (
        step + 1
      ), [step]);
      const chime = useCallback<() => void>(() => NativeModules.Audio.beep(440, 80), []);
      return (
        <SafeAreaView title="Hooks2">
          <View>
            <Text>{`D=${doubled} N=${nextStep}`}</Text>
            <TouchableOpacity onPress={chime}><Text>Beep</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => dispatch("INC")}><Text>Inc</Text></TouchableOpacity>
          </View>
        </SafeAreaView>
      );
    }
    '''
    typed_hooks_out = compile_tsx_to_eapp(typed_hooks_tsx)
    typed_hooks_expected = [
        "STATE|count=2",
        "STATE|step=3",
        "MEMO|doubled=count*2",
        "MEMO|nextStep=step+1",
        "|beep:440:80|",
        "ON|ev1|set count=count+1",
    ]
    for exp in typed_hooks_expected:
        if exp not in typed_hooks_out:
            print(f"TYPED HOOKS TEST FAILED: missing '{exp}' in:\n{typed_hooks_out}", file=sys.stderr)
            return 1
    typed_hooks_errs = validate_eapp_text("typed_hooks_test", typed_hooks_out)
    if typed_hooks_errs:
        print("TYPED HOOKS VALIDATOR FAILED:", typed_hooks_errs, file=sys.stderr)
        return 1

    # 22. Template literals in fetch(), Net.fetch(), Map.go(), and Map.route() (including .map() literal subst)
    tpl_net_map_tsx = '''
    import { useState, SafeAreaView, View, TouchableOpacity, Text, NativeModules, fetch } from "@esp32-os/react-native";
    const C = [{ lbl: "DN", q: "Da Nang" }];
    export default function TplNetMapTest() {
      const [city, setCity] = useState("Hanoi");
      const [out, setOut] = useState("");
      return (
        <SafeAreaView title="TplNet">
          <View>
            {C.map((x) => (
              <TouchableOpacity key={x.lbl} onPress={() => fetch(`http://wttr.in/${x.q}?format=3`).then((t) => setOut(t))}><Text>{x.lbl}</Text></TouchableOpacity>
            ))}
            <TouchableOpacity onPress={() => fetch(`http://wttr.in/${city}?format=3`).then((t) => setOut(t))}><Text>W1</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => NativeModules.Net.fetch(`https://example.com/${city}`, "out")}><Text>W2</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => NativeModules.Map.go(`${city}, Vietnam`)}><Text>M1</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => NativeModules.Map.route(`${city}, Vietnam`)}><Text>M2</Text></TouchableOpacity>
          </View>
        </SafeAreaView>
      );
    }
    '''
    tpl_net_map_out = compile_tsx_to_eapp(tpl_net_map_tsx)
    tpl_net_map_expected = [
        "|net:fetch:out:http://wttr.in/Da Nang?format=3|",
        "|net:fetch:out:http://wttr.in/{city}?format=3|",
        "|net:fetch:out:https://example.com/{city}|",
        "|map:go:{city}, Vietnam|",
        "|map:route:{city}, Vietnam|",
    ]
    for exp in tpl_net_map_expected:
        if exp not in tpl_net_map_out:
            print(f"TPL NET/MAP TEST FAILED: missing '{exp}' in:\n{tpl_net_map_out}", file=sys.stderr)
            return 1
    tpl_net_map_errs = validate_eapp_text("tpl_net_map_test", tpl_net_map_out)
    if tpl_net_map_errs:
        print("TPL NET/MAP VALIDATOR FAILED:", tpl_net_map_errs, file=sys.stderr)
        return 1

    # 23. Parameterized helpers, template-literal setters, block updaters & Fs template args
    param_helper_tsx = '''
    import { useState, useCallback, SafeAreaView, View, TouchableOpacity, Text, NativeModules, fetch } from "@esp32-os/react-native";
    const CITIES = [{ lbl: "SG", q: "Ho Chi Minh" }];
    export default function ParamHelperTest() {
      const [city, setCity] = useState("Hanoi");
      const [status, setStatus] = useState(`Idle`);
      const [count, setCount] = useState(0);
      const pickCity = (q: string) => {
        setCity(q);
        setStatus(`City: ${q}`);
        fetch(`http://wttr.in/${q}?format=3`).then((t) => setStatus(t));
      };
      const logBeep = useCallback((freq: number, ms: number) => {
        NativeModules.Audio.beep(freq, ms);
        setCount((c: number) => { return c + 1; });
      }, [count]);
      function appendLog(tag: string) {
        NativeModules.Fs.append("sensor.csv", `${board}:${tag}`);
      }
      return (
        <SafeAreaView title="ParamHelper">
          <View>
            {CITIES.map((c) => (
              <TouchableOpacity key={c.lbl} onPress={() => pickCity(c.q)}><Text>{c.lbl}</Text></TouchableOpacity>
            ))}
            <TouchableOpacity onPress={() => pickCity(city)}><Text>Cur</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => logBeep(880, 120)}><Text>Beep</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => appendLog(`${city}`)}><Text>Save</Text></TouchableOpacity>
          </View>
        </SafeAreaView>
      );
    }
    '''
    param_helper_out = compile_tsx_to_eapp(param_helper_tsx)
    param_helper_expected = [
        'STATE|status="Idle"',
        'set city="Ho Chi Minh";set status="City: Ho Chi Minh";net:fetch:status:http://wttr.in/Ho Chi Minh?format=3',
        'set city=city;set status="City: {city}";net:fetch:status:http://wttr.in/{city}?format=3',
        "beep:880:120;set count=count+1",
        "fs:append:sensor.csv:{board}:{city}",
    ]
    for exp in param_helper_expected:
        if exp not in param_helper_out:
            print(f"PARAM HELPER TEST FAILED: missing '{exp}' in:\n{param_helper_out}", file=sys.stderr)
            return 1
    param_helper_errs = validate_eapp_text("param_helper_test", param_helper_out)
    if param_helper_errs:
        print("PARAM HELPER VALIDATOR FAILED:", param_helper_errs, file=sys.stderr)
        return 1

    # 21. Standard Zustand (React Native: create<T>()((set, get) => ...), selectors, derived MEMO,
    #     useShallow object/tuple, createStore + useStore, getState/setState, cross-component sharing, multi-store)
    zustand_rn_tsx = '''
    import { create, createStore, useStore } from "zustand";
    import { useShallow } from "zustand/react/shallow";
    import { SafeAreaView, View, Text, TouchableOpacity, NativeModules, Alert } from "@esp32-os/react-native";

    interface BearState {
      bears: number;
      label: string;
      active: boolean;
      inc: () => void;
      add: (n: number) => void;
      decSafe: () => void;
      reset: () => void;
      bumpAndBeep: () => void;
    }

    const useBearStore = create<BearState>()((set, get) => ({
      bears: 2,
      label: "Ready",
      active: false,
      inc: () => set((s) => ({ bears: s.bears + 1 })),
      add: (n: number) => set((s) => ({ bears: s.bears + n, label: `Added ${n}` })),
      decSafe: () => {
        if (get().bears > 0) {
          set((s) => ({ bears: s.bears - 1 }));
        }
      },
      reset: () => set({ bears: 0, label: "Reset", active: false }),
      bumpAndBeep: () => {
        get().inc();
        NativeModules.Audio.beep(880, 40);
      },
    }));

    const counterStore = createStore((set) => ({
      bears: 10,
      step: () => set((s) => ({ bears: s.bears + 5 })),
    }));

    function BearBadge() {
      const count = useBearStore((s) => s.bears);
      return <Text>Count: {count}</Text>;
    }

    export default function ZustandRnApp() {
      const { bears, inc } = useBearStore(useShallow((s) => ({ bears: s.bears, inc: s.inc })));
      const [label, add] = useBearStore(useShallow((s) => [s.label, s.add] as const));
      const decSafe = useBearStore((s) => s.decSafe);
      const reset = useBearStore((s) => s.reset);
      const bumpAndBeep = useBearStore((s) => s.bumpAndBeep);
      const doubled = useBearStore((s) => s.bears * 2);
      const otherBears = useStore(counterStore, (s) => s.bears);
      const stepOther = useStore(counterStore, (s) => s.step);

      return (
        <SafeAreaView title="Zustand RN" subtitle="Store" icon="control">
          <View>
            <BearBadge />
            <Text>{bears} / {doubled} / {label} / {otherBears}</Text>
            <TouchableOpacity onPress={inc}><Text>Inc</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => add(3)}><Text>+3</Text></TouchableOpacity>
            <TouchableOpacity onPress={decSafe}><Text>Dec</Text></TouchableOpacity>
            <TouchableOpacity onPress={bumpAndBeep}><Text>Beep</Text></TouchableOpacity>
            <TouchableOpacity onPress={stepOther}><Text>Step2</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => useBearStore.setState({ bears: 99 })}><Text>Max</Text></TouchableOpacity>
            <TouchableOpacity onPress={() => useBearStore.getState().reset()}><Text>Reset</Text></TouchableOpacity>
          </View>
        </SafeAreaView>
      );
    }
    '''
    z_rn_out = compile_tsx_to_eapp(zustand_rn_tsx)
    z_rn_expected = [
        "STATE|bears=2",
        'STATE|label="Ready"',
        "STATE|active=0",
        "STATE|counter_bears=10",
        "MEMO|doubled=bears*2",
        "TEXT|Count: {bears}|1",
        "TEXT|{bears} / {doubled} / {label} / {counter_bears}|1",
        "set bears=bears+1",
        'set bears=bears+3;set label="Added 3"',
        "if bears>0 then set bears=bears-1",
        "set bears=bears+1;beep:880:40",
        "set counter_bears=counter_bears+5",
        "set bears=99",
        'set bears=0;set label="Reset";set active=0',
    ]
    for exp in z_rn_expected:
        if exp not in z_rn_out:
            print(f"ZUSTAND RN TEST FAILED: missing '{exp}' in:\n{z_rn_out}", file=sys.stderr)
            return 1
    z_rn_errs = validate_eapp_text("zustand_rn_test", z_rn_out)
    if z_rn_errs:
        print("ZUSTAND RN VALIDATOR FAILED:", z_rn_errs, file=sys.stderr)
        return 1

    # 22. Standard ReactJS + Zustand (HTML JSX: div, h1, p, button onClick, input, auto-header)
    zustand_reactjs_tsx = '''
    import { create } from "zustand";

    const useTodoStore = create((set) => ({
      count: 1,
      query: "hello",
      inc: () => set((s) => ({ count: s.count + 1 })),
      clear: () => set({ count: 0, query: "" }),
    }));

    export default function ReactJsDemoApp() {
      const { count, query, inc, clear } = useTodoStore();
      return (
        <main style={{ flex: 1, gap: 8 }}>
          <header style={{ backgroundColor: "card", borderRadius: 16, padding: 14 }}>
            <h1>ReactJS Counter</h1>
            <p>Value: {count} ({query})</p>
          </header>
          <input type="text" placeholder="Search" value={query} />
          <div style={{ flexDirection: "row", gap: 8, height: 44 }}>
            <button variant="primary" onClick={inc}>+ 1</button>
            <button variant="danger" onClick={clear}>Clear</button>
          </div>
        </main>
      );
    }
    '''
    z_web_out = compile_tsx_to_eapp(zustand_reactjs_tsx)
    z_web_expected = [
        "STATE|count=1",
        'STATE|query="hello"',
        "H|ReactJsDemo|React",
        "TEXT|ReactJS Counter|2",
        "TEXT|Value: {count} ({query})|1",
        "INP|Search|query|Search",
        "BTN|+ 1|",
        "BTN|Clear|",
        "set count=count+1",
        'set count=0;set query=""',
    ]
    for exp in z_web_expected:
        if exp not in z_web_out:
            print(f"ZUSTAND REACTJS TEST FAILED: missing '{exp}' in:\n{z_web_out}", file=sys.stderr)
            return 1
    z_web_errs = validate_eapp_text("zustand_reactjs_test", z_web_out)
    if z_web_errs:
        print("ZUSTAND REACTJS VALIDATOR FAILED:", z_web_errs, file=sys.stderr)
        return 1

    # 23. Relative `./store.ts` module import via `base_dir`
    import tempfile
    with tempfile.TemporaryDirectory() as tmpd:
        tmp_path = Path(tmpd)
        (tmp_path / "store.ts").write_text(
            'import { create } from "zustand";\n'
            'export const useSharedStore = create((set) => ({\n'
            '  score: 7,\n'
            '  win: () => set((s) => ({ score: s.score + 10 })),\n'
            '}));\n',
            encoding="utf-8",
        )
        rel_tsx = (
            'import { useSharedStore } from "./store";\n'
            'import { SafeAreaView, View, Text, TouchableOpacity } from "@esp32-os/react-native";\n'
            'export default function RelStoreApp() {\n'
            '  const score = useSharedStore((s) => s.score);\n'
            '  const win = useSharedStore((s) => s.win);\n'
            '  return (<SafeAreaView title="Rel"><View><Text>{score}</Text>'
            '<TouchableOpacity onPress={win}><Text>Win</Text></TouchableOpacity></View></SafeAreaView>);\n'
            '}\n'
        )
        rel_out = compile_tsx_to_eapp(rel_tsx, base_dir=tmp_path)
        for exp in ("STATE|score=7", "TEXT|{score}|1", "set score=score+10"):
            if exp not in rel_out:
                print(f"ZUSTAND RELATIVE IMPORT TEST FAILED: missing '{exp}' in:\n{rel_out}", file=sys.stderr)
                return 1
        rel_errs = validate_eapp_text("zustand_rel_test", rel_out)
        if rel_errs:
            print("ZUSTAND RELATIVE IMPORT VALIDATOR FAILED:", rel_errs, file=sys.stderr)
            return 1

    total_asserts = len(expected_snippets) + len(multi_expected) + len(hooks_expected) + len(cond_expected) + len(reducer_expected) + len(parser_expected) + len(fetch_dt_expected) + len(loop_expected) + len(fn_loop_expected) + len(flow_pipe_expected) + len(val_checks) + len(audio_voice_expected) + len(guard_expected) + len(extra_val_checks) + len(bst_checks) + len(dir_val_checks) + len(design_checks) + len(arg_if_expected) + len(tern_expected) + len(dyn_tpl_expected) + len(pkg_repo_expected) + len(board_cli_checks) + len(typed_hooks_expected) + len(tpl_net_map_expected) + len(param_helper_expected) + len(z_rn_expected) + len(z_web_expected) + 6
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

    p_push = sub.add_parser("push", help="Build & hot-reload a local app to a connected board via Studio MCP or USB serial")
    p_push.add_argument("id", help="App id under apps/<id>")
    p_push.add_argument("--port", default="auto")
    p_push.add_argument("--baud", type=int, default=115200)
    p_push.add_argument("--run", action="store_true", help="Launch app immediately after install")
    p_push.set_defaults(func=cmd_push)

    p_reload = sub.add_parser("reload", help="Build, validate & hot-reload an app immediately on the connected board")
    p_reload.add_argument("id", help="App id under apps/<id>")
    p_reload.add_argument("--port", default="auto")
    p_reload.add_argument("--baud", type=int, default=115200)
    p_reload.add_argument("--no-run", action="store_true", help="Upload without launching immediately")
    p_reload.set_defaults(func=cmd_reload)

    p_watch = sub.add_parser("watch", help="Fast Refresh: watch App.tsx and auto-reload on board via Studio MCP or USB serial")
    p_watch.add_argument("id", help="App id under apps/<id>")
    p_watch.add_argument("--port", default="auto")
    p_watch.add_argument("--baud", type=int, default=115200)
    p_watch.set_defaults(func=cmd_watch)

    p_test = sub.add_parser("test", help="Run unit tests for the React Native TSX -> .eapp compiler")
    p_test.set_defaults(func=cmd_test)

    args = parser.parse_args()
    return int(args.func(args))


if __name__ == "__main__":
    raise SystemExit(main())
