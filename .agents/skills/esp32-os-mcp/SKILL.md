---
name: esp32-os-mcp
description: >-
  Use the `esp32-os` stdio MCP server (`tools/esp32_os_mcp.py`) to build, flash,
  reset, run shell commands, inspect device state, interact with UI, and capture
  screenshots on connected ESP32-P4 / ESP32-S3 boards without writing ad-hoc
  Python serial scripts or manual build/flash shell commands during debugging.
---

# ESP32-OS MCP Debug Workflow

Whenever you are building, flashing, resetting, or debugging `esp32-os` on a connected board, **prefer the `esp32-os` MCP tools** over writing ad-hoc `python3 -c "import serial..."` or manual `cargo` / `espflash` commands.

## Available MCP Tools (`esp32-os`)

- `list_ports`: Detect connected serial ports (`/dev/ttyUSB*`, `/dev/ttyACM*`, or `COM*`) and classify `UART` vs `USB`.
- `check_environment`: Verify `rustup`, `esp` toolchain, `espflash`, `pyserial`, `pillow`, and detected ports.
- `build_firmware(board, release)`: Build firmware using the repo's Cargo aliases (`p4-function-ev`, `p4-7b`, `p4-nano`, `jc1060p470`, `s3-lcd-ev-v1-5`, `waveshare-s3-lcd-4-3`, etc.).
- `flash_firmware(board, port, mode, baud, release, skip_build)`: Build (optional) and flash firmware cleanly via `espflash` (Linux) or `tools/flash.ps1` (Windows).
- `reset_board(port, wait_ms)`: Hard-reset the board via DTR/RTS pulse and return the full boot log up to `esp32-os>`.
- `serial_command(command, port, wait_ms, expect_prefix)`: Send any shell command (e.g. `camera capture`, `c6 status`, `wifi scan`, `wifi connect <SSID> <PASS>`, `net status`, `net get <host> <path>`, `net resp`, `ui camera`, `ui home`, `mem`) and capture the response.
- `device_state(port)`: Query live JSON telemetry (`STATE`) via remote interface.
- `ui_interact(action, ...)`: Remote `tap`, `swipe`, `screen`, `key`, `key_enter`, `key_bs`, `key_esc`.
- `capture_screen(port, save_path)`: Capture live LCD framebuffer (`FRAME332`) as a PNG image.
- `flash_c6(port, baud)`: Flash ESP-Hosted-MCU firmware to the companion ESP32-C6.

## Standard Debug Loop

1. Call `list_ports` to identify the active port (e.g. `/dev/ttyUSB0`).
2. After editing Rust code, call `flash_firmware(board="p4-function-ev", port="/dev/ttyUSB0")` (rebuilds and flashes in one call).
3. Call `reset_board(port="/dev/ttyUSB0")` to verify clean boot and read boot logs.
4. Use `serial_command` to run targeted checks (`wait_ms=7000` for `wifi connect`, `wait_ms=1000` for `camera capture`, or pass `expect_prefix="esp32-os>"`).
5. Never run concurrent serial operations on the same port.

## Registration

- Stdio MCP server config: `~/.gemini/config/mcp_config.json`
- Server script: `tools/esp32_os_mcp.py` (`python3 tools/esp32_os_mcp.py --no-proxy`)
