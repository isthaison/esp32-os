---
name: esp32-os-mcp
description: >-
  Use the `esp32-os` MCP server (ESP32-OS PC Studio embedded HTTP MCP on
  127.0.0.1:8765 or `tools/esp32_os_mcp.py` auto-proxy) to build, flash, reset,
  run shell/service commands, inspect device state, interact with UI, capture
  FRAME565 screenshots, and refresh GitHub Pages showcase images on connected
  ESP32-P4 / ESP32-S3 boards without ever closing PC Studio.
---

# ESP32-OS MCP & PC Studio Debug Workflow

Whenever you are building, flashing, resetting, or debugging `esp32-os` on a connected board, **always use the `esp32-os` MCP tools** (never write ad-hoc `python3 -c "import serial..."` scripts).

## Critical Rules

1. **Do NOT Close ESP32-OS PC Studio to Build or Flash**:
   - **ESP32-OS PC Studio** (`pc-studio`, Linux/Windows) embeds an HTTP MCP server at **`http://127.0.0.1:8765/mcp`**.
   - `tools/esp32_os_mcp.py` (without `--no-proxy`) automatically proxies MCP calls to running PC Studio on `127.0.0.1:8765`, and falls back to standalone mode when Studio is closed.
   - Studio's `flash_firmware` automatically disconnects and reconnects the active serial port.
2. **Avoid Direct Serial Open on CP2102N (ESP32-P4 `/dev/ttyUSB*`)**:
   - Opening `/dev/ttyUSB*` directly via ad-hoc scripts (or direct `esp32_app_sdk.py reload`) can toggle DTR/RTS and auto-reset ESP32-P4. Prefer `esp32-os` MCP tools (`serial_command`, `capture_screen`, `flash_firmware`) or Studio HTTP MCP (`127.0.0.1:8765`).
3. **Never Run Concurrent Serial Operations on the Same Port**:
   - Wait for each `serial_command`, `ui_interact`, `capture_screen`, or `flash_firmware` call on a port to finish before issuing the next one.

## Available MCP Tools (`esp32-os`)

- `list_ports`: Detect connected serial ports (`/dev/ttyUSB*`, `/dev/ttyACM*`, or `COM*`) and report `studio_connected_port`.
- `check_environment`: Verify `rustup`, `esp` toolchain, `espflash`, `pyserial`, `pillow`, and detected ports.
- `build_firmware(board, release)`: Build firmware for target board (`p4-function-ev`, `p4-7b`, `p4-nano`, `jc1060p470`, `s3-lcd-ev-v1-5`, `waveshare-s3-lcd-4-3`, `s3-box-3`, etc.).
- `flash_firmware(board, port, mode, baud, release, skip_build)`: Build (optional) and flash firmware; automatically releases and reconnects Studio's serial port.
- `reset_board(port, wait_ms)`: Hard-reset the board via DTR/RTS pulse and return boot log up to `esp32-os>`.
- `serial_command(command, port, wait_ms, expect_prefix)`: Run any shell or unified OS Service Bus command:
  - Services: `services`, `svc call net wifi`, `svc call net scan`, `svc call net connect:<SSID>:<PASS>`, `svc get wifi_aps`, `svc get wifi_state`, `svc get int_storage`, `svc get ext_storage`, `svc call fs mount_sd`, `svc call sys app:files`, `svc call cam snap`
  - System & Diagnostics: `ui status` (shows `draw=...ms`, DMA/ISR/FPS counters, touch stats), `df`, `mem`, `tasks`, `pkg list`, `pkg update`, `wifi status`, `c6 status`
- `device_state(port)`: Query live JSON telemetry (`STATE`) via remote interface.
- `ui_interact(action, ...)`: Remote `tap`, `swipe`, `screen`, `key`, `key_enter`, `key_bs`, `key_esc`.
- `capture_screen(port, save_path)`: Capture live LCD framebuffer (`FRAME565` full-res RGB565 RLE, or `FRAME_FAST` 2× downsampled RGB332 RLE for < 200ms PC Studio mirror streaming) as a native PNG image. Note: when invoked via MCP tool response, the returned image may be saved as an offloaded attachment path — copy it to `docs/screenshots/` if updating the showcase.
- `flash_c6(port, baud)`: Flash ESP-Hosted-MCU firmware to the companion ESP32-C6.

## Automated Showcase Capture & Release Workflow

- **Refresh live screenshots via MCP** (auto-detects PC Studio HTTP MCP `127.0.0.1:8765/mcp` or falls back to standalone `Esp32McpCore` with `wait_board_ready()`):
  ```bash
  python3 tools/capture_showcase.py --p4 /dev/ttyUSB1 --s3 /dev/ttyACM3
  ```
- **Build merged `.bin` firmware + ESP Web Tools manifests**:
  ```bash
  python3 tools/build_release.py --version v0.1.0 --boards all --profile release --out build/release
  ```

## Registration

- **Recommended (auto-proxy to PC Studio on `127.0.0.1:8765`, standalone fallback)**:
  `python3 /home/so95/NewVolume/git/esp32-os/tools/esp32_os_mcp.py`
- **Direct PC Studio HTTP MCP**:
  `http://127.0.0.1:8765/mcp`
- Config file: `~/.gemini/config/mcp_config.json`
