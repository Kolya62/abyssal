// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lamps plants can live on.
//! Rules: `docs/specs/growables.md` §2.4, §10.

use abyssal_content::prefabs::ItemPrefab;
use bevy_ecs::prelude::{Entity, Resource, World};

use crate::sim::effects::target::item_world_position;
use crate::sim::inventory::Placements;
use crate::sim::lights::ItemLights;
use crate::sim::misc_items::{f32_attr, vec2_attr};
use crate::sim::power::PowerNet;
use crate::sim::weapons::gid;
use crate::sim::{ItemCondition, SubIndex};

/// A lamp with plant light.
#[derive(Debug, Clone, Copy)]
struct Lamp {
    item: Entity,
    component: usize,
    amount: f32,
    range: f32,
    offset: [f32; 2],
}

/// Every lamp with plant light, in the order the items were created.
#[derive(Resource, Debug, Default)]
pub struct PlantLamps(Vec<Lamp>);

/// A shining lamp.
#[derive(Debug, Clone, Copy)]
pub(super) struct Shine {
    /// World position (px).
    pub position: [f32; 2],
    /// Plant light at the lamp.
    pub amount: f32,
}

/// Registers the lamps of an item that was loaded or created.
pub(super) fn register(
    world: &mut World,
    e: Entity,
    prefab: &ItemPrefab,
    record: &crate::entities::Item,
) {
    for light in &prefab.lights {
        let k = light.component;
        let Some(el) = prefab.components.get(k).map(|c| &c.element) else {
            continue;
        };
        let saved = record.components.get(k).and_then(Option::as_ref);
        let amount = f32_attr(el, saved, "plantlight", 0.0);
        if amount > 0.0 {
            world
                .get_resource_or_insert_with(PlantLamps::default)
                .0
                .push(Lamp {
                    item: e,
                    component: k,
                    amount,
                    range: f32_attr(el, saved, "range", light.range).clamp(0.0, 4096.0),
                    offset: vec2_attr(el, saved, "lightoffset", light.offset),
                });
        }
    }
}

/// The lamps of a submarine that shine now, and how far.
pub(super) fn shining(world: &World, sub: Option<usize>) -> impl Iterator<Item = (Shine, f32)> {
    let lamps = world
        .get_resource::<PlantLamps>()
        .map_or(&[][..], |l| l.0.as_slice());
    lamps.iter().filter_map(move |l| {
        if world.get_entity(l.item).is_err() || world.get::<SubIndex>(l.item).map(|s| s.0) != sub {
            return None;
        }
        let state = world
            .get::<ItemLights>(l.item)?
            .0
            .iter()
            .find(|s| s.component == l.component)?;
        let net = world.get_resource::<PowerNet>()?;
        let on = net.devices().get(state.device?)?.is_active()
            && state.brightness > 0.0
            && world
                .get::<ItemCondition>(l.item)
                .is_none_or(|c| c.value > 0.0);
        if !on {
            return None;
        }
        let id = gid(world, l.item)?;
        let flipped = world
            .get_resource::<Placements>()
            .and_then(|p| p.0.get(&id))
            .map_or([false; 2], |p| p.flipped);
        let sign = |f: bool| if f { -1.0 } else { 1.0 };
        let c = item_world_position(world, l.item);
        let position = [
            c[0] + l.offset[0] * sign(flipped[0]),
            c[1] + l.offset[1] * sign(flipped[1]),
        ];
        Some((
            Shine {
                position,
                amount: l.amount,
            },
            l.range,
        ))
    })
}
