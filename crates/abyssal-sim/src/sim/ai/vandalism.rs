// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Damage to the walls and doors of an outpost (or any submarine of
//! another team) as an offence: a warning, an arrest, deadly force, and in
//! the end the outpost turns on the offender's team.
//!
//! Rules: docs/specs/ai-human.md §6.7 (structure damage). Walls and tools
//! report hits with [`report`]; [`process`] answers them before the crew
//! decides.

use abyssal_core::collections::HashMap;

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::objectives::combat::Mode;
use super::reactions::{CombatOptions, is_player, trigger_security};
use super::{HumanAis, conduct, items};
use crate::sim::EntityOrder;
use crate::sim::characters::Character;

// Matches original behaviour: structure damage constants (ai-human.md §6.7).
const WARNING: f32 = 5.0;
const ARREST: f32 = 20.0;
const KILL: f32 = 50.0;
const HOSTILE: f32 = 150.0;
/// Most damage one witness counts within a second.
const PER_SECOND: f32 = 20.0;
const RANGE: f32 = 1000.0;
/// How long somebody idle watches the offender (s).
const WATCH: f32 = 5.0;

/// A hit on a wall or a door.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StructureHit {
    /// Whose wall or door it is.
    pub sub: usize,
    /// A wall, not a door.
    pub wall: bool,
    /// Damage.
    pub damage: f32,
    /// Who did it.
    pub offender: Entity,
}

/// What a witness holds against one offender.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Grudge {
    total: f32,
    this_second: f32,
}

impl Grudge {
    /// Adds a hit, no more than [`PER_SECOND`] in a second; the total
    /// before and after.
    fn add(&mut self, damage: f32) -> (f32, f32) {
        let before = self.total;
        let sum = damage + self.this_second;
        let mut now = before + damage;
        if sum.abs() > PER_SECOND {
            now -= (sum.abs() - PER_SECOND) * sum.signum();
        }
        self.total = now;
        self.this_second += now - before;
        (before, now)
    }
}

/// The hits to answer and what the witnesses remember.
#[derive(Resource, Debug, Default)]
pub(crate) struct Vandalism {
    hits: Vec<StructureHit>,
    /// Per witness: when its second began, and its grudges.
    memory: HashMap<Entity, (f64, HashMap<Entity, Grudge>)>,
    /// Officers on their way to an offender.
    arrests: Vec<(Entity, Entity)>,
}

/// Reports a hit; repairs do not make good for anything.
pub(crate) fn report(world: &mut World, hit: StructureHit) {
    let team = crate::sim::info::team_of(world, hit.offender);
    if hit.damage <= 0.0 || team == conduct::sub_team(world, hit.sub) {
        return;
    }
    if let Some(mut v) = world.get_resource_mut::<Vandalism>() {
        v.hits.push(hit);
    }
}

/// Answers the hits since the last tick.
pub(super) fn process(world: &mut World) {
    let Some(mut v) = world.remove_resource::<Vandalism>() else {
        return;
    };
    let hits = std::mem::take(&mut v.hits);
    if !hits.is_empty() {
        settle_arrests(world, &mut v);
    }
    for h in hits {
        answer(world, &mut v, h);
    }
    world.insert_resource(v);
}

/// When an officer is done with an offender, everybody forgets the damage.
fn settle_arrests(world: &World, v: &mut Vandalism) {
    let ais = world.resource::<HumanAis>();
    let (busy, done): (Vec<_>, Vec<_>) = v.arrests.drain(..).partition(|&(officer, offender)| {
        ais.0
            .get(&officer)
            .is_some_and(|c| super::reactions::targets(c, offender))
    });
    v.arrests = busy;
    for (_, offender) in done {
        for (_, grudges) in v.memory.values_mut() {
            grudges.remove(&offender);
        }
    }
}

/// The people of a submarine who mind (§6.7 "characters reacting").
fn minds(world: &World, c: Entity, h: &StructureHit, outside: bool) -> bool {
    let team = crate::sim::info::team_of(world, c);
    let subs_team = conduct::sub_team(world, h.sub);
    let own = team == subs_team
        || (subs_team == Team::Team1
            && team == Team::FriendlyNpc
            && world
                .get_resource::<crate::sim::info::SubAccess>()
                .and_then(|a| a.0.get(h.sub))
                .is_some_and(|s| s.outpost));
    own && c != h.offender
        && team != crate::sim::info::team_of(world, h.offender)
        && world
            .get::<Character>(c)
            .is_some_and(|c| c.alive && !c.removed)
        && crate::sim::info::info_of(world, c).is_some_and(|i| i.job.is_some())
        && world.resource::<HumanAis>().0.contains_key(&c)
        && !is_player(world, c)
        && if outside {
            // Hit from outside or from another submarine: those in it know.
            conduct::subs_connected(world, conduct::sub_of(world, c), Some(h.sub))
        } else {
            conduct::distance(world, c, h.offender) <= RANGE
                && super::rays::sees_character(world, c, h.offender, true)
        }
}

fn answer(world: &mut World, v: &mut Vandalism, h: StructureHit) {
    let outside = conduct::sub_of(world, h.offender) != Some(h.sub);
    let now = crate::sim::minimap::total_time(world);
    let chars = world.resource::<EntityOrder>().characters.clone();
    let mut worst = 0.0f32;
    let mut noticed = false;
    let mut spoke = false;
    for c in chars {
        if !minds(world, c, &h, outside) {
            continue;
        }
        let (since, grudges) = v.memory.entry(c).or_insert((now, HashMap::default()));
        if now > *since + 1.0 {
            *since = now;
            for g in grudges.values_mut() {
                g.this_second = 0.0;
            }
        }
        let (before, total) = grudges.entry(h.offender).or_default().add(h.damage);
        worst = worst.max(total);
        let total = worst;
        if !noticed && is_player(world, h.offender) {
            // One witness is enough for the reputation.
            crate::sim::campaign::push_event(
                world,
                crate::sim::campaign::CampaignEvent::StructureDamaged {
                    sub: h.sub,
                    damage: h.damage,
                },
            );
            noticed = true;
        }
        if total > HOSTILE {
            let team = crate::sim::info::team_of(world, h.offender);
            conduct::try_mark_team_hostile(world, c, team);
        }
        if outside {
            continue;
        }
        let criminal = conduct::is_criminal(world, h.offender);
        if !criminal {
            if total <= WARNING {
                return;
            }
            let active = world
                .get::<Character>(h.offender)
                .is_some_and(|o| !o.incapacitated && o.stun <= 0.0);
            if before <= WARNING && !spoke && active {
                warn(world, c, &h, total);
                spoke = true;
            }
        }
        let crossed = |limit: f32| total > limit && before <= limit;
        if !(criminal || crossed(ARREST) || crossed(KILL)) {
            continue;
        }
        let mode = if total > KILL {
            conduct::mark_criminal(world, h.offender);
            Mode::Offensive
        } else {
            Mode::Arrest
        };
        if send(world, v, c, h.offender, mode) {
            continue;
        }
        let team = crate::sim::info::team_of(world, c);
        let guards = super::theft::guards_by_distance(world, team, h.offender);
        if guards
            .into_iter()
            .any(|g| send(world, v, g, h.offender, mode))
        {
            // One guard at a time.
            return;
        }
    }
}

fn send(world: &mut World, v: &mut Vandalism, officer: Entity, target: Entity, mode: Mode) -> bool {
    let goes = trigger_security(world, officer, target, Some(mode), CombatOptions::default());
    if goes {
        v.arrests.push((officer, target));
    }
    goes
}

/// Somebody with nothing to do turns to the offender and stays for a while.
pub(super) fn watch(world: &mut World, c: Entity, offender: Entity) {
    let places = [c, offender].map(|e| conduct::position(world, e));
    let [Some(me), Some(at)] = places else {
        return;
    };
    let idle = world
        .resource_mut::<HumanAis>()
        .0
        .get_mut(&c)
        .is_some_and(|ai| ai.manager.stand_and_watch(WATCH));
    if idle {
        super::objectives::face(world, c, me[0], at[0]);
    }
}

/// Somebody idle watches the offender, and says so when a wall suffers.
fn warn(world: &mut World, c: Entity, h: &StructureHit, total: f32) {
    if total < ARREST {
        watch(world, c, h.offender);
    }
    if h.wall
        && let Some(id) = items::id_of(world, c)
    {
        let delay = super::nav::rand(world, 0.5, 1.0);
        super::say(world, id, "dialogdamagewallswarning", &[], delay, 10.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_witness_counts_twenty_per_second() {
        let mut g = Grudge::default();
        assert_eq!(g.add(12.0), (0.0, 12.0));
        assert_eq!(g.add(12.0), (12.0, 20.0));
        assert_eq!(g.add(12.0), (20.0, 20.0));
        g.this_second = 0.0;
        assert_eq!(g.add(300.0), (20.0, 40.0));
    }
}
