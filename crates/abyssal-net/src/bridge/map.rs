// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ballast flora, the level's walls and objects and the layers of submarines between the
//! simulation and the wire, both ways.
//!
//! Rules: `docs/specs/net-entity-events.md` §7, §10, `docs/specs/net-client-simulation.md`
//! ("The map").

use std::f32::consts::TAU;

use abyssal_sim::sim::ballast_flora::Foliage;
use abyssal_sim::sim::ballast_flora::net::{NetBranch, NetFloraChange};
use abyssal_sim::sim::level::MovingWall as WallPlace;
use abyssal_sim::sim::level_triggers::net::NetLevelObject;
use abyssal_sim::{EntityId, Simulation};

use crate::codec::{Int, Quant};
use crate::event_dispatch::EntityEventBody;
use crate::map_events::{
    FloraBranch, FloraChange, FloraEvent, FloraFoliage, HullEvent, LevelEvent, LevelObjectEvent,
    LevelObjectLayout, MovingWall, SubmarineEvent, TriggerState,
};

fn foliage_to_wire(f: Foliage) -> FloraFoliage {
    FloraFoliage {
        variant: Int(f.variant.clamp(-1, 15)),
        rotation: Quant(f.rotation.clamp(0.0, 360.0)),
        scale: Quant(f.scale.clamp(0.0, 2.0)),
    }
}

fn foliage_of(f: &FloraFoliage) -> Foliage {
    Foliage {
        variant: f.variant.0,
        rotation: f.rotation.0,
        scale: f.scale.0,
    }
}

/// What happens to a flora, as an event of its room. `parent_place` is the place of a new branch's
/// parent in the list, `timer` how far the flora is in its cycle of power use (s).
#[must_use]
pub fn flora_event(
    change: &NetFloraChange,
    parent_place: Option<usize>,
    timer: f32,
) -> EntityEventBody {
    let change = match change {
        NetFloraChange::Appears { prefab, offset } => FloraChange::Spawn {
            prefab: prefab.clone(),
            offset: *offset,
        },
        NetFloraChange::Dies => FloraChange::Kill,
        NetFloraChange::Grows(b) => FloraChange::Branch(FloraBranch {
            parent: b.parent.unwrap_or(-1),
            id: b.id,
            root_growth: b.root_growth,
            shape: Int(i32::from(b.tile & 15)),
            sides: Int(i32::from(b.connected & 15)),
            flower: foliage_to_wire(b.flower),
            leaf: foliage_to_wire(b.leaf),
            max_health: b.max_health.clamp(0.0, f32::from(u16::MAX)) as u16,
            position: b.cell,
            parent_index: parent_place.map_or(-1, |p| i32::try_from(p).unwrap_or(-1)),
        }),
        NetFloraChange::Loses(id) => FloraChange::BranchRemoved(*id),
        NetFloraChange::Hurt { id, health } => FloraChange::BranchDamage {
            id: *id,
            health: *health,
        },
        NetFloraChange::Claims { item, branch } => FloraChange::Infect {
            item: item.0,
            infector: Some(branch.unwrap_or(-1)),
        },
        NetFloraChange::Releases(item) => FloraChange::Infect {
            item: item.0,
            infector: None,
        },
        NetFloraChange::Vanishes => FloraChange::Remove,
    };
    EntityEventBody::Hull(HullEvent::Flora(FloraEvent {
        change,
        power_timer: timer,
    }))
}

/// The server tells what the flora of a room does.
pub fn apply_flora(sim: &mut Simulation, hull: u16, event: &FloraEvent) {
    let known = |id: i32| (id >= 0).then_some(id);
    let change = match &event.change {
        FloraChange::Spawn { prefab, offset } => NetFloraChange::Appears {
            prefab: prefab.clone(),
            offset: *offset,
        },
        FloraChange::Kill => NetFloraChange::Dies,
        FloraChange::Branch(b) => {
            let max_health = f32::from(b.max_health);
            NetFloraChange::Grows(NetBranch {
                id: b.id,
                parent: known(b.parent),
                root_growth: b.root_growth,
                // The codec has checked that both are 0..=15.
                tile: u8::try_from(b.shape.0).unwrap_or(0),
                connected: u8::try_from(b.sides.0).unwrap_or(0),
                flower: foliage_of(&b.flower),
                leaf: foliage_of(&b.leaf),
                max_health,
                health: max_health,
                cell: b.position,
                ..NetBranch::default()
            })
        }
        FloraChange::BranchRemoved(id) => NetFloraChange::Loses(*id),
        FloraChange::BranchDamage { id, health } => NetFloraChange::Hurt {
            id: *id,
            health: *health,
        },
        FloraChange::Infect { item, infector } => match infector {
            Some(branch) => NetFloraChange::Claims {
                item: EntityId(*item),
                branch: known(*branch),
            },
            None => NetFloraChange::Releases(EntityId(*item)),
        },
        FloraChange::Remove => NetFloraChange::Vanishes,
    };
    if !sim.net_change_flora(EntityId(hull), &change, event.power_timer) {
        tracing::debug!("no ballast flora in the room {hull} for {change:?}");
    }
}

/// Where the level's moving walls are, as an event of the level.
#[must_use]
pub fn moving_walls_event(walls: &[WallPlace]) -> EntityEventBody {
    let walls = walls.iter().map(|w| MovingWall {
        position: w.position,
        phase: Quant((w.phase / TAU).clamp(0.0, 1.0)),
    });
    EntityEventBody::Level(LevelEvent::MovingWalls(walls.collect()))
}

/// The server tells something of the level.
pub fn apply_level(sim: &mut Simulation, event: &LevelEvent) {
    match event {
        LevelEvent::Wall { index, damage } => {
            sim.net_damage_level_wall(usize::from(*index), *damage);
        }
        LevelEvent::MovingWalls(walls) => {
            let walls: Vec<WallPlace> = { walls.iter() }
                .map(|w| WallPlace {
                    position: w.position,
                    phase: w.phase.0 * TAU,
                })
                .collect();
            sim.net_place_moving_walls(&walls);
        }
    }
}

/// The state of a level object, with the parts its prefab sends.
#[must_use]
pub fn level_object_event(
    object: usize,
    layout: &LevelObjectLayout,
    state: &NetLevelObject,
) -> Option<EntityEventBody> {
    let triggers = { layout.triggers.iter().zip(&state.triggers) }
        .map(|(&(fluctuation, timer), t)| TriggerState {
            fluctuation: fluctuation.then_some(Quant(t.fluctuation)),
            timer: timer.then_some(Quant(t.stay)),
        })
        .collect();
    Some(EntityEventBody::LevelObject(LevelObjectEvent {
        object: i32::try_from(object).ok()?,
        health: layout.takes_damage.then_some(Quant(state.health)),
        triggers,
    }))
}

/// The server tells the state of a level object.
pub fn apply_level_object(sim: &mut Simulation, event: &LevelObjectEvent) {
    let Ok(object) = usize::try_from(event.object) else {
        return;
    };
    let triggers: Vec<(Option<f32>, Option<f32>)> = { event.triggers.iter() }
        .map(|t| (t.fluctuation.map(|f| f.0), t.timer.map(|t| t.0)))
        .collect();
    sim.net_set_level_object(object, event.health.map(|h| h.0), &triggers);
}

/// The server has shown or hidden a layer of a submarine.
pub fn apply_layer(sim: &mut Simulation, submarine: u16, event: &SubmarineEvent) {
    let Some(sub) = sim.net_submarine(EntityId(submarine)) else {
        tracing::debug!("a layer of the unknown submarine {submarine}");
        return;
    };
    if event.shake != 0.0 || event.acceleration != [0.0; 2] {
        tracing::debug!("the layer {} moves; that is not shown", event.layer);
    }
    sim.net_switch_layer(sub, &event.layer, event.enabled);
}
