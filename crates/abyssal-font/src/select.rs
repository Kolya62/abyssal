// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Choosing the font file and pixel size for a language, a screen size and a
//! string. Rules: `docs/specs/ui-style.md` §2.2–2.4.

use std::path::{Path, PathBuf};

use crate::style::{FontDef, FontVariant, pick_size};

/// Character categories a font may claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Categories {
    /// CJK ideographs, Hangul, CJK punctuation and full-width forms.
    pub cjk: bool,
    /// Hiragana and katakana.
    pub japanese: bool,
    /// Cyrillic.
    pub cyrillic: bool,
}

impl Categories {
    fn is_empty(self) -> bool {
        !(self.cjk || self.japanese || self.cyrillic)
    }

    /// True if every category of `other` is also in `self`.
    fn covers(self, other: Self) -> bool {
        (!other.cjk || self.cjk)
            && (!other.japanese || self.japanese)
            && (!other.cyrillic || self.cyrillic)
    }

    fn count(self) -> usize {
        usize::from(self.cjk) + usize::from(self.japanese) + usize::from(self.cyrillic)
    }

    fn of(variant: &FontVariant) -> Self {
        Self {
            cjk: variant.is_cjk,
            japanese: variant.is_japanese,
            cyrillic: variant.is_cyrillic,
        }
    }
}

const CJK_RANGES: &[(u32, u32)] = &[
    (0x1100, 0x11FF),
    (0x2580, 0x259F),
    (0x2E80, 0x2EFF),
    (0x3000, 0x303F),
    (0x3130, 0x318F),
    (0x3200, 0x32FF),
    (0x3300, 0x33FF),
    (0x3400, 0x4DBF),
    (0x4E00, 0x9FFF),
    (0xAC00, 0xD7AF),
    (0xFE30, 0xFE4F),
    (0xFF00, 0xFFEF),
];
const JAPANESE_RANGES: &[(u32, u32)] = &[(0x3040, 0x309F), (0x30A0, 0x30FF)];
const CYRILLIC_RANGES: &[(u32, u32)] = &[
    (0x0400, 0x04FF),
    (0x0500, 0x052F),
    (0x1C80, 0x1C8F),
    (0x2DE0, 0x2DFF),
    (0xA640, 0xA69F),
];

fn in_ranges(c: char, ranges: &[(u32, u32)]) -> bool {
    let c = u32::from(c);
    ranges.iter().any(|(a, b)| (*a..=*b).contains(&c))
}

/// True if `c` is in the CJK category (a line break is allowed after it).
pub fn is_cjk(c: char) -> bool {
    in_ranges(c, CJK_RANGES)
}

/// The union of the categories of all characters in `text`.
pub fn categories(text: &str) -> Categories {
    let mut out = Categories::default();
    for c in text.chars() {
        out.cjk |= in_ranges(c, CJK_RANGES);
        out.japanese |= in_ranges(c, JAPANESE_RANGES);
        out.cyrillic |= in_ranges(c, CYRILLIC_RANGES);
    }
    out
}

/// .NET's default rounding: halves go to the even neighbour.
pub fn round_half_even(value: f64) -> i32 {
    value.round_ties_even() as i32
}

/// A concrete font face: file and pixel size.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FaceSpec {
    /// Font file.
    pub file: PathBuf,
    /// Nominal pixel size (em height).
    pub px: u32,
    /// Rasterise on first use.
    pub dynamic: bool,
    /// The font its icons come from and their size.
    pub icons: Option<(PathBuf, u32)>,
}

/// The character that stands for an icon in a text. Fonts name their icons;
/// the character is made of the name, so that texts need not know the font.
pub fn icon_char(name: &str) -> char {
    // FNV-1a into a plane for private use (0xF0000–0xFFFFD).
    let hash = name.trim().bytes().fold(0x811C_9DC5_u32, |h, b| {
        (h ^ u32::from(b.to_ascii_lowercase())).wrapping_mul(0x0100_0193)
    });
    char::from_u32(ICONS.start + hash % (ICONS.end - ICONS.start)).unwrap_or('?')
}

/// The characters of [`icon_char`].
pub(crate) const ICONS: std::ops::Range<u32> = 0xF_0000..0xF_FFFD;

/// A font slot resolved for a language and screen size.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedFont {
    /// Main face.
    pub main: Option<FaceSpec>,
    /// Categories the main face claims.
    pub claims: Categories,
    /// Upper-case text drawn with this font.
    pub force_uppercase: bool,
    /// Fallback for strings whose only unclaimed category is CJK.
    pub cjk: Option<FaceSpec>,
    /// Fallback for kana-only strings.
    pub japanese: Option<FaceSpec>,
    /// Fallback for Cyrillic-only strings.
    pub cyrillic: Option<FaceSpec>,
}

/// Default pixel size when no `<Size>` entry matches.
const DEFAULT_SIZE: f64 = 14.0;
/// Hard-coded fallback fonts, relative to the install root.
const CJK_FALLBACK: &str = "Content/Fonts/NotoSans/NotoSansCJKsc-Bold.otf";
const CYRILLIC_FALLBACK: &str = "Content/Fonts/Oswald-Bold.ttf";

impl ResolvedFont {
    /// Resolves `def` for `language` at `width`×`height` with text scale `ts`.
    pub fn resolve(
        def: &FontDef,
        language: &str,
        width: u32,
        height: u32,
        ts: f32,
        install_root: &Path,
    ) -> Self {
        let ts = f64::from(ts);
        let active = def
            .overrides
            .iter()
            .find(|(langs, _)| langs.iter().any(|l| l.eq_ignore_ascii_case(language)))
            .map(|(_, v)| v);
        let variant = active.unwrap_or(&def.base);

        // Size: an active override with a matching <Size> applies the text
        // scale twice (original behaviour); otherwise the font's own table.
        let main_px = match active.and_then(|o| pick_size(&o.sizes, width, height)) {
            Some(raw) => round_half_even(f64::from(round_half_even(f64::from(raw) * ts)) * ts),
            None => match pick_size(&def.base.sizes, width, height) {
                Some(raw) => round_half_even(f64::from(raw) * ts),
                None => round_half_even(DEFAULT_SIZE * ts),
            },
        };
        let px = main_px.max(1) as u32;
        // Matches original behaviour: the text scale counts twice here too.
        let icons = def.icons.as_ref().and_then(|v| {
            let size = match pick_size(&v.sizes, width, height) {
                Some(raw) => {
                    let once = round_half_even(f64::from(raw) * ts);
                    round_half_even(f64::from(once) * ts)
                }
                None => main_px,
            };
            Some((v.file.clone()?, size.max(1) as u32))
        });
        let claims = Categories::of(variant);

        let fallback = |want: fn(&FontVariant) -> bool, hard: Option<&str>| -> Option<FaceSpec> {
            for (_, o) in def.overrides.iter().rev() {
                if want(o)
                    && let Some(file) = &o.file
                {
                    let size = match o.explicit_size {
                        Some(explicit) => explicit,
                        None => match pick_size(&o.sizes, width, height) {
                            Some(raw) => round_half_even(
                                f64::from(round_half_even(f64::from(raw) * ts)) * ts,
                            ),
                            None => round_half_even(f64::from(main_px) * ts),
                        },
                    };
                    return Some(FaceSpec {
                        file: file.clone(),
                        px: size.max(1) as u32,
                        dynamic: o.dynamic,
                        icons: icons.clone(),
                    });
                }
            }
            hard.map(|rel| FaceSpec {
                file: install_root.join(rel),
                px,
                dynamic: true,
                icons: icons.clone(),
            })
        };

        Self {
            main: variant.file.clone().map(|file| FaceSpec {
                file,
                px,
                dynamic: variant.dynamic,
                icons: icons.clone(),
            }),
            claims,
            force_uppercase: def.force_uppercase,
            cjk: (!claims.cjk)
                .then(|| fallback(|o| o.is_cjk, Some(CJK_FALLBACK)))
                .flatten(),
            japanese: (!claims.japanese)
                .then(|| fallback(|o| o.is_japanese, None))
                .flatten(),
            cyrillic: (!claims.cyrillic)
                .then(|| fallback(|o| o.is_cyrillic, Some(CYRILLIC_FALLBACK)))
                .flatten(),
        }
    }

    /// The face used for a whole string: the main face if it claims every
    /// category of the string; else the single-category fallback; else the
    /// CJK fallback; else the main face.
    pub fn face_for(&self, text: &str) -> Option<&FaceSpec> {
        let cats = categories(text);
        if cats.is_empty() || self.claims.covers(cats) {
            return self.main.as_ref();
        }
        let single = if cats.count() == 1 {
            if cats.cjk {
                self.cjk.as_ref()
            } else if cats.japanese {
                self.japanese.as_ref()
            } else {
                self.cyrillic.as_ref()
            }
        } else {
            None
        };
        single.or(self.cjk.as_ref()).or(self.main.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{StyleFile, collect_fonts};
    use abyssal_xml::Document;

    const STYLE: &str = r#"<style>
      <Font file="Exo2.otf">
        <Size maxresolution="1920,1080" size="14"/><Size size="1.5vh"/>
        <override language="Simplified Chinese,Korean" file="CJKsc.otf" iscjk="true" dynamicloading="true"/>
        <override language="Japanese" file="JP.otf" isjapanese="true" dynamicloading="true"/>
      </Font>
      <LargeFont file="Bebas.otf" iscyrillic="false">
        <Size size="32"/>
        <override language="Russian" file="Oswald.ttf" dynamicloading="true"><Size size="22"/></override>
      </LargeFont>
    </style>"#;

    fn fonts() -> abyssal_core::collections::HashMap<&'static str, FontDef> {
        let doc = Document::parse(STYLE).unwrap();
        let resolve = |p: &str| Some(PathBuf::from(p));
        collect_fonts(&[StyleFile {
            root: &doc.root,
            priority: 0,
            resolve: &resolve,
        }])
    }

    #[test]
    fn categories_and_rounding() {
        assert_eq!(categories("abc"), Categories::default());
        assert!(categories("Привет").cyrillic);
        assert!(categories("漢字").cjk && !categories("漢字").japanese);
        assert!(categories("ひらがな").japanese && !categories("ひらがな").cjk);
        assert!(categories("한국어").cjk);
        assert_eq!(round_half_even(2.5), 2);
        assert_eq!(round_half_even(3.5), 4);
    }

    #[test]
    fn language_override_and_sizes() {
        let f = fonts();
        let root = Path::new("/game");
        let en = ResolvedFont::resolve(&f["Font"], "English", 1920, 1080, 1.0, root);
        assert_eq!(
            en.main.as_ref().map(|m| (m.file.clone(), m.px)),
            Some((PathBuf::from("Exo2.otf"), 14))
        );
        let zh = ResolvedFont::resolve(&f["Font"], "simplified chinese", 2560, 1440, 1.0, root);
        let main = zh.main.unwrap();
        assert_eq!(
            (main.file, main.px, main.dynamic),
            (PathBuf::from("CJKsc.otf"), 21, true)
        );
        let ru = ResolvedFont::resolve(&f["LargeFont"], "Russian", 1920, 1080, 1.0, root);
        assert_eq!(ru.main.unwrap().px, 22);
    }

    #[test]
    fn per_string_choice_and_fallbacks() {
        let f = fonts();
        let root = Path::new("/game");
        let en = ResolvedFont::resolve(&f["Font"], "English", 1920, 1080, 1.0, root);
        assert_eq!(
            en.face_for("Hello").unwrap().file,
            PathBuf::from("Exo2.otf")
        );
        assert_eq!(
            en.face_for("Привет").unwrap().file,
            PathBuf::from("Exo2.otf"),
            "Exo2 claims Cyrillic"
        );
        assert_eq!(
            en.face_for("漢字").unwrap().file,
            PathBuf::from("CJKsc.otf")
        );
        assert_eq!(
            en.face_for("ひらがな").unwrap().file,
            PathBuf::from("JP.otf")
        );
        assert_eq!(
            en.face_for("漢字かな").unwrap().file,
            PathBuf::from("CJKsc.otf"),
            "mixed goes to CJK"
        );

        let ja = ResolvedFont::resolve(&f["Font"], "Japanese", 1920, 1080, 1.0, root);
        assert_eq!(
            ja.face_for("ひらがな").unwrap().file,
            PathBuf::from("JP.otf")
        );
        assert_eq!(
            ja.face_for("日本語").unwrap().file,
            PathBuf::from("CJKsc.otf"),
            "kanji use the SC face"
        );

        let large = ResolvedFont::resolve(&f["LargeFont"], "English", 1920, 1080, 1.0, root);
        let cyr = large.face_for("Привет").unwrap();
        assert_eq!(cyr.file, PathBuf::from("Oswald.ttf"));
        assert_eq!(cyr.px, 22);
        assert_eq!(
            large.face_for("漢").unwrap().file,
            Path::new("/game").join(CJK_FALLBACK)
        );
    }
}
