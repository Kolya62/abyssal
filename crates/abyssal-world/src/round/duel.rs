// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the mode `pvp` adds to a lobby round: the second team's submarine and shuttle, or the
//! outpost both teams fight in.
//!
//! Rules: `docs/specs/net-pvp.md` §2.

use std::path::PathBuf;

use abyssal_content::jobs::Team;
use abyssal_content::missions::MissionPrefab;
use abyssal_content::outposts::OutpostContent;
use abyssal_sim::Simulation;
use abyssal_sim::outpost::OutpostChoice;
use abyssal_sim::sim::info::SpawnPoint;
use abyssal_sim::sim::pvp::Duel;

use super::level::RoundLevel;
use crate::level::{LevelType, Rival};
use crate::missions::combat;

/// The identifier of the mode.
pub const PVP: &str = "pvp";
/// The spawn points of the teams in an outpost: this and the team's name.
const TEAM_POINTS: &str = "deathmatch";

/// What a duel is built from beside the round's other data.
#[derive(Debug, Clone, PartialEq)]
pub struct DuelSetup {
    /// The second team's submarine file.
    pub enemy_sub: PathBuf,
    /// There are monsters (`PvPSpawnMonsters`).
    pub monsters: bool,
    /// There are wrecks (`PvPSpawnWrecks`).
    pub wrecks: bool,
    /// `PvPStunResist`.
    pub stun_resist: f32,
    /// People come back.
    pub respawning: bool,
    /// `WinScorePvP`.
    pub win_score: i32,
    /// `TrackOpponentInPvP`.
    pub track: bool,
    /// `SelectedOutpostName`.
    pub outpost: String,
}

/// The second team's part of a round.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rivals {
    /// Its submarine.
    pub sub: Option<usize>,
    /// Its respawn shuttle.
    pub shuttle: Option<usize>,
    /// Where it begins the round if not aboard.
    pub crew_points: Vec<SpawnPoint>,
}

/// The round is played without submarines.
pub(super) fn no_submarines<'a>(missions: impl IntoIterator<Item = &'a MissionPrefab>) -> bool {
    missions.into_iter().any(|p| !p.level.load_submarines)
}

/// How the second submarine takes its place.
pub(super) fn rival<'a>(
    sub: Option<usize>,
    missions: impl IntoIterator<Item = &'a MissionPrefab>,
) -> Option<Rival> {
    let mut combat = { missions.into_iter() }.filter_map(combat::Rules::of);
    let flip = combat.next().is_none_or(|c| c.flip_second_sub);
    sub.map(|sub| Rival { sub, flip })
}

/// The outposts the missions can be played in and the one the lobby wants.
pub(super) fn outpost_choice<'a>(
    setup: &DuelSetup,
    missions: impl IntoIterator<Item = &'a MissionPrefab>,
) -> OutpostChoice {
    OutpostChoice {
        tags: { missions.into_iter() }
            .map(|p| p.level.outpost_selection_tag.clone())
            .filter(|t| !t.is_empty())
            .collect(),
        selected: setup.outpost.clone(),
    }
}

/// Starts the duel in the simulation.
pub(super) fn begin(
    sim: &mut Simulation,
    setup: &DuelSetup,
    main: Option<usize>,
    second: Option<usize>,
) {
    sim.begin_duel(
        main,
        Duel {
            second_sub: second,
            monsters: setup.monsters,
            stun_resist: setup.stun_resist.clamp(0.0, 1.0),
            respawning: setup.respawning,
            win_score: setup.win_score,
            track: setup.track,
        },
    );
}

/// The spawn points of a team in the outpost: those marked for it, else all of them.
#[must_use]
pub fn team_points(sim: &Simulation, outpost: usize, team: Team) -> Vec<SpawnPoint> {
    let tag = format!("{TEAM_POINTS}{}", team.name());
    let all: Vec<SpawnPoint> = { sim.waypoints().iter() }
        .filter(|p| p.sub == outpost && p.human)
        .cloned()
        .collect();
    let own: Vec<SpawnPoint> = { all.iter() }
        .filter(|p| p.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)))
        .cloned()
        .collect();
    if own.is_empty() { all } else { own }
}

/// Where the two crews begin if they do not begin aboard (`ShouldSpawnCrewInsideOutpost`): in an
/// outpost level without submarines, or where the submarine is docked to an outpost made for that.
pub(super) fn crew_points<'a>(
    content: &OutpostContent,
    sim: &Simulation,
    level: &RoundLevel,
    missions: impl IntoIterator<Item = &'a MissionPrefab>,
    main: Option<usize>,
) -> [Vec<SpawnPoint>; 2] {
    let at_outpost = { level.level.as_ref() }.is_some_and(|l| l.level_type == LevelType::Outpost);
    let Some(outpost) = level.start_outpost.filter(|_| at_outpost) else {
        return Default::default();
    };
    let made_for_it = { level.start_outpost_record() }
        .and_then(|o| content.params_by_id(&o.params))
        .is_some_and(|p| p.spawn_crew_inside_outpost);
    let docked = |main: usize| sim.connected_submarines(outpost).contains(&main);
    let aboard = main.is_some_and(|main| !(made_for_it && docked(main)));
    let missions: Vec<&MissionPrefab> = missions.into_iter().collect();
    [Team::Team1, Team::Team2].map(|team| {
        let k = usize::from(team == Team::Team2);
        let forced = |p: &&MissionPrefab| p.level.force_team_spawn_inside_sub[k];
        if aboard || missions.iter().any(forced) {
            Vec::new()
        } else {
            team_points(sim, outpost, team)
        }
    })
}
