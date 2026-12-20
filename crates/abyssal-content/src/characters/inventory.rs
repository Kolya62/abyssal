// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The `<Inventory>` element of a character: slot types, access flags and
//! the items the character file puts in it.
//! Rules: `docs/specs/inventory.md` §6.1, §6.12; the element choice is
//! `docs/specs/character-health.md` §2.1.

use abyssal_core::random::{MtRandom, string_to_int, weighted_index};
use abyssal_xml::Element;

use super::CharacterPrefab;
use super::health::candidates;
use crate::prefabs::inventory::slot;

/// An `<item>` child of `<inventory>` (§6.12).
#[derive(Debug, Clone, PartialEq)]
pub struct InitialItem {
    /// `identifier`.
    pub identifier: String,
    /// `slot` (case-insensitive name; `None` = 0 by default).
    pub slot: u32,
    /// `forcetoslot`.
    pub force_to_slot: bool,
    /// `amount` (default 1).
    pub amount: u32,
}

/// A character's inventory layout (§6.1).
#[derive(Debug, Clone, PartialEq)]
pub struct InventoryLayout {
    /// Slot types in order.
    pub slots: Vec<u32>,
    /// `accessiblewhenalive` (default: the character has character info).
    pub accessible_when_alive: bool,
    /// `accessiblebyowner` (default: `accessiblewhenalive`).
    pub accessible_by_owner: bool,
    /// Items from the character file.
    pub items: Vec<InitialItem>,
    /// Content errors (bad slot names, more items than slots).
    pub errors: Vec<String>,
}

fn bool_attr(el: &Element, name: &str, default: bool) -> bool {
    el.attr(name)
        .and_then(|v| abyssal_xml::values::parse_bool(v).ok())
        .unwrap_or(default)
}

/// Reads one `<Inventory>` element.
pub fn read_layout(el: &Element, has_character_info: bool) -> InventoryLayout {
    let mut errors = Vec::new();
    let slots: Vec<u32> = el
        .attr("slots")
        .filter(|v| !v.trim().is_empty())
        .map(|v| {
            v.split(',')
                .map(|name| {
                    slot::parse(name).unwrap_or_else(|| {
                        errors.push(format!("invalid inventory slot type \"{}\"", name.trim()));
                        slot::NONE
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let accessible_when_alive = bool_attr(el, "accessiblewhenalive", has_character_info);
    let items: Vec<InitialItem> = el
        .children_named("item")
        .map(|i| InitialItem {
            identifier: i.attr("identifier").unwrap_or("").trim().to_owned(),
            slot: i
                .attr("slot")
                .and_then(slot::parse_ignore_case)
                .unwrap_or(slot::NONE),
            force_to_slot: bool_attr(i, "forcetoslot", false),
            amount: i
                .attr("amount")
                .and_then(|v| v.trim().parse::<u32>().ok())
                .unwrap_or(1),
        })
        .collect();
    if items.len() > slots.len() {
        errors.push(format!(
            "the inventory has {} items but only {} slots",
            items.len(),
            slots.len()
        ));
    }
    InventoryLayout {
        slots,
        accessible_when_alive,
        accessible_by_owner: bool_attr(el, "accessiblebyowner", accessible_when_alive),
        items,
        errors,
    }
}

impl CharacterPrefab {
    /// The inventory layout a character with `seed` gets: with two or more
    /// `<Inventory>` candidates the first draw of the character's
    /// construction generator picks one by `commonness`
    /// (`character-health.md` §2.1). `None` without any candidate.
    pub fn inventory_layout(&self, seed: &str) -> Option<InventoryLayout> {
        let own = self.parent.is_some().then_some(&self.own);
        let list = candidates(&self.element, own, "inventory");
        let index = if list.len() >= 2 {
            let weights: Vec<f32> = list
                .iter()
                .map(|i| {
                    i.attr("commonness")
                        .and_then(super::read::serialized_f32)
                        .unwrap_or(1.0)
                })
                .collect();
            MtRandom::new(string_to_int(seed))
                .ok()
                .and_then(|mut rng| weighted_index(&mut rng, &weights))
                .unwrap_or(0)
        } else {
            0
        };
        list.get(index)
            .map(|el| read_layout(el, self.has_character_info))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_like_layout() {
        let doc = abyssal_xml::Document::parse(
            r#"<inventory Slots="Card, Headset, Any, bogus, 3" AccessibleWhenAlive="False">
                 <Item identifier="idcard" slot="card"/><Item identifier="x" amount="2" forcetoslot="true"/>
               </inventory>"#,
        )
        .unwrap();
        let l = read_layout(&doc.root, true);
        assert_eq!(
            l.slots,
            vec![slot::CARD, slot::HEADSET, slot::ANY, slot::NONE, 3]
        );
        assert!(!l.accessible_when_alive && !l.accessible_by_owner);
        assert_eq!(l.items[0].slot, slot::CARD);
        assert_eq!((l.items[1].slot, l.items[1].amount), (slot::NONE, 2));
        assert!(l.items[1].force_to_slot);
        assert_eq!(l.errors.len(), 1);
        let empty = abyssal_xml::Document::parse("<inventory/>").unwrap();
        let l = read_layout(&empty.root, false);
        assert!(l.slots.is_empty() && !l.accessible_when_alive);
    }
}
