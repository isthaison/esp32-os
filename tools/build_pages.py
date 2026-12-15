#!/usr/bin/env python3
"""Generate the ESP32-OS GitHub Pages UI Showcase site (`docs/index.html`)
from `docs/screenshots/*.png`, `apps/index.json`, and `apps/*/app.eapp`.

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
STORE_DIR = DOCS_DIR / "store"
FIRMWARE_DIR = DOCS_DIR / "firmware"
APPS_DIR = REPO_ROOT / "apps"
INDEX_JSON = APPS_DIR / "index.json"

SHOWCASE_ITEMS = [
    {
        "file": "home-p4.png",
        "title": "Home Screen & Liquid Glass Dock",
        "board": "ESP32-P4-Function-EV",
        "res": "1024×600 MIPI-DSI",
        "tag": "p4",
        "desc": "6-column squircle AppGrid, smoked translucent Wi-Fi/Storage widgets, and a floating Capsule Liquid Glass Dock rendered in bare-metal Rust.",
    },
    {
        "file": "control-p4.png",
        "title": "Control Center",
        "board": "ESP32-P4-Function-EV",
        "res": "1024×600 MIPI-DSI",
        "tag": "p4",
        "desc": "Real-time 60 FPS brightness & ES8311 volume sliders, vibrant glass action tiles, and 45° diagonal-rim Capsule controls.",
    },
    {
        "file": "settings-p4.png",
        "title": "Modular Settings",
        "board": "ESP32-P4-Function-EV",
        "res": "1024×600 MIPI-DSI",
        "tag": "p4",
        "desc": "Multi-screen React Native Navigator with quiet smoked-glass content rows, Capsule < Home pill, and live OS service telemetry.",
    },
    {
        "file": "calc-p4.png",
        "title": "Calculator (React Native VM)",
        "board": "ESP32-P4-Function-EV",
        "res": "1024×600 MIPI-DSI",
        "tag": "p4",
        "desc": "Compiled from TypeScript TSX into a 3.3 KiB .eapp bytecode package executed by the per-app Mini-VM & Mini-Yoga Flexbox engine.",
    },
    {
        "file": "home-s3.png",
        "title": "Waveshare 4.3\" Home Screen",
        "board": "Waveshare ESP32-S3-Touch-LCD-4.3",
        "res": "800×480 RGB565",
        "tag": "s3",
        "desc": "Zero-drift 14 MHz RGB LCD driven by an IRAM ping-pong SRAM bounce buffer with GT911 capacitive touch and FAT32 MicroSD.",
    },
    {
        "file": "store-s3.png",
        "title": "App Store & SD Sideload",
        "board": "Waveshare ESP32-S3-Touch-LCD-4.3",
        "res": "800×480 RGB565",
        "tag": "s3",
        "desc": "Over-the-air HTTP .eapp repository sync, Flash /apps package manager, and offline SD card sideloading.",
    },
]

BOARDS = [
    ("ESP32-P4-Function-EV", "ESP32-P4", "7\" 1024×600 MIPI-DSI", "GT911, ES8311, SC2336 CSI, C6 Wi-Fi/BLE"),
    ("Waveshare ESP32-S3-Touch-LCD-4.3", "ESP32-S3", "4.3\" 800×480 RGB565", "GT911, CH422G, MicroSD, SRAM Bounce Buffer"),
    ("ESP32-S3-LCD-EV-Board v1.5", "ESP32-S3", "480×480 RGB565", "FT5x06, TCA9554, Wi-Fi/BLE"),
    ("Waveshare ESP32-P4-Module-DEV-KIT 7B", "ESP32-P4", "7\" 1024×600 MIPI-DSI", "EK79007, GT911, C6 SDIO"),
    ("Guition JC1060P470C", "ESP32-P4", "7\" 1024×600 MIPI-DSI", "JD9165BA, GT911, ES8311"),
    ("Waveshare ESP32-S3-Touch-LCD-7", "ESP32-S3", "7\" 800×480 RGB565", "GT911, CH422G, 8MB Octal PSRAM"),
    ("LilyGO T-Display-S3 Touch", "ESP32-S3", "1.9\" 320×170 I80", "CST816S, LiPo Battery ADC"),
    ("ESP32-S3-BOX-3", "ESP32-S3", "2.4\" 320×240 SPI", "ILI9342C, GT911, Audio"),
]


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
    shots = [s for s in SHOWCASE_ITEMS if (SHOTS_DIR / s["file"]).is_file()]
    total_eapp_kb = sum(a["size_b"] for a in apps) / 1024.0
    categories = sorted({a["category"] for a in apps})

    shot_cards = []
    for idx, s in enumerate(shots):
        shot_cards.append(f"""
        <article class="glass-card shot-card" data-board="{html.escape(s['tag'])}" data-idx="{idx}">
          <div class="shot-frame" onclick="openLightbox('screenshots/{html.escape(s['file'])}', '{html.escape(s['title'])} — {html.escape(s['board'])} ({html.escape(s['res'])})')">
            <img src="screenshots/{html.escape(s['file'])}" alt="{html.escape(s['title'])}" loading="lazy" />
          </div>
          <div class="shot-meta">
            <div class="shot-head">
              <h3>{html.escape(s['title'])}</h3>
              <span class="pill-badge">{html.escape(s['res'])}</span>
            </div>
            <p class="shot-board">{html.escape(s['board'])}</p>
            <p class="shot-desc">{html.escape(s['desc'])}</p>
          </div>
        </article>""")

    cat_buttons = ['<button class="glass-pill active" data-cat="all" onclick="filterApps(\'all\', this)">All ({})</button>'.format(len(apps))]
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

    board_rows = []
    for name, chip, disp, periph in BOARDS:
        board_rows.append(f"""
        <tr>
          <td><strong>{html.escape(name)}</strong></td>
          <td><span class="pill-badge">{html.escape(chip)}</span></td>
          <td>{html.escape(disp)}</td>
          <td class="muted">{html.escape(periph)}</td>
        </tr>""")

    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>ESP32-OS — Bare-Metal Rust Kernel &amp; Liquid Glass React Native UI</title>
  <meta name="description" content="Bare-metal no_std Rust OS for ESP32-P4 &amp; ESP32-S3 with Apple WWDC25 Liquid Glass UI, unified OS Services, and React Native TSX to .eapp runtime." />
  <style>
    :root {{
      --bg: #141820;
      --bg-mid: #1c222e;
      --glass: rgba(40, 46, 60, 0.72);
      --smoked: rgba(34, 39, 50, 0.78);
      --text: #f5f7fb;
      --muted: #9ba5b8;
      --accent: #0a84ff;
      --green: #30d158;
      --orange: #ff9f0a;
    }}
    * {{ box-sizing: border-box; margin: 0; padding: 0; }}
    body {{
      font-family: -apple-system, BlinkMacSystemFont, "SF Pro Display", "Inter", system-ui, sans-serif;
      color: var(--text);
      background: linear-gradient(160deg, #121722 0%, #1c2436 48%, #122132 100%);
      min-height: 100vh;
      line-height: 1.55;
      -webkit-font-smoothing: antialiased;
    }}
    .wrap {{ max-width: 1180px; margin: 0 auto; padding: 28px 20px 80px; }}
    .glass-card {{
      background: var(--glass);
      backdrop-filter: blur(22px) saturate(140%);
      -webkit-backdrop-filter: blur(22px) saturate(140%);
      border-radius: 22px;
      border: 1px solid rgba(255, 255, 255, 0.14);
      border-top-color: rgba(255, 255, 255, 0.36);
      border-left-color: rgba(255, 255, 255, 0.24);
      border-bottom-color: rgba(255, 255, 255, 0.22);
      box-shadow: 0 14px 34px rgba(0, 0, 0, 0.42), inset 0 1px 0 rgba(255, 255, 255, 0.12);
    }}
    .smoked-card {{
      background: var(--smoked);
      border-radius: 16px;
      border: 1px solid rgba(255, 255, 255, 0.09);
      border-top-color: rgba(255, 255, 255, 0.18);
      box-shadow: 0 6px 18px rgba(0, 0, 0, 0.26);
    }}
    .glass-pill {{
      display: inline-flex;
      align-items: center;
      gap: 8px;
      padding: 9px 18px;
      border-radius: 999px;
      background: rgba(44, 50, 64, 0.78);
      color: var(--text);
      text-decoration: none;
      font-size: 14px;
      font-weight: 500;
      cursor: pointer;
      border: 1px solid rgba(255, 255, 255, 0.16);
      border-top-color: rgba(255, 255, 255, 0.42);
      border-left-color: rgba(255, 255, 255, 0.28);
      border-bottom-color: rgba(255, 255, 255, 0.26);
      box-shadow: 0 8px 20px rgba(0, 0, 0, 0.34);
      transition: transform 0.16s ease, background 0.16s ease;
    }}
    .glass-pill:hover {{ transform: translateY(-1px); background: rgba(56, 64, 82, 0.88); }}
    .glass-pill.primary, .glass-pill.active {{
      background: linear-gradient(180deg, #1f93ff 0%, #0a84ff 100%);
      border-color: rgba(255, 255, 255, 0.34);
      color: #fff;
    }}
    header.nav {{
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 16px;
      padding: 12px 18px;
      margin-bottom: 36px;
      border-radius: 999px;
      position: sticky;
      top: 14px;
      z-index: 20;
    }}
    .brand {{ display: flex; align-items: center; gap: 10px; font-weight: 700; font-size: 17px; letter-spacing: -0.02em; }}
    .brand-dot {{ width: 12px; height: 12px; border-radius: 50%; background: var(--accent); box-shadow: 0 0 12px var(--accent); }}
    .nav-links {{ display: flex; flex-wrap: wrap; gap: 8px; }}
    .hero {{ text-align: center; padding: 18px 0 42px; }}
    .hero h1 {{ font-size: clamp(32px, 5vw, 54px); font-weight: 700; letter-spacing: -0.03em; margin-bottom: 14px; }}
    .hero p {{ max-width: 720px; margin: 0 auto 24px; color: var(--muted); font-size: 17px; }}
    .hero-actions {{ display: flex; justify-content: center; flex-wrap: wrap; gap: 12px; margin-bottom: 32px; }}
    .stats-grid {{
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
      gap: 14px;
      margin-bottom: 48px;
    }}
    .stat-box {{ padding: 18px; text-align: center; }}
    .stat-val {{ font-size: 28px; font-weight: 700; color: var(--accent); }}
    .stat-lbl {{ font-size: 13px; color: var(--muted); margin-top: 4px; }}
    section {{ margin-bottom: 56px; }}
    .sec-head {{ display: flex; align-items: flex-end; justify-content: space-between; flex-wrap: wrap; gap: 12px; margin-bottom: 20px; }}
    .sec-head h2 {{ font-size: 26px; letter-spacing: -0.02em; }}
    .sec-head p {{ color: var(--muted); font-size: 14px; }}
    .shots-grid {{
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(330px, 1fr));
      gap: 20px;
    }}
    .shot-card {{ overflow: hidden; display: flex; flex-direction: column; }}
    .shot-frame {{
      background: #0d1118;
      padding: 12px;
      cursor: zoom-in;
      border-bottom: 1px solid rgba(255, 255, 255, 0.08);
    }}
    .shot-frame img {{
      width: 100%;
      height: auto;
      display: block;
      border-radius: 12px;
      box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
    }}
    .shot-meta {{ padding: 16px 18px 18px; }}
    .shot-head {{ display: flex; align-items: center; justify-content: space-between; gap: 10px; margin-bottom: 4px; }}
    .shot-head h3 {{ font-size: 16px; font-weight: 600; }}
    .pill-badge {{
      font-size: 11px;
      font-weight: 600;
      padding: 3px 10px;
      border-radius: 999px;
      background: rgba(10, 132, 255, 0.18);
      color: #6cb8ff;
      border: 1px solid rgba(10, 132, 255, 0.34);
      white-space: nowrap;
    }}
    .shot-board {{ font-size: 12px; color: var(--green); margin-bottom: 8px; font-weight: 500; }}
    .shot-desc {{ font-size: 13px; color: var(--muted); }}
    .filter-bar {{ display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 18px; }}
    .apps-grid {{
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
      gap: 12px;
    }}
    .app-card {{ padding: 14px 16px; }}
    .app-top {{ display: flex; justify-content: space-between; align-items: center; gap: 8px; margin-bottom: 4px; }}
    .app-title {{ font-weight: 600; font-size: 15px; }}
    .app-size {{ font-size: 12px; color: var(--orange); font-family: ui-monospace, monospace; }}
    .app-id {{ font-size: 11px; color: #79b8ff; font-family: ui-monospace, monospace; margin-bottom: 6px; }}
    .app-desc {{ font-size: 12.5px; color: var(--muted); }}
    .table-wrap {{ overflow-x: auto; padding: 8px 16px; }}
    .flasher-panel {{ padding: 26px 26px 24px; display: grid; grid-template-columns: 1.35fr 1fr; gap: 22px; align-items: center; }}
    @media (max-width: 820px) {{ .flasher-panel {{ grid-template-columns: 1fr; }} }}
    .flasher-select {{
      width: 100%;
      padding: 12px 14px;
      border-radius: 14px;
      background: rgba(18, 22, 32, 0.85);
      color: var(--text);
      border: 1px solid rgba(255, 255, 255, 0.18);
      font-size: 14px;
      font-weight: 500;
      margin: 10px 0 14px;
      outline: none;
    }}
    .flasher-select:focus {{ border-color: var(--accent); }}
    .flasher-meta {{ display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; margin-bottom: 14px; }}
    .flasher-kv {{ background: rgba(16, 20, 30, 0.55); border: 1px solid rgba(255, 255, 255, 0.08); border-radius: 12px; padding: 10px 12px; }}
    .flasher-k {{ font-size: 11px; color: var(--muted); text-transform: uppercase; letter-spacing: 0.05em; }}
    .flasher-v {{ font-size: 13.5px; font-weight: 600; margin-top: 2px; word-break: break-word; }}
    .flasher-cta-box {{
      background: rgba(16, 22, 34, 0.62);
      border: 1px solid rgba(255, 255, 255, 0.12);
      border-radius: 18px;
      padding: 20px;
      display: flex;
      flex-direction: column;
      gap: 12px;
      align-items: stretch;
    }}
    .flash-cta {{
      width: 100%;
      padding: 13px 20px;
      font-size: 15px;
      font-weight: 700;
      cursor: pointer;
      text-align: center;
    }}
    .flasher-note {{ font-size: 12px; color: var(--muted); line-height: 1.5; }}
    .flasher-note code {{ font-family: ui-monospace, monospace; color: #9ecbff; }}
    .flasher-links {{ display: flex; flex-wrap: wrap; gap: 8px; }}
    esp-web-install-button {{ display: block; width: 100%; }}
    table {{ width: 100%; border-collapse: collapse; font-size: 14px; }}
    th, td {{ text-align: left; padding: 12px 10px; border-bottom: 1px solid rgba(255, 255, 255, 0.08); }}
    th {{ color: var(--muted); font-weight: 600; font-size: 12px; text-transform: uppercase; letter-spacing: 0.05em; }}
    td.muted {{ color: var(--muted); }}
    pre.code {{
      padding: 18px 20px;
      overflow-x: auto;
      font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
      font-size: 13px;
      color: #d6e4ff;
      line-height: 1.65;
    }}
    footer {{ text-align: center; color: var(--muted); font-size: 13px; padding-top: 24px; border-top: 1px solid rgba(255, 255, 255, 0.08); }}
    footer a {{ color: #6cb8ff; text-decoration: none; }}
    #lightbox {{
      display: none;
      position: fixed;
      inset: 0;
      z-index: 100;
      background: rgba(8, 11, 18, 0.88);
      backdrop-filter: blur(12px);
      align-items: center;
      justify-content: center;
      flex-direction: column;
      padding: 24px;
      gap: 14px;
    }}
    #lightbox.open {{ display: flex; }}
    #lightbox img {{ max-width: 96vw; max-height: 82vh; border-radius: 14px; box-shadow: 0 20px 50px rgba(0, 0, 0, 0.7); }}
    #lightbox-cap {{ color: var(--text); font-size: 14px; }}
  </style>
  <script type="module" src="https://unpkg.com/esp-web-tools@10/dist/web/install-button.js?module"></script>
</head>
<body>
  <div class="wrap">
    <header class="glass-card nav">
      <div class="brand"><span class="brand-dot"></span> ESP32-OS</div>
      <nav class="nav-links">
        <a class="glass-pill primary" href="#flash">Web Flasher</a>
        <a class="glass-pill" href="#showcase">UI Showcase</a>
        <a class="glass-pill" href="#apps">Apps ({len(apps)})</a>
        <a class="glass-pill" href="#boards">Boards</a>
        <a class="glass-pill" href="https://github.com/isthaison/esp32-os/releases" target="_blank" rel="noreferrer">Releases</a>
        <a class="glass-pill" href="https://github.com/isthaison/esp32-os" target="_blank" rel="noreferrer">GitHub</a>
      </nav>
    </header>

    <section class="hero">
      <h1>Bare-Metal Rust OS.<br />Liquid Glass React Native UI.</h1>
      <p>
        ESP32-OS runs a pure <code>no_std</code> Rust kernel, unified OS Services bus, and a Mini-Yoga Flexbox + React Native Fabric UI engine directly on ESP32-P4 and ESP32-S3 hardware — captured live below at native resolution.
      </p>
      <div class="hero-actions">
        <a class="glass-pill primary" href="#flash">Flash ESP32-OS via USB</a>
        <a class="glass-pill" href="#showcase">Live Screenshots</a>
        <a class="glass-pill" href="store/index.json">Official Store JSON</a>
        <a class="glass-pill" href="https://github.com/isthaison/esp32-os/releases" target="_blank" rel="noreferrer">GitHub Releases</a>
      </div>
      <div class="stats-grid">
        <div class="glass-card stat-box"><div class="stat-val">{len(apps)}</div><div class="stat-lbl">React Native TSX Apps</div></div>
        <div class="glass-card stat-box"><div class="stat-val">{total_eapp_kb:.1f} KiB</div><div class="stat-lbl">Total Compiled .eapp Size</div></div>
        <div class="glass-card stat-box"><div class="stat-val">14</div><div class="stat-lbl">Unified OS Services</div></div>
        <div class="glass-card stat-box"><div class="stat-val">60 FPS</div><div class="stat-lbl">Zero-Drift DSI &amp; RGB DMA</div></div>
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
          <div style="font-size:13px;color:var(--muted);font-weight:600;">2. Connect USB-C &amp; flash</div>
          <esp-web-install-button id="web-flasher-btn" manifest="">
            <button slot="activate" class="glass-pill primary flash-cta" id="flash-btn-label">Install ESP32-OS via USB</button>
            <span slot="unsupported" class="flasher-note">WebSerial requires Chrome, Edge, or Opera on desktop over HTTPS. You can still download the merged <code>.bin</code> below.</span>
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

    <section id="showcase">
      <div class="sec-head">
        <div>
          <h2>Live Hardware UI Showcase</h2>
          <p>Captured directly from real ESP32-P4 (1024×600) &amp; Waveshare ESP32-S3 (800×480) framebuffers. Click any screen to zoom.</p>
        </div>
        <div class="filter-bar" style="margin-bottom:0">
          <button class="glass-pill active" onclick="filterShots('all', this)">All Boards ({len(shots)})</button>
          <button class="glass-pill" onclick="filterShots('p4', this)">ESP32-P4 (1024×600)</button>
          <button class="glass-pill" onclick="filterShots('s3', this)">ESP32-S3 (800×480)</button>
        </div>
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
      </div>
      <div class="filter-bar">
        {"".join(cat_buttons)}
      </div>
      <div class="apps-grid" id="apps-grid">
        {"".join(app_cards)}
      </div>
    </section>

    <section id="boards">
      <div class="sec-head">
        <div>
          <h2>Supported Hardware Boards</h2>
          <p>Unified Device-Tree board manifests across ESP32-P4 MIPI-DSI, ESP32-S3 RGB LCD, and compact SPI/I80 panels.</p>
        </div>
      </div>
      <div class="glass-card table-wrap">
        <table>
          <thead><tr><th>Board</th><th>SoC</th><th>Display</th><th>Integrated Peripherals</th></tr></thead>
          <tbody>
            {"".join(board_rows)}
          </tbody>
        </table>
      </div>
    </section>

    <section id="quickstart">
      <div class="sec-head">
        <div>
          <h2>Build, Hot-Reload &amp; Auto-Capture Showcase</h2>
          <p>Compile all 30 React Native apps, hot-reload over USB serial, or refresh this showcase directly from connected boards.</p>
        </div>
      </div>
      <div class="glass-card">
        <pre class="code"># 1. Type-check, test compiler, build &amp; validate all 30 React Native apps
tsc -p apps/tsconfig.json
python3 tools/esp32_app_sdk.py test &amp;&amp; python3 tools/esp32_app_sdk.py build all &amp;&amp; python3 tools/esp32_app_sdk.py validate all

# 2. Flash ESP32-P4 or ESP32-S3 firmware
cargo run --release                              # ESP32-P4-Function-EV
source ~/export-esp.sh &amp;&amp; cargo +esp run-waveshare-s3-4-3  # Waveshare ESP32-S3-Touch-LCD-4.3

# 3. Auto-capture fresh UI screenshots from connected boards &amp; rebuild GitHub Pages
python3 tools/capture_showcase.py
python3 tools/build_pages.py</pre>
      </div>
    </section>

    <footer>
      Built automatically by <code>tools/build_pages.py</code> · <a href="https://github.com/isthaison/esp32-os">github.com/isthaison/esp32-os</a>
    </footer>
  </div>

  <div id="lightbox" onclick="this.classList.remove('open')">
    <img id="lightbox-img" src="" alt="" />
    <div id="lightbox-cap"></div>
  </div>

  <script>
    const INLINE_FW_CATALOG = {json.dumps(fw_catalog)};
    let fwCatalog = INLINE_FW_CATALOG;

    function formatBytes(b) {{
      if (!b) return '—';
      if (b >= 1048576) return (b / 1048576).toFixed(2) + ' MB';
      return (b / 1024).toFixed(1) + ' KiB';
    }}

    function selectBoard(id) {{
      if (!fwCatalog || !fwCatalog.boards || !fwCatalog.boards.length) return;
      const b = fwCatalog.boards.find(x => x.id === id) || fwCatalog.boards[0];
      document.getElementById('fw-chip').textContent = b.chipFamily || b.chip || '—';
      document.getElementById('fw-display').textContent = b.display || '—';
      document.getElementById('fw-size').textContent = formatBytes(b.size) + ' / ' + (b.flash_size || '16mb').toUpperCase();
      document.getElementById('fw-periph').textContent = b.peripherals || '—';
      document.getElementById('fw-sha').innerHTML = 'SHA-256: <code>' + (b.sha256 ? b.sha256.slice(0, 24) + '…' : '—') + '</code>';
      document.getElementById('fw-cli').innerHTML = 'CLI: <code>espflash write-bin 0x0 ' + b.binary + '</code>';
      const btn = document.getElementById('web-flasher-btn');
      btn.setAttribute('manifest', 'firmware/' + b.manifest);
      const dl = document.getElementById('fw-download-btn');
      dl.href = 'firmware/' + b.binary;
      dl.setAttribute('download', b.binary);
      document.getElementById('flash-btn-label').textContent = 'Install ' + b.name;
    }}

    function initFlasher(cat) {{
      const sel = document.getElementById('board-select');
      sel.innerHTML = '';
      if (!cat || !cat.boards || !cat.boards.length) {{
        const opt = document.createElement('option');
        opt.textContent = 'No published firmware release found yet — see GitHub Releases';
        sel.appendChild(opt);
        document.getElementById('fw-version-badge').textContent = 'Publish v0.1.0 Release';
        document.getElementById('web-flasher-btn').style.display = 'none';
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
      selectBoard(cat.boards[0].id);
    }}

    if (fwCatalog && fwCatalog.boards && fwCatalog.boards.length) {{
      initFlasher(fwCatalog);
    }} else {{
      fetch('firmware/firmware-catalog.json')
        .then(r => r.ok ? r.json() : null)
        .then(cat => initFlasher(cat))
        .catch(() => initFlasher(null));
    }}

    function openLightbox(src, cap) {{
      document.getElementById('lightbox-img').src = src;
      document.getElementById('lightbox-cap').textContent = cap;
      document.getElementById('lightbox').classList.add('open');
    }}
    function filterShots(tag, btn) {{
      btn.parentElement.querySelectorAll('.glass-pill').forEach(b => b.classList.remove('active'));
      btn.classList.add('active');
      document.querySelectorAll('#shots-grid .shot-card').forEach(el => {{
        el.style.display = (tag === 'all' || el.dataset.board === tag) ? '' : 'none';
      }});
    }}
    function filterApps(cat, btn) {{
      btn.parentElement.querySelectorAll('.glass-pill').forEach(b => b.classList.remove('active'));
      btn.classList.add('active');
      document.querySelectorAll('#apps-grid .app-card').forEach(el => {{
        el.style.display = (cat === 'all' || el.dataset.cat === cat) ? '' : 'none';
      }});
    }}
    document.addEventListener('keydown', e => {{
      if (e.key === 'Escape') document.getElementById('lightbox').classList.remove('open');
    }});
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
    published = publish_store(apps)
    out = DOCS_DIR / "index.html"
    out.write_text(render_html(apps, fw_catalog), encoding="utf-8")
    (DOCS_DIR / ".nojekyll").write_text("", encoding="utf-8")
    shots_found = sum(1 for s in SHOWCASE_ITEMS if (SHOTS_DIR / s["file"]).is_file())
    fw_count = len((fw_catalog or {}).get("boards", []))
    print(f"Built {out.relative_to(REPO_ROOT)} ({out.stat().st_size} B, {shots_found} screenshots, {published} store apps, {fw_count} flasher images)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
