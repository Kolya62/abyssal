// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A campaign in one process: two clients and a late one begin it on an Abyssal server, travel from
//! place to place and come back to it after leaving. Needs the game install (`ABYSSAL_GAME_DIR`).
//!
//! Rules: `docs/specs/net-campaign.md` §13, §14.

#![allow(clippy::print_stderr)] // What a failed comparison looks like.

mod campaign_table;

use std::sync::Arc;

use abyssal_formats::save::session::CampaignKind;
use abyssal_net::client_session::ServerCommand;
use abyssal_sim::EntityId;
use abyssal_world::campaign::{TransitionKind, leave};
use abyssal_world::round::BuiltRound;
use abyssal_world::session::GameSession;
use campaign_table::Table;

/// Brings the submarine to the end of the level and one of the crew into the outpost there.
fn arrive(round: &mut BuiltRound, who: EntityId) {
    let exit = round.level.level.as_ref().expect("a level").end_exit;
    // The exit is the outpost's centre: stop below it.
    let below = [exit.x as f32, exit.y as f32 - 3000.0];
    let (main, sim) = (round.info.main_sub, &mut round.sim);
    sim.place_submarine(main, below);
    let end = round.level.end_outpost.expect("an outpost at the end");
    let points: Vec<[f32; 2]> = { sim.waypoints().iter().filter(|w| w.sub == end) }
        .map(|w| sim.spawn_point_position(w))
        .collect();
    let inside = points.into_iter().any(|at| {
        sim.teleport_character(who, at);
        sim.tick();
        { sim.character_brief(who) }.is_some_and(|b| b.sub == Some(end))
    });
    assert!(inside, "somebody is in the outpost");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_group_travels_through_a_campaign() {
    let mut t = Table::new("trip");
    t.join("Ann", true, "captain");
    t.join("Ben", false, "engineer");
    t.begin();
    assert!(t.server().round.level.start_outpost.is_some());
    assert!(t.server().shuttle.is_none(), "no shuttle in an outpost");
    t.assert_same_items(0);
    let (ann, ben) = (t.person(0), t.person(1));
    eprintln!("{ann:?}\n{ben:?}");
    for g in &t.guests {
        let own = g.session.campaign().expect("a campaign").own_character();
        assert_eq!(own.map(|c| &c.name), Some(&g.session.choices().name));
    }
    assert_eq!(ann.1.as_deref(), Some("captain"));
    assert_eq!(ben.1.as_deref(), Some("engineer"));
    let campaign = t.game().campaign().expect("a campaign");
    assert_eq!(campaign.kind, CampaignKind::MultiPlayer);
    assert!(campaign.crew.has_bots);
    assert_eq!(campaign.crew.characters.len(), 1, "the lobby's bot");
    let bot = campaign.crew.characters[0].name.clone();
    let records = |t: &Table| t.game().players.as_ref().map(|p| p.records.len());
    assert_eq!(records(&t), Some(2));
    // It was saved with the bot; the clients got that save during the round.
    t.run(3.0);
    let saved = t.server.campaign().expect("a campaign").save_number();
    assert_eq!(saved, 2);
    for g in &t.guests {
        assert!(g.session.campaign().expect("a campaign").is_current());
        assert_eq!(g.saves, 2);
    }

    // The captain chooses the way; everybody sees it. The engineer may not.
    let here = t.game().map.current_location.expect("a place");
    let road = t.game().map.locations[here].connections[0];
    let there = t.game().map.connections[road].other(here);
    let content = Arc::clone(&t.content);
    for (k, expected) in [(1, None), (0, Some(there))] {
        let built = t.guests[k].round.as_mut().expect("a round");
        leave::choose_destination(&mut built.round.view(), &content, Some(there));
        t.run(1.5);
        assert_eq!(t.game().map.selected_location, expected, "player {k}");
        for g in &t.guests {
            assert_eq!(g.game().map.selected_location, expected);
        }
    }

    // They cast off. The campaign is saved, and the next round follows by itself.
    let cast_off = ServerCommand::StartRound {
        continue_campaign: false,
    };
    t.command(1, &cast_off);
    t.run(1.0);
    assert!(t.round.is_some(), "the engineer may not do that either");
    t.command(0, &cast_off);
    t.until("the end of the first round", 5.0, |t| {
        t.guests.iter().all(|g| g.ends.len() == 1)
    });
    let end = &t.guests[1].ends[0];
    assert_eq!(end.transition, TransitionKind::Leave.number());
    assert!(end.saved);
    t.all_in_round("the second round");
    t.run(2.0);
    assert!(t.server().shuttle.is_some());
    t.assert_same_items(0);
    let level = t.game().round_level.as_ref().expect("a level");
    assert!(matches!(
        level.level_type,
        abyssal_world::map::LevelType::LocationConnection
    ));
    assert_eq!((t.person(0), t.person(1)), (ann.clone(), ben.clone()));
    let campaign = t.game().campaign().expect("a campaign");
    let crew: Vec<_> = campaign.crew.characters.iter().map(|c| &c.name).collect();
    assert_eq!(crew, [&bot]);

    // Somebody else joins on the way and comes aboard after the first minute.
    t.join("Cy", false, "mechanic");
    t.until("the third in the lobby", 10.0, |t| {
        let session = &t.guests[2].session;
        session.campaign().is_some_and(|c| c.is_current())
    });
    t.guests[2].session.join_round();
    t.until("the third in the round", 90.0, |t| {
        t.guests[2].own().is_some()
    });
    t.run(2.0);
    t.assert_same_items(0);
    let cy = t.person(2);
    eprintln!("{cy:?}");
    assert_eq!(cy.1.as_deref(), Some("mechanic"));
    assert_eq!(records(&t), Some(3));

    // They arrive.
    let ends: Vec<usize> = t.guests.iter().map(|g| g.ends.len()).collect();
    let captain = t.guests[0].own().expect("a character");
    arrive(&mut t.round.as_mut().expect("a round").round, captain);
    t.command(0, &cast_off);
    t.until("the end of the second round", 5.0, |t| {
        { t.guests.iter().zip(&ends) }.all(|(g, n)| g.ends.len() > *n)
    });
    let end = t.guests[2].ends.last().expect("an end");
    assert_eq!(end.transition, TransitionKind::Next.number());
    assert!(end.saved);
    t.all_in_round("the third round");
    t.run(1.0);
    assert_eq!(t.game().map.current_location, Some(there));
    let crew = (t.person(0), t.person(1), t.person(2));
    assert_eq!(crew, (ann.clone(), ben.clone(), cy.clone()));

    // Giving up: nothing of this round counts, and the campaign goes on from the save.
    let ends = t.guests[0].ends.len();
    let end = ServerCommand::EndRound {
        save: false,
        quit_campaign: false,
    };
    t.command(0, &end);
    t.until("the lobby", 5.0, |t| t.guests[0].ends.len() > ends);
    assert!(!t.guests[0].ends[ends].saved);
    t.run(5.0);
    assert!(t.round.is_none(), "it waits for somebody to go on");
    let go_on = ServerCommand::StartRound {
        continue_campaign: true,
    };
    t.command(0, &go_on);
    t.all_in_round("the third round again");
    t.run(1.0);
    assert_eq!(t.game().map.current_location, Some(there));
    let crew = (t.person(0), t.person(1), t.person(2));
    assert_eq!(crew, (ann, ben, cy));

    // Ben wants to be somebody else from now on.
    t.guests[1].session.discard_character();
    let own = |t: &Table| {
        let campaign = t.guests[1].session.campaign().expect("a campaign");
        campaign.own_character().is_some()
    };
    assert!(!own(&t));

    // Saving in the outpost and leaving.
    let ends = t.guests[0].ends.len();
    let save = ServerCommand::EndRound {
        save: true,
        quit_campaign: false,
    };
    t.command(0, &save);
    t.until("the lobby", 5.0, |t| t.guests[0].ends.len() > ends);
    let friendly = t.guests[0].ends[ends].saved;
    eprintln!("saved in the outpost: {friendly}");
    t.run(2.0);
    let path = t.folder.join("Trip.save");
    let saved = GameSession::load_multiplayer(&path, &path, &t.content, 1).expect("loads");
    assert_eq!(saved.players.expect("records").records.len(), 3);
    assert_eq!(saved.map.current_location, Some(there));

    // In the lobby Ben's old character is gone; the next round makes a new one.
    let session = |t: &Table| t.server.campaign().and_then(|c| c.session().cloned());
    let left = session(&t).and_then(|s| s.players).expect("records");
    assert_eq!(left.records.len(), 2);
    t.command(0, &go_on);
    t.all_in_round("the last round");
    t.run(1.0);
    assert_eq!(records(&t), Some(3));
    assert!(own(&t));
}
