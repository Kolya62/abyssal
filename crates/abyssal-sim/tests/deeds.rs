// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a server learns of what its players do (`docs/specs/net-karma.md` §3).

mod weapon_support;

use abyssal_content::jobs::Team;
use abyssal_sim::sim::interaction::InteractionInput;
use abyssal_sim::sim::net::deeds::{Deed, What};
use abyssal_sim::{EntityId, Simulation};
use weapon_support::{TARGET_WALL, build, characters, held, walker};

/// Swings a club at whoever stands beside.
fn strike(sim: &mut Simulation, fighter: EntityId, target: EntityId) {
    let snap = sim.snapshot();
    let target = snap.characters.iter().find(|c| c.id == target);
    let torso = target.expect("the target").collider.position;
    for t in 0..80 {
        sim.set_character_cursor(fighter, Some(torso));
        let input = InteractionInput {
            aim: held(true),
            shoot: held(t >= 20),
            ..InteractionInput::default()
        };
        sim.set_interaction_input(fighter, input);
        sim.tick();
    }
}

#[test]
fn a_players_blow_is_told_and_a_bots_is_not() {
    let chars = characters();
    let mut sim = build("");
    let fighter = walker(&mut sim, &chars, -60.0, true);
    let dummy = walker(&mut sim, &chars, 0.0, false);
    let club = { sim.spawn_item_in_inventory(fighter, "club") }.expect("club");
    assert!(sim.equip_item(fighter, club));
    for _ in 0..70 {
        sim.tick();
    }
    sim.set_client_characters(vec![fighter]);
    // Nobody has asked yet.
    strike(&mut sim, fighter, dummy);
    assert_eq!(sim.take_deeds(), []);

    sim.watch_deeds(true);
    strike(&mut sim, fighter, dummy);
    let deeds = sim.take_deeds();
    let blow = |d: &Deed| match &d.what {
        What::Hurt(h) if d.by == fighter && h.target == dummy => Some(*h),
        _ => None,
    };
    let blow = deeds.iter().find_map(blow).expect("the blow");
    // The scene's dummy has the mind of a monster.
    assert!(blow.damage > 0.0 && blow.enemies, "{blow:?}");
    assert!(!blow.clown && !blow.aims);
    assert!(sim.take_deeds().is_empty(), "told once");
}

#[test]
fn a_wall_counts_only_on_the_own_teams_submarine() {
    let chars = characters();
    let mut sim = build("");
    let who = walker(&mut sim, &chars, -60.0, false);
    sim.set_client_characters(vec![who]);
    sim.watch_deeds(true);
    let strike = |sim: &mut Simulation, amount, who| {
        assert!(sim.damage_wall_section(TARGET_WALL, 0, amount, who));
    };
    // The scene's submarine is nobody's, and so is its crew at first.
    sim.set_character_team(who, Team::Team2);
    strike(&mut sim, 10.0, Some(who));
    assert!(sim.take_deeds().is_empty());
    sim.set_character_team(who, Team::None);
    strike(&mut sim, 10.0, Some(who));
    strike(&mut sim, -4.0, Some(who));
    // What nobody has done is nobody's deed.
    strike(&mut sim, 1.0, None);
    let deeds = sim.take_deeds();
    let walls: Vec<f32> = deeds
        .iter()
        .filter_map(|d| match d.what {
            What::Wall(damage) if d.by == who => Some(damage),
            _ => None,
        })
        .collect();
    assert_eq!(walls, [10.0, -4.0]);
}
