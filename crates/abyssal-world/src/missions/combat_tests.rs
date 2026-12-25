// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use super::*;

fn rules(win: WinCondition, points_per_kill: i32) -> Rules {
    Rules {
        win,
        points_per_kill,
        respawning: win != WinCondition::LastManStanding,
        flip_second_sub: true,
        target: String::new(),
    }
}

fn combat(rules: Rules) -> Combat {
    Combat {
        rules,
        win_score: 20,
        standing: Standing::default(),
        target: Some(3),
        winner: None,
        crews: Default::default(),
        held_for: 0.0,
        rumour: None,
    }
}

fn fighter(id: u16, team: Team, sub: usize, able: bool) -> Fighter {
    Fighter {
        id: EntityId(id),
        team,
        sub: Some(sub),
        able,
    }
}

#[test]
fn the_last_who_can_act_win() {
    let new = || combat(rules(WinCondition::LastManStanding, 0));
    let (a, b) = (
        |able| fighter(1, Team::Team1, 0, able),
        |able| fighter(2, Team::Team2, 1, able),
    );
    let mut c = new();
    assert_eq!(c.judge(&[a(true), b(true)], 0.1), 0);
    assert_eq!(c.judge(&[a(true), b(false)], 0.1), 1);
    assert_eq!(c.winner, Some(Team::Team1));
    let mut c = new();
    assert_eq!(c.judge(&[b(true)], 0.1), 2);
    assert_eq!(c.winner, Some(Team::Team2));
    let mut c = new();
    assert_eq!(c.judge(&[a(false), b(false)], 0.1), 1, "nobody is left");
    assert_eq!(c.winner, None);
}

#[test]
fn kills_bring_points_to_the_others() {
    let mut c = combat(rules(WinCondition::KillCount, 10));
    c.killed(0, Some(Party::Client(3)), Some(Party::Client(4)));
    assert_eq!(c.standing.scores, [0, 10]);
    assert_eq!(c.judge(&[], 0.1), 0);
    // Whoever kills their own helps the enemy.
    c.killed(0, Some(Party::Client(3)), Some(Party::Client(3)));
    assert_eq!(c.judge(&[], 0.1), 2);
    let of = |who| c.standing.tallies.iter().find(|t| t.who == who).unwrap();
    let three = of(Party::Client(3));
    assert_eq!((three.deaths, three.kills), (2, 1));
    assert_eq!(of(Party::Client(4)).kills, 1);
}

#[test]
fn a_submarine_is_held_by_one_team_alone() {
    let mut c = combat(rules(WinCondition::ControlSubmarine, 0));
    c.win_score = 2;
    let one = [
        fighter(1, Team::Team1, 3, false),
        fighter(2, Team::Team2, 1, true),
    ];
    let both = [
        fighter(1, Team::Team1, 3, true),
        fighter(2, Team::Team2, 3, true),
    ];
    assert_eq!(c.judge(&one, 0.5), 0);
    assert_eq!(c.standing.scores, [0, 0]);
    c.judge(&one, 0.5);
    assert_eq!(c.standing.scores, [1, 0], "whoever is there counts");
    c.judge(&both, 1.0);
    assert_eq!(c.standing.scores, [1, 0]);
    assert_eq!(c.judge(&one, 1.0), 1);
    assert_eq!(c.winner, Some(Team::Team1));
}

#[test]
fn events_change_the_score_within_its_bounds() {
    let mut c = combat(rules(WinCondition::KillCount, 10));
    c.add_score(Team::Team2, 50);
    assert_eq!(c.standing.scores, [0, 20]);
    c.add_score(Team::Team2, -30);
    assert_eq!(c.standing.scores, [0, 0]);
    c.add_score(Team::FriendlyNpc, 5);
    assert_eq!(c.standing.scores, [0, 0]);
    let mut c = combat(rules(WinCondition::LastManStanding, 0));
    c.add_score(Team::Team1, 5);
    assert_eq!(c.standing.scores, [0, 0], "nothing is counted here");
}
