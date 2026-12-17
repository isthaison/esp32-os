# ESP32-OS App & UI Standard (`EspPkg v1` / React-Native-Inspired Runtime)

ESP32-OS keeps its firmware size $O(1)$ regardless of how many apps exist in the ecosystem by adopting a **React-Native-inspired architecture** tuned for bare-metal ESP32-P4 & ESP32-S3:

| Layer | ESP32-OS Implementation | Responsibility |
|---|---|---|
| **Mini-Yoga Flexbox** | `src/gui/runtime/layout.rs` | Zero-alloc 2-pass Flexbox (`Col`, `Row`, `gap`, `pad`, `flex`, `fixed_main`, `fixed_cross`) shared by draw & hit-test |
| **Mini-Fabric Renderer** | `src/gui/runtime/fabric.rs` | Parses `.eapp` component trees, pins navigation headers, and renders OS widgets (`components::*`) |
| **Per-App Mini-VM** | `src/kernel/app_vm.rs` | Isolated named integer/string state per app (`STATE\|key=val`) + `ON\|event\|stmt;stmt` evaluator (`set`, `inc`, `dec`, `toggle`, `if`) |
| **Unified OS Services** | `src/services/*.rs` | Single source of truth (`cam`, `beep`, `ble`, `display`, `fs`, `locale`, `net`, `pkg`, `power`, `sys`) for RN & Shell |
| **TSX → EAPP Compiler** | `tools/esp32_app_sdk.py build` | Compiles React Native `App.tsx` (`@esp32-os/react-native`) into compact `.eapp` packages (typically 100–1400 B) |

## Supported React Hooks (`App.tsx` → `.eapp`)

- `useState(init)` (`number | string | boolean`, including string setters `setNote("")` & functional updaters `setX(prev => prev + 1)`) → `STATE|key=val`
- `useReducer((state, action) => ..., init)` (state-machine actions via `if (action === "...")` or `switch`/`case`, zero extra opcodes) → `STATE|key=val` + inline `set`
- `useRef(init)` (`ref.current` reads/writes) → `STATE|ref=val`
- `useMemo(() => expr, [deps])` (true O(1) cached evaluation with bitmask dependency invalidation, `Math.floor(a / b)`) → `MEMO|key=expr`
- `useCallback(() => { ... }, [deps])` → deduplicated `ON|evN|...` event handler
- `useEffect(() => { ...; return () => { ... }; }, [])` (on-mount + unmount cleanup) → `EFFECT|mount|...` & `EFFECT|unmount|...`
- `useEffect(() => { ... }, [a, b])` (reactive dependency effect with O(1) `AtomicU32` watched-mask short-circuit) → `EFFECT|a,b|stmt;...`
- `useInterval(() => { ... }, ms)` / `useEffect(() => { setInterval(..., ms) }, [])` (lock-free `AtomicU32` next-due scheduler) → `TIMER|<ms>|stmt;...`

## Conditional JSX & TSX Parser Features (`App.tsx` → `.eapp`)

- `{cond && <View>...</View>}` → `IF|<cond>` ... `ENDIF` (reactive subtree mount/unmount on every state change; supports `&&`, `||`, `!`, `==`/`===`, `!=`/`!==`, `<`, `<=`, `>`, `>=`, string equality, and truthiness).
- `{cond ? <A /> : <B />}` → `IF|<cond>` ... `ELSE` ... `ENDIF` (nested up to depth 8).
- `{cond ? "Pause" : "Start"}` → inline ternary template `{cond?Pause:Start}` inside `<Text>` or `<TouchableOpacity>`.
- **Local Reusable Components**: `function MetricRow({ label, value }) { return (...); }` and `const CardBox = ({ children }) => (...)` are compile-time inlined with prop & `{children}` substitution (zero runtime overhead).
- **Loops & List Rendering (`.map()`, `.flatMap()`, `Array.from()`, `<FlatList>`)**:
  - `{ITEMS.map((item, idx) => (<View key={idx}>...</View>))}` — supports `const ITEMS = [...]`, inline `[...].map(...)`, destructured `({ label, freq }) => ...`, nested 2D `.map()`, and conditional JSX inside mapped items.
  - `{GROUPS.flatMap((g) => [<Text>{g.title}</Text>, ...])}`, `{GROUPS.flatMap((g) => g.items.map(...))}`, and chained `{GROUPS.flatMap((g) => g.items).map(...)}` — compile-time flattened with zero runtime overhead.
  - Chained array pipelines before `.map()`, `.flatMap()`, `for...of`, `.forEach()`, and `<FlatList>`: `.filter(...)`, `.slice(start, end?)`, and `.reverse()`.
  - `{Array.from({ length: N }, (_, i) => (<Text key={i}>Step {i + 1}</Text>))}` — fixed-count numbered loops (including `ARR.length`).
  - `<FlatList data={ITEMS} renderItem={({ item, index }) => (...)} />` for static data lists, or `<FlatList source="wifi_aps" onSelect="..." flex={1} />` for dynamic OS service lists (alias of `<List>`).
- **Control Flow, Loops & Helpers in Functions (`onPress`, `useCallback`, `useEffect`, `useInterval`, `function foo()`)**:
  - Branching: `if (cond) { ... } else if (cond2) { ... } else { ... }` and `switch (expr) { case v1: ...; break; default: ...; }` (single-evaluation condition/selector lowering, safe even when branches mutate tested state).
  - Runtime loops (`src/gui/runtime/fabric.rs` Mini-VM `while <cond>;...;end`, zero-alloc, bounded to 256 iterations & depth 4): `for (let i = 0; i < n; i++) { ... }`, `while (cond) { ... }`, `do { ... } while (cond)`, plus `break`, `continue`, local `let`, `i++`/`i--`, and `+=`/`-=`/`*=`/`/=`.
  - Compile-time unrolled loops over static arrays: `for (const item of ITEMS) { ... }` (including destructuring) and `ITEMS.forEach((item, idx) => { ... })` (including `.flatMap()`/`.filter()`/`.slice()`/`.reverse()` pipelines).
  - Named local functions `function helper() { ... }` / `const helper = () => { ... }` callable directly or via `onPress={() => helper()}`.
- **JSX Fragments & Template Literals**: `<> ... </>` / `<Fragment>`, `` {`Count: ${n}`} ``, boolean shorthand props (`disabled`), single-expression `useCallback(() => setX(x + 1), [x])`, and quote-safe comment stripping (`//`, `/* */`, `{/* */}`).

## Standard Host Components (`App.tsx` → `.eapp`)

- `<SafeAreaView title="..." subtitle="..." icon="...">` / `<Screen ...>` → `ICON|icon` + `H|title|subtitle`
- `<View style={...}>` / `<ScrollView style={...}>` → `COL|gap|flex|h|[w]|[pad]|[bg]|[radius]|[action]` / `ROW|...` ... `END`
- `<TouchableOpacity style={...} onPress={...}>` → clickable `ROW`/`COL` container or `BTN|label|action|variant|flex`
- `<Card title="..." body="..." />` → `CARD|title|body|flex`
- `<StatRow label1="..." value1="..." label2="..." value2="..." />` → `STAT|l1|v1|l2|v2`
- `<Text style={...}>...</Text>` → `TEXT|text|scale|[color]|[align]|[flex]|[width]`
- `<NativeView provider="cam" flex={1} />` → `VIEW|cam|1`
- `<Switch label="..." state="armed" />` → `TOG|label|armed`
- `<ProgressBar label="..." state="count" max={20} />` → `BAR|label|count|20`
- `<Slider label="..." state="vol" min={0} max={100} onValueChange="beep:vol" />` → `SLD|label|vol|0|100|beep:vol`
- `<TextInput label="..." state="note" placeholder="..." />` → `INP|label|note|placeholder`
- `<List source="..." onSelect="..." />` → `L|source|target|flex` (`wifi_aps`, `ble_devices`, `pkg_remote`, `pkg_installed`, `fs_files`, `sd_files`, `tasks`, `services`, `dmesg`)
- `<AppGrid />`, `<Dock apps="..." />`, `<RecentList />`, `<Spacer flex={1} />`

## Registered OS Services (`src/services/`)

| Namespace | Template Variables | Actions |
|---|---|---|
| `cam` | `{cam}` | `VIEW\|cam`, `cam:capture`, `cam:filter`, `cam:zoom`, `cam:ev+`, `cam:ev-` |
| `beep` | `{volume}`, `{alarm_voice_src}`, `{mic_level}`, `{mic_pct}` | `beep:<freq>:<ms>`, `beep:say:<text>` (`Audio.speak`), `beep:say_state:<key>` (`Audio.speakState`), `beep:alarm_voice` (`Audio.playAlarmVoice`), `beep:mic` (`Audio.testMic`), `beep:echo` (`Audio.echoTest`), `beep:wav:<sd_file>` (`Audio.playWav`), `beep:wav_state:<key>` (`Audio.playWavState`), `beep:vol:<pct>`, `beep:vol+`, `beep:vol-`, `beep:mute` |
| `ble` | `{ble}`, `{ble_state}`, `{ble_devices}` | `ble:toggle`, `ble:scan`, `ble:adv` |
| `display` | `{theme}`, `{accent}`, `{brightness}` | `display:theme`, `display:accent`, `display:accent:<teal\|blue\|violet\|green\|amber>`, `display:bright:<pct>`, `display:bright+`, `display:bright-` |
| `fs` | `{fs_files}`, `{fs_free}`, `{int_storage}`, `{ext_storage}`, `{apps_count}` | `fs:save:<f>:<k>`, `fs:load:<f>:<k>`, `fs:sd_load:<f>:<k>` (`Fs.loadSd`), `fs:sd_import:<f>` (`Fs.importSd`), `fs:sd_install:<f>` (`Fs.installSd`), `fs:rm:<f>`, `fs:mount_sd` |
| `led` | `{led}`, `{led_state}` | `led:on`, `led:off`, `led:toggle`, `led:rgb:<r>:<g>:<b>` (`Led.setRgb`), `led:preset:<warm\|cool\|red\|green\|blue\|purple\|off>` (`Led.setPreset`) |
| `gpio` | `{gpio_count}`, `{gpio_summary}`, `{gpio_reading}`, `{gpio_adc_pct}` | `gpio:high:<pin\|key>`, `gpio:low:<pin\|key>`, `gpio:toggle:<pin\|key>`, `gpio:read:<pin\|key>`, `gpio:adc:<pin\|key>` (`Gpio.readAnalog`), `gpio:pwm:<pin\|key>:<0..100>` (`Gpio.setPwm`), `gpio:all_off` (`Gpio.*`), `LIST\|gpio_pins` |
| `i2c` | `{i2c_count}`, `{i2c_summary}`, `{i2c_last}` | `i2c:scan` (`I2c.scan()`), `i2c:read:<addr\|key>:<reg>` (`I2c.readReg`), `i2c:write:<addr\|key>:<reg>:<val>` (`I2c.writeReg`), `LIST\|i2c_devs` |
| `locale` | `{lang}`, `{clock}`, `{date}`, `{datetime}`, `{iso_date}`, `{weekday}`, `{year}`, `{month}`, `{day}`, `{hour}`, `{minute}`, `{second}`, `{time_synced}`, `{alarm_time}`, `{alarm_state}`, `{alarm_countdown}`, `{alarm_ringing}`, `{tz}`, `{24h}` | `locale:en`, `locale:vi`, `locale:zh`, `locale:tz+`, `locale:tz-`, `locale:24h`, `locale:day+`, `locale:day-`, `locale:sync`, `locale:set_time:<h>:<m>`, `locale:set_date:<y>:<m>:<d>`, `locale:alarm_toggle`, `locale:alarm_set:<h>:<m>`, `locale:alarm_snooze`, `locale:alarm_dismiss`, `locale:alarm_test`, `locale:alarm_h+`/`-`, `locale:alarm_m+`/`-`, `locale:alarm_m1+`/`-` (also `DateTime.*`) |
| `net` | `{wifi}`, `{wifi_state}`, `{wifi_ssid}`, `{wifi_aps}`, `{eth}`, `{eth_state}`, `{net_link}`, `{net_stats}`, `{fetch_status}`, `{fetch_body}` | `net:scan`, `net:connect:<ssid>:<pass>`, `net:disconnect`, `net:fetch:<state_key>:<url_or_var>` (also `fetch(url).then(t => setState(t))`), `net:wifi`, `net:ble`, `net:store` |
| `notify` | `{notif_count}`, `{notif_unread}`, `{notif_latest}`, `{dnd_state}` | `notify:push:<title>:<body_or_var>` (`Notifications.send()`), `notify:speak` (`Notifications.speakLatest()`), `notify:dnd` (`Notifications.toggleDnd()`), `notify:clear`, `notify:open`, `LIST\|notifs` |
| `pkg` | `{pkg_count}`, `{pkg_installed}`, `{pkg_remote}`, `{pkg_repo}` | `pkg:sync`, `pkg:repo:<host>:<port>`, `pkg:install:<id>`, `pkg:remove:<id>`, `pkg:open:<id>` |
| `power` | `{battery}`, `{board}`, `{uptime}`, `{heap}`, `{ip}`, `{lock_state}`, `{auto_lock}` | `power:lock`, `power:lock_toggle`, `power:autolock_cycle`, `power:autolock:<secs>`, `power:pin:<4digits>`, `power:reset_cfg`, `power:reboot` |
| `sys` | `{tasks}`, `{services}`, `{heap_pct}`, `{recent_count}`, `{ram_free}`, `{os_ver}` | `sys:app:<id>`, `sys:tasks`, `sys:dashboard`, `sys:settings`, `sys:spawn`, `sys:kill:<key>` (`Sys.killTask`), `sys:reap`, `sys:clear_recent` |

## Responsive Design Rules

1. Wrap root content in `<SafeAreaView>` / `<Screen>` and `<ScrollView>` or `<View style={{ flex: 1 }}>` so layouts adapt cleanly from `320x170` (T-Display-S3) up to `1024x600` (ESP32-P4-Function-EV).
2. Keep `manifest.json` `id` and `title` within 24 UTF-8 bytes and compiled `app.eapp` under `2048` bytes.
3. Never hardcode absolute pixel coordinates — let Mini-Yoga Flexbox compute rects so visual layout and touch hitboxes always match.
