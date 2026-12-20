// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Colours as the original stores and combines them.
//! Rules: `docs/specs/xml-reading.md` §4.5, `docs/specs/gui-layout.md` §1,
//! `docs/specs/ui-style.md` §5.

use crate::color_names::{GUI_COLORS, XNA_COLORS};

/// An 8-bit RGBA colour, straight alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Color {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha.
    pub a: u8,
}

impl Color {
    /// Fully transparent black.
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    /// Opaque white.
    pub const WHITE: Self = Self::rgba(255, 255, 255, 255);
    /// Opaque black.
    pub const BLACK: Self = Self::rgba(0, 0, 0, 255);
    /// Opaque magenta (missing textures).
    pub const MAGENTA: Self = Self::rgba(255, 0, 255, 255);

    /// A colour from bytes.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// A colour from 0–1 components: each becomes trunc(v × 255) in single
    /// precision, clamped (bundled XNA constructors).
    pub fn from_unit(r: f32, g: f32, b: f32, a: f32) -> Self {
        let byte = |v: f32| (v * 255.0).trunc().clamp(0.0, 255.0) as u8;
        Self::rgba(byte(r), byte(g), byte(b), byte(a))
    }

    /// Colour × factor: in the original's colour type this scales **only the
    /// alpha** (truncated); RGB stay.
    pub fn mul_alpha(self, factor: f32) -> Self {
        let a = (f32::from(self.a) * factor).trunc().clamp(0.0, 255.0) as u8;
        Self { a, ..self }
    }

    /// Every channel, alpha included, × factor (truncated); used where the
    /// specs say so (`campaign-setup.md` §4.4, `save-list.md` §3.3).
    pub fn scale(self, factor: f32) -> Self {
        let f = |c: u8| (f32::from(c) * factor).trunc().clamp(0.0, 255.0) as u8;
        Self {
            r: f(self.r),
            g: f(self.g),
            b: f(self.b),
            a: f(self.a),
        }
    }

    /// Colour × (A / 255), the factor most GUI draw calls apply: alpha becomes
    /// trunc(A × A / 255).
    pub fn with_own_alpha(self) -> Self {
        self.mul_alpha(f32::from(self.a) / 255.0)
    }

    /// Per-channel linear interpolation on 0–255 values, truncated.
    pub fn lerp(self, to: Self, t: f32) -> Self {
        let mix = |a: u8, b: u8| {
            let (a, b) = (f32::from(a), f32::from(b));
            (a + (b - a) * t).trunc().clamp(0.0, 255.0) as u8
        };
        Self::rgba(
            mix(self.r, to.r),
            mix(self.g, to.g),
            mix(self.b, to.b),
            mix(self.a, to.a),
        )
    }

    /// Components as 0–1 floats for the GPU.
    pub fn to_f32(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a].map(|v| f32::from(v) / 255.0)
    }
}

/// An XNA named colour, matched ignoring case.
pub fn xna_color(name: &str) -> Option<Color> {
    let lower = name.to_ascii_lowercase();
    XNA_COLORS
        .binary_search_by(|(n, _)| n.to_ascii_lowercase().cmp(&lower))
        .ok()
        .map(|i| {
            let [r, g, b, a] = XNA_COLORS[i].1;
            Color::rgba(r, g, b, a)
        })
}

/// The names of the built-in UI colour slots and their fallback values.
pub fn gui_color_slots() -> impl Iterator<Item = (&'static str, Color)> {
    GUI_COLORS
        .iter()
        .map(|(n, [r, g, b, a])| (*n, Color::rgba(*r, *g, *b, *a)))
}

/// Parses a colour attribute. `gui` resolves `gui.<Name>` slots (return
/// `None` for unknown names); faction colours are not loaded yet and give
/// white. Malformed values give white and an error message.
pub fn parse_color(value: &str, gui: &dyn Fn(&str) -> Option<Color>) -> Result<Color, String> {
    let v = value.trim();
    let lower = v.to_ascii_lowercase();
    if let Some(name) = lower.strip_prefix("gui.") {
        return Ok(gui(name).unwrap_or(Color::WHITE));
    }
    if lower.starts_with("faction.") {
        return Ok(Color::WHITE);
    }
    if let Some(c) = xna_color(v) {
        return Ok(c);
    }
    if !v.contains(',') {
        if let Some(hex) = v.strip_prefix('#') {
            return parse_hex(hex).ok_or_else(|| format!("invalid colour {value:?}"));
        }
        if v.starts_with('{') {
            return parse_braces(v).ok_or_else(|| format!("invalid colour {value:?}"));
        }
        return Err(format!("invalid colour {value:?}"));
    }
    let mut parts = [1.0_f32; 4];
    let mut count = 0;
    for (i, item) in v.split(',').take(4).enumerate() {
        parts[i] = abyssal_xml::values::parse_f32(item.trim()).unwrap_or(0.0);
        count = i + 1;
    }
    if parts[..count].iter().any(|p| *p > 1.0) {
        for p in &mut parts[..count] {
            *p /= 255.0;
        }
        if count < 4 {
            parts[3] = 1.0;
        }
    }
    Ok(Color::from_unit(parts[0], parts[1], parts[2], parts[3]))
}

fn parse_hex(hex: &str) -> Option<Color> {
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some(match hex.len() {
        6 => Color::rgba((value >> 16) as u8, (value >> 8) as u8, value as u8, 255),
        // Other lengths are read as RRGGBBAA bits, like the original.
        _ => Color::rgba(
            (value >> 24) as u8,
            (value >> 16) as u8,
            (value >> 8) as u8,
            value as u8,
        ),
    })
}

fn parse_braces(v: &str) -> Option<Color> {
    let inner = v.strip_prefix('{')?.strip_suffix('}')?;
    let mut c = Color::BLACK;
    for part in inner.split_whitespace() {
        let (key, value) = part.split_once(':')?;
        let value: u8 = value.trim().parse().ok()?;
        match key.to_ascii_lowercase().as_str() {
            "r" => c.r = value,
            "g" => c.g = value,
            "b" => c.b = value,
            "a" => c.a = value,
            _ => return None,
        }
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(v: &str) -> Color {
        parse_color(v, &|n| {
            (n == "orange").then_some(Color::rgba(243, 162, 50, 255))
        })
        .unwrap_or(Color::WHITE)
    }

    #[test]
    fn parses_every_form() {
        assert_eq!(parse("255,0,0"), Color::rgba(255, 0, 0, 255));
        assert_eq!(parse("1,0,0"), Color::rgba(255, 0, 0, 255));
        assert_eq!(parse("0.5,0.5,0.5"), Color::rgba(127, 127, 127, 255));
        assert_eq!(parse("1,0,0,128"), Color::rgba(1, 0, 0, 128));
        assert_eq!(parse("GUI.Orange"), Color::rgba(243, 162, 50, 255));
        assert_eq!(parse("gui.unknown"), Color::WHITE);
        assert_eq!(parse("mediumpurple"), Color::rgba(147, 112, 219, 255));
        assert_eq!(parse("Transparent"), Color::TRANSPARENT);
        assert_eq!(parse("#FF8000"), Color::rgba(255, 128, 0, 255));
        assert_eq!(parse("#FF800080"), Color::rgba(255, 128, 0, 128));
        assert_eq!(parse("{R:1 G:2 B:3 A:4}"), Color::rgba(1, 2, 3, 4));
        assert!(parse_color("nonsense", &|_| None).is_err());
    }

    #[test]
    fn multiply_scales_alpha_only() {
        for (a, expected) in [(0, 0), (128, 64), (204, 163), (242, 229), (255, 255)] {
            let c = Color::rgba(10, 20, 30, a).with_own_alpha();
            assert_eq!((c.r, c.g, c.b, c.a), (10, 20, 30, expected), "alpha {a}");
        }
        assert_eq!(Color::WHITE.mul_alpha(0.7).a, 178);
        assert_eq!(Color::BLACK.mul_alpha(0.5).a, 127);
    }

    #[test]
    fn name_table_is_complete_and_sorted() {
        assert_eq!(XNA_COLORS.len(), 143);
        assert!(xna_color("MonoGameOrange").is_some());
        assert_eq!(gui_color_slots().count(), 39);
    }
}
