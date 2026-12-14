---
name: esp32-os-architecture
description: Authoritative architecture guide for ESP32-OS: pure Rust no_std kernel, unified OS Services (src/services/), and 100% React Native Fabric UI (apps/*/App.tsx -> .eapp).
---

# ESP32-OS Architecture

ESP32-OS follows an **Ubuntu-inspired modular kernel + OS Service Bus + React Native UI Runtime** architecture so the bare-metal Rust firmware stays slim across ESP32-P4 and ESP32-S3 boards while all UI apps live as tiny `.eapp` packages.

## 1. Core Layers

1. **Kernel & Drivers (`src/kernel/`, `src/boards/`, `src/drivers/`)**
   - `no_std` cooperative async executor, heap, Flash `/home` (`EspFS`) & `/apps` (`EspPkg`).
   - **Boot ordering rule (ESP32-P4 MIPI-DSI)**: Mount Flash filesystems (`storage::init()`, `pkg::init()`) **before** `board::bring_up_board()` so SPI Flash ROM cache stalls never starve the MIPI-DSI DPI FIFO.
   - `pkg.rs` caches installed `.eapp` bytecode in RAM at boot (`code_cache`) and embeds only 5 tiny bootstrap system `.eapp`s (`launcher`, `switcher`, `wifi`, `bluetooth`, `store`, ~1.46 KiB total), which are automatically overridden if a newer version is installed in `/apps`.

2. **Unified OS Services (`src/services/`)**
   - Single source of truth implementing `OsService` (`name()`, `kind()`, `detail()`, `is_available()`, `resolve_var()`, `call()`).
   - Registered into `kernel::service` at boot (`services::init()`).
   - Serves **both** React Native `NativeModules` (`fabric.rs`) and Serial Shell (`svc`, `svc call <ns> <cmd>`, `svc get <tag>`).
   - Registered services: `net`, `ble`, `pkg`, `cam`, `beep`, `display`, `fs`, `locale`, `power`, `sys`.

3. **100% React Native Fabric UI (`src/gui/runtime/`)**
   - `Screen::AppHost` is the **only** UI screen in `src/gui/apps/mod.rs` (`APP_TABLE`); zero legacy Rust app screens remain.
   - All screens — including `launcher`, `switcher`, `wifi`, `bluetooth`, `store`, `control`, `files`, `settings`, `camera`, `tasks`, `sysmon`, and user apps (24 apps total in `apps/index.json`) — are authored in TypeScript/TSX (`apps/<id>/App.tsx` using `@esp32-os/react-native`), compiled to `.eapp` by `tools/esp32_app_sdk.py`, laid out by Mini-Yoga Flexbox (`layout.rs`), rendered by Mini-Fabric (`fabric.rs`), and executed by `kernel::app_vm`.
   - Core Fabric primitives: `<Screen icon="...">` (`ICON|<name>`), `<AppGrid />` (`G|apps`), `<RecentList />` (`G|recent`), `<List source="..." onSelect="..." />` (`L|<src>|<key>`, supporting `wifi_aps`, `ble_devices`, `pkg_remote`, `pkg_installed`, `fs_files`), `<NativeView provider="cam" />` (`VIEW|cam`), `<TextInput />` (auto-pops up an on-screen touch QWERTY keyboard overlay), `<Slider />`, `<Switch />`, and dynamic `{var}` interpolation in `<Text>`, `<Card>`, `<StatRow>`, and `<TouchableOpacity>` labels.

## 2. Adding a New App or OS Capability

1. **Add capability (if needed)** in `src/services/<domain>.rs`, register in `SERVICES` (`src/services/mod.rs`), and declare its TypeScript signature in `sdk/react-native/index.d.ts` + mapping in `tools/esp32_app_sdk.py`.
2. **Create app** in `apps/<id>/App.tsx` + `apps/<id>/manifest.json`, and register it in `apps/index.json`.
3. **Compile & validate** all apps before building firmware:
   ```bash
   python3 tools/esp32_app_sdk.py test && python3 tools/esp32_app_sdk.py build all && python3 tools/esp32_app_sdk.py validate all
   ```
4. **Build firmware** for target boards (`build_firmware(board="p4-function-ev")` and `cargo +esp build-s3-lcd-ev-v1-5`).
