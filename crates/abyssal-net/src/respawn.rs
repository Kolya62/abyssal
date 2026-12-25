// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Bringing players back during a round, aboard the submarine or by shuttle.
//!
//! Rules: `docs/specs/net-respawn.md`.
//!
//! [`Schedule`] only knows the time and a few facts about the round, and says what has to happen;
//! [`Shuttle`] is the place where it happens. The round
//! ([`ServerRound`](crate::server_round::ServerRound)) puts the two together.

use abyssal_sim::sim::supplies::{SupplyLevel, SupplyMode};
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::level::{Level, PositionType, Vec2};
use abyssal_world::round::{BuiltRound, RoundContent};

use crate::map_events::{RespawnPhase, TeamRespawn};

/// Seconds at the start of a round without respawns: some players are still loading.
const QUIET_START: f64 = 60.0;
/// Seconds the shuttle has to leave the level after its time is up.
const LEAVE_TIME: f64 = 30.0;
/// Seconds the shuttle has to be empty before it counts.
const EMPTY_TIME: f64 = 1.0;
/// Seconds between two looks at a shuttle on its way home.
const HOMEWARD_INTERVAL: f64 = 1.0;
/// The least room (px) a shuttle needs around it.
const LANDING_SIZE: f32 = 1000.0;
/// How far from the submarines and the characters (px) a shuttle should appear, and how far it
/// must.
const LANDING_DISTANCES: [[f32; 2]; 2] = [[10_000.0, 5000.0], [1000.0, 500.0]];
/// A landing place right of the submarine is worth this much of one at its left: the shuttle
/// would have to turn around.
const BEHIND: f32 = 0.1;

/// How players come back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RespawnRules {
    /// They do, during the round.
    pub allowed: bool,
    /// Seconds from the moment enough wait.
    pub interval: f32,
    /// The share of the crew that has to wait.
    pub min_ratio: f32,
    /// Seconds the shuttle stays in the level; 0: for good.
    pub transport_time: f32,
}

/// What the schedule has to know of the round.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Facts {
    /// Seconds since the round began.
    pub round_time: f64,
    /// Players in the round.
    pub players: usize,
    /// Players and bots who wait to come back.
    pub waiting: usize,
    /// Players among them.
    pub waiting_players: usize,
    /// Nobody alive is in the shuttle.
    pub shuttle_empty: bool,
    /// The shuttle is below the upper end of the level.
    pub shuttle_inside: bool,
}

/// What has to be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    /// Make the shuttle ready, put everybody who waits into it (or into the submarine, without a
    /// shuttle) and send it.
    Dispatch,
    /// Steer the shuttle home (again).
    SendHome,
    /// Put the shuttle back above the level.
    TakeAway,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    Waiting,
    /// In the level until the given time, once that counts down.
    Transporting {
        leaves: Option<f64>,
    },
    /// On its way home, gone at the given time at the latest.
    Returning {
        gone: f64,
    },
}

/// When who comes back.
#[derive(Debug)]
pub struct Schedule {
    rules: RespawnRules,
    has_shuttle: bool,
    stage: Stage,
    /// When the next ones come, once enough wait.
    due: Option<f64>,
    counts: [usize; 2],
    empty_since: Option<f64>,
    next_look: f64,
    /// The state has changed since it was last told.
    news: bool,
}

impl Schedule {
    /// The schedule of a round that begins.
    #[must_use]
    pub fn new(rules: RespawnRules, has_shuttle: bool) -> Self {
        Self {
            rules,
            has_shuttle,
            stage: Stage::Waiting,
            due: None,
            counts: [0; 2],
            empty_since: None,
            next_look: 0.0,
            news: true,
        }
    }

    /// How many have to wait before anybody comes back.
    #[must_use]
    pub fn needed(&self, players: usize) -> usize {
        ((players as f32 * self.rules.min_ratio) as usize).max(1)
    }

    /// Whether the round goes on although the whole crew is down. Matches original behaviour: only
    /// while a shuttle is there for good. Otherwise the round ends after a while, unless somebody
    /// comes back before that.
    #[must_use]
    pub fn keeps_round(&self) -> bool {
        matches!(self.stage, Stage::Transporting { .. }) && self.rules.transport_time <= 0.0
    }

    /// Lets time pass; at most one task comes out of it.
    pub fn step(&mut self, facts: &Facts, now: f64) -> Option<Task> {
        if !self.rules.allowed {
            return None;
        }
        match (facts.shuttle_empty, self.empty_since) {
            (true, None) => self.empty_since = Some(now),
            (false, _) => self.empty_since = None,
            _ => {}
        }
        let empty = self.empty_since.is_some_and(|s| now - s > EMPTY_TIME);
        match self.stage {
            Stage::Waiting => self.wait(facts, now),
            Stage::Transporting { leaves } => self.transport(facts, leaves, empty, now),
            Stage::Returning { gone } => {
                let gone = if empty {
                    gone.min(now + LEAVE_TIME)
                } else {
                    gone
                };
                self.stage = Stage::Returning { gone };
                if now < self.next_look {
                    return None;
                }
                self.next_look = now + HOMEWARD_INTERVAL;
                if facts.shuttle_inside && now <= gone {
                    return Some(Task::SendHome);
                }
                self.stage = Stage::Waiting;
                (self.due, self.news) = (None, true);
                Some(Task::TakeAway)
            }
        }
    }

    fn wait(&mut self, facts: &Facts, now: f64) -> Option<Task> {
        if facts.round_time < QUIET_START {
            return None;
        }
        let counts = [facts.waiting, self.needed(facts.players)];
        if counts != self.counts {
            (self.counts, self.news) = (counts, true);
        }
        match self.due {
            Some(_) if facts.waiting == 0 => (self.due, self.news) = (None, true),
            None if counts[0] >= counts[1] => {
                self.due = Some(now + f64::from(self.rules.interval));
                self.news = true;
            }
            _ => {}
        }
        if self.due.is_none_or(|due| now <= due) {
            return None;
        }
        (self.due, self.news) = (None, true);
        if self.has_shuttle {
            self.stage = Stage::Transporting { leaves: None };
            self.empty_since = None;
        }
        Some(Task::Dispatch)
    }

    fn transport(
        &mut self,
        facts: &Facts,
        leaves: Option<f64>,
        empty: bool,
        now: f64,
    ) -> Option<Task> {
        let stay = f64::from(self.rules.transport_time);
        if stay <= 0.0 {
            return None;
        }
        let leaves = match leaves {
            _ if empty => now,
            Some(at) => at,
            // It has time until it is needed again.
            None if facts.waiting_players < self.needed(facts.players) => return None,
            None => {
                self.news = true;
                now + stay
            }
        };
        if now < leaves {
            self.stage = Stage::Transporting {
                leaves: Some(leaves),
            };
            return None;
        }
        self.stage = Stage::Returning {
            gone: now + LEAVE_TIME,
        };
        (self.due, self.news, self.next_look) = (None, true, now + HOMEWARD_INTERVAL);
        Some(Task::SendHome)
    }

    /// Whether the clients have to hear of something that has changed since the last time.
    pub fn take_news(&mut self) -> bool {
        std::mem::take(&mut self.news)
    }

    /// The state of the team with this number for the clients.
    #[must_use]
    pub fn state(&self, team: u8, now: f64) -> TeamRespawn {
        TeamRespawn {
            team,
            phase: self.phase(now),
        }
    }

    /// Somebody has to be told the state although it has not changed.
    pub fn tell_again(&mut self) {
        self.news = self.rules.allowed;
    }

    fn phase(&self, now: f64) -> RespawnPhase {
        let count = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
        match self.stage {
            Stage::Waiting => RespawnPhase::Waiting {
                pending: count(self.counts[0]),
                required: count(self.counts[1]),
                decision_pending: false,
                bot_chosen: false,
                countdown: self.due.is_some(),
                seconds: self.due.map_or(0.0, |at| (at - now) as f32),
            },
            Stage::Transporting { leaves } => RespawnPhase::Transporting {
                countdown: leaves.is_some(),
                max_seconds: self.rules.transport_time,
                seconds: leaves.map_or(self.rules.transport_time, |at| (at - now) as f32),
            },
            Stage::Returning { .. } => RespawnPhase::Returning,
        }
    }
}

/// The shuttle that brings players back.
#[derive(Debug)]
pub struct Shuttle {
    sub: usize,
    /// Where it waits (px).
    home: [f32; 2],
    /// The upper end of the level (px).
    top: f32,
    /// Where it may appear, as far as the level is concerned (px).
    landings: Vec<[f32; 2]>,
    /// If there is no such place.
    start: [f32; 2],
    size: [f32; 2],
    supplies: Option<SupplyLevel>,
    mode: SupplyMode,
    /// What was put into it for this trip.
    cargo: Vec<EntityId>,
    /// Who came with it.
    passengers: Vec<EntityId>,
}

/// The equipment of a trip: the one with the first of the tags, else the one with the identifier.
struct Gear {
    tags: &'static [&'static str],
    identifier: &'static str,
    /// What goes into it.
    filling: &'static str,
}

const SUIT: Gear = Gear {
    tags: &["respawnsuit"],
    identifier: "divingsuit",
    filling: "oxygentank",
};
const DEEP_SUIT: Gear = Gear {
    tags: &["respawnsuitdeep", "respawnsuit"],
    identifier: "divingsuit",
    filling: "oxygentank",
};
const SCOOTER: Gear = Gear {
    tags: &[],
    identifier: "underwaterscooter",
    filling: "batterycell",
};

impl Shuttle {
    /// The shuttle `sub` of a round, which waits above its level. `second`: the second team's.
    #[must_use]
    pub fn new(
        content: &RoundContent,
        round: &BuiltRound,
        sub: usize,
        second: bool,
    ) -> Option<Self> {
        let level = round.level.level.as_ref()?;
        let start = if second { level.end } else { level.start };
        let borders = round.sim.physics().submarine_borders(sub)?;
        let size = [borders.w as f32, borders.h as f32];
        Some(Self {
            sub,
            home: round.sim.physics().submarine_world_position(sub)?,
            top: level.height as f32,
            landings: landings(level, size),
            start: [start.x as f32, start.y as f32],
            size,
            mode: SupplyMode {
                pvp: round.sim.duel().is_some(),
                ..SupplyMode::default()
            },
            supplies: abyssal_world::round::level::supply_level(&content.map.level, &round.level),
            cargo: Vec::new(),
            passengers: Vec::new(),
        })
    }

    /// The submarine it is.
    #[must_use]
    pub fn sub(&self) -> usize {
        self.sub
    }

    /// Whether it is below the upper end of the level.
    #[must_use]
    pub fn inside(&self, sim: &Simulation) -> bool {
        sim.physics()
            .submarine_world_position(self.sub)
            .is_some_and(|p| p[1] < self.top)
    }

    /// Takes it out of the level and makes it ready for the next trip. Who came with it and never
    /// left is gone; anybody else stays where they are.
    pub fn take_away(&mut self, sim: &mut Simulation) {
        let mut rubbish = sim.respawn_cargo(self.sub);
        for item in self.cargo.drain(..) {
            if sim.has_entity(item) && !rubbish.contains(&item) && sim.item_left_in(item, self.sub)
            {
                rubbish.push(item);
            }
        }
        for item in rubbish {
            sim.remove_item(item);
        }
        sim.refurbish_submarine(self.sub);
        let mut others = Vec::new();
        for (character, _) in sim.characters_in(self.sub) {
            if self.passengers.contains(&character) {
                sim.dismiss_character(character);
            } else if let Some(at) = sim.npc_position(character) {
                others.push((character, at));
            }
        }
        self.passengers.clear();
        sim.place_submarine(self.sub, self.home);
        for (character, at) in others {
            sim.teleport_character(character, at);
        }
        sim.hold_submarine(self.sub, true);
    }

    /// Puts it into the level, near the main submarine but not beside anybody.
    pub fn bring(&mut self, sim: &mut Simulation, main_sub: usize) {
        let at = self.landing(sim, main_sub);
        sim.place_submarine(self.sub, at);
        sim.hold_submarine(self.sub, false);
        sim.neutralize_ballast(self.sub);
        sim.enable_maintain_position(self.sub);
    }

    /// Loads it for `passengers`, who are already aboard. `scooters`: each gets one.
    pub fn load(
        &mut self,
        sim: &mut Simulation,
        passengers: &[EntityId],
        main_sub: usize,
        scooters: bool,
    ) {
        self.passengers = passengers.to_vec();
        let deep = [self.sub, main_sub]
            .iter()
            .any(|&s| sim.beyond_usual_depth(s));
        let suit = if deep { DEEP_SUIT } else { SUIT };
        for _ in passengers {
            self.stow(sim, &suit);
            if scooters {
                self.stow(sim, &SCOOTER);
            }
        }
        let filled = sim.fill_respawn_cabinets(self.sub, self.mode, self.supplies.as_ref());
        self.cargo.extend(filled);
    }

    fn stow(&mut self, sim: &mut Simulation, gear: &Gear) {
        let tagged = gear.tags.iter().find_map(|t| sim.tagged_prefab(t));
        let prefab = tagged.unwrap_or_else(|| gear.identifier.to_owned());
        let points = sim.cargo_points(self.sub);
        let origin = sim.physics().submarine_world_position(self.sub);
        let Some(at) = points.first().copied().or(origin) else {
            return;
        };
        let Some(item) = sim.spawn_item_at(&prefab, at, Some(self.sub)) else {
            return;
        };
        if let Some(inside) = sim.spawn_item_in_container(item, 0, gear.filling) {
            self.cargo.push(inside);
        }
        sim.stow_item(self.sub, item);
        self.cargo.push(item);
    }

    fn landing(&self, sim: &Simulation, main_sub: usize) -> [f32; 2] {
        let physics = sim.physics();
        let subs: Vec<([f32; 2], f32)> = (0..physics.submarine_count())
            .filter(|&s| s != self.sub)
            .filter_map(|s| {
                let borders = physics.submarine_borders(s)?;
                let size = borders.w.max(borders.h) as f32;
                Some((physics.submarine_world_position(s)?, size))
            })
            .collect();
        let people: Vec<[f32; 2]> = sim
            .character_ids()
            .into_iter()
            .filter(|&c| sim.character_health(c).is_some_and(|h| !h.dead))
            .filter_map(|c| sim.npc_position(c))
            .collect();
        let Some(main) = physics.submarine_world_position(main_sub) else {
            return self.start;
        };
        let apart = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let own = self.size[0].max(self.size[1]).max(LANDING_SIZE);
        LANDING_DISTANCES
            .iter()
            .find_map(|&[from_subs, from_people]| {
                let free = |p: &&[f32; 2]| {
                    subs.iter()
                        .all(|&(s, size)| apart(**p, s) >= (own + size).max(from_subs))
                        && people.iter().all(|&c| apart(**p, c) >= from_people)
                };
                let worth = |p: &[f32; 2]| {
                    let near = 1.0 / apart(*p, main).max(1.0);
                    if p[0] > main[0] { near * BEHIND } else { near }
                };
                self.landings
                    .iter()
                    .filter(free)
                    .max_by(|a, b| worth(a).total_cmp(&worth(b)))
            })
            .copied()
            .unwrap_or(self.start)
    }
}

/// The places on the main path where something of this size has room.
fn landings(level: &Level, size: [f32; 2]) -> Vec<[f32; 2]> {
    let [w, h] = size.map(|s| s.max(LANDING_SIZE));
    level
        .positions_of_interest
        .iter()
        .filter(|p| p.position_type == PositionType::MainPath)
        .map(|p| [p.position.x as f32, p.position.y as f32])
        .filter(|p| {
            level.ruins.iter().all(|ruin| {
                let a = &ruin.area;
                let middle = [a.x + a.w / 2, a.y + a.h / 2].map(|v| v as f32);
                (middle[0] - p[0]).abs() >= (w + a.w as f32) / 2.0
                    && (middle[1] - p[1]).abs() >= (h + a.h as f32) / 2.0
            })
        })
        .filter(|p| {
            let at = Vec2::new(p[0], p[1]);
            level.too_close_cells(at, w.max(h)).is_empty()
        })
        .collect()
}

/// What a client knows about coming back.
#[derive(Debug, Default)]
pub struct ClientRespawn {
    /// The shuttle and where it waits (px).
    shuttle: Option<(usize, [f32; 2])>,
    /// The other team's shuttle.
    theirs: Option<(usize, [f32; 2])>,
    state: Option<TeamRespawn>,
    /// When the countdown of the state is over.
    at: f64,
    warned: Option<f64>,
    questions: u32,
}

/// What the player is told about it, with seconds left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RespawnNote {
    /// The round ends.
    RoundEnds(f64),
    /// The next ones come back.
    ComingIn(f64),
    /// Too few wait.
    Waiting {
        /// Who waits.
        dead: u16,
        /// How many have to.
        needed: u16,
    },
    /// The shuttle leaves.
    ShuttleLeaves(f64),
}

/// The last seconds before the shuttle leaves, of which everybody aboard is warned.
const WARNING: f64 = 20.0;
/// Seconds until they may be warned again.
const WARNING_PAUSE: f64 = 30.0;

/// The number of the second team.
const TEAM2: u8 = 2;

/// Puts a shuttle where the server has it: above the level while it waits.
fn follow_shuttle(sim: &mut Simulation, shuttle: Option<(usize, [f32; 2])>, phase: &RespawnPhase) {
    let Some((sub, home)) = shuttle else { return };
    match phase {
        RespawnPhase::Waiting { .. } => {
            sim.as_told(|sim| {
                sim.refurbish_submarine(sub);
                sim.place_submarine(sub, home);
            });
            sim.hold_submarine(sub, true);
        }
        RespawnPhase::Transporting { .. } => sim.hold_submarine(sub, false),
        RespawnPhase::Returning => {}
    }
}

impl ClientRespawn {
    /// The client of a round with this shuttle.
    #[must_use]
    pub fn new(round: &BuiltRound, shuttle: Option<usize>) -> Self {
        let place = |s| round.sim.physics().submarine_world_position(s);
        Self {
            shuttle: shuttle.and_then(|s| Some((s, place(s)?))),
            ..Self::default()
        }
    }

    /// The round has another team, with this shuttle.
    #[must_use]
    pub fn with_rivals(self, round: &BuiltRound, shuttle: Option<usize>) -> Self {
        Self {
            theirs: Self::new(round, shuttle).shuttle,
            ..self
        }
    }

    /// Takes what the server says of every team; `own`: the number of the player's. The first
    /// shuttle is that of team 1.
    pub fn take_all(&mut self, sim: &mut Simulation, own: u8, teams: &[TeamRespawn], now: f64) {
        for state in teams {
            let shuttle = if state.team == TEAM2 {
                self.theirs
            } else {
                self.shuttle
            };
            follow_shuttle(sim, shuttle, &state.phase);
            if state.team == own {
                self.remember(state, now);
            }
        }
    }

    /// How often the server has said that it waits for the player's answer to the question after death
    /// (`net-campaign.md` §14.5).
    #[must_use]
    pub fn questions(&self) -> u32 {
        self.questions
    }

    /// Whether the shuttle is about to leave: nobody can come back meanwhile.
    #[must_use]
    pub fn leaving(&self) -> bool {
        let state = self.state.as_ref().map(|s| &s.phase);
        matches!(
            state,
            Some(RespawnPhase::Transporting {
                countdown: true,
                ..
            })
        )
    }

    fn remember(&mut self, state: &TeamRespawn, now: f64) {
        self.at = now
            + match state.phase {
                RespawnPhase::Waiting { seconds, .. }
                | RespawnPhase::Transporting { seconds, .. } => f64::from(seconds),
                RespawnPhase::Returning => 0.0,
            };
        if let RespawnPhase::Waiting {
            decision_pending: true,
            bot_chosen: false,
            ..
        } = state.phase
        {
            self.questions += 1;
        }
        self.state = Some(state.clone());
    }

    /// What the player is told now. `round_ends`: seconds until the round is over, if it soon is.
    #[must_use]
    pub fn note(&self, round_ends: f64, now: f64) -> Option<RespawnNote> {
        let left = (self.at - now).max(0.0);
        let note = match self.state.as_ref().map(|s| &s.phase) {
            Some(RespawnPhase::Waiting {
                countdown: true, ..
            }) => Some(RespawnNote::ComingIn(left)),
            Some(&RespawnPhase::Waiting {
                pending, required, ..
            }) if pending > 0 => Some(RespawnNote::Waiting {
                dead: pending,
                needed: required,
            }),
            Some(RespawnPhase::Transporting {
                countdown: true, ..
            }) => return (left > 0.0).then_some(RespawnNote::ShuttleLeaves(left)),
            _ => None,
        };
        note.or((round_ends > 0.0).then_some(RespawnNote::RoundEnds(round_ends)))
    }

    /// Whether somebody aboard has to be warned now that the shuttle leaves.
    pub fn warns(&mut self, sim: &Simulation, own: Option<EntityId>, now: f64) -> bool {
        let leaving =
            matches!(self.note(0.0, now), Some(RespawnNote::ShuttleLeaves(t)) if t < WARNING);
        let mine = match &self.state {
            Some(s) if s.team == TEAM2 => self.theirs,
            _ => self.shuttle,
        };
        let aboard = own
            .and_then(|c| sim.character(c))
            .is_some_and(|(_, rd)| rd.sub.is_some() && rd.sub == mine.map(|s| s.0));
        let due = self.warned.is_none_or(|t| now - t > WARNING_PAUSE);
        if leaving && aboard && due {
            self.warned = Some(now);
        }
        leaving && aboard && due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: RespawnRules = RespawnRules {
        allowed: true,
        interval: 30.0,
        min_ratio: 0.5,
        transport_time: 180.0,
    };

    fn facts(round_time: f64, waiting: usize) -> Facts {
        Facts {
            round_time,
            players: 4,
            waiting,
            waiting_players: waiting,
            shuttle_empty: false,
            shuttle_inside: true,
        }
    }

    #[test]
    fn enough_have_to_wait_for_some_time() {
        let mut s = Schedule::new(RULES, false);
        // Nobody comes back while others are still loading.
        assert_eq!(s.step(&facts(10.0, 4), 10.0), None);
        assert_eq!(s.step(&facts(70.0, 1), 70.0), None);
        assert_eq!(s.step(&facts(80.0, 2), 80.0), None);
        assert!(s.take_news());
        let told = s.state(1, 80.0);
        let RespawnPhase::Waiting {
            pending,
            required,
            countdown,
            seconds,
            ..
        } = told.phase
        else {
            panic!("{told:?}");
        };
        assert_eq!((pending, required, countdown), (2, 2, true));
        assert!((seconds - 30.0).abs() < 1e-3);
        assert_eq!(s.step(&facts(109.0, 2), 109.0), None);
        assert!(!s.take_news());
        assert_eq!(s.step(&facts(110.5, 2), 110.5), Some(Task::Dispatch));
        // Without a shuttle it simply starts over.
        assert_eq!(s.step(&facts(111.0, 0), 111.0), None);
        assert_eq!(s.stage, Stage::Waiting);
    }

    #[test]
    fn a_countdown_goes_on_while_anybody_waits() {
        let mut s = Schedule::new(RULES, false);
        s.step(&facts(100.0, 2), 100.0);
        s.step(&facts(101.0, 1), 101.0);
        assert!(s.due.is_some());
        s.step(&facts(102.0, 0), 102.0);
        assert!(s.due.is_none());
    }

    #[test]
    fn the_shuttle_leaves_when_it_is_needed_again() {
        let mut s = Schedule::new(RULES, true);
        s.step(&facts(100.0, 2), 100.0);
        assert_eq!(s.step(&facts(131.0, 2), 131.0), Some(Task::Dispatch));
        // Nobody else waits: it has time.
        assert_eq!(s.step(&facts(900.0, 0), 900.0), None);
        assert!(!s.keeps_round());
        assert_eq!(s.step(&facts(901.0, 2), 901.0), None);
        assert_eq!(s.step(&facts(1080.0, 2), 1080.0), None);
        assert_eq!(s.step(&facts(1081.5, 2), 1081.5), Some(Task::SendHome));
        // It is taken away when it is out of the level.
        assert_eq!(s.step(&facts(1083.0, 2), 1083.0), Some(Task::SendHome));
        let out = Facts {
            shuttle_inside: false,
            ..facts(1085.0, 2)
        };
        assert_eq!(s.step(&out, 1085.0), Some(Task::TakeAway));
        assert_eq!(s.stage, Stage::Waiting);
    }

    #[test]
    fn an_empty_shuttle_leaves_at_once() {
        let mut s = Schedule::new(RULES, true);
        s.step(&facts(100.0, 2), 100.0);
        s.step(&facts(131.0, 2), 131.0);
        let empty = |t| Facts {
            shuttle_empty: true,
            ..facts(t, 0)
        };
        assert_eq!(s.step(&empty(140.0), 140.0), None);
        assert_eq!(s.step(&empty(141.5), 141.5), Some(Task::SendHome));
        // Whether or not it finds the way out.
        assert_eq!(s.step(&empty(172.0), 172.0), Some(Task::TakeAway));
    }

    #[test]
    fn a_client_is_told_what_matters_most() {
        let round = |phase| ClientRespawn {
            state: Some(TeamRespawn { team: 1, phase }),
            at: 130.0,
            ..ClientRespawn::default()
        };
        let waiting = |pending, countdown| {
            round(RespawnPhase::Waiting {
                pending,
                required: 2,
                decision_pending: false,
                bot_chosen: false,
                countdown,
                seconds: 0.0,
            })
        };
        let note = waiting(2, true).note(50.0, 100.0);
        assert_eq!(note, Some(RespawnNote::ComingIn(30.0)));
        let note = waiting(1, false).note(0.0, 100.0);
        assert_eq!(note, Some(RespawnNote::Waiting { dead: 1, needed: 2 }));
        let note = waiting(0, false).note(50.0, 100.0);
        assert_eq!(note, Some(RespawnNote::RoundEnds(50.0)));
        assert_eq!(waiting(0, false).note(0.0, 100.0), None);
        let there = |countdown| {
            round(RespawnPhase::Transporting {
                countdown,
                max_seconds: 180.0,
                seconds: 0.0,
            })
        };
        let note = there(true).note(0.0, 100.0);
        assert_eq!(note, Some(RespawnNote::ShuttleLeaves(30.0)));
        assert_eq!(there(false).note(0.0, 100.0), None);
        assert_eq!(there(true).note(0.0, 140.0), None);
    }

    #[test]
    fn it_can_stay_for_good() {
        let rules = RespawnRules {
            transport_time: 0.0,
            ..RULES
        };
        let mut s = Schedule::new(rules, true);
        s.step(&facts(100.0, 2), 100.0);
        s.step(&facts(131.0, 2), 131.0);
        assert!(s.keeps_round());
        assert_eq!(s.step(&facts(9000.0, 4), 9000.0), None);
    }
}
