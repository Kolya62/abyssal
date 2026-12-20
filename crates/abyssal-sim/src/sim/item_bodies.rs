// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Free item bodies created and destroyed at runtime: items spawned in the
//! world (fabricator outputs, status-effect spawns, debug spawns), items
//! dropped that were loaded without a body (inside a container, attached to
//! a wall), projectiles that came to rest (their weapon-owned body is
//! handed over so they can be picked up again), and attached items (which
//! lose their body).
//!
//! Rules: `docs/specs/physics.md` §3.2 (item bodies: shape, density,
//! filter), §6.5 (items live in their submarine's hidden space);
//! `docs/specs/holdable.md` §8.3 (attaching removes the body), §8.6, §10
//! (dropping gives the original body back); `docs/specs/inventory.md` §8.3.
//!
//! Items outside every submarine have no free body in Abyssal yet (the scene
//! keeps item bodies per submarine); such items are created without one.

use bevy_ecs::prelude::{Entity, World};

use crate::EntityId;
use crate::physics::item_body_filter;
use crate::sim::weapons::WeaponLibrary;
use crate::sim::{EntityIndex, ItemCondition, ItemRef, LocalRect, Physics, SubIndex};

/// Gives the item a free body at its rect centre (or `at`, sub-local
/// display units) when its prefab has a `<Body>` and it has none. Returns
/// whether the item has a free body afterwards.
pub fn ensure_body(world: &mut World, id: EntityId, at: Option<[f32; 2]>, angle: f32) -> bool {
    if world
        .get_resource::<Physics>()
        .is_some_and(|p| p.0.body(id).is_some())
    {
        return true;
    }
    let Some(e) = world.get_resource::<EntityIndex>().and_then(|i| i.get(id)) else {
        return false;
    };
    let Some(sub) = world.get::<SubIndex>(e).map(|s| s.0) else {
        return false;
    };
    let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) else {
        return false;
    };
    let Some(facts) = world
        .get_resource::<WeaponLibrary>()
        .and_then(|l| l.facts.get(prefab).cloned())
    else {
        return false;
    };
    let Some(spec) = facts.body else {
        return false;
    };
    let scale = crate::sim::weapons::item_scale(world, e);
    let condition = world.get::<ItemCondition>(e).map_or(100.0, |c| c.value);
    let d = &facts.durability;
    let damageable =
        d.damaged_by_projectiles || d.damaged_by_melee_weapons || d.damaged_by_repair_tools;
    let filter = item_body_filter(&spec, damageable, condition);
    let centre = match at {
        Some(p) => p,
        None => match world.get::<LocalRect>(e) {
            Some(r) => r.0.center(),
            None => return false,
        },
    };
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return false;
    };
    match physics
        .0
        .add_item_body(id, sub, &spec, scale, filter, centre, angle)
    {
        Ok(_) => true,
        Err(err) => {
            tracing::warn!("item {}: runtime body: {err}", id.0);
            false
        }
    }
}

/// Destroys the item's free body (if any).
pub fn remove_body(world: &mut World, id: EntityId) {
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        physics.0.remove_item_body(id);
    }
}

/// Moves the item's rect so its centre is at `centre` (sub-local px).
pub fn center_rect(world: &mut World, e: Entity, centre: [f32; 2]) {
    if let Some(mut r) = world.get_mut::<LocalRect>(e) {
        let (w, h) = (r.0.w, r.0.h);
        r.0.x = (centre[0] - w as f32 / 2.0).round() as i32;
        r.0.y = (centre[1] + h as f32 / 2.0).round() as i32;
    }
}

/// Hands a weapon-owned body (a projectile or thrown item that came to
/// rest) over to the item's free body at the same transform and velocity,
/// so the item can be picked up again. Bodies in world space (outside
/// every submarine) are kept: free bodies live in submarines only.
pub fn adopt_weapon_body(world: &mut World, e: Entity) -> bool {
    let Some(own) = world
        .get::<crate::sim::weapons::Weapon>(e)
        .and_then(|w| w.body)
    else {
        return false;
    };
    let Some(sub) = own.space else {
        return false;
    };
    let Some(id) = world.get::<crate::sim::GameId>(e).map(|g| g.0) else {
        return false;
    };
    let Some((p, a, v, w, hidden)) = world.get_resource::<Physics>().and_then(|ph| {
        let b = ph.0.solver().body(own.handle)?;
        Some((
            b.position(),
            b.angle(),
            b.linear_velocity(),
            b.angular_velocity(),
            ph.0.hidden_position(sub)?,
        ))
    }) else {
        return false;
    };
    let centre = [
        p.x * crate::physics::SIM_TO_DISPLAY - hidden[0],
        p.y * crate::physics::SIM_TO_DISPLAY - hidden[1],
    ];
    crate::sim::weapons::spawn::destroy_body(world, own.handle);
    if let Some(mut w) = world.get_mut::<crate::sim::weapons::Weapon>(e) {
        w.body = None;
    }
    world.entity_mut(e).insert(SubIndex(sub));
    center_rect(world, e, centre);
    if !ensure_body(world, id, Some(centre), a) {
        return false;
    }
    if let Some(mut ph) = world.get_resource_mut::<Physics>()
        && let Some(b) = ph.0.body(id)
    {
        let s = ph.0.solver_mut();
        let _ = s.set_linear_velocity(b, v);
        let _ = s.set_angular_velocity(b, w);
    }
    true
}
