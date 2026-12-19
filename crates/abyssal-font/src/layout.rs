// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Line wrapping, measuring and glyph placement.
//! Rules: `docs/specs/ui-style.md` §2.5, §4.1.

use crate::select::is_cjk;

/// What layout needs from a font.
pub trait GlyphSource {
    /// Horizontal advance of `c` in pixels (0 for missing glyphs).
    fn advance(&mut self, c: char) -> f32;
    /// Line height in pixels.
    fn line_height(&self) -> f32;
}

/// A character placed by [`layout`]: pen position on the line and line top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PositionedGlyph {
    /// The character.
    pub c: char,
    /// Pen x relative to the text origin.
    pub x: f32,
    /// Top of its line relative to the text origin.
    pub line_top: f32,
    /// Index of its line.
    pub line: u32,
}

fn is_break_opportunity(c: char) -> bool {
    c.is_whitespace() || is_cjk(c)
}

/// Inserts line breaks so no line reaches `width` pixels, following the
/// original: break after the last whitespace or CJK character, squeeze one
/// whitespace after a word onto the line, split long words anywhere; breaking
/// whitespace stays at the end of the line.
pub fn wrap(text: &str, width: f32, font: &mut dyn GlyphSource) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut line: Vec<(char, f32)> = Vec::new();
    let flush = |out: &mut String, line: &mut Vec<(char, f32)>| {
        out.extend(line.iter().map(|(c, _)| *c));
        line.clear();
    };
    let mut pending: std::collections::VecDeque<char> = text.chars().collect();
    while let Some(c) = pending.pop_front() {
        if c == '\n' {
            flush(&mut out, &mut line);
            out.push('\n');
            continue;
        }
        let advance = font.advance(c);
        let line_width: f32 = line.iter().map(|(_, w)| w).sum();
        if line.is_empty() || line_width + advance < width {
            line.push((c, advance));
            continue;
        }
        let after_word = line.last().is_some_and(|(p, _)| !p.is_whitespace());
        if c.is_whitespace() && after_word {
            line.push((c, advance));
            flush(&mut out, &mut line);
            out.push('\n');
        } else if let Some(cut) = line.iter().rposition(|(p, _)| is_break_opportunity(*p)) {
            // Keep the opportunity on this line; the rest restarts on the next.
            let tail: Vec<char> = line.drain(cut + 1..).map(|(p, _)| p).collect();
            flush(&mut out, &mut line);
            out.push('\n');
            pending.push_front(c);
            for p in tail.into_iter().rev() {
                pending.push_front(p);
            }
        } else {
            flush(&mut out, &mut line);
            out.push('\n');
            pending.push_front(c);
        }
    }
    flush(&mut out, &mut line);
    out
}

/// Places every character: pens advance by the glyph advance, `\n` returns
/// to x = 0 and line n starts at ceil(n × line height).
pub fn layout(text: &str, font: &mut dyn GlyphSource) -> Vec<PositionedGlyph> {
    let line_height = font.line_height();
    let mut out = Vec::with_capacity(text.len());
    let (mut x, mut line) = (0.0_f32, 0_u32);
    for c in text.chars() {
        if c == '\n' {
            x = 0.0;
            line += 1;
            continue;
        }
        out.push(PositionedGlyph {
            c,
            x,
            line_top: (line as f32 * line_height).ceil(),
            line,
        });
        x += font.advance(c);
    }
    out
}

/// Horizontal alignment of each line inside a multi-line string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineAlign {
    /// Lines start at the origin.
    #[default]
    Left,
    /// Each line is shifted left by half its advance sum, rounded.
    Center,
    /// Each line is shifted left by its advance sum.
    Right,
}

/// Like [`layout`], with every line shifted for `align` (the shift is the
/// line's advance sum including trailing spaces, halved for centring and
/// rounded to whole pixels; `docs/specs/ui-style.md` §2.5).
pub fn layout_aligned(
    text: &str,
    font: &mut dyn GlyphSource,
    align: LineAlign,
) -> Vec<PositionedGlyph> {
    let mut glyphs = layout(text, font);
    if align == LineAlign::Left {
        return glyphs;
    }
    let mut start = 0;
    for line in text.split('\n') {
        let count = line.chars().count();
        let width: f32 = line.chars().map(|c| font.advance(c)).sum();
        let shift = match align {
            LineAlign::Left => 0.0,
            LineAlign::Center => (width / 2.0).round_ties_even(),
            LineAlign::Right => width.round_ties_even(),
        };
        for glyph in glyphs.iter_mut().skip(start).take(count) {
            glyph.x -= shift;
        }
        start += count;
    }
    glyphs
}

/// Size of `text`: the widest line's advance sum, and line height × lines.
pub fn measure(text: &str, font: &mut dyn GlyphSource) -> (f32, f32) {
    let mut widest = 0.0_f32;
    let mut lines = 0;
    for line in text.split('\n') {
        lines += 1;
        let width: f32 = line.chars().map(|c| font.advance(c)).sum();
        widest = widest.max(width);
    }
    (widest, font.line_height() * lines as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character is 10 px wide; lines are 18 px.
    struct Mono;
    impl GlyphSource for Mono {
        fn advance(&mut self, _c: char) -> f32 {
            10.0
        }
        fn line_height(&self) -> f32 {
            18.0
        }
    }

    #[test]
    fn wraps_at_whitespace_and_keeps_it() {
        // Width 60 fits 5 characters (6 × 10 reaches 60).
        assert_eq!(wrap("aaa bbb ccc", 60.0, &mut Mono), "aaa \nbbb \nccc");
        assert_eq!(wrap("aaaa bb", 60.0, &mut Mono), "aaaa \nbb");
    }

    #[test]
    fn squeezes_whitespace_after_a_word() {
        assert_eq!(wrap("aaaaa b", 60.0, &mut Mono), "aaaaa \nb");
    }

    #[test]
    fn splits_long_words_and_breaks_after_cjk() {
        assert_eq!(wrap("abcdefghij", 60.0, &mut Mono), "abcde\nfghij");
        assert_eq!(
            wrap("漢字漢字漢字漢字", 60.0, &mut Mono),
            "漢字漢字漢\n字漢字"
        );
        assert_eq!(
            wrap("かなかなかなか", 60.0, &mut Mono),
            "かなかなか\nなか",
            "kana are not break points"
        );
        assert_eq!(wrap("a\nb", 60.0, &mut Mono), "a\nb");
    }

    #[test]
    fn places_and_measures() {
        let glyphs = layout("ab\nc", &mut Mono);
        assert_eq!(glyphs[1].x, 10.0);
        assert_eq!((glyphs[2].x, glyphs[2].line_top), (0.0, 18.0));
        assert_eq!(measure("ab\nc", &mut Mono), (20.0, 36.0));
    }

    #[test]
    fn aligns_each_line() {
        let glyphs = layout_aligned("abc\nd", &mut Mono, LineAlign::Center);
        assert_eq!(glyphs[0].x, -15.0);
        assert_eq!(glyphs[3].x, -5.0);
        let glyphs = layout_aligned("ab\nd", &mut Mono, LineAlign::Right);
        assert_eq!((glyphs[0].x, glyphs[2].x), (-20.0, -10.0));
    }
}
