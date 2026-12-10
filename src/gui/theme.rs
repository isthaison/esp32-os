//! Dynamic colour palette (Dark/Light mode + Accent presets) for the GUI.

use portable_atomic::{AtomicU8, Ordering};

/// A packed RGB565 colour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Color(pub u16);

/// Build a colour from 8-bit components, truncating to RGB565.
pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color((((r as u16) & 0xF8) << 8) | (((g as u16) & 0xFC) << 3) | ((b as u16) >> 3))
}

impl Color {
    /// Linear interpolation between two colours (`t` = 0..=255).
    pub const fn lerp(self, other: Color, t: u16) -> Color {
        let t = if t > 255 { 255 } else { t };
        let r0 = (self.0 >> 11) & 0x1F;
        let g0 = (self.0 >> 5) & 0x3F;
        let b0 = self.0 & 0x1F;
        let r1 = (other.0 >> 11) & 0x1F;
        let g1 = (other.0 >> 5) & 0x3F;
        let b1 = other.0 & 0x1F;

        let r = (r0 as u32 * (255 - t as u32) + r1 as u32 * t as u32) / 255;
        let g = (g0 as u32 * (255 - t as u32) + g1 as u32 * t as u32) / 255;
        let b = (b0 as u32 * (255 - t as u32) + b1 as u32 * t as u32) / 255;

        Color(((r as u16) << 11) | ((g as u16) << 5) | b as u16)
    }

    /// Scale the brightness of a colour (`scale` = 0..=255).
    pub const fn shade(self, scale: u16) -> Color {
        let scale = if scale > 255 { 255 } else { scale };
        self.lerp(Color(0), 255 - scale)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ThemeMode {
    Dark = 0,
    Light = 1,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AccentPreset {
    Teal = 0,
    Blue = 1,
    Violet = 2,
    Green = 3,
    Amber = 4,
}

static MODE: AtomicU8 = AtomicU8::new(ThemeMode::Dark as u8);
static ACCENT_ID: AtomicU8 = AtomicU8::new(AccentPreset::Teal as u8);

pub fn mode() -> ThemeMode {
    match MODE.load(Ordering::Relaxed) {
        1 => ThemeMode::Light,
        _ => ThemeMode::Dark,
    }
}

pub fn set_mode(m: ThemeMode) {
    MODE.store(m as u8, Ordering::Relaxed);
}

pub fn accent_preset() -> AccentPreset {
    match ACCENT_ID.load(Ordering::Relaxed) {
        1 => AccentPreset::Blue,
        2 => AccentPreset::Violet,
        3 => AccentPreset::Green,
        4 => AccentPreset::Amber,
        _ => AccentPreset::Teal,
    }
}

pub fn set_accent(p: AccentPreset) {
    ACCENT_ID.store(p as u8, Ordering::Relaxed);
}

pub struct Palette {
    pub bg: Color,
    pub chrome: Color,
    pub surface: Color,
    pub surface_hi: Color,
    pub border: Color,
    pub divider: Color,
    pub shadow: Color,
    pub text: Color,
    pub text_dim: Color,
    pub text_faint: Color,
    pub accent: Color,
    pub accent_dark: Color,
}

pub fn current() -> Palette {
    let is_light = mode() == ThemeMode::Light;
    let (accent, accent_dark) = match (accent_preset(), is_light) {
        (AccentPreset::Teal, false) => (rgb(45, 212, 191), rgb(14, 96, 89)),
        (AccentPreset::Teal, true) => (rgb(13, 148, 136), rgb(204, 251, 241)),
        (AccentPreset::Blue, false) => (rgb(96, 165, 250), rgb(23, 62, 118)),
        (AccentPreset::Blue, true) => (rgb(37, 99, 235), rgb(219, 234, 254)),
        (AccentPreset::Violet, false) => (rgb(167, 139, 250), rgb(67, 45, 128)),
        (AccentPreset::Violet, true) => (rgb(124, 58, 237), rgb(237, 233, 254)),
        (AccentPreset::Green, false) => (rgb(52, 211, 153), rgb(16, 88, 62)),
        (AccentPreset::Green, true) => (rgb(5, 150, 105), rgb(209, 250, 229)),
        (AccentPreset::Amber, false) => (rgb(251, 191, 36), rgb(110, 74, 12)),
        (AccentPreset::Amber, true) => (rgb(217, 119, 6), rgb(254, 243, 199)),
    };

    if is_light {
        Palette {
            bg: rgb(241, 245, 249),
            chrome: rgb(255, 255, 255),
            surface: rgb(255, 255, 255),
            surface_hi: rgb(226, 232, 240),
            border: rgb(203, 213, 225),
            divider: rgb(226, 232, 240),
            shadow: rgb(203, 213, 225),
            text: rgb(15, 23, 42),
            text_dim: rgb(71, 85, 105),
            text_faint: rgb(100, 116, 139),
            accent,
            accent_dark,
        }
    } else {
        Palette {
            bg: rgb(8, 12, 18),
            chrome: rgb(12, 18, 26),
            surface: rgb(17, 24, 34),
            surface_hi: rgb(22, 31, 43),
            border: rgb(32, 45, 59),
            divider: rgb(24, 35, 47),
            shadow: rgb(5, 8, 12),
            text: rgb(230, 237, 243),
            text_dim: rgb(148, 162, 180),
            text_faint: rgb(96, 110, 128),
            accent,
            accent_dark,
        }
    }
}

pub fn bg() -> Color { current().bg }
pub fn chrome() -> Color { current().chrome }
pub fn surface() -> Color { current().surface }
pub fn surface_hi() -> Color { current().surface_hi }
pub fn border() -> Color { current().border }
pub fn divider() -> Color { current().divider }
pub fn shadow() -> Color { current().shadow }
pub fn text() -> Color { current().text }
pub fn text_dim() -> Color { current().text_dim }
pub fn text_faint() -> Color { current().text_faint }
pub fn accent() -> Color { current().accent }
pub fn accent_dark() -> Color { current().accent_dark }

// ── Semantic accents ────────────────────────────────────────────────────────

pub const BLUE: Color = rgb(96, 165, 250);
pub const GREEN: Color = rgb(52, 211, 153);
pub const AMBER: Color = rgb(251, 191, 36);
pub const RED: Color = rgb(248, 113, 113);
pub const VIOLET: Color = rgb(167, 139, 250);

/// Colour used for a task state label.
pub fn state_color(state: &str) -> Color {
    match state {
        "running" => GREEN,
        "ready" => accent(),
        "sleeping" => VIOLET,
        "finished" => text_faint(),
        _ => text_dim(),
    }
}

/// Colour used for a fill level: green below 60%, amber below 85%, red above.
pub fn level_color(percent: u32) -> Color {
    if percent < 60 {
        GREEN
    } else if percent < 85 {
        AMBER
    } else {
        RED
    }
}
