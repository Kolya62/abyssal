// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which items stand for the amount of a resource.
//! Rules: `docs/specs/home-harbor/02-resources.md` §8.

use abyssal_core::collections::HashMap;
use abyssal_xml::Element;

use super::{list, text};
use crate::prefabs::attrs::{bool_or, f32_or, i32_or};

/// Items by identifier or tag, without some.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// An identifier or a tag.
    pub item: String,
    /// Not those with this identifier or tag; empty: all.
    pub except: String,
}

/// Items that appear when a resource grows (`GeneratedItem`).
#[derive(Debug, Clone, PartialEq)]
pub struct Generated {
    /// Which.
    pub items: Selection,
    /// How common they are beside the others.
    pub ratio: f32,
    /// Only from this amount of the resource on.
    pub threshold: f32,
    /// Not more than these in somebody else's outpost.
    pub max_count: i32,
    /// Only for these factions, `None` for none at all (none: for all).
    pub factions: Vec<String>,
    /// Not for these.
    pub not_factions: Vec<String>,
    /// Only in this biome; empty: in all.
    pub biome: String,
    /// Higher ones are placed first.
    pub priority: i32,
    /// Placed also when no container has room.
    pub without_room: bool,
    /// The condition they appear in: a share of the best, between these.
    pub condition: [f32; 2],
}

/// The items of an item resource.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ItemRules {
    /// Those that appear and count.
    pub generated: Vec<Generated>,
    /// Those that only count (`Allow`).
    pub allowed: Vec<Selection>,
    /// Containers it takes items from last.
    pub spare: String,
}

impl ItemRules {
    pub(super) fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let selection = |e: &Element| Selection {
            item: text(e, "item"),
            except: text(e, "excludeditem"),
        };
        let mut out = Self {
            spare: text(el, "avoidemptyingcontainer"),
            ..Self::default()
        };
        for e in &el.children {
            let generated = e.is("generateditem");
            if !generated && !e.is("allow") {
                continue;
            }
            let items = selection(e);
            if items.item.is_empty() {
                errors.push(format!("<{}> names no item", e.name));
                continue;
            }
            if !generated {
                out.allowed.push(items);
                continue;
            }
            out.generated.push(Generated {
                items,
                ratio: f32_or(e, "ratio", 1.0),
                threshold: f32_or(e, "threshold", 0.0),
                max_count: i32_or(e, "maxcount", i32::MAX),
                factions: list(e, "faction"),
                not_factions: list(e, "excludedfactions"),
                biome: text(e, "biome"),
                priority: i32_or(e, "spawnpriority", 0),
                without_room: bool_or(e, "spawnifnospaceincontainer", true),
                condition: ["conditionmin", "conditionmax"]
                    .map(|a| f32_or(e, a, 1.0).clamp(0.0, 1.0)),
            });
        }
        out
    }

    /// Whether an item counts for the resource. A resource that names no
    /// items takes none by itself.
    pub fn includes(&self, catalog: &ItemCatalog, item: usize) -> bool {
        let named = self.generated.iter().map(|g| &g.items);
        named.chain(&self.allowed).any(|s| catalog.matches(item, s))
    }

    /// The resource names items at all.
    pub fn is_limited(&self) -> bool {
        !self.generated.is_empty() || !self.allowed.is_empty()
    }
}

/// Every item with its tags, to find those that a definition names.
#[derive(Debug, Clone, Default)]
pub struct ItemCatalog {
    ids: Vec<String>,
    /// By identifier or tag, lower case, each list ascending.
    named: HashMap<String, Vec<usize>>,
    by_id: HashMap<String, usize>,
}

impl ItemCatalog {
    /// From identifiers and tags.
    pub fn new<'a>(items: impl IntoIterator<Item = (&'a str, &'a [String])>) -> Self {
        let mut out = Self::default();
        for (id, tags) in items {
            let i = out.ids.len();
            let key = id.to_lowercase();
            out.by_id.insert(key.clone(), i);
            let mut names: Vec<String> = tags.iter().map(|t| t.to_lowercase()).collect();
            out.ids.push(id.to_owned());
            names.push(key);
            names.sort_unstable();
            names.dedup();
            for name in names {
                out.named.entry(name).or_default().push(i);
            }
        }
        out
    }

    /// The identifier of an item.
    pub fn identifier(&self, item: usize) -> &str {
        &self.ids[item]
    }

    /// The item with this identifier.
    pub fn exact(&self, identifier: &str) -> Option<usize> {
        self.by_id.get(&identifier.to_lowercase()).copied()
    }

    /// The items with this identifier or tag.
    pub fn named(&self, name: &str) -> &[usize] {
        let found = self.named.get(&name.to_lowercase());
        found.map_or(&[], Vec::as_slice)
    }

    fn is_named(&self, item: usize, name: &str) -> bool {
        self.named(name).binary_search(&item).is_ok()
    }

    /// Whether a selection takes an item.
    pub fn matches(&self, item: usize, s: &Selection) -> bool {
        self.is_named(item, &s.item) && (s.except.is_empty() || !self.is_named(item, &s.except))
    }
}
