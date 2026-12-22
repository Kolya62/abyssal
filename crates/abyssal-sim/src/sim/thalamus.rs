// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The Thalamus of a wreck during the round: it operates its turrets, keeps
//! cells around its brain, sends more from its spawn organs and dies with
//! its brain.
//!
//! Rules: `docs/specs/level-ruins-wrecks.md` §5.4, §5.5. Generation grows it
//! (`abyssal_world::level`, §5.1).

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::jobs::Team;
use abyssal_content::level_subs::WreckAiConfig;
use abyssal_core::random::{random_index, range_f32, range_i32};
use bevy_ecs::prelude::{Entity, Resource, World};

use super::ai::items::entity_of;
use super::characters::Character;
use super::effects::target::{HullRects, character_world_position};
use super::events::world::submarine_type;
use super::info::team_of;
use super::machines::hulls::find_item_hull;
use super::water::HullState;
use super::weapons::auto_turret::{AutoRules, TurretSpecies, operate};
use super::weapons::{Weapon, item_world_position, sub_origin};
use super::{DoorState, EntityOrder, GameId, ItemCondition, Simulation, Unsynced};
use crate::EntityId;

// Matches original behaviour: `level-ruins-wrecks.md` §5.4, §5.5.
/// The default sonar range (px): killed attackers lie within it, and the
/// Thalamus is awake within twice that range.
const SONAR_RANGE: f32 = 10_000.0;
/// The delay of reinforcements at difficulty 0, in spawn delays.
const SLOWEST_DELAY: f32 = 6.0;

const DT: f32 = super::clock::STEP as f32;

/// A Thalamus as generation left it.
#[derive(Debug, Clone)]
pub struct ThalamusSetup {
    /// The wreck.
    pub sub: usize,
    /// Its configuration.
    pub config: Arc<WreckAiConfig>,
    /// The level difficulty (0–100).
    pub difficulty: f32,
    /// Turrets.
    pub turrets: Vec<EntityId>,
    /// The brain.
    pub brain: EntityId,
    /// Items, the brain included.
    pub items: Vec<EntityId>,
    /// Structures.
    pub structures: Vec<EntityId>,
    /// Spawn organs.
    pub organs: Vec<EntityId>,
    /// Doors of the brain room.
    pub jammed_doors: Vec<EntityId>,
}

/// A waypoint of the wreck.
#[derive(Debug, Clone, Copy)]
struct Point {
    local: [f32; 2],
    hull: Option<Entity>,
}

#[derive(Debug, Clone)]
struct Thalamus {
    setup: ThalamusSetup,
    alive: bool,
    points: Vec<Point>,
    hulls: Vec<Entity>,
    /// Hulls cells were put into, with repeats.
    populated: Vec<Entity>,
    cells: Vec<EntityId>,
    started: bool,
    timer: f32,
    /// Seconds since its death.
    dead_for: f32,
}

/// The Thalami of the round.
#[derive(Resource, Default)]
struct Thalami {
    list: Vec<Thalamus>,
    characters: Option<Arc<CharacterPrefabs>>,
}

/// How a Thalamus fares (tests, the client's fade).
#[derive(Debug, Clone, PartialEq)]
pub struct ThalamusView {
    /// Its wreck.
    pub sub: usize,
    /// It lives.
    pub alive: bool,
    /// Living cells it made.
    pub cells: Vec<EntityId>,
    /// Working spawn organs.
    pub organs: usize,
    /// Colour factor of its items without broken sprites and its structures
    /// (1 while it lives, §5.5).
    pub color: f32,
    /// Those entities.
    pub entities: Vec<EntityId>,
}

/// A cell count at a difficulty (§5.4 "Cell counts").
fn cell_count(c: &WreckAiConfig, difficulty: f32, min: i32, max: i32) -> i32 {
    if max == 0 {
        return 0;
    }
    let t = (difficulty * c.count_difficulty / 100.0).clamp(0.0, 1.0);
    (min as f32 + (max as f32 - min as f32) * t).round_ties_even() as i32
}

/// Seconds to the next cell for a difficulty times its random factor.
fn spawn_time(c: &WreckAiConfig, difficulty: f32) -> f32 {
    let t = (difficulty / 100.0).clamp(0.0, 1.0);
    let slowest = c.spawn_delay * SLOWEST_DELAY;
    slowest + (c.spawn_delay - slowest) * t
}

impl Thalamus {
    fn count(&self, min: i32, max: i32) -> i32 {
        cell_count(&self.setup.config, self.setup.difficulty, min, max)
    }

    fn per_room(&self) -> i32 {
        self.count(1, self.setup.config.max_per_room)
    }

    /// The hull is flooded enough and not yet full of cells.
    fn takes_cells(&self, world: &World, hull: Entity) -> bool {
        let there = self.populated.iter().filter(|&&h| h == hull).count() as i32;
        there < self.per_room() && water_percent(world, hull) >= self.setup.config.min_water
    }
}

fn water_percent(world: &World, hull: Entity) -> f32 {
    world.get::<HullState>(hull).map_or(0.0, |h| {
        let v = h.volume();
        if v > 0.0 { h.water / v * 100.0 } else { 0.0 }
    })
}

fn hull_position(world: &World, hull: Entity) -> Option<[f32; 2]> {
    let h = world.get::<HullState>(hull)?;
    let (o, c) = (sub_origin(world, h.sub), h.rect.center());
    Some([o[0] + c[0], o[1] + c[1]])
}

/// Where a cell appears.
#[derive(Debug, Clone, Copy)]
struct Spot {
    at: [f32; 2],
    hull: Option<Entity>,
}

/// Picks one of the candidates (unsynced).
fn pick<T: Copy>(world: &mut World, list: &[T]) -> Option<T> {
    let rng = &mut world.resource_mut::<Unsynced>().0;
    random_index(rng, list.len()).map(|i| list[i])
}

/// A room for a cell (§5.4 "Spawning a cell"): at a waypoint, else in the
/// middle.
fn room(world: &mut World, t: &Thalamus) -> Option<Spot> {
    let points: Vec<Point> = t
        .points
        .iter()
        .copied()
        .filter(|p| p.hull.is_some_and(|h| t.takes_cells(world, h)))
        .collect();
    if let Some(p) = pick(world, &points) {
        let o = sub_origin(world, t.setup.sub);
        return Some(Spot {
            at: [o[0] + p.local[0], o[1] + p.local[1]],
            hull: p.hull,
        });
    }
    let hulls: Vec<Entity> = t
        .hulls
        .iter()
        .copied()
        .filter(|&h| t.takes_cells(world, h))
        .collect();
    let h = pick(world, &hulls)?;
    Some(Spot {
        at: hull_position(world, h)?,
        hull: Some(h),
    })
}

/// Creates a cell; false when there are too many or no place for it.
fn spawn_cell(
    sim: &mut Simulation,
    characters: &CharacterPrefabs,
    t: &mut Thalamus,
    spot: Option<Spot>,
) -> bool {
    let c = Arc::clone(&t.setup.config);
    if t.cells.len() as i32 >= t.count(5, c.max_count) {
        return false;
    }
    let Some(spot) = spot.or_else(|| room(sim.world_mut(), t)) else {
        return false;
    };
    t.populated.extend(spot.hull);
    match sim.spawn_character(characters, &c.defensive_agent, spot.at) {
        Ok(id) => t.cells.push(id),
        Err(e) => {
            tracing::warn!("cell of a Thalamus: {e}");
            return false;
        }
    }
    t.timer = next_time(sim.world_mut(), t);
    true
}

fn next_time(world: &mut World, t: &Thalamus) -> f32 {
    let c = &t.setup.config;
    let r = c.spawn_delay_random;
    let f = range_f32(&mut world.resource_mut::<Unsynced>().0, 1.0 - r, 1.0 + r);
    spawn_time(c, t.setup.difficulty * c.delay_difficulty * f)
}

/// §5.4 step 3.
fn first_cells(sim: &mut Simulation, characters: &CharacterPrefabs, t: &mut Thalamus) {
    let c = Arc::clone(&t.setup.config);
    let counts = [
        (t.count(0, c.min_per_brain_room), t.per_room()),
        (t.count(3, c.inside[0]), t.count(5, c.inside[1])),
        (t.count(0, c.outside[0]), t.count(0, c.outside[1])),
    ];
    let most_outside = counts[2].1;
    let [brain, inside, outside] = counts.map(|(min, max)| {
        range_i32(
            &mut sim.world_mut().resource_mut::<Unsynced>().0,
            min,
            max + 1,
        )
    });
    let home = entity_of(sim.world(), t.setup.brain)
        .and_then(|b| super::effects::target::item_hull(sim.world(), b));
    if let Some(h) = home.filter(|&h| water_percent(sim.world(), h) >= c.min_water) {
        for _ in 0..brain {
            let spot = hull_position(sim.world(), h).map(|at| Spot { at, hull: Some(h) });
            if spot.is_none() || !spawn_cell(sim, characters, t, spot) {
                break;
            }
        }
    }
    for _ in 0..inside {
        if !spawn_cell(sim, characters, t, None) {
            break;
        }
    }
    // What found no room inside waits outside.
    let outside = (outside + brain + inside - t.cells.len() as i32)
        .min(most_outside)
        .max(outside.min(most_outside));
    let open: Vec<Point> = t
        .points
        .iter()
        .copied()
        .filter(|p| p.hull.is_none())
        .collect();
    for _ in 0..outside {
        let Some(p) = pick(sim.world_mut(), &open) else {
            break;
        };
        let o = sub_origin(sim.world(), t.setup.sub);
        let spot = Spot {
            at: [o[0] + p.local[0], o[1] + p.local[1]],
            hull: None,
        };
        if !spawn_cell(sim, characters, t, Some(spot)) {
            break;
        }
    }
    t.started = true;
}

/// §5.4 step 4: a player's submarine or the player's people are near.
fn awake(sim: &Simulation, sub: usize) -> bool {
    let world = sim.world();
    let at = sub_origin(world, sub);
    let near = |p: [f32; 2]| {
        let d = [p[0] - at[0], p[1] - at[1]];
        d[0] * d[0] + d[1] * d[1] < (2.0 * SONAR_RANGE) * (2.0 * SONAR_RANGE)
    };
    let physics = sim.physics();
    (0..physics.submarine_count())
        .filter(|&s| submarine_type(world, s).is_some_and(|t| t.eq_ignore_ascii_case("player")))
        .filter_map(|s| physics.submarine_world_position(s))
        .any(near)
        || world
            .resource::<EntityOrder>()
            .characters
            .iter()
            .filter(|&&c| {
                Some(c) == sim.controlled().and_then(|id| entity_of(world, id))
                    || team_of(world, c) == Team::Team1
            })
            .filter_map(|&c| character_world_position(world, c))
            .any(near)
}

fn condition(world: &World, id: EntityId) -> f32 {
    entity_of(world, id)
        .and_then(|e| world.get::<ItemCondition>(e))
        .map_or(0.0, |c| c.value)
}

/// §5.5: the brain is gone.
fn kill(sim: &mut Simulation, t: &mut Thalamus) {
    set_jammed(sim.world_mut(), &t.setup.jammed_doors, false);
    for &i in &t.setup.items {
        sim.set_item_condition(i, 0.0);
    }
    // Tendons snap.
    let world = sim.world();
    let tendons: Vec<EntityId> = t
        .setup
        .turrets
        .iter()
        .filter_map(|&id| entity_of(world, id))
        .filter_map(|e| world.get::<Weapon>(e)?.turret.as_ref())
        .flat_map(|x| x.active_projectiles.clone())
        .filter(|&p| {
            world
                .get::<Weapon>(p)
                .and_then(|w| w.projectile.as_ref())
                .is_some_and(|p| p.stick.is_some())
        })
        .filter_map(|p| world.get::<GameId>(p).map(|g| g.0))
        .collect();
    for i in tendons {
        sim.set_item_condition(i, 0.0);
    }
    let c = Arc::clone(&t.setup.config);
    if c.kill_agents {
        for id in std::mem::take(&mut t.cells) {
            sim.kill_without_log(id);
        }
        if !c.offensive_agent.is_empty() {
            let world = sim.world();
            let at = sub_origin(world, t.setup.sub);
            let near: Vec<EntityId> = world
                .resource::<EntityOrder>()
                .characters
                .iter()
                .filter_map(|&e| {
                    let ch = world.get::<Character>(e)?;
                    let p = character_world_position(world, e)?;
                    let d = (p[0] - at[0]).hypot(p[1] - at[1]);
                    (ch.alive
                        && ch.species.eq_ignore_ascii_case(&c.offensive_agent)
                        && d < SONAR_RANGE)
                        .then_some(ch.id)
                })
                .collect();
            for id in near {
                sim.kill_without_log(id);
            }
        }
    }
    t.cells.clear();
    t.alive = false;
    tracing::info!("the Thalamus of submarine {} died", t.setup.sub);
}

fn set_jammed(world: &mut World, doors: &[EntityId], on: bool) {
    for &d in doors {
        if let Some(e) = entity_of(world, d)
            && let Some(mut s) = world.get_mut::<DoorState>(e)
        {
            s.jammed = on;
        }
    }
}

/// The Thalamus of a wreck lives; `None` when it has none (yet).
pub(crate) fn alive_in(world: &World, sub: usize) -> Option<bool> {
    let t = world.get_resource::<Thalami>()?;
    t.list.iter().find(|t| t.setup.sub == sub).map(|t| t.alive)
}

/// One tick of every Thalamus (§5.4).
pub(crate) fn update(sim: &mut Simulation) {
    let Some((list, characters)) = sim
        .world_mut()
        .get_resource_mut::<Thalami>()
        .filter(|t| !t.list.is_empty())
        .map(|mut t| (std::mem::take(&mut t.list), t.characters.clone()))
    else {
        return;
    };
    let mut list = list;
    if let Some(characters) = characters {
        for t in &mut list {
            step(sim, &characters, t);
        }
    }
    if let Some(mut t) = sim.world_mut().get_resource_mut::<Thalami>() {
        t.list = list;
    }
}

fn step(sim: &mut Simulation, characters: &CharacterPrefabs, t: &mut Thalamus) {
    if !t.alive {
        t.dead_for += DT;
        return;
    }
    if condition(sim.world(), t.setup.brain) <= 0.0 {
        kill(sim, t);
        return;
    }
    let world = sim.world();
    t.setup.organs.retain(|&o| condition(world, o) > 0.0);
    t.cells.retain(|&c| {
        entity_of(world, c)
            .and_then(|e| world.get::<Character>(e))
            .is_some_and(|c| c.alive && !c.removed)
    });
    if !t.started {
        first_cells(sim, characters, t);
    }
    if !awake(sim, t.setup.sub) {
        return;
    }
    let rules = AutoRules {
        ignore_power: true,
        friendly: &t.setup.config.entity,
        ignore_team: true,
    };
    for &id in &t.setup.turrets {
        if condition(sim.world(), id) > 0.0
            && let Some(e) = entity_of(sim.world(), id)
        {
            operate(sim.world_mut(), e, &rules);
        }
    }
    if t.setup.organs.is_empty() {
        return;
    }
    t.timer -= DT;
    if t.timer < 0.0 {
        let organs = t.setup.organs.clone();
        let spot = pick(sim.world_mut(), &organs)
            .and_then(|o| entity_of(sim.world(), o))
            .map(|e| Spot {
                at: item_world_position(sim.world(), e),
                hull: None,
            });
        spawn_cell(sim, characters, t, spot);
        t.timer = next_time(sim.world_mut(), t);
    }
}

impl Simulation {
    /// Brings the Thalamus of a wreck to life (§5.1 steps 9, 11–12).
    pub fn add_thalamus(&mut self, characters: &Arc<CharacterPrefabs>, setup: ThalamusSetup) {
        let sub = setup.sub;
        self.set_wreck_ai(sub, true);
        let points = self.waypoints().to_vec();
        let world = self.world_mut();
        set_jammed(world, &setup.jammed_doors, true);
        let rects = world
            .get_resource::<HullRects>()
            .cloned()
            .unwrap_or_default();
        let points = points
            .iter()
            .filter(|p| p.sub == sub)
            .map(|p| Point {
                local: p.local,
                hull: find_item_hull(&rects.0, sub, p.local),
            })
            .collect();
        let hulls = world
            .resource::<EntityOrder>()
            .hulls
            .iter()
            .copied()
            .filter(|&h| world.get::<HullState>(h).is_some_and(|h| h.sub == sub))
            .collect();
        if !world.contains_resource::<TurretSpecies>() {
            world.insert_resource(TurretSpecies::new(characters));
        }
        let mut all = world.get_resource_or_insert_with(Thalami::default);
        all.characters = Some(Arc::clone(characters));
        all.list.push(Thalamus {
            setup,
            alive: true,
            points,
            hulls,
            populated: Vec::new(),
            cells: Vec::new(),
            started: false,
            timer: 0.0,
            dead_for: 0.0,
        });
    }

    /// Every Thalamus of the round.
    pub fn thalami(&self) -> Vec<ThalamusView> {
        let Some(all) = self.world().get_resource::<Thalami>() else {
            return Vec::new();
        };
        all.list
            .iter()
            .map(|t| {
                let c = &t.setup.config;
                let faded = if t.alive {
                    0.0
                } else if c.dead_fade > 0.0 {
                    (t.dead_for / c.dead_fade).min(1.0)
                } else {
                    1.0
                };
                ThalamusView {
                    sub: t.setup.sub,
                    alive: t.alive,
                    cells: t.cells.clone(),
                    organs: t.setup.organs.len(),
                    color: 1.0 + (c.dead_color - 1.0) * faded,
                    entities: t
                        .setup
                        .items
                        .iter()
                        .chain(&t.setup.structures)
                        .copied()
                        .collect(),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(xml: &str) -> WreckAiConfig {
        let d = abyssal_xml::Document::parse(xml).expect("xml");
        WreckAiConfig::parse(&d.root)
    }

    #[test]
    fn cell_counts_grow_with_the_difficulty() {
        let c = config(r#"<WreckAIConfig Entity="blob" AgentSpawnCountDifficultyMultiplier="2"/>"#);
        assert_eq!(cell_count(&c, 0.0, 5, 30), 5);
        assert_eq!(cell_count(&c, 25.0, 5, 30), 18, "17.5 rounds to even");
        assert_eq!(cell_count(&c, 80.0, 5, 30), 30, "capped");
        assert_eq!(cell_count(&c, 80.0, 5, 0), 0);
    }

    #[test]
    fn spawn_times() {
        let c = config(r#"<WreckAIConfig Entity="blob" AgentSpawnDelay="10"/>"#);
        assert_eq!(spawn_time(&c, 0.0), 60.0);
        assert_eq!(spawn_time(&c, 50.0), 35.0);
        assert_eq!(spawn_time(&c, 130.0), 10.0);
    }
}
