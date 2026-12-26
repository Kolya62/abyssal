// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! How tense the round is: the event manager's intensity, and the facts the
//! client's music choice reads from the simulation.
//!
//! Rules: `docs/specs/events.md` §6 (intensity), `docs/specs/world-audio.md`
//! §14.1 (music type).

use bevy_ecs::prelude::{Entity, Resource, World};

use super::characters::Character;
use super::characters::health::{AfflictionRegistry, Healths};
use super::components::EntityOrder;
use super::fire::HullFires;
use super::water::{GapState, HullState};
use super::{Physics, Simulation};
use abyssal_content::jobs::Team;

// Matches original behaviour: the numbers of events.md §6.
/// Seconds between two computations.
const INTERVAL: f32 = 5.0;
/// Creatures weaker than this do not count.
const MIN_STRENGTH: f32 = 20.0;
/// Strength that makes one creature aboard, or 10 outside, "all danger".
const ABOARD: f32 = 500.0;
const OUTSIDE: f32 = 5000.0;
/// Danger per person in a hostile submarine nearby, and its limit.
const HOSTILE_PERSON: f32 = 0.1;
const HOSTILE_LIMIT: f32 = 0.5;
/// Range of the default sonar (px).
const SONAR_RANGE: f32 = 10_000.0;
/// Wide-open holes that mean "no hull left".
const MAX_HOLES: f32 = 10.0;
/// Total fire width (px) that counts as the worst fire.
const MAX_FIRE: f32 = 1000.0;

/// The event manager's intensity (`events.md` §6).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub struct Intensity {
    timer: f32,
    started: bool,
    /// Carried from one computation to the next, as in the original.
    fire: f32,
    flooding: f32,
    /// The exact value now, 0…1.
    pub target: f32,
    /// Follows the target slowly; decides whether events may start.
    pub current: f32,
    /// Follows the target in 20 s either way; chooses the music.
    pub music: f32,
}

/// What one computation reads (§6 steps 1–3).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Reading {
    /// Average vitality share of the crew; `None` without a crew.
    crew: Option<f32>,
    /// Creatures' danger before the clamp.
    danger: f32,
    /// Sum of the openness of the holes to the outside.
    holes: f32,
    /// Sum of fire widths (px).
    fire: f32,
    /// Water and volume of the dry rooms.
    water: f32,
    volume: f32,
}

impl Intensity {
    /// Steps 4–8 for a new reading.
    fn apply(&mut self, r: &Reading) {
        let crew = r.crew.unwrap_or(0.5);
        if r.volume > 0.0 {
            self.flooding = r.water / r.volume;
        }
        let hull = (1.0 - r.holes / MAX_HOLES).clamp(0.0, 1.0);
        let fire = self.fire + r.fire;
        self.fire = (fire / MAX_FIRE).clamp(if fire > 0.0 { 0.2 } else { 0.0 }, 1.0);
        // Below a tenth it is ballast water.
        self.flooding = if self.flooding < 0.1 {
            0.0
        } else {
            self.flooding * 1.5
        };
        let target = ((1.0 - crew) + (1.0 - hull) + self.flooding) / 3.0
            + self.fire * 0.5
            + r.danger.clamp(0.0, 1.0);
        self.target = target.clamp(0.0, 1.0);
        if !self.started {
            // The round starts at the exact value.
            self.started = true;
            self.current = self.target;
            self.music = self.target;
            return;
        }
        let approach = |v: f32, up: f32, down: f32| {
            if self.target > self.current {
                (v + up * INTERVAL).min(self.target)
            } else {
                (v - down * INTERVAL).max(self.target)
            }
        };
        let (current, music) = (
            approach(self.current, 0.04, 0.0025),
            approach(self.music, 0.05, 0.05),
        );
        self.current = current;
        self.music = music;
    }
}

/// The crew's part of the reading (step 1).
fn crew_health(world: &World) -> Option<f32> {
    let healths = world.get_resource::<Healths>()?;
    let reg = world.get_resource::<AfflictionRegistry>()?;
    let mut sum = 0.0;
    let mut count = 0;
    for &e in &world.get_resource::<EntityOrder>()?.characters {
        let Some(c) = world.get::<Character>(e).filter(|c| !c.removed && c.alive) else {
            continue;
        };
        if super::info::team_of(world, e) == Team::FriendlyNpc {
            continue;
        }
        // The controlled character has a human AI in the original too.
        let human = super::npcs::has_human_ai(world, e)
            || super::events::world::controlled(world) == Some(e);
        if !human {
            continue;
        }
        let Some(h) = healths.0.get(&c.id).filter(|h| h.max_vitality > 0.0) else {
            continue;
        };
        let share = h.vitality / h.max_vitality;
        sum += share * if h.unconscious(&reg.0) { 0.5 } else { 1.0 };
        count += 1;
    }
    (count > 0).then_some(sum / count as f32)
}

/// Step 2.
fn danger(world: &World, main: Option<usize>) -> f32 {
    let Some(order) = world.get_resource::<EntityOrder>() else {
        return 0.0;
    };
    let enemies = world.get_resource::<super::ai::enemy::EnemyAis>();
    let docked = main
        .zip(world.get_resource::<super::docking::DockedSubs>())
        .map(|(m, d)| d.docked_to(m))
        .unwrap_or_default();
    let physics = world.get_resource::<Physics>();
    let (mut danger, mut people, mut strength) = (0.0, 0.0, 0.0);
    for &e in &order.characters {
        let Some(c) = world
            .get::<Character>(e)
            .filter(|c| !c.removed && c.enabled)
        else {
            continue;
        };
        if super::events::world::incapacitated(world, e)
            || super::ai::objectives::combat::handcuffed(world, e)
        {
            continue;
        }
        if let Some(ai) = enemies.and_then(|a| a.0.get(&e)) {
            let s = ai.params.combat_strength;
            if ai.params.pet || s < MIN_STRENGTH {
                continue;
            }
            if !ai.params.stay_in_abyss {
                strength += s;
            }
            let hull_sub = c
                .hull
                .and_then(|h| world.get::<HullState>(h))
                .map(|h| h.sub);
            let aboard = hull_sub.is_some_and(|sub| {
                player_sub(world, sub) && (Some(sub) == main || docked.contains(&sub))
            });
            if aboard {
                danger += s / ABOARD;
            } else if ai
                .selected
                .and_then(|t| super::ai::conduct::sub_of(world, t))
                .is_some()
            {
                danger += s / OUTSIDE;
            }
        } else if super::npcs::has_human_ai(world, e)
            && !matches!(
                super::info::team_of(world, e),
                Team::Team1 | Team::FriendlyNpc
            )
            && let (Some(sub), Some(main), Some(physics)) =
                (super::ai::conduct::sub_of(world, e), main, physics)
            && physics.0.submarine_dynamic(sub)
            && let (Some(a), Some(b)) = (
                physics.0.submarine_world_position(sub),
                physics.0.submarine_world_position(main),
            )
            && (a[0] - b[0]).hypot(a[1] - b[1]) < SONAR_RANGE
        {
            people += HOSTILE_PERSON;
        }
    }
    danger + strength / OUTSIDE + f32::min(people, HOSTILE_LIMIT)
}

fn player_sub(world: &World, sub: usize) -> bool {
    super::events::world::submarine_type(world, sub)
        .is_none_or(|t| t.is_empty() || t.eq_ignore_ascii_case("player"))
}

/// Step 3: holes, fire width, water and volume of the player's submarines.
fn hulls(world: &World, r: &mut Reading) {
    let Some(order) = world.get_resource::<EntityOrder>() else {
        return;
    };
    for &e in &order.hulls {
        let Some(h) = world.get::<HullState>(e) else {
            continue;
        };
        if !player_sub(world, h.sub) || {
            let team = super::ai::conduct::sub_team(world, h.sub);
            team != Team::None && !super::pvp::plays(world, team)
        } {
            continue;
        }
        if let Some(f) = world.get::<HullFires>(e) {
            r.fire += f.real.iter().map(|f| f.size[0]).sum::<f32>();
        }
        if h.is_wet_room {
            continue;
        }
        for g in h.gaps.iter().filter_map(|&g| world.get::<GapState>(g)) {
            if g.links.len() < 2 && !g.disabled {
                r.holes += g.open;
            }
        }
        r.water += h.water;
        r.volume += h.volume();
    }
}

/// One tick: recomputes when 5 s have passed (the first time at once).
pub(crate) fn update(world: &mut World, dt: f32) {
    let mut state = world
        .get_resource::<Intensity>()
        .copied()
        .unwrap_or_default();
    state.timer -= dt;
    if state.timer <= 0.0 {
        state.timer = INTERVAL;
        let main = super::events::actions::main_sub(world);
        let mut reading = Reading {
            crew: crew_health(world),
            danger: danger(world, main),
            ..Reading::default()
        };
        hulls(world, &mut reading);
        state.apply(&reading);
    }
    world.insert_resource(state);
}

/// A creature that may bring its own music (`world-audio.md` §14.1 rule 5).
#[derive(Debug, Clone, PartialEq)]
pub struct MusicMonster {
    /// Its species (the client looks its music up).
    pub species: String,
    /// Distance to the controlled character's submarine, or to the
    /// character outside one (px).
    pub distance: f32,
}

/// What the music choice reads from the simulation (§14.1).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MusicFacts {
    /// Music intensity, 0…100.
    pub intensity: f32,
    /// World position of the controlled character.
    pub controlled: Option<[f32; 2]>,
    /// The controlled character is in a wreck.
    pub in_wreck: bool,
    /// Creatures that attack people or rooms.
    pub monsters: Vec<MusicMonster>,
    /// How far a creature's music reaches (px, before its own factor).
    pub monster_range: f32,
    /// The controlled character's submarine is at damage depth.
    pub damage_depth: bool,
    /// More than a quarter of that submarine is under water.
    pub flooded: bool,
}

impl Simulation {
    /// The depth submarine `sub` stands (m); endless without walls.
    pub fn submarine_crush_depth(&self, sub: usize) -> f32 {
        self.world()
            .get_resource::<super::sub_level::SubDepths>()
            .and_then(|d| d.crush.get(sub).copied())
            .unwrap_or(f32::INFINITY)
    }

    /// The event manager's intensity.
    pub fn intensity(&self) -> Intensity {
        self.world()
            .get_resource::<Intensity>()
            .copied()
            .unwrap_or_default()
    }

    /// The facts of the music choice now.
    pub fn music_facts(&self) -> MusicFacts {
        let world = self.world();
        let me = super::events::world::controlled(world);
        let sub = me.and_then(|e| super::ai::conduct::sub_of(world, e));
        let at = me.and_then(|e| super::ai::conduct::position(world, e));
        let mut out = MusicFacts {
            intensity: self.intensity().music * 100.0,
            controlled: at,
            monster_range: 5000.0,
            ..MusicFacts::default()
        };
        let mut origin = at;
        if let Some(s) = sub {
            out.in_wreck = super::events::world::submarine_type(world, s)
                .is_some_and(|t| t.eq_ignore_ascii_case("wreck"));
            if let Some(b) = self.physics().submarine_borders(s) {
                out.monster_range = out.monster_range.max(2.0 * b.w.max(b.h) as f32);
            }
            origin = self.physics().submarine_world_position(s).or(at);
            out.damage_depth = world
                .get_resource::<super::level::DamageDepth>()
                .and_then(|d| d.0.get(s).copied())
                .unwrap_or(false);
            out.flooded = flooded(world, s);
        }
        let (Some(origin), Some(ais)) =
            (origin, world.get_resource::<super::ai::enemy::EnemyAis>())
        else {
            return out;
        };
        let order: &[Entity] = world
            .get_resource::<EntityOrder>()
            .map_or(&[], |o| &o.characters);
        out.monsters = order
            .iter()
            .filter_map(|&e| {
                let c = world
                    .get::<Character>(e)
                    .filter(|c| c.alive && c.enabled && !c.removed)?;
                let ai = ais.0.get(&e).filter(|a| a.enabled && attacks_the_crew(a))?;
                let p = super::ai::conduct::position(world, e)?;
                (!c.species.is_empty()).then(|| MusicMonster {
                    species: ai.species.clone(),
                    distance: (p[0] - origin[0]).hypot(p[1] - origin[1]),
                })
            })
            .collect();
        out
    }
}

/// The creature is set to attack people or rooms.
fn attacks_the_crew(ai: &super::ai::enemy::Enemy) -> bool {
    use abyssal_content::characters::ai::AiState;
    ai.params.targets.iter().any(|t| {
        matches!(t.tag.as_str(), "human" | "room")
            && t.priority > 0.0
            && matches!(t.state, AiState::Attack | AiState::Aggressive)
    })
}

/// Rule 7: over a quarter of the submarine's rooms is water.
fn flooded(world: &World, sub: usize) -> bool {
    let Some(order) = world.get_resource::<EntityOrder>() else {
        return false;
    };
    let (water, volume) = order
        .hulls
        .iter()
        .filter_map(|&e| world.get::<HullState>(e))
        .filter(|h| h.sub == sub)
        .fold((0.0, 0.0), |(w, v), h| (w + h.water, v + h.volume()));
    volume > 0.0 && water / volume > 0.25
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALM: Reading = Reading {
        crew: Some(1.0),
        danger: 0.0,
        holes: 0.0,
        fire: 0.0,
        water: 0.0,
        volume: 100.0,
    };

    #[test]
    fn a_healthy_dry_submarine_is_calm() {
        let mut i = Intensity::default();
        i.apply(&CALM);
        assert_eq!((i.target, i.current, i.music), (0.0, 0.0, 0.0));
    }

    /// Without a crew the health counts as half (step 1).
    #[test]
    fn no_crew_counts_as_half_health() {
        let mut i = Intensity::default();
        i.apply(&Reading { crew: None, ..CALM });
        assert!((i.target - 0.5 / 3.0).abs() < 1e-6);
        assert_eq!(i.music, i.target, "the round starts at the exact value");
    }

    /// Music rises and falls in 20 s, the event value rises in 25 s and
    /// falls in 400 s (step 8).
    #[test]
    fn the_two_values_follow_at_their_own_speed() {
        let mut i = Intensity::default();
        i.apply(&CALM);
        let fight = Reading {
            danger: 3.0,
            ..CALM
        };
        for _ in 0..3 {
            i.apply(&fight);
        }
        assert!((i.music - 0.75).abs() < 1e-5 && (i.current - 0.6).abs() < 1e-5);
        for _ in 0..5 {
            i.apply(&fight);
        }
        assert_eq!((i.music, i.current), (1.0, 1.0));
        i.apply(&CALM);
        assert!((i.music - 0.75).abs() < 1e-5 && (i.current - 0.9875).abs() < 1e-5);
    }

    /// Ballast water does not count; more does, times 1.5 (step 6). The
    /// smallest fire counts as a fifth (step 5).
    #[test]
    fn water_and_fire() {
        let mut i = Intensity::default();
        i.apply(&Reading { water: 9.0, ..CALM });
        assert_eq!(i.target, 0.0);
        i.apply(&Reading {
            water: 50.0,
            holes: 5.0,
            ..CALM
        });
        assert!((i.target - (0.5 + 0.75) / 3.0).abs() < 1e-5);
        let mut i = Intensity::default();
        i.apply(&Reading { fire: 30.0, ..CALM });
        assert!((i.target - 0.1).abs() < 1e-6);
        // Quirk: the old share is carried into the next sum.
        i.apply(&CALM);
        assert!((i.target - 0.1).abs() < 1e-6);
    }
}
