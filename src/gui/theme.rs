//! Colour palette and small colour helpers for the GUI.
//!
//! Everything is RGB565 because that is what the panel's frame buffer (and the
//! DSI link in this configuration) uses: one `u16` per pixel.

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

// ── Base surfaces ───────────────────────────────────────────────────────────

/// Desktop background.
pub const BG: Color = rgb(8, 12, 18);
/// Top bar / footer background.
pub const CHROME: Color = rgb(12, 18, 26);
/// Card background.
pub const SURFACE: Color = rgb(17, 24, 34);
/// Slightly lighter surface for nested areas.
pub const SURFACE_HI: Color = rgb(22, 31, 43);
/// Card border.
pub const BORDER: Color = rgb(32, 45, 59);
/// Faint divider line.
pub const DIVIDER: Color = rgb(24, 35, 47);
/// Drop shadow under cards.
pub const SHADOW: Color = rgb(5, 8, 12);

// ── Text ────────────────────────────────────────────────────────────────────

/// Primary text.
pub const TEXT: Color = rgb(230, 237, 243);
/// Secondary text.
pub const TEXT_DIM: Color = rgb(148, 162, 180);
/// Labels and hints.
pub const TEXT_FAINT: Color = rgb(96, 110, 128);

// ── Accents ─────────────────────────────────────────────────────────────────

/// Brand accent (teal).
pub const ACCENT: Color = rgb(45, 212, 191);
/// Darker accent used for tracks / halos.
pub const ACCENT_DARK: Color = rgb(14, 96, 89);
/// Blue accent.
pub const BLUE: Color = rgb(96, 165, 250);
/// Green (healthy state).
pub const GREEN: Color = rgb(52, 211, 153);
/// Amber (warning state).
pub const AMBER: Color = rgb(251, 191, 36);
/// Red (error state).
pub const RED: Color = rgb(248, 113, 113);
/// Violet used for "sleeping" tasks.
pub const VIOLET: Color = rgb(167, 139, 250);

/// Colour used for a task state label.
pub fn state_color(state: &str) -> Color {
    match state {
        "running" => GREEN,
        "ready" => ACCENT,
        "sleeping" => VIOLET,
        "finished" => TEXT_FAINT,
        _ => TEXT_DIM,
    }
}

/// Colour used for a fill level: green below 60%, amber below 85%, red above.
pub fn level_color(percent: u32) -> Color {
    if percent >= 85 {
        RED
    } else if percent >= 60 {
        AMBER
    } else {
        GREEN
    }
}
