// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! How an infection starts: spore trigger attempts, infecting a pump, the
//! console command, and creating a flora.
//!
//! Rules: `docs/specs/ballast-flora.md` §3 (sources, attempt, infecting a
//! pump, console), §4 (creation and the root).

use std::sync::Arc;

use abyssal_core::random;
use bevy_ecs::prelude::{Entity, World};

use super::{DT, Flora, Floras, gid, rng};
use crate::EntityId;
use crate::sim::machines::PumpState;
use crate::sim::power::PowerNet;
use crate::sim::water::HullState;
use crate::sim::{EntityOrder, ItemCondition, SubIndex};

/// Why the console could not infect.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InfectError {
    /// No ballast pump without a flora in a hull.
    #[error("no ballast pump to infect")]
    NoPump,
    /// No prefab with that identifier.
    #[error("no ballast flora prefab \"{0}\"")]
    UnknownPrefab(String),
    /// No prefab is loaded at all.
    #[error("no ballast flora prefabs")]
    NoPrefabs,
    /// The pump could not be infected.
    #[error("the pump could not be infected")]
    Failed,
}

/// The submarine and the subs docked to it of the same type.
fn same_type_subs(world: &World, sub: usize) -> Vec<usize> {
    let connected = world
        .get_resource::<crate::sim::docking::DockedSubs>()
        .map_or_else(|| vec![sub], |d| d.connected(sub));
    let Some(floras) = world.get_resource::<Floras>() else {
        return vec![sub];
    };
    let own = floras.sub_types.get(sub).cloned().unwrap_or_default();
    connected
        .into_iter()
        .filter(|&s| {
            s == sub
                || floras
                    .sub_types
                    .get(s)
                    .is_some_and(|t| t.eq_ignore_ascii_case(&own))
        })
        .collect()
}

fn has_ballast_tag(world: &World, item: Entity) -> bool {
    crate::sim::ai::items::has_tag(world, item, "ballast")
}

/// §3.4: `ballastflora infect [id]` on submarine `sub`.
pub(super) fn console_infect(
    world: &mut World,
    sub: usize,
    identifier: Option<&str>,
) -> Result<(EntityId, String, EntityId), InfectError> {
    let subs = same_type_subs(world, sub);
    let items = world.resource::<EntityOrder>().items.clone();
    let floras_hulls = super::root_hulls(world);
    let candidates: Vec<Entity> = items
        .into_iter()
        .filter(|&e| {
            let Some(p) = world.get::<PumpState>(e) else {
                return false;
            };
            world
                .get::<SubIndex>(e)
                .is_some_and(|s| subs.contains(&s.0))
                && p.hull.is_some_and(|h| !floras_hulls.contains(&h))
                && has_ballast_tag(world, e)
        })
        .collect();
    if candidates.is_empty() {
        return Err(InfectError::NoPump);
    }
    let prefabs = world.resource::<Floras>().prefabs.clone();
    let prefab = match identifier {
        Some(id) => prefabs
            .get(id)
            .ok_or_else(|| InfectError::UnknownPrefab(id.to_owned()))?,
        None => prefabs.prefabs.first().ok_or(InfectError::NoPrefabs)?,
    }
    .identifier
    .clone();
    let k = random::random_index(rng(world), candidates.len()).ok_or(InfectError::NoPump)?;
    let pump = candidates[k];
    let hull = infect_pump(world, pump, &prefab, true).ok_or(InfectError::Failed)?;
    let pump_id = gid(world, pump).unwrap_or(EntityId::NULL);
    let hull_id = gid(world, hull).unwrap_or(EntityId::NULL);
    Ok((pump_id, prefab, hull_id))
}

/// §3.2: one infection attempt of a submarine inside a spore trigger.
pub(crate) fn attempt(world: &mut World, sub: usize, identifier: &str, chance: f32) {
    if crate::sim::net::is_client(world) {
        return;
    }
    {
        let Some(mut floras) = world.get_resource_mut::<Floras>() else {
            return;
        };
        if floras.immune.get(sub).copied().unwrap_or(false) {
            return;
        }
        if floras.infection_timers.len() <= sub {
            floras.infection_timers.resize(sub + 1, 0.0);
        }
        let t = &mut floras.infection_timers[sub];
        if *t < 1.0 {
            *t += DT;
            return;
        }
        *t = 0.0;
    }
    if random::range_f32(rng(world), 0.0, 1.0) >= chance {
        return;
    }
    let subs = same_type_subs(world, sub);
    let items: Vec<Entity> = world
        .resource::<EntityOrder>()
        .items
        .iter()
        .copied()
        .filter(|&e| {
            world
                .get::<SubIndex>(e)
                .is_some_and(|s| subs.contains(&s.0))
        })
        .collect();
    let any_ballast = items.iter().any(|&e| has_ballast_tag(world, e));
    let candidates: Vec<Entity> = items
        .into_iter()
        .filter(|&e| {
            world.get::<PumpState>(e).is_some() && (!any_ballast || has_ballast_tag(world, e))
        })
        .collect();
    let Some(k) = random::random_index(rng(world), candidates.len()) else {
        return;
    };
    let pump = candidates[k];
    if !infectable(world, pump) {
        return;
    }
    infect_pump(world, pump, identifier, false);
}

/// §3.2 step 6: on, powered, pumping in, not broken.
fn infectable(world: &World, pump: Entity) -> bool {
    let Some(p) = world.get::<PumpState>(pump) else {
        return false;
    };
    let Some(id) = gid(world, pump) else {
        return false;
    };
    let powered = world.get_resource::<PowerNet>().is_some_and(|net| {
        net.device_of(id, p.component)
            .is_some_and(|d| d.is_active() && net.has_power(d))
    });
    let condition = world.get::<ItemCondition>(pump).map_or(0.0, |c| c.value);
    powered && p.flow_percentage > 0.0 && condition > 0.0
}

/// §3.3: infects a pump; returns the root hull.
pub(super) fn infect_pump(
    world: &mut World,
    pump: Entity,
    identifier: &str,
    several: bool,
) -> Option<Entity> {
    let hull = world
        .get::<PumpState>(pump)
        .and_then(|p| p.hull)
        .or_else(|| crate::sim::effects::target::item_hull(world, pump))?;
    let sub = world.get::<HullState>(hull)?.sub;
    let floras = world.resource::<Floras>();
    if !several {
        let taken = floras.list.iter().any(|f| f.sub == sub);
        if taken {
            return None;
        }
    }
    if floras.list.iter().any(|f| f.hull == hull) {
        return None;
    }
    let Some(index) = floras.prefabs.index(identifier) else {
        tracing::error!("ballast flora: no prefab \"{identifier}\"");
        return None;
    };
    let pump_world = crate::sim::effects::item_world_position(world, pump);
    let o = crate::sim::weapons::sub_origin(world, sub);
    let c = super::hull_center(world, hull);
    let offset = [pump_world[0] - (o[0] + c[0]), pump_world[1] - (o[1] + c[1])];
    let mut f = create(world, index, hull, offset)?;
    super::growth::create_root(world, &mut f);
    tracing::info!(
        "ballast flora \"{identifier}\" infected pump {} in hull {}",
        gid(world, pump).map_or(0, |i| i.0),
        f.hull_id.0
    );
    world.resource_mut::<Floras>().list.push(f);
    Some(hull)
}

/// §4 steps 1–3: a flora without branches (the root comes separately).
pub(super) fn create(
    world: &mut World,
    prefab_index: usize,
    hull: Entity,
    offset: [f32; 2],
) -> Option<Flora> {
    let sub = world.get::<HullState>(hull)?.sub;
    let hull_id = gid(world, hull).unwrap_or(EntityId::NULL);
    let mut floras = world.get_resource_mut::<Floras>()?;
    let prefab = Arc::clone(floras.prefabs.prefabs.get(prefab_index)?);
    floras.serials += 1;
    let serial = floras.serials;
    Some(Flora {
        prefab_index,
        props: prefab.properties.clone(),
        prefab,
        offset,
        hull,
        hull_id,
        sub,
        arena: Vec::new(),
        list: Vec::new(),
        root: None,
        claimed: Vec::new(),
        claimed_boxes: Vec::new(),
        claimed_batteries: Vec::new(),
        ignore: Vec::new(),
        drain_timer: 0.0,
        defence_cooldown: 0.0,
        toxins_cooldown: 0.0,
        fire_cooldown: 0.0,
        self_damage_timer: 0.0,
        toxins_timer: 0.0,
        toxins_spawn_timer: 0.0,
        fire_branches: Vec::new(),
        dead: false,
        current: None,
        last: None,
        growth_warps: 0,
        gone: false,
        serial,
        pending_targets: Vec::new(),
        extra: super::save::Extra::default(),
    })
}
