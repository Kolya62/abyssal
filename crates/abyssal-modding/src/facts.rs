// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What mods of every language ask about the world.

use abyssal_content::afflictions::AfflictionPrefab;
use abyssal_content::prefabs::ItemPrefab;
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::Character;
use abyssal_sim::sim::characters::health::{AfflictionRegistry, Healths};
use abyssal_sim::sim::components::ItemRef;
use abyssal_sim::sim::inventory::Inventories;
use abyssal_sim::sim::items::RuntimePrefabs;
use abyssal_sim::sim::{EntityIndex, info, scripting};
use bevy_ecs::prelude::{Entity, World};

/// Whether this is a character.
pub(crate) fn is_character(world: &World, e: Entity) -> bool {
    world.get::<Character>(e).is_some()
}

/// The name players read, or the species of who has none.
pub(crate) fn character_name(world: &World, e: Entity) -> String {
    let species = || world.get::<Character>(e).map(|c| c.species.clone());
    { info::info_of(world, e).map(|i| i.display_name().to_owned()) }
        .or_else(species)
        .unwrap_or_default()
}

/// The prefab of an item.
pub(crate) fn item_prefab(world: &World, e: Entity) -> Option<&ItemPrefab> {
    let index = world.get::<ItemRef>(e)?.prefab;
    Some(&**world.get_resource::<RuntimePrefabs>()?.0.get(index)?)
}

/// The place of an item prefab among all.
pub(crate) fn item_prefab_named(world: &World, identifier: &str) -> Option<usize> {
    let prefabs = &world.get_resource::<RuntimePrefabs>()?.0;
    { prefabs.iter() }.position(|p| p.identifier.eq_ignore_ascii_case(identifier))
}

/// The place of an affliction prefab among all.
pub(crate) fn affliction_named(world: &World, identifier: &str) -> Option<usize> {
    let prefabs = &world.get_resource::<AfflictionRegistry>()?.0.prefabs;
    { prefabs.iter() }.position(|p| p.identifier.eq_ignore_ascii_case(identifier))
}

pub(crate) fn affliction_prefab(world: &World, i: usize) -> Option<&AfflictionPrefab> {
    world.get_resource::<AfflictionRegistry>()?.0.prefabs.get(i)
}

/// The afflictions of a character: the number of each, its prefab and its strength.
pub(crate) fn afflictions(world: &World, e: Entity) -> Vec<(u64, usize, f32)> {
    let health = world
        .get::<Character>(e)
        .and_then(|c| world.get_resource::<Healths>()?.0.get(&c.id));
    { health.into_iter().flat_map(|h| h.afflictions()) }
        .map(|(a, _)| (a.id, a.prefab, a.strength))
        .collect()
}

pub(crate) fn entity_of(world: &World, id: EntityId) -> Option<Entity> {
    { world.get_resource::<EntityIndex>()? }.get(id)
}

/// What is in the inventories of a character or an item.
pub(crate) fn items_in(world: &World, owner: EntityId) -> Vec<Entity> {
    let Some(inventories) = world.get_resource::<Inventories>() else {
        return Vec::new();
    };
    { inventories.owned_by(owner).iter() }
        .filter_map(|id| inventories.get(*id))
        .flat_map(|inventory| inventory.all_items())
        .filter_map(|item| entity_of(world, item))
        .collect()
}

/// The components of an item by their places.
pub(crate) fn components(world: &World, item: Entity) -> Vec<u16> {
    (0..scripting::component_count(world, item))
        .filter_map(|k| u16::try_from(k).ok())
        .collect()
}
