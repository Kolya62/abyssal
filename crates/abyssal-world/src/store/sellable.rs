// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which items can be sold: the sellable item rule and the item lists of
//! the Sell and Sell-from-sub tabs, over plain item facts that the
//! simulation reports (`abyssal_sim::sim::trade`).
//!
//! Rules: `docs/specs/store.md` §6.1–§6.3.

use abyssal_core::collections::HashMap;

use abyssal_sim::EntityId;

use super::content::StoreContent;
use super::id_eq;

/// Character slot flags that count as equipment slots (§6.2): head, inner
/// and outer clothes, headset, ID card, health interface and the
/// prosthetic slots — not the bag.
pub const EQUIPMENT_SLOTS: u32 = 8 | 16 | 32 | 64 | 128 | 512 | 1024 | 2048 | 4096 | 8192;

/// A container item above an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ContainerFacts {
    /// The container shows its inventory (`drawinventory`).
    pub draws_inventory: bool,
    /// The container is accessible (not locked, access allowed).
    pub accessible: bool,
    /// Tagged `dontsellitems`, or a component that forbids selling its
    /// contents (circuit boxes).
    pub dont_sell: bool,
    /// Interactable for the player team.
    pub interactable: bool,
    /// The container sits in an equipment slot of a character.
    pub in_equipment_slot: bool,
}

/// Where an item is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemPlace {
    /// In the controlled character's inventory (directly or in containers).
    Character {
        /// Slot flags of the character slots the item itself occupies (0
        /// when it is inside a container).
        slots: u32,
        /// The slot flag sets the prefab may go into.
        allowed: Vec<u32>,
    },
    /// In a submarine, not in any character's inventory.
    Sub {
        /// An attachable item that is attached.
        attached: bool,
        /// A wire with any connection.
        connected_wire: bool,
        /// Interactable for the player team.
        interactable: bool,
    },
}

/// What the rules need to know of one item.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemFacts {
    /// The entity.
    pub id: EntityId,
    /// Prefab identifier.
    pub item: String,
    /// Condition in percent of the maximum.
    pub condition_percent: f32,
    /// Flagged "disallow selling" (swapped-out prosthetics).
    pub disallow_selling: bool,
    /// Spawned in a non-player outpost or submarine.
    pub spawned_in_non_player: bool,
    /// Flagged "allow selling although spawned in the current outpost".
    pub allow_selling_spawned: bool,
    /// Containers above it, innermost first.
    pub containers: Vec<ContainerFacts>,
    /// Items inside it.
    pub contents: Vec<EntityId>,
    /// The item's container removes its contents on deconstruction.
    pub removes_contents_on_deconstruct: bool,
    /// Where it is.
    pub place: ItemPlace,
}

/// The sellable items of one prefab, in enumeration order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SellableGroup {
    /// Prefab identifier.
    pub item: String,
    /// The items.
    pub ids: Vec<EntityId>,
}

/// Rule 1 of §6.1 (removed items are not reported at all).
fn rule_one(f: &ItemFacts, content: &StoreContent) -> bool {
    !f.disallow_selling
        && content
            .item(&f.item)
            .is_some_and(|i| i.prices.can_be_sold())
}

/// The sellable item rule (§6.1). `own_outpost` = the loaded level is the
/// player's own outpost (Home & Harbor).
fn sellable(
    f: &ItemFacts,
    all: &HashMap<EntityId, &ItemFacts>,
    content: &StoreContent,
    is_sold: &dyn Fn(EntityId) -> bool,
    own_outpost: bool,
) -> bool {
    if !rule_one(f, content) {
        return false;
    }
    if f.spawned_in_non_player && !f.allow_selling_spawned && !own_outpost {
        return false;
    }
    let broken_ok = content
        .item(&f.item)
        .is_some_and(|i| i.prices.allow_selling_when_broken);
    if f.condition_percent < 90.0 && !broken_ok {
        return false;
    }
    if is_sold(f.id) {
        return false;
    }
    if f.containers
        .iter()
        .any(|c| !c.draws_inventory || !c.accessible)
    {
        return false;
    }
    if !f.contents.is_empty() {
        let unsellable_contents = f
            .contents
            .iter()
            .all(|c| all.get(c).is_none_or(|cf| !rule_one(cf, content)));
        let all_sold = f.contents.iter().all(|c| is_sold(*c));
        if !(unsellable_contents && f.removes_contents_on_deconstruct || all_sold) {
            return false;
        }
    }
    true
}

/// The items of a sell tab grouped per prefab (§6.2 with `from_sub` false,
/// §6.3 with it true), in enumeration order.
pub fn sellable_groups(
    items: &[ItemFacts],
    from_sub: bool,
    content: &StoreContent,
    is_sold: &dyn Fn(EntityId) -> bool,
    own_outpost: bool,
) -> Vec<SellableGroup> {
    let all: HashMap<EntityId, &ItemFacts> = items.iter().map(|f| (f.id, f)).collect();
    let mut out: Vec<SellableGroup> = Vec::new();
    for f in items {
        let place_ok = match (&f.place, from_sub) {
            (ItemPlace::Character { slots, allowed }, false) => {
                let worn = slots & EQUIPMENT_SLOTS != 0;
                let only_equipment = !allowed.is_empty()
                    && allowed
                        .iter()
                        .all(|a| *a & EQUIPMENT_SLOTS != 0 && *a & !EQUIPMENT_SLOTS == 0);
                (!worn || only_equipment) && !f.containers.iter().any(|c| c.in_equipment_slot)
            }
            (
                ItemPlace::Sub {
                    attached,
                    connected_wire,
                    interactable,
                },
                true,
            ) => {
                !attached
                    && !connected_wire
                    && *interactable
                    && f.containers.iter().all(|c| c.interactable && !c.dont_sell)
            }
            _ => false,
        };
        if !place_ok || !sellable(f, &all, content, is_sold, own_outpost) {
            continue;
        }
        match out.iter_mut().find(|g| id_eq(&g.item, &f.item)) {
            Some(g) => g.ids.push(f.id),
            None => out.push(SellableGroup {
                item: content
                    .item(&f.item)
                    .map_or_else(|| f.item.clone(), |i| i.identifier.clone()),
                ids: vec![f.id],
            }),
        }
    }
    out
}
