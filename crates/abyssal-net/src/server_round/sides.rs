// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The teams of a server's round: how their crews begin and come back.
//!
//! Rules: `docs/specs/net-round-start.md` §8, `docs/specs/net-respawn.md`, `docs/specs/net-pvp.md`
//! §2, §4.

use std::sync::Arc;

use abyssal_content::jobs::Team;
use abyssal_sim::sim::info::SpawnPoint;
use abyssal_sim::{EntityId, Simulation};

use super::{NewCrew, Relief, ServerRound};
use crate::bridge::people::team_number;
use crate::map_events::RespawnEvent;
use crate::respawn::{Facts, Schedule, Shuttle, Task};
use crate::server_crew::{Berth, Player, spawn_crew};
use crate::server_watch::Key;

/// One team of a round.
#[derive(Debug)]
pub struct Side {
    /// Which it is.
    pub team: Team,
    /// Its submarine; none: it lives in an outpost.
    pub home: Option<usize>,
    /// Where its people appear: its submarine or that outpost.
    pub place: usize,
    /// The spawn points they begin at instead, if there are any.
    pub points: Vec<SpawnPoint>,
    /// Those for whoever comes later, if not aboard.
    pub later: Vec<SpawnPoint>,
    /// When they come back.
    pub respawn: Schedule,
    /// With what, if not at home.
    pub shuttle: Option<Shuttle>,
}

impl ServerRound {
    /// The team a character plays in.
    fn plays_in(&self, sim: &Simulation, character: EntityId, team: Team) -> bool {
        // With one team everybody is in it.
        self.sides.len() < 2
            || sim
                .character_info(character)
                .is_some_and(|i| i.team == team)
    }

    fn of_team<'a>(&self, players: &'a [(u8, Player)], team: Team) -> Vec<&'a (u8, Player)> {
        { players.iter() }
            .filter(|(_, p)| self.sides.len() < 2 || p.team == team)
            .collect()
    }

    /// Gives the players of the round their characters. `players` are session numbers with what
    /// the player wants; spectators are not among them. `bots`: how many every team gets.
    pub fn spawn_players(
        &mut self,
        sim: &mut Simulation,
        players: &[(u8, Player)],
        bots: [usize; 2],
    ) -> NewCrew {
        let content = Arc::clone(&self.content);
        let mut new = NewCrew::default();
        for (k, &bots) in bots.iter().enumerate().take(self.sides.len()) {
            let team = self.sides[k].team;
            let own: Vec<(u8, Player)> =
                { self.of_team(players, team).into_iter().cloned() }.collect();
            let wishes: Vec<Player> = own.iter().map(|(_, p)| p.clone()).collect();
            let side = &mut self.sides[k];
            let points = std::mem::take(&mut side.points);
            let berth = Berth {
                team,
                home: side.home,
                sub: side.place,
                points: &points,
            };
            let crew = spawn_crew(sim, &content, berth, &[], &wishes, bots, &mut self.rng);
            let more = self.receive_crew(sim, &own, crew);
            new.players.extend(more.players);
            new.bots.extend(more.bots);
        }
        new
    }

    /// Who has no living character comes back once enough of their team wait
    /// (`docs/specs/net-respawn.md`).
    pub(super) fn respawn(
        &mut self,
        sim: &mut Simulation,
        now: f64,
        players: &[(u8, Player)],
    ) -> Vec<Relief> {
        let mut all = Vec::new();
        for k in 0..self.sides.len() {
            all.extend(self.respawn_side(k, sim, now, players));
        }
        let states = { self.sides.iter() }
            .map(|s| s.respawn.state(team_number(s.team), now))
            .collect();
        self.watch.set_respawn(RespawnEvent {
            own_team: team_number(Team::Team1),
            teams: states,
        });
        // Every team's news go to both.
        let mut news = false;
        for side in &mut self.sides {
            news |= side.respawn.take_news();
        }
        if news {
            let duration = self.duration();
            self.events.create(Key::Respawn, now, duration, true);
        }
        all
    }

    fn respawn_side(
        &mut self,
        k: usize,
        sim: &mut Simulation,
        now: f64,
        players: &[(u8, Player)],
    ) -> Option<Relief> {
        let alive = |c: Option<EntityId>| {
            c.and_then(|c| sim.character_health(c))
                .is_some_and(|h| !h.dead)
        };
        let team = self.sides[k].team;
        let mut inside = self.of_team(players, team);
        inside.retain(|(id, _)| {
            let peer = self.peers.get(id);
            peer.is_some_and(|p| p.in_round && !p.spectator)
        });
        let waiting: Vec<(u8, Player)> = inside
            .iter()
            .filter(|(id, _)| {
                let peer = self.peers.get(id);
                peer.is_some_and(|p| !alive(p.character) && !p.events.catching_up())
            })
            .filter(|(_, player)| !player.waits)
            .map(|p| (*p).clone())
            .collect();
        // The crew list of a campaign says who belongs to the crew: nobody replaces them.
        let bots: Vec<EntityId> = { self.bots.iter().copied() }
            .filter(|&b| !self.campaign && !alive(Some(b)) && self.plays_in(sim, b, team))
            .collect();
        let round_time = self.duration();
        let side = &mut self.sides[k];
        let shuttle = side.shuttle.as_ref();
        let facts = Facts {
            round_time,
            players: inside.len(),
            waiting: waiting.len() + bots.len(),
            waiting_players: waiting.len(),
            shuttle_empty: shuttle.is_some_and(|s| sim.submarine_deserted(s.sub())),
            shuttle_inside: shuttle.is_some_and(|s| s.inside(sim)),
        };
        match (side.respawn.step(&facts, now), &mut side.shuttle) {
            (Some(Task::Dispatch), _) => {
                return Some(Relief {
                    team,
                    waiting,
                    bots,
                });
            }
            (Some(Task::SendHome), Some(s)) => sim.send_submarine_home(s.sub()),
            (Some(Task::TakeAway), Some(s)) => s.take_away(sim),
            _ => {}
        }
        None
    }

    /// The jobs of the crew members of a team who are alive.
    fn living_jobs(&self, sim: &Simulation, team: Team) -> Vec<String> {
        let players = self.peers.values().filter_map(|p| p.character);
        players
            .chain(self.bots.iter().copied())
            .filter(|&c| sim.character_health(c).is_some_and(|h| !h.dead))
            .filter(|&c| self.plays_in(sim, c, team))
            .filter_map(|c| {
                let job = sim.character_info(c)?.job.as_ref()?;
                Some(job.identifier().to_owned())
            })
            .collect()
    }

    /// Puts everybody who waits into the shuttle of their team, or where they live if there is
    /// none.
    pub fn dispatch(&mut self, sim: &mut Simulation, relief: &Relief) -> NewCrew {
        let Relief {
            team,
            waiting: players,
            bots,
        } = relief;
        let Some(k) = self.sides.iter().position(|s| s.team == *team) else {
            return NewCrew::default();
        };
        // What is left of them goes; their things stay behind. The clients have to hear of those before
        // the bodies go, whose ids others get at once.
        let old = players.iter().filter_map(|(id, _)| self.character(*id));
        let bodies: Vec<EntityId> = old.chain(bots.iter().copied()).collect();
        for &body in &bodies {
            sim.pack_body(body);
        }
        if !bodies.is_empty() {
            self.tell(sim, self.now);
        }
        for body in bodies {
            sim.remove_character(body);
        }
        self.bots.retain(|b| !bots.contains(b));
        let content = Arc::clone(&self.content);
        let taken = self.living_jobs(sim, *team);
        let mut new = NewCrew::default();

        // Who has not played in this round of the campaign yet begins like the others did.
        let (aboard, returning): (Vec<_>, Vec<_>) =
            players.iter().cloned().partition(|(_, p)| p.aboard);
        let side = &mut self.sides[k];
        let (home, near) = (side.home, side.home.unwrap_or(side.place));
        let berth = |sub, points| Berth {
            team: *team,
            home,
            sub,
            points,
        };
        if !aboard.is_empty() {
            let wishes: Vec<Player> = aboard.iter().map(|(_, p)| p.clone()).collect();
            let berth = berth(near, &[]);
            let crew = spawn_crew(sim, &content, berth, &taken, &wishes, 0, &mut self.rng);
            new = self.receive_crew(sim, &aboard, crew);
        }
        if returning.is_empty() && bots.is_empty() {
            return new;
        }
        let side = &mut self.sides[k];
        let mut shuttle = side.shuttle.take();
        if let Some(s) = &mut shuttle {
            s.take_away(sim);
            s.bring(sim, near);
        }
        let points = side.later.clone();
        let wishes: Vec<Player> = returning.iter().map(|(_, p)| p.clone()).collect();
        let berth = berth(shuttle.as_ref().map_or(near, Shuttle::sub), &points);
        let bots = bots.len();
        let crew = spawn_crew(sim, &content, berth, &taken, &wishes, bots, &mut self.rng);
        if let Some(s) = &mut shuttle {
            let passengers: Vec<EntityId> = crew.iter().flatten().map(|a| a.id).collect();
            s.load(sim, &passengers, near, !self.campaign);
        }
        self.sides[k].shuttle = shuttle;
        let more = self.receive_crew(sim, &returning, crew);
        new.players.extend(more.players);
        new.bots.extend(more.bots);
        new
    }
}
