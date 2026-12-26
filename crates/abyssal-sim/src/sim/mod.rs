// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The simulation: an ECS world filled from loaded records and a tick
//! schedule in the original's order (ADR 0011, ADR 0013).

pub mod ai;
pub mod audio;
pub mod ballast_flora;
pub mod beacon;
pub mod camera;
pub mod campaign;
pub mod census;
pub mod characters;
pub mod clock;
pub mod components;
pub mod corpses;
pub mod creatures;
pub mod crew;
pub mod debug_view;
pub mod decals;
pub mod difficulty;
pub mod docking;
mod door_push;
pub mod doors;
pub mod effects;
pub mod equipped;
pub mod events;
pub mod fabricators;
pub mod feats;
pub mod fire;
mod gap_barriers;
pub mod gardening;
pub mod genetics;
pub mod having;
pub mod hint_facts;
pub mod hud;
pub mod hull_paint;
pub mod husks;
pub mod info;
pub mod interaction;
pub mod inventory;
pub mod item_bodies;
pub mod item_contacts;
pub(crate) mod item_impacts;
pub mod item_view;
pub mod items;
pub mod layers;
pub mod level;
pub mod level_items;
pub mod level_map;
pub mod level_triggers;
pub mod lights;
pub mod live_save;
pub mod machines;
pub mod makers;
pub mod medical;
pub mod minimap;
pub mod misc_items;
pub mod missions;
pub mod mod_bodies;
pub mod mod_components;
pub mod music;
pub mod net;
pub mod npcs;
pub mod occupant;
pub(crate) mod outpost_rules;
pub mod pets;
pub mod power;
pub mod presentation;
pub mod psychosis;
pub mod purse;
pub mod pvp;
pub(crate) mod relocation;
pub mod remote;
pub mod repair;
pub mod repair_tool;
pub mod ropes;
pub mod saved_items;
pub mod scanner;
pub mod schedule;
pub mod scripting;
pub mod ship_command;
pub mod signals;
pub mod sonar_view;
pub mod spawner;
pub mod sprayer;
pub mod sub_level;
pub mod supplies;
pub mod talents;
pub mod thalamus;
pub mod trade;
pub mod upgrades;
pub mod walls;
pub mod water;
pub mod weapons;
pub mod wiring;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::random::MtRandom;
use bevy_ecs::prelude::{IntoScheduleConfigs, ResMut};
use bevy_ecs::schedule::Schedule;

/// The ECS world the simulation runs in.
pub use bevy_ecs::world::World as EcsWorld;

pub use characters::{
    BodySnapshot, Character, CharacterEvent, CharacterNetState, CharacterSnapshot, LimbSnapshot,
    Ragdoll, SpawnError,
};
pub use clock::{FixedClock, STEP};
pub use components::{
    Disabled, EntityIndex, EntityOrder, GameId, ItemCondition, ItemRef, LocalRect, Physics,
    StructureRef, SubIndex, TickCount, Unsynced,
};
pub use doors::DoorState;
pub use fire::{
    FakeFire, FireDamageArea, FireReach, FireSnapshot, FireSource, FireStart, Fires, HullFires,
};
pub use machines::{
    Destination, EngineSnapshot, EngineState, MachineEvent, OxygenGeneratorSnapshot,
    OxygenGeneratorState, PumpSnapshot, PumpState, ReactorSnapshot, ReactorState, SonarState,
    SteeringSnapshot, SteeringState, TransducerState, VentState,
};
pub use power::{PowerNet, PoweredSnapshot};
pub use schedule::{TickSet, tick_schedule};
pub use walls::{
    BreachEffect, DamageFlags, RangedDamage, StruckSection, WallAttack, WallEvent, WallSnapshot,
    WallState,
};
pub use water::{FlowHull, FlowView, GapSnapshot, GapState, HullState, SubFrames};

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
    /// Fires in hull-list order, real then fake per hull (`fire.md` §14).
    pub fires: Vec<FireSnapshot>,
    /// Characters in list order (`ragdoll.md` body state for drawing).
    pub characters: Vec<CharacterSnapshot>,
    /// Gaps in list order: flow state for the client's particles
    /// (`gap-particles.md` §2).
    pub gaps: Vec<GapSnapshot>,
    /// Reactors in item list order (temperature, output, rates).
    pub reactors: Vec<ReactorSnapshot>,
    /// Engines in item list order (force, applied thrust).
    pub engines: Vec<EngineSnapshot>,
    /// Steering components in item list order (target velocity).
    pub steering: Vec<SteeringSnapshot>,
    /// Container and character inventory contents (`inventory.md`,
    /// `item-containers.md`); shared until the contents change.
    pub inventories: std::sync::Arc<inventory::InventorySnapshot>,
    /// Items with a `Repairable` in item list order: condition, broken
    /// state, repair progress and fixer (`repair.md` §8–§9 hooks).
    pub repairs: Vec<repair::RepairSnapshot>,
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
    /// Weld amount 0…100.
    pub stuck: f32,
    /// Condition ÷ max condition.
    pub condition: f32,
    /// Condition ÷ the condition below which it needs repairs (doors
    /// without a `Repairable`: its max condition).
    pub health: f32,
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
        Self::with_level(records, prefabs, options, None)
    }

    /// Builds the simulation from loaded submarines and, for a round in a
    /// level, the level: its bodies are created interleaved with the
    /// submarines' in the original's order (`level-generation.md` §26,
    /// [`crate::level_bodies::body_order`]) and the level is known to every
    /// system from the start (depth, waypoints).
    pub fn with_level(
        records: &World,
        prefabs: &MapPrefabs,
        options: SimOptions,
        level: Option<level::LevelSetup<'_>>,
    ) -> Self {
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
                if !e.layer.is_empty() {
                    let layer = e.layer.to_lowercase().into_boxed_str();
                    spawned.insert(layers::EditorLayer(layer));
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
                        // Max condition (`repair.md` §1.1): prefab health
                        // × health multiplier × repair multiplier; the
                        // campaign and quality factors are 1 until they
                        // exist.
                        let max = repair::max_condition(
                            prefabs
                                .items
                                .get(i.prefab)
                                .map_or(100.0, |p| p.max_condition),
                            i.health_multiplier,
                            i.max_repair_condition_multiplier,
                        );
                        spawned.insert((
                            ItemRef { prefab: i.prefab },
                            ItemCondition {
                                value: i.condition / 100.0 * max,
                                max,
                            },
                        ));
                        if let Some(door) = DoorState::from_record(i, e.scale, prefabs) {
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
        // Every loaded gap drew its glow phase when it was constructed
        // (`hull-water.md` §11): the stream's first draws, in gap order.
        water::draw_loaded_glow_phases(&mut world);
        let (physics, level_handles) = match &level {
            Some(l) => PhysicsScene::with_level(
                records,
                prefabs,
                options.physics,
                l.bodies,
                l.submarine_slots,
            ),
            None => (
                PhysicsScene::with_options(records, prefabs, options.physics),
                Vec::new(),
            ),
        };
        let frames = SubFrames {
            world: records.submarines.iter().map(|s| s.position).collect(),
            hidden: (0..records.submarines.len())
                .map(|i| physics.hidden_position(i).unwrap_or([0.0; 2]))
                .collect(),
        };
        let statics = characters::CharacterStatics::build(records, prefabs, &frames.hidden);
        characters::insert_resources(&mut world, statics);
        crew::insert_resources(&mut world, prefabs);
        crew::saved::load_marks(&mut world, records);
        world.insert_resource(frames);
        world.insert_resource(Physics(physics));
        if let Some(l) = level {
            level::insert(&mut world, l, level_handles);
        }
        // Entity map-loaded steps (breach gaps of loaded damage), then the
        // end-of-load re-link of every gap (wall-damage.md §10.3).
        walls::map_loaded(&mut world);
        water::link_gaps(&mut world);
        sub_level::build(&mut world, records);
        world.insert_resource(level::RoundRules::default());
        world.insert_resource(level::DamageDepth::default());
        doors::link_doors(&mut world, &door_records);
        machines::build(&mut world, records, prefabs);
        fire::build(&mut world);
        gardening::build(&mut world, prefabs);
        items::build(&mut world, records, prefabs);
        inventory::build(&mut world, records, prefabs);
        interaction::build(&mut world, records, prefabs);
        repair::build(&mut world, records, prefabs);
        effects::build(&mut world, prefabs);
        spawner::build(&mut world);
        weapons::build(&mut world, records, prefabs);
        ropes::build(&mut world, prefabs);
        medical::build(&mut world, prefabs);
        repair_tool::build(&mut world, prefabs);
        sprayer::build(&mut world, prefabs);
        let half_made = fabricators::build(&mut world, records, prefabs);
        minimap::build(&mut world, records, prefabs);
        sonar_view::build(&mut world, records, prefabs);
        info::build(&mut world, records, prefabs);
        supplies::build(&mut world, records, prefabs);
        ai::build(&mut world, records, prefabs);
        wiring::build(&mut world, records, prefabs);
        decals::build(&mut world, records, prefabs);
        hull_paint::build(&mut world, records);
        upgrades::build(&mut world, records);
        docking::build(&mut world, records, prefabs);
        misc_items::build(&mut world, records, prefabs);
        machines::singular::build(&mut world, records);
        events::build(&mut world, records, prefabs);
        npcs::build(&mut world);
        ballast_flora::build(&mut world, records, prefabs);
        level_items::build(&mut world, prefabs);
        scanner::build(&mut world, prefabs);
        occupant::build(&mut world, prefabs);
        talents::build(&mut world, records, prefabs);
        makers::build(&mut world, records, prefabs);
        fabricators::resume(&mut world, half_made);

        let mut schedule = tick_schedule();
        water::add_systems(&mut schedule);
        power::add_systems(&mut schedule);
        machines::add_systems(&mut schedule);
        items::add_systems(&mut schedule);
        inventory::add_systems(&mut schedule);
        effects::add_systems(&mut schedule);
        repair::add_systems(&mut schedule);
        weapons::add_systems(&mut schedule);
        repair_tool::add_systems(&mut schedule);
        fabricators::add_systems(&mut schedule);
        signals::add_systems(&mut schedule);
        walls::add_systems(&mut schedule);
        fire::add_systems(&mut schedule);
        characters::add_systems(&mut schedule);
        ai::add_systems(&mut schedule);
        crew::add_systems(&mut schedule);
        wiring::add_systems(&mut schedule);
        decals::add_systems(&mut schedule);
        misc_items::add_systems(&mut schedule);
        ballast_flora::add_systems(&mut schedule);
        talents::add_systems(&mut schedule);
        schedule.add_systems(
            (level_triggers::update, level::update_level)
                .chain()
                .in_set(TickSet::Level),
        );
        schedule.add_systems(level::update_damage_depth.in_set(TickSet::Hulls));
        schedule.add_systems(water::follow_submarine_bodies.in_set(TickSet::PostPhysics));
        // Rope flags reset after the animation stage (`ropes.md` §8).
        schedule.add_systems(ropes::reset_flags.in_set(TickSet::Physics));
        schedule.add_systems(count_tick.in_set(TickSet::Deferred));
        Self {
            world,
            schedule,
            clock: FixedClock::new(),
        }
    }

    /// Runs one tick.
    pub fn tick(&mut self) {
        item_contacts::begin(&mut self.world);
        // How tense it is (`events.md` §5.1 step 3).
        music::update(&mut self.world, STEP as f32);
        // What a multiplayer client hears of from the server
        // (`net-client-simulation.md` §1).
        let decides = !net::is_client(&self.world);
        if decides {
            creatures::hand_out(&mut self.world);
            // The event manager runs first (`events` module docs).
            events::update(self, STEP as f32);
            // Campaign NPC interactions (`npc-interactions.md` §4.1).
            npcs::update(self);
            thalamus::update(self);
            // Who takes part this tick (`game-loop.md` §4.1).
            creatures::update(self);
            // Commanders of AI crews give their orders (`ship-command.md`
            // §2).
            ship_command::update(self);
            // Small talk (`ai-human.md` §17.2).
            crew::chatter::update(self);
        }
        having::refresh(&mut self.world);
        self.schedule.run(&mut self.world);
        scanner::update(&mut self.world);
        if decides {
            makers::update(self);
            feats::update(&mut self.world, STEP as f32);
        }
        occupant::update(&mut self.world);
        effects::speak_forced_lines(self);
        missions::note_interactions(&mut self.world);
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

    /// The stream of draws that nobody else has to repeat.
    pub fn unsynced(&self) -> MtRandom {
        let stream = self.world.get_resource::<Unsynced>();
        stream.map_or_else(|| MtRandom::from_u32(0), |u| u.0.clone())
    }

    /// Goes on with that stream from here.
    pub fn set_unsynced(&mut self, stream: MtRandom) {
        self.world.insert_resource(Unsynced(stream));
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
    /// (`repair.md` §1.2: indestructible and invulnerable items, the power
    /// net's flags and OnBroken at a crossing of 0). Returns false for
    /// unknown items.
    pub fn set_item_condition(&mut self, id: EntityId, value: f32) -> bool {
        let Some(entity) = self.world.resource::<EntityIndex>().get(id) else {
            return false;
        };
        if self.world.get::<ItemCondition>(entity).is_none() {
            return false;
        }
        repair::set_condition(&mut self.world, entity, value);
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

    /// Debug: sets every door and hatch to `open` (like a `set_state`
    /// signal, doors.md §5.2; welded doors refuse). Returns how many
    /// changed.
    pub fn set_all_doors(&mut self, open: bool) -> usize {
        let items = self.world.resource::<EntityOrder>().items.clone();
        let mut changed = 0;
        for e in items {
            if let Some(mut door) = self.world.get_mut::<DoorState>(e)
                && door.open != open
                && door.set_state(open)
            {
                changed += 1;
            }
        }
        changed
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

    /// Starts a real fire at a world point (`fire.md` §3.1). `size` goes
    /// through the size setter as status effects and scripted events do.
    /// Returns the fire's id, or `None` when no fire started.
    pub fn start_fire(&mut self, point: [f32; 2], size: Option<[f32; 2]>) -> Option<u64> {
        let start = FireStart {
            size,
            ..FireStart::at(point)
        };
        fire::start_fire(&mut self.world, &start)
    }

    /// Starts a psychosis fake fire (`fire.md` §11) at a world point, with
    /// `hull` tried first. It survives only while
    /// [`Simulation::set_local_psychosis`] is above 0.
    pub fn start_fake_fire(&mut self, point: [f32; 2], hull: Option<EntityId>) -> Option<u64> {
        let hint = hull.and_then(|id| self.world.resource::<EntityIndex>().get(id));
        let start = FireStart {
            hint,
            fake: Some(FakeFire {
                max_size: fire::PSYCHOSIS_MAX_SIZE,
                psychosis: true,
            }),
            from_network: true,
            ..FireStart::at(point)
        };
        fire::start_fire(&mut self.world, &start)
    }

    /// Extinguishing tool hook (`fire.md` §6.2): fires whose range box
    /// contains one of the world sample points shrink by
    /// `amount_per_second` × dt. Returns how many fires were hit.
    pub fn extinguish_at(
        &mut self,
        points: &[[f32; 2]],
        hull: Option<EntityId>,
        amount_per_second: f32,
    ) -> usize {
        let hint = hull.and_then(|id| self.world.resource::<EntityIndex>().get(id));
        fire::extinguish_at(&mut self.world, points, hint, amount_per_second)
    }

    /// Psychosis fake flood hook (`fire.md` §6.2): every fake fire shrinks
    /// by `amount_per_second` × dt.
    pub fn extinguish_fake_fires(&mut self, amount_per_second: f32) {
        fire::extinguish_fake_fires(&mut self.world, amount_per_second);
    }

    /// Steam that fires have given off since the last call, with the hull
    /// (`fire.md` §14.2).
    pub fn take_fire_steam(&mut self) -> Vec<(EntityId, fire::FireSteam)> {
        let steam = std::mem::take(&mut self.world.resource_mut::<Fires>().steam);
        steam
            .into_iter()
            .filter_map(|s| Some((self.world.get::<GameId>(s.hull)?.0, s)))
            .collect()
    }

    /// Psychosis strength of the locally controlled character (0 when
    /// there is none); fake psychosis fires go out while it is ≤ 0.
    pub fn set_local_psychosis(&mut self, strength: f32) {
        self.world.resource_mut::<Fires>().local_psychosis = strength;
    }

    /// What this tick's fires reach (for the character and item systems).
    pub fn fire_damage(&self) -> &[FireDamageArea] {
        &self.world.resource::<Fires>().damage
    }
    /// The burning fires (real, then fake per hull), as
    /// [`SimSnapshot::fires`] without building the whole snapshot.
    pub fn fires(&self) -> Vec<FireSnapshot> {
        fire::snapshot(&self.world)
    }

    /// Oxygen ÷ volume of a hull (`None` for an unknown hull).
    pub fn hull_oxygen_fraction(&self, hull: EntityId) -> Option<f32> {
        let h = self.hull_state(hull)?;
        let volume = h.volume();
        Some(if volume > 0.0 { h.oxygen / volume } else { 0.0 })
    }

    /// Lethal pressure of a hull (`None` for an unknown hull).
    pub fn hull_lethal_pressure(&self, hull: EntityId) -> Option<f32> {
        self.hull_state(hull).map(|h| h.lethal)
    }

    /// A hull's state by game id. Docking hulls carry a freed id that is
    /// not in the id index (`docking-port.md` §8.1 step 7), so they are
    /// found among the hulls.
    fn hull_state(&self, hull: EntityId) -> Option<&HullState> {
        if let Some(e) = self.world.get_resource::<EntityIndex>()?.get(hull)
            && let Some(h) = self.world.get::<HullState>(e)
        {
            return Some(h);
        }
        self.world
            .resource::<EntityOrder>()
            .hulls
            .iter()
            .find(|&&e| self.world.get::<GameId>(e).is_some_and(|g| g.0 == hull))
            .and_then(|&e| self.world.get::<HullState>(e))
    }

    /// The doors in item list order, as [`SimSnapshot::doors`].
    pub fn doors(&self) -> Vec<DoorSnapshot> {
        having::having::<DoorState>(&self.world, &self.world.resource::<EntityOrder>().items)
            .filter_map(|e| doors::snapshot(self.world.get_entity(e).ok()?))
            .collect()
    }

    /// The hulls, in list order ([`SimSnapshot::hulls`]).
    pub fn hull_snapshots(&self) -> Vec<HullSnapshot> {
        let order = self.world.resource::<EntityOrder>();
        order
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
                    // Also a film of water that only the player sees.
                    draw_surface: if h.update || h.draw_surface > h.bottom() + 1.0 {
                        h.draw_surface
                    } else {
                        h.bottom()
                    },
                    waves: if h.update {
                        h.heights.clone()
                    } else {
                        Vec::new()
                    },
                })
            })
            .collect()
    }

    /// The damaged walls ([`SimSnapshot::walls`]).
    pub fn wall_snapshots(&self) -> Vec<WallSnapshot> {
        walls::snapshot(&self.world)
    }

    /// The characters as they are drawn ([`SimSnapshot::characters`]).
    pub fn drawn_characters(&self) -> Vec<CharacterSnapshot> {
        characters::drawn(&self.world)
    }

    /// Is a living character of another team than `team` in a hull, besides
    /// `besides`? Characters without a team of their own count.
    pub fn intruders_in(
        &self,
        hull: EntityId,
        team: abyssal_content::jobs::Team,
        besides: Option<EntityId>,
    ) -> bool {
        let world = &self.world;
        let Some(hull) = world.resource::<EntityIndex>().get(hull) else {
            return false;
        };
        characters::control::order(world).into_iter().any(|e| {
            let here = world
                .get::<Ragdoll>(e)
                .is_some_and(|r| r.hull == Some(hull));
            here && world
                .get::<Character>(e)
                .is_some_and(|c| c.alive && Some(c.id) != besides)
                && info::info_of(world, e).is_none_or(|i| i.team != team)
        })
    }

    /// The pumps ([`SimSnapshot::pumps`]).
    pub fn pump_snapshots(&self) -> Vec<PumpSnapshot> {
        machines::pump_snapshots(&self.world)
    }

    /// The engines ([`SimSnapshot::engines`]).
    pub fn engine_snapshots(&self) -> Vec<EngineSnapshot> {
        machines::devices::engine_snapshots(&self.world)
    }

    /// The reactors ([`SimSnapshot::reactors`]).
    pub fn reactor_snapshots(&self) -> Vec<ReactorSnapshot> {
        machines::devices::reactor_snapshots(&self.world)
    }

    /// The steering components ([`SimSnapshot::steering`]).
    pub fn steering_snapshots(&self) -> Vec<SteeringSnapshot> {
        machines::devices::steering_snapshots(&self.world)
    }

    /// Extracts everything the client draws. It copies the whole list of
    /// each kind: who needs one list asks for that one.
    pub fn snapshot(&self) -> SimSnapshot {
        SimSnapshot {
            tick: self.ticks(),
            hulls: self.hull_snapshots(),
            doors: self.doors(),
            powered: self.power().snapshot(),
            pumps: self.pump_snapshots(),
            oxygen_generators: machines::generator_snapshots(&self.world),
            walls: self.wall_snapshots(),
            fires: fire::snapshot(&self.world),
            characters: self.drawn_characters(),
            gaps: water::flow_view(&self.world).gaps,
            reactors: self.reactor_snapshots(),
            engines: self.engine_snapshots(),
            steering: self.steering_snapshots(),
            inventories: inventory::ecs_snapshot(&self.world),
            repairs: repair::snapshot(&self.world),
        }
    }
}

fn count_tick(mut ticks: ResMut<TickCount>) {
    ticks.0 += 1;
}
