#!/usr/bin/env python3
"""Generate the ESP32-OS GitHub Pages UI Showcase, Mobile-Responsive Board Gallery,
ESP Web Tools Web Flasher (`docs/index.html`), per-board hardware images
(`docs/boards/*.svg`), and Official App Store (`docs/store/`).

Run locally or in GitHub Actions (`.github/workflows/pages.yml`):
  python3 tools/build_pages.py
"""

from __future__ import annotations

import html
import json
import shutil
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DOCS_DIR = REPO_ROOT / "docs"
SHOTS_DIR = DOCS_DIR / "screenshots"
BOARDS_DIR = DOCS_DIR / "boards"
STORE_DIR = DOCS_DIR / "store"
FIRMWARE_DIR = DOCS_DIR / "firmware"
APPS_DIR = REPO_ROOT / "apps"
INDEX_JSON = APPS_DIR / "index.json"

SHOWCASE_ITEMS = [
    {
        "file": "home-p4.png",
        "title": "Home Screen & Quick Dock",
        "board": "ESP32-P4-Function-EV",
        "board_id": "p4-function-ev",
        "res": "1024×600 MIPI-DSI",
        "tag": "p4",
        "live": True,
        "desc": "6-column tactile AppGrid with anti-aliased SDF vector icons, solid Obsidian Slate Wi-Fi/Storage widgets, and a fast opaque Quick Dock rendered at 20ms/frame in bare-metal Rust.",
    },
    {
        "file": "control-p4.png",
        "title": "Control Center",
        "board": "ESP32-P4-Function-EV",
        "board_id": "p4-function-ev",
        "res": "1024×600 MIPI-DSI",
        "tag": "p4",
        "live": True,
        "desc": "Real-time 60 FPS brightness & ES8311 volume sliders, vibrant glass action tiles, and 45° diagonal-rim Capsule controls.",
    },
    {
        "file": "settings-p4.png",
        "title": "Modular Settings",
        "board": "ESP32-P4-Function-EV",
        "board_id": "p4-function-ev",
        "res": "1024×600 MIPI-DSI",
        "tag": "p4",
        "live": True,
        "desc": "Multi-screen React Native Navigator with crisp opaque Obsidian Slate content rows, < Home pill, Prompt AA typography, and live OS service telemetry.",
    },
    {
        "file": "calc-p4.png",
        "title": "Calculator (React Native VM)",
        "board": "ESP32-P4-Function-EV",
        "board_id": "p4-function-ev",
        "res": "1024×600 MIPI-DSI",
        "tag": "p4",
        "live": True,
        "desc": "Compiled from TypeScript TSX into a 3.3 KiB .eapp bytecode package executed by the per-app Mini-VM & Mini-Yoga Flexbox engine.",
    },
    {
        "file": "home-s3.png",
        "title": "Waveshare 4.3\" Home Screen",
        "board": "Waveshare ESP32-S3-Touch-LCD-4.3",
        "board_id": "waveshare-s3-lcd-4-3",
        "res": "800×480 RGB565",
        "tag": "s3",
        "live": True,
        "desc": "Zero-drift 14 MHz RGB LCD driven by an IRAM ping-pong SRAM bounce buffer with GT911 capacitive touch and FAT32 MicroSD.",
    },
    {
        "file": "store-s3.png",
        "title": "App Store & SD Sideload",
        "board": "Waveshare ESP32-S3-Touch-LCD-4.3",
        "board_id": "waveshare-s3-lcd-4-3",
        "res": "800×480 RGB565",
        "tag": "s3",
        "live": True,
        "desc": "Over-the-air HTTPS .eapp repository sync, Flash /apps package manager, and offline SD card sideloading.",
    },
]

# Complete 12-board catalog (matches tools/build_release.py & src/boards/)
BOARDS: list[dict[str, str]] = [
    {
        "id": "p4-function-ev",
        "name": "ESP32-P4-Function-EV",
        "chip": "ESP32-P4",
        "tag": "p4",
        "display": "7\" 1024×600 MIPI-DSI",
        "peripherals": "GT911 Touch, ES8311 Audio, SC2336 Camera, RMII Ethernet, C6 Wi-Fi/BLE",
        "form": "wide7",
        "accent": "#0A84FF",
        "live_shot": "home-p4.png",
        "cli": "cargo flash-p4",
    },
    {
        "id": "waveshare-s3-lcd-4-3",
        "name": "Waveshare ESP32-S3-Touch-LCD-4.3",
        "chip": "ESP32-S3",
        "tag": "s3",
        "display": "4.3\" 800×480 RGB565",
        "peripherals": "GT911 Touch, CH422G, MicroSD, SRAM Bounce Buffer",
        "form": "wide43",
        "accent": "#30D158",
        "live_shot": "home-s3.png",
        "cli": "source ~/export-esp.sh && cargo +esp flash-s3-lcd-4-3",
    },
    {
        "id": "s3-lcd-ev-v1-5",
        "name": "ESP32-S3-LCD-EV-Board v1.5",
        "chip": "ESP32-S3",
        "tag": "s3",
        "display": "480×480 RGB565",
        "peripherals": "FT5x06 Touch, TCA9554, ES8311/ES7210, Wi-Fi/BLE",
        "form": "square",
        "accent": "#5E5CE6",
        "live_shot": "",
        "cli": "source ~/export-esp.sh && cargo +esp flash-s3-lcd-ev-v1-5",
    },
    {
        "id": "p4-7b",
        "name": "Waveshare ESP32-P4-Module-DEV-KIT 7B",
        "chip": "ESP32-P4",
        "tag": "p4",
        "display": "7\" 1024×600 MIPI-DSI",
        "peripherals": "EK79007, GT911 Touch, ES8311 Audio, C6 SDIO",
        "form": "wide7",
        "accent": "#30B0C7",
        "live_shot": "",
        "cli": "cargo flash-p4-7b",
    },
    {
        "id": "waveshare-p4-nano",
        "name": "Waveshare ESP32-P4-NANO",
        "chip": "ESP32-P4",
        "tag": "p4",
        "display": "UART Console (Headless)",
        "peripherals": "RMII Ethernet, C6 Wi-Fi/BLE, ES8311 Audio, PCF85063 RTC, SC2336 CSI",
        "form": "p4nano",
        "accent": "#30D158",
        "live_shot": "",
        "cli": "cargo flash-p4-nano",
    },
    {
        "id": "jc1060p470",
        "name": "Guition JC1060P470C",
        "chip": "ESP32-P4",
        "tag": "p4",
        "display": "7\" 1024×600 MIPI-DSI",
        "peripherals": "JD9165BA, GT911 Touch, ES8311 Audio, C6 SDIO",
        "form": "wide7",
        "accent": "#BF5AF2",
        "live_shot": "",
        "cli": "cargo flash-jc1060p470",
    },
    {
        "id": "s3-lcd-7",
        "name": "Waveshare ESP32-S3-Touch-LCD-7",
        "chip": "ESP32-S3",
        "tag": "s3",
        "display": "7\" 800×480 RGB565",
        "peripherals": "GT911 Touch, CH422G, 8MB Octal PSRAM",
        "form": "wide7",
        "accent": "#34C759",
        "live_shot": "",
        "cli": "source ~/export-esp.sh && cargo +esp flash-s3-lcd-7",
    },
    {
        "id": "t-display-s3-touch",
        "name": "LilyGO T-Display-S3 Touch",
        "chip": "ESP32-S3",
        "tag": "s3",
        "display": "1.9\" 320×170 I80",
        "peripherals": "CST816S Touch, LiPo Battery ADC, Wi-Fi/BLE",
        "form": "dongle",
        "accent": "#FF9F0A",
        "live_shot": "",
        "cli": "source ~/export-esp.sh && cargo +esp flash-t-display-s3-touch",
    },
    {
        "id": "s3-box-3",
        "name": "ESP32-S3-BOX-3",
        "chip": "ESP32-S3",
        "tag": "s3",
        "display": "2.4\" 320×240 SPI",
        "peripherals": "ILI9342C, GT911 Touch, ES8311/ES7210, Wi-Fi/BLE",
        "form": "box3",
        "accent": "#FF453A",
        "live_shot": "",
        "cli": "source ~/export-esp.sh && cargo +esp flash-s3-box-3",
    },
    {
        "id": "s3-8048s043",
        "name": "Sunton ESP32-8048S043",
        "chip": "ESP32-S3",
        "tag": "s3",
        "display": "4.3\" 800×480 RGB565",
        "peripherals": "GT911 Touch, 8MB Octal PSRAM, MicroSD",
        "form": "wide43",
        "accent": "#64D2FF",
        "live_shot": "",
        "cli": "source ~/export-esp.sh && cargo +esp flash-s3-8048s043",
    },
    {
        "id": "crowpanel-s3-7",
        "name": "Elecrow CrowPanel 7\" ESP32-S3",
        "chip": "ESP32-S3",
        "tag": "s3",
        "display": "7\" 800×480 RGB565",
        "peripherals": "GT911 Touch, Wi-Fi/BLE, UART/I2C Groves",
        "form": "wide7",
        "accent": "#FF9500",
        "live_shot": "",
        "cli": "source ~/export-esp.sh && cargo +esp flash-crowpanel-s3-7",
    },
    {
        "id": "s3-devkitc-1",
        "name": "ESP32-S3-DevKitC-1 (Headless)",
        "chip": "ESP32-S3",
        "tag": "s3",
        "display": "UART Console (Headless)",
        "peripherals": "USB-Serial, Dual Pin Headers, Flash /home & /apps",
        "form": "devkit",
        "accent": "#AEAEB2",
        "live_shot": "",
        "cli": "source ~/export-esp.sh && cargo +esp flash-s3",
    },
]


def _svg_mini_ui(sx: int, sy: int, sw: int, sh: int, accent: str, cols: int = 5) -> str:
    """Render a crisp Tactile Slate mini UI inside a board's display screen."""
    icons = ["#0A84FF", "#30D158", "#FF9F0A", "#BF5AF2", "#FF453A", "#30B0C7", "#5E5CE6", "#FFD60A"]
    pad = max(10, sw // 22)
    bar_h = max(14, sh // 11)
    dock_h = max(18, sh // 6)
    dock_w = int(sw * 0.68)
    dock_x = sx + (sw - dock_w) // 2
    dock_y = sy + sh - dock_h - max(6, pad // 2)

    grid_top = sy + bar_h + max(8, pad // 2)
    grid_h = dock_y - grid_top - max(8, pad // 2)
    rows = 2 if grid_h > 46 else 1
    cell_gap = max(6, sw // 42)
    icon_sz = min(
        (sw - pad * 2 - cell_gap * (cols - 1)) // cols,
        (grid_h - cell_gap * (rows - 1)) // rows,
        34,
    )
    icon_sz = max(14, icon_sz)
    grid_w = cols * icon_sz + (cols - 1) * cell_gap
    gx0 = sx + (sw - grid_w) // 2
    gy0 = grid_top + max(0, (grid_h - (rows * icon_sz + (rows - 1) * cell_gap)) // 2)

    sq = []
    idx = 0
    for r in range(rows):
        for c in range(cols):
            ix = gx0 + c * (icon_sz + cell_gap)
            iy = gy0 + r * (icon_sz + cell_gap)
            col = icons[idx % len(icons)]
            rad = max(4, icon_sz // 4)
            sq.append(
                f'<rect x="{ix}" y="{iy}" width="{icon_sz}" height="{icon_sz}" rx="{rad}" fill="{col}"/>'
            )
            idx += 1

    dock_icons = []
    d_cnt = min(4, cols)
    d_sz = max(10, dock_h - 8)
    d_gap = max(6, (dock_w - d_cnt * d_sz) // (d_cnt + 1))
    for i in range(d_cnt):
        dx = dock_x + d_gap + i * (d_sz + d_gap)
        dy = dock_y + (dock_h - d_sz) // 2
        dock_icons.append(
            f'<rect x="{dx}" y="{dy}" width="{d_sz}" height="{d_sz}" rx="{max(3, d_sz // 4)}" fill="{icons[(i + 1) % len(icons)]}"/>'
        )

    return f"""
  <rect x="{sx}" y="{sy}" width="{sw}" height="{sh}" rx="10" fill="#0E1117"/>
  <rect x="{sx}" y="{sy}" width="{sw}" height="{bar_h + 2}" rx="4" fill="#13171F"/>
  <line x1="{sx}" y1="{sy + bar_h + 2}" x2="{sx + sw}" y2="{sy + bar_h + 2}" stroke="#222A38" stroke-width="1"/>
  <text x="{sx + pad}" y="{sy + bar_h - 2}" fill="#F2F5FA" font-family="system-ui,sans-serif" font-size="{max(8, bar_h - 4)}" font-weight="600">09:41</text>
  <rect x="{sx + sw - pad - 18}" y="{sy + 4}" width="18" height="8" rx="3" fill="{accent}"/>
  {''.join(sq)}
  <rect x="{dock_x}" y="{dock_y}" width="{dock_w}" height="{dock_h}" rx="{dock_h // 2}" fill="#181E28" stroke="#2C3646" stroke-width="1"/>
  {''.join(dock_icons)}"""


def render_board_svg(board: dict[str, str]) -> str:
    """Generate a crisp, self-contained 640×380 hardware illustration SVG for a board."""
    accent = board["accent"]
    chip = html.escape(board["chip"])
    disp = html.escape(board["display"])
    name = html.escape(board["name"])
    form = board["form"]

    if form == "wide7":
        # 7-inch capacitive MIPI-DSI / RGB tablet panel
        hw = f"""
  <rect x="64" y="42" width="512" height="278" rx="22" fill="#0d1118" stroke="#ffffff" stroke-opacity="0.18" stroke-width="1.5"/>
  <rect x="70" y="48" width="500" height="266" rx="18" fill="#141923"/>
  <circle cx="80" cy="58" r="3.5" fill="#4e596e"/><circle cx="560" cy="58" r="3.5" fill="#4e596e"/>
  <circle cx="80" cy="304" r="3.5" fill="#4e596e"/><circle cx="560" cy="304" r="3.5" fill="#4e596e"/>
  <rect x="576" y="148" width="10" height="32" rx="3" fill="#8e98aa"/>
  <rect x="576" y="190" width="10" height="26" rx="3" fill="#6b7485"/>
  {_svg_mini_ui(92, 64, 456, 234, accent, cols=6)}"""
    elif form == "wide43":
        # 4.3-inch compact capacitive RGB module
        hw = f"""
  <rect x="108" y="54" width="424" height="254" rx="20" fill="#0f1520" stroke="#ffffff" stroke-opacity="0.2" stroke-width="1.5"/>
  <rect x="116" y="62" width="408" height="238" rx="14" fill="#171d29"/>
  <rect x="532" y="164" width="12" height="32" rx="3" fill="#9aa4b5"/>
  <rect x="290" y="308" width="60" height="8" rx="2" fill="#5d6678"/>
  {_svg_mini_ui(132, 76, 376, 210, accent, cols=5)}"""
    elif form == "square":
        # 480×480 square EV board
        hw = f"""
  <rect x="168" y="34" width="304" height="296" rx="24" fill="#0e131c" stroke="#ffffff" stroke-opacity="0.2" stroke-width="1.5"/>
  <rect x="176" y="42" width="288" height="280" rx="18" fill="#161d29"/>
  <circle cx="188" cy="54" r="4" fill="#566175"/><circle cx="452" cy="54" r="4" fill="#566175"/>
  <circle cx="188" cy="310" r="4" fill="#566175"/><circle cx="452" cy="310" r="4" fill="#566175"/>
  <rect x="472" y="164" width="10" height="34" rx="3" fill="#9aa4b5"/>
  {_svg_mini_ui(198, 60, 244, 244, accent, cols=4)}"""
    elif form == "box3":
        # ESP32-S3-BOX-3 rounded smart home enclosure
        hw = f"""
  <rect x="152" y="40" width="336" height="282" rx="34" fill="#232a38" stroke="#ffffff" stroke-opacity="0.24" stroke-width="2"/>
  <rect x="170" y="56" width="300" height="250" rx="22" fill="#0f131b"/>
  <circle cx="320" cy="294" r="6" fill="{accent}" opacity="0.85"/>
  {_svg_mini_ui(186, 70, 268, 208, accent, cols=4)}"""
    elif form == "dongle":
        # LilyGO T-Display-S3 1.9" narrow board with dual pin headers
        pins = "".join(
            f'<circle cx="{154 + i * 22}" cy="108" r="3.5" fill="#d9a648"/>'
            f'<circle cx="{154 + i * 22}" cy="256" r="3.5" fill="#d9a648"/>'
            for i in range(16)
        )
        hw = f"""
  <rect x="128" y="96" width="384" height="172" rx="14" fill="#152236" stroke="#ffffff" stroke-opacity="0.22" stroke-width="1.5"/>
  {pins}
  <rect x="114" y="164" width="18" height="36" rx="4" fill="#9aa4b5"/>
  {_svg_mini_ui(156, 122, 326, 120, accent, cols=4)}"""
    else:
        # Headless dev/nano board with dual pin headers, SoC module, optional RJ45 & UART shell
        is_p4 = form == "p4nano"
        pcb_fill = "#132236" if is_p4 else "#132620"
        pcb_stroke = "#0A84FF" if is_p4 else "#30D158"
        soc_title = "ESP32-P4" if is_p4 else "ESP32-S3"
        soc_sub = "NANO + C6" if is_p4 else "WROOM-1"
        net_line = "eth0   [rmii]     UP 100M" if is_p4 else "net    [wireless] up"
        baud_line = "UART0 · RMII Eth" if is_p4 else "USB-Serial 115200"
        rj45 = (
            '<rect x="488" y="138" width="28" height="44" rx="4" fill="#6b7485" stroke="#c7d2e4" stroke-width="1.2"/>'
            '<rect x="494" y="148" width="16" height="24" rx="2" fill="#0d1118"/>'
            if is_p4
            else '<rect x="504" y="146" width="14" height="30" rx="3" fill="#9aa4b5"/>'
        )
        pins = "".join(
            f'<circle cx="{156 + i * 21}" cy="92" r="4" fill="#d9a648"/>'
            f'<circle cx="{156 + i * 21}" cy="272" r="4" fill="#d9a648"/>'
            for i in range(16)
        )
        hw = f"""
  <rect x="132" y="76" width="376" height="212" rx="14" fill="{pcb_fill}" stroke="{pcb_stroke}" stroke-opacity="0.38" stroke-width="1.5"/>
  {pins}
  <rect x="156" y="114" width="122" height="136" rx="8" fill="#8f9bb0" stroke="#d5deed" stroke-width="1.5"/>
  <text x="217" y="176" text-anchor="middle" fill="#141923" font-family="ui-monospace,monospace" font-size="14" font-weight="700">{soc_title}</text>
  <text x="217" y="196" text-anchor="middle" fill="#222a38" font-family="ui-monospace,monospace" font-size="10">{soc_sub}</text>
  <rect x="296" y="114" width="188" height="136" rx="10" fill="#0c1018" stroke="#ffffff" stroke-opacity="0.16"/>
  <text x="310" y="142" fill="#30D158" font-family="ui-monospace,monospace" font-size="11">esp32-os&gt; services</text>
  <text x="310" y="164" fill="#9ba5b8" font-family="ui-monospace,monospace" font-size="10">{net_line}</text>
  <text x="310" y="182" fill="#9ba5b8" font-family="ui-monospace,monospace" font-size="10">pkg    [store]    up</text>
  <text x="310" y="200" fill="#9ba5b8" font-family="ui-monospace,monospace" font-size="10">fs     [/home]    up</text>
  <text x="310" y="224" fill="#0A84FF" font-family="ui-monospace,monospace" font-size="10">{baud_line}</text>
  {rj45}
  <rect x="504" y="190" width="14" height="30" rx="3" fill="#9aa4b5"/>"""

    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 380" role="img" aria-label="{name}">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#111622"/>
      <stop offset="100%" stop-color="#1b2436"/>
    </linearGradient>
    <radialGradient id="glow" cx="50%" cy="46%" r="52%">
      <stop offset="0%" stop-color="{accent}" stop-opacity="0.28"/>
      <stop offset="100%" stop-color="{accent}" stop-opacity="0"/>
    </radialGradient>
  </defs>
  <rect width="640" height="380" fill="url(#bg)"/>
  <rect width="640" height="380" fill="url(#glow)"/>
  {hw}
  <rect x="20" y="334" width="96" height="28" rx="14" fill="{accent}" fill-opacity="0.22" stroke="{accent}" stroke-opacity="0.55"/>
  <text x="68" y="352" text-anchor="middle" fill="#ffffff" font-family="system-ui,sans-serif" font-size="12" font-weight="700">{chip}</text>
  <text x="620" y="352" text-anchor="end" fill="#c7d2e4" font-family="ui-monospace,monospace" font-size="12" font-weight="600">{disp}</text>
</svg>
"""


def render_board_ui_svg(board: dict[str, str], app_count: int = 31) -> str:
    """Render a native-aspect Tactile Slate OS UI showcase SVG tailored to each board."""
    accent = board["accent"]
    name = html.escape(board["name"])
    disp = html.escape(board["display"])
    chip = html.escape(board["chip"])
    form = board["form"]

    if form in ("devkit", "p4nano"):
        net_desc = "RMII Ethernet + C6 Wi-Fi · TLS 1.3 HTTPS" if form == "p4nano" else "Wi-Fi STA &amp; TLS 1.3 HTTPS"
        body = f"""
  <rect x="24" y="24" width="592" height="332" rx="18" fill="#0d1118" stroke="#ffffff" stroke-opacity="0.16" stroke-width="1.5"/>
  <rect x="24" y="24" width="592" height="38" rx="18" fill="#182030"/>
  <circle cx="48" cy="43" r="6" fill="#FF453A"/><circle cx="68" cy="43" r="6" fill="#FF9F0A"/><circle cx="88" cy="43" r="6" fill="#30D158"/>
  <text x="320" y="48" text-anchor="middle" fill="#c7d2e4" font-family="ui-monospace,monospace" font-size="13" font-weight="600">esp32-os — UART Serial Shell ({name})</text>
  <text x="44" y="92" fill="#30D158" font-family="ui-monospace,monospace" font-size="14" font-weight="700">esp32-os&gt; services</text>
  <text x="44" y="120" fill="#d6e4ff" font-family="ui-monospace,monospace" font-size="13">net      [network]   Running   {net_desc}</text>
  <text x="44" y="144" fill="#d6e4ff" font-family="ui-monospace,monospace" font-size="13">pkg      [store]     Running   https://isthaison.github.io/esp32-os/store/</text>
  <text x="44" y="168" fill="#d6e4ff" font-family="ui-monospace,monospace" font-size="13">fs       [storage]   Running   EspFS /home &amp; EspPkg /apps</text>
  <text x="44" y="192" fill="#d6e4ff" font-family="ui-monospace,monospace" font-size="13">gpio     [hardware]  Running   Digital / ADC / PWM probe</text>
  <text x="44" y="226" fill="#30D158" font-family="ui-monospace,monospace" font-size="14" font-weight="700">esp32-os&gt; pkg update</text>
  <text x="44" y="254" fill="#6cb8ff" font-family="ui-monospace,monospace" font-size="13">pkg: synced {app_count} remote apps from Official GitHub Pages Store</text>
  <text x="44" y="284" fill="#30D158" font-family="ui-monospace,monospace" font-size="14" font-weight="700">esp32-os&gt; df</text>
  <text x="44" y="312" fill="#9ba5b8" font-family="ui-monospace,monospace" font-size="13">/home 412 KB free · /apps {app_count} packages · heap 82% free</text>
  <rect x="44" y="326" width="10" height="16" fill="{accent}"/>"""
    else:
        cols = {"wide7": 6, "wide43": 5, "square": 4, "box3": 4, "dongle": 4}.get(form, 5)
        sx, sy, sw, sh = {
            "wide7": (24, 24, 592, 332),
            "wide43": (44, 28, 552, 324),
            "square": (150, 20, 340, 340),
            "box3": (106, 28, 428, 324),
            "dongle": (50, 74, 540, 232),
        }.get(form, (24, 24, 592, 332))
        app_labels = ["Settings", "Store", "Files", "Wi-Fi", "Calc", "Clock", "Camera", "Notes", "Alarm", "Music", "SysMon", "HW Lab"]
        icons = ["#0A84FF", "#30D158", "#FF9F0A", "#BF5AF2", "#FF453A", "#30B0C7", "#5E5CE6", "#FFD60A"]
        pad = 18
        bar_h = 26
        dock_h = 46 if sh >= 260 else 36
        dock_w = int(sw * 0.72)
        dock_x = sx + (sw - dock_w) // 2
        dock_y = sy + sh - dock_h - 12

        # Top Tactile Slate status widget cards (opaque matte surface)
        w_y = sy + bar_h + 10
        w_h = 54 if sh >= 280 else 0
        widget_svg = ""
        if w_h:
            w_w = (sw - pad * 2 - 12) // 2
            widget_svg = f"""
  <rect x="{sx + pad}" y="{w_y}" width="{w_w}" height="{w_h}" rx="14" fill="#181E28"/>
  <text x="{sx + pad + 14}" y="{w_y + 22}" fill="#9CA8BA" font-family="system-ui,sans-serif" font-size="11" font-weight="600">DEVICE · {chip}</text>
  <text x="{sx + pad + 14}" y="{w_y + 42}" fill="#F2F5FA" font-family="system-ui,sans-serif" font-size="13" font-weight="700">{disp}</text>
  <rect x="{sx + pad + w_w + 12}" y="{w_y}" width="{w_w}" height="{w_h}" rx="14" fill="#181E28"/>
  <text x="{sx + pad + w_w + 26}" y="{w_y + 22}" fill="#9CA8BA" font-family="system-ui,sans-serif" font-size="11" font-weight="600">OFFICIAL STORE · 20MS UI</text>
  <text x="{sx + pad + w_w + 26}" y="{w_y + 42}" fill="#30D158" font-family="system-ui,sans-serif" font-size="13" font-weight="700">{app_count} Apps · TLS 1.3</text>"""

        grid_top = w_y + (w_h + 14 if w_h else 4)
        grid_h = dock_y - grid_top - 12
        rows = 2 if grid_h >= 120 else 1
        gap = 12
        icon_sz = min((sw - pad * 2 - gap * (cols - 1)) // cols, (grid_h - (rows - 1) * 26) // rows, 50)
        icon_sz = max(28, icon_sz)
        grid_w = cols * icon_sz + (cols - 1) * gap
        gx0 = sx + (sw - grid_w) // 2
        sq = []
        idx = 0
        for r in range(rows):
            for c in range(cols):
                ix = gx0 + c * (icon_sz + gap)
                iy = grid_top + r * (icon_sz + 24)
                col = icons[idx % len(icons)]
                lbl = app_labels[idx % len(app_labels)]
                rad = max(8, icon_sz // 4)
                sq.append(
                    f'<rect x="{ix}" y="{iy}" width="{icon_sz}" height="{icon_sz}" rx="{rad}" fill="{col}"/>'
                    f'<text x="{ix + icon_sz // 2}" y="{iy + icon_sz + 13}" text-anchor="middle" fill="#F2F5FA" font-family="system-ui,sans-serif" font-size="10">{lbl}</text>'
                )
                idx += 1

        d_cnt = min(4, cols)
        d_sz = max(20, dock_h - 14)
        d_gap = (dock_w - d_cnt * d_sz) // (d_cnt + 1)
        dock_icons = "".join(
            f'<rect x="{dock_x + d_gap + i * (d_sz + d_gap)}" y="{dock_y + (dock_h - d_sz) // 2}" width="{d_sz}" height="{d_sz}" rx="{max(6, d_sz // 4)}" fill="{icons[i % len(icons)]}"/>'
            for i in range(d_cnt)
        )

        body = f"""
  <rect x="{sx}" y="{sy}" width="{sw}" height="{sh}" rx="16" fill="#0E1117" stroke="#2C3646" stroke-width="1.5"/>
  <rect x="{sx}" y="{sy}" width="{sw}" height="{bar_h + 2}" rx="12" fill="#13171F"/>
  <line x1="{sx}" y1="{sy + bar_h + 2}" x2="{sx + sw}" y2="{sy + bar_h + 2}" stroke="#222A38" stroke-width="1"/>
  <text x="{sx + pad}" y="{sy + 19}" fill="#F2F5FA" font-family="system-ui,sans-serif" font-size="12" font-weight="700">09:41</text>
  <text x="{sx + sw - pad}" y="{sy + 19}" text-anchor="end" fill="#30D158" font-family="system-ui,sans-serif" font-size="11" font-weight="600">Wi-Fi · 100%</text>
  {widget_svg}
  {''.join(sq)}
  <rect x="{dock_x}" y="{dock_y}" width="{dock_w}" height="{dock_h}" rx="{dock_h // 2}" fill="#181E28" stroke="#2C3646" stroke-width="1.2"/>
  {dock_icons}"""

    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 380" role="img" aria-label="{name} UI Showcase">
  <rect width="640" height="380" fill="#0d1118"/>
  {body}
</svg>
"""


def generate_board_images(app_count: int = 31) -> int:
    BOARDS_DIR.mkdir(parents=True, exist_ok=True)
    for b in BOARDS:
        (BOARDS_DIR / f"{b['id']}.svg").write_text(render_board_svg(b), encoding="utf-8")
        (BOARDS_DIR / f"ui-{b['id']}.svg").write_text(render_board_ui_svg(b, app_count), encoding="utf-8")
    return len(BOARDS)


def load_apps() -> list[dict]:
    data = json.loads(INDEX_JSON.read_text(encoding="utf-8"))
    apps = data.get("apps", [])
    enriched = []
    for a in apps:
        eapp_path = APPS_DIR / a.get("entry", f"{a['id']}/app.eapp")
        size_b = eapp_path.stat().st_size if eapp_path.is_file() else 0
        enriched.append({
            "id": a["id"],
            "title": a["title"],
            "category": a.get("category", "utility"),
            "description": a.get("description", ""),
            "size_b": size_b,
        })
    return enriched


def load_firmware_catalog() -> dict | None:
    cat_path = FIRMWARE_DIR / "firmware-catalog.json"
    if not cat_path.is_file():
        return None
    try:
        return json.loads(cat_path.read_text(encoding="utf-8"))
    except Exception:
        return None


def render_html(apps: list[dict], fw_catalog: dict | None = None) -> str:
    live_shots = [s for s in SHOWCASE_ITEMS if (SHOTS_DIR / s["file"]).is_file()]
    live_board_ids = {s["board_id"] for s in live_shots}
    all_shots = list(live_shots)
    for b in BOARDS:
        if b["id"] not in live_board_ids:
            all_shots.append({
                "file": f"../boards/ui-{b['id']}.svg",
                "src": f"boards/ui-{b['id']}.svg",
                "title": f"{b['name']} UI Layout",
                "board": b["name"],
                "board_id": b["id"],
                "res": b["display"],
                "tag": b["tag"],
                "live": False,
                "desc": f"Adaptive Tactile Slate UI layout for {b['display']} — {b['peripherals']}.",
            })

    total_eapp_kb = sum(a["size_b"] for a in apps) / 1024.0
    categories = sorted({a["category"] for a in apps})
    p4_cnt = sum(1 for b in BOARDS if b["tag"] == "p4")
    s3_cnt = sum(1 for b in BOARDS if b["tag"] == "s3")
    board_specs = [
        {
            "id": b["id"],
            "name": b["name"],
            "chip": b["chip"],
            "display": b["display"],
            "peripherals": b["peripherals"],
            "cli": b["cli"],
        }
        for b in BOARDS
    ]

    shot_cards = []
    for idx, s in enumerate(all_shots):
        img_src = s.get("src") or f"screenshots/{s['file']}"
        is_live = bool(s.get("live"))
        badge_cls = "pill-badge live" if is_live else "pill-badge"
        badge_txt = "Live Capture" if is_live else "Native Layout"
        shot_cards.append(f"""
        <article class="glass-card shot-card" data-soc="{html.escape(s['tag'])}" data-board-id="{html.escape(s['board_id'])}" data-live="{1 if is_live else 0}" data-idx="{idx}">
          <div class="shot-frame" onclick="openLightbox('{html.escape(img_src)}', '{html.escape(s['title'])} — {html.escape(s['board'])} ({html.escape(s['res'])})')">
            <img src="{html.escape(img_src)}" alt="{html.escape(s['title'])}" loading="lazy" />
          </div>
          <div class="shot-meta">
            <div class="shot-head">
              <h3>{html.escape(s['title'])}</h3>
              <span class="{badge_cls}">{badge_txt}</span>
            </div>
            <p class="shot-board">{html.escape(s['board'])} · {html.escape(s['res'])}</p>
            <p class="shot-desc">{html.escape(s['desc'])}</p>
          </div>
        </article>""")

    showcase_board_opts = ['<option value="all">All {} Boards ({} screens)</option>'.format(len(BOARDS), len(all_shots))]
    for b in BOARDS:
        cnt = sum(1 for s in all_shots if s["board_id"] == b["id"])
        tag_lbl = "Live" if b["id"] in live_board_ids else "Preview"
        showcase_board_opts.append(
            f'<option value="{html.escape(b["id"])}">{html.escape(b["name"])} ({cnt} · {tag_lbl})</option>'
        )

    cat_buttons = [f'<button class="glass-pill active" data-cat="all" onclick="filterApps(\'all\', this)">All ({len(apps)})</button>']
    for cat in categories:
        cnt = sum(1 for a in apps if a["category"] == cat)
        cat_buttons.append(
            f'<button class="glass-pill" data-cat="{html.escape(cat)}" onclick="filterApps(\'{html.escape(cat)}\', this)">{html.escape(cat.title())} ({cnt})</button>'
        )

    app_cards = []
    for a in apps:
        app_cards.append(f"""
        <div class="smoked-card app-card" data-cat="{html.escape(a['category'])}">
          <div class="app-top">
            <span class="app-title">{html.escape(a['title'])}</span>
            <span class="app-size">{a['size_b']} B</span>
          </div>
          <div class="app-id">apps/{html.escape(a['id'])}/App.tsx · {html.escape(a['category'])}</div>
          <p class="app-desc">{html.escape(a['description'])}</p>
        </div>""")

    board_cards = []
    for b in BOARDS:
        bid = html.escape(b["id"])
        img_src = f"boards/{bid}.svg"
        live_btn = ""
        if b["live_shot"] and (SHOTS_DIR / b["live_shot"]).is_file():
            live_btn = (
                f'<button class="glass-pill sm" onclick="openLightbox(\'screenshots/{html.escape(b["live_shot"])}\', '
                f'\'{html.escape(b["name"])} — Live Hardware Capture ({html.escape(b["display"])})\')">Live Photo</button>'
            )
        board_cards.append(f"""
        <article class="glass-card board-card" data-soc="{html.escape(b['tag'])}">
          <div class="board-img-wrap" onclick="openLightbox('{img_src}', '{html.escape(b['name'])} ({html.escape(b['display'])})')">
            <img src="{img_src}" alt="{html.escape(b['name'])}" loading="lazy" />
          </div>
          <div class="board-meta">
            <div class="shot-head">
              <h3>{html.escape(b['name'])}</h3>
              <span class="pill-badge">{html.escape(b['chip'])}</span>
            </div>
            <p class="shot-board">{html.escape(b['display'])}</p>
            <p class="shot-desc">{html.escape(b['peripherals'])}</p>
            <div class="board-actions">
              <button class="glass-pill sm primary" onclick="jumpToFlash('{bid}')">Flash Board</button>
              <button class="glass-pill sm" onclick="jumpToShowcase('{bid}')">UI Showcase</button>
              {live_btn}
            </div>
          </div>
        </article>""")

    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0, viewport-fit=cover" />
  <meta name="theme-color" content="#141820" />
  <title>ESP32-OS — Bare-Metal Rust Kernel &amp; Tactile Slate React Native UI</title>
  <meta name="description" content="Bare-metal no_std Rust OS for ESP32-P4 &amp; ESP32-S3 with MCU-first Tactile Slate UI (20ms/frame), Prompt AA font, SDF vector icons, unified OS Services, React Native TSX to .eapp runtime, and Web Flasher." />
  <link rel="preconnect" href="https://fonts.googleapis.com" />
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin />
  <link href="https://fonts.googleapis.com/css2?family=Prompt:wght@400;500;600;700&display=swap" rel="stylesheet" />
  <style>
    :root {{
      --bg: #0E1117;
      --bg-mid: #13171F;
      --chrome: #13171F;
      --surface: #181E28;
      --surface-hi: #242C3A;
      --border: #2C3646;
      --divider: #222A38;
      --glass: #181E28;
      --smoked: #181E28;
      --text: #F2F5FA;
      --muted: #9CA8BA;
      --accent: #0A84FF;
      --green: #30D158;
      --orange: #FF9F0A;
    }}
    * {{ box-sizing: border-box; margin: 0; padding: 0; }}
    html, body {{ overflow-x: hidden; scroll-behavior: smooth; }}
    body {{
      font-family: "Prompt", -apple-system, BlinkMacSystemFont, "SF Pro Display", system-ui, sans-serif;
      color: var(--text);
      background: var(--bg);
      min-height: 100vh;
      line-height: 1.55;
      -webkit-font-smoothing: antialiased;
    }}
    .wrap {{ max-width: 1180px; margin: 0 auto; padding: 24px 18px 72px; }}
    .glass-card {{
      background: var(--surface);
      border-radius: 16px;
      border: 1px solid var(--border);
      box-shadow: 0 8px 24px rgba(0, 0, 0, 0.34);
    }}
    .smoked-card {{
      background: var(--surface);
      border-radius: 14px;
      border: 1px solid var(--border);
      box-shadow: 0 4px 14px rgba(0, 0, 0, 0.24);
    }}
    .glass-pill {{
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 8px;
      min-height: 44px;
      padding: 8px 16px;
      border-radius: 12px;
      background: var(--surface-hi);
      color: var(--text);
      text-decoration: none;
      font-size: 14px;
      font-weight: 500;
      white-space: nowrap;
      cursor: pointer;
      border: 1px solid var(--border);
      box-shadow: 0 4px 12px rgba(0, 0, 0, 0.24);
      transition: transform 0.16s ease, background 0.16s ease, border-color 0.16s ease;
    }}
    .glass-pill.sm {{ min-height: 44px; padding: 6px 14px; font-size: 13px; }}
    .glass-pill:hover {{ transform: translateY(-1px); background: #2B3545; border-color: #3C4A60; }}
    .glass-pill.primary, .glass-pill.active {{
      background: var(--accent);
      border-color: #2994FF;
      color: #fff;
    }}
    header.nav {{
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      padding: 10px 16px;
      margin-bottom: 32px;
      border-radius: 16px;
      background: var(--chrome);
      border-color: var(--divider);
      position: sticky;
      top: 12px;
      z-index: 20;
    }}
    .brand {{ display: flex; align-items: center; gap: 10px; font-weight: 700; font-size: 16px; letter-spacing: -0.02em; flex-shrink: 0; }}
    .brand-dot {{ width: 11px; height: 11px; border-radius: 50%; background: var(--accent); }}
    .nav-links {{ display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }}
    .hero {{ text-align: center; padding: 12px 0 36px; }}
    .hero h1 {{ font-size: clamp(28px, 6vw, 54px); font-weight: 700; letter-spacing: -0.03em; line-height: 1.12; margin-bottom: 14px; }}
    .hero p {{ max-width: 720px; margin: 0 auto 24px; color: var(--muted); font-size: clamp(15px, 2.4vw, 17px); }}
    .hero-actions {{ display: flex; justify-content: center; flex-wrap: wrap; gap: 10px; margin-bottom: 28px; }}
    .stats-grid {{
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(min(100%, 160px), 1fr));
      gap: 12px;
      margin-bottom: 42px;
    }}
    .stat-box {{ padding: 16px 14px; text-align: center; }}
    .stat-val {{ font-size: clamp(22px, 4vw, 28px); font-weight: 700; color: var(--accent); }}
    .stat-lbl {{ font-size: 12.5px; color: var(--muted); margin-top: 4px; }}
    section {{ margin-bottom: 52px; scroll-margin-top: 84px; }}
    .sec-head {{ display: flex; align-items: flex-end; justify-content: space-between; flex-wrap: wrap; gap: 12px; margin-bottom: 18px; }}
    .sec-head h2 {{ font-size: clamp(22px, 3.8vw, 28px); letter-spacing: -0.02em; }}
    .sec-head p {{ color: var(--muted); font-size: 14px; margin-top: 4px; }}
    .shots-grid {{
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(min(100%, 310px), 1fr));
      gap: 18px;
    }}
    .boards-grid {{
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(min(100%, 300px), 1fr));
      gap: 18px;
    }}
    .shot-card, .board-card {{ overflow: hidden; display: flex; flex-direction: column; }}
    .shot-frame, .board-img-wrap {{
      background: var(--bg);
      padding: 10px;
      cursor: zoom-in;
      border-bottom: 1px solid var(--divider);
    }}
    .shot-frame img, .board-img-wrap img {{
      width: 100%;
      height: auto;
      display: block;
      border-radius: 12px;
      box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
    }}
    .shot-meta, .board-meta {{ padding: 15px 16px 16px; display: flex; flex-direction: column; flex: 1; }}
    .shot-head {{ display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 4px; }}
    .shot-head h3 {{ font-size: 15.5px; font-weight: 600; }}
    .pill-badge {{
      font-size: 11px;
      font-weight: 600;
      padding: 3px 10px;
      border-radius: 999px;
      background: rgba(10, 132, 255, 0.18);
      color: #6cb8ff;
      border: 1px solid rgba(10, 132, 255, 0.34);
      white-space: nowrap;
      flex-shrink: 0;
    }}
    .pill-badge.live {{
      background: rgba(48, 209, 88, 0.18);
      color: #63e284;
      border-color: rgba(48, 209, 88, 0.36);
    }}
    .showcase-controls {{
      display: flex;
      flex-wrap: wrap;
      gap: 10px;
      align-items: center;
      margin-bottom: 18px;
    }}
    .showcase-select {{
      min-height: 44px;
      padding: 8px 14px;
      border-radius: 14px;
      background: var(--bg);
      color: var(--text);
      border: 1px solid var(--border);
      font-size: 13.5px;
      font-weight: 500;
      outline: none;
      max-width: 100%;
    }}
    .shot-board {{ font-size: 12.5px; color: var(--green); margin-bottom: 6px; font-weight: 500; }}
    .shot-desc {{ font-size: 13px; color: var(--muted); }}
    .board-actions {{ display: flex; flex-wrap: wrap; gap: 8px; margin-top: auto; padding-top: 12px; }}
    .filter-bar {{ display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 18px; }}
    .app-controls {{
      display: flex;
      flex-wrap: wrap;
      gap: 10px;
      align-items: center;
      margin-bottom: 14px;
    }}
    .app-search {{
      flex: 1 1 240px;
      min-height: 44px;
      padding: 8px 14px;
      border-radius: 14px;
      background: var(--bg);
      color: var(--text);
      border: 1px solid var(--border);
      font-size: 14px;
      outline: none;
    }}
    .app-search:focus {{ border-color: var(--accent); }}
    .apps-grid {{
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(min(100%, 230px), 1fr));
      gap: 12px;
    }}
    .app-card {{ padding: 14px 16px; }}
    .app-top {{ display: flex; justify-content: space-between; align-items: center; gap: 8px; margin-bottom: 4px; }}
    .app-title {{ font-weight: 600; font-size: 15px; }}
    .app-size {{ font-size: 12px; color: var(--orange); font-family: ui-monospace, monospace; }}
    .app-id {{ font-size: 11px; color: #79b8ff; font-family: ui-monospace, monospace; margin-bottom: 6px; }}
    .app-desc {{ font-size: 12.5px; color: var(--muted); }}
    .flasher-panel {{ padding: 22px; display: grid; grid-template-columns: 1.3fr 1fr; gap: 20px; align-items: start; }}
    .flasher-preview {{
      margin-bottom: 12px;
      border-radius: 14px;
      overflow: hidden;
      border: 1px solid var(--divider);
      background: var(--bg);
      cursor: zoom-in;
    }}
    .flasher-preview img {{ width: 100%; height: auto; display: block; }}
    .flasher-select {{
      width: 100%;
      min-height: 46px;
      padding: 11px 14px;
      border-radius: 14px;
      background: var(--bg);
      color: var(--text);
      border: 1px solid var(--border);
      font-size: 14px;
      font-weight: 500;
      margin: 10px 0 14px;
      outline: none;
    }}
    .flasher-select:focus {{ border-color: var(--accent); }}
    .flasher-meta {{ display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; margin-bottom: 12px; }}
    .flasher-kv {{ background: var(--chrome); border: 1px solid var(--divider); border-radius: 14px; padding: 10px 12px; }}
    .flasher-k {{ font-size: 11px; color: var(--muted); text-transform: uppercase; letter-spacing: 0.05em; }}
    .flasher-v {{ font-size: 13.5px; font-weight: 600; margin-top: 2px; word-break: break-word; }}
    .flasher-cta-box {{
      background: var(--chrome);
      border: 1px solid var(--border);
      border-radius: 16px;
      padding: 18px;
      display: flex;
      flex-direction: column;
      gap: 12px;
      align-items: stretch;
    }}
    .flash-cta {{
      width: 100%;
      min-height: 46px;
      padding: 12px 18px;
      font-size: 15px;
      font-weight: 700;
      cursor: pointer;
      text-align: center;
    }}
    .flasher-note {{ font-size: 12px; color: var(--muted); line-height: 1.5; word-break: break-word; }}
    .flasher-note code {{ font-family: ui-monospace, monospace; color: #9ecbff; }}
    .flasher-links {{ display: flex; flex-wrap: wrap; gap: 8px; }}
    esp-web-install-button {{ display: block; width: 100%; }}
    pre.code {{
      padding: 16px 18px;
      overflow-x: auto;
      font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
      font-size: 13px;
      color: #d6e4ff;
      line-height: 1.65;
      -webkit-overflow-scrolling: touch;
    }}
    footer {{ text-align: center; color: var(--muted); font-size: 13px; padding-top: 24px; border-top: 1px solid var(--divider); }}
    footer a {{ color: #6cb8ff; text-decoration: none; }}
    #lightbox {{
      display: none;
      position: fixed;
      inset: 0;
      z-index: 100;
      background: rgba(14, 17, 23, 0.94);
      align-items: center;
      justify-content: center;
      flex-direction: column;
      padding: 18px;
      gap: 12px;
    }}
    #lightbox.open {{ display: flex; }}
    #lightbox img {{ max-width: 94vw; max-height: 70vh; max-height: 70dvh; border-radius: 14px; box-shadow: 0 20px 50px rgba(0, 0, 0, 0.7); touch-action: pan-y; }}
    #lightbox-cap {{ color: var(--text); font-size: 14px; text-align: center; max-width: 720px; }}
    .lightbox-nav {{ display: flex; gap: 10px; flex-wrap: wrap; justify-content: center; }}

    /* Tablet & Mobile Responsive Breakpoints */
    @media (max-width: 860px) {{
      .flasher-panel {{ grid-template-columns: 1fr; padding: 16px; }}
    }}
    @media (max-width: 640px) {{
      .wrap {{ padding: 14px 12px 56px; }}
      header.nav {{
        flex-direction: column;
        align-items: stretch;
        border-radius: 16px;
        padding: 10px 12px;
        gap: 10px;
        top: 8px;
        margin-bottom: 22px;
      }}
      .nav-links {{
        flex-wrap: nowrap;
        overflow-x: auto;
        -webkit-overflow-scrolling: touch;
        scrollbar-width: none;
        padding-bottom: 2px;
      }}
      .nav-links::-webkit-scrollbar {{ display: none; }}
      .glass-pill {{ min-height: 44px; padding: 8px 14px; font-size: 13.5px; }}
      .hero-actions {{ flex-direction: column; align-items: stretch; }}
      .hero-actions .glass-pill {{ width: 100%; }}
      .stats-grid {{ grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }}
      .filter-bar {{
        flex-wrap: nowrap;
        overflow-x: auto;
        -webkit-overflow-scrolling: touch;
        scrollbar-width: none;
        padding-bottom: 4px;
      }}
      .filter-bar::-webkit-scrollbar {{ display: none; }}
      .flasher-meta {{ grid-template-columns: 1fr; }}
      .flasher-links .glass-pill {{ flex: 1 1 140px; min-width: 0; white-space: normal; text-align: center; }}
      .board-actions .glass-pill {{ flex: 1 1 120px; min-width: 0; white-space: normal; text-align: center; }}
      pre.code {{ font-size: 11.5px; padding: 14px; }}
    }}
  </style>
  <script type="module" src="https://unpkg.com/esp-web-tools@10/dist/web/install-button.js?module"></script>
</head>
<body>
  <div class="wrap">
    <header class="glass-card nav">
      <div class="brand"><span class="brand-dot"></span> ESP32-OS</div>
      <nav class="nav-links">
        <a class="glass-pill primary" href="#flash">Web Flasher</a>
        <a class="glass-pill" href="#boards">Boards ({len(BOARDS)})</a>
        <a class="glass-pill" href="#showcase">UI Showcase</a>
        <a class="glass-pill" href="#apps">Apps ({len(apps)})</a>
        <a class="glass-pill" href="https://github.com/isthaison/esp32-os/releases" target="_blank" rel="noreferrer">Releases</a>
        <a class="glass-pill" href="https://github.com/isthaison/esp32-os" target="_blank" rel="noreferrer">GitHub</a>
      </nav>
    </header>

    <section class="hero">
      <h1>Bare-Metal Rust OS.<br />Tactile Slate React Native UI.</h1>
      <p>
        ESP32-OS runs a pure <code>no_std</code> Rust kernel, unified OS Services bus, and a Mini-Yoga Flexbox + React Native Fabric UI engine directly on ESP32-P4 and ESP32-S3 hardware.
      </p>
      <div class="hero-actions">
        <a class="glass-pill primary" href="#flash">Flash ESP32-OS via USB</a>
        <a class="glass-pill" href="#boards">Browse {len(BOARDS)} Boards</a>
        <a class="glass-pill" href="#showcase">Live Screenshots</a>
        <a class="glass-pill" href="store/index.json">Official Store JSON</a>
      </div>
      <div class="stats-grid">
        <div class="glass-card stat-box"><div class="stat-val">{len(BOARDS)}</div><div class="stat-lbl">Supported ESP32 Boards</div></div>
        <div class="glass-card stat-box"><div class="stat-val">{len(apps)}</div><div class="stat-lbl">React Native TSX Apps</div></div>
        <div class="glass-card stat-box"><div class="stat-val">{total_eapp_kb:.1f} KiB</div><div class="stat-lbl">Total .eapp Ecosystem</div></div>
        <div class="glass-card stat-box"><div class="stat-val">20ms</div><div class="stat-lbl">Tactile Slate Frame Draw</div></div>
      </div>
    </section>

    <section id="flash">
      <div class="sec-head">
        <div>
          <h2>Web Flasher — Install Directly from Browser</h2>
          <p>Plug your ESP32-P4 or ESP32-S3 board into USB-C and flash the latest GitHub Release right from Chrome, Edge, or Opera — zero toolchain required.</p>
        </div>
        <span class="pill-badge" id="fw-version-badge">{html.escape((fw_catalog or {}).get("version", "Latest Release"))}</span>
      </div>
      <div class="glass-card flasher-panel">
        <div>
          <label for="board-select" style="font-size:13px;color:var(--muted);font-weight:600;">1. Select your target board</label>
          <select id="board-select" class="flasher-select" onchange="selectBoard(this.value)"></select>
          <div class="flasher-meta">
            <div class="flasher-kv"><div class="flasher-k">Chip Family</div><div class="flasher-v" id="fw-chip">—</div></div>
            <div class="flasher-kv"><div class="flasher-k">Display</div><div class="flasher-v" id="fw-display">—</div></div>
            <div class="flasher-kv"><div class="flasher-k">Image Size / Flash</div><div class="flasher-v" id="fw-size">—</div></div>
            <div class="flasher-kv"><div class="flasher-k">Peripherals</div><div class="flasher-v" id="fw-periph">—</div></div>
          </div>
          <div class="flasher-note" id="fw-sha">SHA-256: <code>—</code></div>
        </div>
        <div class="flasher-cta-box">
          <div class="flasher-preview" onclick="openBoardLightbox()">
            <img id="fw-board-img" src="boards/p4-function-ev.svg" alt="Selected board hardware" />
          </div>
          <div style="font-size:13px;color:var(--muted);font-weight:600;">2. Connect USB-C &amp; flash</div>
          <esp-web-install-button id="web-flasher-btn" manifest="">
            <button slot="activate" class="glass-pill primary flash-cta" id="flash-btn-label">Install ESP32-OS via USB</button>
            <span slot="unsupported" class="flasher-note">WebSerial requires Chrome, Edge, or Opera on desktop over HTTPS. On mobile, download the merged <code>.bin</code> below or open this page on desktop.</span>
            <span slot="not-allowed" class="flasher-note">WebSerial is only available over HTTPS.</span>
          </esp-web-install-button>
          <div class="flasher-links">
            <a class="glass-pill" id="fw-download-btn" href="https://github.com/isthaison/esp32-os/releases" target="_blank" rel="noreferrer">Download .bin</a>
            <a class="glass-pill" href="https://github.com/isthaison/esp32-os/releases" target="_blank" rel="noreferrer">All Releases</a>
          </div>
          <div class="flasher-note" id="fw-cli">CLI: <code>espflash write-bin 0x0 esp32-os.bin</code></div>
        </div>
      </div>
    </section>

    <section id="boards">
      <div class="sec-head">
        <div>
          <h2>Supported Hardware Boards ({len(BOARDS)} Boards)</h2>
          <p>Every supported ESP32-P4 and ESP32-S3 board with its display form-factor preview, peripherals, and one-click Web Flasher selector.</p>
        </div>
        <div class="filter-bar" style="margin-bottom:0">
          <button class="glass-pill active" onclick="filterBoards('all', this)">All ({len(BOARDS)})</button>
          <button class="glass-pill" onclick="filterBoards('p4', this)">ESP32-P4 ({p4_cnt})</button>
          <button class="glass-pill" onclick="filterBoards('s3', this)">ESP32-S3 ({s3_cnt})</button>
        </div>
      </div>
      <div class="boards-grid" id="boards-grid">
        {"".join(board_cards)}
      </div>
    </section>

    <section id="showcase">
      <div class="sec-head">
        <div>
          <h2>UI Showcase — Every Supported Board ({len(all_shots)} Screens)</h2>
          <p>Live framebuffer captures from connected ESP32-P4 &amp; ESP32-S3 boards plus responsive Tactile Slate UI layouts for all {len(BOARDS)} boards. Tap any screen to zoom.</p>
        </div>
      </div>
      <div class="showcase-controls">
        <div class="filter-bar" style="margin-bottom:0" id="shot-filter-bar">
          <button class="glass-pill active" onclick="filterShots('all', this)">All ({len(all_shots)})</button>
          <button class="glass-pill" onclick="filterShots('live', this)">Live Hardware ({len(live_shots)})</button>
          <button class="glass-pill" onclick="filterShots('p4', this)">ESP32-P4</button>
          <button class="glass-pill" onclick="filterShots('s3', this)">ESP32-S3</button>
        </div>
        <select id="showcase-board-select" class="showcase-select" onchange="filterShotsByBoard(this.value)">
          {"".join(showcase_board_opts)}
        </select>
      </div>
      <div class="shots-grid" id="shots-grid">
        {"".join(shot_cards)}
      </div>
    </section>

    <section id="apps">
      <div class="sec-head">
        <div>
          <h2>React Native App Ecosystem ({len(apps)} Apps)</h2>
          <p>Authored in TypeScript TSX (<code>@esp32-os/react-native</code>) with Hooks, Flexbox, and compiled into tiny <code>.eapp</code> packages.</p>
        </div>
        <span class="pill-badge" id="app-count">{len(apps)} / {len(apps)} shown</span>
      </div>
      <div class="app-controls">
        <input id="app-search" class="app-search" type="search" placeholder="Search {len(apps)} apps by name, id, or feature..." oninput="applyAppFilters()" aria-label="Search React Native apps" />
      </div>
      <div class="filter-bar">
        {"".join(cat_buttons)}
      </div>
      <div class="apps-grid" id="apps-grid">
        {"".join(app_cards)}
      </div>
    </section>

    <section id="quickstart">
      <div class="sec-head">
        <div>
          <h2>Build, Hot-Reload &amp; Auto-Capture Showcase</h2>
          <p>Compile all {len(apps)} React Native apps, hot-reload over USB serial, or build merged release binaries.</p>
        </div>
      </div>
      <div class="glass-card">
        <pre class="code"># 1. Type-check, test compiler, build &amp; validate all {len(apps)} React Native apps
tsc -p apps/tsconfig.json
python3 tools/esp32_app_sdk.py test &amp;&amp; python3 tools/esp32_app_sdk.py build all &amp;&amp; python3 tools/esp32_app_sdk.py validate all

# 2. Flash ESP32-P4 or ESP32-S3 firmware
cargo flash-p4                                   # ESP32-P4-Function-EV
source ~/export-esp.sh &amp;&amp; cargo +esp flash-s3-lcd-4-3  # Waveshare ESP32-S3-Touch-LCD-4.3

# 3. Build merged release firmware + Web Flasher manifests
python3 tools/build_release.py --version v0.1.0 --boards all --profile release
python3 tools/build_pages.py</pre>
      </div>
    </section>

    <footer>
      Built automatically by <code>tools/build_pages.py</code> · <a href="https://github.com/isthaison/esp32-os">github.com/isthaison/esp32-os</a>
    </footer>
  </div>

  <div id="lightbox" onclick="closeLightbox()">
    <img id="lightbox-img" src="" alt="" onclick="event.stopPropagation()" />
    <div id="lightbox-cap" onclick="event.stopPropagation()"></div>
    <div class="lightbox-nav" id="lightbox-nav" onclick="event.stopPropagation()">
      <button class="glass-pill sm" onclick="lightboxStep(-1)">&larr; Prev</button>
      <button class="glass-pill sm" onclick="lightboxStep(1)">Next &rarr;</button>
      <button class="glass-pill sm primary" onclick="closeLightbox()">Close</button>
    </div>
    <div style="font-size:12px;color:#9ba5b8;">Tap backdrop or press Esc to close · Arrow keys or swipe navigate</div>
  </div>

  <script>
    const INLINE_FW_CATALOG = {json.dumps(fw_catalog)};
    const INLINE_BOARD_SPECS = {json.dumps(board_specs)};
    let fwCatalog = INLINE_FW_CATALOG;
    let activeAppCat = 'all';
    let lightboxGallery = [];
    let lightboxPos = -1;

    function formatBytes(b) {{
      if (!b) return '—';
      if (b >= 1048576) return (b / 1048576).toFixed(2) + ' MB';
      return (b / 1024).toFixed(1) + ' KiB';
    }}

    function syncBoardUrl(id) {{
      try {{
        const u = new URL(window.location.href);
        u.searchParams.set('board', id);
        history.replaceState(null, '', u.toString());
      }} catch (_e) {{}}
    }}

    function setCliCmd(prefix, cmd) {{
      const el = document.getElementById('fw-cli');
      el.textContent = '';
      el.appendChild(document.createTextNode(prefix + ' '));
      const code = document.createElement('code');
      code.textContent = cmd;
      el.appendChild(code);
    }}

    function openBoardLightbox() {{
      const img = document.getElementById('fw-board-img');
      if (!img) return;
      const src = img.getAttribute('src');
      const cap = img.getAttribute('alt') || 'ESP32-OS Board';
      lightboxGallery = [{{ src, cap }}];
      lightboxPos = 0;
      showLightboxItem(src, cap);
    }}

    function selectBoard(id) {{
      const rel = (fwCatalog && fwCatalog.boards) ? (fwCatalog.boards.find(x => x.id === id) || fwCatalog.boards[0]) : null;
      const spec = INLINE_BOARD_SPECS.find(x => x.id === (rel ? rel.id : id)) || INLINE_BOARD_SPECS[0];
      const b = rel || spec;
      if (!b) return;
      document.getElementById('fw-chip').textContent = b.chipFamily || b.chip || '—';
      document.getElementById('fw-display').textContent = b.display || (spec && spec.display) || '—';
      document.getElementById('fw-periph').textContent = b.peripherals || (spec && spec.peripherals) || '—';
      document.getElementById('fw-board-img').src = 'boards/' + b.id + '.svg';
      document.getElementById('fw-board-img').alt = b.name + ' (' + (b.display || (spec && spec.display) || '') + ')';
      syncBoardUrl(b.id);
      const btn = document.getElementById('web-flasher-btn');
      const dl = document.getElementById('fw-download-btn');
      const cliBuild = (spec && spec.cli) ? spec.cli : 'cargo flash-p4';
      if (rel) {{
        document.getElementById('fw-size').textContent = formatBytes(rel.size) + ' / ' + (rel.flash_size || '16mb').toUpperCase();
        document.getElementById('fw-sha').innerHTML = 'SHA-256: <code>' + (rel.sha256 ? rel.sha256.slice(0, 24) + '…' : '—') + '</code>';
        setCliCmd('CLI:', 'espflash write-bin 0x0 ' + rel.binary);
        btn.setAttribute('manifest', 'firmware/' + rel.manifest);
        dl.href = 'firmware/' + rel.binary;
        dl.setAttribute('download', rel.binary);
        document.getElementById('flash-btn-label').textContent = 'Install ' + rel.name;
      }} else {{
        document.getElementById('fw-size').textContent = 'GitHub Release binary';
        document.getElementById('fw-sha').innerHTML = 'Release manifest loaded automatically when published on GitHub Releases.';
        setCliCmd('Source:', cliBuild);
        dl.href = 'https://github.com/isthaison/esp32-os/releases';
        dl.removeAttribute('download');
        document.getElementById('flash-btn-label').textContent = 'View ' + b.name + ' Release';
      }}
    }}

    function jumpToFlash(id) {{
      const sel = document.getElementById('board-select');
      if (Array.from(sel.options).some(o => o.value === id)) {{
        sel.value = id;
      }}
      selectBoard(id);
      document.getElementById('flash').scrollIntoView({{ behavior: 'smooth' }});
    }}

    function initialBoardId(list) {{
      try {{
        const q = new URLSearchParams(window.location.search).get('board');
        if (q && list.some(x => x.id === q)) return q;
      }} catch (_e) {{}}
      return list[0].id;
    }}

    function initFlasher(cat) {{
      const sel = document.getElementById('board-select');
      sel.innerHTML = '';
      if (!cat || !cat.boards || !cat.boards.length) {{
        INLINE_BOARD_SPECS.forEach(b => {{
          const opt = document.createElement('option');
          opt.value = b.id;
          opt.textContent = b.name + ' (' + b.chip + ' · ' + b.display + ')';
          sel.appendChild(opt);
        }});
        document.getElementById('fw-version-badge').textContent = INLINE_BOARD_SPECS.length + ' boards ready';
        document.getElementById('web-flasher-btn').style.display = 'none';
        const initId = initialBoardId(INLINE_BOARD_SPECS);
        sel.value = initId;
        selectBoard(initId);
        return;
      }}
      fwCatalog = cat;
      document.getElementById('fw-version-badge').textContent = cat.version + ' · ' + cat.boards.length + ' boards';
      document.getElementById('web-flasher-btn').style.display = 'block';
      cat.boards.forEach(b => {{
        const opt = document.createElement('option');
        opt.value = b.id;
        opt.textContent = b.name + ' (' + (b.chipFamily || b.chip) + ' · ' + b.display + ')';
        sel.appendChild(opt);
      }});
      const initId = initialBoardId(cat.boards);
      sel.value = initId;
      selectBoard(initId);
    }}

    if (fwCatalog && fwCatalog.boards && fwCatalog.boards.length) {{
      initFlasher(fwCatalog);
    }} else {{
      fetch('firmware/firmware-catalog.json')
        .then(r => r.ok ? r.json() : null)
        .then(cat => initFlasher(cat))
        .catch(() => initFlasher(null));
    }}

    function showLightboxItem(src, cap) {{
      document.getElementById('lightbox-img').src = src;
      document.getElementById('lightbox-cap').textContent = cap;
      document.getElementById('lightbox-nav').style.display = lightboxGallery.length > 1 ? 'flex' : 'none';
      document.getElementById('lightbox').classList.add('open');
    }}
    function openLightbox(src, cap) {{
      const visible = Array.from(document.querySelectorAll('#shots-grid .shot-card'))
        .filter(el => el.style.display !== 'none')
        .map(el => {{
          const img = el.querySelector('img');
          const title = el.querySelector('h3');
          const meta = el.querySelector('.shot-board');
          return {{
            src: img ? img.getAttribute('src') : '',
            cap: (title ? title.textContent : '') + (meta ? ' — ' + meta.textContent : ''),
          }};
        }});
      const idx = visible.findIndex(item => item.src === src);
      lightboxGallery = idx >= 0 ? visible : [{{ src, cap }}];
      lightboxPos = idx >= 0 ? idx : 0;
      showLightboxItem(src, cap);
    }}
    function lightboxStep(delta) {{
      if (lightboxGallery.length <= 1) return;
      lightboxPos = (lightboxPos + delta + lightboxGallery.length) % lightboxGallery.length;
      const item = lightboxGallery[lightboxPos];
      showLightboxItem(item.src, item.cap);
    }}
    function closeLightbox() {{
      document.getElementById('lightbox').classList.remove('open');
    }}
    function filterBoards(soc, btn) {{
      btn.parentElement.querySelectorAll('.glass-pill').forEach(b => b.classList.remove('active'));
      btn.classList.add('active');
      document.querySelectorAll('#boards-grid .board-card').forEach(el => {{
        el.style.display = (soc === 'all' || el.dataset.soc === soc) ? '' : 'none';
      }});
    }}
    function filterShots(mode, btn) {{
      btn.parentElement.querySelectorAll('.glass-pill').forEach(b => b.classList.remove('active'));
      btn.classList.add('active');
      document.getElementById('showcase-board-select').value = 'all';
      document.querySelectorAll('#shots-grid .shot-card').forEach(el => {{
        const ok =
          mode === 'all' ||
          (mode === 'live' && el.dataset.live === '1') ||
          el.dataset.soc === mode;
        el.style.display = ok ? '' : 'none';
      }});
    }}
    function filterShotsByBoard(boardId) {{
      document.querySelectorAll('#shot-filter-bar .glass-pill').forEach(b => b.classList.remove('active'));
      if (boardId === 'all') {{
        const first = document.querySelector('#shot-filter-bar .glass-pill');
        if (first) first.classList.add('active');
      }}
      document.querySelectorAll('#shots-grid .shot-card').forEach(el => {{
        el.style.display = (boardId === 'all' || el.dataset.boardId === boardId) ? '' : 'none';
      }});
    }}
    function jumpToShowcase(boardId) {{
      const sel = document.getElementById('showcase-board-select');
      sel.value = boardId;
      filterShotsByBoard(boardId);
      document.getElementById('showcase').scrollIntoView({{ behavior: 'smooth' }});
    }}
    function applyAppFilters() {{
      const q = (document.getElementById('app-search').value || '').trim().toLowerCase();
      const cards = document.querySelectorAll('#apps-grid .app-card');
      let shown = 0;
      cards.forEach(el => {{
        const catOk = activeAppCat === 'all' || el.dataset.cat === activeAppCat;
        const textOk = !q || el.textContent.toLowerCase().includes(q);
        const visible = catOk && textOk;
        el.style.display = visible ? '' : 'none';
        if (visible) shown++;
      }});
      document.getElementById('app-count').textContent = shown + ' / ' + cards.length + ' shown';
    }}
    function filterApps(cat, btn) {{
      activeAppCat = cat;
      btn.parentElement.querySelectorAll('.glass-pill').forEach(b => b.classList.remove('active'));
      btn.classList.add('active');
      applyAppFilters();
    }}
    document.addEventListener('keydown', e => {{
      const lb = document.getElementById('lightbox');
      if (!lb.classList.contains('open')) return;
      if (e.key === 'Escape') closeLightbox();
      else if (e.key === 'ArrowLeft') lightboxStep(-1);
      else if (e.key === 'ArrowRight') lightboxStep(1);
    }});
    let lbTouchX = null;
    const lbEl = document.getElementById('lightbox');
    if (lbEl) {{
      lbEl.addEventListener('touchstart', e => {{
        if (e.touches && e.touches.length === 1) lbTouchX = e.touches[0].clientX;
      }}, {{ passive: true }});
      lbEl.addEventListener('touchend', e => {{
        if (lbTouchX === null || !e.changedTouches || !e.changedTouches.length) return;
        const dx = e.changedTouches[0].clientX - lbTouchX;
        lbTouchX = null;
        if (Math.abs(dx) >= 45) lightboxStep(dx > 0 ? -1 : 1);
      }}, {{ passive: true }});
    }}
  </script>
</body>
</html>
"""


def publish_store(apps: list[dict]) -> int:
    """Publish apps/index.json and all compiled .eapp packages into docs/store/."""
    if STORE_DIR.exists():
        shutil.rmtree(STORE_DIR)
    STORE_DIR.mkdir(parents=True, exist_ok=True)
    shutil.copy2(INDEX_JSON, STORE_DIR / "index.json")
    published = 0
    for a in apps:
        app_id = a["id"]
        src_dir = APPS_DIR / app_id
        dst_dir = STORE_DIR / app_id
        eapp = src_dir / "app.eapp"
        if eapp.is_file():
            dst_dir.mkdir(parents=True, exist_ok=True)
            shutil.copy2(eapp, dst_dir / "app.eapp")
            manifest = src_dir / "manifest.json"
            if manifest.is_file():
                shutil.copy2(manifest, dst_dir / "manifest.json")
            published += 1
    return published


def main() -> int:
    apps = load_apps()
    fw_catalog = load_firmware_catalog()
    DOCS_DIR.mkdir(parents=True, exist_ok=True)
    boards_gen = generate_board_images(len(apps))
    published = publish_store(apps)
    out = DOCS_DIR / "index.html"
    out.write_text(render_html(apps, fw_catalog), encoding="utf-8")
    (DOCS_DIR / ".nojekyll").write_text("", encoding="utf-8")
    shots_found = sum(1 for s in SHOWCASE_ITEMS if (SHOTS_DIR / s["file"]).is_file())
    fw_count = len((fw_catalog or {}).get("boards", []))
    print(
        f"Built {out.relative_to(REPO_ROOT)} ({out.stat().st_size} B, "
        f"{boards_gen} board images, {shots_found} screenshots, {published} store apps, {fw_count} flasher images)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
