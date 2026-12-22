// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Held shields have a body of their own: others cannot walk through it and
//! shots stop at it.
//!
//! Rules: `docs/specs/holdable.md` §6.5.

use abyssal_core::collections::HashMap;

use abyssal_physics::{BodyDef, BodyHandle, BodyType, Filter, FixtureDef, NoListener, Vec2};
use bevy_ecs::prelude::{Entity, Resource, World};

use super::HeldPose;
use crate::level_bodies::PUSHER_TAG;
use crate::physics::{DISPLAY_TO_SIM, category};
use crate::sim::Physics;
use crate::sim::weapons::{Weapon, WeaponLibrary, gid};

/// The body of one shield.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pusher {
    /// The body.
    pub body: BodyHandle,
    /// Who holds the shield: it does not block them.
    pub holder: Entity,
    space: Option<usize>,
}

/// The shields that are held now, by item.
#[derive(Resource, Debug, Default)]
pub(crate) struct Pushers(pub HashMap<Entity, Pusher>);

/// Puts the body where the shield is held; a holder who is out of action
/// blocks nobody.
pub(crate) fn place(world: &mut World, item: Entity, holder: Entity, pose: HeldPose, able: bool) {
    if !able {
        remove(world, item);
        return;
    }
    let known = world
        .get_resource::<Pushers>()
        .and_then(|p| p.0.get(&item).copied());
    if let Some(p) = known {
        if p.holder == holder && p.space == pose.space {
            if let Some(mut physics) = world.get_resource_mut::<Physics>() {
                let solver = physics.0.solver_mut();
                let _ = solver.set_transform(p.body, pose.position, pose.angle);
            }
            return;
        }
        remove(world, item);
    }
    let Some(body) = create(world, item, pose) else {
        return;
    };
    world
        .get_resource_or_insert_with(Pushers::default)
        .0
        .insert(
            item,
            Pusher {
                body,
                holder,
                space: pose.space,
            },
        );
}

fn create(world: &mut World, item: Entity, pose: HeldPose) -> Option<BodyHandle> {
    let id = gid(world, item)?;
    let prefab = world.get::<Weapon>(item)?.prefab;
    let facts = world.get_resource::<WeaponLibrary>()?.facts.get(prefab)?;
    let (spec, scale) = (facts.body.clone()?, facts.scale);
    let [w, h, r] = [spec.width, spec.height, spec.radius].map(|v| v * scale * DISPLAY_TO_SIM);
    let shapes = crate::physics::body_shapes(w, h, r, Vec2::ZERO).ok()?;
    let density = crate::physics::item_density(&spec, id);
    let mut physics = world.get_resource_mut::<Physics>()?;
    let solver = physics.0.solver_mut();
    let tag = PUSHER_TAG | u64::from(id.0);
    let body = solver
        .create_body(&BodyDef {
            body_type: BodyType::Dynamic,
            position: pose.position,
            angle: pose.angle,
            gravity_scale: 0.0,
            user_data: tag,
            ..BodyDef::default()
        })
        .ok()?;
    for shape in shapes {
        let mut def = FixtureDef::new(shape).density(density).filter(Filter {
            categories: category::ITEM_BLOCKING,
            mask: category::CHARACTER | category::PROJECTILE,
            group: 0,
        });
        def.user_data = tag;
        if let Err(e) = solver.create_fixture(body, def) {
            tracing::warn!("shield body of item {}: {e}", id.0);
        }
    }
    Some(body)
}

/// The shield is put away.
pub(crate) fn remove(world: &mut World, item: Entity) {
    let gone = world
        .get_resource_mut::<Pushers>()
        .and_then(|mut p| p.0.remove(&item));
    if let Some(p) = gone
        && let Some(mut physics) = world.get_resource_mut::<Physics>()
    {
        let _ = physics.0.solver_mut().destroy_body(p.body, &mut NoListener);
    }
}

/// The bodies of the shields a character holds: its own shots pass them.
pub(crate) fn held_by(world: &World, holder: Entity) -> Vec<BodyHandle> {
    world.get_resource::<Pushers>().map_or_else(Vec::new, |p| {
        let mut own: Vec<(Entity, BodyHandle)> =
            p.0.iter()
                .filter(|(_, p)| p.holder == holder)
                .map(|(e, p)| (*e, p.body))
                .collect();
        own.sort_by_key(|(e, _)| *e);
        own.into_iter().map(|(_, b)| b).collect()
    })
}
