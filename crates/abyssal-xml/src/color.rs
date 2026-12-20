// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Colour attribute values (`docs/specs/xml-reading.md` §4.5).
//!
//! Colours are RGBA bytes, straight alpha. Named UI colours (`gui.<Name>`)
//! are resolved by the caller, because the UI style owns them.

use crate::values::{ValueError, parse_f32};

/// XNA/MonoGame named colours, sorted by lower-case name (§5.2).
const XNA_COLORS: [(&str, [u8; 4]); 143] = [
    ("AliceBlue", [240, 248, 255, 255]),
    ("AntiqueWhite", [250, 235, 215, 255]),
    ("Aqua", [0, 255, 255, 255]),
    ("Aquamarine", [127, 255, 212, 255]),
    ("Azure", [240, 255, 255, 255]),
    ("Beige", [245, 245, 220, 255]),
    ("Bisque", [255, 228, 196, 255]),
    ("Black", [0, 0, 0, 255]),
    ("BlanchedAlmond", [255, 235, 205, 255]),
    ("Blue", [0, 0, 255, 255]),
    ("BlueViolet", [138, 43, 226, 255]),
    ("Brown", [165, 42, 42, 255]),
    ("BurlyWood", [222, 184, 135, 255]),
    ("CadetBlue", [95, 158, 160, 255]),
    ("Chartreuse", [127, 255, 0, 255]),
    ("Chocolate", [210, 105, 30, 255]),
    ("Coral", [255, 127, 80, 255]),
    ("CornflowerBlue", [100, 149, 237, 255]),
    ("Cornsilk", [255, 248, 220, 255]),
    ("Crimson", [220, 20, 60, 255]),
    ("Cyan", [0, 255, 255, 255]),
    ("DarkBlue", [0, 0, 139, 255]),
    ("DarkCyan", [0, 139, 139, 255]),
    ("DarkGoldenrod", [184, 134, 11, 255]),
    ("DarkGray", [169, 169, 169, 255]),
    ("DarkGreen", [0, 100, 0, 255]),
    ("DarkKhaki", [189, 183, 107, 255]),
    ("DarkMagenta", [139, 0, 139, 255]),
    ("DarkOliveGreen", [85, 107, 47, 255]),
    ("DarkOrange", [255, 140, 0, 255]),
    ("DarkOrchid", [153, 50, 204, 255]),
    ("DarkRed", [139, 0, 0, 255]),
    ("DarkSalmon", [233, 150, 122, 255]),
    ("DarkSeaGreen", [143, 188, 139, 255]),
    ("DarkSlateBlue", [72, 61, 139, 255]),
    ("DarkSlateGray", [47, 79, 79, 255]),
    ("DarkTurquoise", [0, 206, 209, 255]),
    ("DarkViolet", [148, 0, 211, 255]),
    ("DeepPink", [255, 20, 147, 255]),
    ("DeepSkyBlue", [0, 191, 255, 255]),
    ("DimGray", [105, 105, 105, 255]),
    ("DodgerBlue", [30, 144, 255, 255]),
    ("Firebrick", [178, 34, 34, 255]),
    ("FloralWhite", [255, 250, 240, 255]),
    ("ForestGreen", [34, 139, 34, 255]),
    ("Fuchsia", [255, 0, 255, 255]),
    ("Gainsboro", [220, 220, 220, 255]),
    ("GhostWhite", [248, 248, 255, 255]),
    ("Gold", [255, 215, 0, 255]),
    ("Goldenrod", [218, 165, 32, 255]),
    ("Gray", [128, 128, 128, 255]),
    ("Green", [0, 128, 0, 255]),
    ("GreenYellow", [173, 255, 47, 255]),
    ("Honeydew", [240, 255, 240, 255]),
    ("HotPink", [255, 105, 180, 255]),
    ("IndianRed", [205, 92, 92, 255]),
    ("Indigo", [75, 0, 130, 255]),
    ("Ivory", [255, 255, 240, 255]),
    ("Khaki", [240, 230, 140, 255]),
    ("Lavender", [230, 230, 250, 255]),
    ("LavenderBlush", [255, 240, 245, 255]),
    ("LawnGreen", [124, 252, 0, 255]),
    ("LemonChiffon", [255, 250, 205, 255]),
    ("LightBlue", [173, 216, 230, 255]),
    ("LightCoral", [240, 128, 128, 255]),
    ("LightCyan", [224, 255, 255, 255]),
    ("LightGoldenrodYellow", [250, 250, 210, 255]),
    ("LightGray", [211, 211, 211, 255]),
    ("LightGreen", [144, 238, 144, 255]),
    ("LightPink", [255, 182, 193, 255]),
    ("LightSalmon", [255, 160, 122, 255]),
    ("LightSeaGreen", [32, 178, 170, 255]),
    ("LightSkyBlue", [135, 206, 250, 255]),
    ("LightSlateGray", [119, 136, 153, 255]),
    ("LightSteelBlue", [176, 196, 222, 255]),
    ("LightYellow", [255, 255, 224, 255]),
    ("Lime", [0, 255, 0, 255]),
    ("LimeGreen", [50, 205, 50, 255]),
    ("Linen", [250, 240, 230, 255]),
    ("Magenta", [255, 0, 255, 255]),
    ("Maroon", [128, 0, 0, 255]),
    ("MediumAquamarine", [102, 205, 170, 255]),
    ("MediumBlue", [0, 0, 205, 255]),
    ("MediumOrchid", [186, 85, 211, 255]),
    ("MediumPurple", [147, 112, 219, 255]),
    ("MediumSeaGreen", [60, 179, 113, 255]),
    ("MediumSlateBlue", [123, 104, 238, 255]),
    ("MediumSpringGreen", [0, 250, 154, 255]),
    ("MediumTurquoise", [72, 209, 204, 255]),
    ("MediumVioletRed", [199, 21, 133, 255]),
    ("MidnightBlue", [25, 25, 112, 255]),
    ("MintCream", [245, 255, 250, 255]),
    ("MistyRose", [255, 228, 225, 255]),
    ("Moccasin", [255, 228, 181, 255]),
    ("MonoGameOrange", [231, 60, 0, 255]),
    ("NavajoWhite", [255, 222, 173, 255]),
    ("Navy", [0, 0, 128, 255]),
    ("OldLace", [253, 245, 230, 255]),
    ("Olive", [128, 128, 0, 255]),
    ("OliveDrab", [107, 142, 35, 255]),
    ("Orange", [255, 165, 0, 255]),
    ("OrangeRed", [255, 69, 0, 255]),
    ("Orchid", [218, 112, 214, 255]),
    ("PaleGoldenrod", [238, 232, 170, 255]),
    ("PaleGreen", [152, 251, 152, 255]),
    ("PaleTurquoise", [175, 238, 238, 255]),
    ("PaleVioletRed", [219, 112, 147, 255]),
    ("PapayaWhip", [255, 239, 213, 255]),
    ("PeachPuff", [255, 218, 185, 255]),
    ("Peru", [205, 133, 63, 255]),
    ("Pink", [255, 192, 203, 255]),
    ("Plum", [221, 160, 221, 255]),
    ("PowderBlue", [176, 224, 230, 255]),
    ("Purple", [128, 0, 128, 255]),
    ("Red", [255, 0, 0, 255]),
    ("RosyBrown", [188, 143, 143, 255]),
    ("RoyalBlue", [65, 105, 225, 255]),
    ("SaddleBrown", [139, 69, 19, 255]),
    ("Salmon", [250, 128, 114, 255]),
    ("SandyBrown", [244, 164, 96, 255]),
    ("SeaGreen", [46, 139, 87, 255]),
    ("SeaShell", [255, 245, 238, 255]),
    ("Sienna", [160, 82, 45, 255]),
    ("Silver", [192, 192, 192, 255]),
    ("SkyBlue", [135, 206, 235, 255]),
    ("SlateBlue", [106, 90, 205, 255]),
    ("SlateGray", [112, 128, 144, 255]),
    ("Snow", [255, 250, 250, 255]),
    ("SpringGreen", [0, 255, 127, 255]),
    ("SteelBlue", [70, 130, 180, 255]),
    ("Tan", [210, 180, 140, 255]),
    ("Teal", [0, 128, 128, 255]),
    ("Thistle", [216, 191, 216, 255]),
    ("Tomato", [255, 99, 71, 255]),
    ("Transparent", [0, 0, 0, 0]),
    ("TransparentBlack", [0, 0, 0, 0]),
    ("Turquoise", [64, 224, 208, 255]),
    ("Violet", [238, 130, 238, 255]),
    ("Wheat", [245, 222, 179, 255]),
    ("White", [255, 255, 255, 255]),
    ("WhiteSmoke", [245, 245, 245, 255]),
    ("Yellow", [255, 255, 0, 255]),
    ("YellowGreen", [154, 205, 50, 255]),
];

/// An XNA named colour, matched ignoring case.
pub fn xna_color(name: &str) -> Option<[u8; 4]> {
    let lower = name.to_ascii_lowercase();
    XNA_COLORS
        .binary_search_by(|(n, _)| n.to_ascii_lowercase().cmp(&lower))
        .ok()
        .map(|i| XNA_COLORS[i].1)
}

/// A colour from 0–1 components: each becomes trunc(v × 255) in single
/// precision, clamped (bundled XNA constructors).
pub fn from_unit(parts: [f32; 4]) -> [u8; 4] {
    parts.map(|v| (v * 255.0).trunc().clamp(0.0, 255.0) as u8)
}

/// Parses a colour attribute. `gui` resolves `gui.<Name>` slots (the name is
/// lowercased; return `None` for unknown names, which give white); faction
/// colours are not loaded yet and give white. Malformed values are an error
/// (the original then uses white).
pub fn parse_color(
    value: &str,
    gui: &dyn Fn(&str) -> Option<[u8; 4]>,
) -> Result<[u8; 4], ValueError> {
    const WHITE: [u8; 4] = [255; 4];
    let v = value.trim();
    let lower = v.to_ascii_lowercase();
    if let Some(name) = lower.strip_prefix("gui.") {
        return Ok(gui(name).unwrap_or(WHITE));
    }
    if lower.starts_with("faction.") {
        return Ok(WHITE);
    }
    if let Some(c) = xna_color(v) {
        return Ok(c);
    }
    let invalid = || ValueError::new("colour", value);
    if !v.contains(',') {
        if let Some(hex) = v.strip_prefix('#') {
            return parse_hex(hex).ok_or_else(invalid);
        }
        if v.starts_with('{') {
            return parse_braces(v).ok_or_else(invalid);
        }
        return Err(invalid());
    }
    let mut parts = [1.0_f32; 4];
    let mut count = 0;
    for (i, item) in v.split(',').take(4).enumerate() {
        parts[i] = parse_f32(item.trim()).unwrap_or(0.0);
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
    Ok(from_unit(parts))
}

/// A colour attribute without UI style colours (`gui.<Name>` gives white),
/// white when malformed, as content loaders use it.
pub fn parse_color_or_white(value: &str) -> [u8; 4] {
    parse_color(value, &|_| None).unwrap_or([255; 4])
}

fn parse_hex(hex: &str) -> Option<[u8; 4]> {
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some(match hex.len() {
        6 => [(value >> 16) as u8, (value >> 8) as u8, value as u8, 255],
        // Other lengths are read as RRGGBBAA bits, like the original.
        _ => [
            (value >> 24) as u8,
            (value >> 16) as u8,
            (value >> 8) as u8,
            value as u8,
        ],
    })
}

fn parse_braces(v: &str) -> Option<[u8; 4]> {
    let inner = v.strip_prefix('{')?.strip_suffix('}')?;
    let mut c = [0, 0, 0, 255];
    for part in inner.split_whitespace() {
        let (key, value) = part.split_once(':')?;
        let value: u8 = value.trim().parse().ok()?;
        match key.to_ascii_lowercase().as_str() {
            "r" => c[0] = value,
            "g" => c[1] = value,
            "b" => c[2] = value,
            "a" => c[3] = value,
            _ => return None,
        }
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_without_gui_slots() {
        assert_eq!(parse_color_or_white("255,0,0"), [255, 0, 0, 255]);
        assert_eq!(parse_color_or_white("1,0,0,128"), [1, 0, 0, 128]);
        assert_eq!(parse_color_or_white("gui.Orange"), [255; 4]);
        assert_eq!(parse_color_or_white("#FF000080"), [255, 0, 0, 128]);
        assert_eq!(parse_color_or_white("{R:1 G:2 B:3 A:4}"), [1, 2, 3, 4]);
        assert_eq!(parse_color_or_white("nonsense"), [255; 4]);
        assert_eq!(xna_color("cornflowerblue"), Some([100, 149, 237, 255]));
        assert_eq!(XNA_COLORS.len(), 143);
        assert!(
            XNA_COLORS
                .windows(2)
                .all(|w| w[0].0.to_ascii_lowercase() < w[1].0.to_ascii_lowercase())
        );
    }
}
