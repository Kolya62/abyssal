// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Font definitions from UI style files.
//! Rules: `docs/specs/ui-style.md` §1.1, §1.2, §1.4, §2.1.

use abyssal_core::collections::HashMap;
use std::path::PathBuf;

use abyssal_xml::{Element, values};

/// The fixed font slots, in the original's order.
pub const FONT_SLOTS: [&str; 9] = [
    "Font",
    "UnscaledSmallFont",
    "SmallFont",
    "LargeFont",
    "SubHeadingFont",
    "DigitalFont",
    "HotkeyFont",
    "MonospacedFont",
    "IconFont",
];

/// The font slot an element name refers to: the name with `Font` appended
/// (unless it already ends in `Font`), compared ignoring case.
pub fn font_slot(element_name: &str) -> Option<&'static str> {
    let lower = element_name.to_ascii_lowercase();
    let candidate = if lower.ends_with("font") {
        lower
    } else {
        format!("{lower}font")
    };
    FONT_SLOTS
        .iter()
        .copied()
        .find(|slot| slot.eq_ignore_ascii_case(&candidate))
}

/// A size value of a `<Size>` element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SizeValue {
    /// Pixels.
    Px(f32),
    /// Percent of the screen width.
    Vw(f32),
    /// Percent of the screen height.
    Vh(f32),
}

impl SizeValue {
    /// Parses `12`, `1.2vh` or `5vw`.
    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim().to_ascii_lowercase();
        if let Some(n) = t.strip_suffix("vw") {
            values::parse_f32(n).ok().map(Self::Vw)
        } else if let Some(n) = t.strip_suffix("vh") {
            values::parse_f32(n).ok().map(Self::Vh)
        } else {
            values::parse_f32(&t).ok().map(Self::Px)
        }
    }

    /// Resolves to whole pixels at a screen size (percentages truncate, in
    /// single precision like the original).
    pub fn pixels(self, width: u32, height: u32) -> f32 {
        match self {
            Self::Px(px) => px,
            Self::Vw(p) => (p / 100.0 * width as f32).trunc(),
            Self::Vh(p) => (p / 100.0 * height as f32).trunc(),
        }
    }
}

/// One `<Size maxresolution="w,h" size="…"/>` entry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SizeEntry {
    /// Largest screen size this entry applies to; `None` = unlimited.
    pub max_resolution: Option<(u32, u32)>,
    /// The size.
    pub value: SizeValue,
}

/// Finds the first entry whose maximum resolution fits the screen.
pub fn pick_size(entries: &[SizeEntry], width: u32, height: u32) -> Option<f32> {
    entries
        .iter()
        .find(|e| {
            e.max_resolution
                .is_none_or(|(w, h)| width <= w && height <= h)
        })
        .map(|e| e.value.pixels(width, height))
}

fn parse_sizes(element: &Element) -> Vec<SizeEntry> {
    parse_size_entries(element, "size")
}

/// Reads the `<Size maxresolution="w,h" {attribute}="…"/>` children of an
/// element (`docs/specs/ui-style.md` §1.4).
pub fn parse_size_entries(element: &Element, attribute: &str) -> Vec<SizeEntry> {
    element
        .children_named("size")
        .filter_map(|s| {
            let value = SizeValue::parse(s.attr(attribute)?)?;
            let max_resolution = s.attr("maxresolution").and_then(|r| {
                let mut parts = r.split(',').map(|p| values::parse_i32(p).ok());
                match (parts.next().flatten(), parts.next().flatten()) {
                    (Some(w), Some(h)) => Some((w.max(0) as u32, h.max(0) as u32)),
                    _ => None,
                }
            });
            Some(SizeEntry {
                max_resolution,
                value,
            })
        })
        .collect()
}

/// The file and character categories of a font or of one of its overrides.
#[derive(Debug, Clone, PartialEq)]
pub struct FontVariant {
    /// Font file, resolved to a real path (`None` if missing or unresolvable).
    pub file: Option<PathBuf>,
    /// Rasterise glyphs on first use instead of at load.
    pub dynamic: bool,
    /// Claims the CJK category.
    pub is_cjk: bool,
    /// Claims the Japanese (kana) category.
    pub is_japanese: bool,
    /// Claims the Cyrillic category (default true).
    pub is_cyrillic: bool,
    /// `<Size>` table.
    pub sizes: Vec<SizeEntry>,
    /// Explicit integer `size` attribute (used by fallback overrides).
    pub explicit_size: Option<i32>,
}

impl FontVariant {
    fn parse(element: &Element, resolve: &dyn Fn(&str) -> Option<PathBuf>) -> Self {
        let flag = |name: &str, default: bool| {
            element
                .attr(name)
                .map_or(default, |v| values::parse_bool(v).unwrap_or(false))
        };
        Self {
            file: element.attr("file").and_then(resolve),
            dynamic: flag("dynamicloading", false),
            is_cjk: flag("iscjk", false),
            is_japanese: flag("isjapanese", false),
            is_cyrillic: flag("iscyrillic", true),
            sizes: parse_sizes(element),
            explicit_size: element.attr("size").and_then(|v| v.trim().parse().ok()),
        }
    }
}

/// A font slot's definition.
#[derive(Debug, Clone, PartialEq)]
pub struct FontDef {
    /// The slot (`"Font"`, `"LargeFont"`, …).
    pub slot: &'static str,
    /// The font element's own attributes.
    pub base: FontVariant,
    /// Upper-case all text drawn with this font.
    pub force_uppercase: bool,
    /// `<override language="A,B">` children, in document order.
    pub overrides: Vec<(Vec<String>, FontVariant)>,
    /// The font of icons in texts (`<Icons>`, the last one).
    pub icons: Option<FontVariant>,
}

impl FontDef {
    fn parse(
        slot: &'static str,
        element: &Element,
        resolve: &dyn Fn(&str) -> Option<PathBuf>,
    ) -> Self {
        Self {
            slot,
            base: FontVariant::parse(element, resolve),
            force_uppercase: element
                .attr("forceuppercase")
                .is_some_and(|v| values::parse_bool(v).unwrap_or(false)),
            icons: element
                .children_named("icons")
                .last()
                .map(|e| FontVariant::parse(e, resolve)),
            overrides: element
                .children_named("override")
                .map(|o| {
                    let languages = o
                        .attr("language")
                        .map(|l| values::identifier_list(l).map(str::to_owned).collect())
                        .unwrap_or_default();
                    (languages, FontVariant::parse(o, resolve))
                })
                .collect(),
        }
    }
}

/// One UI style file of a package, with a resolver for its content paths.
pub struct StyleFile<'a> {
    /// Root element of the file.
    pub root: &'a Element,
    /// Priority index of the owning package (0 = highest priority).
    pub priority: usize,
    /// Resolves a content path of this file to a real path.
    pub resolve: &'a dyn Fn(&str) -> Option<PathBuf>,
}

/// Collects the active font definition of every slot. An override from the
/// highest-priority package wins; otherwise the base definition is used.
pub fn collect_fonts(files: &[StyleFile<'_>]) -> HashMap<&'static str, FontDef> {
    let mut bases: HashMap<&'static str, FontDef> = HashMap::default();
    let mut overrides: HashMap<&'static str, (usize, FontDef)> = HashMap::default();
    for file in files {
        visit(file.root, false, &mut |element, is_override| {
            let Some(slot) = font_slot(&element.name) else {
                return;
            };
            let def = FontDef::parse(slot, element, file.resolve);
            if is_override {
                match overrides.get(slot) {
                    Some((priority, _)) if *priority <= file.priority => {}
                    _ => {
                        overrides.insert(slot, (file.priority, def));
                    }
                }
            } else if bases.contains_key(slot) {
                tracing::warn!("font {slot} already exists; try overriding");
            } else {
                bases.insert(slot, def);
            }
        });
    }
    for (slot, (_, def)) in overrides {
        bases.insert(slot, def);
    }
    bases
}

/// Walks style elements: `override` marks its subtree as overrides, `style`
/// is a transparent container; everything else is offered to `f`.
fn visit(element: &Element, is_override: bool, f: &mut dyn FnMut(&Element, bool)) {
    if element.is("override") || element.is("style") {
        let flag = is_override || element.is("override");
        for child in &element.children {
            visit(child, flag, f);
        }
    } else {
        f(element, is_override);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    #[test]
    fn slot_names() {
        assert_eq!(font_slot("SubHeading"), Some("SubHeadingFont"));
        assert_eq!(font_slot("largefont"), Some("LargeFont"));
        assert_eq!(font_slot("Font"), Some("Font"));
        assert_eq!(font_slot("GUIButton"), None);
    }

    #[test]
    fn sizes_pick_first_fitting_entry() {
        let doc = Document::parse(
            r#"<Font><Size maxresolution="1280,720" size="12"/><Size maxresolution="1920,1080" size="14"/><Size size="1.2vh"/></Font>"#,
        )
        .unwrap();
        let sizes = parse_sizes(&doc.root);
        assert_eq!(pick_size(&sizes, 1920, 1080), Some(14.0));
        assert_eq!(
            pick_size(&sizes, 1920, 1200),
            Some(14.0),
            "1.2vh of 1200 truncates to 14"
        );
        assert_eq!(pick_size(&sizes, 3840, 2160), Some(25.0));
    }

    #[test]
    fn overrides_and_bases() {
        let resolve = |p: &str| Some(PathBuf::from(p));
        let vanilla = Document::parse(
            r#"<style><Font file="Exo.otf"><override language="Russian" file="Ru.otf" iscjk="false"/></Font>
                 <LargeFont file="Bebas.otf" forceuppercase="false"/></style>"#,
        )
        .unwrap();
        let modded = Document::parse(r#"<override><Large file="Mod.otf"/></override>"#).unwrap();
        let fonts = collect_fonts(&[
            StyleFile {
                root: &vanilla.root,
                priority: 0,
                resolve: &resolve,
            },
            StyleFile {
                root: &modded.root,
                priority: 1,
                resolve: &resolve,
            },
        ]);
        assert_eq!(fonts["Font"].overrides[0].0, ["Russian"]);
        assert!(
            fonts["Font"].overrides[0].1.is_cyrillic,
            "iscyrillic defaults to true"
        );
        assert_eq!(fonts["LargeFont"].base.file, Some(PathBuf::from("Mod.otf")));
    }
}
