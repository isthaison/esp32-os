# ESP32-OS UI Design System — Tactile Slate (MCU-First)

> **Design Identity**: Purpose-built, fast, high-contrast embedded OS UI designed specifically for **ESP32-P4** (1024×600) and **ESP32-S3** (800×480 / 480×480 / 320×240) software-rendered RGB565 displays without a GPU.
>
> Instead of heavy translucent glass shaders or full-screen alpha-blended gradients that bottleneck PSRAM bandwidth, ESP32-OS uses **Tactile Slate**: solid opaque matte surfaces, crisp anti-aliased **Prompt** typography, smooth SDF vector icons, and clear visual hierarchy.

---

## 1. Three Foundational Pillars

1. **MCU-First Performance (Zero Unnecessary Overdraw)** — Every background, card, button, icon tile, slider, and keyboard key is a single-pass opaque `round_rect` / `fill_rect` write (`slice::fill()`). **Zero** PSRAM read-modify-write alpha blending for cards, **zero** drop-shadow passes, and **zero** per-row gradient loops. Anti-aliasing is reserved strictly for edges where it matters most: 4-bit **Prompt** glyph edges, sub-pixel rounded corners, and Q4 SDF vector icons.
2. **Clarity & Practical Ergonomics** — Clear visual separation via surface luminance steps (`bg` → `surface` → `surface_hi`), generous `>= 44 px` touch targets, a persistent solid top status bar with 1px hairline, and instant tactile press-in feedback.
3. **Consistency** — One unified React Native primitive & `StyleSheet` design language across all apps and all hardware form factors (1024×600, 800×480, 480×480, 320×240, 320×170).

---

## 2. Two-Layer Surface Architecture (Opaque Matte)

### Layer 1: Content Layer (Flat Matte Surfaces)
- Screen canvas is a clean solid fill (`theme::bg()` — single fast `canvas.clear()`).
- Grouped rows and cards (`smoked_card()` / `backgroundColor: "card"`) are solid `theme::surface()` rounded rectangles with zero chalky borders in Dark mode (and subtle `theme::divider()` hairline in Light mode).
- Hierarchy inside content is achieved via **typography scale, luminance contrast, and generous spacing**.

### Layer 2: Chrome & Floating Controls (Tactile Elevated)
- Persistent Top Status Bar uses solid `theme::chrome()` with a 1px `theme::divider()` bottom hairline for clean separation from app content.
- Floating controls (`liquid_glass()` — Dock, `< Home` / `< Back` pill, Toasts, Keyboard panel) use solid opaque `theme::surface()` + a crisp 1px `theme::border()` structural hairline (and pure solid fill with no border on saturated accent buttons).
- Modal overlays (Control Shade, Notification Shade) use a single 1-instruction 50% bit-shift scrim (`(*px >> 1) & 0x7BEF`).

---

## 3. Shape System & Concentricity Math

Every `borderRadius` in ESP32-OS belongs to one of three clean shape families:

| Shape Family | Rule / Formula | Mandatory Usage in ESP32-OS |
|---|---|---|
| **Capsule** | `borderRadius = height / 2` | Action buttons, primary/secondary pills, switches, Control Center sliders (`48px` tall → `r = 24`), Home Indicator, Dock (`r = 18..28`). |
| **Concentric** | `r_inner = max(r_outer - padding, 4)` | Any element nested inside a rounded parent (e.g., `28×28` icon badge inside a `r = 14` row → `r = 7`). |
| **Fixed** | Constant radius (`12`, `14`, `16`) | Grouped Settings/About rows (`14`), full cards & hero tiles (`16`), app launcher tiles (`10..16`). |

---

## 4. Color Tokens & Adaptive Light / Dark Palette (Tactile Slate)

All apps use semantic tokens — never hardcoded hex backgrounds for cards:

| Token | Light Mode (Paper Slate) | Dark Mode (Obsidian Slate) | Role |
|---|---|---|---|
| `bg` | `#F1F4F8` | `#0E1117` | Screen canvas background |
| `chrome` | `#FFFFFF` | `#13171F` | Top status bar |
| `card` / `surface` | `#FFFFFF` | `#181E28` | Grouped rows, list cards, dock |
| `surface_hi` | `#E2E8F0` | `#242C3A` | Secondary pills, slider tracks, pressed state |
| `border` | `#CED6E2` | `#2C3646` | Structural hairline for floating panels |
| `divider` | `#DEE4EE` | `#222A38` | Top bar hairline / light-mode card edge |
| `text` | `#0F172A` | `#F2F5FA` | Primary labels & titles |
| `muted` | `#475569` | `#9CA8BA` | Secondary values, subtitles |
| `faint` | `#78869A` | `#6C788A` | Chevrons (`>`), placeholders |
| `accent` (default) | `#007AFF` | `#0A84FF` | Primary actions, `< Back` / `< Home`, active sliders |
| `green` / `success` | `#34C759` | `#30D158` | Connected Wi-Fi, Battery, Switches ON |
| `orange` / `amber` | `#FF9500` | `#FF9F0A` | Brightness slider, Calculator operators |
| `red` / `danger` | `#FF3B30` | `#FF453A` | Disconnect, Delete, Reboot, Remove |
| `purple` / `indigo` | `#AF52DE` / `#5856D6` | `#BF5AF2` / `#5E5CE6` | Region, Tasks, Creative accents |

---

## 5. Touch Ergonomics & 60 FPS Interaction Standards

Embedded touchscreens (GT911 on P4, FT5x06 on S3) require generous, zero-stutter touch geometry:

1. **Minimum Touch Target**:
   - Interactive rows & buttons: **≥ 40–44 px** height.
   - Control Center sliders (Brightness / Volume): **48 px tall Capsule** with inline icon + live `%` readout and **≥ 18 px vertical gap** between adjacent sliders.
   - In-app sliders (`<Slider />`): **56 px** total row height with `24 px` circular white thumb knob + soft shadow.
2. **Zero Hit-Box Overlap**:
   - `slider_hit` vertical padding is strictly `PAD_Y = 6` so stacked sliders never steal each other's touch events.
3. **Zero Flash I/O During Drag**:
   - Dragging Brightness, Volume, or ScrollView MUST update RAM + hardware PWM/I2C registers only (`set_brightness_live()` — 0 ms latency).
   - Persisting to NOR Flash NVS (`config::set_brightness()`) happens **strictly once on finger release (`on_up`)**.
4. **Pure `u32` Slider Math on RV32**:
   - Always compute knob/fill pixel positions with `u32` saturating arithmetic (`clamped.saturating_mul(usable) / span`) to avoid RV32 `i64` division anomalies.
5. **No Dynamic Island**:
   - Status Bar stays clean and minimal: Left = live synced clock (`HH:MM`), Right = Wi-Fi + Bluetooth + Battery icon & `%`.

---

## 6. Navigation & Multi-Screen React Native Architecture

### Style-Driven Primitives (No Redundant Custom Components)
Apps are authored in **100% standard React Native** (`apps/<id>/App.tsx`) using ONLY core primitives + `StyleSheet.create`:
- **Navigation**: `<Navigator initial="main" icon="...">`, `<Screen name="..." title="...">`, `navigation.navigate("name")`, `navigation.goBack()`.
- **Layout & Content**: `<SafeAreaView>`, `<ScrollView>`, `<View>`, `<TouchableOpacity>`, `<Text>`, `<Spacer>`.
- **Controls**: `<Slider>`, `<Switch>`, `<TextInput>`, `<List source="...">`, `<NativeView provider="cam">`, `<AppGrid>`, `<Dock>`, `<RecentList>`.
- **Rule**: Never invent one-off custom JSX components (like `<SettingRow />`) when standard `<TouchableOpacity>` + `<View>` + `<Text>` + `StyleSheet.create` expresses the layout cleanly.

### Floating Navigation Bar Behavior
- **Root Screen (`NAV_STACK` depth = 0)**: Top-left displays `< Home` in iOS System Blue; tapping returns to `launcher`.
- **Sub-Screen (`NAV_STACK` depth > 0)**: Top-left automatically displays `< Back` in iOS System Blue; tapping pops `NAV_STACK`, resets scroll to `0`, and returns to the parent screen.
- **Sticky Scrolling**: Content scrolls cleanly underneath the pinned Navigation Bar.

---

## 7. Responsive Multi-Board Layout Matrix

Every app must look crisp on all supported displays without clipping:

| Target Board | Resolution | Grid Columns | Row Height | Value Column Strategy |
|---|---|---|---|---|
| **ESP32-P4-Function-EV** | 1024×600 (16:9) | 6 cols, 60px squircles | 44–48 px | `flex: 1` or `width: 150..220` |
| **ESP32-S3-LCD-EV-1.5** | 480×480 (1:1) | 4 cols, 48px squircles | 42–44 px | Prefer `flex: 1` right-aligned values |
| **Compact SPI Panels** | 320×240 / 320×170 | 3–4 cols, 34px squircles | 32–36 px | Auto-compact mode (`height < 240`) |

---

## 8. Canonical React Native `StyleSheet` Recipe

Every app in `apps/*/App.tsx` MUST use these exact geometry tokens so all 30+ apps feel like one cohesive operating system:

```ts
const styles = StyleSheet.create({
  // Screen column / scroll container
  col: { flex: 1, gap: 8 },
  // Grouped row / list item / banner (Fixed r = 14, touch target >= 44px)
  row: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  // Hero / metric / display / feature tile (Fixed r = 16)
  hero: { height: 96, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 16 },
  // Concentric icon badge inside r = 14 row (r_inner = max(14 - 8, 4) = 7)
  badge: { width: 28, height: 28, borderRadius: 7 },
  // Bottom/inline action pill bar (Capsule buttons rendered by Fabric, >= 44px)
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
```

- **Never** use off-spec radii (`12`, `18`, `20`, `6`) on content cards/rows/badges.
- **Never** use non-iOS Tailwind hexes (`#14B8A6`, `#8A5CF6`) or opaque raw gray (`#333333`) where semantic `"card"` / `"surface_hi"` or Apple system colors (`#007AFF`, `#30B0C7`, `#34C759`, `#FF9500`, `#FF3B30`, `#5856D6`, `#AF52DE`) apply.
- **Fabric Renderer Enforcement** (`src/gui/runtime/fabric.rs`): `<View backgroundColor="card">`, `<Switch>`, `<List>` empty states & rows, `<RecentList>`, and `<ProgressBar>` tracks all render via `draw_smoked_surface()` (`smoked_card`, opaque `theme::surface()`, `r = 14`) for uniform, zero-overdraw Tactile Slate surfaces across every app.

---

## 9. Redesign Checklist (Before Shipping Any UI Change)

- [ ] Follows **2-layer opaque matte separation** (solid `bg` / `surface` content + crisp `chrome` / `border` floating controls; zero PSRAM read-modify-write alpha cards).
- [ ] Uses **Capsule / Concentric / Fixed** corner radii with zero 1px retro box borders.
- [ ] Written with standard React Native primitives + `StyleSheet.create` (multi-screen `<Navigator>` when an app has sub-views).
- [ ] Touch targets ≥ 44 px, zero hit-box overlap, zero Flash writes during drag.
- [ ] Compiled & validated (`python3 tools/esp32_app_sdk.py test && build all && validate all`).
- [ ] Built for both ESP32-P4 and ESP32-S3 and visually verified via PC Studio MCP screenshots.
