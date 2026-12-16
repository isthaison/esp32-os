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

impl ThemeMode {
    pub const fn from_id(id: u8) -> Self {
        if id != 0 { Self::Light } else { Self::Dark }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AccentPreset {
    Blue = 0,
    Teal = 1,
    Violet = 2,
    Green = 3,
    Amber = 4,
}

impl AccentPreset {
    /// Decode a persisted NVS preset ID (`0` = Blue, `1` = Teal, `2` = Violet, `3` = Green, `4` = Amber).
    pub const fn from_id(id: u8) -> Self {
        match id {
            1 => Self::Teal,
            2 => Self::Violet,
            3 => Self::Green,
            4 => Self::Amber,
            _ => Self::Blue,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let s = name.trim();
        if s.eq_ignore_ascii_case("blue") {
            Some(Self::Blue)
        } else if s.eq_ignore_ascii_case("teal") {
            Some(Self::Teal)
        } else if s.eq_ignore_ascii_case("violet") {
            Some(Self::Violet)
        } else if s.eq_ignore_ascii_case("green") {
            Some(Self::Green)
        } else if s.eq_ignore_ascii_case("amber") {
            Some(Self::Amber)
        } else {
            None
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Blue => "Blue",
            Self::Teal => "Teal",
            Self::Violet => "Violet",
            Self::Green => "Green",
            Self::Amber => "Amber",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Teal => Self::Blue,
            Self::Blue => Self::Violet,
            Self::Violet => Self::Green,
            Self::Green => Self::Amber,
            Self::Amber => Self::Teal,
        }
    }
}

static MODE: AtomicU8 = AtomicU8::new(ThemeMode::Dark as u8);
static ACCENT_ID: AtomicU8 = AtomicU8::new(AccentPreset::Blue as u8);

pub fn mode() -> ThemeMode {
    ThemeMode::from_id(MODE.load(Ordering::Relaxed))
}

pub fn set_mode(m: ThemeMode) {
    MODE.store(m as u8, Ordering::Relaxed);
}

pub fn accent_preset() -> AccentPreset {
    AccentPreset::from_id(ACCENT_ID.load(Ordering::Relaxed))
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
    pub text: Color,
    pub text_dim: Color,
    pub text_faint: Color,
    pub accent: Color,
    pub accent_dark: Color,
}

pub fn current() -> Palette {
    let is_light = mode() == ThemeMode::Light;
    let (accent, accent_dark) = match (accent_preset(), is_light) {
        (AccentPreset::Teal, false) => (rgb(48, 209, 184), rgb(14, 96, 89)),
        (AccentPreset::Teal, true) => (rgb(13, 148, 136), rgb(204, 251, 241)),
        (AccentPreset::Blue, false) => (rgb(10, 132, 255), rgb(20, 56, 112)),
        (AccentPreset::Blue, true) => (rgb(0, 122, 255), rgb(219, 234, 254)),
        (AccentPreset::Violet, false) => (rgb(191, 90, 242), rgb(67, 38, 118)),
        (AccentPreset::Violet, true) => (rgb(147, 51, 234), rgb(237, 233, 254)),
        (AccentPreset::Green, false) => (rgb(48, 209, 88), rgb(16, 88, 52)),
        (AccentPreset::Green, true) => (rgb(22, 163, 74), rgb(209, 250, 229)),
        (AccentPreset::Amber, false) => (rgb(255, 159, 10), rgb(110, 68, 12)),
        (AccentPreset::Amber, true) => (rgb(217, 119, 6), rgb(254, 243, 199)),
    };

    if is_light {
        // ESP32-OS Paper Slate (Light Mode, MCU-First opaque high-contrast)
        Palette {
            bg: rgb(241, 244, 248),
            chrome: rgb(255, 255, 255),
            surface: rgb(255, 255, 255),
            surface_hi: rgb(226, 232, 240),
            border: rgb(206, 214, 226),
            divider: rgb(222, 228, 238),
            text: rgb(15, 23, 42),
            text_dim: rgb(71, 85, 105),
            text_faint: rgb(120, 134, 154),
            accent,
            accent_dark,
        }
    } else {
        // ESP32-OS Obsidian Slate (Dark Mode, MCU-First opaque high-contrast)
        Palette {
            bg: rgb(14, 17, 23),
            chrome: rgb(19, 23, 31),
            surface: rgb(24, 30, 40),
            surface_hi: rgb(36, 44, 58),
            border: rgb(44, 54, 70),
            divider: rgb(34, 42, 56),
            text: rgb(242, 245, 250),
            text_dim: rgb(156, 168, 186),
            text_faint: rgb(108, 120, 138),
            accent,
            accent_dark,
        }
    }
}

pub fn bg() -> Color { current().bg }
pub fn chrome() -> Color { current().chrome }
#[allow(dead_code)]
pub fn surface() -> Color { current().surface }
pub fn surface_hi() -> Color { current().surface_hi }
pub fn border() -> Color { current().border }
pub fn divider() -> Color { current().divider }
pub fn text() -> Color { current().text }
pub fn text_dim() -> Color { current().text_dim }
pub fn text_faint() -> Color { current().text_faint }
pub fn accent() -> Color { current().accent }
pub fn accent_dark() -> Color { current().accent_dark }

// ── Semantic accents (iOS / HyperOS / One UI) ───────────────────────────────

pub const BLUE: Color = rgb(10, 132, 255);
pub const GREEN: Color = rgb(48, 209, 88);
pub const AMBER: Color = rgb(255, 159, 10);
pub const RED: Color = rgb(255, 69, 58);
pub const PURPLE: Color = rgb(175, 82, 222);
pub const TEAL: Color = rgb(48, 176, 199);
