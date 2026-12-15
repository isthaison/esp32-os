# ESP32-OS

> **Bare-metal `no_std` Rust operating system for ESP32-P4 & ESP32-S3 with an MCU-first Tactile Slate UI (`20ms` frame draw), anti-aliased Prompt font & SDF vector icons, unified OS Service Bus, React Native TSX-to-`.eapp` runtime, and zero-install Web Flasher.**

<p align="center">
  <a href="https://isthaison.github.io/esp32-os/#flash"><img src="https://img.shields.io/badge/Web%20Flasher-Install%20via%20USB-0A84FF?style=for-the-badge&logo=espressif&logoColor=white" alt="Web Flasher" /></a>
  <a href="https://isthaison.github.io/esp32-os/"><img src="https://img.shields.io/badge/Live%20UI%20Showcase-GitHub%20Pages-30D158?style=for-the-badge&logo=githubpages&logoColor=white" alt="GitHub Pages" /></a>
  <a href="https://github.com/isthaison/esp32-os/releases"><img src="https://img.shields.io/github/v/release/isthaison/esp32-os?style=for-the-badge&color=FF9F0A" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/Rust-no__std%20Bare%20Metal-DE3F24?style=for-the-badge&logo=rust&logoColor=white" alt="Rust no_std" />
</p>

---

## Live Hardware Screenshots

Captured directly from real **ESP32-P4-Function-EV (1024×600 MIPI-DSI)** and **Waveshare ESP32-S3-Touch-LCD-4.3 (800×480 RGB565)** framebuffers:

| Home Screen & Dock (ESP32-P4) | Control Center (ESP32-P4) |
| :---: | :---: |
| ![Home P4](docs/screenshots/home-p4.png) | ![Control Center P4](docs/screenshots/control-p4.png) |

| Modular Settings (ESP32-P4) | Waveshare 4.3" Home Screen (ESP32-S3) |
| :---: | :---: |
| ![Settings P4](docs/screenshots/settings-p4.png) | ![Home S3](docs/screenshots/home-s3.png) |

Explore all live screenshots, browse the 30 React Native apps, and flash directly in your browser at **[isthaison.github.io/esp32-os](https://isthaison.github.io/esp32-os/)**.

---

## Install Directly from Browser (Zero Toolchain)

1. Open **[https://isthaison.github.io/esp32-os/#flash](https://isthaison.github.io/esp32-os/#flash)** in **Chrome, Edge, or Opera**.
2. Plug in your ESP32-P4 or ESP32-S3 board over USB-C.
3. Choose your board profile and click **Install ESP32-OS** (powered by **ESP Web Tools** + merged GitHub Release `.bin` binaries).

Or flash from the command line using `espflash`:

```bash
espflash write-bin 0x0 esp32-os-p4-function-ev.bin
```

---

## Key Features

- **Pure `no_std` Rust Kernel (`src/kernel/`)**: Cooperative async executor, PSRAM-aware heap allocator, `EspFS` (`/home`) & `EspPkg` (`/apps`) Flash filesystems, FAT32 MicroSD support, RTC/NTP-via-HTTP-Date wall clock, and interactive serial shell.
- **Tactile Slate MCU-First UI (`src/gui/`)**: Purpose-built opaque matte surfaces (`20ms` full-frame draw on both ESP32-P4 1024×600 and ESP32-S3 800×480 — zero PSRAM alpha-blend overdraw), 4-bit anti-aliased **Prompt** font (240 glyphs incl. Vietnamese), pure 32-bit SDF anti-aliased vector icons, zero-drift MIPI-DSI (with VDMA stall watchdog on ESP32-P4) and IRAM ping-pong SRAM bounce-buffer RGB LCD driver (on ESP32-S3).
- **100% React Native Fabric UI (`apps/*/App.tsx` -> `.eapp`)**:
  - Author apps in TypeScript TSX (`@esp32-os/react-native`) with full React Hooks (`useState`, `useReducer`, `useRef`, `useMemo`, `useCallback`, `useEffect`, `useInterval`), `<Navigator>` / `<Screen>` multi-screen stack, JSX `.map()` / `.flatMap()` / `.filter()`, and function control flow.
  - Compiles via `tools/esp32_app_sdk.py` into compact bytecode packages (`.eapp`, typically 0.5–3.8 KiB) executed by the embedded Mini-VM & Mini-Yoga Flexbox engine.
  - **Live USB / PC Studio Hot-Reload**: Push `.eapp` updates in < 1 second without reflashing firmware.
- **14 Unified OS Services (`src/services/`)**: `net`, `ble`, `pkg`, `cam`, `beep`, `display`, `fs`, `gpio`, `i2c`, `led`, `locale`, `notify`, `power`, `sys` — accessible identically from React Native `NativeModules` and the Serial Shell (`svc call ...` / `svc get ...`).
- **Native HTTPS (TLS 1.3) & Official App Store**: Shared `embedded-tls` + `smoltcp` HTTP/HTTPS client (`src/drivers/wireless/http.rs`) with automatic `301/302/307/308` redirect following and chunked decoding on both ESP32-P4 (via ESP32-C6 SDIO) and ESP32-S3 (native Wi-Fi). Official OTA App Store hosted at `https://isthaison.github.io/esp32-os/store/`.
- **Hardware Telemetry & Multimedia**: SC2336 MIPI-CSI camera with persistent `/home/photo.ppm` capture + Gallery preview (`<NativeView provider="photo" />`), ES8311/ES7210 I2S audio & spoken alarms, GPIO digital/ADC probing, and I2C bus scanner.
- **PC Studio & MCP Integration**: Native desktop Companion Studio (`pc-studio`) with embedded HTTP MCP server (`127.0.0.1:8765/mcp`) and `tools/esp32_os_mcp.py` for automated builds, flashing, UI touch/swipe testing, and live framebuffer capture.

---

## Supported Hardware Boards

| Board | SoC | Display | Key Peripherals | Cargo Build Alias |
| :--- | :--- | :--- | :--- | :--- |
| **ESP32-P4-Function-EV** | ESP32-P4 | 7" 1024×600 MIPI-DSI | GT911, ES8311, SC2336 CSI, C6 Wi-Fi/BLE | `cargo build-p4` |
| **Waveshare ESP32-S3-Touch-LCD-4.3** | ESP32-S3 | 4.3" 800×480 RGB565 | GT911, CH422G, MicroSD, SRAM Bounce Buffer | `cargo +esp build-s3-lcd-4-3` |
| **ESP32-S3-LCD-EV-Board v1.5** | ESP32-S3 | 480×480 RGB565 | FT5x06, TCA9554, ES8311/ES7210, Wi-Fi/BLE | `cargo +esp build-s3-lcd-ev-v1-5` |
| **Waveshare ESP32-P4-Module-DEV-KIT 7B** | ESP32-P4 | 7" 1024×600 MIPI-DSI | EK79007, GT911, ES8311, C6 SDIO | `cargo build-p4-7b` |
| **Guition JC1060P470C** | ESP32-P4 | 7" 1024×600 MIPI-DSI | JD9165BA, GT911, ES8311, C6 SDIO | `cargo build-jc1060p470` |
| **Waveshare ESP32-S3-Touch-LCD-7** | ESP32-S3 | 7" 800×480 RGB565 | GT911, CH422G, 8MB Octal PSRAM | `cargo +esp build-s3-lcd-7` |
| **LilyGO T-Display-S3 Touch** | ESP32-S3 | 1.9" 320×170 I80 | CST816S, LiPo Battery ADC, Wi-Fi/BLE | `cargo +esp build-t-display-s3-touch` |
| **ESP32-S3-BOX-3** | ESP32-S3 | 2.4" 320×240 SPI | ILI9342C, GT911, ES8311/ES7210, Wi-Fi/BLE | `cargo +esp build-s3-box-3` |
| **Sunton ESP32-8048S043** | ESP32-S3 | 4.3" 800×480 RGB565 | GT911, 8MB Octal PSRAM | `cargo +esp build-s3-8048s043` |
| **Elecrow CrowPanel 7" S3** | ESP32-S3 | 7" 800×480 RGB565 | GT911, Wi-Fi/BLE | `cargo +esp build-crowpanel-s3-7` |
| **ESP32-S3-DevKitC-1** | ESP32-S3 | Headless UART | USB-Serial, Flash `/home` & `/apps` | `cargo +esp build-s3` |

---

## Development Quick Start

### 1. Build & Validate All 30 React Native Apps
```bash
tsc -p apps/tsconfig.json
python3 tools/esp32_app_sdk.py test
python3 tools/esp32_app_sdk.py build all
python3 tools/esp32_app_sdk.py validate all
```

### 2. Build & Flash Firmware
```bash
# ESP32-P4-Function-EV (default target)
cargo build-p4
cargo flash-p4

# ESP32-S3 boards (requires Espressif Xtensa toolchain from `espup install`)
source ~/export-esp.sh
cargo +esp build-s3-lcd-ev-v1-5
cargo +esp flash-s3-lcd-4-3
```

### 3. Hot-Reload a React Native App over USB Serial
```bash
python3 tools/esp32_app_sdk.py reload calc --port /dev/ttyUSB1
python3 tools/esp32_app_sdk.py watch settings --port /dev/ttyUSB1
```

### 4. Build Release Firmware + Web Flasher Manifests
```bash
python3 tools/build_release.py --version v0.1.0 --boards all --profile release --out build/release
python3 tools/build_pages.py
```

Pushing a version tag (`git tag v0.1.0 && git push origin v0.1.0`) automatically triggers [`.github/workflows/release.yml`](.github/workflows/release.yml) to build merged `.bin` images and publish a GitHub Release, which then triggers [`.github/workflows/pages.yml`](.github/workflows/pages.yml) to update the live Web Flasher and Official App Store on GitHub Pages.

---

## Repository Layout

```text
esp32-os/
├── src/
│   ├── kernel/           # Cooperative executor, heap, EspFS (/home), EspPkg (/apps), App VM
│   ├── services/         # 14 unified OS Services (net, ble, pkg, cam, display, fs, gpio, i2c, ...)
│   ├── drivers/          # MIPI-DSI, S3 RGB SRAM bounce buffer, GT911/FT5x06, SC2336, ES8311, HTTP/TLS 1.3
│   ├── boards/           # Unified Device-Tree board manifests (ESP32-P4 & ESP32-S3)
│   └── gui/              # Tactile Slate Canvas, Prompt AA font, SDF vector icons, Mini-Yoga & Mini-Fabric runtime
├── apps/                 # 30 React Native TypeScript TSX apps (apps/<id>/App.tsx -> app.eapp)
├── sdk/react-native/     # @esp32-os/react-native TypeScript definitions (index.d.ts)
├── tools/                # esp32_app_sdk.py, build_release.py, build_pages.py, capture_showcase.py, esp32_os_mcp.py
├── pc-studio/            # Cross-platform ESP32-OS PC Studio with embedded HTTP MCP server
├── partitions/           # Per-board partition CSV tables & P4 v0.1 bootloader
├── docs/                 # UI_DESIGN_SYSTEM.md, GitHub Pages showcase & live screenshots
└── .github/workflows/    # release.yml (firmware releases), pages.yml (Web Flasher + Store), capture-showcase.yml
```

## Documentation

- [Tactile Slate UI Design System (MCU-First)](docs/UI_DESIGN_SYSTEM.md)
- [ESP32-OS Architecture Skill](.agents/skills/esp32-os-architecture/SKILL.md)
- [ESP32-OS MCP & PC Studio Skill](.agents/skills/esp32-os-mcp/SKILL.md)
