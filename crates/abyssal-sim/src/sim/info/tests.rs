// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Unit tests of `character-info.md` §7.1 (spawn points) and §9.3 (the ID
//! card access rule).

use abyssal_content::jobs::Team;
use abyssal_core::random::GameRng;

use super::SubInfo;
use super::crew::{SpawnPoint, select_crew_points};
use super::idcard::{IdCard, access_rule};
use crate::EntityId;

/// A stream returning fixed doubles (then 0) and counting draws.
struct Fixed(Vec<f64>, usize);

impl GameRng for Fixed {
    fn next_double(&mut self) -> f64 {
        let v = self.0.get(self.1).copied().unwrap_or(0.0);
        self.1 += 1;
        v
    }
    fn next_below(&mut self, max: i32) -> i32 {
        (self.next_double() * f64::from(max)) as i32
    }
}

fn point(id: u16, human: bool, job: Option<&str>) -> SpawnPoint {
    SpawnPoint {
        id: EntityId(id),
        sub: 0,
        local: [f32::from(id), 0.0],
        human,
        job: job.map(str::to_owned),
        id_card_tags: Vec::new(),
        id_card_desc: String::new(),
        tags: Vec::new(),
    }
}

fn jobs(list: &[&str]) -> Vec<Option<String>> {
    list.iter().map(|j| Some((*j).to_owned())).collect()
}

fn known(p: &SpawnPoint) -> Option<String> {
    p.job.clone().filter(|j| j != "unknown")
}

#[test]
fn unique_job_points_are_taken_first() {
    // Humpback-like: captain, engineer ×2, mechanic, plus job-less points
    // and a path waypoint.
    let points = vec![
        point(1, false, None),
        point(2, true, Some("captain")),
        point(3, true, Some("engineer")),
        point(4, true, Some("engineer")),
        point(5, true, Some("mechanic")),
        point(6, true, None),
    ];
    let mut unsynced = Fixed(vec![0.3, 0.7, 0.1, 0.9, 0.5], 0);
    let mut synced = Fixed(Vec::new(), 0);
    let crew = jobs(&["captain", "engineer", "mechanic"]);
    let chosen = select_crew_points(&points, &crew, &known, &mut unsynced, &mut synced);
    assert_eq!(unsynced.1, points.len() - 1, "shuffle: count − 1 draws");
    assert_eq!(synced.1, 0, "no fallback draws");
    let ids: Vec<u16> = chosen.iter().map(|c| points[c.unwrap()].id.0).collect();
    assert_eq!(ids[0], 2);
    assert!(ids[1] == 3 || ids[1] == 4);
    assert_eq!(ids[2], 5);
}

#[test]
fn duplicate_jobs_share_and_fallbacks_draw_synced() {
    let points = vec![
        point(1, true, Some("captain")),
        point(2, true, None),
        point(3, true, Some("unknown")),
    ];
    let crew = jobs(&["captain", "captain", "cook"]);
    let mut unsynced = Fixed(vec![0.0; 2], 0);
    let mut synced = Fixed(vec![0.99, 0.0], 0);
    let chosen = select_crew_points(&points, &crew, &known, &mut unsynced, &mut synced);
    // Second captain: the captain point again (no draw); the cook: one of
    // the job-less points (the unknown job counts as none), one draw.
    assert_eq!(points[chosen[0].unwrap()].id.0, 1);
    assert_eq!(points[chosen[1].unwrap()].id.0, 1);
    let cook = points[chosen[2].unwrap()].id.0;
    assert!(cook == 2 || cook == 3);
    assert_eq!(synced.1, 1);
}

#[test]
fn other_jobs_points_and_no_human_points() {
    // Only job points of other jobs: a random human point (synced draw).
    let points = vec![point(1, false, None), point(2, true, Some("captain"))];
    let mut synced = Fixed(Vec::new(), 0);
    let chosen = select_crew_points(
        &points,
        &jobs(&["cook"]),
        &known,
        &mut Fixed(Vec::new(), 0),
        &mut synced,
    );
    assert_eq!(chosen, [Some(1)]);
    assert_eq!(synced.1, 1);
    // No human points: the first waypoint.
    let points = vec![point(7, false, None), point(8, false, None)];
    let chosen = select_crew_points(
        &points,
        &jobs(&["cook"]),
        &known,
        &mut Fixed(Vec::new(), 0),
        &mut Fixed(Vec::new(), 0),
    );
    assert_eq!(chosen, [Some(0)]);
    // No waypoints at all.
    let chosen = select_crew_points(
        &[],
        &jobs(&["cook"]),
        &known,
        &mut Fixed(Vec::new(), 0),
        &mut Fixed(Vec::new(), 0),
    );
    assert_eq!(chosen, [None]);
}

fn sub(team: Team) -> SubInfo {
    SubInfo {
        team,
        outpost: false,
        respawn_shuttle: false,
        specific_id: 42,
        require_specific_cards: false,
        parent: None,
    }
}

fn card(team: Team, specific: i32, restrict: bool) -> IdCard {
    IdCard {
        team,
        submarine_specific_id: specific,
        restrict_to_specific_submarine: restrict,
        ..IdCard::default()
    }
}

#[test]
fn access_rule_truth_table() {
    let generic = ["idcard".to_owned()];
    let captain = ["id_captain".to_owned()];
    let own = sub(Team::Team1);
    // Own team, any rule.
    assert!(access_rule(
        &own,
        &card(Team::Team1, 0, true),
        &captain,
        false
    ));
    // No team on the card: passes.
    assert!(access_rule(
        &own,
        &card(Team::None, 0, true),
        &captain,
        false
    ));
    // Other team: denied for a specific rule, allowed for the generic one.
    assert!(!access_rule(
        &own,
        &card(Team::Team2, 0, true),
        &captain,
        false
    ));
    assert!(access_rule(
        &own,
        &card(Team::Team2, 0, true),
        &generic,
        false
    ));
    let identity = ["identitycard".to_owned(), "idcard".to_owned()];
    assert!(access_rule(
        &own,
        &card(Team::Team2, 0, true),
        &identity,
        false
    ));
    // PvP: denied only on team subs.
    assert!(!access_rule(
        &own,
        &card(Team::Team2, 0, true),
        &captain,
        true
    ));
    assert!(access_rule(
        &sub(Team::None),
        &card(Team::Team2, 0, true),
        &captain,
        true
    ));
    assert!(access_rule(
        &sub(Team::FriendlyNpc),
        &card(Team::Team2, 0, true),
        &captain,
        true
    ));
    // Outpost dwellers on a player outpost.
    let mut outpost = sub(Team::Team1);
    outpost.outpost = true;
    assert!(access_rule(
        &outpost,
        &card(Team::FriendlyNpc, 0, true),
        &captain,
        false
    ));
    assert!(!access_rule(
        &own,
        &card(Team::FriendlyNpc, 0, true),
        &captain,
        false
    ));
    // Submarine-specific cards.
    assert!(!access_rule(
        &own,
        &card(Team::Team1, 7, true),
        &generic,
        false
    ));
    assert!(access_rule(
        &own,
        &card(Team::Team1, 42, true),
        &generic,
        false
    ));
    assert!(access_rule(
        &own,
        &card(Team::Team1, 7, false),
        &generic,
        false
    ));
    let mut strict = sub(Team::Team1);
    strict.require_specific_cards = true;
    assert!(!access_rule(
        &strict,
        &card(Team::Team1, 0, true),
        &generic,
        false
    ));
    assert!(!access_rule(
        &strict,
        &card(Team::Team1, 7, false),
        &generic,
        false
    ));
    assert!(access_rule(
        &strict,
        &card(Team::Team1, 42, true),
        &generic,
        false
    ));
    // Respawn shuttles let every card pass.
    let mut shuttle = strict.clone();
    shuttle.respawn_shuttle = true;
    assert!(access_rule(
        &shuttle,
        &card(Team::Team2, 7, true),
        &captain,
        false
    ));
}
