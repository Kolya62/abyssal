// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The last mission: the thing at the bottom, the pylons that feed it, and
//! what happens when it dies.
//!
//! Rules: `docs/specs/missions.md` §7.14.

use abyssal_content::missions::MissionPrefab;
use abyssal_sim::{EntityId, Simulation};

use super::elements::{float, int, text};
use super::place::{Place, random_seed, unsynced_amount, unsynced_range};

// Matches original behaviour: the numbers of §7.14.
const FIRST_SHOT: f32 = 30.0;
const FAR: f32 = 10_000.0;
const SHOTS: [i32; 2] = [3, 5];
const SPREAD: [f32; 2] = [20.0, 180.0];
const FASTEST: f32 = 5.0;
const NARROW: f32 = 0.2;
const SOON: [f32; 2] = [0.9, 0.05];
/// Everything else dies this long after the boss (s)...
const CREATURES_DIE: f32 = 5.0;
const DEADLY: f32 = 200.0;
/// ... and the level is over after this time.
const COLLAPSE: f32 = 20.0;
/// The boss changes its shape this long after the last pylon fell.
const AWAKES: f32 = 14.0;

/// Where the fight stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    /// The crew is still far away.
    Initial,
    /// It saw the boss.
    NoneDestroyed,
    /// Some pylons are gone.
    SomeDestroyed,
    /// All of them.
    AllDestroyed,
    /// The boss is dead.
    BossKilled,
}

/// What the client shows while the level collapses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Collapse {
    /// Where it comes from.
    pub origin: [f32; 2],
    /// Seconds since the boss died.
    pub time: f32,
    /// 0…1.
    pub strength: f32,
}

/// What the client shows of the end mission.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EndScene<'a> {
    /// The mission's state.
    pub state: i32,
    /// Its phase.
    pub phase: Phase,
    /// The boss.
    pub boss: Option<EntityId>,
    /// The end of the level, once the boss is dead.
    pub collapse: Option<Collapse>,
    /// Sound of the boss's death (`endcinematicsound`).
    pub sound: &'a str,
}

/// The end mission during a round.
#[derive(Debug, Clone, Default)]
pub struct End {
    /// The boss.
    pub boss: Option<EntityId>,
    /// Its companions.
    pub minions: Vec<EntityId>,
    /// The pylons.
    pub pylons: Vec<EntityId>,
    projectile: Option<usize>,
    start_distance: f32,
    shot_timer: f32,
    /// Seconds until the boss changes its shape.
    awakes: Option<f32>,
    /// Seconds since it died.
    pub dead_for: f32,
    last_position: [f32; 2],
}

/// The phase of a state with `n` pylons.
pub fn phase(state: i32, n: usize) -> Phase {
    let n = n as i32;
    match state {
        0 => Phase::Initial,
        1 => Phase::NoneDestroyed,
        s if s < n + 1 => Phase::SomeDestroyed,
        s if s < n + 2 => Phase::AllDestroyed,
        _ => Phase::BossKilled,
    }
}

impl End {
    /// The server's creatures are here.
    pub(super) fn receive(
        &mut self,
        prefab: &MissionPrefab,
        sim: &mut Simulation,
        boss: Option<EntityId>,
        minions: Vec<EntityId>,
    ) {
        self.last_position =
            { boss.and_then(|b| sim.character_brief(b)) }.map_or([0.0; 2], |b| b.position);
        sim.set_swarm(&minions);
        (self.boss, self.minions) = (boss, minions);
        self.pylons = sim.items_with_tag(text(&prefab.element, "destructibleitemtag"));
    }

    /// §7.14 "Start".
    pub fn start(prefab: &MissionPrefab, sim: &mut Simulation, s: &Place<'_>) -> Self {
        let el = &prefab.element;
        let mut out = Self {
            projectile: s.content.prefabs.item(text(el, "projectile")),
            start_distance: float(el, "startcinematicdistance", 0.0),
            shot_timer: FIRST_SHOT,
            ..Self::default()
        };
        let tag = text(el, "spawnpointtag");
        let point = sim
            .waypoints()
            .iter()
            .find(|w| w.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
            .cloned();
        let Some(at) = point.map(|p| sim.spawn_point_position(&p)) else {
            tracing::error!(
                "end mission \"{}\": no spawn point \"{tag}\"",
                prefab.identifier
            );
            return out;
        };
        let characters = &s.content.characters;
        let spawn = |sim: &mut Simulation, species: &str, at: [f32; 2]| {
            let seed = random_seed(sim);
            sim.spawn_creature(characters, species, at, &seed)
                .map_err(|e| {
                    tracing::error!("end mission \"{}\": \"{species}\": {e}", prefab.identifier);
                })
                .ok()
        };
        out.boss = spawn(sim, text(el, "bossfile"), at);
        out.last_position = at;
        let n = int(el, "minioncount", 0).clamp(0, 255);
        let radius = float(el, "minionscatter", 0.0).min(10_000.0);
        for i in 0..n {
            let a = std::f32::consts::TAU * i as f32 / n as f32;
            let p = [at[0] + a.cos() * radius, at[1] + a.sin() * radius];
            out.minions.extend(spawn(sim, text(el, "minionfile"), p));
        }
        sim.set_swarm(&out.minions);
        let tag = text(el, "destructibleitemtag");
        if !tag.is_empty() {
            out.pylons = sim.items_with_tag(tag);
        }
        if out.pylons.is_empty() {
            tracing::error!(
                "end mission \"{}\": nothing to destroy (tag \"{tag}\")",
                prefab.identifier
            );
        }
        out
    }

    fn standing(&self, sim: &Simulation) -> Vec<[f32; 2]> {
        self.pylons
            .iter()
            .filter_map(|&p| sim.mission_item(p))
            .filter(|i| i.condition > 0.0)
            .map(|i| i.position)
            .collect()
    }

    /// One update; the new state.
    pub fn update(&mut self, sim: &mut Simulation, state: i32, s: &Place<'_>, dt: f32) -> i32 {
        let boss = self
            .boss
            .and_then(|b| sim.character_brief(b))
            .filter(|b| !b.removed);
        if let Some(b) = &boss {
            self.last_position = b.position;
        }
        let alive = boss.as_ref().is_some_and(|b| b.alive);
        let main = sim.physics().submarine_world_position(s.main_sub);
        let distance = main.map_or(0.0, |m| {
            (m[0] - self.last_position[0]).hypot(m[1] - self.last_position[1])
        });
        if state == 0 {
            let near = self.start_distance <= 0.0
                || boss.is_none()
                || main.is_none()
                || distance <= self.start_distance;
            return i32::from(near);
        }
        let n = self.pylons.len();
        let broken = n - self.standing(sim).len();
        let mut state = state.max(broken as i32 + 1);
        if let Some(t) = &mut self.awakes {
            *t -= dt;
            if *t <= 0.0 {
                self.awakes = None;
                if let Some(b) = self.boss {
                    sim.switch_collider(b, 1);
                }
            }
        }
        match phase(state, n) {
            Phase::AllDestroyed if alive => {
                if let (Some(p), Some(m)) = (self.projectile, main) {
                    self.shoot(sim, p, m, distance, dt);
                }
            }
            Phase::AllDestroyed => state = state.max(n as i32 + 2),
            Phase::BossKilled => {
                self.dead_for += dt;
                if self.dead_for > CREATURES_DIE {
                    sim.damage_all_creatures(DEADLY);
                }
            }
            _ => {}
        }
        state
    }

    fn shoot(&mut self, sim: &mut Simulation, prefab: usize, target: [f32; 2], d: f32, dt: f32) {
        self.shot_timer -= dt;
        if self.shot_timer > 0.0 {
            return;
        }
        let f = (d / FAR).min(1.0);
        let k = unsynced_amount(sim, SHOTS);
        let spread = unsynced_range(sim, SPREAD[0], SPREAD[1]).to_radians() * (1.0 - f).max(NARROW);
        let from = self.last_position;
        let aim = (target[1] - from[1]).atan2(target[0] - from[0]);
        for i in 0..k {
            let turn = if k > 1 {
                (i as f32 / (k - 1) as f32 - 0.5) * spread
            } else {
                0.0
            };
            sim.launch_projectile(prefab, from, aim + turn, FASTEST * f);
        }
        let soon = SOON[0] + (SOON[1] - SOON[0]) * f;
        self.shot_timer = if unsynced_range(sim, 0.0, 1.0) < soon {
            unsynced_range(sim, 3.0, 5.0)
        } else {
            unsynced_range(sim, 15.0, 30.0)
        };
    }

    /// The state changed.
    pub fn changed(&mut self, state: i32) {
        if phase(state, self.pylons.len()) == Phase::AllDestroyed {
            self.awakes = Some(AWAKES);
        }
    }

    /// The pylons that stand.
    pub fn targets(&self, sim: &Simulation) -> Vec<[f32; 2]> {
        self.standing(sim)
    }

    /// The boss is dead.
    pub fn completed(&self, state: i32) -> bool {
        phase(state, self.pylons.len()) == Phase::BossKilled
    }

    /// The collapse the client shows.
    pub fn collapse(&self, state: i32) -> Option<Collapse> {
        self.completed(state).then_some(Collapse {
            origin: self.last_position,
            time: self.dead_for,
            strength: self.dead_for / COLLAPSE,
        })
    }

    /// What the client shows.
    pub fn scene<'a>(&self, state: i32, prefab: &'a MissionPrefab) -> EndScene<'a> {
        EndScene {
            state,
            phase: phase(state, self.pylons.len()),
            boss: self.boss,
            collapse: self.collapse(state),
            sound: text(&prefab.element, "endcinematicsound"),
        }
    }

    /// The level is over: the campaign goes on to its end.
    pub fn over(&self, state: i32) -> bool {
        self.completed(state) && self.dead_for > COLLAPSE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_follow_the_pylons() {
        let p = |s| phase(s, 3);
        assert_eq!(
            [p(0), p(1), p(2), p(3), p(4), p(5), p(9)],
            [
                Phase::Initial,
                Phase::NoneDestroyed,
                Phase::SomeDestroyed,
                Phase::SomeDestroyed,
                Phase::AllDestroyed,
                Phase::BossKilled,
                Phase::BossKilled
            ]
        );
    }
}
