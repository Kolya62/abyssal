// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Achievements for the start and the end of a round, and for what a campaign remembers.
//!
//! Rules: `docs/specs/achievements.md` §3.1, §4, §5.1, §6.2.

use abyssal_content::jobs::Team;
use abyssal_formats::save::session::MetaValue;
use abyssal_sim::sim::feats::{Judge, Share, kilometres};
use abyssal_sim::{EntityId, Simulation};

use super::round_state::exit_input;
use crate::missions::Runtime;
use crate::round::RoundView;

/// A round begins: from now on feats are collected.
pub fn begin(round: &mut RoundView<'_>, judge: Judge) {
    round.sim.watch_feats(judge);
    let campaign = match judge {
        Judge::Alone { campaign } | Judge::Server { campaign, .. } => campaign,
    };
    if let Some(biome) = round.level.biome.as_ref().filter(|_| campaign) {
        let name = format!("discover{}", biome.replace(' ', ""));
        round.sim.tell_feat(&name, Share::Everybody);
    }
}

/// The round has ended, and its missions too. A second call does nothing.
pub fn end(round: &mut RoundView<'_>) {
    let Some(judge) = round.sim.end_feats() else {
        return;
    };
    let mut told: Vec<(String, Share)> = Vec::new();
    for m in &round.campaign.missions.list {
        let name = &m.mission.prefab.achievement;
        if name.is_empty() {
            continue;
        }
        if let Runtime::Combat(fight) = &m.runtime {
            if let Some(team) = fight.winner {
                let to = Share::These(round.sim.awake_players(team));
                let number = if team == Team::Team2 { 2 } else { 1 };
                told.push((format!("{name}{number}"), to.clone()));
                told.push((name.clone(), to));
            }
        } else if m.mission.completed {
            let to = match judge {
                Judge::Alone { .. } => Share::Everybody,
                Judge::Server { .. } => Share::WithCharacter,
            };
            told.push((name.clone(), to));
        }
    }
    for (name, to) in told {
        round.sim.tell_feat(&name, to);
    }
    if let Some(width) = arrived(round) {
        let main = round.info.main_sub;
        let outpost = round.level.end_outpost;
        round.sim.feats_on_arrival(main, outpost, width);
    }
}

/// The width of the level (px) if the crew's submarine is at the exit at its end.
fn arrived(round: &RoundView<'_>) -> Option<i32> {
    let level = round.level.level.as_ref()?;
    { exit_input(round).at_end_exit(round.info.main_sub) }.then_some(level.width)
}

/// How many kilometres a client has travelled with this character in a round that has just ended.
#[must_use]
pub fn travelled(round: &RoundView<'_>, me: EntityId) -> Option<f32> {
    let (main, outpost) = (round.info.main_sub, round.level.end_outpost);
    let width = arrived(round)?;
    { round.sim.has_travelled(me, main, outpost) }.then(|| kilometres(width))
}

/// Something is written into the campaign's memory.
pub fn remembered(sim: &mut Simulation, key: &str, value: &MetaValue) {
    if sim.watches_feats() {
        let name = format!("campaignmetadata_{key}_{}", value.text());
        sim.tell_feat(&name, Share::Everybody);
    }
}
