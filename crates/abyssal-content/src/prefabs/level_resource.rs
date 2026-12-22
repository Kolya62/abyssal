// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level resources: where an item prefab may grow in a level and the data
//! of its `<LevelResource>` component.
//!
//! Rules: `docs/specs/level-resources.md` §2.1–§2.4.

use abyssal_xml::Element;

use super::attrs::{bool_or, f32_or, i32_or, str_or};
use super::item::ItemPrefab;

/// A `<Commonness>` row without `fixedquantity` (§2.1).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CommonnessRow {
    /// `commonness` (≥ 0).
    pub commonness: f32,
    /// `abysscommonness` / `abyss`; `None` = unset (inherited, §2.2).
    pub abyss: Option<f32>,
    /// `cavecommonness` / `cave`; `None` = unset.
    pub cave: Option<f32>,
}

/// The effective commonness of a prefab in a level (§2.2 step 4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelCommonness {
    /// On main and side paths.
    pub commonness: f32,
    /// In the abyss.
    pub abyss: f32,
    /// In caves.
    pub cave: f32,
}

impl LevelCommonness {
    /// Any of the three is above 0 (§2.2 step 5).
    pub fn can_appear(&self) -> bool {
        self.commonness > 0.0 || self.abyss > 0.0 || self.cave > 0.0
    }
}

/// A `<Commonness fixedquantity="true">` row (§2.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FixedQuantity {
    /// `clusterquantity`.
    pub cluster_quantity: i32,
    /// `clustersize`.
    pub cluster_size: i32,
    /// `isislandspecific`.
    pub island_specific: bool,
    /// `allowatstart`.
    pub allow_at_start: bool,
    /// `allowatend`.
    pub allow_at_end: bool,
}

/// Where a prefab grows: rows by lower-case level type, first row of a key
/// wins (§2.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResourcePlacement {
    commonness: Vec<(String, CommonnessRow)>,
    fixed: Vec<(String, FixedQuantity)>,
}

fn find<'a, T>(rows: &'a [(String, T)], key: &str) -> Option<&'a T> {
    rows.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v)
}

fn alias(el: &Element, names: [&str; 2]) -> Option<f32> {
    names
        .into_iter()
        .find(|n| el.attr(n).is_some())
        .map(|n| f32_or(el, n, 0.0).max(0.0))
}

impl ResourcePlacement {
    /// Reads every `<LevelResource>` child of the item (§2.1).
    pub fn of(prefab: &ItemPrefab) -> Self {
        Self::from_elements(
            prefab
                .components
                .iter()
                .filter(|c| c.name.eq_ignore_ascii_case("levelresource"))
                .map(|c| &c.element),
        )
    }

    fn from_elements<'a>(elements: impl Iterator<Item = &'a Element>) -> Self {
        let mut out = Self::default();
        for row in elements
            .flat_map(|e| &e.children)
            .filter(|c| c.is("commonness"))
        {
            let key = str_or(row, "leveltype").trim().to_ascii_lowercase();
            if bool_or(row, "fixedquantity", false) {
                if find(&out.fixed, &key).is_none() {
                    out.fixed.push((
                        key,
                        FixedQuantity {
                            cluster_quantity: i32_or(row, "clusterquantity", 0),
                            cluster_size: i32_or(row, "clustersize", 0),
                            island_specific: bool_or(row, "isislandspecific", false),
                            allow_at_start: bool_or(row, "allowatstart", true),
                            allow_at_end: bool_or(row, "allowatend", true),
                        },
                    ));
                }
            } else if find(&out.commonness, &key).is_none() {
                out.commonness.push((
                    key,
                    CommonnessRow {
                        commonness: f32_or(row, "commonness", 0.0).max(0.0),
                        abyss: alias(row, ["abysscommonness", "abyss"]),
                        cave: alias(row, ["cavecommonness", "cave"]),
                    },
                ));
            }
        }
        out
    }

    /// No rows at all.
    pub fn is_empty(&self) -> bool {
        self.commonness.is_empty() && self.fixed.is_empty()
    }

    /// The effective commonness for a level's parameter set and biome
    /// (§2.2): the most specific row, its unset fields filled from the less
    /// specific ones.
    pub fn commonness(&self, params: &str, biome: &str) -> Option<LevelCommonness> {
        let rows: Vec<&CommonnessRow> = [params, biome, ""]
            .into_iter()
            .filter_map(|k| find(&self.commonness, k))
            .collect();
        let commonness = rows.first()?.commonness;
        Some(LevelCommonness {
            commonness,
            abyss: rows.iter().find_map(|r| r.abyss).unwrap_or(0.0),
            cave: rows.iter().find_map(|r| r.cave).unwrap_or(commonness),
        })
    }

    /// The fixed-quantity row for a level (§2.3; no field inheritance).
    pub fn fixed(&self, params: &str, biome: &str) -> Option<FixedQuantity> {
        [params, biome, ""]
            .into_iter()
            .find_map(|k| find(&self.fixed, k))
            .copied()
    }
}

/// The `<LevelResource>` component of an item (§2.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelResourceDef {
    /// Index among the item's components.
    pub component: usize,
    /// `deattachduration` (s; `Infinity` = never).
    pub deattach_duration: f32,
    /// `deattachtimer` at creation.
    pub deattach_timer: f32,
    /// `randomoffsetfromwall` (px).
    pub random_offset: f32,
}

impl LevelResourceDef {
    /// The item's first `<LevelResource>` component.
    pub fn of(prefab: &ItemPrefab) -> Option<Self> {
        let (component, c) = prefab
            .components
            .iter()
            .enumerate()
            .find(|(_, c)| c.name.eq_ignore_ascii_case("levelresource"))?;
        Some(Self {
            component,
            deattach_duration: f32_or(&c.element, "deattachduration", 1.0),
            deattach_timer: f32_or(&c.element, "deattachtimer", 0.0),
            random_offset: f32_or(&c.element, "randomoffsetfromwall", 1.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(rows: &str) -> ResourcePlacement {
        let xml = format!("<LevelResource>{rows}</LevelResource>");
        let doc = abyssal_xml::Document::parse_bytes(xml.as_bytes()).expect("xml");
        ResourcePlacement::from_elements(std::iter::once(&doc.root))
    }

    #[test]
    fn rows_are_read_with_aliases_and_the_first_key_wins() {
        let p = placement(
            r#"<Commonness commonness="-1" abyss="2"/>
               <commonness LevelType="IceField" commonness="0.5" cavecommonness="-3"/>
               <Commonness leveltype="icefield" commonness="9"/>
               <Commonness leveltype="reef" fixedquantity="true" clusterquantity="4"
                           clustersize="2" isislandspecific="true" allowatstart="false"/>"#,
        );
        let c = p.commonness("x", "y").expect("default row");
        assert_eq!((c.commonness, c.abyss, c.cave), (0.0, 2.0, 0.0));
        let c = p.commonness("icefield", "y").expect("level row");
        assert_eq!((c.commonness, c.abyss, c.cave), (0.5, 2.0, 0.0));
        assert_eq!(p.fixed("icefield", ""), None);
        let f = p.fixed("a", "Reef").expect("fixed row");
        assert_eq!((f.cluster_quantity, f.cluster_size), (4, 2));
        assert!(f.island_specific && !f.allow_at_start && f.allow_at_end);
    }

    #[test]
    fn unset_fields_come_from_the_less_specific_rows() {
        // Level row without abyss and cave, biome row with abyss only,
        // default row with both.
        let p = placement(
            r#"<Commonness leveltype="garden" commonness="1"/>
               <Commonness leveltype="reef" commonness="0.3" abyss="7"/>
               <Commonness commonness="0.2" abyss="5" cave="0.1"/>"#,
        );
        let c = p.commonness("garden", "reef").expect("level");
        assert_eq!((c.commonness, c.abyss, c.cave), (1.0, 7.0, 0.1));
        let c = p.commonness("other", "reef").expect("biome");
        assert_eq!((c.commonness, c.abyss, c.cave), (0.3, 7.0, 0.1));
        // Cave falls back to the commonness, the abyss to 0.
        let p = placement(r#"<Commonness leveltype="reef" commonness="0.3"/>"#);
        let c = p.commonness("other", "reef").expect("biome");
        assert_eq!((c.commonness, c.abyss, c.cave), (0.3, 0.0, 0.3));
        assert!(c.can_appear());
        assert_eq!(p.commonness("other", "else"), None);
        let p = placement(r#"<Commonness commonness="0"/>"#);
        assert!(!p.commonness("a", "b").expect("row").can_appear());
    }
}
