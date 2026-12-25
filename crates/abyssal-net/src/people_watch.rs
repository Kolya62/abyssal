// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Finds what has changed on the server about characters besides their bodies, health and skills:
//! attacks, what creatures hang on to, what bots do, who belongs to the crew, permanent stats.
//!
//! Rules: `docs/specs/net-client-simulation.md` ("Characters").
//!
//! A part of [`crate::server_watch::Watch`].

use std::collections::HashMap;

use abyssal_content::jobs::Team;
use abyssal_content::talents::stats::SavedStat;
use abyssal_sim::sim::ai::enemy::told::{NetAttack, NetLatch};
use abyssal_sim::sim::net::{Entity, NetAction};
use abyssal_sim::{EntityId, Simulation};

use crate::bridge::characters::{
    attack_event, crew_event, joins_crew, latch_event, objective_event, stats_event,
};
use crate::character_events::CharacterEvent;

/// Seconds between two events about the same attack.
const ATTACK_INTERVAL: f64 = 0.5;
/// After so many seconds an attack is not worth telling any more.
const ATTACK_AGE: f64 = 2.0;

/// What an event about a character is about.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PeopleKey {
    /// An attack of a limb begins, or hits.
    Attack(usize, bool),
    /// What it hangs on to.
    Latch,
    /// What it does.
    Objective,
    /// It belongs to the crew, or no longer.
    Crew,
    /// Its permanent stats of a kind.
    Stats(u8),
}

/// What a bot does: the objective, its option, whether it is an order, the item it is about.
type Doing = (String, String, bool, Option<EntityId>);

#[derive(Debug, Default)]
struct Known {
    entity: Option<Entity>,
    latch: Option<NetLatch>,
    doing: Option<Doing>,
    crew: bool,
    stats: Vec<(u8, Vec<SavedStat>)>,
    /// The newest attack of each limb, how it began and how it hit, and when.
    attacks: HashMap<(usize, bool), (NetAttack, f64)>,
    pass: u32,
}

/// What the clients have been told.
#[derive(Debug, Default)]
pub struct PeopleWatch {
    known: HashMap<u16, Known>,
    pass: u32,
    now: f64,
}

/// Whether it still holds on to the same thing: the places on it differ a little all the time.
fn same_hold(a: Option<&NetLatch>, b: Option<&NetLatch>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.target == b.target && (a.target.is_some() || a.normal == b.normal),
        _ => false,
    }
}

impl PeopleWatch {
    /// Finds the news about characters the clients know; nothing is told if `quiet`.
    pub fn news(
        &mut self,
        sim: &Simulation,
        now: f64,
        quiet: bool,
        out: &mut Vec<(u16, PeopleKey)>,
    ) {
        self.now = now;
        self.pass = self.pass.wrapping_add(1);
        let before = out.len();
        let crew = sim.crew_members();
        for id in sim.character_ids() {
            let entity = sim.net_entity(id);
            // Somebody else has the id now.
            if self.known.get(&id.0).is_some_and(|k| k.entity != entity) {
                self.known.remove(&id.0);
            }
            // What clients make of a new character by themselves.
            let known = self.known.entry(id.0).or_insert_with(|| Known {
                entity,
                crew: joins_crew(sim, id),
                ..Known::default()
            });
            known.pass = self.pass;
            let mut news = |key| out.push((id.0, key));
            let latch = sim.net_latch(id);
            if !same_hold(latch.as_ref(), known.latch.as_ref()) {
                known.latch = latch;
                news(PeopleKey::Latch);
            }
            let doing = sim
                .ai_objective(id)
                .map(|o| (o.identifier, o.option, o.is_order, o.item));
            if doing != known.doing {
                known.doing = doing;
                news(PeopleKey::Objective);
            }
            let member = crew.contains(&id);
            if member != known.crew {
                known.crew = member;
                // The dead leave the list by themselves.
                if sim.character_health(id).is_some_and(|h| !h.dead) {
                    news(PeopleKey::Crew);
                }
            }
            let stats = sim.net_permanent_stats(id);
            if stats != known.stats {
                for (kind, values) in &stats {
                    let same = |(k, v): &(u8, Vec<SavedStat>)| k == kind && v == values;
                    if !known.stats.iter().any(same) {
                        news(PeopleKey::Stats(*kind));
                    }
                }
                known.stats = stats;
            }
        }
        let pass = self.pass;
        self.known.retain(|_, k| k.pass == pass);
        if quiet {
            out.truncate(before);
        }
    }

    /// Takes what the simulation has noted, if it is about an attack: whether that is worth
    /// telling, and what to tell.
    pub fn hear(&mut self, action: &NetAction, now: f64) -> Option<Option<(u16, PeopleKey)>> {
        let NetAction::Attack(attack) = action else {
            return None;
        };
        let Some(known) = self.known.get_mut(&attack.character.0) else {
            // The clients do not know who that is.
            return Some(None);
        };
        let key = (attack.limb, attack.hits);
        let told = known.attacks.get(&key);
        let again = told.is_some_and(|(last, at)| {
            let same = (last.target, last.target_limb) == (attack.target, attack.target_limb);
            now - at < ATTACK_INTERVAL && (same || attack.hits)
        });
        if again {
            return Some(None);
        }
        known.attacks.insert(key, (*attack, now));
        let key = PeopleKey::Attack(attack.limb, attack.hits);
        Some(Some((attack.character.0, key)))
    }

    /// An event as things are now; `None` if there is nothing to say any more.
    #[must_use]
    pub fn body(&self, sim: &Simulation, id: u16, key: &PeopleKey) -> Option<CharacterEvent> {
        let character = EntityId(id);
        match key {
            PeopleKey::Attack(limb, hits) => {
                let (attack, at) = self.known.get(&id)?.attacks.get(&(*limb, *hits))?;
                (self.now - at <= ATTACK_AGE).then(|| attack_event(attack))
            }
            PeopleKey::Latch => Some(latch_event(sim.net_latch(character).as_ref())),
            PeopleKey::Objective => Some(objective_event(
                &sim.order_prefabs(),
                sim.ai_objective(character).as_ref(),
            )),
            PeopleKey::Crew => {
                let team = sim.character_info(character).map_or(Team::None, |i| i.team);
                let joined = sim.crew_members().contains(&character);
                Some(crew_event(joined, team, &sim.net_belongings(character)))
            }
            PeopleKey::Stats(kind) => {
                let stats = sim.net_permanent_stats(character);
                let (_, values) = stats.iter().find(|(k, _)| k == kind)?;
                Some(stats_event(*kind, values))
            }
        }
    }
}
