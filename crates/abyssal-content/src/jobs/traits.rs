// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! NPC personality traits and their deterministic pick.
//! Rules: docs/specs/character-info.md §5.5.

use abyssal_core::random::{MtRandom, string_to_int, weighted_index};
use abyssal_xml::{Element, values};

/// A `<PersonalityTrait>` prefab.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonalityTrait {
    /// `identifier` (legacy `name`).
    pub identifier: String,
    /// `alloweddialogtags`.
    pub allowed_dialog_tags: Vec<String>,
    /// `commonness` (default 1).
    pub commonness: f32,
    /// Numeric id (`xml-reading.md` §4.8).
    pub numeric_id: u32,
}

/// The trait collection, sorted by numeric id (the order of the weighted
/// pick).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PersonalityTraits {
    /// Traits by numeric id.
    pub traits: Vec<PersonalityTrait>,
}

impl PersonalityTraits {
    /// Builds the collection from trait elements in load order (later
    /// definitions of an identifier replace earlier ones).
    pub fn build(elements: &[&Element], errors: &mut Vec<String>) -> Self {
        let mut list: Vec<PersonalityTrait> = Vec::new();
        for el in elements {
            let identifier = el
                .attr("identifier")
                .or_else(|| el.attr("name"))
                .unwrap_or("")
                .trim()
                .to_owned();
            if identifier.is_empty() {
                errors.push(format!(
                    "personality trait (line {}) has no identifier",
                    el.line
                ));
                continue;
            }
            let commonness = match el.attr("commonness") {
                None => 1.0,
                Some(v) => values::parse_f32(v).unwrap_or_else(|_| {
                    errors.push(format!(
                        "personality trait \"{identifier}\": invalid commonness {v:?}"
                    ));
                    1.0
                }),
            };
            let t = PersonalityTrait {
                allowed_dialog_tags: values::identifier_list(
                    el.attr("alloweddialogtags").unwrap_or(""),
                )
                .map(str::to_owned)
                .collect(),
                commonness,
                numeric_id: 0,
                identifier,
            };
            match list
                .iter_mut()
                .find(|x| x.identifier.eq_ignore_ascii_case(&t.identifier))
            {
                Some(x) => *x = t,
                None => list.push(t),
            }
        }
        let ids = super::assign_numeric_ids(list.iter().map(|t| t.identifier.as_str()));
        for (t, id) in list.iter_mut().zip(ids) {
            t.numeric_id = id;
        }
        list.sort_by_key(|t| t.numeric_id);
        Self { traits: list }
    }

    /// The trait elements of a file root (`PersonalityTraits` with
    /// `PersonalityTrait` children, possibly inside `<Override>`).
    pub fn elements(root: &Element) -> Vec<&Element> {
        let mut out = Vec::new();
        fn walk<'a>(el: &'a Element, out: &mut Vec<&'a Element>) {
            if el.is("personalitytrait") {
                out.push(el);
            } else {
                for c in &el.children {
                    walk(c, out);
                }
            }
        }
        walk(root, &mut out);
        out
    }

    /// The seed text of a trait pick: the name plus the head tags sorted
    /// (ignoring case) and concatenated.
    pub fn seed_text(name: &str, head_tags: &[String]) -> String {
        let mut tags: Vec<&String> = head_tags.iter().collect();
        tags.sort_by_key(|t| t.to_lowercase());
        let mut s = name.to_owned();
        for t in tags {
            s.push_str(t);
        }
        s
    }

    /// The deterministic pick (§5.5): an MT seeded with
    /// `StringToInt(seed text)`, one weighted draw by commonness.
    pub fn pick(&self, name: &str, head_tags: &[String]) -> Option<&PersonalityTrait> {
        let seed = string_to_int(&Self::seed_text(name, head_tags));
        let mut rng = MtRandom::new(seed).ok()?;
        let weights: Vec<f32> = self.traits.iter().map(|t| t.commonness).collect();
        weighted_index(&mut rng, &weights).and_then(|i| self.traits.get(i))
    }

    /// The trait with this identifier (ignoring case and spaces, as saves
    /// read it).
    pub fn get(&self, identifier: &str) -> Option<&PersonalityTrait> {
        self.traits
            .iter()
            .find(|t| t.identifier.eq_ignore_ascii_case(identifier))
            .or_else(|| {
                let compact: String = identifier.chars().filter(|c| *c != ' ').collect();
                self.traits
                    .iter()
                    .find(|t| t.identifier.eq_ignore_ascii_case(&compact))
            })
    }
}
