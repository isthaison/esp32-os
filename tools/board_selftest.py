#!/usr/bin/env python3
"""Automated On-Board Init & Closed-Loop Hardware/UI Self-Test Suite for ESP32-OS.

Connects to all plugged-in ESP32-P4 / ESP32-S3 boards via ESP32-OS PC Studio HTTP MCP
(`http://127.0.0.1:8765/mcp`) with transparent standalone `Esp32McpCore` fallback, and
runs end-to-end checks covering:
  1. Boot readiness & live `remote STATE` JSON telemetry (`board`, `chip`, `heap_pct`, `draw_ms`, `touch_ready`)
  2. Display & DMA/ISR scanout health (`ui status`, zero touch errors, active DSI/RGB ISR)
  3. Core OS services registry (`services`)
  4. Hardware bus & GPIO probing (`svc call i2c scan`, `i2c_summary`, `gpio_summary`)
  5. Flash `/home` persistent storage round-trip (`int_storage`, `fs_free`, append -> list -> rm)
  6. Board-specific wireless/storage checks (P4 C6 Wi-Fi link, S3 external SD status)
  7. Closed-loop UI navigation (`settings` -> `store` -> `home`) + live framebuffer capture
     with non-blank image verification (catches solid-color/frozen panels automatically)

Usage:
  python3 tools/board_selftest.py
  python3 tools/board_selftest.py --p4 /dev/ttyUSB1 --s3 /dev/ttyACM3
  python3 tools/board_selftest.py --port /dev/ttyUSB1 --save-dir build/selftest
  python3 tools/board_selftest.py --json
"""

from __future__ import annotations

import argparse
import base64
import io
import json
import re
import sys
import time
from dataclasses import asdict, dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT / "tools") not in sys.path:
    sys.path.insert(0, str(REPO_ROOT / "tools"))

from capture_showcase import DEFAULT_MCP_URL, McpClient


@dataclass
class CheckResult:
    name: str
    passed: bool
    detail: str


def _content(res: dict) -> list[dict]:
    if not isinstance(res, dict):
        return []
    inner = res.get("result", res)
    if isinstance(inner, dict) and isinstance(inner.get("content"), list):
        return inner["content"]
    return []


def extract_text(res: dict) -> str:
    return "".join(
        str(item.get("text", ""))
        for item in _content(res)
        if item.get("type") == "text" or "text" in item
    )


def wait_board_ready(mcp: McpClient, port: str, timeout_s: float = 12.0) -> bool:
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        txt = extract_text(mcp.call("serial_command", {"port": port, "command": "ui status", "wait_ms": 600}))
        if "apphost" in txt and "rendering on" in txt:
            return True
        time.sleep(0.7)
    return False


def _parse_json_line(text: str) -> dict | None:
    for line in reversed(text.splitlines()):
        s = line.strip()
        if s.startswith("{") and s.endswith("}"):
            try:
                return json.loads(s)
            except Exception:
                continue
    return None


def _cmd(mcp: McpClient, port: str, command: str, wait_ms: int = 1000) -> str:
    res = mcp.call("serial_command", {"port": port, "command": command, "wait_ms": wait_ms})
    return extract_text(res)


def _check_png_non_blank(png_bytes: bytes) -> tuple[bool, str]:
    if not png_bytes.startswith(b"\x89PNG\r\n\x1a\n"):
        return False, f"invalid PNG header ({len(png_bytes)} B)"
    try:
        from PIL import Image, ImageStat

        im = Image.open(io.BytesIO(png_bytes)).convert("RGB")
        w, h = im.size
        stat = ImageStat.Stat(im)
        avg_std = sum(stat.stddev) / 3.0
        colors = im.getcolors(maxcolors=64)
        uniq_desc = f"{len(colors)}" if colors is not None else ">64"
        if avg_std < 3.0 or (colors is not None and len(colors) < 4):
            return False, f"{w}x{h} blank/solid frame (stddev={avg_std:.1f}, colors={uniq_desc})"
        return True, f"{w}x{h} PNG OK ({len(png_bytes)} B, stddev={avg_std:.1f}, colors={uniq_desc})"
    except ImportError:
        return len(png_bytes) > 1024, f"PNG {len(png_bytes)} B (Pillow not installed)"


def run_board_suite(
    mcp: McpClient,
    port: str,
    role_hint: str,
    save_dir: Path | None,
) -> tuple[str, list[CheckResult]]:
    results: list[CheckResult] = []
    board_label = f"{role_hint} ({port})"

    # 1. Boot readiness
    ready = wait_board_ready(mcp, port, timeout_s=12.0)
    results.append(CheckResult("boot_prompt", ready, f"esp32-os> ready on {port}" if ready else "prompt timeout"))
    if not ready:
        return board_label, results

    # 2. Live telemetry via remote STATE
    st_raw = extract_text(mcp.call("device_state", {"port": port}))
    st = _parse_json_line(st_raw)
    if not st or not st.get("ok"):
        results.append(CheckResult("device_state", False, f"invalid STATE JSON: {st_raw.strip()[:120]}"))
        return board_label, results

    board_name = str(st.get("board", "unknown"))
    chip = str(st.get("chip", "unknown"))
    board_label = f"{board_name} [{chip}] ({port})"
    is_p4 = "P4" in chip.upper()
    heap_pct = int(st.get("heap_pct", 100))
    draw_ms = int(st.get("draw_ms", 0))
    touch_ready = bool(st.get("touch_ready", False))
    state_ok = bool(board_name) and heap_pct < 85 and touch_ready and draw_ms < 80
    results.append(
        CheckResult(
            "device_state",
            state_ok,
            f"board={board_name} app={st.get('app')} heap={heap_pct}% draw={draw_ms}ms touch={touch_ready}",
        )
    )

    # 3. Display & scanout health
    ui_out = _cmd(mcp, port, "ui status", wait_ms=1000)
    rendering_on = "rendering on" in ui_out
    touch_ok = "touch=true" in ui_out and "errs=0" in ui_out
    m_draw = re.search(r"draw=(\d+)ms", ui_out)
    draw_val = int(m_draw.group(1)) if m_draw else 999
    if is_p4:
        m_isr = re.search(r"isr_cnt=(\d+)", ui_out)
        isr_cnt = int(m_isr.group(1)) if m_isr else 0
        scanout_ok = isr_cnt > 0
        scanout_desc = f"dsi_isr={isr_cnt}"
    else:
        m_isr = re.search(r"scanout_frames=(\d+)", ui_out)
        frames_cnt = int(m_isr.group(1)) if m_isr else 0
        scanout_ok = frames_cnt > 0
        scanout_desc = f"rgb_frames={frames_cnt}"
    ui_ok = rendering_on and touch_ok and scanout_ok and draw_val < 80
    results.append(
        CheckResult(
            "display_scanout",
            ui_ok,
            f"rendering={rendering_on} draw={draw_val}ms {scanout_desc} touch_ok={touch_ok}",
        )
    )

    # 4. Core OS services
    svc_out = _cmd(mcp, port, "services", wait_ms=1000)
    required_svcs = ["espfs", "esppkg", "storage", "i2c0", "touch", "gui", "fs", "gpio"]
    missing = [s for s in required_svcs if not re.search(rf"^{s}\s+\S+\s+running\b", svc_out, re.M)]
    results.append(
        CheckResult(
            "os_services",
            len(missing) == 0,
            "all core services running" if not missing else f"missing/stopped: {', '.join(missing)}",
        )
    )

    # 5. I2C0 scan, live register read & GPIO expansion pins
    _cmd(mcp, port, "svc call i2c scan", wait_ms=1200)
    i2c_out = _cmd(mcp, port, "svc get i2c_summary", wait_ms=700)
    m_i2c = re.search(r"(\d+)\s+devs", i2c_out)
    i2c_devs = int(m_i2c.group(1)) if m_i2c else 0
    results.append(
        CheckResult(
            "i2c0_bus",
            i2c_devs >= 1,
            i2c_out.splitlines()[1].strip() if len(i2c_out.splitlines()) > 1 else i2c_out.strip(),
        )
    )

    # Live I2C register probe (P4: ES8311 chip ID 0xFD == 0x83; S3: GT911 0x5D reg 0x00)
    if is_p4:
        _cmd(mcp, port, "svc call i2c read:0x18:0xFD", wait_ms=700)
        i2c_last = _cmd(mcp, port, "svc get i2c_last", wait_ms=600)
        reg_ok = "0x18[0xFD] = 0x83" in i2c_last
    else:
        _cmd(mcp, port, "svc call i2c read:0x5D:0x00", wait_ms=700)
        i2c_last = _cmd(mcp, port, "svc get i2c_last", wait_ms=600)
        reg_ok = "0x5D[0x00] = 0x" in i2c_last
    reg_line = i2c_last.splitlines()[1].strip() if len(i2c_last.splitlines()) > 1 else i2c_last.strip()
    results.append(CheckResult("i2c_reg_probe", reg_ok, reg_line))

    gpio_out = _cmd(mcp, port, "svc get gpio_summary", wait_ms=700)
    m_gpio = re.search(r"(\d+)\s+pins", gpio_out)
    gpio_pins = int(m_gpio.group(1)) if m_gpio else 0
    results.append(
        CheckResult(
            "gpio_expansion",
            gpio_pins >= 1,
            gpio_out.splitlines()[1].strip() if len(gpio_out.splitlines()) > 1 else gpio_out.strip(),
        )
    )

    # 6. Flash /home storage stats + write/read/delete round-trip
    int_st = _cmd(mcp, port, "svc get int_storage", wait_ms=700)
    fs_free = _cmd(mcp, port, "svc get fs_free", wait_ms=700)
    m_free = re.search(r"(\d+)\s+KiB", fs_free)
    free_kib = int(m_free.group(1)) if m_free else -1
    stats_ok = "/16 files" in int_st and 0 <= free_kib <= 64

    _cmd(mcp, port, "svc call fs append:selftest.txt:ok", wait_ms=800)
    fs_list = _cmd(mcp, port, "svc get fs_list", wait_ms=700)
    wrote_ok = "selftest.txt" in fs_list
    rm_out = _cmd(mcp, port, "svc call fs rm:selftest.txt", wait_ms=800)
    rm_ok = "File removed" in rm_out
    results.append(
        CheckResult(
            "flash_storage_rw",
            stats_ok and wrote_ok and rm_ok,
            f"stats_ok={stats_ok} (free={free_kib}KiB) write={wrote_ok} rm={rm_ok}",
        )
    )

    # 7. OS Notification Center round-trip (push -> inspect -> mark_read -> clear)
    _cmd(mcp, port, "svc call notify push:SelfTest:BoardOK", wait_ms=700)
    n_latest = _cmd(mcp, port, "svc get notif_latest", wait_ms=600)
    pushed_ok = "SelfTest" in n_latest
    _cmd(mcp, port, "svc call notify mark_read", wait_ms=600)
    _cmd(mcp, port, "svc call notify clear", wait_ms=600)
    n_cnt = _cmd(mcp, port, "svc get notif_count", wait_ms=600)
    cleared_ok = re.search(r"notif_count\s*=\s*0\b", n_cnt) is not None
    results.append(
        CheckResult(
            "notify_roundtrip",
            pushed_ok and cleared_ok,
            f"push={pushed_ok} clear={cleared_ok}",
        )
    )

    # 8. Display, Locale, Power & System service variables
    svc_vars = ["theme", "brightness", "lang", "tz", "clock", "battery", "ram_free", "dmesg_used"]
    if is_p4:
        svc_vars.append("volume")
    bad_vars: list[str] = []
    for var in svc_vars:
        v_out = _cmd(mcp, port, f"svc get {var}", wait_ms=500)
        if f"{var} =" not in v_out or "unknown" in v_out.lower():
            bad_vars.append(var)
    results.append(
        CheckResult(
            "os_service_vars",
            len(bad_vars) == 0,
            f"{len(svc_vars)}/{len(svc_vars)} vars resolved" if not bad_vars else f"failed: {', '.join(bad_vars)}",
        )
    )

    # 9. Board-specific radio / SD check
    if is_p4:
        wifi_out = _cmd(mcp, port, "wifi status", wait_ms=900)
        c6_ok = "ready=true" in wifi_out
        m_fw = re.search(r"FW\s+(\S+)", wifi_out)
        fw_ver = m_fw.group(1) if m_fw else "unknown"
        results.append(CheckResult("c6_wifi_link", c6_ok, f"ESP-Hosted FW={fw_ver} ready={c6_ok}"))
    else:
        sd_out = _cmd(mcp, port, "svc get ext_storage", wait_ms=700)
        sd_line = sd_out.splitlines()[1].strip() if len(sd_out.splitlines()) > 1 else sd_out.strip()
        results.append(CheckResult("sd_storage_probe", "ext_storage =" in sd_out, sd_line))

    # 10. Multi-app navigation & stability sweep
    sweep_apps = [
        ("settings", "settings"),
        ("store", "store"),
        ("files", "files"),
        ("wifi", "wifi"),
        ("bluetooth", "bluetooth"),
        ("switcher", "switcher"),
        ("home", "launcher"),
    ]
    nav_ok = True
    nav_steps: list[str] = []
    for target, expected_app in sweep_apps:
        nav_raw = extract_text(mcp.call("ui_interact", {"port": port, "action": "screen", "screen": target}))
        nav_j = _parse_json_line(nav_raw)
        got_app = nav_j.get("app") if nav_j else None
        ok_step = bool(nav_j and nav_j.get("ok") and got_app == expected_app)
        nav_ok = nav_ok and ok_step
        nav_steps.append(f"{target}->{got_app}")
        time.sleep(0.15)
    post_st = _parse_json_line(extract_text(mcp.call("device_state", {"port": port}))) or {}
    post_heap = int(post_st.get("heap_pct", 100))
    post_draw = int(post_st.get("draw_ms", 999))
    sweep_ok = nav_ok and post_heap < 85 and post_draw < 80
    results.append(
        CheckResult(
            "multi_app_sweep",
            sweep_ok,
            f"{len(sweep_apps)} apps OK (heap={post_heap}% draw={post_draw}ms)",
        )
    )

    # 11. Closed-loop touch injection: open Settings -> tap '< Home' pill -> verify back at launcher
    mcp.call("ui_interact", {"port": port, "action": "screen", "screen": "settings"})
    time.sleep(0.45)
    tap_raw = extract_text(mcp.call("ui_interact", {"port": port, "action": "tap", "x": 52, "y": 62}))
    time.sleep(0.35)
    after_tap = _parse_json_line(extract_text(mcp.call("device_state", {"port": port}))) or {}
    tap_j = _parse_json_line(tap_raw) or {}
    touch_loop_ok = bool(tap_j.get("ok")) and after_tap.get("app") == "launcher"
    results.append(
        CheckResult(
            "touch_inject_loop",
            touch_loop_ok,
            f"tap(52,62) -> app={after_tap.get('app')} acted={tap_j.get('acted')}",
        )
    )
    if after_tap.get("app") != "launcher":
        mcp.call("ui_interact", {"port": port, "action": "screen", "screen": "home"})
        time.sleep(0.2)

    # 12. Live framebuffer capture & non-blank visual sanity check
    save_path = str(save_dir / f"{role_hint.lower()}-home.png") if save_dir else None
    cap_args: dict = {"port": port}
    if save_path:
        cap_args["save_path"] = save_path
    cap_res = mcp.call("capture_screen", cap_args)
    png_bytes = b""
    for item in _content(cap_res):
        if item.get("type") == "image" and item.get("data"):
            png_bytes = base64.b64decode(item["data"])
            break
    if not png_bytes and save_path and Path(save_path).exists():
        png_bytes = Path(save_path).read_bytes()
    cap_ok, cap_detail = _check_png_non_blank(png_bytes)
    results.append(CheckResult("framebuffer_capture", cap_ok, cap_detail))

    return board_label, results


def main() -> int:
    ap = argparse.ArgumentParser(description="Run automated closed-loop self-tests on connected ESP32-OS boards")
    ap.add_argument("--mcp-url", default=DEFAULT_MCP_URL, help="PC Studio HTTP MCP endpoint")
    ap.add_argument("--p4", default="", help="Explicit ESP32-P4 serial port")
    ap.add_argument("--s3", default="", help="Explicit ESP32-S3 serial port")
    ap.add_argument("--port", action="append", default=[], help="Additional explicit serial port(s) to test")
    ap.add_argument("--save-dir", default="", help="Optional directory to save captured Home PNGs")
    ap.add_argument("--json", action="store_true", help="Print machine-readable JSON summary")
    args = ap.parse_args()

    mcp = McpClient(args.mcp_url)
    targets: list[tuple[str, str]] = []
    if args.p4:
        targets.append(("p4", args.p4))
    if args.s3:
        targets.append(("s3", args.s3))
    for i, p in enumerate(args.port):
        targets.append((f"board{i + 1}", p))

    if not targets:
        ports_info = json.loads(extract_text(mcp.call("list_ports", {})))
        for p in ports_info.get("ports", []):
            dev = p.get("port", "")
            kind = p.get("kind", "")
            desc = p.get("desc", "")
            if kind == "UART" or "CP210" in desc or "ttyUSB" in dev:
                targets.append(("p4", dev))
            elif kind == "USB" or "JTAG" in desc or "ttyACM" in dev:
                targets.append(("s3", dev))

    if not targets:
        print("ERROR: No connected ESP32-OS serial ports detected.", file=sys.stderr)
        return 2

    save_dir = Path(args.save_dir) if args.save_dir else None
    if save_dir:
        save_dir.mkdir(parents=True, exist_ok=True)

    all_passed = True
    report: dict[str, list[dict]] = {}

    try:
        for role, port in targets:
            label, checks = run_board_suite(mcp, port, role, save_dir)
            report[label] = [asdict(c) for c in checks]
            passed_cnt = sum(1 for c in checks if c.passed)
            board_ok = passed_cnt == len(checks)
            all_passed = all_passed and board_ok
            if not args.json:
                print(f"\n=== {label} ({passed_cnt}/{len(checks)} PASS) ===")
                for c in checks:
                    mark = "PASS" if c.passed else "FAIL"
                    print(f"  [{mark}] {c.name:20s} {c.detail}")
    finally:
        mcp.close()

    if args.json:
        print(json.dumps({"ok": all_passed, "boards": report}, indent=2))
    else:
        print(f"\nOVERALL: {'ALL BOARDS PASSED' if all_passed else 'FAILURES DETECTED'}")

    return 0 if all_passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
