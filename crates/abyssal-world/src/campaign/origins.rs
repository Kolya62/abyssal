// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Things that belong to an outpost stay its property in the save: whoever
//! comes back there with them is a thief still.
//!
//! Rules: `docs/specs/reputation.md` §4.3; `docs/specs/submarine-format.md`
//! §4.9 step 3e.

use abyssal_core::collections::{HashMap, HashSet};

use abyssal_sim::EntityId;
use abyssal_xml::format::bool_s;
use abyssal_xml::lossless::RawNode;
use abyssal_xml::values::parse_serialized_bool;
use abyssal_xml::{Element, RawElement};

use super::capture::Doc;

const ALLOW: &str = "AllowStealing";
const SEED: &str = "OriginalLocationSeed";

/// What the items of this round's outposts have written on them.
#[derive(Debug, Clone, Default)]
pub struct OriginMarks {
    /// Seed of the level they are from.
    pub seed: String,
    /// Item → everybody may take it.
    pub items: HashMap<EntityId, bool>,
}

impl OriginMarks {
    /// Marks an item element.
    pub fn put(&self, el: &mut RawElement, id: EntityId) {
        let Some(&allowed) = self.items.get(&id) else {
            return;
        };
        if el.attr(ALLOW).is_none_or(parse_serialized_bool) != allowed {
            el.set_attr(ALLOW, bool_s(allowed));
        }
        if el.attr(SEED).unwrap_or_default() != self.seed {
            el.set_attr(SEED, self.seed.clone());
        }
    }

    /// Marks the items of a document.
    pub fn write(&self, doc: &mut Doc<'_>) {
        let written: HashMap<i64, EntityId> = self
            .items
            .keys()
            .filter_map(|id| Some((*doc.ids.0.get(id)?, *id)))
            .collect();
        if written.is_empty() {
            return;
        }
        for child in doc.root.children_mut() {
            let RawNode::Element(el) = &mut child.node else {
                continue;
            };
            if !el.is("Item") {
                continue;
            }
            let id = el.attr("ID").and_then(|v| v.trim().parse::<i64>().ok());
            if let Some(id) = id.and_then(|i| written.get(&i)) {
                self.put(el, *id);
            }
        }
    }
}

/// Whether an item was taken from the level with this seed without leave.
fn stolen_from(attr: &dyn Fn(&str) -> Option<String>, seed: &str) -> bool {
    !seed.is_empty()
        && attr(SEED).as_deref() == Some(seed)
        && !attr(ALLOW).is_none_or(|v| parse_serialized_bool(&v))
}

/// The items in inventories that belong to the outpost of this level.
pub fn stolen_items(sources: &HashMap<EntityId, RawElement>, seed: &str) -> HashSet<EntityId> {
    let own = |e: &RawElement| stolen_from(&|n| e.attr(n).map(str::to_owned), seed);
    let mine = sources.iter().filter(|(_, e)| own(e));
    mine.map(|(id, _)| *id).collect()
}

/// [`stolen_items`] for an element of a submarine's document.
pub fn is_stolen(el: &Element, seed: &str) -> bool {
    stolen_from(&|n| el.attr(n).map(str::to_owned), seed)
}
