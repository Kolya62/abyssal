// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Finds what has changed on the server in what is neither an item nor a character: ballast flora,
//! the level's moving walls and objects, the layers of submarines.
//!
//! Rules: `docs/specs/ballast-flora.md` §19, `docs/specs/level-objects.md` §7,
//! `docs/specs/level-generation.md` §24.3, `docs/specs/net-client-simulation.md` ("The map").
//!
//! A part of [`crate::server_watch::Watch`].

use std::collections::HashMap;

use abyssal_sim::sim::ballast_flora::net::{NetBranch, NetFlora, NetFloraChange};
use abyssal_sim::sim::net::NetAction;
use abyssal_sim::{EntityId, Simulation};

use crate::bridge::map::{flora_event, level_object_event, moving_walls_event};
use crate::event_dispatch::{EntityEventBody, Layouts};
use crate::map_events::SubmarineEvent;

/// Seconds between two looks at how the branches of ballast flora fare.
const FLORA_HEALTH_INTERVAL: f64 = 1.0;
/// Changes of a branch's health up to this are not told.
const FLORA_HEALTH_STEP: f32 = 1.0;
/// The most branches told of in one look: a big flora that withers would drown everything else.
const FLORA_HEALTH_EVENTS: usize = 11;
/// Seconds between two events about the walls that move.
const MOVING_WALLS_INTERVAL: f64 = 5.0;
/// Seconds between two events about the same level object.
const OBJECT_INTERVAL: f64 = 0.5;

/// What an event is about whose body is written when it is sent.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MapKey {
    /// The health of a branch: the room, the flora, the branch.
    FloraHealth(u16, u32, usize),
    /// The places of the level's walls that move.
    MovingWalls,
    /// A level object.
    LevelObject(usize),
    /// A layer of a submarine is shown or hidden.
    Layer(u16, String),
}

/// Something new.
#[derive(Debug, Clone, PartialEq)]
pub enum MapNews {
    /// Its body is written when it is sent.
    Key(MapKey),
    /// It happened once, in this order: the entity and the body.
    Now(u16, EntityEventBody),
}

/// A flora as the clients have it.
#[derive(Debug)]
struct ToldFlora {
    serial: u32,
    dead: bool,
    /// The branches with their health, in the order the clients have them in.
    branches: Vec<(NetBranch, f32)>,
    claims: Vec<(EntityId, Option<i32>)>,
}

/// What the clients have been told of the map.
#[derive(Debug, Default)]
pub struct MapWatch {
    floras: HashMap<u16, ToldFlora>,
    flora_health_at: f64,
    walls_at: f64,
    objects: HashMap<usize, (u32, f64)>,
    layers: HashMap<(u16, String), bool>,
}

impl MapWatch {
    /// Finds the news; nothing is told if `quiet`, only noted.
    pub fn news(&mut self, sim: &Simulation, now: f64, quiet: bool, out: &mut Vec<MapNews>) {
        let before = out.len();
        self.floras(sim, now, out);
        self.objects(sim, now, out);
        if now - self.walls_at >= MOVING_WALLS_INTERVAL {
            self.walls_at = now;
            if !sim.net_moving_walls().is_empty() {
                out.push(MapNews::Key(MapKey::MovingWalls));
            }
        }
        if quiet {
            out.truncate(before);
        }
    }

    /// Takes what the simulation has noted, if it is about the map.
    pub fn hear(&mut self, sim: &Simulation, action: &NetAction) -> Option<MapKey> {
        let NetAction::LayerSwitched {
            submarine,
            layer,
            on,
        } = action
        else {
            return None;
        };
        let submarine = sim.net_submarine_id(*submarine)?.0;
        self.layers.insert((submarine, layer.clone()), *on);
        Some(MapKey::Layer(submarine, layer.clone()))
    }

    fn floras(&mut self, sim: &Simulation, now: f64, out: &mut Vec<MapNews>) {
        let floras = sim.net_floras();
        let health = now - self.flora_health_at >= FLORA_HEALTH_INTERVAL;
        if health {
            self.flora_health_at = now;
        }
        let mut gone: Vec<u16> = { self.floras.iter() }
            .filter(|(hull, told)| {
                let still = |f: &NetFlora| f.hull.0 == **hull && f.serial == told.serial;
                !floras.iter().any(still)
            })
            .map(|(hull, _)| *hull)
            .collect();
        gone.sort_unstable();
        for hull in gone {
            self.floras.remove(&hull);
            tell(hull, &NetFloraChange::Vanishes, 0.0, out);
        }
        for flora in &floras {
            let hull = flora.hull.0;
            let timer = sim.net_flora_timer(flora.hull).unwrap_or(0.0);
            let told = self.floras.entry(hull).or_insert_with(|| {
                let appears = NetFloraChange::Appears {
                    prefab: flora.prefab.clone(),
                    offset: flora.offset,
                };
                tell(hull, &appears, timer, out);
                ToldFlora {
                    serial: flora.serial,
                    dead: false,
                    // Its root comes with it.
                    branches: { flora.branches.iter() }
                        .filter(|b| b.is_root)
                        .map(|b| (b.clone(), b.max_health))
                        .collect(),
                    claims: Vec::new(),
                }
            });
            for change in branches_changed(told, flora) {
                let event = match &change {
                    NetFloraChange::Grows(b) => {
                        // Matches original behaviour: the parent also as its place in the list.
                        let place = { told.branches.iter() }
                            .position(|(known, _)| Some(known.id) == b.parent);
                        told.branches.push((b.clone(), b.max_health));
                        flora_event(&change, place, timer)
                    }
                    _ => flora_event(&change, None, timer),
                };
                out.push(MapNews::Now(hull, event));
            }
            if health {
                let hurt = { told.branches.iter_mut().zip(&flora.branches) }
                    .filter(|((_, told), b)| (*told - b.health).abs() > FLORA_HEALTH_STEP)
                    .take(FLORA_HEALTH_EVENTS);
                for ((_, told), b) in hurt {
                    *told = b.health;
                    let key = MapKey::FloraHealth(hull, flora.serial, b.serial);
                    out.push(MapNews::Key(key));
                }
            }
            for change in claims_changed(told, flora) {
                tell(hull, &change, timer, out);
            }
            if flora.dead && !told.dead {
                told.dead = true;
                tell(hull, &NetFloraChange::Dies, timer, out);
            }
        }
    }

    fn objects(&mut self, sim: &Simulation, now: f64, out: &mut Vec<MapNews>) {
        for (object, changes) in sim.net_changed_objects() {
            match self.objects.get_mut(&object) {
                Some((told, _)) if *told == changes => continue,
                Some((_, at)) if now - *at < OBJECT_INTERVAL => continue,
                _ => {}
            }
            self.objects.insert(object, (changes, now));
            out.push(MapNews::Key(MapKey::LevelObject(object)));
        }
    }

    /// The body of an event as things are now, and the entity it is about; `None` if there is
    /// nothing to say any more.
    #[must_use]
    pub fn body(
        &self,
        sim: &Simulation,
        layouts: &Layouts,
        key: &MapKey,
    ) -> Option<(u16, EntityEventBody)> {
        match key {
            MapKey::FloraHealth(hull, flora, branch) => {
                let room = EntityId(*hull);
                let (id, health) = sim.net_flora_health(room, *flora, *branch)?;
                let timer = sim.net_flora_timer(room)?;
                let hurt = NetFloraChange::Hurt { id, health };
                Some((*hull, flora_event(&hurt, None, timer)))
            }
            MapKey::MovingWalls => {
                let event = moving_walls_event(&sim.net_moving_walls());
                Some((layouts.level_id()?, event))
            }
            MapKey::LevelObject(object) => {
                let (id, objects) = layouts.level_objects()?;
                let state = sim.net_level_object(*object)?;
                let event = level_object_event(*object, objects.get(*object)?, &state)?;
                Some((id, event))
            }
            MapKey::Layer(submarine, layer) => {
                let event = SubmarineEvent {
                    layer: layer.clone(),
                    enabled: *self.layers.get(&(*submarine, layer.clone()))?,
                    ..SubmarineEvent::default()
                };
                Some((*submarine, EntityEventBody::Submarine(event)))
            }
        }
    }
}

fn tell(hull: u16, change: &NetFloraChange, timer: f32, out: &mut Vec<MapNews>) {
    out.push(MapNews::Now(hull, flora_event(change, None, timer)));
}

/// The branches that are gone, then the new ones. Those that are gone leave the list, so that it
/// stays as the clients have it; the caller adds the new ones.
fn branches_changed(told: &mut ToldFlora, flora: &NetFlora) -> Vec<NetFloraChange> {
    let is = |serial: usize| flora.branches.iter().any(|b| b.serial == serial);
    let mut changes = Vec::new();
    told.branches.retain(|(b, _)| {
        let here = is(b.serial);
        if !here {
            changes.push(NetFloraChange::Loses(b.id));
        }
        here
    });
    // Both lists are in the order of growing: everything past the known ones is new.
    let known = told.branches.len();
    let new = flora.branches.iter().skip(known).cloned();
    changes.extend(new.map(NetFloraChange::Grows));
    changes
}

fn claims_changed(told: &mut ToldFlora, flora: &NetFlora) -> Vec<NetFloraChange> {
    let released = { told.claims.iter() }
        .filter(|(item, _)| !flora.claims.iter().any(|(i, _)| i == item))
        .map(|(item, _)| NetFloraChange::Releases(*item));
    let claimed = { flora.claims.iter() }
        .filter(|claim| !told.claims.contains(claim))
        .map(|&(item, branch)| NetFloraChange::Claims { item, branch });
    let changes = released.chain(claimed).collect();
    told.claims.clone_from(&flora.claims);
    changes
}
