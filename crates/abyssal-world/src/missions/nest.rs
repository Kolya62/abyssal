// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Nests: eggs in a cave and the creatures that guard them.
//!
//! Rules: `docs/specs/missions.md` §7.5; the nest's walls in
//! `docs/specs/level-objects.md` §4.9.

use std::sync::Arc;

use abyssal_content::missions::MissionPrefab;
use abyssal_content::status_effects::{AcceptAll, StatusEffectDef, parse_status_effect};
use abyssal_core::random::{random_index, range_f32};
use abyssal_sim::{EntityId, Simulation};

use super::elements::{amount, flag, float, int, item_prefab, text};
use super::place::{Place, put_back, random_seed, synced, unsynced_amount};
use super::positions;
use crate::level::Level;
use crate::level::math::Vec2;
use crate::level::objects::LevelObject;
use crate::round::level::{Nest as Walls, make_nest_objects};

const CAVE: u32 = 4;
const RUIN: u32 = 8;
const WRECK: u32 = 16;

// Matches original behaviour: how the eggs sit on the walls (§7.5 step 3).
const TRIES: usize = 10;
const APART: f32 = 30.0;
const OFF_THE_WALL: f32 = 10.0;
/// Creatures appear within this distance of the nest (px).
const SCATTER: f32 = 100.0;
/// Items this far away count as taken (px).
const TAKEN: f32 = 3000.0;

/// Everything is destroyed or taken.
pub const DONE: i32 = 1;

/// An egg.
#[derive(Debug, Clone)]
struct Egg {
    item: EntityId,
    /// Runs once when somebody comes near.
    approach: Option<Arc<StatusEffectDef>>,
}

/// A nest mission during a round.
#[derive(Debug, Clone, Default)]
pub struct Nest {
    eggs: Vec<Egg>,
    /// Where the nest is.
    pub position: [f32; 2],
    /// Its cave.
    pub cave: Option<usize>,
    /// The nest's objects, for the round's level.
    pub objects: Vec<LevelObject>,
    item_radius: f32,
    approach_radius: f32,
    monster_radius: f32,
    /// Species and amounts that still wait.
    monsters: Vec<(String, [i32; 2])>,
    delivery: bool,
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Nest {
    /// What a client expects before the server tells of the nest.
    pub fn expected(prefab: &MissionPrefab) -> Self {
        let el = &prefab.element;
        let item_radius = float(el, "itemspawnradius", 800.0);
        let approach_radius = float(el, "approachitemsradius", item_radius * 2.0);
        Self {
            item_radius,
            approach_radius,
            monster_radius: float(el, "monsterspawnradius", approach_radius * 2.0),
            delivery: flag(el, "requiredelivery", false),
            ..Self::default()
        }
    }

    /// The server's eggs are here; the nest's walls grow on every machine.
    pub(super) fn receive(
        &mut self,
        prefab: &MissionPrefab,
        sim: &mut Simulation,
        s: &Place<'_>,
        (cave, position): (Option<usize>, [f32; 2]),
        items: &[EntityId],
    ) {
        (self.cave, self.position) = (cave, position);
        if let (Some(cave), Some(level)) = (cave, s.level)
            && cave < level.caves.len()
        {
            self.grow_walls(prefab, sim, s, level, cave);
        }
        for &item in items {
            sim.hang_still(item);
            self.eggs.push(Egg {
                item,
                approach: None,
            });
        }
    }

    /// Puts the objects of the nest into its cave.
    fn grow_walls(
        &mut self,
        prefab: &MissionPrefab,
        sim: &mut Simulation,
        s: &Place<'_>,
        level: &Level,
        cave: usize,
    ) {
        let el = &prefab.element;
        let mut rng = synced(sim);
        let made = make_nest_objects(
            s.content,
            sim,
            level,
            Walls {
                cave,
                centre: Vec2::new(self.position[0], self.position[1]).trunc(),
                radius: float(el, "nestobjectradius", self.item_radius * 2.0),
                amount: int(el, "nestobjectamount", 10),
            },
            &mut rng,
        );
        put_back(sim, rng);
        match made {
            Ok(o) => self.objects = o,
            Err(e) => tracing::error!("nest mission \"{}\": {e}", prefab.identifier),
        }
    }

    /// §7.5 "Start".
    pub fn start(prefab: &MissionPrefab, sim: &mut Simulation, s: &Place<'_>) -> Self {
        let el = &prefab.element;
        let types = positions::parse_types(text(el, "spawntype")).unwrap_or(CAVE | RUIN);
        let multiplayer = sim.is_multiplayer();
        let mut out = Self {
            position: s.item_position(sim, types, &[RUIN, CAVE, WRECK]),
            monsters: el
                .children_named("monster")
                .filter(|m| multiplayer || !flag(m, "multiplayeronly", false))
                .map(|m| (text(m, "character").to_owned(), amount(m)))
                .collect(),
            ..Self::expected(prefab)
        };
        let mut walls = Vec::new();
        if types == CAVE
            && let Some(level) = s.level
        {
            let nest = Vec2::new(out.position[0], out.position[1]);
            out.cave = (0..level.caves.len()).reduce(|a, b| {
                let d = |c: usize| {
                    level.caves[c]
                        .area
                        .centre()
                        .to_vec2()
                        .distance_squared(nest)
                };
                if d(b) < d(a) { b } else { a }
            });
            if let Some(cave) = out.cave {
                out.grow_walls(prefab, sim, s, level, cave);
            }
            (walls, out.item_radius) = level.nest_walls(nest, out.item_radius);
        }
        for item in el.child("items").map_or(&[][..], |c| &c.children) {
            let Some(kind) = item_prefab(sim, item, &prefab.identifier) else {
                continue;
            };
            let (at, angle) = out.place(sim, &walls);
            let Some(id) = sim.spawn_level_item_at(kind, at, angle) else {
                continue;
            };
            sim.tag_item(id, &["nestmission", &prefab.identifier]);
            let approach = item.child("statuseffectonapproach").map(|c| {
                let (def, problems) = parse_status_effect(c, &AcceptAll, false);
                for e in problems.errors {
                    tracing::error!("nest mission \"{}\": {e}", prefab.identifier);
                }
                Arc::new(def)
            });
            out.eggs.push(Egg { item: id, approach });
        }
        out
    }

    /// Where the next egg sits, and how it is turned.
    fn place(&self, sim: &mut Simulation, walls: &[([Vec2; 2], Vec2)]) -> ([f32; 2], f32) {
        let mut out = (self.position, 0.0);
        let mut rng = synced(sim);
        for _ in 0..TRIES {
            let Some(i) = random_index(&mut rng, walls.len()) else {
                break;
            };
            let ([a, b], normal) = walls[i];
            let at = Vec2::lerp(a, b, range_f32(&mut rng, 0.1, 0.9)) + normal * OFF_THE_WALL;
            let angle = normal.y.atan2(normal.x) - std::f32::consts::FRAC_PI_2;
            out = ([at.x, at.y], angle);
            let free = self.eggs.iter().all(|e| {
                sim.mission_item(e.item).is_none_or(|i| {
                    // Quirk: the squared distance against the distance.
                    distance(i.position, out.0).powi(2) > APART
                })
            });
            if free {
                break;
            }
        }
        put_back(sim, rng);
        out
    }

    /// One update; the new state.
    pub fn update(
        &mut self,
        sim: &mut Simulation,
        state: i32,
        s: &Place<'_>,
        at_exit: bool,
    ) -> i32 {
        match state {
            0 => {
                let nearest = { s.players(sim).into_iter() }
                    .map(|p| distance(p, self.position))
                    .min_by(f32::total_cmp);
                if let Some(d) = nearest {
                    self.approached(sim, d, s);
                }
                if self.taken(sim, s) { DONE } else { 0 }
            }
            DONE if at_exit => 2,
            _ => state,
        }
    }

    /// Somebody is `d` away from the nest.
    fn approached(&mut self, sim: &mut Simulation, d: f32, s: &Place<'_>) {
        if d < self.approach_radius {
            for (k, egg) in self.eggs.iter_mut().enumerate() {
                if let Some(e) = egg.approach.take()
                    && sim.mission_item(egg.item).is_some()
                {
                    let key = (0x4E57 << 32) | (u64::from(egg.item.0) << 8) | k as u64;
                    sim.apply_mission_effect(egg.item, &e, key);
                }
            }
        }
        if d >= self.monster_radius {
            return;
        }
        for (species, range) in std::mem::take(&mut self.monsters) {
            for _ in 0..unsynced_amount(sim, range) {
                let mut at = self.position;
                for _ in 0..TRIES {
                    let v = {
                        use abyssal_sim::sim::components::Unsynced;
                        let mut u = sim.world_mut().resource_mut::<Unsynced>();
                        abyssal_core::random::vector(&mut u.0, SCATTER)
                    };
                    let p = [self.position[0] + v[0], self.position[1] + v[1]];
                    if !s
                        .level
                        .is_some_and(|l| l.is_inside_wall(Vec2::new(p[0], p[1])))
                    {
                        at = p;
                        break;
                    }
                }
                let seed = random_seed(sim);
                if let Err(e) = sim.spawn_creature(&s.content.characters, &species, at, &seed) {
                    tracing::error!("nest mission: \"{species}\": {e}");
                }
            }
        }
    }

    /// Nothing is left of the nest (§7.5 "Destroyed or retrieved").
    pub fn taken(&self, sim: &Simulation, s: &Place<'_>) -> bool {
        self.eggs.iter().all(|e| {
            if self.delivery {
                return s.aboard(sim, e.item);
            }
            let Some(i) = sim.mission_item(e.item) else {
                return true;
            };
            i.condition <= 0.0
                || i.holder.is_some_and(|h| sim.players().contains(&h))
                || distance(i.position, self.position) > TAKEN.max(self.item_radius * 2.0)
                || s.aboard(sim, e.item)
        })
    }

    /// The end: delivered eggs stay where they were brought.
    pub fn end(&mut self, sim: &mut Simulation) {
        for e in self.eggs.drain(..) {
            if self.delivery {
                sim.remove_mission_item(e.item);
            }
        }
    }

    /// The eggs (tests).
    pub fn items(&self) -> Vec<EntityId> {
        self.eggs.iter().map(|e| e.item).collect()
    }

    /// What the lists show mid-round.
    pub fn display(&self, state: i32) -> Option<bool> {
        (state > 0 && !self.delivery).then_some(true)
    }
}
