// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Traitors through a whole server, and every traitor event of the game for itself. Needs the game
//! install (`ABYSSAL_GAME_DIR`).
//!
//! Rules: `docs/specs/net-traitors.md`.

#[allow(dead_code, reason = "other tests use the rest")]
mod table;

use abyssal_content::events::actions::EventState;
use abyssal_net::client_session::Phase;
use abyssal_net::honours::{Growth, Number};
use abyssal_net::server_settings::{ServerSettings, Setting, Value};
use abyssal_net::vote::ClientVote;
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::health::{CauseOfDeath, CauseOfDeathType};
use abyssal_sim::sim::feats::Share;
use table::Table;

const ANN: usize = 0;
const BEN: usize = 1;
const EVE: usize = 2;

fn table(mode: &str) -> Table {
    let mut settings = ServerSettings::default();
    let text = |s: &str| Value::Text(s.to_owned());
    settings.set(Setting::SelectedSubmarine, text("Dugong"));
    settings.set(Setting::GameModeIdentifier, text(mode));
    // On the way between two locations, where most of the events happen.
    settings.set(Setting::MissionTypes, text("Monster"));
    settings.set(Setting::TraitorProbability, Value::Float(1.0));
    settings.set(Setting::TraitorDangerLevel, Value::Int(3));
    let mut t = Table::new(settings);
    t.join("Ann", "captain");
    t.join("Ben", "securityofficer");
    t.join("Eve", "medicaldoctor");
    t.until("all in the lobby", 10.0, |t| {
        { t.guests.iter() }.all(|g| g.session.lobby().clients.len() == 3)
    });
    t.start();
    t.all_play();
    t
}

/// Forces an event (or, with `None`, any) and returns whose it is.
fn plot(t: &mut Table, event: Option<&str>) -> usize {
    let round = &mut t.round.as_mut().expect("a round").round;
    assert!(t.host.force_traitor(round, event), "{event:?}");
    let marked = |t: &Table| {
        (0..t.guests.len()).find(|&k| {
            let sim = &t.guests[k].round.as_ref().expect("a round").round.sim;
            sim.is_traitor(t.own(k))
        })
    };
    t.until("a traitor knows it", 20.0, |t| marked(t).is_some());
    marked(t).expect("a traitor")
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_crew_accuses_a_traitor() {
    let mut t = table("mission");
    // A guard on such a server has something to read.
    let guard = t.own(BEN);
    let books = t.server().items_with_tag("traitorguidelinesforsecurity");
    let theirs = |t: &mut Table, i: EntityId| t.server().net_belongings(guard).contains(&i);
    assert!(books.iter().any(|&i| theirs(&mut t, i)), "{books:?}");

    let suitable = t.server().suitable_traitor_events(&[], &|_| None);
    let names: Vec<&str> = suitable.iter().map(|e| e.identifier.as_str()).collect();
    assert!(names.len() >= 5, "{names:?}");
    let who = plot(&mut t, None);
    let others: Vec<usize> = (0..3).filter(|k| *k != who).collect();
    let own = t.own(who);
    assert!(t.server().is_traitor(own));
    for &k in &others {
        let round = t.guests[k].round.as_ref().expect("a round");
        assert!(!round.round.sim.is_traitor(own), "nobody else may know");
    }
    // Only the traitor's log tells of the task.
    t.pass(20.0);
    let logs = |t: &Table, k: usize| t.guests[k].round.as_ref().map(|r| r.round.sim.event_log());
    for &k in &others {
        assert_eq!(logs(&t, k), Some(Vec::new()));
    }

    let id = |t: &Table, k: usize| i32::from(t.guests[k].session.lobby().my_session_id);
    let session_id = id(&t, who);
    for &k in &others {
        let vote = ClientVote::Traitor { session_id };
        t.guests[k].session.vote(&vote);
    }
    t.pass(3.0);
    let name = ["Ann", "Ben", "Eve"][who];
    let told = |t: &Table, k: usize| t.guests[k].read.iter().any(|l| l.contains(name));
    assert!(
        told(&t, others[0]) || told(&t, others[1]),
        "the accusation is heard"
    );

    t.host.end_round();
    t.until("the end", 20.0, |t| {
        t.guests.iter().all(|g| g.ended.is_some())
    });
    for g in &t.guests {
        assert_eq!(*g.session.phase(), Phase::Lobby);
        let end = g
            .ended
            .as_ref()
            .and_then(|e| e.traitor.as_ref())
            .expect("results");
        assert_eq!(i32::from(end.voted_session_id), session_id);
        assert!(end.voted_correctly && end.money_penalty == 0, "{end:?}");
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_traitor_event_begins_and_goes_on() {
    let mut t = table("sandbox");
    let events: Vec<String> = {
        t.content
            .events
            .as_ref()
            .expect("events")
            .all_prefabs()
            .iter()
    }
    .filter(|p| p.traitor().is_some())
    .map(|p| p.identifier.clone())
    .collect();
    assert!(events.len() >= 35, "{}", events.len());
    let known = t.content.events.clone().expect("events");
    for p in known.all_prefabs().iter().filter(|p| p.traitor().is_some()) {
        let mut actions = Vec::new();
        for a in &p.scripted().expect("actions").actions {
            a.walk(1, &mut actions);
        }
        for (a, _) in actions {
            let runs = a.support() == abyssal_content::events::ActionSupport::Implemented;
            assert!(runs, "{}: {}", p.identifier, a.name);
        }
    }
    let characters: Vec<EntityId> = (0..3).map(|k| t.own(k)).collect();
    for event in &events {
        let sim = t.server();
        let main = (characters[ANN], "Ann");
        let started = sim.start_traitor_event(event, main, &characters[BEN..=EVE]);
        assert!(started.is_ok(), "{event}: {started:?}");
    }
    t.pass(15.0);
    let running = t.server().traitor_events();
    assert_eq!(running.len(), events.len());
    let failed = running
        .iter()
        .filter(|e| e.state == EventState::Failed)
        .count();
    // Some end at once because what they need is not there; most must be going on.
    assert!(failed * 3 < running.len(), "{running:?}");
    let played = t.guests.iter().all(|g| g.left.is_none());
    assert!(played, "nobody lost the connection");
    for g in &t.guests {
        let stats = g.session.round().expect("a round").stats().clone();
        assert_eq!((stats.bad_events, stats.homeless), (0, 0));
    }
}

/// `docs/specs/achievements.md` §1, §3.2, §5: who hears of what.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_server_tells_who_has_earned_what() {
    let mut t = table("mission");
    let heard = |t: &Table, k: usize| {
        let mut all = t.guests[k].honours.clone();
        all.sort();
        all
    };
    // Two make it known, and it is told once however often it happens.
    for _ in 0..2 {
        t.server().tell_feat("beaconmission", Share::WithCharacter);
        t.pass(0.5);
    }
    let own = t.own(EVE);
    t.server().tell_feat("healcrit", Share::These(vec![own]));
    t.pass(0.5);
    assert_eq!(heard(&t, ANN), ["beaconmission"]);
    assert_eq!(heard(&t, EVE), ["beaconmission", "healcrit"]);

    // The guard kills the traitor.
    let traitor = plot(&mut t, None);
    let killer = (0..3).find(|k| *k != traitor).expect("somebody");
    let [victim, by] = [t.own(traitor), t.own(killer)];
    let cause = CauseOfDeath {
        kind: CauseOfDeathType::Unknown,
        affliction: None,
        killer: Some(by),
    };
    assert!(t.server().net_kill(victim, cause));
    t.pass(1.0);
    assert!(heard(&t, killer).contains(&"killtraitor".to_owned()));
    let growth = Growth {
        number: Number::Humans,
        amount: 1.0,
    };
    assert_eq!(t.guests[killer].numbers, [growth]);
    for k in (0..3).filter(|k| *k != killer) {
        assert!(!heard(&t, k).contains(&"killtraitor".to_owned()));
        assert!(t.guests[k].numbers.is_empty());
    }
}
