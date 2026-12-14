"""
ESP32-OS Studio — All-in-One PC Desktop App
------------------------------------------
1. Live USB Remote & GUI Screen Mirror (Click=TAP, Drag=SWIPE, Keyboard=KEY)
2. Build & Flash (Auto-detects USB VID_303A and UART CP210x/CH340 ports)
3. Environment Setup (Checks & installs rustup/espup, espflash, pyserial, pillow)
4. Serial Shell Monitor
5. Embedded MCP Server (HTTP + stdio bridge for coding agents)
"""

import base64
import json
import os
import queue
import re
import shutil
import subprocess
import sys
import threading
import time
import tkinter as tk
from tkinter import ttk

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from esp32_os_mcp import (
    DEFAULT_MCP_HOST,
    DEFAULT_MCP_PORT,
    TOOLS_SPEC,
    Esp32McpCore,
    Esp32McpHttpServer,
    build_mcp_config_http,
    build_mcp_config_stdio,
)

REPO_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
LOCAL_APPDATA = os.environ.get("LOCALAPPDATA", os.path.expanduser("~"))
TARGET_DIR = os.path.join(LOCAL_APPDATA, "esp32-os-target")
USER_PROFILE = os.environ.get("USERPROFILE", os.path.expanduser("~"))


def list_serial_ports():
    """Return list of dicts: {port, desc, kind} using pyserial or PowerShell fallback."""
    ports = []
    try:
        from serial.tools import list_ports

        for p in list_ports.comports():
            hwid = (p.hwid or "").upper()
            kind = "USB" if "303A" in hwid else ("UART" if any(v in hwid for v in ("10C4", "1A86", "0403")) else "COM")
            ports.append({"port": p.device, "desc": p.description or p.device, "kind": kind})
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
                kind = "USB" if "VID_303A" in upper else ("UART" if any(v in upper for v in ("VID_10C4", "VID_1A86", "VID_0403")) else "COM")
                ports.append({"port": dev, "desc": line.split("|")[0].strip(), "kind": kind})
    except Exception:
        pass
    return ports


class Esp32OsStudio:
    def __init__(self, root: tk.Tk):
        self.root = root
        self.root.title("ESP32-OS Studio — Setup • Build • Flash • USB Remote • MCP")
        self.root.geometry("1120x690")
        self.root.configure(bg="#0c121a")

        self.log_q = queue.Queue()
        self.serial_lock = threading.Lock()
        self.ser = None
        self.uart_mode = True
        self.connected_port = None
        self.auto_refresh = tk.BooleanVar(value=True)
        self.busy_frame = False
        self.busy_reload = False
        self.watch_app_var = tk.BooleanVar(value=False)
        self._watch_last_mtime = 0.0
        self._watch_last_app = ""
        self.photo = None
        self.drag_start = None
        self.proc = None

        self.mcp_port_var = tk.StringVar(value=str(DEFAULT_MCP_PORT))
        self.mcp_core = Esp32McpCore(studio_bridge=self, on_log=self.log)
        self.mcp_server = None

        self._style_ui()
        self._build_layout()
        self.refresh_ports()
        self.check_env()
        self.start_mcp_server()
        self.root.protocol("WM_DELETE_WINDOW", self._on_close)
        self.root.after(100, self._drain_logs)
        self.root.after(150, self._bring_to_front)
        self.root.after(350, self._auto_connect_on_start)
        self.root.after(1200, self._auto_frame_tick)
        self.root.after(1000, self._refresh_mcp_status)
        self.root.after(600, self._watch_app_tick)

    def _bring_to_front(self):
        try:
            self.root.deiconify()
            self.root.lift()
            self.root.attributes("-topmost", True)
            self.root.focus_force()
            self.root.after(300, lambda: self.root.attributes("-topmost", False))
        except Exception:
            pass

    def _auto_connect_on_start(self):
        if not self.ser and self.port_combo["values"]:
            best = self.port_var.get()
            if "[USB]" in best or "[UART]" in best:
                self.toggle_connect()

    def _style_ui(self):
        style = ttk.Style()
        style.theme_use("clam")
        style.configure("TNotebook", background="#0c121a", borderwidth=0)
        style.configure("TNotebook.Tab", background="#161f2b", foreground="#94a2b4", padding=[12, 6])
        style.map("TNotebook.Tab", background=[("selected", "#0e6059")], foreground=[("selected", "#e6edf3")])

    def _build_layout(self):
        # Top bar
        top = tk.Frame(self.root, bg="#111822", height=44)
        top.pack(fill="x", padx=8, pady=(8, 4))

        tk.Label(top, text="ESP32-OS STUDIO", fg="#2dd4bf", bg="#111822", font=("Segoe UI", 12, "bold")).pack(side="left", padx=10)

        tk.Label(top, text="Port:", fg="#94a2b4", bg="#111822").pack(side="left", padx=(16, 4))
        self.port_var = tk.StringVar(value="COM3")
        self.port_combo = ttk.Combobox(top, textvariable=self.port_var, width=28, state="readonly")
        self.port_combo.pack(side="left", padx=4)

        tk.Button(top, text="Scan Ports", command=self.refresh_ports, bg="#1e293b", fg="#e6edf3", relief="flat", padx=8).pack(side="left", padx=4)
        self.conn_btn = tk.Button(top, text="Connect Remote", command=self.toggle_connect, bg="#0e6059", fg="#e6edf3", relief="flat", padx=10)
        self.conn_btn.pack(side="left", padx=4)

        self.status_lbl = tk.Label(top, text="Disconnected", fg="#fbbf24", bg="#111822", font=("Consolas", 10))
        self.status_lbl.pack(side="right", padx=10)

        # Main split
        main = tk.Frame(self.root, bg="#0c121a")
        main.pack(fill="both", expand=True, padx=8, pady=4)

        # Left: Live GUI Mirror & Remote Controls
        left = tk.Frame(main, bg="#111822", width=500)
        left.pack(side="left", fill="y", padx=(0, 8))

        hdr = tk.Frame(left, bg="#111822")
        hdr.pack(fill="x", padx=8, pady=6)
        tk.Label(hdr, text="LIVE DEVICE GUI (USB REMOTE)", fg="#60a5fa", bg="#111822", font=("Segoe UI", 10, "bold")).pack(side="left")
        tk.Checkbutton(hdr, text="Auto 1.2s", variable=self.auto_refresh, bg="#111822", fg="#94a2b4", selectcolor="#1e293b").pack(side="right")

        self.canvas = tk.Canvas(left, width=480, height=480, bg="#080c12", highlightthickness=1, highlightbackground="#202d3b")
        self.canvas.pack(padx=8, pady=4)
        self.img_item = self.canvas.create_image(0, 0, anchor="nw")
        self.canvas.create_text(240, 240, text="Click 'Connect Remote' to view & control GUI", fill="#607080", font=("Segoe UI", 11))
        self.canvas.bind("<ButtonPress-1>", self._on_press)
        self.canvas.bind("<ButtonRelease-1>", self._on_release)
        self.root.bind("<Key>", self._on_key)

        qbar = tk.Frame(left, bg="#111822")
        qbar.pack(fill="x", padx=8, pady=6)
        for lbl, cmd in [
            ("Home", "SCREEN dashboard"),
            ("Apps", "SCREEN apps"),
            ("Maps", "SCREEN maps"),
            ("Wi-Fi", "SCREEN wifi"),
            ("BT", "SCREEN bluetooth"),
            ("Theme", "SCREEN theme"),
            ("Lang", "SCREEN language"),
            ("Refresh", None),
        ]:
            action = self.refresh_frame_async if cmd is None else (lambda c=cmd: self.send_remote_async(c))
            tk.Button(qbar, text=lbl, command=action, bg="#1e293b", fg="#e6edf3", relief="flat", padx=7, pady=4).pack(side="left", padx=2)

        # Right: Notebook (Build & Flash, Environment Setup, Serial Console)
        right = tk.Frame(main, bg="#0c121a")
        right.pack(side="left", fill="both", expand=True)

        nb = ttk.Notebook(right)
        nb.pack(fill="both", expand=True)

        tab_bf = tk.Frame(nb, bg="#111822")
        tab_apps = tk.Frame(nb, bg="#111822")
        tab_env = tk.Frame(nb, bg="#111822")
        tab_ser = tk.Frame(nb, bg="#111822")
        tab_mcp = tk.Frame(nb, bg="#111822")
        nb.add(tab_bf, text="Build & Flash")
        nb.add(tab_apps, text="Apps (Hot Reload)")
        nb.add(tab_env, text="Environment Setup")
        nb.add(tab_ser, text="Serial Shell")
        nb.add(tab_mcp, text="MCP Server")

        self._build_flash_tab(tab_bf)
        self._build_apps_tab(tab_apps)
        self._build_env_tab(tab_env)
        self._build_serial_tab(tab_ser)
        self._build_mcp_tab(tab_mcp)

        # Shared Output Log
        log_hdr = tk.Frame(right, bg="#0c121a")
        log_hdr.pack(fill="x", pady=(6, 2))
        tk.Label(log_hdr, text="OUTPUT LOG", fg="#94a2b4", bg="#0c121a", font=("Segoe UI", 9, "bold")).pack(side="left")
        tk.Button(log_hdr, text="Clear", command=lambda: self.log_box.delete("1.0", "end"), bg="#1e293b", fg="#94a2b4", relief="flat", padx=6).pack(side="right")

        self.log_box = tk.Text(right, height=14, bg="#080c12", fg="#d1d5db", font=("Consolas", 9), relief="flat", wrap="word")
        self.log_box.pack(fill="both", expand=True)

    def _build_flash_tab(self, parent):
        f = tk.Frame(parent, bg="#111822")
        f.pack(fill="x", padx=12, pady=12)

        tk.Label(f, text="Board Profile:", fg="#94a2b4", bg="#111822").grid(row=0, column=0, sticky="w", pady=4)
        self.board_var = tk.StringVar(value="s3-lcd-ev-v1-5")
        ttk.Combobox(f, textvariable=self.board_var, values=["s3-lcd-ev-v1-5", "waveshare-s3-lcd-4-3", "s3-devkitc-1", "p4-function-ev"], state="readonly", width=24).grid(row=0, column=1, padx=8, pady=4, sticky="w")

        self.release_var = tk.BooleanVar(value=False)
        tk.Checkbutton(f, text="Release build (--release)", variable=self.release_var, bg="#111822", fg="#e6edf3", selectcolor="#1e293b").grid(row=1, column=1, sticky="w", padx=8, pady=4)

        btns = tk.Frame(parent, bg="#111822")
        btns.pack(fill="x", padx=12, pady=8)
        tk.Button(btns, text="Build Only", command=lambda: self.run_build_flash(do_build=True, do_flash=False), bg="#1e293b", fg="#e6edf3", relief="flat", padx=14, pady=8).pack(side="left", padx=4)
        tk.Button(btns, text="Flash Only", command=lambda: self.run_build_flash(do_build=False, do_flash=True), bg="#1e40af", fg="#e6edf3", relief="flat", padx=14, pady=8).pack(side="left", padx=4)
        tk.Button(btns, text="Build & Flash", command=lambda: self.run_build_flash(do_build=True, do_flash=True), bg="#0e6059", fg="#ffffff", font=("Segoe UI", 9, "bold"), relief="flat", padx=16, pady=8).pack(side="left", padx=4)
        tk.Button(btns, text="Auto-Flash C6", command=self.run_flash_c6, bg="#6d28d9", fg="#ffffff", relief="flat", padx=14, pady=8).pack(side="left", padx=4)
        tk.Button(btns, text="Stop", command=self.stop_proc, bg="#7f1d1d", fg="#e6edf3", relief="flat", padx=12, pady=8).pack(side="right", padx=4)

    def _build_apps_tab(self, parent):
        top = tk.Frame(parent, bg="#111822")
        top.pack(fill="x", padx=12, pady=(12, 6))

        tk.Label(top, text="React Native App:", fg="#94a2b4", bg="#111822").pack(side="left")
        apps = self.mcp_core.list_rn_apps()
        self.app_var = tk.StringVar(value=apps[0] if apps else "piano")
        self.app_combo = ttk.Combobox(top, textvariable=self.app_var, values=apps, state="readonly", width=20)
        self.app_combo.pack(side="left", padx=8)
        tk.Button(top, text="Refresh", command=self._refresh_apps_list, bg="#1e293b", fg="#e6edf3", relief="flat", padx=8, pady=4).pack(side="left", padx=2)

        tk.Checkbutton(
            top,
            text="Auto-Reload on Save (Watch App.tsx)",
            variable=self.watch_app_var,
            bg="#111822",
            fg="#34d399",
            selectcolor="#1e293b",
        ).pack(side="right", padx=4)

        btns = tk.Frame(parent, bg="#111822")
        btns.pack(fill="x", padx=12, pady=8)
        tk.Button(
            btns,
            text="Build & Hot Reload",
            command=lambda: self.hot_reload_app_async(build=True, launch=True),
            bg="#0e6059",
            fg="#ffffff",
            font=("Segoe UI", 9, "bold"),
            relief="flat",
            padx=16,
            pady=8,
        ).pack(side="left", padx=(0, 6))
        tk.Button(
            btns,
            text="Push Existing .eapp",
            command=lambda: self.hot_reload_app_async(build=False, launch=True),
            bg="#1e40af",
            fg="#e6edf3",
            relief="flat",
            padx=12,
            pady=8,
        ).pack(side="left", padx=4)
        tk.Button(
            btns,
            text="Build All Apps",
            command=self._build_all_apps_async,
            bg="#1e293b",
            fg="#e6edf3",
            relief="flat",
            padx=12,
            pady=8,
        ).pack(side="left", padx=4)

        status_bar = tk.Frame(parent, bg="#080c12")
        status_bar.pack(fill="x", padx=12, pady=(4, 10))
        self.reload_status_lbl = tk.Label(
            status_bar,
            text="Ready — compiles apps/<app>/App.tsx -> .eapp and hot-reloads over USB serial (no firmware flash needed).",
            fg="#94a2b4",
            bg="#080c12",
            font=("Consolas", 9),
            anchor="w",
            padx=8,
            pady=6,
        )
        self.reload_status_lbl.pack(fill="x")

    def _refresh_apps_list(self):
        apps = self.mcp_core.list_rn_apps()
        self.app_combo["values"] = apps
        if apps and self.app_var.get() not in apps:
            self.app_var.set(apps[0])
        self.log(f"[Apps] Found {len(apps)} React Native apps.")

    def _set_reload_status(self, text: str, color: str = "#94a2b4"):
        try:
            self.root.after(0, lambda: self.reload_status_lbl.config(text=text, fg=color))
        except Exception:
            pass

    def hot_reload_app_async(self, build: bool = True, launch: bool = True):
        if self.busy_reload:
            return
        app_id = self.app_var.get().strip()
        if not app_id:
            self.log("[HotReload] Select an app first.")
            return
        self.busy_reload = True
        self._set_reload_status(f"Hot-reloading '{app_id}'...", "#fbbf24")

        def worker():
            try:
                ok, res = self.mcp_core.reload_app(
                    app_id,
                    build=build,
                    launch=launch,
                    on_progress=lambda m: self._set_reload_status(m, "#fbbf24"),
                )
                if ok:
                    msg = f"Reloaded '{res['app']}' ({res['bytes']} B, {res['chunks']} chunks) in {res['elapsed_ms']} ms"
                    self._set_reload_status(msg, "#34d399")
                else:
                    err = str(res.get("error", "Unknown error")).splitlines()[0][:140]
                    self._set_reload_status(f"FAILED ({res.get('stage', 'err')}): {err}", "#f87171")
                    self.log(f"[HotReload] ERROR: {res.get('error')}")
            except Exception as exc:
                self._set_reload_status(f"ERROR: {exc}", "#f87171")
                self.log(f"[HotReload] Exception: {exc}")
            finally:
                self.busy_reload = False

        threading.Thread(target=worker, daemon=True).start()

    def _build_all_apps_async(self):
        sdk_py = os.path.join(REPO_ROOT, "tools", "esp32_app_sdk.py")
        self._set_reload_status("Building & validating all apps...", "#fbbf24")

        def worker():
            try:
                for sub in ("build", "validate"):
                    res = subprocess.run(
                        [sys.executable, sdk_py, sub, "all"],
                        cwd=REPO_ROOT,
                        capture_output=True,
                        text=True,
                        timeout=60,
                    )
                    if res.stdout:
                        self.log(res.stdout.strip())
                    if res.returncode != 0:
                        if res.stderr:
                            self.log(res.stderr.strip())
                        self._set_reload_status(f"Build all FAILED at {sub}", "#f87171")
                        return
                self._set_reload_status("Built & validated all apps OK", "#34d399")
            except Exception as exc:
                self._set_reload_status(f"ERROR: {exc}", "#f87171")

        threading.Thread(target=worker, daemon=True).start()

    def _watch_app_tick(self):
        try:
            if self.watch_app_var.get() and not self.busy_reload:
                app_id = self.app_var.get().strip()
                tsx_path = os.path.join(REPO_ROOT, "apps", app_id, "App.tsx")
                if os.path.isfile(tsx_path):
                    mtime = os.path.getmtime(tsx_path)
                    if app_id != self._watch_last_app:
                        self._watch_last_app = app_id
                        self._watch_last_mtime = mtime
                    elif mtime > self._watch_last_mtime:
                        self._watch_last_mtime = mtime
                        self.log(f"[Watch] Detected change in apps/{app_id}/App.tsx -> auto hot-reloading...")
                        self.hot_reload_app_async(build=True, launch=True)
        except Exception:
            pass
        self.root.after(600, self._watch_app_tick)

    def _build_env_tab(self, parent):
        self.env_labels = {}
        box = tk.Frame(parent, bg="#111822")
        box.pack(fill="x", padx=12, pady=10)
        for i, key in enumerate(["rustup", "esp_toolchain", "export_esp", "espflash", "pyserial", "pillow"]):
            tk.Label(box, text=f"{key}:", fg="#94a2b4", bg="#111822", width=16, anchor="w").grid(row=i, column=0, sticky="w", pady=2)
            lbl = tk.Label(box, text="checking...", fg="#fbbf24", bg="#111822", anchor="w")
            lbl.grid(row=i, column=1, sticky="w", pady=2)
            self.env_labels[key] = lbl

        btns = tk.Frame(parent, bg="#111822")
        btns.pack(fill="x", padx=12, pady=8)
        tk.Button(btns, text="Re-check Env", command=self.check_env, bg="#1e293b", fg="#e6edf3", relief="flat", padx=10, pady=6).pack(side="left", padx=3)
        tk.Button(btns, text="Install Python Deps", command=lambda: self.run_ps("python -m pip install --upgrade pyserial pillow"), bg="#1e40af", fg="#e6edf3", relief="flat", padx=10, pady=6).pack(side="left", padx=3)
        tk.Button(btns, text="Install espflash", command=lambda: self.run_ps("cargo install espflash"), bg="#0e6059", fg="#e6edf3", relief="flat", padx=10, pady=6).pack(side="left", padx=3)
        tk.Button(btns, text="Install espup (ESP Rust)", command=lambda: self.run_ps("cargo install espup; espup install"), bg="#6d28d9", fg="#e6edf3", relief="flat", padx=10, pady=6).pack(side="left", padx=3)

    def _build_serial_tab(self, parent):
        f = tk.Frame(parent, bg="#111822")
        f.pack(fill="x", padx=12, pady=12)
        tk.Label(f, text="Shell Command:", fg="#94a2b4", bg="#111822").pack(side="left")
        self.cmd_entry = tk.Entry(f, bg="#080c12", fg="#e6edf3", insertbackground="#e6edf3", font=("Consolas", 10), relief="flat")
        self.cmd_entry.pack(side="left", fill="x", expand=True, padx=8)
        self.cmd_entry.bind("<Return>", lambda _e: self.send_shell_cmd())
        tk.Button(f, text="Send", command=self.send_shell_cmd, bg="#0e6059", fg="#e6edf3", relief="flat", padx=12).pack(side="left")

        quick = tk.Frame(parent, bg="#111822")
        quick.pack(fill="x", padx=12, pady=4)
        for c in ["help", "mem", "tasks", "config", "notify list", "lock", "dmesg", "ui status"]:
            tk.Button(quick, text=c, command=lambda cmd=c: self.send_shell_cmd(cmd), bg="#1e293b", fg="#94a2b4", relief="flat", padx=7).pack(side="left", padx=2)

        hw_quick = tk.Frame(parent, bg="#111822")
        hw_quick.pack(fill="x", padx=12, pady=(0, 6))
        for label, cmd in [
            ("board", "board"),
            ("services", "services"),
            ("gpio list", "gpio list"),
            ("i2c scan", "i2c scan"),
            ("alarm status", "alarm status"),
            ("alarm test", "alarm test"),
            ("speak 5AM", "audio say Chao buoi sang 5 gio sang roi"),
        ]:
            tk.Button(hw_quick, text=label, command=lambda c=cmd: self.send_shell_cmd(c), bg="#0f293a", fg="#7dd3fc", relief="flat", padx=7).pack(side="left", padx=2)

    def _build_mcp_tab(self, parent):
        top = tk.Frame(parent, bg="#111822")
        top.pack(fill="x", padx=12, pady=(10, 6))

        tk.Label(top, text="MCP Status:", fg="#94a2b4", bg="#111822").pack(side="left")
        self.mcp_status_lbl = tk.Label(top, text="STOPPED", fg="#fbbf24", bg="#111822", font=("Consolas", 10, "bold"))
        self.mcp_status_lbl.pack(side="left", padx=(6, 14))

        tk.Label(top, text="Port:", fg="#94a2b4", bg="#111822").pack(side="left")
        tk.Entry(top, textvariable=self.mcp_port_var, width=7, bg="#080c12", fg="#e6edf3", insertbackground="#e6edf3", font=("Consolas", 10), relief="flat").pack(side="left", padx=6)

        self.mcp_toggle_btn = tk.Button(top, text="Stop MCP", command=self.toggle_mcp_server, bg="#7f1d1d", fg="#e6edf3", relief="flat", padx=10, pady=4)
        self.mcp_toggle_btn.pack(side="left", padx=4)

        self.mcp_req_lbl = tk.Label(top, text="Requests: 0", fg="#60a5fa", bg="#111822", font=("Consolas", 9))
        self.mcp_req_lbl.pack(side="right", padx=6)

        cfg_bar = tk.Frame(parent, bg="#111822")
        cfg_bar.pack(fill="x", padx=12, pady=4)
        tk.Button(cfg_bar, text="Copy Stdio Config (Antigravity / Cursor / Claude)", command=lambda: self._copy_mcp_config("stdio"), bg="#0e6059", fg="#ffffff", relief="flat", padx=10, pady=5).pack(side="left", padx=(0, 6))
        tk.Button(cfg_bar, text="Copy HTTP Config", command=lambda: self._copy_mcp_config("http"), bg="#1e40af", fg="#ffffff", relief="flat", padx=10, pady=5).pack(side="left")

        info = tk.Text(parent, height=7, bg="#080c12", fg="#94a2b4", font=("Consolas", 9), relief="flat", wrap="word")
        info.pack(fill="both", expand=True, padx=12, pady=(6, 10))
        tools_lines = [f"  • {t['name']:18s} - {t['description']}" for t in TOOLS_SPEC]
        info.insert(
            "1.0",
            f"HTTP Endpoint: http://{DEFAULT_MCP_HOST}:{DEFAULT_MCP_PORT}/mcp  (Health: /health)\n"
            f"Stdio Command: python {os.path.join(REPO_ROOT, 'tools', 'esp32_os_mcp.py')}\n"
            "Tools available for coding agents:\n" + "\n".join(tools_lines),
        )
        info.config(state="disabled")

    def start_mcp_server(self):
        if self.mcp_server and self.mcp_server.running:
            return
        try:
            port = int(self.mcp_port_var.get().strip() or DEFAULT_MCP_PORT)
            self.mcp_server = Esp32McpHttpServer(self.mcp_core, host=DEFAULT_MCP_HOST, port=port)
            self.mcp_server.start()
            self.mcp_status_lbl.config(text=f"RUNNING ({self.mcp_server.url})", fg="#34d399")
            self.mcp_toggle_btn.config(text="Stop MCP", bg="#7f1d1d")
        except Exception as exc:
            self.mcp_status_lbl.config(text="ERROR", fg="#f87171")
            self.log(f"[MCP] Failed to start HTTP server: {exc}")

    def stop_mcp_server(self):
        if self.mcp_server:
            self.mcp_server.stop()
            self.mcp_server = None
        self.mcp_status_lbl.config(text="STOPPED", fg="#fbbf24")
        self.mcp_toggle_btn.config(text="Start MCP", bg="#0e6059")

    def toggle_mcp_server(self):
        if self.mcp_server and self.mcp_server.running:
            self.stop_mcp_server()
        else:
            self.start_mcp_server()

    def _refresh_mcp_status(self):
        if hasattr(self, "mcp_req_lbl"):
            self.mcp_req_lbl.config(text=f"Requests: {self.mcp_core.request_count}")
        self.root.after(1000, self._refresh_mcp_status)

    def _copy_mcp_config(self, mode: str):
        port = int(self.mcp_port_var.get().strip() or DEFAULT_MCP_PORT)
        cfg = build_mcp_config_stdio() if mode == "stdio" else build_mcp_config_http(DEFAULT_MCP_HOST, port)
        txt = json.dumps(cfg, indent=2)
        self.root.clipboard_clear()
        self.root.clipboard_append(txt)
        self.log(f"[MCP] Copied {mode.upper()} mcpServers JSON to clipboard:\n{txt}")

    def _on_close(self):
        self.stop_mcp_server()
        self.disconnect_serial()
        self.root.destroy()

    def log(self, msg: str):
        self.log_q.put(msg)

    def _drain_logs(self):
        while not self.log_q.empty():
            msg = self.log_q.get_nowait()
            self.log_box.insert("end", msg.rstrip() + "\n")
            self.log_box.see("end")
        self.root.after(100, self._drain_logs)

    def _selected_com(self) -> str:
        val = self.port_var.get()
        m = re.search(r"(COM\d+)", val)
        return m.group(1) if m else val

    def refresh_ports(self):
        ports = list_serial_ports()
        items = [f"[{p['kind']}] {p['port']} - {p['desc']}" for p in ports]
        self.port_combo["values"] = items
        if items:
            # Prefer USB or UART over COM1
            best = next((i for i in items if "[USB]" in i or "[UART]" in i), items[0])
            self.port_var.set(best)
        self.log(f"Detected {len(ports)} serial port(s).")

    def check_env(self):
        def worker():
            rustup_ok = shutil.which("rustup") is not None
            espflash_ok = shutil.which("espflash") is not None or os.path.exists(os.path.join(USER_PROFILE, ".cargo", "bin", "espflash.exe"))
            export_ok = os.path.exists(os.path.join(USER_PROFILE, "export-esp.ps1"))
            esp_tc = False
            if rustup_ok:
                try:
                    out = subprocess.check_output(["rustup", "toolchain", "list"], text=True, stderr=subprocess.DEVNULL)
                    esp_tc = "esp" in out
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

            results = {
                "rustup": rustup_ok,
                "esp_toolchain": esp_tc,
                "export_esp": export_ok,
                "espflash": espflash_ok,
                "pyserial": pyserial_ok,
                "pillow": pillow_ok,
            }
            def apply():
                for k, ok in results.items():
                    self.env_labels[k].config(text="OK" if ok else "MISSING", fg="#34d399" if ok else "#f87171")
            self.root.after(0, apply)

        threading.Thread(target=worker, daemon=True).start()

    def run_ps(self, ps_cmd: str):
        def worker():
            self.log(f">>> {ps_cmd}")
            self.proc = subprocess.Popen(
                ["powershell", "-NoProfile", "-Command", ps_cmd],
                cwd=REPO_ROOT,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
            )
            for line in self.proc.stdout:
                self.log(line)
            rc = self.proc.wait()
            self.proc = None
            self.log(f"--- Finished (exit {rc}) ---")
            self.check_env()
            if rc == 0 and not self.ser:
                self.root.after(1200, self._auto_connect_on_start)

        threading.Thread(target=worker, daemon=True).start()

    def stop_proc(self):
        if self.proc and self.proc.poll() is None:
            self.proc.terminate()
            self.log("Process terminated.")

    def run_flash_c6(self):
        def worker():
            if self.ser:
                self.disconnect_serial()
            self.log(">>> Auto-detecting ESP32-C6 on ESP-Prog J2...")
            script = os.path.join(REPO_ROOT, "tools", "flash-c6.py")
            self.proc = subprocess.Popen(
                [sys.executable, script],
                cwd=REPO_ROOT,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
            )
            for line in self.proc.stdout:
                self.log(line)
            rc = self.proc.wait()
            self.proc = None
            self.log(f"--- C6 Flash Finished (exit {rc}) ---")

        threading.Thread(target=worker, daemon=True).start()

    def run_build_flash(self, do_build: bool, do_flash: bool):
        port = self._selected_com()
        board = self.board_var.get()
        rel = self.release_var.get()

        # Disconnect remote before flashing so COM port is free
        if do_flash and self.ser:
            self.disconnect_serial()

        prof = "release" if rel else "debug"
        rel_flag = " --release" if rel else ""
        elf = os.path.join(TARGET_DIR, "xtensa-esp32s3-none-elf" if "s3" in board else "riscv32imafc-unknown-none-elf", prof, "esp32-os")
        chip = "esp32s3" if "s3" in board else "esp32p4"

        parts = [
            f"$env:PATH = \"$env:USERPROFILE\\.cargo\\bin;$env:PATH\"",
            "if (Test-Path \"$env:USERPROFILE\\export-esp.ps1\") { . \"$env:USERPROFILE\\export-esp.ps1\" | Out-Null }",
        ]
        if do_build:
            parts.append(f"cargo build-{board}{rel_flag} --target-dir \"{TARGET_DIR}\"")
            parts.append("if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }")
        if do_flash:
            parts.append(f"espflash flash --chip {chip} --port {port} --non-interactive \"{elf}\"")

        self.run_ps("; ".join(parts))

    def disconnect_serial(self):
        with self.serial_lock:
            if self.ser:
                try:
                    self.ser.close()
                except Exception:
                    pass
                self.ser = None
                self.connected_port = None
        self.conn_btn.config(text="Connect Remote", bg="#0e6059")
        self.status_lbl.config(text="Disconnected", fg="#fbbf24")

    def toggle_connect(self):
        if self.ser:
            self.disconnect_serial()
            return
        try:
            import serial
        except ImportError:
            self.log("Missing pyserial! Open 'Environment Setup' tab -> click 'Install Python Deps'.")
            return

        port = self._selected_com()
        try:
            s = serial.Serial()
            s.port = port
            s.baudrate = 115200
            s.timeout = 0.05
            s.dtr = False
            s.rts = False
            s.open()
            s.reset_input_buffer()
            s.write(b"PING\r\n")
            time.sleep(0.2)
            resp = s.read_all().decode("utf-8", errors="replace")
            self.uart_mode = '"os":"esp32-os"' not in resp
            with self.serial_lock:
                self.ser = s
                self.connected_port = port
            mode_str = "UART" if self.uart_mode else "USB-JTAG"
            self.conn_btn.config(text="Disconnect", bg="#7f1d1d")
            self.status_lbl.config(text=f"Connected: {port} ({mode_str})", fg="#34d399")
            self.log(f"Connected to {port} ({mode_str}).")
            self.refresh_frame_async()
        except Exception as exc:
            self.log(f"Failed to open {port}: {exc}")

    def send_remote_async(self, cmd: str):
        if not self.ser:
            return

        def worker():
            wire = f"remote {cmd}\r" if self.uart_mode else f"{cmd}\r\n"
            with self.serial_lock:
                if not self.ser:
                    return
                self.ser.reset_input_buffer()
                self.ser.write(wire.encode("utf-8"))
                time.sleep(0.15)
                resp = self.ser.read_all().decode("utf-8", errors="replace").strip()
            if resp:
                self.log(resp)
            self.root.after(80, self.refresh_frame_async)

        threading.Thread(target=worker, daemon=True).start()

    def send_shell_cmd(self, preset=None):
        cmd = preset if preset else self.cmd_entry.get().strip()
        if not cmd:
            return
        if not preset:
            self.cmd_entry.delete(0, "end")
        if not self.ser:
            self.log("Not connected. Click 'Connect Remote' first.")
            return

        def worker():
            with self.serial_lock:
                if not self.ser:
                    return
                self.ser.reset_input_buffer()
                self.ser.write(f"{cmd}\r".encode("utf-8"))
                time.sleep(0.35)
                resp = self.ser.read_all().decode("utf-8", errors="replace").strip()
            if resp:
                self.log(resp)

        threading.Thread(target=worker, daemon=True).start()

    def refresh_frame_async(self):
        if not self.ser or self.busy_frame:
            return
        self.busy_frame = True

        def worker():
            try:
                from PIL import Image, ImageTk
                wire = "remote FRAME\r" if self.uart_mode else "FRAME\r\n"
                buf = ""
                with self.serial_lock:
                    if not self.ser:
                        return
                    self.ser.reset_input_buffer()
                    self.ser.write(wire.encode("utf-8"))
                    deadline = time.time() + 3.0
                    while time.time() < deadline:
                        chunk = self.ser.read(4096).decode("utf-8", errors="replace")
                        if chunk:
                            buf += chunk
                            for line in buf.splitlines():
                                line = line.strip()
                                if line.startswith("FRAME332 "):
                                    parts = line.split(" ", 3)
                                    if len(parts) == 4 and len(parts[3]) % 4 == 0 and (buf.endswith("\n") or buf.endswith("\r") or "esp32-os>" in buf):
                                        w, h = int(parts[1]), int(parts[2])
                                        rle = base64.b64decode(parts[3])
                                        raw = bytearray()
                                        for j in range(0, len(rle) - 1, 2):
                                            raw.extend([rle[j + 1]] * rle[j])
                                        rgb = bytearray(w * h * 3)
                                        idx = 0
                                        for px in raw[: w * h]:
                                            rgb[idx] = ((px >> 5) & 0x07) * 255 // 7
                                            rgb[idx + 1] = ((px >> 2) & 0x07) * 255 // 7
                                            rgb[idx + 2] = (px & 0x03) * 255 // 3
                                            idx += 3
                                        pil = Image.frombytes("RGB", (w, h), bytes(rgb)).resize((480, 480), Image.NEAREST)
                                        def apply():
                                            self.photo = ImageTk.PhotoImage(pil)
                                            self.canvas.itemconfig(self.img_item, image=self.photo)
                                        self.root.after(0, apply)
                                        return
                        else:
                            time.sleep(0.02)
            except ImportError:
                self.log("Install pillow ('Environment Setup' -> 'Install Python Deps') to render GUI.")
            except Exception as exc:
                self.log(f"Frame err: {exc}")
            finally:
                self.busy_frame = False

        threading.Thread(target=worker, daemon=True).start()

    def _auto_frame_tick(self):
        if self.ser and self.auto_refresh.get() and not self.busy_frame:
            self.refresh_frame_async()
        self.root.after(1200, self._auto_frame_tick)

    def _on_press(self, ev):
        self.drag_start = (ev.x, ev.y)

    def _on_release(self, ev):
        start = self.drag_start
        self.drag_start = None
        if not start or not self.ser:
            return
        x0, y0 = start
        if abs(ev.x - x0) < 12 and abs(ev.y - y0) < 12:
            self.send_remote_async(f"TAP {ev.x} {ev.y}")
        else:
            self.send_remote_async(f"SWIPE {x0} {y0} {ev.x} {ev.y}")

    def _on_key(self, ev):
        if not self.ser or self.root.focus_get() == self.cmd_entry:
            return
        if ev.keysym == "BackSpace":
            self.send_remote_async("KEY_BS")
        elif ev.keysym == "Return":
            self.send_remote_async("KEY_ENTER")
        elif ev.keysym == "Escape":
            self.send_remote_async("KEY_ESC")
        elif ev.char and 0x20 <= ord(ev.char) <= 0x7E:
            self.send_remote_async(f"KEY {ev.char}")


def main():
    root = tk.Tk()
    Esp32OsStudio(root)
    root.mainloop()


if __name__ == "__main__":
    main()
