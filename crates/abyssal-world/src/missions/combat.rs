// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Two teams against each other: who has killed whom, the score, who wins.
//!
//! Rules: `docs/specs/net-pvp.md` §3.

use abyssal_content::jobs::Team;
use abyssal_content::missions::{MissionClass, MissionPrefab};
use abyssal_sim::sim::pvp::Fighter;
use abyssal_sim::{EntityId, Simulation};

use super::elements::{flag, int, text};
use super::place::{Place, unsynced_range};

/// The two teams that can win, in the order of their numbers.
pub const TEAMS: [Team; 2] = [Team::Team1, Team::Team2];
/// The team names of a mission that has none.
const TEAM_NAMES: [&str; 2] = ["missionteam1.pvpmission", "missionteam2.pvpmission"];
/// How often a held submarine brings a point (s).
const HOLD: f32 = 1.0;

/// When a team wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinCondition {
    /// Nobody of the other team can act any more.
    LastManStanding,
    /// It has enough points, which kills bring.
    KillCount,
    /// It has enough points, which holding a submarine brings.
    ControlSubmarine,
}

/// What the mission's element says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    /// When a team wins.
    pub win: WinCondition,
    /// What a kill is worth.
    pub points_per_kill: i32,
    /// People come back.
    pub respawning: bool,
    /// The second submarine is mirrored.
    pub flip_second_sub: bool,
    /// The type of the submarine that has to be held, if there is one.
    pub target: String,
}

impl Rules {
    /// The rules of a combat mission; `None` for any other.
    #[must_use]
    pub fn of(prefab: &MissionPrefab) -> Option<Self> {
        if prefab.class != Some(MissionClass::Combat) {
            return None;
        }
        let el = &prefab.element;
        let respawning = flag(el, "allowrespawning", false);
        let win = match text(el, "wincondition")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "lastmanstanding" => WinCondition::LastManStanding,
            "killcount" => WinCondition::KillCount,
            "controlsubmarine" => WinCondition::ControlSubmarine,
            _ if respawning => WinCondition::KillCount,
            _ => WinCondition::LastManStanding,
        };
        if respawning && win == WinCondition::LastManStanding {
            let id = &prefab.identifier;
            tracing::error!("mission {id}: nobody can be the last one if people come back");
        }
        let target = text(el, "targetsubmarinetype").trim();
        Some(Self {
            win,
            points_per_kill: int(el, "pointsperkill", 0),
            respawning,
            flip_second_sub: flag(el, "flipsecondsub", true),
            target: if target.eq_ignore_ascii_case("any") {
                String::new()
            } else {
                target.to_owned()
            },
        })
    }

    /// Points decide.
    #[must_use]
    pub fn has_score(&self) -> bool {
        self.win != WinCondition::LastManStanding || self.points_per_kill != 0
    }
}

/// Who somebody was when it happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Party {
    /// The client with this number.
    Client(u8),
    /// The bot whose info has this number.
    Bot(u16),
}

/// How often somebody has died and killed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    /// Who.
    pub who: Party,
    /// Their deaths.
    pub deaths: u32,
    /// Their kills.
    pub kills: u32,
}

/// What a client is told of a fight.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Standing {
    /// The points of both teams.
    pub scores: [i32; 2],
    /// Everybody who has died or killed.
    pub tallies: Vec<Tally>,
}

/// Where the enemy's submarine is said to be.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Rumour {
    at: [f32; 2],
    /// How long that is all one hears (s).
    left: f32,
}

// Matches original behaviour: how far off the mark is, by how far away the submarine is (px).
const FAR_AWAY: [f32; 2] = [15_000.0, 160_000.0];
const OFF_BY: [f32; 2] = [10_000.0, 40_000.0];
const OFF_AT_LEAST: f32 = 1000.0;
/// How long a mark stays where it is (s).
const RUMOUR: [f32; 2] = [10.0, 30.0];

/// A fight between two teams during a round.
#[derive(Debug, Clone, PartialEq)]
pub struct Combat {
    /// The rules.
    pub rules: Rules,
    /// The points that win (`WinScorePvP`).
    pub win_score: i32,
    /// How it stands.
    pub standing: Standing,
    /// The submarine that has to be held.
    pub target: Option<usize>,
    /// Who has won.
    pub winner: Option<Team>,
    /// The living at the last look.
    crews: [Vec<EntityId>; 2],
    held_for: f32,
    rumour: Option<Rumour>,
}

fn index(team: Team) -> Option<usize> {
    TEAMS.iter().position(|t| *t == team)
}

impl Combat {
    /// The mission begins. `None`: it is not of this class.
    #[must_use]
    pub fn start(prefab: &MissionPrefab, win_score: i32, place: &Place<'_>) -> Option<Self> {
        let rules = Rules::of(prefab)?;
        let target = { !rules.target.is_empty() }
            .then(|| place.first_of(&rules.target))
            .flatten();
        if target.is_none() && !rules.target.is_empty() {
            let id = &prefab.identifier;
            tracing::error!("mission {id}: there is no submarine \"{}\"", rules.target);
        }
        Some(Self {
            rules,
            win_score,
            standing: Standing::default(),
            target,
            winner: None,
            crews: Default::default(),
            held_for: 0.0,
            rumour: None,
        })
    }

    /// Roughly where the submarine of the other team is, for the sonar of the player.
    #[must_use]
    pub fn enemy_mark(&self) -> Option<[f32; 2]> {
        self.rumour.map(|r| r.at)
    }

    /// Lets the mark of the enemy's submarine follow it from time to time.
    pub fn look_for_enemy(&mut self, sim: &mut Simulation, dt: f32) {
        if let Some(r) = &mut self.rumour {
            r.left -= dt;
            if r.left > 0.0 {
                return;
            }
        }
        self.rumour = None;
        if !sim
            .duel()
            .is_some_and(|d| d.track && d.second_sub.is_some())
        {
            return;
        }
        let me = sim.controlled().and_then(|c| sim.character_info(c));
        let Some(own) = me.and_then(|i| index(i.team)) else {
            return;
        };
        let at = |sim: &Simulation, k: usize| {
            let sub = sim.home_submarine(TEAMS[k])?;
            sim.physics().submarine_world_position(sub)
        };
        let (Some(here), Some(there)) = (at(sim, own), at(sim, 1 - own)) else {
            return;
        };
        let distance = (here[0] - there[0]).hypot(here[1] - there[1]);
        let share = ((distance - FAR_AWAY[0]) / (FAR_AWAY[1] - FAR_AWAY[0])).clamp(0.0, 1.0);
        let most = OFF_BY[0] + (OFF_BY[1] - OFF_BY[0]) * share;
        let off = unsynced_range(sim, OFF_AT_LEAST, most);
        let angle = unsynced_range(sim, 0.0, std::f32::consts::TAU);
        self.rumour = Some(Rumour {
            at: [there[0] + off * angle.cos(), there[1] + off * angle.sin()],
            left: unsynced_range(sim, RUMOUR[0], RUMOUR[1]),
        });
    }

    /// One tick on the server; the new state. `clients`: who plays whom.
    pub fn update(
        &mut self,
        sim: &mut Simulation,
        state: i32,
        clients: &[(EntityId, u8)],
        dt: f32,
    ) -> i32 {
        for (team, points) in sim.take_scores() {
            self.add_score(team, points);
        }
        let living = sim.fighters();
        let party = |id: EntityId| {
            let client = { clients.iter() }.find(|(c, _)| *c == id);
            { client.map(|(_, n)| Party::Client(*n)) }
                .or_else(|| sim.info_number(id).map(Party::Bot))
        };
        for k in 0..2 {
            for dead in std::mem::take(&mut self.crews[k]) {
                // Who has been taken out of the round was not killed.
                if living.iter().all(|f| f.id != dead)
                    && sim.character_brief(dead).is_some_and(|b| !b.alive)
                {
                    self.killed(k, party(dead), sim.killer(dead).and_then(party));
                }
            }
        }
        for f in &living {
            if let Some(k) = index(f.team) {
                self.crews[k].push(f.id);
            }
        }
        sim.send_bots_to_fight(&living);
        if state == 0 {
            self.judge(&living, dt)
        } else {
            state
        }
    }

    /// Somebody of team `k` has died.
    fn killed(&mut self, k: usize, victim: Option<Party>, killer: Option<Party>) {
        if let Some(v) = victim {
            self.tally(v).deaths += 1;
        }
        if let Some(p) = killer {
            self.tally(p).kills += 1;
        }
        if self.rules.win == WinCondition::KillCount {
            self.standing.scores[1 - k] += self.rules.points_per_kill;
        }
    }

    fn tally(&mut self, who: Party) -> &mut Tally {
        let all = &mut self.standing.tallies;
        let i = all.iter().position(|t| t.who == who).unwrap_or_else(|| {
            all.push(Tally {
                who,
                deaths: 0,
                kills: 0,
            });
            all.len() - 1
        });
        &mut all[i]
    }

    /// An event gives points.
    pub fn add_score(&mut self, team: Team, points: i32) {
        if let Some(k) = index(team).filter(|_| self.rules.has_score()) {
            let score = &mut self.standing.scores[k];
            *score = score.saturating_add(points).clamp(0, self.win_score.max(0));
        }
    }

    /// Whether somebody has won; the new state.
    fn judge(&mut self, living: &[Fighter], dt: f32) -> i32 {
        let of = |team: Team| living.iter().filter(move |f| f.team == team);
        match self.rules.win {
            WinCondition::LastManStanding => {
                let lost = TEAMS.map(|t| !of(t).any(|f| f.able));
                match lost {
                    [true, true] => return 1,
                    [true, false] => return self.won(1),
                    [false, true] => return self.won(0),
                    [false, false] => {}
                }
            }
            WinCondition::KillCount => {}
            WinCondition::ControlSubmarine => {
                self.held_for += dt;
                if self.target.is_some() && self.held_for >= HOLD {
                    self.held_for = 0.0;
                    let there = TEAMS.map(|t| of(t).any(|f| f.sub == self.target));
                    for k in 0..2 {
                        if there[k] && !there[1 - k] {
                            self.standing.scores[k] += 1;
                        }
                    }
                }
            }
        }
        // Without points the winning score is never reached.
        let done = |s: i32| self.rules.has_score() && s >= self.win_score;
        match self.standing.scores.iter().position(|s| done(*s)) {
            Some(k) => self.won(k),
            None => 0,
        }
    }

    fn won(&mut self, k: usize) -> i32 {
        self.winner = Some(TEAMS[k]);
        k as i32 + 1
    }
}

/// The name of a team in a mission.
#[must_use]
pub fn team_name(t: &dyn Fn(&str) -> Option<String>, prefab: &MissionPrefab, team: Team) -> String {
    let Some(k) = index(team) else {
        return String::new();
    };
    let own = text(&prefab.element, ["teamname1", "teamname2"][k]);
    t(&format!("MissionTeam{}.{}", k + 1, prefab.text_identifier))
        .or_else(|| t(if own.is_empty() { TEAM_NAMES[k] } else { own }))
        .unwrap_or_else(|| format!("Team {}", k + 1))
}

/// The description for a player of `team`, or for somebody who has none yet; the places in it are
/// not filled in.
#[must_use]
pub fn description(
    t: &dyn Fn(&str) -> Option<String>,
    prefab: &MissionPrefab,
    team: Option<Team>,
    win_score: i32,
) -> String {
    let (key, own) = match team.and_then(index) {
        Some(0) => ("1", "description1"),
        Some(_) => ("2", "description2"),
        None => ("Neutral", "descriptionneutral"),
    };
    t(&format!(
        "MissionDescription{key}.{}",
        prefab.text_identifier
    ))
    .unwrap_or_else(|| text(&prefab.element, own).to_owned())
    .replace("[winscore]", &win_score.to_string())
}

/// What is said of the end: only if somebody has won and it is translated.
#[must_use]
pub fn success(
    t: &dyn Fn(&str) -> Option<String>,
    prefab: &MissionPrefab,
    winner: Option<Team>,
) -> Option<String> {
    let k = winner.and_then(index)?;
    let said = t(&format!("MissionSuccess.{}", prefab.text_identifier))?;
    let name = |k: usize| team_name(t, prefab, TEAMS[k]);
    Some(
        said.replace("[winner]", &name(k))
            .replace("[loser]", &name(1 - k)),
    )
}

#[cfg(test)]
#[path = "combat_tests.rs"]
mod tests;
