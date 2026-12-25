// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Rounds of a multiplayer campaign with hand-written fixtures: a server and
//! a client build the same one from their copies of the map, and the players'
//! characters come and go with it.
//!
//! Rules: `docs/specs/net-campaign.md` §13.3, §14.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use abyssal_formats::save::session::{CampaignKind, PlayerRecord, UNAUTHENTICATED};
use abyssal_sim::sim::characters::health::{CauseOfDeath, CauseOfDeathType};
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::campaign::death::Losses;
use abyssal_world::campaign::players::{self, Who};
use abyssal_world::campaign::round_end::end_round;
use abyssal_world::campaign::round_state::refresh_transition;
use abyssal_world::campaign::transition::{TransitionKind, select_from, select_location};
use abyssal_world::flow::JobContext;
use abyssal_world::round::{
    BuiltRound, CampaignPlan, LevelPlace, MultiplayerRound, NetCampaign, RoundContent, Side,
    build_campaign_round, initial_level,
};
use abyssal_world::session::GameSession;

mod common;
use common::journey::*;
use common::{afflictions, characters};

/// [`campaign_session`] on a server.
fn server_session(name: &str) -> GameSession {
    let mut s = campaign_session(&tempfile_dir(name));
    s.campaign_mut().unwrap().kind = CampaignKind::MultiPlayer;
    s.players = Some(Box::default());
    s
}

fn build(
    content: &RoundContent,
    session: GameSession,
    side: Side,
    shared: &mut dyn FnMut(&Simulation),
) -> MultiplayerRound {
    let net = NetCampaign {
        side,
        seed: 77,
        shuttle: None,
        mission_ids: None,
        players: 2,
    };
    let plan = CampaignPlan::new(content, session);
    build_campaign_round(content, plan, &net, &JobContext::detached(), shared).unwrap()
}

fn who(name: &str) -> Who {
    Who {
        name: name.to_owned(),
        account: format!("{UNAUTHENTICATED}{name}"),
        address: "127.0.0.1".to_owned(),
    }
}

/// Gives a player a character in the round of a server.
fn seat(content: &RoundContent, net: &mut MultiplayerRound, name: &str) -> EntityId {
    let who = who(name);
    let round = &mut net.round;
    let session = round.session.as_mut().unwrap();
    let info = players::character_of(content, session, &who).unwrap_or_else(|| {
        let job = content.crew.jobs.get("mechanic").cloned().map(|j| (j, 0));
        round
            .sim
            .create_info(&content.characters, "Walker", job, name)
    });
    let main = round.info.main_sub;
    let crew = round
        .sim
        .spawn_crew_at(&content.characters, vec![info], main, main, &[]);
    let arrival = crew[0].clone().unwrap();
    players::arrive(content, round, &who, &arrival, net.saved_ids.as_ref());
    let mut all = round.sim.players();
    all.push(arrival.id);
    round.sim.set_client_characters(all);
    arrival.id
}

fn record<'a>(session: &'a GameSession, name: &str) -> &'a PlayerRecord {
    let who = who(name);
    let players = session.players.as_ref().unwrap();
    players.of(&who.account, &who.address).unwrap()
}

fn carried(r: &PlayerRecord) -> Vec<String> {
    let items = r.inventory.iter().flat_map(|i| &i.items);
    items.map(|i| i.identifier().to_owned()).collect()
}

fn item_ids(sim: &Simulation) -> Vec<u16> {
    let mut ids: Vec<u16> = sim.net_items().map(|i| i.id.0).collect();
    ids.sort_unstable();
    ids
}

#[test]
fn both_sides_build_the_same_level_from_their_maps() {
    let content = campaign_content();
    let session = server_session("both_sides");
    let place = LevelPlace::next(&session).unwrap();
    let expected = LevelPlace {
        connection: Some(0),
        selected: Some(1),
        ..LevelPlace::default()
    };
    assert_eq!(place, expected);
    // The client's copy knows neither the destination nor the characters.
    let mut copy = session.clone();
    copy.players = None;
    copy.map.selected_location = None;
    copy.map.selected_connection = None;
    place.select(&mut copy).unwrap();
    assert_eq!(copy.map.selected_location, Some(1));

    let mut told = Vec::new();
    let server = build(&content, session, Side::Server, &mut |sim| {
        told.push(item_ids(sim));
    });
    let client = build(&content, copy, Side::Client, &mut |_| {});
    let level = |r: &BuiltRound| r.level.level.as_ref().unwrap().checks.clone();
    assert_eq!(level(&server.round), level(&client.round));
    let ids = |r: &BuiltRound| -> Vec<Vec<u16>> {
        let subs = r.records.submarines.iter();
        subs.map(|s| s.entities.iter().map(|e| e.id.0).collect())
            .collect()
    };
    assert_eq!(ids(&server.round), ids(&client.round));
    // What the server had when the clients' part was complete is what a client has.
    assert_eq!(told, [item_ids(&client.round.sim)]);
    // The crew list is the server's to bring to life, and nobody controls it.
    assert_eq!(server.round.info.crew.len(), 2);
    assert_eq!(server.round.sim.controlled(), None);
    assert!(client.round.info.crew.is_empty());
}

#[test]
fn a_first_level_is_never_mirrored() {
    let mut session = server_session("mirror");
    session.map.current_location = Some(1);
    select_location(&mut session.map, 0);
    assert!(initial_level(&session.map).mirror, "for one player it is");
    assert!(!LevelPlace::next(&session).unwrap().mirror);
    // A place the map does not have is refused.
    let nowhere = LevelPlace {
        connection: Some(9),
        ..LevelPlace::default()
    };
    assert!(nowhere.select(&mut session).is_err());
}

#[test]
fn players_find_their_characters_as_they_left_them() {
    let mut content = campaign_content();
    let mut people = characters();
    people.afflictions = Arc::new(afflictions());
    content.characters = Arc::new(people);
    let mut net = build(
        &content,
        server_session("players"),
        Side::Server,
        &mut |_| {},
    );
    let names = ["Cy", "Dee", "Eve", "Fay", "Gus"];
    let [cy, dee, eve, fay, gus] = names.map(|n| seat(&content, &mut net, n));
    let session = net.round.session.as_ref().unwrap();
    assert_eq!(session.players.as_ref().unwrap().records.len(), 5);
    let things = carried(record(session, "Cy"));
    assert!(
        !things.is_empty(),
        "a new character has the things of the job"
    );
    // With what is in them.
    let all = net.round.sim.carried_items(cy).len();

    // Dee and Eve die, Fay and Gus are given up because their players have gone; Eve's and Gus's
    // players do not come back before the round ends.
    let kill = |round: &mut BuiltRound, character, kind| {
        let cause = CauseOfDeath {
            kind,
            affliction: None,
            killer: None,
        };
        assert!(round.sim.net_kill(character, cause), "it has health");
    };
    let round = &mut net.round;
    for c in [dee, eve] {
        kill(round, c, CauseOfDeathType::Unknown);
    }
    for c in [fay, gus] {
        kill(round, c, CauseOfDeathType::Disconnected);
    }
    for c in [dee, eve] {
        let mut info = round.sim.character_info(c).unwrap().clone();
        for s in &mut info.job.as_mut().unwrap().skills {
            s.level = 90.0;
        }
        round.sim.set_character_info(c, info);
    }
    for s in &mut round.campaign.seats {
        s.present = !["Eve", "Gus"].contains(&s.who.name.as_str());
    }
    round.campaign.losses = Losses {
        skills: 50.0,
        ..Losses::default()
    };

    drive_to_end_exit(round);
    select_from(&mut round.session.as_mut().unwrap().map, 1, 2);
    refresh_transition(&mut round.view(), &content);
    let end = end_round(&content, round, TransitionKind::NextEmpty, false);
    assert!(end.next && end.save.is_some());
    let session = round.session.take().unwrap();
    assert_eq!(session.campaign().unwrap().crew.characters.len(), 2);
    let of = |name| record(&session, name);
    for alive in ["Cy", "Fay", "Gus"] {
        assert_eq!(carried(of(alive)), things, "{alive}");
    }
    for dead in ["Dee", "Eve"] {
        assert!(of(dead).inventory.is_none() && of(dead).health.is_none());
        // The job begins with 40 to 50; what is beyond that is halved.
        let job = of(dead).character.as_ref().and_then(|c| c.job.as_ref());
        let skill = job.and_then(|j| j.skills.iter().find(|s| s.identifier == "mechanical"));
        assert_eq!(skill.map(|s| s.level), Some(70.0));
    }
    assert!(of("Dee").wallet.is_none() && of("Eve").wallet.is_none());
    assert!(of("Cy").wallet.is_some() && of("Gus").wallet.is_some());

    // The next round: the living have their things, the dead begin again.
    let mut net = build(&content, session, Side::Server, &mut |_| {});
    let [cy, dee] = ["Cy", "Dee"].map(|n| seat(&content, &mut net, n));
    let sim = &net.round.sim;
    for c in [cy, dee] {
        assert_eq!(sim.carried_items(c).len(), all);
    }
    assert_eq!(sim.character_info(cy).unwrap().name, "Cy");

    // Somebody who gives up their character has none.
    let session = net.round.session.as_mut().unwrap();
    assert!(players::discard(session, &who("Cy")));
    assert!(!players::discard(session, &who("Cy")));
    assert!(players::character_of(&content, session, &who("Cy")).is_none());
}
