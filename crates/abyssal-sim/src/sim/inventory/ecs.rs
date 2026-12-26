// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The inventories in the ECS: facts from the world, applying operation
//! events to bodies and conditions, contained item positions, the
//! container's per-tick update and signals, the [`Simulation`] API and the
//! snapshot.
//! Rules: `docs/specs/item-containers.md` §7–§9, `docs/specs/inventory.md`
//! §6.9, §8.

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use crate::sim::talents::item_stats;
use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::characters::ragdoll::LimbType;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::inventory::InventoryDef;
use abyssal_content::prefabs::recipes::CATEGORIES;
use abyssal_content::talents::stats::{ItemStat, StatType};
use abyssal_physics::{NoListener, Vec2};
use bevy_ecs::prelude::{Entity, Resource, World};

use super::{
    CharacterSlots, EffectKind, Facts, InvId, Inventories, InventoryEvent, Kind, Owner, PutOptions,
    nearly_equal,
};
use crate::sim::characters::health::Healths;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::power::PowerNet;
use crate::sim::signals::{self, Signal};
use crate::sim::{EntityIndex, GameId, ItemCondition, ItemRef, LocalRect, Physics, SubIndex};
use crate::sim::{EntityOrder, Simulation, TickCount};
use crate::{EntityId, EntityKind, Rect};

/// Inventory data of every item prefab, by prefab index.
#[derive(Resource, Debug, Default)]
pub struct InventoryDefs(pub Vec<InventoryDef>);

/// Scale, flips, rotation and tags of items as loaded (positions, §8).
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    /// Instance scale.
    pub scale: f32,
    /// Instance flips.
    pub flipped: [bool; 2],
    /// Rotation in radians.
    pub rotation: f32,
    /// Instance tags (`Tags`, else the prefab's).
    pub tags: Vec<String>,
}

/// Placements by item id.
#[derive(Resource, Debug, Default)]
pub struct Placements(pub HashMap<EntityId, Placement>);

/// Simulated position of a contained item (sub-local display units).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContainedPose {
    /// Item.
    pub id: EntityId,
    /// Position (the item's centre).
    pub position: [f32; 2],
    /// Body rotation in radians (items with a body; 0 otherwise).
    pub rotation: f32,
}

/// Simulated poses of contained items.
#[derive(Resource, Debug, Default)]
pub struct ContainedPoses(pub HashMap<EntityId, ContainedPose>);

/// Inventory hooks of the current tick (status effects, spawning, equip
/// state) for later systems; replaced at the next tick.
#[derive(Resource, Debug, Default)]
pub struct InventoryHooks {
    /// Tick the events belong to.
    pub tick: u64,
    /// Events in order.
    pub events: Vec<InventoryEvent>,
}

/// Slot contents of one occupied slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotSnapshot {
    /// Slot index.
    pub slot: usize,
    /// Items in stack order (the count is the length).
    pub items: Vec<EntityId>,
}

/// One non-empty item container.
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerSnapshot {
    /// Container item.
    pub id: EntityId,
    /// Index among the item's containers.
    pub index: usize,
    /// Occupied slots.
    pub slots: Vec<SlotSnapshot>,
}

/// One character inventory.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterInventorySnapshot {
    /// Character.
    pub id: EntityId,
    /// Slot types in order.
    pub types: Vec<u32>,
    /// Occupied slots.
    pub slots: Vec<SlotSnapshot>,
}

/// Inventory contents for the client.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InventorySnapshot {
    /// Non-empty containers in creation order.
    pub containers: Vec<ContainerSnapshot>,
    /// Character inventories in creation order.
    pub characters: Vec<CharacterInventorySnapshot>,
    /// Simulated positions of contained items (they differ from the drawn
    /// ones in the cases of `item-containers.md` §8.2).
    pub positions: Vec<ContainedPose>,
}

/// The cached snapshot and the revision it was built from.
#[derive(Resource, Debug, Default)]
struct SnapshotCache(u64, Arc<InventorySnapshot>);

/// Facts read from the ECS world.
pub struct EcsFacts<'w> {
    world: &'w World,
    defs: &'w InventoryDefs,
    placements: &'w Placements,
}

impl<'w> EcsFacts<'w> {
    /// Facts of `world` (`None` before the inventories are built).
    pub(crate) fn new(world: &'w World) -> Option<Self> {
        Some(Self {
            world,
            defs: world.get_resource::<InventoryDefs>()?,
            placements: world.get_resource::<Placements>()?,
        })
    }

    fn entity(&self, id: EntityId) -> Option<Entity> {
        self.world.resource::<EntityIndex>().get(id)
    }

    fn ragdoll(&self, id: EntityId) -> Option<&Ragdoll> {
        self.world.get::<Ragdoll>(self.entity(id)?)
    }
}

impl Facts for EcsFacts<'_> {
    fn def(&self, item: EntityId) -> Option<&InventoryDef> {
        let r = self.world.get::<ItemRef>(self.entity(item)?)?;
        self.defs.0.get(r.prefab)
    }

    fn condition(&self, item: EntityId) -> f32 {
        self.entity(item)
            .and_then(|e| self.world.get::<ItemCondition>(e))
            .map_or(0.0, |c| c.value)
    }

    fn tags(&self, item: EntityId) -> &[String] {
        match self.placements.0.get(&item) {
            Some(p) => &p.tags,
            None => self.def(item).map_or(&[], |d| d.tags.as_slice()),
        }
    }

    fn max_condition(&self, item: EntityId) -> f32 {
        self.entity(item)
            .and_then(|e| self.world.get::<ItemCondition>(e))
            .map_or(100.0, |c| c.max)
    }

    fn quality(&self, item: EntityId) -> i32 {
        self.entity(item)
            .and_then(|e| {
                self.world
                    .get::<crate::sim::fabricators::run::ItemQuality>(e)
            })
            .map_or(0, |q| q.0)
    }

    fn extra_stack(&self, owner: Owner, def: &InventoryDef, base: i32) -> i32 {
        match owner {
            Owner::Item { item, .. } => self.entity(item).map_or(base, |e| {
                item_stats::added(self.world, e, ItemStat::ExtraStackSize, base as f32) as i32
            }),
            Owner::Character(c) => {
                let info = self
                    .entity(c)
                    .and_then(|e| self.world.get::<crate::sim::info::Info>(e));
                let Some(info) = info else {
                    return base;
                };
                let stat = StatType::InventoryExtraStackSize;
                let saved = &info.0.talents.saved;
                CATEGORIES
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| def.categories & (1 << i) != 0)
                    .fold(base, |sum, (_, c)| sum + saved.with_all(stat, c) as i32)
            }
        }
    }

    fn loose_body(&self, item: EntityId) -> bool {
        let Some(physics) = self.world.get_resource::<Physics>() else {
            return false;
        };
        // The free body, or its own one while it flies or sticks somewhere.
        let own = || {
            let e = self.world.get_resource::<EntityIndex>()?.get(item)?;
            let w = self.world.get::<crate::sim::weapons::Weapon>(e)?;
            w.body.filter(|_| w.melee.is_none()).map(|b| b.handle)
        };
        physics
            .0
            .body(item)
            .or_else(own)
            .and_then(|b| physics.0.solver().body(b))
            .is_some_and(|body| body.is_enabled())
    }

    fn has_hand(&self, character: EntityId, right: bool) -> bool {
        let want = if right {
            LimbType::RightHand
        } else {
            LimbType::LeftHand
        };
        self.ragdoll(character)
            .is_some_and(|rd| rd.limbs.iter().any(|l| l.limb_type == want && !l.severed))
    }

    fn has_intact_limb(&self, character: EntityId, limb: &str) -> bool {
        // `prosthetics.md` §1.2: functional and not replaced by a prosthesis.
        let replaced = |i: usize| {
            self.world
                .get_resource::<crate::sim::characters::prosthetics::Prostheses>()
                .is_some_and(|p| p.replaced(character, i))
        };
        self.ragdoll(character).is_some_and(|rd| {
            rd.limbs.iter().enumerate().any(|(i, l)| {
                !l.severed
                    && !replaced(i)
                    && format!("{:?}", l.limb_type).eq_ignore_ascii_case(limb)
            })
        })
    }

    fn refuses_combining(&self, item: EntityId) -> bool {
        self.entity(item).is_some_and(|e| {
            let w = self.world;
            w.get::<crate::sim::genetics::Gene>(e).is_some()
                || (w.get::<crate::sim::gardening::Planter>(e).is_some()
                    && !crate::sim::gardening::planter::placed(w, e))
        })
    }

    fn has_character_info(&self, character: EntityId) -> bool {
        self.entity(character)
            .and_then(|e| self.world.get::<Character>(e))
            .is_some_and(|c| c.humanoid)
    }
}

/// Builds the inventories after the power net and the item parts exist.
pub fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    world.insert_resource(InventoryDefs(
        prefabs.items.iter().map(|p| p.inventory.clone()).collect(),
    ));
    let mut placements = HashMap::default();
    for sub in &records.submarines {
        for e in &sub.entities {
            if let EntityKind::Item(i) = &e.kind {
                placements.insert(
                    e.id,
                    Placement {
                        scale: e.scale,
                        flipped: i.flipped,
                        rotation: i.rotation.to_radians(),
                        tags: i.tags.clone(),
                    },
                );
            }
        }
    }
    world.insert_resource(Placements(placements));
    world.insert_resource(ContainedPoses::default());
    world.insert_resource(InventoryHooks::default());
    world.insert_resource(SnapshotCache::default());
    let mut store = super::load::build_store(records, prefabs);
    // §7.3: decided when the item finishes loading.
    {
        let net = world.resource::<PowerNet>();
        let ids: Vec<(InvId, EntityId)> = store
            .iter()
            .filter_map(|(id, inv)| Some((id, inv.owner_item()?)))
            .collect();
        for (inv, item) in ids {
            let has = net.item_index(item).is_some_and(|p| {
                CONTAINED_OUTPUTS
                    .iter()
                    .any(|n| net.item_connection_named(p, n).is_some())
            });
            if let Some(c) = store.inv_mut(inv).container_mut() {
                c.has_signal_connections = has;
                if has {
                    c.active = true;
                }
            }
        }
    }
    store.events.clear();
    world.insert_resource(store);
    // Map load (§10.2): spawn contents, then positions.
    let outposts: Vec<bool> = records
        .submarines
        .iter()
        .map(|s| {
            ["outpost", "outpostmodule", "ruin"]
                .iter()
                .any(|t| s.sub_type.eq_ignore_ascii_case(t))
        })
        .collect();
    let invs: Vec<(InvId, EntityId)> = world
        .resource::<Inventories>()
        .iter()
        .filter_map(|(id, inv)| Some((id, inv.owner_item()?)))
        .collect();
    for &(inv, item) in &invs {
        let outpost = world
            .resource::<EntityIndex>()
            .get(item)
            .and_then(|e| world.get::<SubIndex>(e))
            .is_some_and(|s| outposts.get(s.0).copied().unwrap_or(false));
        if outpost {
            let mut store = world.resource_mut::<Inventories>();
            if let Some(c) = store.inv_mut(inv).container_mut()
                && !c.def.spawn_with_id.is_empty()
            {
                c.active = true;
            }
        } else {
            spawn_contents(world, inv);
        }
    }
    for &(inv, _) in &invs {
        refresh_positions(world, inv, 0);
    }
    flush_events(world);
}

/// The `contained_*` outputs (§7.3).
const CONTAINED_OUTPUTS: [&str; 3] = [
    "contained_conditions",
    "contained_conditions_percentage",
    "contained_items",
];

/// The "item loaded" step of a runtime-created item's containers (§9.1):
/// `spawnwithid` contents of each of its inventories. Returns the spawn
/// requests (container item, container index, prefab identifier) instead
/// of reporting them as hooks, so the caller queues them on the entity
/// spawner.
pub(crate) fn item_loaded_spawns(
    world: &mut World,
    item: EntityId,
) -> Vec<(EntityId, usize, String)> {
    let invs: Vec<InvId> = world.resource::<Inventories>().owned_by(item).to_vec();
    for inv in invs {
        spawn_contents(world, inv);
    }
    let mut store = world.resource_mut::<Inventories>();
    let mut out = Vec::new();
    store.events.retain(|e| match e {
        InventoryEvent::SpawnRequest {
            container,
            index,
            identifier,
        } => {
            out.push((*container, *index, identifier.clone()));
            false
        }
        _ => true,
    });
    out
}

/// The containers of an item have had their usual contents already.
pub(crate) fn contents_came(world: &mut World, item: EntityId) {
    let mut store = world.resource_mut::<Inventories>();
    for inv in store.owned_by(item).to_vec() {
        if let Some(c) = store.inv_mut(inv).container_mut()
            && c.def.spawn_with_id_once
        {
            c.spawned = true;
        }
    }
}

/// Spawning contents (§9.2): one request per listed identifier the
/// inventory can probably take; the item creation itself belongs to the
/// entity spawner (hook).
fn spawn_contents(world: &mut World, inv: InvId) {
    world.resource_scope(|world, mut store: bevy_ecs::world::Mut<Inventories>| {
        let Some(f) = EcsFacts::new(world) else {
            return;
        };
        let Some(owner) = store.get(inv).and_then(super::Inventory::owner_item) else {
            return;
        };
        let Some(c) = store.get(inv).and_then(super::Inventory::container) else {
            return;
        };
        if c.def.spawn_with_id.is_empty() || c.spawned {
            return;
        }
        let condition = f.condition(owner);
        if condition <= 0.0 && !c.def.spawn_with_id_when_broken {
            return;
        }
        let index = c.index;
        let list = c.def.spawn_with_id.clone();
        for entry in list.split(',') {
            let Some(def) = f
                .defs
                .0
                .iter()
                .find(|d| d.identifier.eq_ignore_ascii_case(entry))
            else {
                tracing::error!("spawnwithid: item prefab \"{entry}\" not found");
                continue;
            };
            if store.prefab_fits(&f, def, inv) {
                store.events.push(InventoryEvent::SpawnRequest {
                    container: owner,
                    index,
                    identifier: def.identifier.clone(),
                });
            }
        }
        if let Some(c) = store.inv_mut(inv).container_mut() {
            c.spawned = true;
        }
    });
}

impl Inventories {
    /// *Can probably be put* for a prefab (§3.5, IC §5.1): any slot that is
    /// empty, or holds full-condition items of the same prefab below the
    /// limit; the container rules must accept it.
    pub fn prefab_fits(&self, f: &dyn Facts, def: &InventoryDef, inv: InvId) -> bool {
        let i = self.inv(inv);
        (0..i.slots.len()).any(|s| {
            if let Some(c) = i.container() {
                if !c.slot_matches(s, def, &def.tags) {
                    return false;
                }
                let limit = self.slot_limit(f, def, inv, s);
                let stack = &i.slots[s];
                stack.is_empty()
                    || (stack.iter().all(|&x| {
                        f.def(x).is_some_and(|d| {
                            d.identifier.eq_ignore_ascii_case(&def.identifier)
                                && nearly_equal(f.condition(x), f.max_condition(x))
                        })
                    }) && (stack.len() as i32) < limit)
            } else {
                i.slots[s].is_empty()
            }
        })
    }
}

/// Moves operation events into the hooks outbox and applies the parts that
/// touch the world (bodies, conditions, positions).
pub fn flush_events(world: &mut World) {
    let events = world.resource_mut::<Inventories>().take_events();
    if events.is_empty() {
        return;
    }
    for event in &events {
        super::tell_mods(world, event);
        match *event {
            InventoryEvent::Placed { item, .. } => {
                if let Some(e) = world.resource::<EntityIndex>().get(item) {
                    crate::sim::weapons::projectile::picked_up(world, e);
                }
                set_body(world, item, false, None);
            }
            InventoryEvent::Dropped {
                item,
                dropper,
                set_transform,
                left_hand,
            } => {
                let mut target = if set_transform {
                    dropper.and_then(|d| drop_position(world, d, left_hand))
                } else {
                    None
                };
                // Only items that end up loose (a put drops the item from
                // where it was first).
                if world.resource::<Inventories>().parent(item).is_none() {
                    give_body(world, item, dropper);
                    if set_transform && dropper.is_none() {
                        target = place_in_container(world, item);
                    }
                }
                set_body(world, item, true, target);
                world.resource_mut::<ContainedPoses>().0.remove(&item);
            }
            InventoryEvent::Taken { item, user } => {
                crate::sim::supplies::cargo::taken(world, item);
                crate::sim::ai::theft::queue_take(world, item, user);
            }
            InventoryEvent::SetCondition { item, value } => {
                if let Some(e) = world.resource::<EntityIndex>().get(item)
                    && let Some(mut c) = world.get_mut::<ItemCondition>(e)
                {
                    c.set(value);
                }
            }
            _ => {}
        }
    }
    // Wires react to being equipped, unequipped and dropped (`wiring.md`
    // §7.1).
    crate::sim::wiring::inventory_events(world, &events);
    let moved = events.iter().any(|e| {
        matches!(
            e,
            InventoryEvent::Placed { .. }
                | InventoryEvent::Removed { .. }
                | InventoryEvent::Dropped { .. }
                | InventoryEvent::Equipped { .. }
        )
    });
    let tick = world.resource::<TickCount>().0;
    let mut hooks = world.resource_mut::<InventoryHooks>();
    if hooks.tick != tick {
        hooks.tick = tick;
        hooks.events.clear();
    }
    hooks.events.extend(events);
    if !moved {
        return;
    }
    // Containers whose contents changed refresh their positions.
    let dirty: Vec<InvId> = world
        .resource::<Inventories>()
        .iter()
        .filter(|(_, i)| i.container().is_some_and(|c| c.positions_dirty))
        .map(|(id, _)| id)
        .collect();
    for inv in dirty {
        refresh_positions(world, inv, 0);
    }
}

/// Enables or disables an item's free body (`inventory.md` §4.5 step 7,
/// §8.1 step 3). Items that were inside a container when the submarine
/// loaded have no body yet (hook: bodies created at runtime).
fn set_body(world: &mut World, item: EntityId, enabled: bool, at: Option<[f32; 2]>) {
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let Some(body) = physics.0.body(item) else {
        return;
    };
    let solver = physics.0.solver_mut();
    if let Some(p) = at
        && let Err(e) = solver.set_transform(body, glam_vec(p), 0.0)
    {
        tracing::warn!("item {}: body move failed: {e}", item.0);
    }
    // What moved when it was picked up lies still when it is let go.
    if enabled {
        let _ = solver.set_linear_velocity(body, Vec2::ZERO);
        let _ = solver.set_angular_velocity(body, 0.0);
    }
    // An item that hung still in the open level is free once somebody has it.
    if !enabled
        && solver
            .body(body)
            .is_some_and(|b| b.body_type() == abyssal_physics::BodyType::Kinematic)
        && let Err(e) =
            solver.set_body_type(body, abyssal_physics::BodyType::Dynamic, &mut NoListener)
    {
        tracing::warn!("item {}: body type change failed: {e}", item.0);
    }
    if let Err(e) = solver.set_enabled(body, enabled, &mut NoListener) {
        tracing::warn!("item {}: body state change failed: {e}", item.0);
    }
}

fn glam_vec(p: [f32; 2]) -> Vec2 {
    Vec2::new(p[0], p[1])
}

/// A dropped item belongs to the dropper's submarine, or to the open water
/// when the dropper is outside (`physics.md` §6.9.5), whatever it was in
/// before; one without a free body (loaded in a container or attached to a
/// wall, spawned in an inventory) gets it (`holdable.md` §10, `inventory.md`
/// §8.3).
fn give_body(world: &mut World, item: EntityId, dropper: Option<EntityId>) {
    if world.get_resource::<Physics>().is_none() {
        return;
    }
    let Some(e) = world.resource::<EntityIndex>().get(item) else {
        return;
    };
    let dropped_in = dropper
        .and_then(|d| world.resource::<EntityIndex>().get(d))
        .and_then(|d| world.get::<Ragdoll>(d))
        .map(|rd| rd.sub);
    let sub = dropped_in.unwrap_or_else(|| world.get::<SubIndex>(e).map(|s| s.0));
    crate::sim::item_bodies::change_space(world, e, item, sub);
    crate::sim::item_bodies::ensure_body(world, item, None, 0.0);
    crate::sim::item_bodies::let_go(world, e);
}

/// Where an item lay in the container it fell out of (solver units).
fn place_in_container(world: &World, item: EntityId) -> Option<[f32; 2]> {
    let p = world.resource::<ContainedPoses>().0.get(&item)?.position;
    let e = world.resource::<EntityIndex>().get(item)?;
    let hidden = match world.get::<SubIndex>(e) {
        Some(s) => world.get_resource::<Physics>()?.0.hidden_position(s.0)?,
        None => [0.0; 2],
    };
    Some([
        (p[0] + hidden[0]) * crate::physics::DISPLAY_TO_SIM,
        (p[1] + hidden[1]) * crate::physics::DISPLAY_TO_SIM,
    ])
}

/// Where a dropped item goes (`inventory.md` §8.3, solver units): at the
/// hand that held it, hand + ((hand − arm).x / 2, (hand − arm).y / 2.5)
/// (left hand when it was in the left hand slot, else right); without hand
/// and arm at the character's position.
fn drop_position(world: &World, dropper: EntityId, left: bool) -> Option<[f32; 2]> {
    let e = world.resource::<EntityIndex>().get(dropper)?;
    let rd = world.get::<Ragdoll>(e)?;
    let (hand, arm) = if left {
        (LimbType::LeftHand, LimbType::LeftArm)
    } else {
        (LimbType::RightHand, LimbType::RightArm)
    };
    let physics = world.get_resource::<Physics>()?;
    let s = physics.0.solver();
    // The limbs of the type, severed (not removed) ones too.
    let pos = |t: LimbType| {
        rd.limbs
            .iter()
            .filter(|l| l.limb_type == t)
            .min_by_key(|l| l.id)
            .and_then(|l| s.body(l.body))
            .map(|b| b.position())
    };
    match (pos(hand), pos(arm)) {
        (Some(h), Some(a)) => Some([h.x + (h.x - a.x) / 2.0, h.y + (h.y - a.y) / 2.5]),
        _ => character_position(world, dropper),
    }
}

/// A character's collider position in solver units.
fn character_position(world: &World, id: EntityId) -> Option<[f32; 2]> {
    let e = world.resource::<EntityIndex>().get(id)?;
    let rd = world.get::<Ragdoll>(e)?;
    let physics = world.get_resource::<Physics>()?;
    let p = rd.collider_pose(physics.0.solver())?;
    Some([p.position.x, p.position.y])
}

fn rotate(v: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, c) = angle.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

/// An item's body pose (position in display units, rotation, body
/// direction) if it has a body: the free body, else the simulated pose of
/// a contained item with a body.
fn body_pose(world: &World, item: EntityId, defs: &InventoryDefs) -> Option<([f32; 2], f32)> {
    if let Some(t) = world
        .get_resource::<Physics>()
        .and_then(|p| p.0.item_transform(item))
    {
        return Some((t.position, t.rotation));
    }
    let e = world.resource::<EntityIndex>().get(item)?;
    if let Some(pose) = crate::sim::weapons::own_body_pose(world, e) {
        return Some(pose);
    }
    let prefab = world.get::<ItemRef>(e)?.prefab;
    if !defs.0.get(prefab).is_some_and(|d| d.has_body) {
        return None;
    }
    if let Some(p) = world.resource::<ContainedPoses>().0.get(&item) {
        return Some((p.position, p.rotation));
    }
    let r = world.get::<LocalRect>(e)?.0;
    Some((r.center(), 0.0))
}

/// The position term of §8.3 for a container item.
fn refresh_key(world: &World, item: EntityId) -> Option<([f32; 2], f32)> {
    let defs = world.get_resource::<InventoryDefs>()?;
    if let Some(b) = body_pose(world, item, defs) {
        return Some(b);
    }
    let e = world.resource::<EntityIndex>().get(item)?;
    let r = world.get::<LocalRect>(e)?.0;
    let rot = world
        .resource::<Placements>()
        .0
        .get(&item)
        .map_or(0.0, |p| p.rotation);
    Some((r.center(), rot))
}

/// Refreshes the positions of a container's contents (§8.1–§8.2),
/// recursively.
pub fn refresh_positions(world: &mut World, inv: InvId, depth: usize) {
    if depth > 16 {
        return;
    }
    let (owner, entries, def, root) = {
        let store = world.resource::<Inventories>();
        let Some(i) = store.get(inv) else {
            return;
        };
        let (Some(owner), Some(c)) = (i.owner_item(), i.container()) else {
            return;
        };
        let root = store.root_container(owner).unwrap_or(owner);
        (owner, c.entries.clone(), c.def.clone(), root)
    };
    let Some(owner_e) = world.resource::<EntityIndex>().get(owner) else {
        return;
    };
    let Some(rect) = world.get::<LocalRect>(owner_e).map(|r| r.0) else {
        return;
    };
    let sub = world.get::<SubIndex>(owner_e).copied();
    let (scale, own_flip, rot) = world
        .resource::<Placements>()
        .0
        .get(&owner)
        .map_or((1.0, [false; 2], 0.0), |p| (p.scale, p.flipped, p.rotation));
    let root_flip = world
        .resource::<Placements>()
        .0
        .get(&root)
        .map_or(own_flip, |p| p.flipped);
    let can_flip = world
        .get::<ItemRef>(owner_e)
        .and_then(|r| world.resource::<InventoryDefs>().0.get(r.prefab))
        .map_or([true; 2], |d| d.can_flip);
    let attachable = world
        .get::<ItemRef>(owner_e)
        .and_then(|r| world.resource::<InventoryDefs>().0.get(r.prefab))
        .is_some_and(InventoryDef::attachable_holdable);
    let flip = [root_flip[0] && can_flip[0], root_flip[1] && can_flip[1]];
    let body = {
        let defs = world.resource::<InventoryDefs>();
        body_pose(world, owner, defs)
    };
    let body_flipped = flip[0];
    let dir = if body_flipped { -1.0 } else { 1.0 };
    let centre = rect.center();
    let top_left = [rect.x as f32, rect.y as f32];
    let mut p = [def.item_pos[0] * scale, def.item_pos[1] * scale];
    let mut v = [def.item_interval[0] * scale, def.item_interval[1] * scale];
    let mut h = [v[0], 0.0];
    let mut w = [0.0, v[1]];
    let zero = def.item_pos == [0.0; 2] && def.item_interval == [0.0; 2];
    if zero {
        p = body.map_or(centre, |b| b.0);
    } else if let Some((bp, br)) = body {
        if attachable {
            p = [p[0] - rect.w as f32 / 2.0, p[1] + rect.h as f32 / 2.0];
        }
        if body_flipped {
            p[0] = -p[0];
            v[0] = -v[0];
            h[0] = -h[0];
        }
        p = add(rotate(p, br), bp);
        h = rotate(h, br);
        w = rotate(w, br);
    } else {
        if flip[0] {
            p[0] = rect.w as f32 - p[0];
            h[0] = -h[0];
            v[0] = -v[0];
        }
        if flip[1] {
            p[1] = -(rect.h as f32) - p[1];
            w[1] = -w[1];
            v[1] = -v[1];
        }
        p = add(p, top_left);
        if rot.abs() > 0.01 {
            p = add(rotate([p[0] - centre[0], p[1] - centre[1]], -rot), centre);
            h = rotate(h, -rot);
            w = rotate(w, -rot);
        }
    }
    let _ = v;
    let per_row = def.items_per_row.max(1) as usize;
    let grid = h[0].abs() > 0.001 && w[1].abs() > 0.001
        || (def.item_interval[0] * scale).abs() > 0.001
            && (def.item_interval[1] * scale).abs() > 0.001;
    let mut c = p;
    let mut nested = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let position = match entry.item_pos {
            Some(q) => match body {
                Some((bp, br)) => add(rotate([q[0] * dir, q[1]], br), bp),
                None => {
                    let mut q = q;
                    if flip[0] {
                        q[0] = rect.w as f32 - q[0];
                    }
                    if flip[1] {
                        q[1] = -(rect.h as f32) - q[1];
                    }
                    let mut q = add(q, top_left);
                    if rot.abs() > 0.01 {
                        q = add(rotate([q[0] - centre[0], q[1] - centre[1]], rot), centre);
                    }
                    q
                }
            },
            None => c,
        };
        let Some(ce) = world.resource::<EntityIndex>().get(entry.item) else {
            continue;
        };
        let has_body = world
            .get::<ItemRef>(ce)
            .and_then(|r| world.resource::<InventoryDefs>().0.get(r.prefab))
            .is_some_and(|d| d.has_body);
        let mut rotation = 0.0;
        if has_body {
            let mut r = def.item_rotation.to_radians();
            if entry.rotation != 0.0 {
                r = entry.rotation.to_radians();
            }
            rotation = match body {
                Some((_, br)) => r * dir + br,
                None => {
                    let r = if flip[0] != flip[1] { -r } else { r };
                    r - rot
                }
            };
        }
        world.resource_mut::<ContainedPoses>().0.insert(
            entry.item,
            ContainedPose {
                id: entry.item,
                position,
                rotation,
            },
        );
        if let Some(mut lr) = world.get_mut::<LocalRect>(ce) {
            let r = lr.0;
            lr.0 = Rect {
                x: (position[0] - r.w as f32 / 2.0) as i32,
                y: (position[1] + r.h as f32 / 2.0) as i32,
                w: r.w,
                h: r.h,
            };
        }
        if world.get::<SubIndex>(ce) != sub.as_ref() {
            crate::sim::item_bodies::set_sub(world, ce, sub.map(|s| s.0));
        }
        nested.extend(
            world
                .resource::<Inventories>()
                .owned_by(entry.item)
                .to_vec(),
        );
        let i = i + 1;
        if grid {
            c = add(c, h);
            if i % per_row == 0 {
                let row = (i / per_row) as f32;
                c = add(p, [w[0] * row, w[1] * row]);
            }
        } else {
            c = add(add(c, h), w);
        }
    }
    let key = refresh_key(world, owner);
    if let Some(cs) = world
        .resource_mut::<Inventories>()
        .inv_mut(inv)
        .container_mut()
    {
        cs.positions_dirty = false;
        cs.last_refresh = key;
    }
    world.resource_mut::<Inventories>().revision += 1;
    for n in nested {
        refresh_positions(world, n, depth + 1);
    }
}

/// The container component's update (§7.1), run by the item loop at the
/// component's position. `power` is the item's index in the power net.
pub fn update_container(world: &mut World, e: Entity, power: Option<usize>, index: usize) {
    let dt = crate::sim::clock::STEP as f32;
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    let Some(inv) = world
        .resource::<Inventories>()
        .owned_by(id)
        .get(index)
        .copied()
    else {
        return;
    };
    let (active, pending_spawn, has_signals) = {
        let store = world.resource::<Inventories>();
        let Some(c) = store.get(inv).and_then(super::Inventory::container) else {
            return;
        };
        (
            c.active,
            !c.spawned && !c.def.spawn_with_id.is_empty(),
            c.has_signal_connections,
        )
    };
    if !active {
        return;
    }
    if pending_spawn {
        spawn_contents(world, inv);
    }
    if has_signals && let Some(p) = power {
        send_signals(world, inv, p);
    }
    // 3. Location.
    let (in_character, character) = {
        let store = world.resource::<Inventories>();
        let parent = store.parent(id);
        let ch = parent.and_then(|p| store.get(p)?.owner_character());
        (ch.is_some(), ch)
    };
    let loose = EcsFacts::new(world).is_some_and(|f| f.loose_body(id));
    if in_character {
        refresh_if_needed(world, inv, id);
        if let Some(ch) = character {
            auto_inject(world, inv, id, ch, dt);
        }
    } else if loose {
        refresh_if_needed(world, inv, id);
    } else {
        let mut store = world.resource_mut::<Inventories>();
        if let Some(c) = store.inv_mut(inv).container_mut()
            && !c.has_signal_connections
            && c.effects.is_empty()
        {
            c.active = false;
            return;
        }
    }
    // 4. Effects.
    // A worn (active) wearable only: a suit held in both hands is
    // equipped but its wearable is not.
    let worn = character.is_some()
        && EcsFacts::new(world)
            .is_some_and(|f| world.resource::<Inventories>().is_worn(&f, id, None));
    let events: Vec<InventoryEvent> = {
        let store = world.resource::<Inventories>();
        let Some(f) = EcsFacts::new(world) else {
            return;
        };
        let Some(c) = store.get(inv).and_then(super::Inventory::container) else {
            return;
        };
        let mut out = Vec::new();
        for eff in c
            .effects
            .iter()
            .filter(|e| Inventories::effect_applies(&f, e))
        {
            let mut kinds = vec![EffectKind::OnActive, EffectKind::OnContaining];
            if worn {
                kinds.push(EffectKind::OnWearing);
            }
            for kind in kinds {
                out.push(InventoryEvent::ContainedEffect {
                    container: id,
                    component: c.def.component,
                    contained: eff.item,
                    kind,
                    effect: (eff.list, eff.entry, eff.effect),
                    dt,
                });
            }
        }
        out
    };
    world.resource_mut::<Inventories>().events.extend(events);
    flush_events(world);
}

fn refresh_if_needed(world: &mut World, inv: InvId, item: EntityId) {
    let Some(now) = refresh_key(world, item) else {
        return;
    };
    let last = world
        .resource::<Inventories>()
        .get(inv)
        .and_then(|i| i.container().map(|c| (c.last_refresh, c.positions_dirty)));
    let Some((last, dirty)) = last else {
        return;
    };
    let needed = dirty
        || last.is_none_or(|(p, r)| {
            let d = [now.0[0] - p[0], now.0[1] - p[1]];
            d[0] * d[0] + d[1] * d[1] > 10.0 || (r - now.1).abs() > 0.01
        });
    if needed {
        refresh_positions(world, inv, 0);
    }
}

/// Auto-injection (§7.2).
fn auto_inject(world: &mut World, inv: InvId, item: EntityId, character: EntityId, dt: f32) {
    let (enabled, threshold, slots) = {
        let store = world.resource::<Inventories>();
        let Some(i) = store.get(inv) else {
            return;
        };
        let Some(c) = i.container() else {
            return;
        };
        let any_sub = c.rules.iter().any(|r| r.auto_inject);
        if !c.def.auto_inject && !any_sub {
            return;
        }
        let items: Vec<EntityId> = if c.def.auto_inject {
            i.all_items()
        } else {
            (0..i.slots.len())
                .filter(|&s| c.rules[s].auto_inject)
                .flat_map(|s| i.slots[s].iter().copied())
                .collect()
        };
        (true, c.def.auto_inject_threshold, items)
    };
    if !enabled {
        return;
    }
    let ready = {
        let mut store = world.resource_mut::<Inventories>();
        let Some(c) = store.inv_mut(inv).container_mut() else {
            return;
        };
        c.inject_cooldown -= dt;
        c.inject_cooldown <= 0.0
    };
    if !ready {
        return;
    }
    let alive = world
        .resource::<EntityIndex>()
        .get(character)
        .and_then(|e| world.get::<Character>(e))
        .is_some_and(|c| c.alive);
    let health = world
        .get_resource::<Healths>()
        .and_then(|h| h.0.get(&character))
        .map_or(1.0, |h| {
            if h.max_vitality > 0.0 {
                h.vitality_read() / h.max_vitality
            } else {
                1.0
            }
        });
    let equipped = world
        .resource::<Inventories>()
        .has_equipped(character, item, None);
    if alive && health <= threshold && equipped {
        let mut store = world.resource_mut::<Inventories>();
        for &i in &slots {
            store
                .events
                .push(InventoryEvent::AutoInject { item: i, character });
        }
        if let Some(c) = store.inv_mut(inv).container_mut() {
            c.inject_cooldown = 1.0;
        }
        // §7.2 step 2: genes take effect.
        let index = world.resource::<EntityIndex>();
        if let Some(wearer) = index.get(character) {
            let genes: Vec<Entity> = slots.iter().filter_map(|&i| index.get(i)).collect();
            for g in genes {
                crate::sim::genetics::equip(world, g, wearer);
            }
        }
    }
}

/// The `contained_*` outputs (§7.3): texts refresh on change, all three
/// are sent every update (empty until a value changed once).
fn send_signals(world: &mut World, inv: InvId, power: usize) {
    let texts = {
        let (sum, pct, count) = {
            let Some(f) = EcsFacts::new(world) else {
                return;
            };
            let store = world.resource::<Inventories>();
            let Some(i) = store.get(inv) else {
                return;
            };
            let mut sum = 0.0f32;
            let mut pct = 0.0f32;
            let mut count = 0.0f32;
            for &item in i.slots.iter().flatten() {
                let c = f.condition(item);
                if nearly_equal(c, 0.0) {
                    continue;
                }
                let max = f.max_condition(item);
                sum += c;
                pct += if max > 0.0 { c / max * 100.0 } else { 0.0 };
                count += 1.0;
            }
            (sum, pct, count)
        };
        let mut store = world.resource_mut::<Inventories>();
        let Some(c) = store.inv_mut(inv).container_mut() else {
            return;
        };
        for (k, value) in [sum, pct, count].into_iter().enumerate() {
            if !nearly_equal(value, c.signal.values[k]) {
                c.signal.values[k] = value;
                c.signal.texts[k] = (value.trunc() as i64).to_string();
            }
        }
        c.signal.texts.clone()
    };
    for (name, text) in CONTAINED_OUTPUTS.iter().zip(texts) {
        signals::send_named(world, power, name, Signal::new(text));
    }
}

/// Runs the items' own `OnContained` / `OnNotContained` hooks (§6.3) for
/// items whose prefab has such effects.
pub(crate) fn own_effect_hooks(world: &mut World) {
    let kinds = world.query::<&ItemRef>();
    let mut events = Vec::new();
    {
        let world = &*world;
        let Some(defs) = world.get_resource::<InventoryDefs>() else {
            return;
        };
        let store = world.resource::<Inventories>();
        for &e in &world.resource::<EntityOrder>().items {
            // Asked of every item in every tick; hardly any has such effects.
            let Ok(r) = kinds.get_manual(world, e) else {
                continue;
            };
            let Some(def) = defs.0.get(r.prefab) else {
                continue;
            };
            if !def.on_contained_effects && !def.on_not_contained_effects {
                continue;
            }
            let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
                continue;
            };
            let parent = store.parent(id);
            if parent.is_some() && def.on_contained_effects {
                let character = parent.and_then(|p| store.get(p)?.owner_character());
                events.push(InventoryEvent::OwnEffect {
                    item: id,
                    contained: true,
                    character,
                });
            } else if parent.is_none() && def.on_not_contained_effects {
                events.push(InventoryEvent::OwnEffect {
                    item: id,
                    contained: false,
                    character: None,
                });
            }
        }
    }
    world.resource_mut::<Inventories>().events.extend(events);
    flush_events(world);
}

/// Builds the snapshot (cached by revision).
pub(crate) fn snapshot(world: &World) -> Arc<InventorySnapshot> {
    let Some(store) = world.get_resource::<Inventories>() else {
        return Arc::default();
    };
    if let Some(cache) = world.get_resource::<SnapshotCache>()
        && cache.0 == store.revision
        && store.revision != 0
    {
        return cache.1.clone();
    }
    Arc::new(build_snapshot(world, store))
}

fn occupied(slots: &[Vec<EntityId>]) -> Vec<SlotSnapshot> {
    slots
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.is_empty())
        .map(|(slot, items)| SlotSnapshot {
            slot,
            items: items.clone(),
        })
        .collect()
}

fn build_snapshot(world: &World, store: &Inventories) -> InventorySnapshot {
    let mut out = InventorySnapshot::default();
    for (_, inv) in store.iter() {
        match (&inv.owner, &inv.kind) {
            (Owner::Item { item, index }, _) => {
                let slots = occupied(&inv.slots);
                if !slots.is_empty() {
                    out.containers.push(ContainerSnapshot {
                        id: *item,
                        index: *index,
                        slots,
                    });
                }
            }
            (Owner::Character(id), Kind::Character(c)) => {
                out.characters.push(CharacterInventorySnapshot {
                    id: *id,
                    types: c.types.clone(),
                    slots: occupied(&inv.slots),
                });
            }
            _ => {}
        }
    }
    if let Some(poses) = world.get_resource::<ContainedPoses>() {
        let mut list: Vec<ContainedPose> = poses.0.values().copied().collect();
        list.sort_by_key(|p| p.id);
        out.positions = list;
    }
    out
}

/// Refreshes the snapshot cache (end of tick).
pub(crate) fn update_snapshot_cache(world: &mut World) {
    let revision = world.resource::<Inventories>().revision;
    if world
        .get_resource::<SnapshotCache>()
        .is_some_and(|c| c.0 == revision && revision != 0)
    {
        return;
    }
    let snap = Arc::new(build_snapshot(world, world.resource::<Inventories>()));
    world.insert_resource(SnapshotCache(revision, snap));
}

/// Runs an inventory operation on `world` with its facts, then applies the
/// events (for systems that act on inventories, e.g. interaction). `None`
/// when the inventories are not built.
pub(crate) fn with_world_inventories<R>(
    world: &mut World,
    op: impl FnOnce(&mut Inventories, &EcsFacts<'_>) -> R,
) -> Option<R> {
    if !world.contains_resource::<Inventories>() {
        return None;
    }
    let result = world.resource_scope(|world, mut store: bevy_ecs::world::Mut<Inventories>| {
        let f = EcsFacts::new(world)?;
        Some(op(&mut store, &f))
    });
    flush_events(world);
    result
}

/// The inventory of a character by its species ([`Simulation::create_character_inventory`]).
pub(crate) fn create_character_inventory(
    world: &mut World,
    prefabs: &CharacterPrefabs,
    id: EntityId,
    seed: &str,
) -> bool {
    let species = {
        let Some(e) = world.resource::<EntityIndex>().get(id) else {
            return false;
        };
        let Some(ch) = world.get::<Character>(e) else {
            return false;
        };
        ch.species.clone()
    };
    let Some(layout) = prefabs.get(&species).and_then(|p| p.inventory_layout(seed)) else {
        return false;
    };
    for e in &layout.errors {
        tracing::error!("{species}: {e}");
    }
    if !world.contains_resource::<Inventories>() {
        return false;
    }
    let mut store = world.resource_mut::<Inventories>();
    if store.character_inventory(id).is_some() {
        return false;
    }
    store.create_character(
        id,
        CharacterSlots {
            types: layout.slots,
            accessible_when_alive: layout.accessible_when_alive,
            accessible_by_owner: layout.accessible_by_owner,
        },
    );
    store.revision += 1;
    true
}

impl Simulation {
    /// Runs an inventory operation with the world's facts, then applies its
    /// events. `None` when the inventories are not built.
    pub(crate) fn with_inventories<R>(
        &mut self,
        op: impl FnOnce(&mut Inventories, &EcsFacts<'_>) -> R,
    ) -> Option<R> {
        let world = self.world_mut();
        if !world.contains_resource::<Inventories>() {
            return None;
        }
        let result = world.resource_scope(|world, mut store: bevy_ecs::world::Mut<Inventories>| {
            let f = EcsFacts::new(world)?;
            Some(op(&mut store, &f))
        });
        flush_events(world);
        result
    }

    /// The inventories (read-only).
    pub fn inventories(&self) -> Option<&Inventories> {
        self.world().get_resource::<Inventories>()
    }

    /// Creates a character's inventory from its species' `<Inventory>`
    /// element (`inventory.md` §6.1; the element is picked with `seed`,
    /// `character-health.md` §2.1). The character file's `<item>` children
    /// are spawn requests for the entity spawner (not created here).
    /// Returns false for unknown characters, species without an inventory,
    /// or when it already exists.
    pub fn create_character_inventory(
        &mut self,
        prefabs: &CharacterPrefabs,
        id: EntityId,
        seed: &str,
    ) -> bool {
        create_character_inventory(self.world_mut(), prefabs, id, seed)
    }

    /// Picks an item up with its first usable pickable component
    /// (`inventory.md` §7.3; timed picks are the caller's).
    pub fn pick_item(&mut self, character: EntityId, item: EntityId) -> bool {
        self.with_inventories(|s, f| {
            let components: Vec<usize> = f
                .def(item)
                .map(|d| {
                    d.pickables
                        .iter()
                        .filter(|p| p.error.is_none())
                        .map(|p| p.component)
                        .collect()
                })
                .unwrap_or_default();
            components
                .into_iter()
                .any(|c| s.pick(f, character, item, c))
        })
        .unwrap_or(false)
    }

    /// Puts an item into a character's inventory automatically with slot
    /// combinations (`inventory.md` §6.4; `None` = the item's allowed
    /// slots).
    pub fn put_in_character(
        &mut self,
        character: EntityId,
        item: EntityId,
        combinations: Option<&[u32]>,
        user: Option<EntityId>,
    ) -> bool {
        self.with_inventories(|s, f| {
            let Some(inv) = s.character_inventory(character) else {
                return false;
            };
            s.put_auto(f, item, inv, user, combinations, PutOptions::default())
        })
        .unwrap_or(false)
    }

    /// Puts an item into the `index`-th container of `container`
    /// automatically (`item-containers.md` §5.2).
    pub fn put_in_container(
        &mut self,
        container: EntityId,
        index: usize,
        item: EntityId,
        user: Option<EntityId>,
    ) -> bool {
        self.with_inventories(|s, f| {
            let Some(&inv) = s.owned_by(container).get(index) else {
                return false;
            };
            if !s.is_container(inv) {
                return false;
            }
            s.put_auto(f, item, inv, user, None, PutOptions::default())
        })
        .unwrap_or(false)
    }

    /// Puts an item into a slot of an inventory (`inventory.md` §4.4,
    /// §6.6): with swapping and combining as `options` say.
    pub fn put_item_at(
        &mut self,
        inv: InvId,
        slot: usize,
        item: EntityId,
        options: PutOptions,
    ) -> bool {
        self.with_inventories(|s, f| {
            if s.get(inv).is_none() {
                return false;
            }
            s.put_at(f, item, inv, slot, options)
        })
        .unwrap_or(false)
    }

    /// Takes the stack of a slot apart (`inventory.md` §12.1): the items a
    /// drag takes: the whole stack, the upper half (`half`) or one item.
    pub fn take_from_slot(&self, inv: InvId, slot: usize, amount: TakeAmount) -> Vec<EntityId> {
        let Some(stack) = self
            .inventories()
            .and_then(|s| s.get(inv))
            .and_then(|i| i.slots.get(slot))
        else {
            return Vec::new();
        };
        match amount {
            TakeAmount::All => stack.clone(),
            TakeAmount::Half => stack[stack.len() / 2..].to_vec(),
            TakeAmount::One => stack.first().copied().into_iter().collect(),
        }
    }

    /// Combines `item` into `target` (`inventory.md` §9).
    pub fn combine_items(
        &mut self,
        target: EntityId,
        item: EntityId,
        user: Option<EntityId>,
    ) -> bool {
        self.with_inventories(|s, f| s.combine(f, target, item, user))
            .unwrap_or(false)
    }

    /// Drops an item (`inventory.md` §8.1).
    pub fn drop_item(&mut self, item: EntityId, dropper: Option<EntityId>) -> bool {
        self.with_inventories(|s, f| {
            let was = s.parent(item).is_some();
            s.drop_item(f, item, dropper, true, false);
            was && s.parent(item).is_none()
        })
        .unwrap_or(false)
    }

    /// The character unequip action (`inventory.md` §6.9).
    pub fn unequip_item(&mut self, character: EntityId, item: EntityId) -> bool {
        self.with_inventories(|s, f| s.unequip(f, character, item))
            .unwrap_or(false)
    }

    /// Equips an item into the character's slots for spawning equipped
    /// (`inventory.md` §6.10).
    ///
    /// This is job gear's `equip="true"`, not the player taking an item in
    /// hand: an item with a `Wearable` goes only to that wearable's slots,
    /// so a two-handed gun that also has `<Wearable slots="Bag">` (vanilla
    /// `hmg`, `assaultrifle`, …) ends up worn on the back and is not held.
    /// Use [`Simulation::hold_item`] to put an item into the hands.
    pub fn equip_item(&mut self, character: EntityId, item: EntityId) -> bool {
        // Bots do not put away what they came with in their hands.
        if let Some(e) = crate::sim::ai::items::entity_of(self.world(), item) {
            self.world_mut()
                .entity_mut(e)
                .insert(crate::sim::ai::unequip::StaysEquipped);
        }
        self.with_inventories(|s, f| {
            let Some(inv) = s.character_inventory(character) else {
                return false;
            };
            let Some(def) = f.def(item) else {
                return false;
            };
            let slots = Inventories::equip_slots(def);
            let opts = PutOptions {
                allow_replace_limb: true,
                ..PutOptions::default()
            };
            s.put_auto(f, item, inv, None, Some(&slots), opts)
        })
        .unwrap_or(false)
    }

    /// Puts what a character wears into their general slots.
    pub fn take_off_item(&mut self, character: EntityId, item: EntityId) -> bool {
        self.with_inventories(|s, f| {
            let Some(inv) = s.character_inventory(character) else {
                return false;
            };
            let any = [abyssal_content::prefabs::inventory::slot::ANY];
            s.put_auto(f, item, inv, None, Some(&any), PutOptions::default())
        })
        .unwrap_or(false)
    }

    /// Takes an item into the character's hands the way a player does:
    /// an item that is not directly in the character's inventory is first
    /// put there automatically (§6.4 with its allowed slots), then the
    /// player's equip action runs (`inventory.md` §12.3 *Equip*: the empty
    /// allowed limb slots from the last one down, then occupied hands are
    /// freed). Returns true when the item is then held (§6.9 held items);
    /// an item that cannot be held may still have been placed or worn.
    pub fn hold_item(&mut self, character: EntityId, item: EntityId) -> bool {
        self.with_inventories(|s, f| {
            let Some(inv) = s.character_inventory(character) else {
                return false;
            };
            if s.held_items(character).contains(&item) {
                return true;
            }
            if s.parent(item) != Some(inv) {
                let opts = PutOptions {
                    user: Some(character),
                    ..PutOptions::default()
                };
                s.put_auto(f, item, inv, Some(character), None, opts);
            }
            if !s.held_items(character).contains(&item) {
                s.quick_equip(f, item, inv);
            }
            s.held_items(character).contains(&item)
        })
        .unwrap_or(false)
    }

    /// [`Simulation::carried_item`], but not one in a container.
    pub fn item_in_slots(&self, character: EntityId, identifier: &str) -> Option<EntityId> {
        let store = self.inventories()?;
        let own = store.character_inventory(character)?;
        let found = self.carried_item(character, identifier);
        found.filter(|i| store.parent(*i) == Some(own))
    }

    /// Whether a character can get an item of this prefab into the hands:
    /// what they hold can be put away and there is room for it, unless they
    /// carry such an item already.
    pub fn has_hands_for(&self, character: EntityId, identifier: &str) -> bool {
        let world = self.world();
        let Some((store, f)) = world
            .get_resource::<Inventories>()
            .zip(EcsFacts::new(world))
        else {
            return false;
        };
        let held = store.held_items(character);
        if held.is_empty() {
            return true;
        }
        let own = store.character_inventory(character);
        let room = own.and_then(|i| store.get(i)).is_some_and(|i| {
            let mut slots = i.slots.iter().enumerate();
            slots.any(|(k, s)| s.is_empty() && i.slot_type(k) == Some(super::slot::ANY))
        });
        !held.iter().any(|i| store.stuck_in_hand(&f, *i))
            && (room || self.item_in_slots(character, identifier).is_some())
    }

    /// Hooks of the current tick (status effects, spawn requests, equip
    /// state).
    pub fn inventory_hooks(&self) -> &[InventoryEvent] {
        self.world()
            .get_resource::<InventoryHooks>()
            .map_or(&[], |h| h.events.as_slice())
    }

    /// Slot types for convenience in tests and UI code.
    pub fn character_slot_types(&self, character: EntityId) -> Vec<u32> {
        self.inventories()
            .and_then(|s| s.get(s.character_inventory(character)?))
            .and_then(|i| match &i.kind {
                Kind::Character(c) => Some(c.types.clone()),
                Kind::Item(_) => None,
            })
            .unwrap_or_default()
    }

    /// Inventory contents for the client.
    pub fn inventory_snapshot(&self) -> Arc<InventorySnapshot> {
        snapshot(self.world())
    }
}

/// How much of a slot a drag takes (`inventory.md` §12.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeAmount {
    /// The whole stack.
    All,
    /// The stack minus its first ⌊n/2⌋ items.
    Half,
    /// The first item.
    One,
}
