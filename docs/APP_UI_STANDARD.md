# ESP32-OS App & UI Standard (`EspPkg v1` / React-Native-Inspired Runtime)

ESP32-OS keeps its firmware size $O(1)$ regardless of how many apps exist in the ecosystem by adopting a **React-Native-inspired architecture** tuned for bare-metal ESP32-P4 & ESP32-S3:

| Layer | ESP32-OS Implementation | Responsibility |
|---|---|---|
| **Mini-Yoga Flexbox** | `src/gui/runtime/layout.rs` | Zero-alloc 2-pass Flexbox (`Col`, `Row`, `gap`, `pad`, `flex`, fixed main size) shared by draw & hit-test |
| **Mini-Fabric Renderer** | `src/gui/runtime/fabric.rs` | Parses `.eapp` component trees and renders standard OS widgets (`components::*`) |
| **Per-App Mini-VM** | `src/kernel/app_vm.rs` | Isolated named state per app (`STATE\|key=val`) + `ON\|event\|stmt;stmt` evaluator (`set`, `inc`, `dec`, `toggle`, `if`) |
| **Native Providers (TurboModules)** | `src/gui/providers/*.rs` | Independent capability modules (`cam`, `beep`, `display`, `fs`, `locale`, `net`, `power`) |
| **TSX → EAPP Compiler** | `tools/esp32_app_sdk.py build` | Compiles React-style `App.tsx` into compact `.eapp` packages (typically 200–500 B) |

## Standard Host Components (`App.tsx` → `.eapp`)

- `<Screen title="..." subtitle="...">` → `H|title|subtitle`
- `<Col gap={8} flex={1}>...</Col>` → `COL|8|1|0` ... `END`
- `<Row gap={8} height={36}>...</Row>` → `ROW|8|0|36` ... `END`
- `<Card title="..." body="..." />` → `CARD|title|body|flex`
- `<Stat label1="..." value1="..." label2="..." value2="..." />` → `STAT|l1|v1|l2|v2`
- `<Text text="..." scale={1} />` → `TEXT|text|scale`
- `<NativeView provider="cam" flex={1} />` → `VIEW|cam|1`
- `<Switch label="..." state="armed" />` → `TOG|label|armed`
- `<Progress label="..." state="count" max={20} />` → `BAR|label|count|20`
- `<Button title="..." variant="primary|secondary|danger" onPress={() => ...} />` → `BTN|title|action|variant|flex`
- `<Spacer flex={1} />` → `SPACER|1`

## Registered Native Providers (`src/gui/providers/`)

| Namespace | Template Variables | Actions |
|---|---|---|
| `cam` | `{cam}` | `VIEW\|cam`, `cam:capture`, `cam:filter`, `cam:zoom`, `cam:ev+`, `cam:ev-` |
| `beep` | — | `beep:<freq>:<ms>` |
| `display` | `{theme}`, `{brightness}` | `display:theme`, `display:accent`, `display:bright+`, `display:bright-` |
| `fs` | `{fs_files}`, `{fs_free}`, `{apps_count}` | `fs:rm:<filename>` |
| `locale` | `{lang}`, `{clock}`, `{tz}`, `{24h}` | `locale:en`, `locale:vi`, `locale:zh`, `locale:tz+`, `locale:tz-`, `locale:24h` |
| `net` | `{wifi}`, `{ble}` | `net:wifi`, `net:ble`, `net:store` |
| `power` | `{battery}`, `{board}`, `{uptime}`, `{heap}`, `{ip}` | `power:reboot` |

## Responsive Design Rules

1. Always wrap the root screen content in `<Col gap={8} flex={1}>` so it adapts cleanly from `320x170` (T-Display-S3) up to `1024x600` (ESP32-P4-Function-EV).
2. Keep `manifest.json` `id` and `title` within 24 UTF-8 bytes and compiled `app.eapp` under `2048` bytes.
3. Never hardcode absolute pixel coordinates — let Mini-Yoga Flexbox compute rects so visual layout and touch hitboxes always match.
