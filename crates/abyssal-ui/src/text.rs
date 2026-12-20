// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Text block layout: wrapping, auto-scaling, alignment and position.
//! Rules: `docs/specs/gui-layout.md` §10.3, `docs/specs/ui-style.md` §4.

use abyssal_font::{FontError, LineAlign, ResolvedFont, TextRenderer};

/// Text alignment flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Alignment(pub u8);

impl Alignment {
    /// No flags (a failed parse).
    pub const NONE: Self = Self(0);
    /// Left.
    pub const LEFT: Self = Self(1);
    /// Horizontal centre.
    pub const CENTER_X: Self = Self(2);
    /// Right.
    pub const RIGHT: Self = Self(4);
    /// Top.
    pub const TOP: Self = Self(8);
    /// Vertical centre.
    pub const CENTER_Y: Self = Self(16);
    /// Bottom.
    pub const BOTTOM: Self = Self(32);
    /// Top left.
    pub const TOP_LEFT: Self = Self(1 | 8);
    /// Top centre.
    pub const TOP_CENTER: Self = Self(2 | 8);
    /// Top right.
    pub const TOP_RIGHT: Self = Self(4 | 8);
    /// Centre left.
    pub const CENTER_LEFT: Self = Self(1 | 16);
    /// Centre.
    pub const CENTER: Self = Self(2 | 16);
    /// Centre right.
    pub const CENTER_RIGHT: Self = Self(4 | 16);
    /// Bottom left.
    pub const BOTTOM_LEFT: Self = Self(1 | 32);
    /// Bottom centre.
    pub const BOTTOM_CENTER: Self = Self(2 | 32);
    /// Bottom right.
    pub const BOTTOM_RIGHT: Self = Self(4 | 32);

    const NAMES: [(&'static str, Self); 16] = [
        ("Left", Self::LEFT),
        ("CenterX", Self::CENTER_X),
        ("Right", Self::RIGHT),
        ("Top", Self::TOP),
        ("CenterY", Self::CENTER_Y),
        ("Bottom", Self::BOTTOM),
        ("TopLeft", Self::TOP_LEFT),
        ("TopCenter", Self::TOP_CENTER),
        ("TopRight", Self::TOP_RIGHT),
        ("CenterLeft", Self::CENTER_LEFT),
        ("Center", Self::CENTER),
        ("CenterRight", Self::CENTER_RIGHT),
        ("BottomLeft", Self::BOTTOM_LEFT),
        ("BottomCenter", Self::BOTTOM_CENTER),
        ("BottomRight", Self::BOTTOM_RIGHT),
        ("Any", Self(63)),
    ];

    /// Has all flags of `other`.
    pub fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Parses names (comma-joined flags allowed); `exact` = case-sensitive.
    pub fn parse(value: &str, exact: bool) -> Option<Self> {
        let mut out = 0;
        for part in value.split(',') {
            let part = part.trim();
            let found = Self::NAMES.iter().find(|(n, _)| {
                if exact {
                    *n == part
                } else {
                    n.eq_ignore_ascii_case(part)
                }
            });
            out |= found.map(|(_, a)| a.0).or_else(|| part.parse().ok())?;
        }
        Some(Self(out))
    }

    fn line_align(self) -> LineAlign {
        if self.has(Self::CENTER_X) {
            LineAlign::Center
        } else if self.has(Self::RIGHT) {
            LineAlign::Right
        } else {
            LineAlign::Left
        }
    }
}

/// Inputs of a text block layout.
#[derive(Debug, Clone, PartialEq)]
pub struct TextParams {
    /// The text after upper-casing.
    pub text: String,
    /// Alignment.
    pub align: Alignment,
    /// Wrap to the inner width.
    pub wrap: bool,
    /// Padding: left, top, right, bottom.
    pub padding: [f32; 4],
    /// Shrink to fit horizontally.
    pub auto_scale_horizontal: bool,
    /// Shrink to fit vertically.
    pub auto_scale_vertical: bool,
}

/// A laid-out text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextLayout {
    /// The text with inserted line breaks.
    pub wrapped: String,
    /// Measured size of `wrapped` (unscaled).
    pub size: [f32; 2],
    /// Text scale after auto-scaling.
    pub scale: f32,
    /// Draw origin relative to the block's top-left corner (pen start of the
    /// first line, already aligned).
    pub offset: [f32; 2],
    /// The text is wider than the inner area (clip when drawing).
    pub overflow: bool,
    /// Per-line alignment.
    pub line_align: LineAlign,
}

fn measure(text: &mut TextRenderer, font: &ResolvedFont, s: &str) -> Result<[f32; 2], FontError> {
    let s = if s.is_empty() { " " } else { s };
    text.measure(font, s).map(|(w, h)| [w, h])
}

/// Lays out a text block of size `size` (`gui-layout.md` §10.3).
pub fn layout(
    text: &mut TextRenderer,
    font: &ResolvedFont,
    params: &TextParams,
    size: [f32; 2],
    start_scale: f32,
) -> Result<TextLayout, FontError> {
    let [pl, pt, pr, pb] = params.padding;
    let inner_w = size[0] - pl - pr;
    let inner_h = size[1] - pt - pb;
    let mut scale = start_scale;
    loop {
        let wrapped = if params.wrap && size[0] > 0.0 {
            text.wrap(font, &params.text, inner_w / scale)?
        } else {
            params.text.clone()
        };
        let measured = measure(text, font, &wrapped)?;
        let limit_w = inner_w.max(5.0);
        let limit_h = inner_h.max(5.0);
        let mut ratio = f32::INFINITY;
        if params.auto_scale_horizontal && measured[0] * scale > limit_w {
            ratio = ratio.min(limit_w / measured[0]);
        }
        if (params.wrap || params.auto_scale_vertical) && measured[1] * scale > limit_h {
            ratio = ratio.min(limit_h / measured[1]);
        }
        let auto = params.auto_scale_horizontal || params.auto_scale_vertical;
        if auto && ratio.is_finite() && scale > 0.1 {
            scale = ratio.max(0.1) - 0.01;
            continue;
        }
        let a = params.align;
        let x = if a.has(Alignment::LEFT) {
            pl
        } else if a.has(Alignment::RIGHT) {
            size[0] - pr
        } else {
            pl + inner_w / 2.0
        };
        let (y, origin_y) = if a.has(Alignment::TOP) {
            (pt, 0.0)
        } else if a.has(Alignment::BOTTOM) {
            (size[1] - pb, measured[1])
        } else {
            (pt + inner_h / 2.0, measured[1] / 2.0)
        };
        return Ok(TextLayout {
            overflow: !params.wrap && measured[0] * scale > inner_w,
            wrapped,
            size: measured,
            scale,
            offset: [x.trunc(), (y - origin_y * scale).trunc()],
            line_align: a.line_align(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alignment_parsing() {
        assert_eq!(
            Alignment::parse("centerleft", false),
            Some(Alignment::CENTER_LEFT)
        );
        assert_eq!(Alignment::parse("centerleft", true), None);
        assert_eq!(
            Alignment::parse("Left, Top", true),
            Some(Alignment::TOP_LEFT)
        );
        assert!(Alignment::CENTER.has(Alignment::CENTER_X));
        assert_eq!(Alignment::NONE.line_align(), LineAlign::Left);
    }
}

/// A coloured range of a rich text, in characters of the plain text.
#[derive(Debug, Clone, PartialEq)]
pub struct RichRange {
    /// First character.
    pub start: usize,
    /// One past the last character.
    pub end: usize,
    /// The colour value as written (`None` or `null` = the block's colour).
    pub color: Option<String>,
    /// A `metadata` range (drawn halfway to white).
    pub metadata: bool,
}

/// Splits rich text into plain text and its ranges (`docs/specs/texts.md`
/// §4): `‖color:X‖…‖end‖`, `‖metadata:X‖`, `‖icon:X‖` (drawn as `?`
/// until the icon font exists). `\r` is dropped.
pub fn parse_rich(text: &str) -> (String, Vec<RichRange>) {
    const DELIM: char = '\u{2016}';
    if !text.contains(DELIM) {
        return (text.replace('\r', ""), Vec::new());
    }
    let mut plain = String::with_capacity(text.len());
    let mut count = 0_usize;
    let mut ranges = Vec::new();
    let mut open: Option<RichRange> = None;
    let mut parts = text.split(DELIM);
    if let Some(first) = parts.next() {
        for c in first.chars().filter(|c| *c != '\r') {
            plain.push(c);
            count += 1;
        }
    }
    // Odd parts are tags, even parts are text.
    for (i, part) in parts.enumerate() {
        if i % 2 == 0 {
            let mut color = None;
            let mut metadata = false;
            let mut end = false;
            for setting in part.split(';') {
                let (key, value) = setting.split_once(':').unwrap_or((setting, ""));
                match key.trim().to_ascii_lowercase().as_str() {
                    "end" => end = true,
                    "color" if value.trim().eq_ignore_ascii_case("end") => end = true,
                    "color" => color = Some(value.trim().to_owned()),
                    "metadata" => metadata = true,
                    "icon" => {
                        plain.push('?');
                        count += 1;
                    }
                    _ => {}
                }
            }
            if let Some(mut r) = open.take() {
                r.end = count;
                ranges.push(r);
            }
            if !end && (color.is_some() || metadata) {
                open = Some(RichRange {
                    start: count,
                    end: count,
                    color,
                    metadata,
                });
            }
        } else {
            for c in part.chars().filter(|c| *c != '\r') {
                plain.push(c);
                count += 1;
            }
        }
    }
    if let Some(mut r) = open {
        r.end = count;
        ranges.push(r);
    }
    (plain, ranges)
}

#[cfg(test)]
mod rich_tests {
    use super::*;

    #[test]
    fn parses_colour_ranges() {
        let (plain, ranges) = parse_rich("‖color:gui.white‖Lead:‖end‖ Name");
        assert_eq!(plain, "Lead: Name");
        assert_eq!(ranges.len(), 1);
        assert_eq!((ranges[0].start, ranges[0].end), (0, 5));
        assert_eq!(ranges[0].color.as_deref(), Some("gui.white"));
        let (plain, ranges) = parse_rich("a‖icon:x‖b‖metadata:1‖c");
        assert_eq!(plain, "a?bc");
        assert!(ranges[0].metadata && ranges[0].start == 3 && ranges[0].end == 4);
        assert_eq!(parse_rich("plain\r\n").0, "plain\n");
    }
}
