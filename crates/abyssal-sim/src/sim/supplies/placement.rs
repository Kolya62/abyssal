// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The placement pass: shuffled container pool, prefab lists, skip and
//! probability draws, amounts, full and fit rules, quality, taken items.
//!
//! Rules: docs/specs/initial-supplies.md §7 (pass), §8.1 (draw sequence).

use abyssal_core::random::{range_i32, shuffle, value, weighted_index};
use bevy_ecs::prelude::{Entity, World};

use super::{PassContext, PlacedOrigin, SubType, SupplyLibrary, SupplySubs, entity, gid};
use crate::EntityId;
use crate::sim::info::{InfoLibrary, SyncedRng};
use crate::sim::interaction::ItemInteract;
use crate::sim::inventory::{
    InvId, Inventories, InventoryDefs, PutOptions, with_world_inventories,
};
use crate::sim::weapons::{SpawnQueue, spawn};
use crate::sim::{EntityOrder, GameId, ItemCondition, ItemRef, LocalRect, SubIndex};

/// One container component in the pool: the container item and its
/// inventory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PoolEntry {
    item: EntityId,
    inv: InvId,
}

/// The quality weights of §7.6 for qualities 0…3 at `d` (0…1).
pub fn quality_weights(d: f32) -> [f32; 4] {
    // Matches original behaviour: Lerp(0, 1, x) of these terms.
    [1.0, d, (d - 0.15).max(0.0), (d - 0.35).max(0.0)]
}

/// Draws a synced `Range(0, 1)` / `Value()`.
fn synced_value(world: &mut World) -> f32 {
    value(&mut world.resource_mut::<SyncedRng>().0)
}

/// One placement pass (§7). `regenerate` = (container item, inventory) of
/// §9.1. Returns the spawned items in creation order.
pub(super) fn pass(
    world: &mut World,
    subs: &[usize],
    regenerate: Option<(EntityId, InvId)>,
    skip_probability: f32,
    ctx: &PassContext<'_>,
) -> Vec<EntityId> {
    if !world.contains_resource::<SupplyLibrary>()
        || !world.contains_resource::<Inventories>()
        || !world.contains_resource::<SyncedRng>()
    {
        return Vec::new();
    }
    // §7.1: the pool.
    let mut pool: Vec<PoolEntry> = match regenerate {
        Some((item, inv)) => vec![PoolEntry { item, inv }],
        None => {
            let mut pool = initial_pool(world, subs);
            shuffle(&mut world.resource_mut::<SyncedRng>().0, &mut pool);
            pool
        }
    };
    let mut spawned: Vec<EntityId> = Vec::new();
    // §7.3: container-first, then single, each shuffled.
    let (first, single) = {
        let lib = world.resource::<SupplyLibrary>();
        (lib.container_first.clone(), lib.single.clone())
    };
    for mut list in [first, single] {
        shuffle(&mut world.resource_mut::<SyncedRng>().0, &mut list);
        for prefab in list {
            one_prefab(
                world,
                prefab,
                skip_probability,
                ctx,
                &mut pool,
                &mut spawned,
            );
        }
    }
    finish(world, ctx, spawned)
}

/// Pool containers in global item list order (§7.1).
fn initial_pool(world: &World, subs: &[usize]) -> Vec<PoolEntry> {
    let store = world.resource::<Inventories>();
    let mut pool = Vec::new();
    for &e in &world.resource::<EntityOrder>().items {
        let Some(id) = gid(world, e) else { continue };
        if !world
            .get::<SubIndex>(e)
            .is_some_and(|s| subs.contains(&s.0))
        {
            continue;
        }
        if store.owning_character_inventory(id).is_some() {
            continue;
        }
        if world
            .get::<ItemInteract>(e)
            .is_some_and(|i| i.non_interactable)
        {
            continue;
        }
        for &inv in store.owned_by(id) {
            if store.is_container(inv) {
                pool.push(PoolEntry { item: id, inv });
            }
        }
    }
    pool
}

/// §7.4 for one prefab.
fn one_prefab(
    world: &mut World,
    prefab: usize,
    skip_probability: f32,
    ctx: &PassContext<'_>,
    pool: &mut Vec<PoolEntry>,
    spawned: &mut Vec<EntityId>,
) {
    let draw = synced_value(world);
    if draw < skip_probability {
        return;
    }
    let elements = world.resource::<SupplyLibrary>().prefabs[prefab]
        .preferred
        .clone();
    for element in elements.iter() {
        if ctx.filtered(element) {
            continue;
        }
        let mut valid = matching(world, pool, &element.primary);
        if valid.is_empty() {
            valid = matching(world, pool, &element.secondary);
        }
        for c in valid {
            one_container(world, prefab, element, c, ctx, pool, spawned);
        }
    }
}

/// Pool containers in pool order, de-duplicated, with `autofill`, whose
/// item's identifier or current tags are in `list` (§7.4 step 2.1, §6.3).
fn matching(world: &World, pool: &[PoolEntry], list: &[String]) -> Vec<PoolEntry> {
    if list.is_empty() {
        return Vec::new();
    }
    let store = world.resource::<Inventories>();
    let Some(f) = crate::sim::inventory::EcsFacts::new(world) else {
        return Vec::new();
    };
    use crate::sim::inventory::Facts;
    let mut out: Vec<PoolEntry> = Vec::new();
    for &c in pool {
        if out.iter().any(|o| o.inv == c.inv) {
            continue;
        }
        let autofill = store
            .get(c.inv)
            .and_then(crate::sim::inventory::Inventory::container)
            .is_some_and(|s| s.autofill);
        if !autofill {
            continue;
        }
        let Some(def) = f.def(c.item) else { continue };
        if abyssal_content::prefabs::preferred::PreferredContainer::list_matches(
            list,
            &def.identifier,
            f.tags(c.item),
        ) {
            out.push(c);
        }
    }
    out
}

/// §7.5 for one container.
fn one_container(
    world: &mut World,
    prefab: usize,
    element: &abyssal_content::prefabs::preferred::PreferredContainer,
    c: PoolEntry,
    ctx: &PassContext<'_>,
    pool: &mut Vec<PoolEntry>,
    spawned: &mut Vec<EntityId>,
) {
    let draw = synced_value(world);
    if draw > element.spawn_probability {
        return;
    }
    let Some(ce) = entity(world, c.item) else {
        return;
    };
    let sub = world.get::<SubIndex>(ce).map(|s| s.0);
    let sub_info = sub.and_then(|s| world.resource::<SupplySubs>().0.get(s).cloned());
    let explosive = world.resource::<SupplyLibrary>().prefabs[prefab]
        .tags
        .iter()
        .any(|t| t.eq_ignore_ascii_case("explodesinwater"));
    if explosive && sub_info.as_ref().is_some_and(|s| s.wreck_ai) {
        return;
    }
    let count = if element.amount != 0 {
        element.amount
    } else {
        range_i32(
            &mut world.resource_mut::<SyncedRng>().0,
            element.min_amount,
            element.max_amount.wrapping_add(1),
        )
    };
    let Some(def) = world.resource::<InventoryDefs>().0.get(prefab).cloned() else {
        return;
    };
    for _ in 0..capped(count, &def.identifier) {
        // Step 4.1: full with stacks → out of the pool for good.
        let full = with_facts(world, |s, f| s.is_full_with_stacks(f, c.inv)).unwrap_or(true);
        if full {
            pool.retain(|p| p.inv != c.inv);
            return;
        }
        // Step 4.2: quality of an existing item of this prefab, else drawn.
        let existing =
            with_facts(world, |s, f| s.first_quality_of(f, c.inv, &def.identifier)).flatten();
        let quality = match existing {
            Some(q) => q,
            None => spawned_quality(world, sub, sub_info.as_ref(), ctx),
        };
        // Step 4.3: fit with that quality.
        let fits = with_facts(world, |s, f| {
            s.prefab_fits_quality(f, &def, c.inv, Some(quality))
        })
        .unwrap_or(false);
        if !fits {
            return;
        }
        // Step 4.4: create.
        let position = item_world_position(world, ce);
        let Some(e) = create(world, prefab, sub, position) else {
            return;
        };
        let Some(id) = gid(world, e) else { return };
        let origin = origin_for(world, ce, sub, sub_info.as_ref());
        world.entity_mut(e).insert(origin);
        set_quality(world, e, prefab, quality);
        // Wi-Fi components take the container's submarine team: hook (the
        // signal bus has no runtime Wi-Fi items yet).
        // Step 4.5: put (insertion effects run); a refused put leaves the
        // item loose but it is still part of the result.
        let put = with_world_inventories(world, |s, f| {
            s.put_auto(f, id, c.inv, None, None, PutOptions::default())
        })
        .unwrap_or(false);
        if !put {
            make_loose(world, id);
        }
        spawned.push(id);
        // Step 4.6: the new item's containers join the pool.
        let store = world.resource::<Inventories>();
        for &inv in store.owned_by(id) {
            if store.is_container(inv) {
                pool.push(PoolEntry { item: id, inv });
            }
        }
    }
}

/// Upper bound of items created per element and container (or per start
/// item entry). Containers end the loop when full, but an amount from a
/// broken mod with items that never fit (each left loose) would otherwise
/// create items until the id space runs out and stall the round start.
pub(super) const MAX_PER_ENTRY: i32 = 1024;

/// `count` limited to [`MAX_PER_ENTRY`] (Abyssal guard, reported).
pub(super) fn capped(count: i32, identifier: &str) -> i32 {
    if count > MAX_PER_ENTRY {
        tracing::warn!("supplies: amount {count} of \"{identifier}\" capped at {MAX_PER_ENTRY}");
    }
    count.clamp(0, MAX_PER_ENTRY)
}

/// Runs a read-only inventory probe with the world's facts.
fn with_facts<R>(
    world: &World,
    op: impl FnOnce(&Inventories, &crate::sim::inventory::EcsFacts<'_>) -> R,
) -> Option<R> {
    let store = world.get_resource::<Inventories>()?;
    let f = crate::sim::inventory::EcsFacts::new(world)?;
    Some(op(store, &f))
}

/// §7.6: the quality of a spawned item (may draw once).
fn spawned_quality(
    world: &mut World,
    sub: Option<usize>,
    info: Option<&super::SupplySub>,
    ctx: &PassContext<'_>,
) -> i32 {
    let (Some(_), Some(info), Some(level)) = (sub, info, ctx.level) else {
        return 0;
    };
    if info.sub_type == SubType::Player {
        return 0;
    }
    let d = if level.outpost_level && level.friendly_outpost {
        0.0
    } else {
        (level.difficulty / 100.0).clamp(0.0, (level.biome_max_difficulty / 100.0).max(0.0))
    };
    let weights = quality_weights(d);
    weighted_index(&mut world.resource_mut::<SyncedRng>().0, &weights).unwrap_or(0) as i32
}

/// World position of an item's rect centre.
pub(super) fn item_world_position(world: &World, e: Entity) -> [f32; 2] {
    let local = world
        .get::<LocalRect>(e)
        .map(|r| r.0.center())
        .unwrap_or([0.0; 2]);
    let origin = world
        .get::<SubIndex>(e)
        .map_or([0.0; 2], |s| crate::sim::weapons::sub_origin(world, s.0));
    [origin[0] + local[0], origin[1] + local[1]]
}

/// Creates an item without its "item loaded" step, drawing its wearable
/// variants from the synced stream (`game-loop.md` §8.2: one
/// `Range(1, variants + 1)` per wearable component).
pub(crate) fn create(
    world: &mut World,
    prefab: usize,
    sub: Option<usize>,
    position: [f32; 2],
) -> Option<Entity> {
    let e = spawn::create_item(world, prefab, sub, position)?;
    let variants: Vec<i32> = world
        .get_resource::<InfoLibrary>()
        .and_then(|l| l.wearables.get(prefab))
        .map(|w| w.iter().map(|w| w.variants).collect())
        .unwrap_or_default();
    for v in variants {
        let _variant = range_i32(&mut world.resource_mut::<SyncedRng>().0, 1, v + 1);
    }
    Some(e)
}

/// Sets a spawned item's quality (§7.5 step 4.4): ignored without a
/// quality component; the max condition includes the quality bonus
/// (`repair.md` §1.1) and the item stays at full condition.
pub(crate) fn set_quality(world: &mut World, e: Entity, prefab: usize, quality: i32) {
    let (has, bonus) = {
        let p = &world.resource::<SupplyLibrary>().prefabs[prefab];
        (p.has_quality, p.quality_condition)
    };
    if !has {
        return;
    }
    let quality = quality.clamp(0, 3);
    world
        .entity_mut(e)
        .insert(crate::sim::fabricators::run::ItemQuality(quality));
    if let Some(mut c) = world.get_mut::<ItemCondition>(e) {
        c.max *= 1.0 + bonus * quality as f32;
        c.value = c.max;
    }
}

/// Where an item came from: its own record, or that of an outpost's own
/// item (§7.5 step 4.4).
fn origin_of(world: &World, item: Entity) -> Option<PlacedOrigin> {
    let own = world.get::<PlacedOrigin>(item).copied();
    own.or_else(|| {
        let outposts = world.get_resource::<super::OutpostItems>()?;
        let id = world.get::<GameId>(item)?.0;
        let sub = world.get::<SubIndex>(item)?.0;
        let outpost = outposts.0.iter().find(|o| o.sub == sub)?;
        Some(PlacedOrigin {
            spawned_in_non_player: true,
            allow_stealing: outpost.allow_stealing,
            module_index: outpost.modules.get(&id).map_or(-1, |m| *m as i32),
            container_index: -1,
        })
    })
}

/// The flags a placed item copies from its container item (§7.5 step 4.4).
fn origin_for(
    world: &World,
    container: Entity,
    sub: Option<usize>,
    info: Option<&super::SupplySub>,
) -> PlacedOrigin {
    let parent = origin_of(world, container);
    let module_index = parent.map_or(-1, |p| p.module_index);
    let non_player = info.is_some_and(|s| s.sub_type != SubType::Player);
    let prefab_flag = world
        .get::<ItemRef>(container)
        .map(|r| r.prefab)
        .and_then(|p| world.resource::<SupplyLibrary>().prefabs.get(p))
        .is_some_and(|p| p.allow_stealing_contained_items);
    let container_index = {
        let module_of = |e: Entity| origin_of(world, e).map_or(-1, |p| p.module_index);
        world
            .resource::<EntityOrder>()
            .items
            .iter()
            .filter(|&&e| {
                world.get::<SubIndex>(e).map(|s| s.0) == sub && module_of(e) == module_index
            })
            .position(|&e| e == container)
            .map_or(-1, |i| i as i32)
    };
    PlacedOrigin {
        spawned_in_non_player: parent.map_or(non_player, |p| p.spawned_in_non_player || non_player),
        allow_stealing: parent.is_some_and(|p| p.allow_stealing) || prefab_flag,
        module_index,
        container_index,
    }
}

/// Gives an item that ended up in no inventory its free body.
pub(super) fn make_loose(world: &mut World, id: EntityId) {
    crate::sim::item_bodies::ensure_body(world, id, None, 0.0);
}

/// The "item loaded" step of a created item: its `spawnwithid` contents
/// are queued on the entity spawner (IC §9; server spawn events: hook).
pub(crate) fn item_loaded(world: &mut World, id: EntityId) {
    let requests = crate::sim::inventory::item_loaded_spawns(world, id);
    if requests.is_empty() || !world.contains_resource::<SpawnQueue>() {
        return;
    }
    let lib = world.resource::<SupplyLibrary>();
    let queued: Vec<spawn::SpawnRequest> = requests
        .into_iter()
        .filter_map(|(container, index, identifier)| {
            Some(spawn::SpawnRequest {
                prefab: lib.find(&identifier)?,
                place: spawn::Place::Container(container, index),
                condition: spawn::Condition::Fraction(1.0),
                user: None,
                launch: None,
                if_full: false,
            })
        })
        .collect();
    world.resource_mut::<SpawnQueue>().spawns.extend(queued);
}

/// §7.7: taken items, then the "item loaded" step of what remains.
fn finish(world: &mut World, ctx: &PassContext<'_>, mut spawned: Vec<EntityId>) -> Vec<EntityId> {
    if let Some(level) = ctx.level
        && level.outpost_level
        && let Some(taken) = &level.taken_items
    {
        for record in taken {
            let Some(k) = spawned
                .iter()
                .position(|&id| matches_taken(world, id, record))
            else {
                continue;
            };
            let item = spawned[k];
            let contents: Vec<EntityId> = {
                let store = world.resource::<Inventories>();
                store
                    .owned_by(item)
                    .iter()
                    .filter_map(|&inv| store.get(inv))
                    .flat_map(crate::sim::inventory::Inventory::all_items)
                    .collect()
            };
            for id in std::iter::once(item).chain(contents) {
                spawned.retain(|&x| x != id);
                if let Some(e) = entity(world, id) {
                    spawn::remove_item(world, e);
                }
            }
        }
    }
    for &id in &spawned {
        // Server: entity spawn event (hook, §10).
        item_loaded(world, id);
    }
    spawned
}

/// A spawned item matches a taken-item record (§7.7).
fn matches_taken(world: &World, id: EntityId, record: &super::TakenItem) -> bool {
    let Some(e) = entity(world, id) else {
        return false;
    };
    let Some(origin) = world.get::<PlacedOrigin>(e) else {
        return false;
    };
    let identifier_ok = world
        .get::<ItemRef>(e)
        .and_then(|r| world.resource::<SupplyLibrary>().prefabs.get(r.prefab))
        .is_some_and(|p| p.identifier.eq_ignore_ascii_case(&record.identifier));
    if !identifier_ok || origin.module_index != record.module_index {
        return false;
    }
    if origin.container_index != 0 {
        origin.container_index == record.container_index
    } else {
        id.0 == record.original_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_weights_at_difficulties() {
        assert_eq!(quality_weights(0.0), [1.0, 0.0, 0.0, 0.0]);
        let w = quality_weights(0.2);
        assert_eq!(w[0..2], [1.0, 0.2]);
        assert!((w[2] - 0.05).abs() < 1e-6 && w[3] == 0.0);
        let w = quality_weights(0.5);
        assert!((w[2] - 0.35).abs() < 1e-6 && (w[3] - 0.15).abs() < 1e-6);
        let w = quality_weights(1.0);
        assert!((w[2] - 0.85).abs() < 1e-6 && (w[3] - 0.65).abs() < 1e-6);
    }
}
