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

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

use abyssal_content::status_effects::{ActionType, SpawnPosition, SpawnRotation};
use abyssal_core::random::{range_f32, vector};
use bevy_ecs::prelude::{Entity, World};

use super::{SpawnQueue, SpreadCounter, Weapon, WeaponBodies, WeaponLibrary, entity_of, gid};
use crate::sim::characters::Ragdoll;
use crate::sim::effects::{ApplyArgs, EffectHook, EffectLibrary, ItemFx, Target};
use crate::sim::interaction::ItemInteract;
use crate::sim::interaction::data::InteractionDefs;
use crate::sim::inventory::{
    EcsFacts, InvId, Inventories, InventoryDefs, Owner, Placement, Placements, PutOptions,
    with_world_inventories,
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
    Inventory(InvId),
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
    /// How it leaves the entity that spawns it (world places of effects).
    pub launch: Option<Launching>,
    /// Spawn even when the inventory is full (dropped at the position).
    pub if_full: bool,
}

/// Direction and start of an item an effect spawns in the world (§10.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Launching {
    /// Direction (rad).
    pub angle: f32,
    /// Where a projectile starts (world px): the spawning entity itself, not
    /// the scattered position.
    pub origin: [f32; 2],
    /// Impulse of an item that is no projectile (N·s).
    pub impulse: f32,
    /// The spawning item is flipped on one axis: so is the new one.
    pub flipped: bool,
}

/// Condition of a spawned item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Condition {
    /// Fraction of its max condition.
    Fraction(f32),
    /// An absolute value (inherited from the parent).
    Absolute(f32),
}

/// An item of a save: its record and the version of the document it is in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Saved<'a> {
    /// The record.
    pub record: &'a crate::entities::Item,
    /// The version.
    pub version: crate::submarine::Version,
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
    create_saved(world, prefab, sub, position, None)
}

/// [`create_item`] for an item that comes from a save: its components take
/// the state of `saved`.
pub(crate) fn create_saved(
    world: &mut World,
    prefab: usize,
    sub: Option<usize>,
    position: [f32; 2],
    saved: Option<Saved<'_>>,
) -> Option<Entity> {
    let facts = world
        .get_resource::<WeaponLibrary>()?
        .facts
        .get(prefab)?
        .clone();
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
    if crate::sim::net::is_client(world) && world.resource::<Ids>().0.given().is_none() {
        return None;
    }
    let id = world.resource_mut::<Ids>().0.take_first_free(1).ok()?;
    create(world, prefab, sub, rect, id, saved)
}

/// [`create_item`] with a given rectangle (in the submarine's frame) and an
/// id that is already taken (items level generation numbered).
pub fn create_item_with(
    world: &mut World,
    prefab: usize,
    sub: Option<usize>,
    rect: Rect,
    id: EntityId,
) -> Option<Entity> {
    create(world, prefab, sub, rect, id, None)
}

fn create(
    world: &mut World,
    prefab: usize,
    sub: Option<usize>,
    rect: Rect,
    id: EntityId,
    saved: Option<Saved<'_>>,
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
    let health = facts.durability.health;
    let (value, max) = match saved {
        Some(Saved { record: r, .. }) => {
            let max = crate::sim::repair::max_condition(
                health,
                r.health_multiplier,
                r.max_repair_condition_multiplier,
            );
            (r.condition / 100.0 * max, max)
        }
        None => (health, health),
    };
    let mut spawned = world.spawn((
        GameId(id),
        crate::sim::components::MadeLater,
        LocalRect(rect),
        ItemRef { prefab },
        ItemCondition { value, max },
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
            Weapon::new(prefab, Arc::clone(&defs), &mut counter)
        };
        world.entity_mut(e).insert(w);
        super::guide::mark(world, e, &defs.defs);
    }
    world.resource_mut::<EntityOrder>().items.push(e);
    world.resource_mut::<EntityIndex>().0.insert(id, e);
    world.resource_mut::<Placements>().0.insert(
        id,
        Placement {
            scale: facts.scale,
            flipped: [false; 2],
            rotation: 0.0,
            tags: saved.map_or_else(|| facts.tags.clone(), |s| s.record.tags.clone()),
        },
    );
    if let Some(mut store) = world.get_resource_mut::<Inventories>() {
        match saved {
            Some(Saved { record, version }) => {
                let components = &record.components;
                crate::sim::inventory::load::create_containers(
                    &mut store,
                    id,
                    &inv_def,
                    components,
                    crate::legacy::Age::saved(version),
                );
            }
            None => {
                for (index, c) in inv_def.containers.iter().enumerate() {
                    store.create_container(id, index, c, &[], 0);
                }
            }
        }
        store.revision += 1;
    }
    // Connections, signal components and wire state (`wiring.md` §7,
    // `circuit-box.md` §5.1).
    // Power net, item-loop parts, repair state: what a loaded item has.
    crate::sim::items::register_runtime(world, e, prefab, saved.map(|s| s.record));
    projectile::created(world, e);
    crate::sim::makers::created(world, e, prefab, saved.map(|s| s.record));
    crate::sim::difficulty::scale_item(world, e);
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
    spawn_prepared(world, prefab, place, |_, _| {})
}

/// [`spawn_item`] whose `prepare` gives the item its condition and quality
/// before it is placed: they decide which stacks take it.
pub fn spawn_prepared(
    world: &mut World,
    prefab: usize,
    place: Place,
    prepare: impl FnOnce(&mut World, Entity),
) -> Option<Entity> {
    let (sub, position) = match place {
        Place::World { position, sub } => (sub, position),
        _ => (None, [0.0; 2]),
    };
    let e = create_item(world, prefab, sub, position)?;
    let id = gid(world, e)?;
    prepare(world, e);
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
        lay_down(world, e, id, position, sub);
    }
    Some(e)
}

/// Gives a new item that lies loose at a world point its submarine and its
/// body.
pub(crate) fn lay_down(
    world: &mut World,
    e: Entity,
    id: EntityId,
    position: [f32; 2],
    sub: Option<usize>,
) {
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
    }
    // Outside every submarine only while a level is loaded.
    crate::sim::item_bodies::ensure_body(world, id, None, 0.0);
}

/// Removes an item from the game: its inventory slot, its contents
/// (dropped), its bodies, its id.
pub fn remove_item(world: &mut World, e: Entity) {
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    if world.get::<ItemRef>(e).is_none() || crate::sim::net::must_wait(world) {
        return;
    }
    crate::sim::mod_components::removed(world, e);
    crate::sim::interaction::controller::release_users(world, e);
    with_world_inventories(world, |s, f| {
        s.remove_from_world(f, id);
    });
    crate::sim::item_bodies::remove_body(world, id);
    super::hold::pusher::remove(world, e);
    crate::sim::level_items::detached(world, e);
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
    crate::sim::misc_items::forget(world, e);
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
                // An item: its first container that takes such an item.
                let takes = |inv: &InvId| containable(world, prefab, *inv);
                let own = store.owned_by(id).iter().copied();
                own.into_iter().find(takes).map(Place::Inventory)
            }
            SpawnPosition::SameInventory => store
                .character_inventory(id)
                .or_else(|| store.parent(id))
                .map(Place::Inventory),
            SpawnPosition::ContainedInventory => {
                let character = store.character_inventory(id);
                let own = character.or_else(|| store.owned_by(id).first().copied())?;
                if character.is_none()
                    && !s.spawn_if_cant_be_contained
                    && !containable(world, prefab, own)
                {
                    return None;
                }
                // The first container in it with room, or any at all.
                let inside = store.get(own)?.all_items().into_iter();
                inside
                    .filter_map(|i| store.owned_by(i).first().copied())
                    .find(|&inv| s.spawn_if_inventory_full || fits(world, prefab, inv))
                    .map(Place::Inventory)
            }
            _ => None,
        }
    };
    // An effect without a user blames the user of the projectile that runs
    // it (shrapnel of a bolt that burst by itself).
    let user = hook.user.or_else(|| {
        let w = world.get::<Weapon>(entity?)?;
        gid(world, w.projectile.as_ref()?.user?)
    });
    let sub = entity.and_then(|e| match world.get::<Ragdoll>(e) {
        Some(rd) => rd.sub,
        None => world.get::<SubIndex>(e).map(|s| s.0),
    });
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
                None if s.position == SpawnPosition::SameInventory
                    && s.spawn_if_not_in_inventory =>
                {
                    Place::World {
                        position: hook.position,
                        sub,
                    }
                }
                None => continue,
            },
        };
        // The direction of what is spawned in the world (§10.1).
        let launch = matches!(place, Place::World { .. }).then(|| {
            let spread = if s.aim_spread != 0.0 {
                let mut rng = world.resource_mut::<Unsynced>();
                range_f32(&mut rng.0, -s.aim_spread, s.aim_spread)
            } else {
                0.0
            };
            let mut plan = spawn_direction(world, hook, &s, target, user);
            plan.angle += spread.to_radians();
            plan
        });
        world
            .resource_mut::<SpawnQueue>()
            .spawns
            .push(SpawnRequest {
                prefab,
                place,
                condition,
                user,
                launch,
                if_full: s.spawn_if_inventory_full,
            });
    }
}

/// Queues the fragment some monsters knock out of a wall they breach
/// (`wall-damage.md` §6.7 step 3): it flies into the room from the hole.
pub(crate) fn queue_wall_fragment(world: &mut World, position: [f32; 2], angle: f32) {
    let prefab = world
        .get_resource::<WeaponLibrary>()
        .and_then(|l| l.by_identifier.get("walldamageprojectile").copied());
    if let (Some(prefab), Some(mut queue)) = (prefab, world.get_resource_mut::<SpawnQueue>()) {
        queue.spawns.push(SpawnRequest {
            prefab,
            place: Place::World {
                position,
                sub: None,
            },
            condition: Condition::Fraction(1.0),
            user: None,
            launch: Some(Launching {
                angle,
                origin: position,
                impulse: 0.0,
                flipped: false,
            }),
            if_full: false,
        });
    }
}

/// Would the container `inv` take an item of the prefab into an empty slot?
fn containable(world: &World, prefab: usize, inv: InvId) -> bool {
    let (Some(defs), Some(store)) = (
        world.get_resource::<InventoryDefs>(),
        world.get_resource::<Inventories>(),
    ) else {
        return false;
    };
    let def = defs.0.get(prefab);
    def.is_some_and(|def| store.prefab_can_be_contained(def, inv))
}

/// Is there room for an item of the prefab in `inv` now?
fn fits(world: &World, prefab: usize, inv: InvId) -> bool {
    let (Some(facts), Some(defs), Some(store)) = (
        EcsFacts::new(world),
        world.get_resource::<InventoryDefs>(),
        world.get_resource::<Inventories>(),
    ) else {
        return false;
    };
    let def = defs.0.get(prefab);
    def.is_some_and(|def| store.prefab_fits(&facts, def, inv))
}

/// Creates an item for the inventory `inv`; one it refuses lies where the
/// owner is (`status-effects.md` §10.1).
fn spawn_into(world: &mut World, prefab: usize, inv: InvId) -> Option<Entity> {
    let owner = match world.resource::<Inventories>().get(inv)?.owner {
        Owner::Character(id) | Owner::Item { item: id, .. } => entity_of(world, id),
    };
    let position = owner.and_then(|o| crate::sim::effects::target::entity_position(world, o));
    let sub = owner.and_then(|o| match world.get::<Ragdoll>(o) {
        Some(rd) => rd.sub,
        None => world.get::<SubIndex>(o).map(|s| s.0),
    });
    let e = create_item(world, prefab, sub, position.unwrap_or_default())?;
    let id = gid(world, e)?;
    let put = with_world_inventories(world, |s, f| {
        s.put_auto(f, id, inv, None, None, PutOptions::default())
    });
    if put != Some(true) {
        crate::sim::item_bodies::ensure_body(world, id, None, 0.0);
    }
    Some(e)
}

/// Runs a queued spawn (`TickSet::SpawnQueue`).
pub(crate) fn spawn_requested(world: &mut World, r: &SpawnRequest) {
    let made = match r.place {
        Place::Inventory(inv) if r.if_full || fits(world, r.prefab, inv) => {
            spawn_into(world, r.prefab, inv)
        }
        Place::Inventory(_) => None,
        place => spawn_item(world, r.prefab, place),
    };
    let Some(e) = made else { return };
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
    if let (Some(plan), Place::World { sub, .. }) = (r.launch, r.place) {
        let is_projectile = world
            .get::<Weapon>(e)
            .is_some_and(|w| w.projectile.is_some());
        if is_projectile {
            let user = r.user.and_then(|u| entity_of(world, u));
            let space = projectile::space_at(world, sub, plan.origin);
            projectile::launch_spawned(world, e, user, space, plan.origin, plan.angle);
        } else {
            toss(world, e, &plan);
        }
    }
}

/// A spawned item that is no projectile: turned along its direction and
/// pushed that way.
fn toss(world: &mut World, e: Entity, plan: &Launching) {
    let Some(id) = gid(world, e) else {
        return;
    };
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let Some(body) = physics.0.body(id) else {
        return;
    };
    let solver = physics.0.solver_mut();
    let Some((position, centre)) = solver.body(body).map(|b| (b.position(), b.world_center()))
    else {
        return;
    };
    let turned = if plan.flipped {
        plan.angle - PI
    } else {
        plan.angle
    };
    let _ = solver.set_transform(body, position, turned);
    if plan.impulse != 0.0 {
        let push = super::scale(super::dir(plan.angle), plan.impulse);
        let _ = solver.apply_linear_impulse(body, push, centre);
    }
}

/// The angle of a body that faces left counts from the other side.
fn faced(angle: f32, dir: f32) -> f32 {
    if dir < 0.0 { angle - PI } else { angle }
}

/// An item's body angle and the way it faces: in flight, held, contained,
/// or lying free. `None` for items without a body.
fn item_facing(world: &World, e: Entity) -> Option<(f32, f32)> {
    let id = gid(world, e)?;
    let flipped = world
        .resource::<Placements>()
        .0
        .get(&id)
        .is_some_and(|p| p.flipped[0]);
    let w = world.get::<Weapon>(e);
    let dir = match w {
        Some(w) if w.throwable.is_some() => w.throwable.as_ref().map_or(1.0, |t| t.dir),
        _ if flipped => -1.0,
        _ => 1.0,
    };
    if let Some((_, angle)) = super::own_body_pose(world, e) {
        return Some((angle, dir));
    }
    if let Some(p) = w.and_then(|w| w.hold.pose) {
        return Some((p.angle, p.dir));
    }
    let physics = &world.get_resource::<Physics>()?.0;
    if let Some(b) = physics.body(id).and_then(|b| physics.solver().body(b)) {
        return Some((b.angle(), dir));
    }
    let prefab = world.get::<ItemRef>(e)?.prefab;
    let facts = world.get_resource::<WeaponLibrary>()?.facts.get(prefab)?;
    facts.body.as_ref()?;
    let angle = world
        .get_resource::<crate::sim::inventory::ContainedPoses>()
        .and_then(|c| c.0.get(&id))
        .map_or(0.0, |p| p.rotation);
    Some((angle, dir))
}

/// The direction of an item an effect spawns in the world, without the aim
/// spread, and where a projectile starts (§10.1).
fn spawn_direction(
    world: &mut World,
    hook: &EffectHook,
    s: &abyssal_content::status_effects::SpawnItem,
    target: Option<Target>,
    user: Option<EntityId>,
) -> Launching {
    let item = hook.entity.filter(|&e| world.get::<ItemRef>(e).is_some());
    let item_body = item.and_then(|e| item_facing(world, e));
    let flips = item
        .and_then(|e| gid(world, e))
        .and_then(|id| world.resource::<Placements>().0.get(&id))
        .map_or(([false; 2], 0.0), |p| (p.flipped, p.rotation));
    // The executing limb, else the body of an item that is the target.
    let limb = |world: &World, t: Target| -> Option<(f32, f32)> {
        let Target::Limb(c, k) = t else {
            return None;
        };
        let rd = world.get::<Ragdoll>(c)?;
        let body = rd.limbs.get(k as usize)?.body;
        let physics = world.get_resource::<Physics>()?;
        Some((physics.0.solver().body(body)?.angle(), rd.dir))
    };
    let source = match hook.source_limb {
        Some(t) => limb(world, t).map(|f| (t, f)),
        None => target
            .and_then(Target::item)
            .and_then(|i| Some((Target::Item(i), item_facing(world, i)?))),
    };
    let user = user.and_then(|u| entity_of(world, u));
    let turn = s.rotation.to_radians();
    // The user's collider and main limb.
    let user_body = |world: &World, main: bool| -> Option<(f32, f32)> {
        let rd = world.get::<Ragdoll>(user?)?;
        let body = if main {
            rd.limbs.get(rd.main_limb()?)?.body
        } else {
            rd.collider()?.body
        };
        let physics = world.get_resource::<Physics>()?;
        Some((physics.0.solver().body(body)?.angle(), rd.dir))
    };
    let executing = target.or(match item {
        Some(e) => Some(Target::Item(e)),
        None => hook.entity.map(Target::Character),
    });
    let place = |world: &World, t: Option<Target>| {
        t.and_then(|t| crate::sim::effects::target_position(world, t))
            .unwrap_or(hook.position)
    };
    let origin = place(world, source.map(|x| x.0).or(executing));
    let mut angle = match s.rotation_type {
        SpawnRotation::None => turn,
        SpawnRotation::This => match source.map(|x| x.1).or(item_body) {
            Some((_, dir)) => faced(turn, dir),
            None if item.is_some() => faced(turn - flips.1, if flips.0[0] { -1.0 } else { 1.0 }),
            None => turn,
        },
        SpawnRotation::Target => {
            let to = place(world, executing);
            (to[1] - origin[1]).atan2(to[0] - origin[0])
        }
        SpawnRotation::Limb => source.map_or(turn, |(_, (a, dir))| faced(a, dir)),
        SpawnRotation::Collider => match item_body {
            Some((a, dir)) => faced(a, dir),
            None => user_body(world, false).map_or(turn, |(a, _)| a + FRAC_PI_2),
        },
        SpawnRotation::MainLimb => user_body(world, true).map_or(turn, |(a, dir)| faced(a, dir)),
        SpawnRotation::Random => {
            let mut rng = world.resource_mut::<Unsynced>();
            range_f32(&mut rng.0, 0.0, TAU)
        }
    };
    if let Some(rd) = user.and_then(|u| world.get::<Ragdoll>(u)) {
        angle += turn * rd.dir;
    }
    Launching {
        angle,
        origin,
        impulse: s.impulse,
        flipped: flips.0[0] != flips.0[1],
    }
}
