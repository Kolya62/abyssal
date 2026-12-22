// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Artifact and malfunction events.
//!
//! Rules: `docs/specs/events.md` §10.9, §10.10. Vanilla uses neither.

use abyssal_core::random::{random_index, range_i32, value};

use super::level::{AreaFilter, EventLevel, LevelPlace, place, sub_position};
use super::world as w;
use crate::EntityId;
use crate::sim::info::SyncedRng;
use crate::sim::inventory::{Inventories, InventoryDefs};
use crate::sim::level::{ItemPlace, LevelState};
use crate::sim::{ItemCondition, Simulation};

// Matches original behaviour: where an artifact may lie (§10.9), px.
const SUB_DISTANCE: f32 = 10_000.0;
const SPREAD: f32 = 500.0;
const WALL_OFFSET: f32 = 30.0;
/// A submarine this close to an exit of the level is at it
/// (`round-flow.md` §7.4).
const EXIT_DISTANCE: f32 = 6000.0;

/// An artifact event.
#[derive(Debug, Clone)]
pub(crate) struct ArtifactRun {
    identifier: String,
    at: Option<[f32; 2]>,
    item: Option<EntityId>,
    /// It was on board.
    found: bool,
}

impl ArtifactRun {
    pub fn new(identifier: &str) -> Self {
        Self {
            identifier: identifier.to_owned(),
            at: None,
            item: None,
            found: false,
        }
    }

    /// Chooses the place: two kinds of places, one synced draw between them.
    pub fn init(&mut self, sim: &mut Simulation, area: Option<AreaFilter>) {
        let mut rng = sim.world().resource::<SyncedRng>().0.clone();
        let types = if value(&mut rng) < 0.5 {
            place::MAIN_PATH | place::SIDE_PATH
        } else {
            place::CAVE | place::RUIN
        };
        let filter = |p: &LevelPlace| area.is_none_or(|a| a.accepts(p));
        let world = sim.world();
        self.at = Some(
            world
                .get_resource::<LevelState>()
                .and_then(|l| {
                    l.runtime.as_ref()?.item_place(
                        world,
                        &ItemPlace {
                            types,
                            sub_distance: SUB_DISTANCE,
                            spread: SPREAD,
                            wall_offset: WALL_OFFSET,
                            filter: &filter,
                        },
                        &mut rng,
                    )
                })
                .unwrap_or_default(),
        );
        sim.world_mut().resource_mut::<SyncedRng>().0 = rng;
    }

    /// One tick; true when the event is finished.
    pub fn update(&mut self, sim: &mut Simulation) -> bool {
        if let Some(at) = self.at.take() {
            let prefab = sim.world().get_resource::<InventoryDefs>().and_then(|d| {
                d.0.iter()
                    .position(|d| d.identifier.eq_ignore_ascii_case(&self.identifier))
            });
            let Some(prefab) = prefab else {
                tracing::error!("artifact event: no item \"{}\"", self.identifier);
                return true;
            };
            self.item = sim.spawn_level_item(prefab, at);
            if let Some(item) = self.item {
                put_in_holder(sim, item);
            }
        }
        let Some(item) = self.item.and_then(|i| sim.mission_item(i)) else {
            return false;
        };
        if !self.found {
            self.found = item.sub.is_some();
            return false;
        }
        at_an_exit(sim)
    }
}

/// The first artifact holder of the open level that takes the item.
fn put_in_holder(sim: &mut Simulation, item: EntityId) {
    for holder in sim.items_with_tag("artifactholder") {
        let world = sim.world();
        let loose = w::entity(world, holder)
            .is_some_and(|e| world.get::<crate::sim::SubIndex>(e).is_none());
        let holds = world
            .get_resource::<Inventories>()
            .is_some_and(|s| !s.owned_by(holder).is_empty());
        if loose && holds && sim.combine_items(holder, item, None) {
            return;
        }
    }
}

/// The main submarine is at either end of the level.
fn at_an_exit(sim: &Simulation) -> bool {
    let world = sim.world();
    let (Some(main), Some(level)) = (
        super::actions::main_sub(world),
        world.get_resource::<EventLevel>(),
    ) else {
        return false;
    };
    let docked = world
        .get_resource::<crate::sim::docking::DockedSubs>()
        .map(|d| d.docked_to(main))
        .unwrap_or_default();
    docked
        .iter()
        .any(|&s| super::level::is_type(world, s, "outpost"))
        || sub_position(world, main).is_some_and(|p| {
            [level.start[1], level.end[1]]
                .iter()
                .any(|e| (e[0] - p[0]).hypot(e[1] - p[1]) < EXIT_DISTANCE)
        })
}

/// A malfunction event.
#[derive(Debug, Clone)]
pub(crate) struct MalfunctionRun {
    amount: [i32; 2],
    decrease: f32,
    duration: f32,
    identifiers: Vec<String>,
    /// Failing items, with repeats.
    items: Vec<EntityId>,
    timer: f32,
}

impl MalfunctionRun {
    pub fn new(amount: [i32; 2], decrease: f32, duration: f32, identifiers: &[String]) -> Self {
        Self {
            amount,
            decrease,
            duration,
            identifiers: identifiers.to_vec(),
            items: Vec::new(),
            timer: 0.0,
        }
    }

    pub fn init(&mut self, sim: &mut Simulation) {
        let world = sim.world();
        let matching: Vec<EntityId> = w::items(world)
            .into_iter()
            .filter(|&e| world.get::<ItemCondition>(e).is_some_and(|c| c.value > 0.0))
            .filter(|&e| {
                w::item_identifier(world, e)
                    .is_some_and(|i| self.identifiers.iter().any(|x| x.eq_ignore_ascii_case(&i)))
            })
            .filter_map(|e| w::game_id(world, e))
            .collect();
        let mut rng = sim.world_mut().resource_mut::<SyncedRng>();
        // Quirk: the maximum is exclusive.
        for _ in 0..range_i32(&mut rng.0, self.amount[0], self.amount[1]) {
            let Some(i) = random_index(&mut rng.0, matching.len()) else {
                break;
            };
            self.items.push(matching[i]);
        }
    }

    /// One tick; true when the event is finished.
    pub fn update(&mut self, sim: &mut Simulation, dt: f32) -> bool {
        if self.items.is_empty() || self.timer >= self.duration {
            return true;
        }
        let condition = |sim: &Simulation, i: EntityId| {
            w::entity(sim.world(), i)
                .and_then(|e| sim.world().get::<ItemCondition>(e))
                .map_or(0.0, |c| c.value)
        };
        self.items.retain(|&i| condition(sim, i) > 0.0);
        for &i in &self.items {
            let left = condition(sim, i) - self.decrease / self.duration * dt;
            sim.set_item_condition(i, left);
        }
        self.timer += dt;
        false
    }
}
