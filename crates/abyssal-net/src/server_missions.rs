// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The missions and scripted events of a server's round: what the clients are told at the start and
//! while the round runs, and what the players answer.
//!
//! Rules: `docs/specs/net-missions.md` §4–§8.

use abyssal_content::missions::MissionClass;
use abyssal_sim::sim::events::news::{Audience, EventNews};
use abyssal_world::campaign::SessionSignal;
use abyssal_world::missions::RoundMissions;
use abyssal_world::missions::served::{self, Judge, Outcome, OutpostLoss};
use abyssal_world::round::{BuiltRound, RoundContent, RoundView};

use crate::bitstream::BitWriter;
use crate::bridge::missions::{limb_healths, mission_update, starts};
use crate::bridge::people::team_number;
use crate::bridge::spawns::SubIds;
use crate::finalize_tail::{ActiveOrder, FinalizeTail};
use crate::mission_messages::{
    MissionData, MissionDetail, MissionShape, MissionStart, MissionUpdate,
};
use crate::round_messages::MissionResult;

/// The missions of a server's round.
#[derive(Debug, Default)]
pub struct ServerMissions {
    names: Vec<String>,
    classes: Vec<Option<MissionClass>>,
    /// What they brought, as it was at the start: whoever comes later gets the events since.
    starts: Vec<(MissionShape, MissionStart)>,
    told: Vec<MissionUpdate>,
    judge: Judge,
    /// How they ended.
    results: Vec<MissionResult>,
    /// The team that has won, as a number.
    winner: u8,
    updates: Vec<MissionUpdate>,
    events: Vec<(Audience, EventNews)>,
}

impl ServerMissions {
    /// The missions of a round that has just been built.
    #[must_use]
    pub fn new(content: &RoundContent, round: &BuiltRound) -> Self {
        let subs = SubIds(
            { round.records.submarines.iter() }
                .map(|s| s.id.0)
                .collect(),
        );
        let missions = &round.campaign.missions;
        let prefabs = || missions.list.iter().map(|m| &m.mission.prefab);
        Self {
            names: prefabs().map(|p| p.identifier.clone()).collect(),
            classes: prefabs().map(|p| p.class).collect(),
            starts: starts(&round.sim, content, &subs, missions),
            told: updates(missions),
            judge: Judge::default(),
            results: Vec::new(),
            winner: 0,
            updates: Vec::new(),
            events: Vec::new(),
        }
    }

    /// The missions' identifiers.
    #[must_use]
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// The end of the finalize message for somebody who joins now.
    #[must_use]
    pub fn tail(
        &self,
        content: &RoundContent,
        orders: &[ActiveOrder],
        apply_perks: bool,
    ) -> Vec<u8> {
        let limbs = limb_healths(content);
        let mut w = BitWriter::new();
        for ((shape, start), now) in self.starts.iter().zip(&self.told) {
            let mut start = start.clone();
            start.state = now.state;
            if let (MissionData::Scan { spots, .. }, MissionDetail::Scan(done)) =
                (&mut start.data, &now.detail)
            {
                spots.clone_from(done);
            }
            if let Err(e) = start.write(*shape, &limbs, &mut w) {
                tracing::error!("the data of a mission cannot be written: {e}");
            }
        }
        FinalizeTail::write_end(orders, apply_perks, &mut w);
        w.finish()
    }

    /// Call right after every tick. True when the missions end the round.
    pub fn after_tick(
        &mut self,
        round: &mut RoundView<'_>,
        content: &RoundContent,
        dt: f32,
    ) -> bool {
        let over = served::update(round, content, &mut self.judge, dt);
        self.gather_news(round);
        over
    }

    /// The same in a round of the campaign, with all that goes on in one. Returns whether the round
    /// is to lead on to another level.
    pub fn after_campaign_tick(
        &mut self,
        round: &mut RoundView<'_>,
        content: &RoundContent,
        dt: f32,
    ) -> SessionSignal {
        let signal = served::campaign(round, content, dt);
        self.gather_news(round);
        signal
    }

    fn gather_news(&mut self, round: &mut RoundView<'_>) {
        let now = updates(&round.campaign.missions);
        for (told, now) in self.told.iter_mut().zip(now) {
            if *told != now {
                self.updates.push(now.clone());
                *told = now;
            }
        }
        self.events.append(&mut round.sim.take_event_news());
        // What a player of this machine would see: there is none.
        round.sim.take_event_ui();
    }

    /// How the missions of a round ended that has been ended already.
    pub fn ended(&mut self, missions: &RoundMissions) {
        let outcomes = served::outcomes(missions, OutpostLoss::None);
        self.results = results(outcomes);
    }

    /// Ends the missions.
    pub fn end(&mut self, round: &mut RoundView<'_>, content: &RoundContent) {
        self.results = results(served::end(round, content, &self.judge));
        let fight = round.campaign.missions.combat();
        self.winner = { fight.and_then(|(_, c)| c.winner) }.map_or(0, team_number);
    }

    /// How the missions ended.
    #[must_use]
    pub fn results(&self) -> &[MissionResult] {
        &self.results
    }

    /// The number of the team that has won (0: none).
    #[must_use]
    pub fn winner(&self) -> u8 {
        self.winner
    }

    /// Whether the round has missions.
    #[must_use]
    pub fn any(&self) -> bool {
        !self.classes.is_empty()
    }

    /// Takes what the clients have to be told of the missions.
    pub fn take_updates(&mut self) -> Vec<MissionUpdate> {
        std::mem::take(&mut self.updates)
    }

    /// Takes what the players have to be told of the events.
    pub fn take_events(&mut self) -> Vec<(Audience, EventNews)> {
        std::mem::take(&mut self.events)
    }
}

fn results(outcomes: Vec<Outcome>) -> Vec<MissionResult> {
    { outcomes.into_iter() }
        .map(|o| MissionResult {
            completed: o.completed,
            failed: o.failed,
            outpost_destroyed_reason: o.loss as u8,
        })
        .collect()
}

fn updates(missions: &RoundMissions) -> Vec<MissionUpdate> {
    { missions.list.iter().enumerate() }
        .map(|(i, m)| mission_update(i, m))
        .collect()
}
