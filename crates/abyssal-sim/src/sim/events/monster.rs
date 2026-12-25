// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Monster events: creatures made at the round start, held back, and let
//! into the level at a place the crew cannot see.
//!
//! Rules: `docs/specs/events.md` §10.1–§10.7; `docs/specs/level-creatures.md`
//! §3.9, §4, §6.1.

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::events::prefab::MonsterDef;
use abyssal_core::random::{random_index, range_f32, range_i32, value, vector};
use bevy_ecs::prelude::World;

use super::level::{
    AreaFilter, EventLevel, LevelPlace, bottom_at, inside_wall, is_type, place, reference,
    sight_in_level, sub_position, thalamus_lives,
};
use super::world::{self as w, EventWorld};
use crate::EntityId;
use crate::physics::category;
use crate::sim::characters::Character;
use crate::sim::creatures;
use crate::sim::effects::target::hull_at;
use crate::sim::{Physics, Simulation, Unsynced};

// Matches original behaviour: the distances of §10.3–§10.4 (px).
/// The default sonar range; paths spawn nearly outside of it.
const SONAR_RANGE: f32 = 10_000.0;
const SONAR_SHARE: f32 = 0.9;
/// A place farther than this waits for the submarine: the closest is taken.
const FAR: f32 = 15_000.0;
/// Abyss creatures keep this distance from the main submarine.
const ABYSS_DISTANCE: f32 = 20_000.0;
/// Default `spawndistance` by place.
const NEAR_CAVE: f32 = 8000.0;
const NEAR_RUIN: f32 = 5000.0;
const NEAR_WRECK: f32 = 3000.0;
/// Tries to scatter one creature.
const TRIES: usize = 10;
/// Spawn flag of enemy waypoints.
const ENEMY: u8 = 2;

const PATHS: u32 = place::MAIN_PATH | place::SIDE_PATH;
const ENCLOSED: u32 = place::RUIN | place::WRECK | place::CAVE | place::ABYSS_CAVE;

fn squared(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

/// A monster event of the round.
#[derive(Debug, Clone)]
pub(crate) struct MonsterRun {
    def: MonsterDef,
    /// Its creatures; none before initialisation (§10.7).
    pub monsters: Vec<EntityId>,
    /// Does nothing any more.
    pub disallowed: bool,
    reset_time: f32,
    reset_timer: f32,
    /// The parent set recreates its events (§10.6).
    set_resets: bool,
    /// Where they will come in.
    pub at: Option<[f32; 2]>,
    chosen: Option<LevelPlace>,
    pending: bool,
    ready: bool,
    /// Creatures on their way: seconds left, the creature, the last one.
    releases: Vec<(f32, EntityId, bool)>,
}

impl MonsterRun {
    pub fn new(def: &MonsterDef) -> Self {
        Self {
            def: def.clone(),
            monsters: Vec::new(),
            disallowed: false,
            reset_time: def.reset_time,
            reset_timer: 0.0,
            set_resets: false,
            at: None,
            chosen: None,
            pending: false,
            ready: false,
            releases: Vec::new(),
        }
    }

    /// §10.2: the creatures exist from now on, held back. `reset` = the
    /// parent set's reset time.
    pub fn init(&mut self, sim: &mut Simulation, characters: &CharacterPrefabs, reset: f32) {
        self.set_resets = reset > 0.0;
        if self.reset_time == 0.0 {
            self.reset_time = reset;
        }
        if crate::sim::pvp::no_monsters(sim.world()) {
            self.disallowed = true;
            return;
        }
        let n = {
            let mut u = sim.world_mut().resource_mut::<Unsynced>();
            range_i32(
                &mut u.0,
                self.def.min_amount,
                self.def.max_amount.saturating_add(1),
            )
        };
        let seed = sim
            .world()
            .get_resource::<EventLevel>()
            .map_or_else(String::new, |l| l.seed.clone());
        // Creatures that appear do not change the rooms.
        let before = crate::sim::characters::keep_env(sim.world_mut());
        for i in 0..n.max(0) {
            match sim.spawn_creature(
                characters,
                &self.def.species,
                [0.0; 2],
                &format!("{i}{seed}"),
            ) {
                Ok(id) => {
                    if let Some(p) = self.def.play_dead_probability.filter(|p| *p >= 0.0) {
                        let roll = value(&mut sim.world_mut().resource_mut::<Unsynced>().0);
                        set_can_play_dead(sim.world_mut(), id, roll <= p);
                    }
                    creatures::hold(sim, id, true);
                    self.monsters.push(id);
                }
                Err(e) => {
                    tracing::warn!("monster event: {} cannot spawn: {e}", self.def.species);
                    self.disallowed = true;
                }
            }
        }
        crate::sim::characters::release_env(sim.world_mut(), before);
    }

    fn flags(&self, any: u32) -> bool {
        self.def.spawn_type & any != 0
    }

    /// Minimum distance to a submarine (§10.3.1).
    fn sub_distance(&self, world: &World, sub: usize) -> f32 {
        let size = world
            .get_resource::<Physics>()
            .and_then(|p| p.0.submarine_borders(sub))
            .map_or(0, |b| b.w.max(b.h)) as f32;
        let outpost = world
            .get_resource::<EventLevel>()
            .is_some_and(|l| l.outpost);
        let d = if outpost {
            size
        } else {
            size.max(SONAR_RANGE * SONAR_SHARE)
        };
        if self.flags(place::ABYSS) { d * 2.0 } else { d }
    }

    /// The places the event may use now (§10.3 "Available positions").
    fn available(&self, world: &World, area: Option<AreaFilter>) -> Vec<LevelPlace> {
        let Some(level) = world.get_resource::<EventLevel>() else {
            return Vec::new();
        };
        level
            .places
            .iter()
            .filter(|p| self.def.spawn_type & p.kind != 0)
            .filter(|p| area.is_none_or(|a| a.accepts(p)))
            .filter(|p| match p.sub {
                Some(s) => !thalamus_lives(world, s),
                None => {
                    p.kind & PATHS == 0
                        || !(inside_wall(world, p.position)
                            || p.position[1] < bottom_at(world, p.position[0])
                            || hull_at(world, p.position).is_some())
                }
            })
            .copied()
            .collect()
    }

    /// The place on a path: ahead of the submarine, outside its sonar
    /// (§10.3 "Choosing").
    fn on_a_path(
        &self,
        world: &World,
        places: &[LevelPlace],
        near: Option<usize>,
    ) -> Option<LevelPlace> {
        let chosen = near.and_then(|s| sub_position(world, s));
        let reference = || {
            reference(world, true)
                .filter(|r| r.sub.is_some())
                .map(|r| r.position)
                .or_else(|| sub_position(world, super::actions::main_sub(world)?))
        };
        let at = chosen.or_else(reference)?;
        let subs: Vec<f32> = (0..w::submarine_count(world))
            .filter(|&s| is_type(world, s, "player") || is_type(world, s, "aicontrolled"))
            .map(|s| self.sub_distance(world, s).powi(2))
            .collect();
        let mut best: Option<(f32, LevelPlace)> = None;
        for p in places {
            let d = squared(p.position, at);
            for &min in &subs {
                // Quirk: the distance is always the one to the reference
                // submarine.
                if d < min {
                    continue;
                }
                let ahead = p.position[0] > at[0];
                let better = match &best {
                    None => true,
                    Some((b, c)) if c.position[0] < at[0] => d < *b || ahead,
                    Some((b, c)) if c.position[0] > at[0] => d < *b && ahead,
                    Some(_) => false,
                };
                if better {
                    best = Some((d, *p));
                }
            }
        }
        let mut closest = best.map_or(f32::INFINITY, |(d, _)| d);
        let mut chosen = best.map(|(_, p)| p);
        if closest > FAR * FAR {
            for p in places {
                let d = squared(p.position, at);
                if d < closest {
                    closest = d;
                    chosen = Some(*p);
                }
            }
        }
        chosen
    }

    /// §10.3; without a place the event is over.
    fn choose_place(&mut self, sim: &mut Simulation, area: Option<AreaFilter>) {
        let world = sim.world();
        let mut places = self.available(world, area);
        if !self.flags(ENCLOSED) && self.flags(place::ABYSS) {
            let mains: Vec<[f32; 2]> = crate::sim::pvp::main_subs(world)
                .filter_map(|s| sub_position(world, s))
                .collect();
            places.retain(|p| {
                let near = |m: &[f32; 2]| squared(p.position, *m) < ABYSS_DISTANCE * ABYSS_DISTANCE;
                !mains.iter().any(near)
            });
        }
        if places.is_empty() {
            self.disallowed = true;
            return;
        }
        let chosen = if self.flags(ENCLOSED | place::ABYSS) {
            let mut u = sim.world_mut().resource_mut::<Unsynced>();
            random_index(&mut u.0, places.len()).map(|i| places[i])
        } else {
            // In a duel of two submarines either of them may be the one.
            let mains: Vec<usize> = crate::sim::pvp::main_subs(world).collect();
            let near = (mains.len() == 2).then(|| {
                let mut u = sim.world_mut().resource_mut::<Unsynced>();
                random_index(&mut u.0, 2).map(|i| mains[i])
            });
            self.on_a_path(sim.world(), &places, near.flatten())
        };
        // Quirk: without a valid place the creatures come in at the origin.
        self.at = Some([0.0; 2]);
        self.pending = true;
        self.chosen = chosen;
        let Some(chosen) = chosen else { return };
        self.at = Some(chosen.position);
        let world = sim.world();
        let ruin_sub = chosen.ruin.and_then(|r| {
            world
                .get_resource::<EventLevel>()?
                .ruins
                .get(r)
                .and_then(|(s, _)| *s)
        });
        if chosen.sub.is_some() || chosen.ruin.is_some() {
            let sub = chosen.sub.or(ruin_sub);
            let points = spawn_points(world, sub, &self.def.spawn_point_tag);
            let pick = random_index(
                &mut sim.world_mut().resource_mut::<Unsynced>().0,
                points.len(),
            );
            match pick {
                Some(i) => self.at = Some(points[i]),
                None => {
                    self.at = None;
                    self.pending = false;
                    self.disallowed = true;
                }
            }
        } else if chosen.kind & PATHS != 0 && self.def.offset > 0.0 {
            self.move_ahead(world, chosen);
        }
    }

    /// The `offset` along the tunnels (§10.3).
    fn move_ahead(&mut self, world: &World, chosen: LevelPlace) {
        let wanted = self.def.offset.powi(2);
        let node = world.get_resource::<EventLevel>().and_then(|l| {
            l.path_nodes
                .iter()
                .filter(|(p, kind)| *kind == chosen.kind && p[0] > chosen.position[0])
                .map(|(p, _)| (*p, (squared(*p, chosen.position) - wanted).abs()))
                .reduce(|a, b| if b.1 < a.1 { b } else { a })
        });
        match node {
            Some((p, _)) if hull_at(world, p).is_none() => self.at = Some(p),
            Some(_) => {}
            None => tracing::warn!(
                "monster event: no way ahead of {:?} for the offset of {}",
                chosen.position,
                self.def.species
            ),
        }
    }

    /// The conditions of §10.4 step 2 before the creatures come in.
    fn may_come(&mut self, world: &World, at: [f32; 2]) -> bool {
        let players: Vec<(usize, [f32; 2])> = (0..w::submarine_count(world))
            .filter(|&s| is_type(world, s, "player"))
            .filter_map(|s| Some((s, sub_position(world, s)?)))
            .collect();
        if self.flags(PATHS | place::ABYSS)
            && players
                .iter()
                .any(|&(s, p)| squared(p, at) < self.sub_distance(world, s).powi(2))
        {
            return false;
        }
        let distance = if self.def.spawn_distance > 0.0 {
            self.def.spawn_distance
        } else if self.flags(place::CAVE) {
            NEAR_CAVE
        } else if self.flags(place::RUIN) {
            NEAR_RUIN
        } else if self.flags(place::WRECK | place::BEACON) {
            NEAR_WRECK
        } else {
            0.0
        };
        if distance > 0.0 {
            let inside = self.chosen.and_then(|c| c.sub);
            let near = |p: [f32; 2]| squared(p, at) < distance * distance;
            let mut someone = false;
            for &(_, p) in &players {
                if near(p) {
                    someone = true;
                    if inside.is_some_and(|s| sight_inside(world, s, at, p)) {
                        return false;
                    }
                }
            }
            let crew = w::players(world);
            for p in crew
                .into_iter()
                .filter_map(|c| crate::sim::ai::conduct::position(world, c))
                .filter(|p| near(*p))
            {
                someone = true;
                if inside.is_some_and(|s| sight_inside(world, s, at, p)) {
                    // Nothing appears before the player's eyes.
                    self.disallowed = true;
                    return false;
                }
            }
            if !someone {
                return false;
            }
        }
        !self.flags(place::ABYSS | place::ABYSS_CAVE) || players.iter().any(|(_, p)| p[1] < 0.0)
    }

    /// Where one creature comes in (§10.4 "position").
    fn scattered(&self, sim: &mut Simulation, at: [f32; 2]) -> [f32; 2] {
        let indoors = [place::OUTPOST, place::BEACON, place::RUIN, place::WRECK]
            .contains(&self.def.spawn_type);
        if indoors || self.def.scatter <= 0.0 {
            return at;
        }
        for _ in 0..TRIES {
            let p = {
                let mut u = sim.world_mut().resource_mut::<Unsynced>();
                let length = range_f32(&mut u.0, 0.0, self.def.scatter);
                let v = vector(&mut u.0, length);
                [at[0] + v[0], at[1] + v[1]]
            };
            let world = sim.world();
            let Some(level) = world.get_resource::<EventLevel>() else {
                return p;
            };
            if hull_at(world, p).is_some()
                || level.ruins.iter().any(|(_, a)| a.contains(p, 0.0))
                || inside_wall(world, p)
            {
                continue;
            }
            let ok = if self.flags(place::CAVE | place::ABYSS_CAVE) {
                level.caves.iter().any(|a| a.contains(p, 0.0))
            } else {
                sight_in_level(world, at, p)
            };
            if ok {
                return p;
            }
        }
        at
    }

    /// Lets the creatures in whose time has come.
    fn release(&mut self, sim: &mut Simulation, dt: f32) {
        let mut now = Vec::new();
        self.releases.retain_mut(|(t, id, last)| {
            *t -= dt;
            if *t <= 0.0 {
                now.push((*id, *last));
            }
            *t > 0.0
        });
        let at = self.at.unwrap_or_default();
        for (id, last) in now {
            // Quirk: when the last creature is gone the event never gets
            // ready, so it neither ends nor resets.
            if w::entity(sim.world(), id).is_none() {
                continue;
            }
            let p = self.scattered(sim, at);
            creatures::hold(sim, id, false);
            sim.set_character_enabled(id, true);
            sim.teleport_character(id, p);
            if last {
                self.ready = true;
                sim.set_swarm(&self.monsters);
                tracing::info!(
                    "{} × {} came in at {:.0}, {:.0}",
                    self.monsters.len(),
                    self.def.species,
                    at[0],
                    at[1]
                );
            }
        }
    }

    /// One tick (§10.4); true when the event is finished.
    pub fn update(&mut self, sim: &mut Simulation, area: Option<AreaFilter>, dt: f32) -> bool {
        self.release(sim, dt);
        if self.disallowed {
            return false;
        }
        if self.reset_timer > 0.0 {
            self.reset_timer -= dt;
            if self.reset_timer <= 0.0 {
                if self.set_resets {
                    return true;
                }
                self.ready = false;
                self.at = None;
            }
            return false;
        }
        if self.at.is_none() {
            if self.def.max_amount_per_level < i32::MAX
                && species_count(sim.world(), &self.def.species) >= self.def.max_amount_per_level
            {
                self.disallowed = self.reset_time == 0.0;
                return false;
            }
            self.choose_place(sim, area);
            if self.disallowed {
                return false;
            }
        }
        if self.pending {
            let at = self.at.unwrap_or_default();
            if !self.may_come(sim.world(), at) {
                return false;
            }
            self.pending = false;
            let n = self.monsters.len();
            self.releases = self
                .monsters
                .iter()
                .enumerate()
                .map(|(i, m)| (self.def.delay_between_spawns * i as f32, *m, i + 1 == n))
                .collect();
        }
        if !self.ready {
            return false;
        }
        let world = sim.world();
        let dead = |id: &EntityId| {
            w::entity(world, *id)
                .and_then(|e| world.get::<Character>(e))
                .is_none_or(|c| !c.alive)
        };
        if !self.monsters.iter().all(dead) {
            return false;
        }
        if self.reset_time > 0.0 && !self.monsters.is_empty() {
            self.reset_timer = self.reset_time;
            return false;
        }
        true
    }

    /// What the event waits for (debugging, tests).
    pub fn describe(&self) -> &'static str {
        if self.disallowed {
            "disallowed"
        } else if self.ready {
            "spawned"
        } else if self.pending {
            "waiting"
        } else {
            "choosing"
        }
    }

    pub fn species(&self) -> &str {
        &self.def.species
    }
}

fn set_can_play_dead(world: &mut World, id: EntityId, on: bool) {
    let e = w::entity(world, id);
    if let Some(mut ais) = world.get_resource_mut::<crate::sim::ai::enemy::EnemyAis>()
        && let Some(ai) = e.and_then(|e| ais.0.get_mut(&e))
    {
        ai.can_play_dead = on;
    }
}

/// Characters of a species in the character list, corpses included (§10.5).
fn species_count(world: &World, species: &str) -> i32 {
    w::characters(world)
        .into_iter()
        .filter(|&e| {
            world
                .get::<Character>(e)
                .is_some_and(|c| c.species.eq_ignore_ascii_case(species))
        })
        .count() as i32
}

/// World positions of a submarine's enemy spawn points with the tag.
fn spawn_points(world: &World, sub: Option<usize>, tag: &str) -> Vec<[f32; 2]> {
    let Some(all) = world.get_resource::<EventWorld>() else {
        return Vec::new();
    };
    let origin = sub.and_then(|s| sub_position(world, s)).unwrap_or_default();
    all.waypoints
        .iter()
        .filter(|p| p.sub == sub && p.spawn == ENEMY)
        .filter(|p| tag.is_empty() || p.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
        .map(|p| [p.local[0] + origin[0], p.local[1] + origin[1]])
        .collect()
}

/// A line of sight through a submarine (§10.4): its walls and closed doors
/// block it, other submarines do not count.
fn sight_inside(world: &World, sub: usize, from: [f32; 2], to: [f32; 2]) -> bool {
    use crate::sim::ai::rays::{Hulls, cast};
    let spaces = crate::sim::interaction::reach::Spaces::capture(world);
    cast(
        world,
        spaces.to_solver(from, Some(sub)),
        spaces.to_solver(to, Some(sub)),
        category::WALL,
        Hulls::Ignored,
        None,
    )
    .is_none()
}
