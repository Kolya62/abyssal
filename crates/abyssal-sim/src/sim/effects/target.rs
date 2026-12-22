// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Effect targets and the geometry effects read: world positions, hulls,
//! property objects, removal.
//! Rules: `docs/specs/status-effects.md` §1.1 (targets), §4.8 (validity),
//! §4.9 (nearby search), §4.11 (property objects), §5.4 (positions).

use abyssal_content::status_effects::StatusEffectDef;
use bevy_ecs::prelude::{Entity, Resource, World};

use crate::sim::characters::ragdoll::pose;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::components::{GameId, ItemRef, LocalRect, Physics, StructureRef, SubIndex};
use crate::sim::inventory::{ContainedPoses, Inventories};
use crate::sim::machines::hulls::{HullRect, find_item_hull};
use crate::sim::water::{HullState, SubFrames};
use crate::sim::{EntityIndex, EntityOrder};
use crate::{EntityId, physics::SIM_TO_DISPLAY};

/// A property bag an effect acts on (§1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    /// An item.
    Item(Entity),
    /// Component `k` (prefab component order) of an item.
    Component(Entity, u16),
    /// A character.
    Character(Entity),
    /// Limb `k` of a character's ragdoll.
    Limb(Entity, u16),
    /// A hull.
    Hull(Entity),
    /// A structure.
    Structure(Entity),
}

impl Target {
    /// The entity behind the target (the item for components, the
    /// character for limbs).
    pub fn entity(self) -> Entity {
        match self {
            Self::Item(e)
            | Self::Component(e, _)
            | Self::Character(e)
            | Self::Limb(e, _)
            | Self::Hull(e)
            | Self::Structure(e) => e,
        }
    }

    /// The item of an item or component target.
    pub fn item(self) -> Option<Entity> {
        match self {
            Self::Item(e) | Self::Component(e, _) => Some(e),
            _ => None,
        }
    }

    /// The character of a character or limb target.
    pub fn character(self) -> Option<Entity> {
        match self {
            Self::Character(e) | Self::Limb(e, _) => Some(e),
            _ => None,
        }
    }

    /// Whether the target is an entity in the original's sense (items,
    /// characters, hulls, structures; not components or limbs).
    pub fn is_entity(self) -> bool {
        matches!(
            self,
            Self::Item(_) | Self::Character(_) | Self::Hull(_) | Self::Structure(_)
        )
    }
}

/// Hull rectangles for item hull lookups (hulls do not move in their
/// submarine).
#[derive(Resource, Debug, Default, Clone)]
pub struct HullRects(pub Vec<HullRect>);

/// The world position of a submarine's origin (its frame).
pub(crate) fn sub_origin(world: &World, sub: usize) -> [f32; 2] {
    world
        .get_resource::<Physics>()
        .and_then(|p| p.0.submarine_world_position(sub))
        .or_else(|| {
            world
                .get_resource::<SubFrames>()
                .and_then(|f| f.world.get(sub).copied())
        })
        .unwrap_or([0.0; 2])
}

/// The hidden → world offset of an optional submarine (characters' bodies
/// live in hidden frames).
fn sub_position(world: &World, sub: Option<usize>) -> [f32; 2] {
    let Some(s) = sub else {
        return [0.0; 2];
    };
    let w = sub_origin(world, s);
    let h = world
        .get_resource::<Physics>()
        .and_then(|p| p.0.hidden_position(s))
        .or_else(|| {
            world
                .get_resource::<SubFrames>()
                .and_then(|f| f.hidden.get(s).copied())
        })
        .unwrap_or([0.0; 2]);
    [w[0] - h[0], w[1] - h[1]]
}

/// An item's game id.
pub(crate) fn game_id(world: &World, e: Entity) -> Option<EntityId> {
    world
        .get::<GameId>(e)
        .map(|g| g.0)
        .or_else(|| world.get::<Character>(e).map(|c| c.id))
}

/// An item's position in its submarine's frame (sub-local): that of its
/// body while it flies or sticks somewhere, else its place in a container
/// or its rectangle's centre.
pub(crate) fn item_local_position(world: &World, e: Entity) -> Option<[f32; 2]> {
    let id = game_id(world, e)?;
    if let Some((p, _)) = crate::sim::weapons::own_body_pose(world, e) {
        return Some(p);
    }
    if let Some(p) = world
        .get_resource::<ContainedPoses>()
        .and_then(|c| c.0.get(&id))
    {
        return Some(p.position);
    }
    world.get::<LocalRect>(e).map(|r| r.0.center())
}

/// An item's world position.
pub(crate) fn item_world_position(world: &World, e: Entity) -> [f32; 2] {
    // Outside every submarine the rectangle is in world coordinates.
    let o = world
        .get::<SubIndex>(e)
        .map_or([0.0; 2], |s| sub_origin(world, s.0));
    let p = item_local_position(world, e).unwrap_or([0.0; 2]);
    [o[0] + p[0], o[1] + p[1]]
}

/// The hull an item is in (§2.1 of `pumps-vents-oxygen.md`).
pub(crate) fn item_hull(world: &World, e: Entity) -> Option<Entity> {
    let sub = world.get::<SubIndex>(e)?.0;
    let p = item_local_position(world, e)?;
    let rects = world.get_resource::<HullRects>()?;
    find_item_hull(&rects.0, sub, p)
}

/// A character's world position (its collider).
pub(crate) fn character_world_position(world: &World, e: Entity) -> Option<[f32; 2]> {
    let rd = world.get::<Ragdoll>(e)?;
    let physics = world.get_resource::<Physics>()?;
    let p = rd.collider_pose(physics.0.solver())?;
    let o = sub_position(world, rd.sub);
    Some([
        p.position.x * SIM_TO_DISPLAY + o[0],
        p.position.y * SIM_TO_DISPLAY + o[1],
    ])
}

/// A limb's world position.
pub(crate) fn limb_world_position(world: &World, e: Entity, limb: u16) -> Option<[f32; 2]> {
    let rd = world.get::<Ragdoll>(e)?;
    let l = rd.limbs.get(limb as usize)?;
    let physics = world.get_resource::<Physics>()?;
    let p = pose(physics.0.solver(), l.body);
    let o = sub_position(world, rd.sub);
    Some([
        p.position.x * SIM_TO_DISPLAY + o[0],
        p.position.y * SIM_TO_DISPLAY + o[1],
    ])
}

/// A hull's centre in world px.
fn hull_world_position(world: &World, e: Entity) -> Option<[f32; 2]> {
    let h = world.get::<HullState>(e)?;
    let o = sub_origin(world, h.sub);
    let c = h.rect.center();
    Some([o[0] + c[0], o[1] + c[1]])
}

/// The world position of any entity (§5.4 step 1).
pub(crate) fn entity_position(world: &World, e: Entity) -> Option<[f32; 2]> {
    if world.get::<Character>(e).is_some() {
        return character_world_position(world, e);
    }
    if world.get::<ItemRef>(e).is_some() {
        return Some(item_world_position(world, e));
    }
    if world.get::<HullState>(e).is_some() {
        return hull_world_position(world, e);
    }
    if world.get::<StructureRef>(e).is_some() {
        let sub = world.get::<SubIndex>(e).map_or(0, |s| s.0);
        let o = sub_origin(world, sub);
        let c = world.get::<LocalRect>(e)?.0.center();
        return Some([o[0] + c[0], o[1] + c[1]]);
    }
    None
}

/// The world position of a target.
pub(crate) fn target_position(world: &World, t: Target) -> Option<[f32; 2]> {
    match t {
        Target::Limb(e, k) => limb_world_position(world, e, k),
        other => entity_position(world, other.entity()),
    }
}

/// The current hull of an entity (character: its ragdoll's hull).
pub(crate) fn entity_hull(world: &World, e: Entity) -> Option<Entity> {
    if let Some(rd) = world.get::<Ragdoll>(e) {
        return rd.hull;
    }
    if world.get::<ItemRef>(e).is_some() {
        return item_hull(world, e);
    }
    if world.get::<HullState>(e).is_some() {
        return Some(e);
    }
    None
}

/// The hull containing a world point (world-space search, list order).
pub(crate) fn hull_at(world: &World, p: [f32; 2]) -> Option<Entity> {
    let rects = world.get_resource::<HullRects>()?;
    rects.0.iter().find_map(|h| {
        let o = sub_origin(world, h.sub);
        let local = [p[0] - o[0], p[1] - o[1]];
        find_item_hull(std::slice::from_ref(h), h.sub, local)
    })
}

/// Whether the entity behind a target is gone.
pub(crate) fn removed(world: &World, t: Target) -> bool {
    let e = t.entity();
    if world.get_entity(e).is_err() {
        return true;
    }
    match t {
        Target::Character(_) => world.get::<Character>(e).is_none_or(|c| c.removed),
        Target::Limb(_, k) => {
            world.get::<Character>(e).is_none_or(|c| c.removed)
                || world
                    .get::<Ragdoll>(e)
                    .is_none_or(|rd| rd.limbs.len() <= k as usize)
        }
        _ => false,
    }
}

/// An item's property objects: the item, then each component in prefab
/// order (§4.11).
pub(crate) fn property_objects(world: &World, item: Entity, out: &mut Vec<Target>) {
    out.push(Target::Item(item));
    let n = component_count(world, item);
    for k in 0..n {
        out.push(Target::Component(item, k as u16));
    }
}

/// Number of prefab components of an item.
pub(crate) fn component_count(world: &World, item: Entity) -> usize {
    world
        .get::<ItemRef>(item)
        .and_then(|r| {
            world
                .get_resource::<ComponentNames>()?
                .0
                .get(r.prefab)
                .map(Vec::len)
        })
        .unwrap_or(0)
}

/// Element name of an item's component `k` as written.
pub(crate) fn component_name(world: &World, item: Entity, k: u16) -> Option<String> {
    let prefab = world.get::<ItemRef>(item)?.prefab;
    world
        .get_resource::<ComponentNames>()
        .and_then(|n| n.0.get(prefab))
        .and_then(|list| list.get(k as usize).cloned())
}

/// Element names of every item prefab's components, by prefab index.
#[derive(Resource, Debug, Default, Clone)]
pub struct ComponentNames(pub Vec<Vec<String>>);

/// The item that holds an item in one of its containers.
pub(crate) fn container_item(world: &World, item: Entity) -> Option<Entity> {
    let id = game_id(world, item)?;
    let store = world.get_resource::<Inventories>()?;
    let owner = store.container_of(id)?;
    world.resource::<EntityIndex>().get(owner)
}

/// Items in an item's own containers, in inventory order (all
/// containers; recursively when asked).
pub(crate) fn contained_items(world: &World, item: Entity, recursive: bool, out: &mut Vec<Entity>) {
    let Some(id) = game_id(world, item) else {
        return;
    };
    let Some(store) = world.get_resource::<Inventories>() else {
        return;
    };
    let index = world.resource::<EntityIndex>();
    for &inv in store.owned_by(id) {
        let Some(i) = store.get(inv) else { continue };
        if i.owner_item() != Some(id) {
            continue;
        }
        for c in i.all_items() {
            if let Some(e) = index.get(c) {
                out.push(e);
                if recursive {
                    contained_items(world, e, true, out);
                }
            }
        }
    }
}

/// The slot of `item` in the first container of `owner` that holds it.
pub(crate) fn slot_in(world: &World, owner: Entity, item: Entity) -> Option<usize> {
    let (oid, iid) = (game_id(world, owner)?, game_id(world, item)?);
    let store = world.get_resource::<Inventories>()?;
    store
        .owned_by(oid)
        .iter()
        .filter_map(|&inv| store.get(inv))
        .find_map(|i| i.find(iid))
}

/// Items of a character's inventory (any slot).
pub(crate) fn character_items(world: &World, character: Entity) -> Vec<Entity> {
    let Some(id) = game_id(world, character) else {
        return Vec::new();
    };
    let Some(store) = world.get_resource::<Inventories>() else {
        return Vec::new();
    };
    let index = world.resource::<EntityIndex>();
    store
        .character_inventory(id)
        .and_then(|inv| store.get(inv))
        .map(|i| {
            i.all_items()
                .into_iter()
                .filter_map(|c| index.get(c))
                .collect()
        })
        .unwrap_or_default()
}

/// The nearby search (§4.9): characters and/or items within `range` of
/// `center`.
pub(crate) fn nearby(
    world: &World,
    def: &StatusEffectDef,
    center: [f32; 2],
    out: &mut Vec<Target>,
) {
    use abyssal_content::status_effects::TargetFlags as F;
    let r = def.range;
    if r <= 0.0 {
        return;
    }
    let shared = def.only_shared_hull.then(|| hull_at(world, center));
    let within = |p: [f32; 2]| {
        let (dx, dy) = ((p[0] - center[0]).abs(), (p[1] - center[1]).abs());
        dx <= r && dy <= r && dx * dx + dy * dy < r * r
    };
    let order = world.resource::<EntityOrder>();
    if def.targets.any(F::NEARBY_CHARACTERS) {
        for &e in &order.characters {
            let Some(ch) = world.get::<Character>(e) else {
                continue;
            };
            if !ch.enabled || ch.removed {
                continue;
            }
            let Some(p) = character_world_position(world, e) else {
                continue;
            };
            if !within(p) || !super::apply::valid(world, def, Target::Character(e)) {
                continue;
            }
            if let Some(h) = shared
                && entity_hull(world, e) != h
            {
                continue;
            }
            out.push(Target::Character(e));
        }
    }
    if def.targets.any(F::NEARBY_ITEMS) {
        for &e in &order.items {
            let p = item_world_position(world, e);
            if !within(p) || !super::apply::valid(world, def, Target::Item(e)) {
                continue;
            }
            if let Some(h) = shared
                && item_hull(world, e) != h
            {
                continue;
            }
            // The powered-list fast path visits each item once too; the
            // item list order is used for both (UNVERIFIED difference only
            // in order for powered items).
            if out.iter().any(|t| t.item() == Some(e)) {
                continue;
            }
            property_objects(world, e, out);
        }
    }
}
