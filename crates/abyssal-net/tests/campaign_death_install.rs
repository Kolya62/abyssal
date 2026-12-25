// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Two clients and death in their campaign on an Abyssal server: waiting, coming back at a price in the
//! outpost and by shuttle, permanent death, ironman mode, going on as somebody else, giving up a
//! character. Both sides and the written save are compared.
//! Needs the game install (`ABYSSAL_GAME_DIR`).
//!
//! Rules: `docs/specs/net-campaign.md` §7.4, §7.5, §14.

#![allow(clippy::print_stderr)] // What a failed comparison looks like.

mod campaign_table;

use std::sync::Arc;

use abyssal_formats::save::character_data_path;
use abyssal_formats::save::session::{CharacterData, PlayerRecord};
use abyssal_net::client_session::{Phase, ServerCommand};
use abyssal_net::round_messages::JobPreference;
use abyssal_net::server_settings::{Setting, Value};
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::health::{CauseOfDeath, CauseOfDeathType};
use abyssal_sim::sim::net::death::Fate;
use abyssal_sim::sim::purse::Purse;
use abyssal_world::campaign::leave;
use abyssal_world::campaign::transition::TransitionKind;
use abyssal_world::round::RoundView;
use abyssal_world::services::hiring::{self, Named, replace};
use abyssal_world::session::GameSession;
use campaign_table::Table;

/// Seconds of a round in which nobody comes back, and some more.
const QUIET: f64 = 75.0;

/// Something a player does in their copy of the round.
fn act<R>(t: &mut Table, k: usize, f: impl FnOnce(&mut RoundView<'_>) -> R) -> R {
    f(&mut t.guests[k].round.as_mut().expect("a round").round.view())
}

/// Something that happens in the server's round.
fn there<R>(t: &mut Table, f: impl FnOnce(&mut RoundView<'_>) -> R) -> R {
    f(&mut t.round.as_mut().expect("a round").round.view())
}

fn kill(t: &mut Table, who: EntityId) {
    let cause = CauseOfDeath {
        kind: CauseOfDeathType::Unknown,
        affliction: None,
        killer: None,
    };
    there(t, |v| assert!(v.sim.net_kill(who, cause)));
}

/// Gives somebody these levels in every skill, on the server.
fn learn(t: &mut Table, who: EntityId, level: f32) {
    there(t, |v| {
        v.sim.edit_character_info(who, |info| {
            for s in &mut info.job.as_mut().expect("a job").skills {
                s.level = level;
            }
        });
    });
}

fn skills(view: &RoundView<'_>, who: EntityId) -> Vec<(String, i32)> {
    let info = view.sim.character_info(who).expect("a person");
    let job = info.job.as_ref().expect("a job");
    let skills = job.skills.iter();
    let mut skills: Vec<_> = skills
        .map(|s| (s.identifier.clone(), s.level.round() as i32))
        .collect();
    skills.sort_unstable();
    skills
}

/// The best a beginner in this job can be.
fn most(view: &RoundView<'_>, who: EntityId, skill: &str) -> f32 {
    let info = view.sim.character_info(who).expect("a person");
    let prefab = &info.job.as_ref().expect("a job").prefab;
    let known = prefab.skills.iter().find(|s| s.identifier == skill);
    known.map_or(100.0, |s| s.level[1])
}

fn record(session: &GameSession, name: &str) -> PlayerRecord {
    let records = &session.players.as_ref().expect("records").records;
    let mut of = records.iter().filter(|r| r.name == name);
    of.next().expect("a record").clone()
}

fn written(t: &Table) -> GameSession {
    let path = t.folder.join("Trip.save");
    GameSession::load_multiplayer(&path, &path, &t.content, 1).expect("loads")
}

fn alive(t: &Table, k: usize) -> bool {
    let own = t.guests[k].own();
    own.is_some_and(|c| t.server().round.sim.fate(c) == Fate::Alive)
}

/// Every client has this person as the server has them.
fn assert_same_person(t: &mut Table, who: EntityId, what: &str) {
    let of = |v: &mut RoundView<'_>| {
        let info = v.sim.character_info(who).expect("a person");
        let (id, name) = (info.id, info.name.clone());
        (id, name, skills(v, who), v.sim.purse(who))
    };
    let here = there(t, of);
    for k in 0..t.guests.len() {
        assert_eq!(act(t, k, of), here, "{what}: guest {k}");
    }
}

fn leave_outpost(t: &mut Table) {
    let content = Arc::clone(&t.content);
    act(t, 0, |view| {
        let map = &view.session.as_deref().expect("the campaign").map;
        let here = map.current_location.expect("a place");
        let road = map.locations[here].connections[0];
        let there = map.connections[road].other(here);
        leave::choose_destination(view, &content, Some(there));
    });
    t.run(2.0);
    let ends = t.guests[0].ends.len();
    t.command(
        0,
        &ServerCommand::StartRound {
            continue_campaign: false,
        },
    );
    t.until("the end of the round", 5.0, |t| {
        t.guests.iter().all(|g| g.ends.len() > ends)
    });
}

fn save_and_quit(t: &mut Table) {
    let ends = t.guests[0].ends.len();
    let save = ServerCommand::EndRound {
        save: true,
        quit_campaign: false,
    };
    t.command(0, &save);
    t.until("the lobby", 5.0, |t| t.guests[0].ends.len() > ends);
    assert!(t.guests[0].ends[ends].saved);
    t.run(2.0);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn whoever_dies_waits_or_pays() {
    let rules = [
        (Setting::SkillLossPercentageOnDeath, Value::Float(50.0)),
        (
            Setting::SkillLossPercentageOnImmediateRespawn,
            Value::Float(20.0),
        ),
    ];
    let mut t = Table::with("death", &rules);
    t.join("Ann", true, "captain");
    t.join("Ben", false, "engineer");
    t.begin();
    t.run(1.0);
    let [ann, ben] = [0, 1].map(|k| t.guests[k].own().expect("a character"));
    let things = t.person(1).2;
    learn(&mut t, ben, 90.0);
    let purse = Purse {
        money: 321,
        salary: 17,
    };
    there(&mut t, |v| assert!(v.sim.set_purse(ben, purse)));
    t.run(1.0);
    assert_same_person(&mut t, ben, "before");

    // ---- in the outpost ----
    kill(&mut t, ben);
    t.run(1.0);
    assert!(t.guests[1].own().is_none(), "the dead control nobody");
    assert_eq!(t.guests[1].session.waits(), None);
    // Nobody asks the server for anything: he does not come back.
    t.run(QUIET);
    assert!(t.guests[1].own().is_none());
    t.guests[1].session.answer_after_death(true);
    t.run(5.0);
    assert!(t.guests[1].own().is_none());
    // Then he does not want to wait any more.
    t.guests[1].session.answer_after_death(false);
    t.until("Ben is back", 10.0, |t| alive(t, 1));
    t.run(2.0);
    assert_eq!(t.guests[1].session.waits(), None);
    let ben = t.guests[1].own().expect("a character");
    assert_same_person(&mut t, ben, "after");
    assert_eq!(t.person(1).2, things, "the first things of the job");
    t.assert_same_items(0);
    let at = |t: &Table, c| t.server().round.sim.character_brief(c).expect("here").sub;
    let outpost = t.server().round.level.start_outpost;
    assert_eq!(at(&t, ben), outpost, "where the crew has begun");
    let (now, expected) = there(&mut t, |v| {
        let paid = |(id, _): &(String, i32)| {
            let most = most(v, ben, id);
            let once = if 90.0 >= most {
                (90.0 + most) / 2.0
            } else {
                90.0
            };
            let twice = once + (most - once) * 0.2;
            (id.clone(), twice.round() as i32)
        };
        let now = skills(v, ben);
        // The money stayed with the body; the last save knew of none.
        let left = Purse { money: 0, ..purse };
        assert_eq!(v.sim.purse(ben), left);
        let expected: Vec<_> = now.iter().map(paid).collect();
        assert!(v.sim.set_purse(ben, purse));
        (now, expected)
    });
    assert_eq!(now, expected);

    // ---- on the way: Ann waits, Ben comes back by shuttle ----
    leave_outpost(&mut t);
    let saved = written(&t);
    let of = record(&saved, "Ben");
    assert!(of.inventory.is_some());
    assert_eq!(of.wallet.expect("a wallet").balance, 321);
    t.all_in_round("the way");
    t.run(1.0);
    let [ann_now, ben] = [0, 1].map(|k| t.guests[k].own().expect("a character"));
    assert_ne!(ann, ann_now);
    let anns = t.person(0).2;
    kill(&mut t, ben);
    t.run(1.0);
    t.guests[1].session.answer_after_death(false);
    t.until("Ben is back", QUIET + 5.0, |t| alive(t, 1));
    t.run(2.0);
    let ben = t.guests[1].own().expect("a character");
    let shuttle = t.server().shuttle;
    assert!(shuttle.is_some() && at(&t, ben) == shuttle);
    t.assert_same_items(0);

    // Now the captain dies, and waits: the round goes on without her, and the next one has her.
    learn(&mut t, ann_now, 90.0);
    t.run(1.0);
    kill(&mut t, ann_now);
    t.run(1.0);
    t.guests[0].session.answer_after_death(true);
    t.run(10.0);
    assert!(t.guests[0].own().is_none());
    let main = t.server().round.info.main_sub;
    // Back into the outpost they come from.
    there(&mut t, |v| {
        let start = v.level.level.as_ref().expect("a level").start_exit;
        let below = [start.x as f32, start.y as f32 - 3000.0];
        v.sim.place_submarine(main, below);
        let outpost = v.level.start_outpost.expect("the outpost they come from");
        let points: Vec<[f32; 2]> = { v.sim.waypoints().iter() }
            .filter(|w| w.sub == outpost)
            .map(|w| v.sim.spawn_point_position(w))
            .collect();
        for at in points {
            v.sim.teleport_character(ben, at);
            v.sim.tick();
            if { v.sim.character_brief(ben) }.is_some_and(|b| b.sub == Some(outpost)) {
                return;
            }
        }
        panic!("nobody is in the outpost");
    });
    let ends = t.guests[0].ends.len();
    let go = ServerCommand::StartRound {
        continue_campaign: false,
    };
    t.command(0, &go);
    t.until("the end of the way", 5.0, |t| {
        t.guests.iter().all(|g| g.ends.len() > ends)
    });
    let saved = written(&t);
    let of = record(&saved, "Ann");
    assert!(of.inventory.is_none(), "her things are with the body");
    assert!(!of.character.expect("a person").permanently_dead);
    t.all_in_round("the outpost again");
    t.run(1.0);
    assert_eq!(t.person(0).2, anns, "the first things of the job again");
    let ann = t.guests[0].own().expect("a character");
    let (now, expected) = there(&mut t, |v| {
        let paid = |(id, _): &(String, i32)| {
            let most = most(v, ann, id);
            let once = if 90.0 >= most {
                (90.0 + most) / 2.0
            } else {
                90.0
            };
            (id.clone(), once.round() as i32)
        };
        let now = skills(v, ann);
        let expected: Vec<_> = now.iter().map(paid).collect();
        (now, expected)
    });
    assert_eq!(now, expected, "she has paid once");
    assert_same_person(&mut t, ann, "the next round");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_dead_go_on_as_somebody_else() {
    let rules = [
        (Setting::RespawnMode, Value::Text("Permadeath".to_owned())),
        (Setting::BotCount, Value::Int(3)),
        (Setting::ReplaceCostPercentage, Value::Float(50.0)),
    ];
    let mut t = Table::with("forever", &rules);
    t.join("Ann", true, "captain");
    t.join("Ben", false, "engineer");
    t.begin();
    t.run(1.5);
    let content = Arc::clone(&t.content);
    there(&mut t, |v| {
        let session = v.session.as_deref_mut().expect("the campaign");
        let campaign = session.campaign_mut().expect("a campaign");
        campaign.wallet.set_balance(50_000);
    });
    let [ann, ben] = [0, 1].map(|k| t.guests[k].own().expect("a character"));

    // ---- a bot of the crew ----
    kill(&mut t, ben);
    t.run(1.5);
    let state = record(t.game(), "Ben");
    assert!(state.character.as_ref().expect("a person").permanently_dead);
    assert!(state.inventory.is_none() && state.wallet.is_none());
    assert_eq!(t.game().archive.session.permadeaths.len(), 1);
    assert!(t.guests[1].session.dead_for_good() && t.guests[1].own().is_none());
    assert!(!t.guests[0].session.dead_for_good());
    // Coming back is not offered, whatever he says.
    t.guests[1].session.answer_after_death(false);
    t.run(QUIET);
    assert!(t.guests[1].own().is_none());
    let members = act(&mut t, 1, |v| hiring::members(v, &content));
    assert_eq!(members.len(), 3);
    let (bot, body) = (members[0].info.clone(), members[0].character.expect("here"));
    t.guests[1].session.go_on_as(bot.id);
    t.until("Ben is somebody else", 3.0, |t| {
        t.guests[1].own() == Some(body)
    });
    t.run(1.0);
    assert!(alive(&t, 1) && !t.guests[1].session.dead_for_good());
    assert_same_person(&mut t, body, "taken over");
    let state = record(t.game(), "Ben");
    assert_eq!(state.character.expect("a person").name, bot.name);
    for (k, guest) in t.guests.iter().enumerate() {
        let lobby = guest.session.lobby();
        let him = lobby.clients.iter().find(|c| c.name == "Ben").expect("Ben");
        assert_eq!(him.character_id, body.0, "guest {k}");
    }
    // He controls it: it goes where he wants, not where an AI would.
    let x = |t: &Table| {
        t.server()
            .round
            .sim
            .character_brief(body)
            .expect("here")
            .position[0]
    };
    let before = x(&t);
    let walk = abyssal_sim::sim::characters::anim::MovementInput {
        right: true,
        ..Default::default()
    };
    for _ in 0..90 {
        act(&mut t, 1, |v| v.sim.set_character_input(body, Some(walk)));
        t.step();
    }
    eprintln!("walked {} px", x(&t) - before);
    assert!((x(&t) - before).abs() > 50.0, "{before} → {}", x(&t));
    // Another name, once.
    for (name, expected) in [("Benedict", "Benedict"), ("Benno", "Benedict")] {
        act(&mut t, 1, |v| hiring::rename(v, Named::Crew(bot.id), name));
        t.run(1.0);
        let info = |v: &mut RoundView<'_>| v.sim.character_info(body).expect("he").name.clone();
        assert_eq!(there(&mut t, info), expected);
        for k in 0..2 {
            assert_eq!(act(&mut t, k, info), expected, "guest {k}");
        }
    }

    // ---- a candidate ----
    kill(&mut t, ann);
    t.run(1.5);
    assert!(t.guests[0].session.dead_for_good());
    let (candidate, price) = act(&mut t, 0, |v| {
        assert_eq!(
            v.campaign.replacing.map(|r| (r.percent, r.allowed)),
            Some((50.0, true))
        );
        let offer = hiring::offer(v).expect("an offer");
        let first = offer.available[0].info.clone();
        let price = replace::price(v, &first, 50.0);
        replace::wish(v, first.id);
        (first, price)
    });
    t.until("Ann is somebody else", 5.0, |t| alive(t, 0));
    t.run(1.5);
    let ann = t.guests[0].own().expect("a character");
    assert_same_person(&mut t, ann, "hired");
    let info = there(&mut t, |v| v.sim.character_info(ann).expect("she").clone());
    assert_eq!((info.id, &info.name), (candidate.id, &candidate.name));
    assert!(!t.person(0).2.is_empty(), "with their things");
    t.assert_same_items(0);
    for session in [t.game(), t.guests[0].game(), t.guests[1].game()] {
        let bank = session.campaign().expect("a campaign").wallet.balance;
        assert_eq!(bank, 50_000 - price);
    }
    for k in 0..2 {
        let offer = act(&mut t, k, |v| hiring::offer(v).cloned()).expect("an offer");
        assert!(offer.candidate(candidate.id).is_none(), "guest {k}");
    }

    // ---- what is saved ----
    let crew = [record(t.game(), "Ann"), record(t.game(), "Ben")];
    let names = crew.map(|r| r.character.expect("a person").name);
    assert_eq!(names, [candidate.name.clone(), "Benedict".to_owned()]);
    leave_outpost(&mut t);
    let saved = written(&t);
    let list = &saved.campaign().expect("a campaign").crew.characters;
    assert_eq!(
        list.len(),
        2,
        "whoever is a player's is not in the crew list"
    );
    assert!(list.iter().all(|c| !names.contains(&c.name)));
    for (player, name) in ["Ann", "Ben"].iter().zip(&names) {
        let r = record(&saved, player);
        assert!(r.inventory.is_some());
        assert_eq!(&r.character.expect("a person").name, name);
    }
    t.all_in_round("the way");
    t.run(1.0);
    let now = [0, 1].map(|k| t.person(k).0);
    assert_eq!(now, names);

    // ---- somebody from the bench, by shuttle ----
    let content = Arc::clone(&t.content);
    let bot = act(&mut t, 0, |v| hiring::members(v, &content))[0]
        .info
        .clone();
    // Who sits on the bench is not in the next round: here only the list says so.
    there(&mut t, |v| {
        let body = v.sim.character_briefs().into_iter().map(|b| b.id);
        let body = { body }.find(|c| v.sim.character_info(*c).is_some_and(|i| i.id == bot.id));
        let body = body.expect("in the round");
        assert!(hiring::bench::toggle(v, bot.id));
        v.sim.dismiss_character(body);
        v.campaign.crew_records.retain(|(_, c)| *c != body);
    });
    let ben = t.guests[1].own().expect("a character");
    kill(&mut t, ben);
    t.run(1.5);
    t.guests[1].session.go_on_as(bot.id);
    t.run(1.0);
    let waiting = record(t.game(), "Ben");
    assert!(waiting.waiting_for_shuttle);
    assert!(!t.guests[1].session.dead_for_good());
    t.until("Ben comes back", QUIET + 5.0, |t| alive(t, 1));
    t.run(1.5);
    let ben = t.guests[1].own().expect("a character");
    assert_same_person(&mut t, ben, "from the bench");
    let sim = &t.server().round.sim;
    assert_eq!(sim.character_info(ben).expect("he").id, bot.id);
    assert_eq!(
        sim.character_brief(ben).expect("here").sub,
        t.server().shuttle
    );
    t.assert_same_items(0);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn ironman_mode_is_for_good() {
    let rules = [
        (Setting::RespawnMode, Value::Text("Permadeath".to_owned())),
        (Setting::IronmanMode, Value::Bool(true)),
    ];
    let mut t = Table::with("ironman", &rules);
    t.join("Ann", true, "captain");
    t.join("Ben", false, "engineer");
    t.begin();
    t.run(1.5);
    // The first save has nobody yet; the next one has.
    save_and_quit(&mut t);
    let go_on = ServerCommand::StartRound {
        continue_campaign: true,
    };
    t.command(0, &go_on);
    t.all_in_round("the outpost again");
    t.run(1.5);
    let file = character_data_path(&t.folder.join("Trip.save"));
    let read = || {
        CharacterData::parse(&std::fs::read(&file).expect("a file"))
            .expect("reads")
            .0
    };
    let dead = |data: &CharacterData| -> Vec<(String, bool)> {
        let of = |r: &PlayerRecord| {
            let person = r.character.as_ref().expect("a person");
            (r.name.clone(), person.permanently_dead)
        };
        let mut all: Vec<_> = data.records.iter().map(of).collect();
        all.sort_unstable();
        all
    };
    let list = |ben| vec![("Ann".to_owned(), false), ("Ben".to_owned(), ben)];
    assert_eq!(dead(&read()), list(false));
    let ben = t.guests[1].own().expect("a character");
    kill(&mut t, ben);
    t.run(1.5);
    assert_eq!(dead(&read()), list(true), "written at once");
    // Nobody takes his wish.
    let content = Arc::clone(&t.content);
    let bot = act(&mut t, 1, |v| hiring::members(v, &content))[0].info.id;
    t.guests[1].session.go_on_as(bot);
    t.guests[1].session.answer_after_death(false);
    t.run(QUIET);
    assert!(t.guests[1].own().is_none());
    // Loading the save again does not help.
    let end = ServerCommand::EndRound {
        save: false,
        quit_campaign: false,
    };
    let ends = t.guests[0].ends.len();
    t.command(0, &end);
    t.until("the lobby", 5.0, |t| t.guests[0].ends.len() > ends);
    t.run(5.0);
    t.command(0, &go_on);
    t.until("the round again", 40.0, |t| t.guests[0].own().is_some());
    t.run(5.0);
    assert!(t.guests[1].own().is_none());
    assert!(t.guests[1].session.dead_for_good());
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_character_can_be_given_up() {
    let mut t = Table::new("given-up");
    t.join("Ann", true, "captain");
    t.join("Ben", false, "engineer");
    t.begin();
    t.run(1.5);
    let own = |t: &Table| {
        let campaign = t.guests[1].session.campaign().expect("a campaign");
        campaign.own_character().cloned()
    };
    let old = own(&t).expect("a character");

    // ---- in the round, after dying ----
    let another = |t: &mut Table, job: &str| {
        let session = &mut t.guests[1].session;
        let mut me = session.choices().clone();
        me.character.jobs = vec![JobPreference {
            job: job.to_owned(),
            variant: 0,
        }];
        session.set_choices(me);
        session.change_character();
    };
    // As long as he lives his character is his.
    another(&mut t, "mechanic");
    t.run(1.5);
    assert_eq!(t.person(1).1.as_deref(), Some("engineer"));
    assert_eq!(record(t.game(), "Ben").character.expect("he").name, "Ben");
    let ben = t.guests[1].own().expect("a character");
    kill(&mut t, ben);
    t.run(1.0);
    another(&mut t, "mechanic");
    // The new one has died nowhere: he need not say that he wants to come back, and pays nothing.
    t.until("Ben is somebody new", QUIET + 5.0, |t| alive(t, 1));
    t.run(2.0);
    assert_eq!(t.person(1).1.as_deref(), Some("mechanic"));
    let new = own(&t).expect("a character");
    assert_ne!(new.id, old.id);
    let ben = t.guests[1].own().expect("a character");
    assert_same_person(&mut t, ben, "the new one");

    // ---- in the lobby ----
    save_and_quit(&mut t);
    assert_eq!(own(&t).map(|c| c.id), Some(new.id));
    another(&mut t, "securityofficer");
    assert!(own(&t).is_none(), "he chooses the next one now");
    t.run(1.5);
    let session = t.server.campaign().and_then(|c| c.session()).expect("it");
    let records = &session.players.as_ref().expect("records").records;
    assert_eq!(records.len(), 1, "only Ann's");
    t.command(
        0,
        &ServerCommand::StartRound {
            continue_campaign: true,
        },
    );
    t.all_in_round("the next round");
    t.run(2.0);
    assert_eq!(t.person(1).1.as_deref(), Some("securityofficer"));
    // The wish is granted once.
    save_and_quit(&mut t);
    let saved = written(&t);
    assert_eq!(saved.players.as_ref().expect("records").records.len(), 2);
    assert_eq!(own(&t).map(|c| c.id != new.id), Some(true));
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn whoever_leaves_finds_their_character_again() {
    let rules = [(Setting::KillDisconnectedTime, Value::Float(5.0))];
    let mut t = Table::with("gone", &rules);
    t.join("Ann", true, "captain");
    t.join("Ben", false, "engineer");
    t.begin();
    t.run(1.5);
    let ben = t.guests[1].own().expect("a character");
    let him = t.person(1);
    for (away, fate) in [(2.0, Fate::Alive), (8.0, Fate::Abandoned)] {
        let now = t.now;
        t.guests[1].session.leave(now);
        t.guests.truncate(1);
        t.run(away);
        assert_eq!(t.server().round.sim.fate(ben), fate, "after {away} s");
        t.join("Ben", false, "engineer");
        t.until("Ben in the lobby", 10.0, |t| {
            let session = &t.guests[1].session;
            session.campaign().is_some_and(|c| c.is_current())
        });
        t.guests[1].session.join_round();
        t.until("Ben has it again", 30.0, |t| t.guests[1].own() == Some(ben));
        t.run(2.0);
        assert!(alive(&t, 1), "after {away} s");
        assert_eq!(t.person(1), him);
        assert_same_person(&mut t, ben, "again");
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn after_the_end_everybody_meets_in_the_lobby() {
    let mut t = Table::new("ending");
    t.join("Ann", true, "captain");
    t.join("Ben", false, "engineer");
    t.begin();
    t.run(1.5);
    let things = [0, 1].map(|k| t.person(k));
    // The last place of the map is a long way off: here they are there at once.
    there(&mut t, |v| {
        let map = &mut v.session.as_deref_mut().expect("the campaign").map;
        map.current_location = map.end_locations.last().copied();
        assert!(map.current_location.is_some());
    });
    let go = ServerCommand::StartRound {
        continue_campaign: false,
    };
    t.run(1.0);
    t.command(0, &go);
    t.until("the end", 5.0, |t| {
        t.guests.iter().all(|g| g.ends.len() == 1)
    });
    for g in &t.guests {
        assert_eq!(g.ends[0].transition, TransitionKind::End.number());
        assert!(g.ends[0].saved);
    }
    // Nothing goes on by itself.
    t.run(10.0);
    assert!(t.round.is_none());
    for g in &t.guests {
        assert_eq!(*g.session.phase(), Phase::Lobby);
        assert!(g.session.campaign().expect("a campaign").is_current());
    }
    let start = written(&t);
    assert_eq!(start.map.current_location, start.map.start_location);
    // The next run begins like any round, with the same people.
    let go_on = ServerCommand::StartRound {
        continue_campaign: true,
    };
    t.command(0, &go_on);
    t.all_in_round("the next run");
    t.run(1.0);
    assert_eq!([0, 1].map(|k| t.person(k)), things);
}
