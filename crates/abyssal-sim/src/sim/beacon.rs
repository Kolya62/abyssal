// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The level's beacon station during the round: made ready at the round
//! start, damaged by events, and "active" once its sonar pings.
//!
//! Rules: `docs/specs/level-ruins-wrecks.md` §7.1 step 9, §7.2–§7.4.

use abyssal_core::random::{range_f32, range_i32};
use bevy_ecs::prelude::{Entity, Resource, World};

use super::ai::items::{entity_of, id_of};
use super::interaction::ItemInteract;
use super::inventory::{Inventories, InventoryDefs};
use super::machines::devices::{connected_items, power_up_immediately};
use super::machines::{ReactorState, SonarState, TransducerState};
use super::power::PowerNet;
use super::repair::ItemRepair;
use super::weapons::spawn::{Place, spawn_item};
use super::wiring::WireState;
use super::{EntityOrder, ItemCondition, ItemRef, Simulation, SubIndex, Unsynced, WallState};
use crate::EntityId;

/// The station (a resource while the level has one).
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct BeaconStation {
    /// Its submarine.
    pub sub: usize,
    /// Its first sonar.
    pub sonar: Option<EntityId>,
    /// The transducers wired to that sonar at the start.
    pub transducers: Vec<EntityId>,
    /// Events may damage its walls.
    pub damage_walls: bool,
    /// Events may damage its devices.
    pub damage_devices: bool,
    /// Events may disconnect its wires.
    pub damage_wires: bool,
}

/// The chances of a beacon damage action (0–1).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BeaconDamage {
    /// Per wire.
    pub wires: f32,
    /// Per device.
    pub devices: f32,
    /// Per wall.
    pub walls: f32,
}

fn items_of(world: &World, sub: usize) -> Vec<Entity> {
    world
        .resource::<EntityOrder>()
        .items
        .iter()
        .copied()
        .filter(|&e| world.get::<SubIndex>(e).is_some_and(|s| s.0 == sub))
        .collect()
}

fn powered(world: &World, item: EntityId, component: usize) -> bool {
    let net = world.resource::<PowerNet>();
    net.device_of(item, component)
        .is_some_and(|d| net.has_power(d))
}

fn chance(world: &mut World, p: f32) -> bool {
    range_f32(&mut world.resource_mut::<Unsynced>().0, 0.0, 1.0) < p
}

/// It can be interacted with and takes damage.
fn vulnerable(world: &World, e: Entity) -> bool {
    world
        .get::<ItemInteract>(e)
        .is_none_or(|i| !i.non_interactable)
        && !world
            .get::<super::repair::Durability>(e)
            .is_some_and(|d| d.invulnerable)
}

impl Simulation {
    /// The level has a beacon station: finds its sonar and transducers (§7.1
    /// step 9).
    pub fn set_beacon_station(&mut self, sub: usize, walls: bool, devices: bool, wires: bool) {
        let world = self.world_mut();
        let sonar = items_of(world, sub)
            .into_iter()
            .find(|&e| world.get::<SonarState>(e).is_some());
        let transducers = sonar
            .and_then(|s| connected_items(world, s, &|e| world.get::<TransducerState>(e).is_some()))
            .unwrap_or_default();
        let mut ids: Vec<EntityId> = transducers
            .into_iter()
            .filter_map(|e| id_of(world, e))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if sonar.is_none() {
            tracing::error!("the beacon station has no sonar");
        }
        let station = BeaconStation {
            sub,
            sonar: sonar.and_then(|s| id_of(world, s)),
            transducers: ids,
            damage_walls: walls,
            damage_devices: devices,
            damage_wires: wires,
        };
        world.insert_resource(station);
    }

    /// The level's beacon station.
    pub fn beacon_station(&self) -> Option<&BeaconStation> {
        self.world().get_resource::<BeaconStation>()
    }

    /// §7.2: the station at the round start; `active` as the level data has
    /// it.
    pub fn prepare_beacon_station(&mut self, active: bool) {
        let Some(station) = self.beacon_station().cloned() else {
            tracing::error!("the level data has a beacon station but the level has none");
            return;
        };
        let world = self.world_mut();
        let reactor = items_of(world, station.sub)
            .into_iter()
            .find(|&e| world.get::<ReactorState>(e).is_some());
        if let Some(r) = reactor {
            if let Some(mut s) = world.get_mut::<ReactorState>(r) {
                s.set_fuel_consumption_rate(0.0);
            }
            if let Some(u) = world
                .get_mut::<ItemRepair>(r)
                .as_mut()
                .and_then(|r| r.units.first_mut())
            {
                u.def.deterioration_speed = 0.0;
            }
        }
        if !active {
            return;
        }
        if let Some(r) = reactor {
            fuel(world, r);
        }
        match station.sonar.and_then(|s| entity_of(world, s)) {
            Some(s) => {
                if let Some(mut s) = world.get_mut::<SonarState>(s) {
                    s.active = true;
                }
            }
            None => tracing::warn!("an active beacon station without a sonar"),
        }
    }

    /// §7.4: the station works. False without one.
    pub fn beacon_active(&self) -> bool {
        let world = self.world();
        let Some(station) = self.beacon_station() else {
            return false;
        };
        let Some(id) = station.sonar else {
            return false;
        };
        let Some(sonar) = entity_of(world, id).and_then(|e| world.get::<SonarState>(e)) else {
            return false;
        };
        if sonar.use_transducers {
            let wired = entity_of(world, id)
                .and_then(|s| {
                    connected_items(world, s, &|e| world.get::<TransducerState>(e).is_some())
                })
                .unwrap_or_default();
            let ok = station.transducers.iter().all(|&t| {
                entity_of(world, t).is_some_and(|e| {
                    wired.contains(&e)
                        && world
                            .get::<TransducerState>(e)
                            .is_some_and(|s| powered(world, t, s.component))
                })
            });
            if !ok {
                return false;
            }
        }
        sonar.active && powered(world, id, sonar.component)
    }

    /// §7.3: an event damages the station.
    pub fn damage_beacon_station(&mut self, damage: BeaconDamage) {
        let Some(station) = self.beacon_station().cloned() else {
            return;
        };
        if station.damage_wires && damage.wires > 0.0 {
            self.disconnect_beacon_wires(station.sub, damage.wires);
        }
        let world = self.world_mut();
        if station.damage_devices && damage.devices > 0.0 {
            for e in items_of(world, station.sub) {
                let device = id_of(world, e)
                    .is_some_and(|id| world.resource::<PowerNet>().first_device(id).is_some());
                if !device
                    || world.get::<ItemRepair>(e).is_none()
                    || !vulnerable(world, e)
                    || !chance(world, damage.devices)
                {
                    continue;
                }
                let f = range_f32(&mut world.resource_mut::<Unsynced>().0, 0.6, 0.8);
                let c = world.get::<ItemCondition>(e).map_or(0.0, |c| c.value);
                super::repair::set_condition(world, e, c * f);
            }
        }
        if station.damage_walls && damage.walls > 0.0 {
            let walls: Vec<(Entity, usize, f32)> = world
                .resource::<EntityOrder>()
                .structures
                .iter()
                .filter_map(|&e| {
                    let w = world.get::<WallState>(e).filter(|w| w.sub == station.sub)?;
                    Some((e, w.sections.len(), w.max_health))
                })
                .collect();
            for (e, sections, health) in walls {
                if !chance(world, damage.walls) {
                    continue;
                }
                let rng = &mut world.resource_mut::<Unsynced>().0;
                // Matches original behaviour: never the last of several
                // sections.
                let k = range_i32(rng, 0, sections as i32 - 1).max(0) as usize;
                let amount = range_f32(rng, health * 0.2, health);
                super::walls::add_damage(world, e, k, amount, None, false);
            }
        }
    }

    fn disconnect_beacon_wires(&mut self, sub: usize, p: f32) {
        for e in items_of(self.world(), sub) {
            let world = self.world();
            let Some(wire) = id_of(world, e).filter(|_| world.get::<WireState>(e).is_some()) else {
                continue;
            };
            if !vulnerable(world, e) || super::wiring::wire_locked(world, wire) {
                continue;
            }
            let ends: Vec<EntityId> = self
                .wire_end_items(wire)
                .into_iter()
                .flatten()
                .map(|(item, _)| item)
                .collect();
            let world = self.world();
            let fixed = ends.iter().any(|&i| {
                entity_of(world, i).is_some_and(|x| {
                    world
                        .get::<ItemInteract>(x)
                        .is_some_and(|i| i.non_interactable)
                        || world
                            .get::<super::wiring::PanelState>(x)
                            .is_some_and(|p| p.locked)
                })
            });
            if fixed || !chance(self.world_mut(), p) {
                continue;
            }
            for item in ends {
                self.disconnect_wire_from(wire, item);
                if let Some(x) = entity_of(self.world(), item)
                    && let Some(mut panel) =
                        self.world_mut().get_mut::<super::wiring::PanelState>(x)
                    && !panel.hanging.contains(&wire)
                {
                    panel.hanging.push(wire);
                }
            }
        }
    }
}

/// §7.2 step 3: fuel for an empty reactor, which then starts at once.
fn fuel(world: &mut World, reactor: Entity) {
    let Some(id) = id_of(world, reactor) else {
        return;
    };
    let empty = world
        .get_resource::<Inventories>()
        .and_then(|s| s.get(*s.owned_by(id).first()?))
        .is_some_and(|i| i.all_items().is_empty());
    if !empty {
        return;
    }
    let prefab = world.get_resource::<InventoryDefs>().and_then(|d| {
        let own = d.0.get(world.get::<ItemRef>(reactor)?.prefab)?;
        let first = own
            .containers
            .first()?
            .containables
            .iter()
            .flat_map(|c| &c.identifiers)
            .next()?;
        d.0.iter()
            .position(|p| p.identifier.eq_ignore_ascii_case(first))
    });
    let Some(prefab) = prefab else { return };
    if spawn_item(world, prefab, Place::Container(id, 0)).is_some() {
        power_up_immediately(world, reactor);
    }
}
