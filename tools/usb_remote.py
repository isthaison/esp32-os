"""
esp32-os USB Remote Control & Live GUI Screen Mirror
----------------------------------------------------
Shows the live ESP32-OS GUI on your PC over USB (`COM3 --uart` or native USB-JTAG),
and forwards mouse clicks (TAP), drags (SWIPE), and keyboard input directly to the board.

Requirements:
  pip install pyserial pillow

Usage:
  python tools/usb_remote.py COM3 --uart         # Launch live GUI mirror + remote window
  python tools/usb_remote.py COM3 --uart STATE   # One-shot JSON command
  python tools/usb_remote.py COM5                # Live GUI mirror on native USB-JTAG port
"""

import argparse
import base64
import struct
import sys
import threading
import time
import zlib

try:
    import serial
except ImportError:
    print("Install pyserial first: pip install pyserial")
    sys.exit(1)


def send_cmd(ser: serial.Serial, cmd: str, uart_mode: bool, wait_s: float = 0.25) -> str:
    wire = f"remote {cmd}\r" if uart_mode else f"{cmd}\r\n"
    ser.reset_input_buffer()
    ser.write(wire.encode("utf-8"))
    time.sleep(wait_s)
    return ser.read_all().decode("utf-8", errors="replace").strip()


def fetch_frame(ser: serial.Serial, uart_mode: bool):
    wire = "remote FRAME\r" if uart_mode else "FRAME\r\n"
    ser.reset_input_buffer()
    ser.write(wire.encode("utf-8"))
    deadline = time.time() + 4.0
    buf = ""
    while time.time() < deadline:
        chunk = ser.read(4096).decode("utf-8", errors="replace")
        if chunk:
            buf += chunk
            for line in buf.splitlines():
                line = line.strip()
                if line.startswith("FRAME332 "):
                    parts = line.split(" ", 3)
                    if len(parts) == 4:
                        w, h, b64 = int(parts[1]), int(parts[2]), parts[3]
                        if len(b64) % 4 == 0 and (buf.endswith("\n") or buf.endswith("\r") or "esp32-os>" in buf):
                            rle = base64.b64decode(b64)
                            raw = bytearray()
                            for j in range(0, len(rle) - 1, 2):
                                raw.extend([rle[j + 1]] * rle[j])
                            return w, h, bytes(raw)
        else:
            time.sleep(0.02)
    return None


def rgb332_to_pil(w: int, h: int, raw: bytes):
    from PIL import Image

    rgb = bytearray(w * h * 3)
    idx = 0
    for px in raw[: w * h]:
        r = ((px >> 5) & 0x07) * 255 // 7
        g = ((px >> 2) & 0x07) * 255 // 7
        b = (px & 0x03) * 255 // 3
        rgb[idx] = r
        rgb[idx + 1] = g
        rgb[idx + 2] = b
        idx += 3
    return Image.frombytes("RGB", (w, h), bytes(rgb)).resize((480, 480), Image.NEAREST)


def launch_gui(port: str, baud: int, uart_mode: bool) -> None:
    import tkinter as tk
    from PIL import ImageTk

    ser = serial.Serial(port, baud, timeout=0.05)
    lock = threading.Lock()
    state = {"photo": None, "drag": None, "auto": True, "busy": False}

    root = tk.Tk()
    root.title(f"esp32-os USB Remote ({port})")
    root.configure(bg="#0c121a")

    top = tk.Frame(root, bg="#0c121a")
    top.pack(fill="x", padx=8, pady=6)

    status_lbl = tk.Label(top, text="Connecting...", fg="#94a2b4", bg="#0c121a", font=("Consolas", 10))
    status_lbl.pack(side="left")

    canvas = tk.Canvas(root, width=480, height=480, bg="#080c12", highlightthickness=1, highlightbackground="#202d3b")
    canvas.pack(padx=8, pady=4)
    img_item = canvas.create_image(0, 0, anchor="nw")

    bar = tk.Frame(root, bg="#0c121a")
    bar.pack(fill="x", padx=8, pady=6)

    def refresh_async():
        if state["busy"]:
            return
        state["busy"] = True

        def worker():
            try:
                with lock:
                    res = fetch_frame(ser, uart_mode)
                if res:
                    w, h, raw = res
                    pil_img = rgb332_to_pil(w, h, raw)
                    def apply():
                        state["photo"] = ImageTk.PhotoImage(pil_img)
                        canvas.itemconfig(img_item, image=state["photo"])
                        status_lbl.config(text=f"Live {w}x{h} -> 480x480 ({port})")
                    root.after(0, apply)
            except Exception as exc:
                root.after(0, lambda: status_lbl.config(text=f"Err: {exc}"))
            finally:
                state["busy"] = False

        threading.Thread(target=worker, daemon=True).start()

    def send_async(cmd: str):
        def worker():
            with lock:
                send_cmd(ser, cmd, uart_mode, wait_s=0.15)
            root.after(80, refresh_async)

        threading.Thread(target=worker, daemon=True).start()

    for label, cmd in [
        ("Home", "SCREEN dashboard"),
        ("Apps", "SCREEN apps"),
        ("Maps", "SCREEN maps"),
        ("Wi-Fi", "SCREEN wifi"),
        ("BT", "SCREEN bluetooth"),
        ("Theme", "SCREEN theme"),
        ("Lang", "SCREEN language"),
    ]:
        tk.Button(bar, text=label, command=lambda c=cmd: send_async(c), bg="#161f2b", fg="#e6edf3", relief="flat", padx=8).pack(side="left", padx=2)

    tk.Button(bar, text="Refresh", command=refresh_async, bg="#0e6059", fg="#e6edf3", relief="flat", padx=8).pack(side="right", padx=2)

    def on_press(ev):
        state["drag"] = (ev.x, ev.y)

    def on_release(ev):
        start = state["drag"]
        state["drag"] = None
        if not start:
            return
        x0, y0 = start
        if abs(ev.x - x0) < 12 and abs(ev.y - y0) < 12:
            send_async(f"TAP {ev.x} {ev.y}")
        else:
            send_async(f"SWIPE {x0} {y0} {ev.x} {ev.y}")

    def on_key(ev):
        if ev.keysym == "BackSpace":
            send_async("KEY_BS")
        elif ev.keysym == "Return":
            send_async("KEY_ENTER")
        elif ev.keysym == "Escape":
            send_async("KEY_ESC")
        elif ev.char and 0x20 <= ord(ev.char) <= 0x7E:
            send_async(f"KEY {ev.char}")

    canvas.bind("<ButtonPress-1>", on_press)
    canvas.bind("<ButtonRelease-1>", on_release)
    root.bind("<Key>", on_key)

    def auto_tick():
        if state["auto"] and not state["busy"]:
            refresh_async()
        root.after(1200, auto_tick)

    root.after(100, auto_tick)
    root.mainloop()
    ser.close()


def auto_detect_port():
    from serial.tools import list_ports

    usb_port = None
    uart_port = None
    for p in list_ports.comports():
        hwid = (p.hwid or "").upper()
        if "303A" in hwid:
            usb_port = p.device
        elif any(v in hwid for v in ("10C4", "1A86", "0403")):
            uart_port = p.device
    return usb_port or uart_port


def detect_uart_mode(ser: serial.Serial) -> bool:
    # Probe native USB-Serial-JTAG first
    ser.reset_input_buffer()
    ser.write(b"PING\r\n")
    time.sleep(0.15)
    resp = ser.read_all().decode("utf-8", errors="replace")
    if '"os":"esp32-os"' in resp:
        return False
    # Fallback to UART shell ('remote PING')
    return True


def main() -> None:
    p = argparse.ArgumentParser(description="esp32-os USB Remote Control & Live GUI Mirror")
    p.add_argument("port", nargs="?", help="Serial port (auto-detects USB or UART if omitted)")
    p.add_argument("--baud", type=int, default=115200)
    p.add_argument("--uart", action="store_true", help="Force UART shell ('remote <cmd>')")
    p.add_argument("command", nargs="*", help="One-shot command (omit to launch live GUI mirror)")
    args = p.parse_args()

    port = args.port or auto_detect_port()
    if not port:
        print("No ESP32-S3 USB or UART port detected. Pass COM port explicitly.")
        sys.exit(1)

    with serial.Serial(port, args.baud, timeout=0.3) as ser:
        uart_mode = True if args.uart else detect_uart_mode(ser)
        if args.command:
            print(send_cmd(ser, " ".join(args.command), uart_mode))
            return

    launch_gui(port, args.baud, uart_mode)


if __name__ == "__main__":
    main()
