---
name: esp32-os-mcp
description: >-
  Use the `esp32-os` MCP server (ESP32-OS PC Studio embedded HTTP MCP on
  127.0.0.1:8765 or `tools/esp32_os_mcp.py` auto-proxy) to build, flash, reset,
  run shell/service commands, inspect device state, interact with UI, and
  capture FRAME565 screenshots on connected ESP32-P4 / ESP32-S3 boards without
  ever closing PC Studio or writing ad-hoc serial scripts.
---

# ESP32-OS MCP & PC Studio Debug Workflow

Whenever you are building, flashing, resetting, or debugging `esp32-os` on a connected board, **always use the `esp32-os` MCP tools** (never write ad-hoc `python3 -c "import serial..."` scripts).

## Critical Rule: Do NOT Close ESP32-OS PC Studio to Build or Flash

- **ESP32-OS PC Studio** (`pc-studio`, running natively on Linux/Windows) embeds its own HTTP MCP server at **`http://127.0.0.1:8765/mcp`**.
- `tools/esp32_os_mcp.py` (when configured **without** `--no-proxy`) **automatically proxies** all MCP tool calls to running PC Studio on `127.0.0.1:8765`, and falls back to standalone mode when Studio is closed.
- Studio's `flash_firmware` **automatically disconnects** the active serial port before flashing and **automatically reconnects** it afterward (works natively on both Linux `cargo`+`espflash` and Windows `tools/flash.ps1`).
- Therefore: **never kill or close PC Studio** when you need to build, flash, run shell commands, or capture screenshots — let the MCP proxy / Studio MCP server handle port sharing seamlessly!

## Available MCP Tools (`esp32-os`)

- `list_ports`: Detect connected serial ports (`/dev/ttyUSB*`, `/dev/ttyACM*`, or `COM*`) and report `studio_connected_port`.
- `check_environment`: Verify `rustup`, `esp` toolchain, `espflash`, `pyserial`, `pillow`, and detected ports.
- `build_firmware(board, release)`: Build firmware for target board (`p4-function-ev`, `p4-7b`, `p4-nano`, `jc1060p470`, `s3-lcd-ev-v1-5`, `waveshare-s3-lcd-4-3`, `s3-box-3`, etc.).
- `flash_firmware(board, port, mode, baud, release, skip_build)`: Build (optional) and flash firmware; when proxied through PC Studio, automatically releases and reconnects Studio's serial port.
- `reset_board(port, wait_ms)`: Hard-reset the board via DTR/RTS pulse and return the boot log up to `esp32-os>`.
- `serial_command(command, port, wait_ms, expect_prefix)`: Run any shell or unified OS Service Bus command:
  - Services: `services`, `svc call net wifi`, `svc call net scan`, `svc call net connect:<SSID>:<PASS>`, `svc get wifi_aps`, `svc get wifi_state`, `svc get int_storage`, `svc get ext_storage`, `svc call fs mount_sd`, `svc call sys app:files`
  - System: `df`, `mem`, `tasks`, `pkg list`, `wifi status`, `c6 status`
- `device_state(port)`: Query live JSON telemetry (`STATE`) via remote interface.
- `ui_interact(action, ...)`: Remote `tap`, `swipe`, `screen`, `key`, `key_enter`, `key_bs`, `key_esc`.
- `capture_screen(port, save_path)`: Capture live LCD framebuffer (`FRAME565` RGB565 RLE or `FRAME332`) as a native PNG image.
- `flash_c6(port, baud)`: Flash ESP-Hosted-MCU firmware to the companion ESP32-C6.

## Standard Debug Loop

1. Call `list_ports` to identify the active port (and check if Studio is connected).
2. After editing Rust or React Native (`apps/*/App.tsx`) code:
   - Rebuild RN apps if `.tsx` changed: `python3 tools/esp32_app_sdk.py test && python3 tools/esp32_app_sdk.py build all && python3 tools/esp32_app_sdk.py validate all`
   - Call `flash_firmware(board="p4-function-ev", port="/dev/ttyUSB0")` (keeps PC Studio open!).
3. Use `serial_command` to test OS services (`svc call net scan`, `svc get wifi_aps`, `df`).
4. Use `capture_screen` to visually verify UI changes on the live panel.
5. Never run concurrent serial operations on the same port.

## Registration

- **Recommended (auto-proxy to PC Studio on `127.0.0.1:8765`, standalone fallback)**:
  `python3 /home/so95/NewVolume/git/esp32-os/tools/esp32_os_mcp.py`
- **Direct PC Studio HTTP MCP**:
  `http://127.0.0.1:8765/mcp`
- Config file: `~/.gemini/config/mcp_config.json`
