---
name: esp32-os-architecture
description: Authoritative architecture guide for ESP32-OS: pure Rust no_std kernel, unified OS Services (src/services/), 100% React Native Fabric UI (apps/*/App.tsx -> .eapp), HTTPS/TLS 1.3 App Store, and GitHub Pages Web Flasher.
---

# ESP32-OS Architecture

ESP32-OS follows an **Ubuntu-inspired modular kernel + OS Service Bus + React Native UI Runtime** architecture so the bare-metal Rust firmware stays slim across ESP32-P4 and ESP32-S3 boards while all UI apps live as tiny `.eapp` packages.

## 1. Core Layers

1. **Kernel & Drivers (`src/kernel/`, `src/boards/`, `src/drivers/`)**
   - `no_std` cooperative async executor, PSRAM-aware heap, Flash `/home` (`EspFS`) & `/apps` (`EspPkg`).
   - **ESP32-P4 MIPI-DSI stability rules**:
     - Mount Flash filesystems (`storage::init()`, `pkg::init()`) and bring up audio/camera/SDIO **before** initializing MIPI-DSI + GT911 + GUI at the end of `src/boards/p4_common.rs` so Flash cache stalls never starve the DPI FIFO.
     - `vendor/esp-hal/src/mipi_dsi/dpi.rs` tracks `VDMA_ISR_COUNT` and recovers stalled bridge/VDMA channels automatically.
   - **ESP32-S3 RGB LCD stability rules**:
     - `src/drivers/display/s3_rgb.rs` uses a 4-line IRAM ping-pong SRAM bounce buffer (`BOUNCE_LINES = 4`, 12.8 KiB total — do not exceed 4 lines or `s3-lcd-ev-v1-5` DRAM stack overflows alongside `esp-radio`) with `DMA_OUT_CH0` `Priority3` ISR and 14 MHz ST7262 porches (`hsw=4, hbp=88, hfp=40, vsw=4, vbp=32, vfp=13`). Never enable `lcd_always_out_en` in RGB mode.
   - **Shared HTTP/HTTPS (TLS 1.3) client (`src/drivers/wireless/http.rs` & `src/services/net.rs`)**:
     - `eth_p4.rs` (ESP32-P4 EMAC RMII Ethernet), `net_c6.rs` (ESP32-P4 via ESP32-C6 SDIO Wi-Fi), and `net_s3.rs` (ESP32-S3 native Wi-Fi) share `http.rs`: `embedded-tls` TLS 1.3 (`run_https_request<D: Device>`), HTTP status code validation, automatic `301/302/303/307/308` redirect following (including HTTP -> HTTPS upgrade, max 3 hops), `Transfer-Encoding: chunked` decoding, and RFC 7231 `Date:` header RTC sync. `src/services/net.rs` exposes unified `NetTransport` (`active_ip()`, `any_online()`, `dispatch_http_get()`, `poll_http()`, `sync_time()`) preferring wired Ethernet when online and falling back to Wi-Fi.
   - **Official App Store & Package Manager (`src/kernel/pkg.rs`)**:
     - Default repo is `https://isthaison.github.io:443/esp32-os/store/` (served from GitHub Pages).
     - Caches installed `.eapp` bytecode in RAM at boot (`code_cache`) and embeds only 5 tiny bootstrap system `.eapp`s (`launcher`, `switcher`, `wifi`, `bluetooth`, `store`), automatically overridden by newer versions in `/apps`. `MAX_CODE_SIZE = 3968` bytes (`apps/settings/app.eapp` is ~3816 B — watch size budget).

2. **Unified OS Services (`src/services/`)**
   - Single source of truth implementing `OsService` (`name()`, `kind()`, `detail()`, `is_available()`, `resolve_var()`, `call()`).
   - Registered into `kernel::service` at boot (`services::init()`).
   - Serves **both** React Native `NativeModules` (`fabric.rs`) and Serial Shell (`svc`, `svc call <ns> <cmd>`, `svc get <tag>`).
   - Registered services (15): `net`, `ble`, `pkg`, `cam`, `beep`, `display`, `fs`, `gpio`, `i2c`, `led`, `locale`, `map`, `notify`, `power`, `sys`.
   - Camera (`src/drivers/camera/sc2336.rs`, `src/services/camera.rs`) supports persistent `/home/photo.ppm` (`40x30` P6 PPM) capture + RAM thumbnail cache rendered via `<NativeView provider="photo" />`.
   - Google Maps (`src/services/map.rs`, `apps/maps/App.tsx`) supports live 256×256 PNG tile fetching + `miniz_oxide` PSRAM LRU cache rendered via `Canvas::blit_rgb565` inside `<NativeView provider="map" />`, plus online Nominatim place geocoding.

3. **100% React Native Fabric UI (`src/gui/runtime/`) & Tactile Slate MCU-First Design System (`docs/UI_DESIGN_SYSTEM.md`)**
   - `Screen::AppHost` is the **only** UI screen in `src/gui/apps/mod.rs` (`APP_TABLE`); zero legacy Rust app screens remain.
   - **Authoritative UI Design Spec**: Follow `docs/UI_DESIGN_SYSTEM.md` (**ESP32-OS Tactile Slate — MCU-First**):
     - **Zero PSRAM Read-Modify-Write Overdraw**: Backgrounds (`canvas.clear(theme::bg())`), cards (`smoked_card()` / `draw_smoked_surface()`), floating panels (`liquid_glass()`), icon tiles, sliders, and keyboard keys are single-pass opaque `round_rect()` / `fill_rect()` writes (`~20ms` frame draw on both P4 1024×600 and S3 800×480 — 3× faster than translucent alpha glass).
     - **Palette (`src/gui/theme.rs`)**: Obsidian Slate Dark (`#0E1117` bg, `#13171F` chrome top bar + 1px `#222A38` divider, `#181E28` surface, `#242C3A` surface_hi, `#2C3646` border) & Paper Slate Light (`#F1F4F8` bg, `#FFFFFF` surface, `#E2E8F0` surface_hi).
     - **Typography & Icons**: 4-bit anti-aliased **Prompt** font (`src/gui/font_prompt.rs`, 240 glyphs including Vietnamese & UI symbols) + pure 32-bit integer Q4 SDF anti-aliased vector icons (`src/gui/icons.rs`, `aa_circle`, `aa_ring`, `aa_arc_top`, `aa_line_thick`, `aa_triangle` in `src/gui/canvas.rs` — never use `i64` division in RV32 render loops).
     - **Canonical `StyleSheet` tokens across all 30 apps**: `borderRadius: 14` (grouped rows/banners), `borderRadius: 16` (hero/metric/display/tile cards), `borderRadius: 7` (concentric 28×28 icon badges inside `r = 14` rows), Capsule (`height / 2`) for buttons/Dock/sliders, `>= 42–44 px` touch targets, semantic tokens (`"card"`, `"surface_hi"`, `"accent"`, `"text"`, `"muted"`), zero Flash I/O during live drags (`set_brightness_live()`).
   - **Multi-Screen Navigation**: `<Navigator initial="main" icon="...">` + `<Screen name="..." title="...">` + `navigation.navigate("name")` / `navigation.goBack()` (`SCR|...|ENDSCR`, `NAV_STACK` depth 6, automatic `< Back` vs `< Home` pinned Navigation Bar).
   - All 31 apps (`apps/index.json`) are authored in TypeScript/TSX (`apps/<id>/App.tsx` using `@esp32-os/react-native`), compiled to `.eapp` by `tools/esp32_app_sdk.py`, laid out by Mini-Yoga Flexbox (`layout.rs`), rendered by Mini-Fabric (`fabric.rs`), and executed by `kernel::app_vm`.
   - Core Fabric primitives: `<Navigator>`, `<Screen>`, `<SafeAreaView>`, `<ScrollView>`, `<View>`, `<TouchableOpacity>`, `<Text>`, `<AppGrid />`, `<Dock />`, `<RecentList />`, `<List>` / `<FlatList>`, `<NativeView provider="cam" | "photo" | "map" />`, `<TextInput />`, `<Slider />`, `<ProgressBar />`, `<Switch />`.
   - Full React Hooks (`useState`, `useReducer`, `useRef`, `useMemo`, `useCallback`, `useEffect`, `useInterval`), JSX list rendering (`.map()`, `.flatMap()`, `.filter()`, `.slice()`, `.reverse()`, `Array.from()`), and function control flow (`for`, `while`, `do...while`, `for...of`, `.forEach()`, `if/else`, `switch/case`).

4. **GitHub Pages, Releases & Web Flasher (`tools/`, `.github/workflows/`)**
   - `tools/build_release.py`: Builds `--release` merged `.bin` images (`espflash save-image --merge --skip-padding`, using `partitions/bootloader-p4-v01.bin` for P4), ESP Web Tools manifests (`manifest-<board>.json`), `firmware-catalog.json`, and `SHA256SUMS.txt`.
   - `tools/build_pages.py`: Generates mobile-responsive `docs/index.html` (Tactile Slate UI Showcase + **ESP Web Tools** `#flash` Web Flasher + 11-board visual gallery with hardware & per-board UI SVGs in `docs/boards/*.svg` + 31-app catalog) and mirrors all compiled `.eapp` packages into `docs/store/` (gitignored, built in CI).
   - `tools/capture_showcase.py`: Captures native PNG screenshots from connected P4/S3 boards via PC Studio HTTP MCP (`127.0.0.1:8765/mcp`) with automatic standalone `Esp32McpCore` fallback + `wait_board_ready()` boot-settle check into `docs/screenshots/`.
   - `.github/workflows/release.yml`: Triggered on `v*` tags / `workflow_dispatch` to build & attach merged `.bin` + manifests to GitHub Releases.
   - `.github/workflows/pages.yml`: Triggered on `push` to `main` or `release: [published]`; downloads latest release firmware into `docs/firmware/` (same-origin, zero CORS) and deploys GitHub Pages.

## 2. Standard Verification Checklist

1. **Apps & SDK**:
   ```bash
   tsc -p apps/tsconfig.json
   python3 tools/esp32_app_sdk.py test
   python3 tools/esp32_app_sdk.py build all
   python3 tools/esp32_app_sdk.py validate all
   python3 tools/build_pages.py
   ```
2. **Firmware Builds**:
   - ESP32-P4: `build_firmware(board="p4-function-ev")` (or `cargo build-p4`)
   - ESP32-S3: `source ~/export-esp.sh && cargo +esp build-s3-lcd-ev-v1-5`
3. **Git Hygiene**: Never run `git add -A` (avoid committing `build/`, `tools/__pycache__/`, or temporary files); stage only explicitly modified files.
