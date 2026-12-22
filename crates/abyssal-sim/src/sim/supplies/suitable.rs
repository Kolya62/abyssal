// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Spawning a number of items into suitable containers of a submarine (the
//! helper disembark perks use); no synced draws.
//!
//! Rules: docs/specs/initial-supplies.md §9.2.

use bevy_ecs::prelude::World;

use super::placement::{create, item_loaded};
use super::{SupplyLibrary, SupplySubs, gid};
use crate::EntityId;
use crate::sim::interaction::ItemInteract;
use crate::sim::inventory::{
    EcsFacts, Facts, InvId, Inventories, InventoryDefs, PutOptions, with_world_inventories,
};
use crate::sim::{EntityOrder, ItemRef, SubIndex};

/// A request of §9.2.
#[derive(Debug, Clone, PartialEq)]
pub struct SuitableSpawn {
    /// Item prefab identifier.
    pub identifier: String,
    /// How many.
    pub amount: i32,
    /// The submarine (its connected subs count too).
    pub sub: usize,
    /// Containers with this identifier or tag come first.
    pub priority_tag: Option<String>,
    /// Containers with this identifier or tag come last.
    pub fallback_tag: Option<String>,
    /// Deliver what does not fit as cargo (hook: the remainder is
    /// returned).
    pub spawn_in_crates: bool,
}

/// The containers of `subs` that suit an item prefab, the best first
/// (§9.2 steps 1–2): those with the priority tag, the preferred ones, those
/// with the fallback tag.
pub(crate) fn containers(
    world: &World,
    prefab: usize,
    subs: &[usize],
    priority_tag: &Option<String>,
    fallback_tag: &Option<String>,
) -> Vec<InvId> {
    let Some(def) = world.resource::<InventoryDefs>().0.get(prefab).cloned() else {
        return Vec::new();
    };
    let preferred = world.resource::<SupplyLibrary>().prefabs[prefab]
        .preferred
        .clone();
    // Step 1: candidates by kind; step 2: primary/secondary sorted by the
    // first element that names them.
    let mut priority: Vec<InvId> = Vec::new();
    let mut primary: Vec<(usize, InvId)> = Vec::new();
    let mut secondary: Vec<(usize, InvId)> = Vec::new();
    let mut fallback: Vec<InvId> = Vec::new();
    {
        let Some(f) = EcsFacts::new(world) else {
            return Vec::new();
        };
        let store = world.resource::<Inventories>();
        let lib = world.resource::<SupplyLibrary>();
        let names = |tag: &Option<String>, ident: &str, tags: &[String]| {
            tag.as_ref().is_some_and(|t| {
                t.eq_ignore_ascii_case(ident) || tags.iter().any(|x| x.eq_ignore_ascii_case(t))
            })
        };
        for &e in &world.resource::<EntityOrder>().items {
            if !world
                .get::<SubIndex>(e)
                .is_some_and(|s| subs.contains(&s.0))
            {
                continue;
            }
            if world
                .get::<ItemInteract>(e)
                .is_some_and(|i| i.non_interactable || i.non_player_team_interactable || i.hidden)
            {
                continue;
            }
            let Some(id) = gid(world, e) else { continue };
            let Some(p) = world
                .get::<ItemRef>(e)
                .and_then(|r| lib.prefabs.get(r.prefab))
            else {
                continue;
            };
            if p.machine || p.allow_stealing_contained_items {
                continue;
            }
            if store.owning_character_inventory(id).is_some() {
                continue;
            }
            let Some(&inv) = store.owned_by(id).first() else {
                continue;
            };
            if !store.prefab_can_be_contained(&def, inv) {
                continue;
            }
            let tags = f.tags(id);
            let ident = &p.identifier;
            if names(priority_tag, ident, tags) {
                priority.push(inv);
            } else if let Some(k) = preferred
                .iter()
                .position(|x| x.primary_matches(ident, tags))
            {
                primary.push((k, inv));
            } else if let Some(k) = preferred
                .iter()
                .position(|x| x.secondary_matches(ident, tags))
            {
                secondary.push((k, inv));
            } else if names(fallback_tag, ident, tags) {
                fallback.push(inv);
            }
        }
    }
    primary.sort_by_key(|(k, _)| *k);
    secondary.sort_by_key(|(k, _)| *k);
    priority
        .into_iter()
        .chain(primary.into_iter().map(|(_, i)| i))
        .chain(secondary.into_iter().map(|(_, i)| i))
        .chain(fallback)
        .collect()
}

/// Runs §9.2: returns the spawned items and the amount left for cargo
/// delivery (0 when crates are not allowed).
pub(super) fn spawn(world: &mut World, r: &SuitableSpawn) -> (Vec<EntityId>, i32) {
    let Some(prefab) = world
        .get_resource::<SupplyLibrary>()
        .and_then(|l| l.find(&r.identifier))
    else {
        tracing::error!(
            "spawn in suitable containers: item prefab \"{}\" not found",
            r.identifier
        );
        return (Vec::new(), 0);
    };
    let Some(def) = world.resource::<InventoryDefs>().0.get(prefab).cloned() else {
        return (Vec::new(), 0);
    };
    let subs = world
        .get_resource::<SupplySubs>()
        .map_or_else(|| vec![r.sub], |s| s.connected(r.sub));
    let order = containers(world, prefab, &subs, &r.priority_tag, &r.fallback_tag);
    if order.is_empty() {
        let left = if r.spawn_in_crates {
            r.amount.max(0)
        } else {
            0
        };
        return (Vec::new(), left);
    }
    // Step 4: allocation, then creation one by one.
    let mut remaining = r.amount.max(0);
    let mut allocation: Vec<(InvId, i32)> = Vec::new();
    {
        let f = EcsFacts::new(world);
        let store = world.resource::<Inventories>();
        for inv in order {
            if remaining <= 0 {
                break;
            }
            let n = f
                .as_ref()
                .map_or(0, |f| store.how_many_can_be_put(f, &def, inv))
                .min(remaining);
            if n > 0 {
                allocation.push((inv, n));
                remaining -= n;
            }
        }
    }
    let mut spawned = Vec::new();
    for (inv, n) in allocation {
        let Some(owner) = world
            .resource::<Inventories>()
            .get(inv)
            .and_then(crate::sim::inventory::Inventory::owner_item)
        else {
            continue;
        };
        let Some(oe) = super::entity(world, owner) else {
            continue;
        };
        let sub = world.get::<SubIndex>(oe).map(|s| s.0);
        let position = super::placement::item_world_position(world, oe);
        for _ in 0..n {
            let Some(e) = create(world, prefab, sub, position) else {
                continue;
            };
            let Some(id) = gid(world, e) else { continue };
            let put = with_world_inventories(world, |s, f| {
                s.put_auto(f, id, inv, None, None, PutOptions::default())
            })
            .unwrap_or(false);
            if !put {
                super::placement::make_loose(world, id);
            }
            // Cargo "item spawned" notification and server spawn event:
            // hooks.
            item_loaded(world, id);
            spawned.push(id);
        }
    }
    let left = if r.spawn_in_crates { remaining } else { 0 };
    (spawned, left)
}
