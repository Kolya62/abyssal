// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The simulation: an ECS world filled from loaded records and a tick
//! schedule in the original's order (ADR 0011, ADR 0013).

pub mod clock;
pub mod components;
pub mod doors;
pub mod machines;
pub mod power;
pub mod schedule;
pub mod walls;
pub mod water;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::random::MtRandom;
use bevy_ecs::prelude::{IntoScheduleConfigs, ResMut};
use bevy_ecs::schedule::Schedule;

pub use clock::{FixedClock, STEP};
pub use components::{
    Disabled, EntityIndex, EntityOrder, GameId, ItemCondition, ItemRef, LocalRect, Physics,
    StructureRef, SubIndex, TickCount, Unsynced,
};
pub use doors::DoorState;
pub use machines::{
    OxygenGeneratorSnapshot, OxygenGeneratorState, PumpSnapshot, PumpState, VentState,
};
pub use power::{PowerNet, PoweredSnapshot};
pub use schedule::{TickSet, tick_schedule};
pub use walls::{
    BreachEffect, DamageFlags, RangedDamage, WallAttack, WallEvent, WallSnapshot, WallState,
};
pub use water::{GapState, HullState, SubFrames};

use crate::{EntityId, EntityKind, PhysicsScene, SceneOptions, World};

/// Options for building a [`Simulation`].
#[derive(Debug, Clone, Copy, Default)]
pub struct SimOptions {
    /// Physics scene options.
    pub physics: SceneOptions,
    /// Seed of the unsynced random stream.
    pub unsynced_seed: u32,
}

/// Read-only state of one hull after a tick.
#[derive(Debug, Clone, PartialEq)]
pub struct HullSnapshot {
    /// Game id.
    pub id: EntityId,
    /// Submarine index.
    pub sub: usize,
    /// Water volume.
    pub water: f32,
    /// Oxygen volume.
    pub oxygen: f32,
    /// Lethal pressure 0…100.
    pub lethal: f32,
    /// Drawn water surface height (sub-local Y); the bottom while the hull
    /// does not update (drawn as all air, hull-water.md §13).
    pub draw_surface: f32,
    /// Wave offsets per column, empty while the hull does not update.
    pub waves: Vec<f32>,
}

/// Read-only extraction of the simulation for the client.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SimSnapshot {
    /// Ticks run so far.
    pub tick: u64,
    /// Hulls in list order.
    pub hulls: Vec<HullSnapshot>,
    /// Doors in item list order.
    pub doors: Vec<DoorSnapshot>,
    /// Powered components in powered-list order (voltages for dimming
    /// lights, battery charge).
    pub powered: Vec<PoweredSnapshot>,
    /// Pumps in item list order (flow for the HUD and sounds).
    pub pumps: Vec<PumpSnapshot>,
    /// Oxygen generators in item list order (output).
    pub oxygen_generators: Vec<OxygenGeneratorSnapshot>,
    /// Damaged walls in wall-list order: per-section damage ratios for the
    /// damage shader (`wall-damage.md` §7.5).
    pub walls: Vec<WallSnapshot>,
}

/// Read-only state of one door after a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoorSnapshot {
    /// Game id of the door item.
    pub id: EntityId,
    /// Open amount 0…1.
    pub amount: f32,
    /// Open flag (target).
    pub open: bool,
    /// Broken.
    pub broken: bool,
    /// Hatch (the leaf lies horizontally).
    pub horizontal: bool,
}

/// The ECS world and its tick schedule.
pub struct Simulation {
    world: bevy_ecs::world::World,
    schedule: Schedule,
    clock: FixedClock,
}

impl Simulation {
    /// Builds the simulation from loaded submarines.
    pub fn new(records: &World, prefabs: &MapPrefabs, options: SimOptions) -> Self {
        let mut world = bevy_ecs::world::World::new();
        let mut index = EntityIndex::default();
        let mut order = EntityOrder::default();
        let mut creation = 0u32;
        let mut hull_links: Vec<(bevy_ecs::entity::Entity, Vec<EntityId>)> = Vec::new();
        let mut door_records: Vec<(bevy_ecs::entity::Entity, &crate::MapEntity)> = Vec::new();
        for (sub_index, sub) in records.submarines.iter().enumerate() {
            for e in &sub.entities {
                creation += 1;
                let mut spawned =
                    world.spawn((GameId(e.id), SubIndex(sub_index), LocalRect(e.rect)));
                if e.disabled {
                    spawned.insert(Disabled);
                }
                match &e.kind {
                    EntityKind::Hull(h) => {
                        spawned.insert(HullState::from_record(h, &e.rect, sub_index));
                        order.hulls.push(spawned.id());
                        hull_links.push((spawned.id(), e.links.clone()));
                    }
                    EntityKind::Gap(g) => {
                        spawned.insert(GapState::from_record(
                            g, &e.rect, sub_index, e.disabled, creation,
                        ));
                        order.gaps.push(spawned.id());
                    }
                    EntityKind::Structure(s) => {
                        spawned.insert(StructureRef { prefab: s.prefab });
                        if let Some(wall) = prefabs.structures.get(s.prefab).and_then(|p| {
                            let wreck = sub.sub_type.eq_ignore_ascii_case("wreck");
                            WallState::from_record(e, s, p, sub_index, wreck)
                        }) {
                            spawned.insert(wall);
                        }
                        order.structures.push(spawned.id());
                    }
                    EntityKind::Item(i) => {
                        let max = prefabs
                            .items
                            .get(i.prefab)
                            .map_or(100.0, |p| p.max_condition);
                        spawned.insert((
                            ItemRef { prefab: i.prefab },
                            ItemCondition {
                                value: i.condition / 100.0 * max,
                                max,
                            },
                        ));
                        if let Some(door) = DoorState::from_record(i, prefabs) {
                            spawned.insert(door);
                            door_records.push((spawned.id(), e));
                        }
                        order.items.push(spawned.id());
                    }
                    EntityKind::WayPoint(_) | EntityKind::LinkedSub(_) => {}
                }
                index.0.insert(e.id, spawned.id());
            }
        }
        for (hull, links) in hull_links {
            let linked: Vec<_> = links.iter().filter_map(|id| index.get(*id)).collect();
            if let Some(mut h) = world.get_mut::<HullState>(hull) {
                h.linked = linked;
            }
        }
        let net = PowerNet::build(records, prefabs, &index);
        for issue in &net.issues {
            tracing::warn!("power: {issue}");
        }
        world.insert_resource(net);
        world.insert_resource(index);
        world.insert_resource(order);
        world.insert_resource(TickCount(0));
        world.insert_resource(walls::Ids(records.ids.clone()));
        world.insert_resource(walls::NextCreation(creation + 1));
        world.insert_resource(walls::WallConfig::default());
        world.insert_resource(walls::WallEvents::default());
        world.insert_resource(Unsynced(MtRandom::from_u32(options.unsynced_seed)));
        let physics = PhysicsScene::with_options(records, prefabs, options.physics);
        let frames = SubFrames {
            world: records.submarines.iter().map(|s| s.position).collect(),
            hidden: (0..records.submarines.len())
                .map(|i| physics.hidden_position(i).unwrap_or([0.0; 2]))
                .collect(),
        };
        world.insert_resource(frames);
        world.insert_resource(Physics(physics));
        // Entity map-loaded steps (breach gaps of loaded damage), then the
        // end-of-load re-link of every gap (wall-damage.md §10.3).
        walls::map_loaded(&mut world);
        water::link_gaps(&mut world);
        doors::link_doors(&mut world, &door_records);
        machines::build(&mut world, records, prefabs);

        let mut schedule = tick_schedule();
        water::add_systems(&mut schedule);
        power::add_systems(&mut schedule);
        doors::add_systems(&mut schedule);
        machines::add_systems(&mut schedule);
        walls::add_systems(&mut schedule);
        schedule.add_systems(step_physics.in_set(TickSet::Physics));
        schedule.add_systems(count_tick.in_set(TickSet::Deferred));
        Self {
            world,
            schedule,
            clock: FixedClock::new(),
        }
    }

    /// Runs one tick.
    pub fn tick(&mut self) {
        self.schedule.run(&mut self.world);
    }

    /// Feeds real elapsed time and runs the ticks that are due; returns how
    /// many ran.
    pub fn advance(&mut self, elapsed: f64) -> u32 {
        let ticks = self.clock.advance(elapsed);
        for _ in 0..ticks {
            self.tick();
        }
        ticks
    }

    /// Interpolation factor between the last two ticks.
    pub fn alpha(&self) -> f32 {
        self.clock.alpha()
    }

    /// Ticks run so far.
    pub fn ticks(&self) -> u64 {
        self.world.resource::<TickCount>().0
    }

    /// The physics scene.
    pub fn physics(&self) -> &PhysicsScene {
        &self.world.resource::<Physics>().0
    }

    /// The ECS world, read-only (tests and debugging).
    pub fn world(&self) -> &bevy_ecs::world::World {
        &self.world
    }

    /// The ECS world, for debug tools that change state between ticks.
    pub fn world_mut(&mut self) -> &mut bevy_ecs::world::World {
        &mut self.world
    }

    /// The power net (read-only).
    pub fn power(&self) -> &PowerNet {
        self.world.resource::<PowerNet>()
    }

    /// The power net, for wiring changes and signal inputs between ticks.
    pub fn power_mut(&mut self) -> bevy_ecs::world::Mut<'_, PowerNet> {
        self.world.resource_mut::<PowerNet>()
    }

    /// Sets an item's condition through the condition setter
    /// (`game-loop.md` §3.4) and lets the power net flag its connections
    /// when it crosses 0. Returns false for unknown items.
    pub fn set_item_condition(&mut self, id: EntityId, value: f32) -> bool {
        let Some(entity) = self.world.resource::<EntityIndex>().get(id) else {
            return false;
        };
        let Some(mut c) = self.world.get_mut::<ItemCondition>(entity) else {
            return false;
        };
        let crossed = c.set(value);
        let now = c.value;
        if crossed {
            self.world
                .resource_mut::<PowerNet>()
                .condition_changed(id, now);
        }
        true
    }

    /// Debug water edit (the original's client cheat, hull-water.md §10):
    /// adds `amount` (negative removes) to the first hull containing the
    /// world point. Returns false when no hull is there.
    pub fn edit_water(&mut self, point: [f32; 2], amount: f32) -> bool {
        let frames = self.world.resource::<SubFrames>().clone();
        let hulls = self.world.resource::<EntityOrder>().hulls.clone();
        for e in hulls {
            let Some(mut h) = self.world.get_mut::<HullState>(e) else {
                continue;
            };
            let origin = frames.world.get(h.sub).copied().unwrap_or([0.0; 2]);
            let local = [point[0] - origin[0], point[1] - origin[1]];
            if h.rect.contains(local) {
                let w = h.water + amount;
                h.set_water(w);
                return true;
            }
        }
        false
    }

    /// Debug toggle (like a `set_state` signal, doors.md §5.2): flips the
    /// door nearest to the world point within `radius` (distance to its
    /// rect). Returns its new target, or `None` when there is no door near
    /// or it refused (welded).
    pub fn toggle_door_at(&mut self, point: [f32; 2], radius: f32) -> Option<bool> {
        let frames = self.world.resource::<SubFrames>().clone();
        let items = self.world.resource::<EntityOrder>().items.clone();
        let mut best: Option<(f32, bevy_ecs::entity::Entity)> = None;
        for e in items {
            if self.world.get::<DoorState>(e).is_none() {
                continue;
            }
            let (Some(rect), Some(sub)) = (
                self.world.get::<LocalRect>(e).map(|r| r.0),
                self.world.get::<SubIndex>(e).map(|s| s.0),
            ) else {
                continue;
            };
            let origin = frames.world.get(sub).copied().unwrap_or([0.0; 2]);
            let p = [point[0] - origin[0], point[1] - origin[1]];
            let dx = (rect.x as f32 - p[0])
                .max(p[0] - (rect.x + rect.w) as f32)
                .max(0.0);
            let dy = (rect.bottom() as f32 - p[1])
                .max(p[1] - rect.y as f32)
                .max(0.0);
            let d = dx.hypot(dy);
            if d <= radius && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, e));
            }
        }
        let (_, e) = best?;
        let mut door = self.world.get_mut::<DoorState>(e)?;
        let target = !door.open;
        door.set_state(target).then_some(target)
    }

    /// Delivers a signal to a pump or vent input between ticks
    /// (`pumps-vents-oxygen.md` §3.4). Returns true when a machine
    /// component took it.
    pub fn machine_signal(&mut self, id: EntityId, connection: &str, value: &str) -> bool {
        machines::receive_signal(&mut self.world, id, connection, value)
    }

    /// Round-start ballast neutralisation of submarine `sub`
    /// (`pumps-vents-oxygen.md` §8). Returns false when it was skipped
    /// (static or unknown submarine).
    pub fn neutralize_ballast(&mut self, sub: usize) -> bool {
        machines::neutralize_ballast(&mut self.world, sub)
    }

    /// Extracts what the client draws.
    pub fn snapshot(&self) -> SimSnapshot {
        let order = self.world.resource::<EntityOrder>();
        let hulls = order
            .hulls
            .iter()
            .filter_map(|&e| {
                let r = self.world.get_entity(e).ok()?;
                let h = r.get::<HullState>()?;
                Some(HullSnapshot {
                    id: r.get::<GameId>()?.0,
                    sub: r.get::<SubIndex>()?.0,
                    water: h.water,
                    oxygen: h.oxygen,
                    lethal: h.lethal,
                    draw_surface: if h.update { h.draw_surface } else { h.bottom() },
                    waves: if h.update {
                        h.heights.clone()
                    } else {
                        Vec::new()
                    },
                })
            })
            .collect();
        let doors = order
            .items
            .iter()
            .filter_map(|&e| {
                let r = self.world.get_entity(e).ok()?;
                let d = r.get::<DoorState>()?;
                Some(DoorSnapshot {
                    id: r.get::<GameId>()?.0,
                    amount: d.amount,
                    open: d.open,
                    broken: d.broken,
                    horizontal: d.horizontal,
                })
            })
            .collect();
        SimSnapshot {
            tick: self.ticks(),
            hulls,
            doors,
            powered: self.power().snapshot(),
            pumps: machines::pump_snapshots(&self.world),
            oxygen_generators: machines::generator_snapshots(&self.world),
            walls: walls::snapshot(&self.world),
        }
    }
}

fn step_physics(mut physics: ResMut<Physics>) {
    physics.0.step();
}

fn count_tick(mut ticks: ResMut<TickCount>) {
    ticks.0 += 1;
}
