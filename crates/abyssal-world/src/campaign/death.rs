// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What becomes of the players' characters that die in a multiplayer campaign: what death and coming
//! back take from them, permanent death, and the experience some leave to the next one.
//!
//! Rules: `docs/specs/net-campaign.md` §14.3.
//!
//! The body can be gone before the round ends or the player comes back, so [`watch`] writes the
//! person into the record as soon as they have died, and remembers what else is needed.

use abyssal_content::jobs::{CrewContent, SkillPrefab};
use abyssal_content::talents::stats::AbilityFlag;
use abyssal_formats::save::session::{self as saved, Permadeath, PlayerRecord};
use abyssal_sim::EntityId;
use abyssal_sim::sim::net::death::Fate;

use super::money;
use super::players::{self, Who};
use crate::round::{BuiltRound, RoundContent};
use crate::session::GameSession;

/// What a talent can keep of the losses: of those by death, and of those by coming back at once.
const RESISTANCES: [&str; 2] = ["skilllossdeath", "skilllossrespawn"];

/// What dying costs (server settings).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Losses {
    /// How much of what they have learned the dead lose (percent).
    pub skills: f32,
    /// How much of the rest those lose who come back during the round (percent).
    pub at_once: f32,
}

impl Default for Losses {
    fn default() -> Self {
        Self {
            skills: 20.0,
            at_once: 10.0,
        }
    }
}

/// What is known of a player's character that has died in this round.
#[derive(Debug, Clone, PartialEq)]
pub struct Fallen {
    /// Only because the player was gone for too long.
    pub disconnected: bool,
    /// How much of the losses of [`Losses`] gets through: 1 all of it.
    pub exposed: [f32; 2],
    /// The salary they had.
    pub salary: i32,
    /// What they were and had, for whoever has only left.
    left: Option<Box<PlayerRecord>>,
}

/// The experience a player's next character will have at least.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptExperience {
    /// Whose.
    pub who: Who,
    /// How much.
    pub points: i32,
}

/// Somebody whose character has just died.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Death {
    /// The player.
    pub who: Who,
    /// For good.
    pub forever: bool,
}

/// Looks for players' characters that have died since the last time. `here` are the players on the
/// server; `forever`: whoever dies while their player is here is dead for good.
pub fn watch(
    content: &RoundContent,
    round: &mut BuiltRound,
    here: &[Who],
    forever: bool,
) -> Vec<Death> {
    let mut deaths = Vec::new();
    for k in 0..round.campaign.seats.len() {
        let seat = &round.campaign.seats[k];
        let (who, character) = (seat.who.clone(), seat.character);
        match (seat.fate(&round.sim), seat.fallen.is_some()) {
            (Fate::Alive, false) | (Fate::Abandoned | Fate::Dead | Fate::Gone, true) => {}
            (Fate::Alive, true) => {
                // Somebody has brought them back to life.
                round.campaign.seats[k].fallen = None;
                if let Some(person) = record_of(round, &who).and_then(|r| r.character.as_mut()) {
                    person.permanently_dead = false;
                }
            }
            (fate, false) => {
                let forever = forever && fate != Fate::Abandoned && here.contains(&who);
                let fallen = mourn(content, round, &who, character, fate, forever);
                round.campaign.seats[k].fallen = Some(fallen);
                if fate != Fate::Abandoned {
                    deaths.push(Death { who, forever });
                }
            }
        }
    }
    deaths
}

fn record_of<'a>(round: &'a mut BuiltRound, who: &Who) -> Option<&'a mut PlayerRecord> {
    players::record_mut(round.session.as_mut()?, who)
}

fn mourn(
    content: &RoundContent,
    round: &mut BuiltRound,
    who: &Who,
    character: EntityId,
    fate: Fate,
    forever: bool,
) -> Fallen {
    let exposed = RESISTANCES.map(|id| round.sim.ability_resistance(character, id));
    let known = record_of(round, who).cloned();
    let purse = if fate == Fate::Gone {
        money::of_wallet(known.as_ref().and_then(|r| r.wallet.as_ref()))
    } else {
        round.sim.purse(character)
    };
    let retains = AbilityFlag::RetainExperienceForNewCharacter.key();
    if fate != Fate::Gone && round.sim.has_ability_flag(character, retains) {
        keep_experience_of(round, who, character);
    }
    let written = known.map(|mut record| {
        if fate != Fate::Gone {
            players::write_as_is(content, round, &mut record, character);
        }
        // Matches original behaviour: the money stays with the body. Whoever comes back has what the
        // record said before, that of the last save.
        if fate == Fate::Abandoned {
            players::keep_purse(&mut record, purse);
        } else {
            players::keep_salary(&mut record, purse.salary);
        }
        Box::new(record)
    });
    let mut fallen = Fallen {
        disconnected: fate == Fate::Abandoned,
        exposed,
        salary: purse.salary,
        left: None,
    };
    if fallen.disconnected {
        fallen.left = written;
        return fallen;
    }
    if let Some(mut record) = written {
        let wallet = record.wallet.take().filter(|_| !forever);
        record.reset();
        record.wallet = wallet;
        if let Some(person) = record.character.as_mut().filter(|_| forever) {
            person.permanently_dead = true;
        }
        if let Some(now) = record_of(round, who) {
            *now = *record;
        }
    }
    if forever && let Some(session) = &mut round.session {
        count_permadeath(session, &who.account);
        tracing::info!("the character of {} is dead for good", who.name);
    }
    fallen
}

fn count_permadeath(session: &mut GameSession, account: &str) {
    if account.is_empty() {
        return;
    }
    let all = &mut session.archive.session.permadeaths;
    let same = |p: &&mut Permadeath| saved::same_account(&p.account_id, account) == Some(true);
    match all.iter_mut().find(same) {
        Some(p) => p.count = p.count.saturating_add(1),
        None => all.push(Permadeath {
            account_id: account.to_owned(),
            count: 1,
            ..Permadeath::default()
        }),
    }
}

impl Fallen {
    /// What they were and had when only their player had left and the body is gone.
    pub(super) fn left_behind(self) -> Option<PlayerRecord> {
        self.left.map(|r| *r)
    }

    /// Somebody has taken the money of the body: they will not find it again.
    pub(super) fn lose_money(&mut self) {
        if let Some(wallet) = self.left.as_mut().and_then(|r| r.wallet.as_mut()) {
            wallet.balance = 0;
        }
    }
}

/// What death takes from a person: a share of the skills beyond what a beginner in the job can have,
/// and the bonuses that end with it.
pub fn after_death(person: &mut saved::CharacterInfo, crew: &CrewContent, percent: f32) {
    lose_skills(person, crew, percent);
    for stat in &mut person.saved_stats.stats {
        if stat.remove_on_death {
            stat.value = 0.0;
        }
    }
}

fn lose_skills(person: &mut saved::CharacterInfo, crew: &CrewContent, percent: f32) {
    let Some(job) = &mut person.job else { return };
    let Some(prefab) = crew.jobs.get(&job.identifier) else {
        return;
    };
    for skill in &mut job.skills {
        skill.level = reduced(&prefab.skills, &skill.identifier, skill.level, percent);
    }
}

/// What is left of a skill: what goes beyond the most a beginner in the job can have shrinks.
#[must_use]
pub fn reduced(job: &[SkillPrefab], skill: &str, level: f32, percent: f32) -> f32 {
    let mut known = job.iter();
    let prefab = known.find(|s| s.identifier.eq_ignore_ascii_case(skill));
    match prefab.map(|s| s.level) {
        Some([_, most]) if level >= most => level + (most - level) * percent / 100.0,
        _ => level,
    }
}

/// Whether and how a player comes into a round of the campaign that runs already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entrance {
    /// They have not played in it: with their things, aboard the submarine.
    Fresh,
    /// They have no character in the campaign yet.
    New,
    /// They come as the bot they have chosen.
    Chosen,
    /// Their character has died; it is up to them.
    AfterDeath,
    /// Not at all: they have a character, or theirs is dead for good.
    No,
}

/// How a player would come into the round.
#[must_use]
pub fn entrance(round: &BuiltRound, who: &Who) -> Entrance {
    let session = round.session.as_ref();
    let record = session.and_then(|s| players::record(s, who));
    let person = record.and_then(|r| r.character.as_ref());
    if record.is_some_and(|r| r.waiting_for_shuttle) {
        return Entrance::Chosen;
    }
    if person.is_some_and(|p| p.permanently_dead) {
        return Entrance::No;
    }
    let mut seats = round.campaign.seats.iter();
    match seats.find(|s| s.who == *who) {
        None if person.is_none() => Entrance::New,
        None => Entrance::Fresh,
        // Given up since: the next one is a new one.
        Some(_) if person.is_none() => Entrance::New,
        Some(seat) if seat.fallen.as_ref().is_some_and(|f| !f.disconnected) => Entrance::AfterDeath,
        Some(_) => Entrance::No,
    }
}

/// Somebody who has died in this round, or goes on as a bot of the bench, comes back at once and
/// pays for it (§14.3).
pub fn pay(content: &RoundContent, round: &mut BuiltRound, who: &Who, losses: Losses) {
    let exposed = match entrance(round, who) {
        // Matches original behaviour: the bot has died as little as anybody, but counts as if.
        Entrance::Chosen => [1.0; 2],
        Entrance::AfterDeath => { round.campaign.seats.iter() }
            .find(|s| s.who == *who)
            .and_then(|s| Some(s.fallen.as_ref()?.exposed))
            .unwrap_or([1.0; 2]),
        _ => return,
    };
    let Some(record) = record_of(round, who) else {
        return;
    };
    // What they were doing is over.
    record.orders = None;
    if let Some(person) = &mut record.character {
        after_death(person, &content.crew, losses.skills * exposed[0]);
        lose_skills(person, &content.crew, losses.at_once * exposed[1]);
    }
}

// ---- experience for the next character ----

fn keep_experience_of(round: &mut BuiltRound, who: &Who, character: EntityId) {
    let points = round.sim.character_info(character).map(|i| i.experience);
    if let (Some(points), Some(session)) = (points, &mut round.session) {
        session.kept_experience.retain(|k| k.who != *who);
        session.kept_experience.push(KeptExperience {
            who: who.clone(),
            points,
        });
    }
}

/// The crew travels on: whoever has the talent for it leaves their experience to the next character
/// already now.
pub fn keep_experience(round: &mut BuiltRound) {
    let retains = AbilityFlag::RetainExperienceForNewCharacter.key();
    for seat in round.campaign.seats.clone() {
        let here = seat.fate(&round.sim) != Fate::Gone;
        if here && round.sim.has_ability_flag(seat.character, retains) {
            keep_experience_of(round, &seat.who, seat.character);
        }
    }
}

/// A character has just appeared: it has at least the experience that was kept for its player.
pub(super) fn inherit(round: &mut BuiltRound, who: &Who, character: EntityId) {
    let Some(session) = &mut round.session else {
        return;
    };
    let kept = { session.kept_experience.iter() }.position(|k| k.who == *who);
    let Some(kept) = kept.map(|i| session.kept_experience.remove(i)) else {
        return;
    };
    round.sim.edit_character_info(character, |info| {
        info.experience = info.experience.max(kept.points);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_formats::save::session::{SavedStat, SavedStats};

    #[test]
    fn death_takes_what_was_meant_to_end_with_it() {
        let stat = |remove_on_death| SavedStat {
            value: 3.0,
            remove_on_death,
            ..SavedStat::default()
        };
        let mut person = saved::CharacterInfo {
            saved_stats: SavedStats {
                stats: vec![stat(true), stat(false)],
                ..SavedStats::default()
            },
            ..saved::CharacterInfo::default()
        };
        after_death(&mut person, &CrewContent::default(), 20.0);
        let left: Vec<f32> = person.saved_stats.stats.iter().map(|s| s.value).collect();
        assert_eq!(left, [0.0, 3.0]);
    }

    #[test]
    fn only_what_was_learned_shrinks() {
        let job = [SkillPrefab {
            identifier: "weapons".to_owned(),
            level: [20.0, 40.0],
            pvp_level: [20.0, 40.0],
            price_multiplier: 1.0,
            primary: false,
        }];
        // Half of what goes beyond 40.
        assert_eq!(reduced(&job, "Weapons", 60.0, 50.0), 50.0);
        assert_eq!(reduced(&job, "weapons", 60.0, 0.0), 60.0);
        assert_eq!(reduced(&job, "weapons", 39.0, 50.0), 39.0);
        // The job knows nothing of it.
        assert_eq!(reduced(&job, "helm", 90.0, 50.0), 90.0);
    }
}
