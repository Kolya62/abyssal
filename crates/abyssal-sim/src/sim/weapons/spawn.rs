// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Creating and removing items at runtime: the generic spawner weapons
//! need (rounds from ammo boxes, shrapnel, debug equipment) and the
//! removal of used rounds.
//!
//! Rules: ids follow `submarine-format.md` §4.4 (an entity created after
//! loading takes the first free id from 1); item spawns of status effects
//! follow `status-effects.md` §10.1 for the positions weapons use
//! (`ThisInventory`, `SameInventory`, `ContainedInventory`, `This`,
//! `Target`); removal frees the id and drops the item's contents
//! (`inventory.md` §10.4). A new item gets everything a loaded one has
//! that the simulation models at runtime: condition, interaction data,
//! effects, inventories, weapon state, placement. Items spawned loose in a
//! submarine get a free body in the physics scene
//! ([`crate::sim::item_bodies`]); launched projectiles get bodies owned by
//! [`super::OwnBody`].

use std::sync::Arc;

use abyssal_content::status_effects::{ActionType, SpawnPosition};
use abyssal_core::random::{range_f32, vector};
use bevy_ecs::prelude::{Entity, World};

use super::{SpawnQueue, SpreadCounter, Weapon, WeaponBodies, WeaponLibrary, entity_of, gid};
use crate::sim::effects::{ApplyArgs, EffectHook, EffectLibrary, ItemFx, Target};
use crate::sim::interaction::ItemInteract;
use crate::sim::interaction::data::InteractionDefs;
use crate::sim::inventory::{
    Inventories, InventoryDefs, Placement, Placements, PutOptions, with_world_inventories,
};
use crate::sim::walls::Ids;
use crate::sim::{
    EntityIndex, EntityOrder, GameId, ItemCondition, ItemRef, LocalRect, Physics, SubIndex,
    Unsynced,
};
use crate::{EntityId, Rect};

/// Where a spawned item goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// Into a character's inventory (automatic slot).
    Character(EntityId),
    /// Into the `index`-th container of an item.
    Container(EntityId, usize),
    /// Into an inventory directly.
    Inventory(crate::sim::inventory::InvId),
    /// Loose at a world point (px) in submarine `sub`'s frame.
    World {
        /// World position.
        position: [f32; 2],
        /// The submarine whose frame the rect uses.
        sub: Option<usize>,
    },
}

/// A spawn requested by a status effect, run in the spawn queue stage.
#[derive(Debug, Clone)]
pub struct SpawnRequest {
    /// Prefab index.
    pub prefab: usize,
    /// Where.
    pub place: Place,
    /// Condition fraction of the max condition (0…1), or an absolute
    /// condition when inherited.
    pub condition: Condition,
    /// The effect's user (every effect of the new item gets it).
    pub user: Option<EntityId>,
    /// Launch as a projectile from the position with this angle (rad).
    pub launch: Option<f32>,
    /// Spawn even when the inventory is full (dropped at the position).
    pub if_full: bool,
}

/// Condition of a spawned item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Condition {
    /// Fraction of its max condition.
    Fraction(f32),
    /// An absolute value (inherited from the parent).
    Absolute(f32),
}

/// Creates an item of `prefab` without placing it: id, rect (centred at
/// `position` in submarine `sub`'s frame), condition, interaction data,
/// effects, inventories and weapon state. OnSpawn effects run. `None`
/// when no id is free or the prefab is unknown.
pub fn create_item(
    world: &mut World,
    prefab: usize,
    sub: Option<usize>,
    position: [f32; 2],
) -> Option<Entity> {
    let facts = world
        .get_resource::<WeaponLibrary>()?
        .facts
        .get(prefab)?
        .clone();
    let inv_def = world
        .get_resource::<InventoryDefs>()?
        .0
        .get(prefab)?
        .clone();
    let interact = world
        .get_resource::<InteractionDefs>()?
        .0
        .get(prefab)?
        .clone();
    let id = world.resource_mut::<Ids>().0.take_first_free(1).ok()?;
    let origin = sub.map_or([0.0; 2], |s| super::sub_origin(world, s));
    let w = (facts.size[0] * facts.scale).round().max(1.0) as i32;
    let h = (facts.size[1] * facts.scale).round().max(1.0) as i32;
    let local = [position[0] - origin[0], position[1] - origin[1]];
    let rect = Rect {
        x: (local[0] - w as f32 / 2.0).round() as i32,
        y: (local[1] + h as f32 / 2.0).round() as i32,
        w,
        h,
    };
    let max = facts.durability.health;
    let mut spawned = world.spawn((
        GameId(id),
        LocalRect(rect),
        ItemRef { prefab },
        ItemCondition { value: max, max },
        ItemInteract {
            prefab,
            components: interact.components.clone(),
            def: Arc::clone(&interact),
            scale: facts.scale,
            flipped: [false; 2],
            hidden: false,
            non_interactable: false,
            non_player_team_interactable: false,
            display_side_by_side: false,
            links: Vec::new(),
            attached: false,
            controllers: Vec::new(),
            barrel: None,
        },
    ));
    if let Some(s) = sub {
        spawned.insert(SubIndex(s));
    }
    let e = spawned.id();
    if let Some(Some(fx)) = world
        .get_resource::<EffectLibrary>()
        .map(|l| l.items.get(prefab).cloned().flatten())
    {
        world.entity_mut(e).insert(ItemFx {
            effects: fx,
            intact: true,
        });
    }
    let weapons = world
        .get_resource::<WeaponLibrary>()
        .and_then(|l| l.weapons(prefab).cloned());
    if let Some(defs) = weapons {
        let w = {
            let mut counter = world.resource_mut::<SpreadCounter>();
            Weapon::new(prefab, defs, &mut counter)
        };
        world.entity_mut(e).insert(w);
    }
    world.resource_mut::<EntityOrder>().items.push(e);
    world.resource_mut::<EntityIndex>().0.insert(id, e);
    world.resource_mut::<Placements>().0.insert(
        id,
        Placement {
            scale: facts.scale,
            flipped: [false; 2],
            rotation: 0.0,
            tags: facts.tags.clone(),
        },
    );
    if let Some(mut store) = world.get_resource_mut::<Inventories>() {
        for (index, c) in inv_def.containers.iter().enumerate() {
            store.create_container(id, index, c, &[], 0);
        }
        store.revision += 1;
    }
    // Connections, signal components and wire state (`wiring.md` §7,
    // `circuit-box.md` §5.1).
    // Power net, item-loop parts, repair state: what a loaded item has.
    crate::sim::items::register_runtime(world, e, prefab);
    crate::sim::wiring::register_created(world, e, prefab);
    if world
        .get::<ItemFx>(e)
        .is_some_and(|f| f.effects.mask.contains(ActionType::OnSpawn))
    {
        crate::sim::effects::apply_item_effects(
            world,
            e,
            ActionType::OnSpawn,
            &ApplyArgs::new(1.0),
        );
    }
    Some(e)
}

/// Creates an item and places it; the item is removed again when the place
/// cannot take it (except world places).
pub fn spawn_item(world: &mut World, prefab: usize, place: Place) -> Option<Entity> {
    let (sub, position) = match place {
        Place::World { position, sub } => (sub, position),
        _ => (None, [0.0; 2]),
    };
    let e = create_item(world, prefab, sub, position)?;
    let id = gid(world, e)?;
    let placed = match place {
        Place::World { .. } => true,
        Place::Character(c) => with_world_inventories(world, |s, f| {
            let Some(inv) = s.character_inventory(c) else {
                return false;
            };
            s.put_auto(f, id, inv, None, None, PutOptions::default())
        })
        .unwrap_or(false),
        Place::Container(item, index) => with_world_inventories(world, |s, f| {
            let Some(&inv) = s.owned_by(item).get(index) else {
                return false;
            };
            s.put_auto(f, id, inv, None, None, PutOptions::default())
        })
        .unwrap_or(false),
        Place::Inventory(inv) => with_world_inventories(world, |s, f| {
            s.put_auto(f, id, inv, None, None, PutOptions::default())
        })
        .unwrap_or(false),
    };
    if !placed {
        remove_item(world, e);
        return None;
    }
    if let Place::World { position, sub } = place {
        // A loose item gets its free body in the submarine it is in
        // (`physics.md` §3.2 at runtime, `item_bodies`).
        let sub = sub.or_else(|| {
            let h = crate::sim::effects::target::hull_at(world, position)?;
            world
                .get_resource::<crate::sim::effects::target::HullRects>()?
                .0
                .iter()
                .find(|r| r.entity == h)
                .map(|r| r.sub)
        });
        if let Some(s) = sub {
            world.entity_mut(e).insert(SubIndex(s));
            crate::sim::item_bodies::ensure_body(world, id, None, 0.0);
        }
    }
    Some(e)
}

/// Removes an item from the game: its inventory slot, its contents
/// (dropped), its bodies, its id.
pub fn remove_item(world: &mut World, e: Entity) {
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    if world.get::<ItemRef>(e).is_none() {
        return;
    }
    with_world_inventories(world, |s, f| {
        s.remove_from_world(f, id);
    });
    crate::sim::item_bodies::remove_body(world, id);
    // A removed item leaves the power net (its devices stop, its wires
    // come loose).
    if let Some(mut net) = world.get_resource_mut::<crate::sim::power::PowerNet>()
        && net.item_index(id).is_some()
    {
        net.detach_item(id);
        net.forget_item(id);
    }
    if let Some(w) = world.get::<Weapon>(e).cloned() {
        if let Some(b) = w.body {
            destroy_body(world, b.handle);
        }
        if let Some(p) = w.projectile
            && let Some(st) = p.stick
        {
            projectile::unstick_joint(world, st.joint);
        }
    }
    world
        .resource_mut::<EntityOrder>()
        .items
        .retain(|&x| x != e);
    world.resource_mut::<EntityIndex>().0.remove(&id);
    world.resource_mut::<Placements>().0.remove(&id);
    if let Some(mut poses) = world.get_resource_mut::<crate::sim::inventory::ContainedPoses>() {
        poses.0.remove(&id);
    }
    world.resource_mut::<Ids>().0.free(id);
    if let Some(mut q) = world.get_resource_mut::<SpawnQueue>() {
        q.removals.retain(|(x, _)| *x != e);
    }
    world.despawn(e);
}

use super::projectile;

/// Destroys a body this module owns.
pub(crate) fn destroy_body(world: &mut World, handle: abyssal_physics::BodyHandle) {
    world.resource_mut::<WeaponBodies>().0.remove(&handle);
    if let Some(mut physics) = world.get_resource_mut::<Physics>()
        && let Err(e) = physics
            .0
            .solver_mut()
            .destroy_body(handle, &mut abyssal_physics::NoListener)
    {
        tracing::warn!("weapon body removal failed: {e}");
    }
}

/// Queues a `<SpawnItem>` entry of an effect (§10.1).
pub(crate) fn queue_effect_spawn(
    world: &mut World,
    hook: &EffectHook,
    entry: usize,
    count: i32,
    target: Option<Target>,
) {
    let Some(s) = hook.effect.spawn_items.get(entry).cloned() else {
        return;
    };
    let Some(prefab) = world
        .resource::<WeaponLibrary>()
        .by_identifier
        .get(&s.identifier.to_lowercase())
        .copied()
    else {
        crate::sim::effects::report(
            world,
            format!("spawn item: item prefab \"{}\" not found", s.identifier),
        );
        return;
    };
    let entity = hook.entity;
    let entity_id = entity.and_then(|e| gid(world, e));
    let parent_condition = entity
        .and_then(|e| world.get::<ItemCondition>(e))
        .map(|c| c.value);
    let condition = match (s.inherit_condition, parent_condition) {
        (true, Some(c)) => Condition::Absolute(c * s.condition),
        _ => Condition::Fraction(s.condition),
    };
    let inv_place = |world: &World| -> Option<Place> {
        let id = entity_id?;
        let store = world.get_resource::<Inventories>()?;
        match s.position {
            SpawnPosition::ThisInventory => {
                if let Some(inv) = store.character_inventory(id) {
                    return Some(Place::Inventory(inv));
                }
                store.owned_by(id).first().map(|&inv| Place::Inventory(inv))
            }
            SpawnPosition::SameInventory => store
                .character_inventory(id)
                .or_else(|| store.parent(id))
                .map(Place::Inventory),
            SpawnPosition::ContainedInventory => {
                let own = store
                    .character_inventory(id)
                    .or_else(|| store.owned_by(id).first().copied())?;
                let first = store.get(own)?.all_items().into_iter().next()?;
                store
                    .owned_by(first)
                    .first()
                    .map(|&inv| Place::Inventory(inv))
            }
            _ => None,
        }
    };
    let sub = entity.and_then(|e| world.get::<SubIndex>(e)).map(|s| s.0);
    for _ in 0..count.max(0) {
        let place = match s.position {
            SpawnPosition::This | SpawnPosition::Target => {
                let p = match target {
                    Some(t) => {
                        crate::sim::effects::target_position(world, t).unwrap_or(hook.position)
                    }
                    None => hook.position,
                };
                let offset = if s.spread > 0.0 {
                    let mut rng = world.resource_mut::<Unsynced>();
                    vector(&mut rng.0, s.spread)
                } else {
                    [0.0; 2]
                };
                Place::World {
                    position: [p[0] + offset[0], p[1] + offset[1]],
                    sub,
                }
            }
            _ => match inv_place(world) {
                Some(p) => p,
                None if s.spawn_if_not_in_inventory || s.spawn_if_cant_be_contained => {
                    Place::World {
                        position: hook.position,
                        sub,
                    }
                }
                None => continue,
            },
        };
        // Launch angle for projectiles spawned in the world (§10.1): the
        // rotation, the user's facing and the aim spread.
        let launch = matches!(place, Place::World { .. }).then(|| {
            let spread = if s.aim_spread != 0.0 {
                let mut rng = world.resource_mut::<Unsynced>();
                range_f32(&mut rng.0, -s.aim_spread, s.aim_spread)
            } else {
                0.0
            };
            let base = match s.rotation_type {
                abyssal_content::status_effects::SpawnRotation::This => entity
                    .and_then(|e| world.get::<Weapon>(e))
                    .and_then(|w| {
                        let b = w.body?;
                        world
                            .get_resource::<Physics>()?
                            .0
                            .solver()
                            .body(b.handle)
                            .map(|b| b.angle())
                    })
                    .unwrap_or(0.0),
                _ => 0.0,
            };
            base + (s.rotation + spread).to_radians()
        });
        world
            .resource_mut::<SpawnQueue>()
            .spawns
            .push(SpawnRequest {
                prefab,
                place,
                condition,
                user: hook.user,
                launch,
                if_full: s.spawn_if_inventory_full,
            });
    }
}

/// Runs a queued spawn (`TickSet::SpawnQueue`).
pub(crate) fn spawn_requested(world: &mut World, r: &SpawnRequest) {
    let e = match r.place {
        Place::Inventory(inv) => {
            let def = world.resource::<InventoryDefs>().0.get(r.prefab).cloned();
            let fits = def.is_some_and(|def| {
                with_world_inventories(world, |s, f| s.prefab_fits(f, &def, inv)).unwrap_or(false)
            });
            if !fits && !r.if_full {
                return;
            }
            match spawn_item(world, r.prefab, Place::Inventory(inv)) {
                Some(e) => e,
                None => return,
            }
        }
        place => match spawn_item(world, r.prefab, place) {
            Some(e) => e,
            None => return,
        },
    };
    let max = world.get::<ItemCondition>(e).map_or(100.0, |c| c.max);
    let value = match r.condition {
        Condition::Fraction(f) => max * f,
        Condition::Absolute(v) => v,
    };
    if let Some(mut c) = world.get_mut::<ItemCondition>(e) {
        c.set(value);
    }
    if let Some(u) = r.user {
        crate::sim::effects::set_item_user(world, e, u);
    }
    if let (Some(angle), Place::World { position, sub }) = (r.launch, r.place) {
        let user = r.user.and_then(|u| entity_of(world, u));
        let space = projectile::space_at(world, sub, position);
        projectile::launch_spawned(world, e, user, space, position, angle);
    }
}
