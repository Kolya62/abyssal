// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The page of disembark perks in the lobby (`docs/specs/net-lobby-screen.md` §7.2).

use super::tests::Fixture;
use super::*;

/// Shows the page and says how its perks and covers look.
fn page(f: &mut Fixture) -> [NodeId; 3] {
    let tab = f.lobby.settings.perks().1;
    assert_eq!(f.click(tab), []);
    [1, 2, 3].map(|n| f.lobby.settings.perks().0.parts(n).0)
}

fn covers(f: &Fixture) -> [bool; 2] {
    let (_, _, covers) = f.lobby.settings.perks().0.parts(1);
    covers.map(|c| f.ui.is_visible(c))
}

#[test]
fn perks_are_chosen_for_the_own_team() {
    let mut f = Fixture::with(|d| {
        d.selected_mode = 2;
        d.perks = PerksView {
            chosen: [vec![3], vec![1, 2]],
            allowance: 5,
            may_choose: true,
            useless: false,
        };
    });
    let [kit, better_kit, gun] = page(&mut f);
    // Nobody can choose before they have a team: the teams are on top of the perks.
    assert_eq!(covers(&f), [false, true]);
    let teams = f.lobby.settings.perks().0.parts(1).1;
    assert_eq!(f.click(teams[1]), [LobbyAction::Team(Team::Team2)]);

    f.change(|d| d.me.team = Team::Team2);
    assert_eq!(covers(&f), [false, false]);
    let perks = |team, perks: &[u32]| {
        [LobbyAction::Perks {
            team,
            perks: perks.to_vec(),
        }]
    };
    assert_eq!(f.click(gun), perks(1, &[1, 2, 3]));
    f.change(|d| d.perks.chosen[1] = vec![1, 2, 3]);
    // What needs a perk goes with it.
    assert_eq!(f.click(kit), perks(1, &[3]));

    // The other team's, and nothing without the right.
    f.change(|d| d.me.team = Team::Team1);
    assert_eq!(f.click(better_kit), [], "it needs the first");
    assert_eq!(f.click(kit), perks(0, &[1, 3]));
    f.change(|d| d.perks.may_choose = false);
    assert_eq!(f.click(kit), []);
}

#[test]
fn without_a_submarine_there_is_nothing_to_choose() {
    let mut f = Fixture::with(|d| d.perks.useless = true);
    page(&mut f);
    assert_eq!(covers(&f), [true, false]);
}
