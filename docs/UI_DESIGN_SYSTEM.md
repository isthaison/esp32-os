# ESP32-OS UI Design System — Liquid Glass Specification

> **Canonical Reference**: Apple WWDC 2025 Session 356 — *"Get to know the new design system"* (`https://developer.apple.com/videos/play/wwdc2025/356/`) & *"Meet Liquid Glass"* (Session 219).
>
> This document is the **single source of truth** for redesigning and building all UI in **ESP32-OS** across every supported display (1024×600 ESP32-P4, 480×480 ESP32-S3, and compact 320×240 / 320×170 panels).

---

## 1. Three Foundational Pillars

Every screen, control, and React Native app in ESP32-OS must obey the three pillars of Apple's WWDC 2025 design system:

1. **Hierarchy** — Establish a clear separation between the **Content Layer** (app data, lists, camera feed, wallpaper) and the **Liquid Glass Control Layer** (floating navigation bars, Dock, Control Center, sliders, toolbars). Controls float *above* content without heavy opaque boxes or harsh 1px borders.
2. **Harmony (Concentricity & Shape Rhythm)** — Every nested container, badge, icon, and button follows strict mathematical **concentricity** so corners align harmoniously with their parent container and screen edges.
3. **Consistency** — One unified React Native primitive & `StyleSheet` design language across all 24+ apps and all hardware form factors (landscape 1024×600, square 480×480, compact 320×170).

---

## 2. Two-Layer Optical Architecture (Content vs. Liquid Glass)

### Layer 1: Content Layer (Edge-to-Edge)
- Content fills the screen cleanly from edge to edge (wallpaper bleeds behind Status Bar and Home Indicator on the Home Screen; `ScrollView` content slides smoothly underneath the floating Navigation Bar).
- Grouped data rows and cards use soft opaque/high-alpha **Surface Cards** (`backgroundColor: "card"`) — **never** heavy outlines, **never** nested Glass-on-Glass.
- Hierarchy inside content is achieved via **typography scale, color contrast, and generous spacing**, not 1px horizontal divider lines.

### Layer 2: Liquid Glass Control Layer (Floating Controls)
Because ESP32-P4/S3 renders in RGB565 without a GPU fragment shader, ESP32-OS approximates Liquid Glass optically in real time (`src/gui/canvas.rs`) using four primitives:
1. **Alpha-Blended Translucent Body**: `round_rect_alpha` (`alpha = 210..235`) so underlying wallpaper/content softly tints the control.
2. **Specular Top Rim Highlight**: Subtle 1px bright specular edge (`alpha = 60..90`) along the top/outer glass contour to create crisp lensing separation.
3. **Soft Elevation Shadow**: `round_rect_alpha(..., black, 55..90)` offset `+4..+6 px` vertically beneath floating glass panels (Dock, Control Center, Squircle icons, Slider knobs).
4. **Glossy Vertical Gradient**: `round_rect_gradient` on vibrant icon squircles & badges (lighter top `+45..55`, richer bottom `-30..38`).

> **CRITICAL RULE (WWDC25/356 — No Glass-on-Glass)**: Never stack two translucent glass panels on top of each other. Inside a floating Liquid Glass panel (e.g., Control Center), inner controls use solid/crisp Capsule fills (`#007AFF`, `#FF9500`, `surface_hi`) for maximum legibility.

---

## 3. Shape System & Concentricity Math

Session 356 defines exactly **three shape families**. Every `borderRadius` in ESP32-OS must belong to one of these:

| Shape Family | Rule / Formula | Mandatory Usage in ESP32-OS |
|---|---|---|
| **Capsule** | `borderRadius = height / 2` | All touch buttons, primary/secondary pills, switches, Control Center chunky sliders (`48px` tall → `r = 24`), Home Indicator, Dock (`r = 26`). |
| **Concentric** | `r_inner = max(r_outer - padding, 4)` | Any element nested inside a rounded parent! Example: a `28×28` icon badge inside a `row` with `borderRadius: 14, padding: 8` → `r_inner = max(14 - 8, 4) = 6..7`. A Dock icon inside a `r = 26, pad = 10` Dock → `r_inner = 16`. |
| **Fixed** | Constant radius (`12`, `14`, `16`, `28`) | Grouped Settings/About rows (`14`), full cards (`16`), floating glass sheets like Control Center (`28`). |

---

## 4. Color Tokens & Adaptive Light / Dark Palette

All apps use semantic tokens or official Apple iOS system colors — never raw retro teal/cyan defaults:

| Token | Light Mode (iOS Grouped) | Dark Mode (OLED) | Role |
|---|---|---|---|
| `bg` | `#F2F2F7` | `#000000` | Screen canvas background |
| `card` / `surface` | `#FFFFFF` | `#1C1C1E` | Grouped rows, list cards |
| `surface_hi` | `#E5E5EA` | `#2C2C2E` | Secondary pills, slider tracks, pressed state |
| `text` | `#000000` | `#FFFFFF` | Primary labels & titles |
| `muted` | `#636366` | `#AEAEB2` | Secondary values, subtitles |
| `faint` | `#8E8E93` | `#636366` | Chevrons (`>`), placeholders |
| `accent` (default) | `#007AFF` (iOS Blue) | `#0A84FF` | Primary actions, `< Back` / `< Home`, active sliders |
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
- **Fabric Renderer Enforcement** (`src/gui/runtime/fabric.rs`): `<View backgroundColor="card">`, `<Switch>`, `<List>` empty states & rows, `<RecentList>`, and `<ProgressBar>` tracks all render via `draw_smoked_surface()` (`smoked_card`, `r = 14`) for uniform Liquid Glass elevation across every app.

---

## 9. Redesign Checklist (Before Shipping Any UI Change)

- [ ] Follows **2-layer separation** (Content vs. Liquid Glass controls; zero Glass-on-Glass).
- [ ] Uses **Capsule / Concentric / Fixed** corner radii with zero 1px retro box borders.
- [ ] Written with standard React Native primitives + `StyleSheet.create` (multi-screen `<Navigator>` when an app has sub-views).
- [ ] Touch targets ≥ 44 px, zero hit-box overlap, zero Flash writes during drag.
- [ ] Compiled & validated (`python3 tools/esp32_app_sdk.py test && build all && validate all`).
- [ ] Built for both ESP32-P4 and ESP32-S3 and visually verified via PC Studio MCP screenshots.
