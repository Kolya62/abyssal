// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Missions on the install (`docs/specs/missions.md` §16.2,
//! `docs/specs/event-actions.md` §8): a New Game round where the outpost
//! manager gives a mission, its notification and the save round trip; the
//! missions of a generated map. Everything is written to temporary folders.
//! Run with `ABYSSAL_GAME_DIR=<install> cargo test --release -p
//! abyssal-world --test missions_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::EntityId;
use abyssal_sim::sim::events::EventUi;
use abyssal_world::campaign::round_state::{BoxIcon, RoundNotice, update};
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

mod install;
use install::{Scratch, content};

fn new_session(content: &RoundContent, scratch: &Scratch, seed: &str) -> GameSession {
    session_with(content, scratch, seed, &[("captain", "Ann")])
}

fn session_with(
    content: &RoundContent,
    scratch: &Scratch,
    seed: &str,
    crew: &[(&str, &str)],
) -> GameSession {
    let root = GameInstall::discover(None)
        .expect("set ABYSSAL_GAME_DIR")
        .root;
    let sub = CaseInsensitiveResolver::new()
        .resolve(&root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let setup = NewCampaignSetup {
        sub,
        save_path: scratch.0.join("New campaign.save"),
        seed: seed.to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: crew
            .iter()
            .map(|(job, name)| ((*job).to_owned(), (*name).to_owned()))
            .collect(),
    };
    GameSession::new_campaign(setup, content, 1).expect("session")
}

/// Ticks with the session update; collects notices and event messages.
fn run(
    round: &mut BuiltRound,
    content: &RoundContent,
    ticks: usize,
) -> (Vec<RoundNotice>, Vec<EventUi>) {
    let (mut notices, mut ui) = (Vec::new(), Vec::new());
    for _ in 0..ticks {
        round.sim.tick();
        update(&mut round.view(), content, 1.0 / 60.0);
        notices.extend(round.campaign.take_notices());
        ui.extend(round.sim.take_event_ui());
    }
    (notices, ui)
}

/// Talks to `npc` until its conversation ends: the last option of every
/// question, or the continue arrow. Returns the notices.
fn talk(round: &mut BuiltRound, content: &RoundContent, npc: EntityId) -> Vec<RoundNotice> {
    let me = round.info.controlled.expect("controlled");
    let at = round.sim.npc_position(npc).expect("position");
    round.sim.teleport_character(me, [at[0] + 60.0, at[1]]);
    assert!(round.sim.event_interact(npc, me), "the NPC offers to talk");
    let mut notices = Vec::new();
    for _ in 0..40 {
        let (n, ui) = run(round, content, 30);
        notices.extend(n);
        for u in ui {
            if let EventUi::Conversation {
                id, text, options, ..
            } = u
            {
                eprintln!(
                    "  \"{}\" {options:?}",
                    text.chars().take(60).collect::<String>()
                );
                round.sim.event_conversation_response(id, 0);
                round.sim.event_conversation_closed();
            }
        }
    }
    notices
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_managers_mission_is_unlocked_announced_and_saved() {
    let content = content();
    let scratch = Scratch::new("missions");
    let session = new_session(&content, &scratch, "abyssal");
    let mut round =
        start_campaign_round(&content, session, &JobContext::detached()).expect("round");
    let here = round
        .session
        .as_ref()
        .unwrap()
        .map
        .current_location
        .unwrap();
    let ids = |r: &BuiltRound| -> Vec<String> {
        r.session.as_ref().unwrap().map.locations[here]
            .missions
            .available()
            .map(|m| m.prefab.identifier.clone())
            .collect()
    };
    let before = ids(&round);
    run(&mut round, &content, 300);
    let (sets, active) = round.sim.event_round_debug();
    eprintln!("sets {sets:?}\nactive {active:?}\nmissions before: {before:?}");
    let manager = round
        .info
        .npcs
        .iter()
        .find(|(_, p)| p.starts_with("outpostmanager"))
        .map(|(id, _)| *id)
        .expect("a manager");
    let offered = |r: &BuiltRound| {
        r.sim
            .event_snapshot()
            .interactions
            .iter()
            .any(|(n, talk)| *n == manager && *talk)
    };
    if !offered(&round) {
        // The first outpost's own events may not use the manager.
        round.sim.start_event("missionevent_cargo1").expect("event");
        run(&mut round, &content, 60);
    }
    assert!(offered(&round), "the manager has something to say");
    let notices = talk(&mut round, &content, manager);
    let after = ids(&round);
    eprintln!("missions after: {after:?}\nnotices {notices:?}");
    let new: Vec<&String> = after.iter().filter(|i| !before.contains(i)).collect();
    assert_eq!(new.len(), 1, "one new mission at the location");
    let boxes: Vec<_> = notices
        .iter()
        .filter_map(|n| match n {
            RoundNotice::Box(b) => Some(b),
            _ => None,
        })
        .collect();
    assert_eq!(boxes.len(), 1);
    assert_eq!(boxes[0].icon, BoxIcon::Mission(new[0].clone()));
    let name = content
        .map
        .missions
        .get(new[0])
        .unwrap()
        .display_name(&|t| content.texts.lookup(t));
    assert_eq!(boxes[0].text, format!("Mission unlocked: {name}"));
    // Save and quit, then load: the same missions in the same order.
    let builder = RoundBuilderImpl::new(std::sync::Arc::new(content.clone()));
    let request = builder.capture_save(&mut round).expect("save").unwrap();
    let path = request.path.clone();
    request.payload.write(&path, false).expect("written");
    let loaded = GameSession::load(&path, &path, &content, 5).expect("loads");
    let map = &round.session.as_ref().unwrap().map;
    for (a, b) in map.locations.iter().zip(&loaded.map.locations) {
        let list = |l: &abyssal_world::map::Location| {
            l.missions
                .available()
                .map(|m| {
                    (
                        m.prefab.identifier.clone(),
                        m.locations,
                        m.steps_until_expiry,
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(list(a), list(b));
    }
    let l = &loaded.map.locations[here];
    let m = l
        .missions
        .available()
        .find(|m| &m.prefab.identifier == new[0])
        .expect("still offered after loading");
    eprintln!(
        "{}: {:?} -> {}, expires in {}",
        m.prefab.identifier,
        l.display_name,
        loaded.map.locations[m.locations[1]].display_name,
        m.steps_until_expiry
    );
}

/// The initial missions of a generated map: every abandoned outpost offers
/// one, and generation leaves none pending.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn abandoned_outposts_have_their_mission() {
    let content = content();
    for seed in ["abyssal", "missions", "third"] {
        let scratch = Scratch::new("missions-map");
        let s = new_session(&content, &scratch, seed);
        let mut abandoned = 0;
        for l in &s.map.locations {
            assert!(l.initial_missions.is_empty());
            let n = l.missions.available().count();
            if l.location_type.eq_ignore_ascii_case("abandoned") {
                abandoned += 1;
                assert_eq!(n, 1, "{} has {n} missions", l.display_name);
                let m = l.missions.available().next().unwrap();
                assert!(m.in_location() && m.prefab.has_tag("abandonedoutpost"));
            }
        }
        eprintln!("{seed}: {abandoned} abandoned outposts");
        assert!(abandoned > 0);
    }
}

/// `CombatAction` (`event-actions.md` §10.3): an outpost guard an event
/// turns on the player fights, its fight ends with a reset, and hitting the
/// instigator costs no reputation.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn an_event_makes_an_npc_fight() {
    use abyssal_content::events::{EventContent, EventSource};
    use abyssal_sim::sim::ai::objectives::combat::Mode;
    use abyssal_sim::sim::events::EventSpawnContent;
    let content = content();
    let scratch = Scratch::new("missions-combat");
    let mut session = new_session(&content, &scratch, "abyssal");
    let city = session
        .map
        .locations
        .iter()
        .position(|l| l.location_type.eq_ignore_ascii_case("city") && l.level.is_some())
        .expect("a city");
    session.map.current_location = Some(city);
    session.map.selected_connection = None;
    let mut round =
        start_campaign_round(&content, session, &JobContext::detached()).expect("round");
    let me = round.info.controlled.expect("controlled");
    let (guard, prefab) = round
        .info
        .npcs
        .iter()
        .find(|(_, p)| p.contains("security"))
        .cloned()
        .expect("a guard");
    // Only this guard type and event: nothing else happens in the round.
    let xml = format!(
        r#"<RandomEvents><EventPrefabs><ScriptedEvent identifier="fight">
        <TagAction criteria="player" tag="player"/>
        <TagAction criteria="humanprefabidentifier:{prefab}" tag="guard"/>
        <Label name="calm"/><CheckDataAction identifier="fought" condition="neq true"><Success>
        <SetDataAction identifier="fought" value="true"/>
        <CombatAction combatmode="Offensive" npctag="guard" enemytag="player" isinstigator="true"
            guardreaction="none" witnessreaction="retreat"/>
        <WaitAction time="3"/><GoTo name="calm"/></Success></CheckDataAction>
        <WaitAction time="100"/></ScriptedEvent></EventPrefabs></RandomEvents>"#
    );
    let doc = abyssal_xml::Document::parse(&xml).unwrap();
    let events = EventContent::build(
        &[EventSource {
            root: &doc.root,
            priority: 0,
            package: "Test",
            path: "e.xml",
            core: true,
        }],
        &[],
    );
    assert!(events.errors.is_empty(), "{:?}", events.errors);
    let events = std::sync::Arc::new(events);
    round
        .sim
        .set_event_content(events, None, EventSpawnContent::default());
    let at = round.sim.npc_position(guard).expect("position");
    round.sim.teleport_character(me, [at[0] + 150.0, at[1]]);
    round.sim.start_event("fight").expect("event");
    run(&mut round, &content, 60);
    assert_eq!(round.sim.ai_combat(guard), Some((me, Mode::Offensive)));
    // Hitting it back is no offence.
    let reputation = |r: &BuiltRound| {
        let c = r.session.as_ref().unwrap().campaign().unwrap();
        content
            .map
            .factions
            .iter()
            .map(|f| abyssal_world::campaign::reputation::value(c, f))
            .collect::<Vec<_>>()
    };
    let before = reputation(&round);
    round.sim.ai_report_attack(guard, Some(me), 30.0);
    run(&mut round, &content, 60);
    assert_eq!(before, reputation(&round));
    // The jump resets the action: the fight is over.
    run(&mut round, &content, 180);
    assert_eq!(round.sim.ai_combat(guard), None);
}

/// A New Game session at a location whose first suitable connection leads to
/// another outpost, with these missions offered there and selected on the
/// map as the player does it.
fn voyage(
    content: &RoundContent,
    scratch: &Scratch,
    missions: &[&str],
) -> (GameSession, usize, usize) {
    use abyssal_world::map::missions::unlock_by_identifier;
    use abyssal_world::map::selection::{ListedKind, listed, select_mission};
    let mut s = new_session(content, scratch, "abyssal");
    let map = &mut s.map;
    let outpost = |map: &abyssal_world::map::CampaignMap, l: usize| {
        map.locations[l].has_outpost(&content.map, map.radiation.as_ref())
            && !map.locations[l].is_type("abandoned")
    };
    let (c, from, to) = map
        .connections
        .iter()
        .enumerate()
        .map(|(i, c)| (i, c.locations[0], c.locations[1]))
        .find(|(_, a, b)| outpost(map, *a) && outpost(map, *b))
        .expect("two outposts in a row");
    map.current_location = Some(from);
    map.selected_connection = Some(c);
    map.selected_location = Some(to);
    map.locations[from].missions.clear();
    map.locations[to].missions.clear();
    let mut rng = abyssal_core::random::MtRandom::from_u32(4);
    for id in missions {
        unlock_by_identifier(map, &content.map, from, id, Some(c), &mut rng).expect("unlocked");
    }
    let offered: Vec<_> = listed(map, from, to)
        .into_iter()
        .filter(|(_, k)| *k == ListedKind::Main)
        .collect();
    assert_eq!(offered.len(), missions.len());
    for (r, _) in offered {
        assert!(select_mission(map, r, to, true, 9));
    }
    (s, from, to)
}

/// Brings the submarine to the end of the level with the player in the
/// outpost there, and ends the round.
fn arrive(round: &mut BuiltRound, content: &RoundContent) -> abyssal_world::campaign::RoundSummary {
    use abyssal_world::campaign::round_state::refresh_transition;
    use abyssal_world::campaign::transition::TransitionKind;
    let main = round.info.main_sub;
    let level = round.level.level.clone().expect("level");
    let p = round.sim.physics().submarine_world_position(main).unwrap();
    // The exit is the outpost's centre: stop below it, within the distance.
    let to = [level.end_exit.x as f32, level.end_exit.y as f32 - 3000.0];
    round.sim.move_submarine(main, [to[0] - p[0], to[1] - p[1]]);
    let end = round.level.end_outpost.expect("an outpost at the end");
    let points: Vec<[f32; 2]> = round
        .sim
        .waypoints()
        .iter()
        .filter(|w| w.sub == end)
        .map(|w| round.sim.spawn_point_position(w))
        .collect();
    let me = round.info.controlled.expect("controlled");
    let inside = points.into_iter().any(|at| {
        round.sim.teleport_character(me, at);
        round.sim.tick();
        round
            .sim
            .character_brief(me)
            .is_some_and(|b| b.sub == Some(end))
    });
    assert!(inside, "the player is in the end outpost");
    refresh_transition(&mut round.view(), content);
    assert_eq!(round.campaign.available.kind, TransitionKind::Next);
    let builder = RoundBuilderImpl::new(std::sync::Arc::new(content.clone()));
    let out = builder
        .end_round(round, TransitionKind::Next, false)
        .expect("the round ends");
    let save = out.save.expect("saved");
    save.payload
        .write(&save.path.clone(), false)
        .expect("written");
    for m in &out.summary.missions {
        eprintln!(
            "  {:?} {:?} {:?} {:?}",
            m.header, m.state, m.reputation, m.texts
        );
        for t in m.texts.iter().chain([&m.header]) {
            assert!(!t.contains('['), "an unfilled variable: {t}");
        }
    }
    out.summary
}

fn balance(s: &GameSession) -> i32 {
    s.campaign().expect("campaign").wallet.balance
}

/// Two cargo missions to one place: the crates fill the shelves, the reward
/// per crate is paid on arrival, the summary names it, the save has it.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn cargo_is_delivered() {
    use abyssal_world::missions::Runtime;
    let content = content();
    let scratch = Scratch::new("missions-cargo");
    let (session, from, _) = voyage(
        &content,
        &scratch,
        &["cargomeditems", "cargoconstructionminerals"],
    );
    let before = balance(&session);
    let mut round =
        start_campaign_round(&content, session, &JobContext::detached()).expect("round");
    let rewards: Vec<i32> = round
        .campaign
        .missions
        .list
        .iter()
        .map(|m| {
            let Runtime::Cargo(c) = &m.runtime else {
                panic!("a cargo mission");
            };
            let on_shelves = c.plan.crates.iter().filter(|c| c.1.is_some()).count();
            eprintln!(
                "{}: {} crates ({on_shelves} on shelves) of {}, {} items, {:?} per crate",
                m.mission.prefab.identifier,
                c.plan.crates.len(),
                c.plan.max,
                c.items.len(),
                c.plan.per_crate
            );
            assert!(!c.items.is_empty());
            m.reward(1.0).expect("a reward").total
        })
        .collect();
    let (notices, _) = run(&mut round, &content, 60);
    let boxes: Vec<_> = notices
        .iter()
        .filter_map(|n| match n {
            RoundNotice::Box(b) => Some(b),
            _ => None,
        })
        .collect();
    for b in &boxes {
        eprintln!("  box {:?}: {:?}", b.header, b.text);
        assert!(!b.header.is_empty() && !b.text.contains('['));
    }
    assert_eq!(boxes.len(), 2, "a start message each");
    let experience = |r: &BuiltRound| {
        let c = r.session.as_ref().unwrap().campaign().unwrap();
        c.crew.characters[0].experience_points
    };
    let xp = experience(&round);
    let summary = arrive(&mut round, &content);
    assert_eq!(summary.missions.len(), 2);
    assert!(summary.missions.iter().all(|m| m.state == Some(true)));
    let session = round.session.as_ref().unwrap();
    assert_eq!(balance(session) - before, rewards.iter().sum::<i32>());
    assert!(experience(&round) > xp, "experience for the crew");
    assert_eq!(session.map.locations[from].missions.available().count(), 0);
    assert!(round.sim.items_with_tag("cargomission").is_empty());
    let path = session.save_path.clone();
    let loaded = GameSession::load(&path, &path, &content, 5).expect("loads");
    assert_eq!(balance(&loaded), balance(session));
    assert_eq!(experience(&round), {
        let c = loaded.campaign().unwrap();
        c.crew.characters[0].experience_points
    });
}

/// A hunt: the monsters wait far away, wake up near the submarine, their
/// death completes the mission and it pays.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn monsters_are_hunted_down() {
    use abyssal_world::missions::Runtime;
    let content = content();
    let scratch = Scratch::new("missions-monster");
    let (session, ..) = voyage(&content, &scratch, &["killcrawlerswarm1"]);
    let before = balance(&session);
    let mut round =
        start_campaign_round(&content, session, &JobContext::detached()).expect("round");
    let Runtime::Monster(m) = &round.campaign.missions.list[0].runtime else {
        panic!("a monster mission");
    };
    let monsters = m.monsters.clone();
    eprintln!("{} monsters at {:?}", monsters.len(), m.positions);
    assert!(monsters.len() > 1);
    run(&mut round, &content, 30);
    let markers = round.sim.mission_markers().to_vec();
    eprintln!("markers {markers:?}");
    assert!(!markers.is_empty() && !markers[0].label.is_empty());
    let main = round.info.main_sub;
    let at = round.sim.mission_creature(monsters[0]).position;
    let p = round.sim.physics().submarine_world_position(main).unwrap();
    round
        .sim
        .move_submarine(main, [at[0] - p[0] + 6000.0, at[1] - p[1]]);
    run(&mut round, &content, 120);
    let awake = monsters
        .iter()
        .filter(|m| round.sim.character(**m).is_some_and(|c| c.0.enabled))
        .count();
    assert_eq!(awake, monsters.len(), "they wake up");
    assert_eq!(round.campaign.missions.list[0].mission.state, 0);
    for m in &monsters {
        round.sim.kill_character(*m);
    }
    run(&mut round, &content, 5);
    assert_eq!(round.campaign.missions.list[0].mission.state, 1);
    let summary = arrive(&mut round, &content);
    assert_eq!(summary.missions[0].state, Some(true));
    let paid = balance(round.session.as_ref().unwrap()) - before;
    assert_eq!(
        paid,
        content
            .map
            .missions
            .get("killcrawlerswarm1")
            .unwrap()
            .reward
    );
}

/// Passengers from the outpost's NPC sets come along; alive they pay, dead
/// they fail the mission. Prisoners wear their cuffs, terrorists hide.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn passengers_travel_along() {
    use abyssal_content::jobs::Team;
    use abyssal_world::missions::Runtime;
    let content = content();
    let play = |name: &str, id: &str, check: &dyn Fn(&mut BuiltRound, &[EntityId])| {
        let scratch = Scratch::new(name);
        let (session, from, _) = voyage(&content, &scratch, &[id]);
        let before = balance(&session);
        let mut round =
            start_campaign_round(&content, session, &JobContext::detached()).expect("round");
        let Runtime::Escort(e) = &round.campaign.missions.list[0].runtime else {
            panic!("an escort mission");
        };
        let all = e.characters.clone();
        for c in &all {
            let info = round.sim.character_info(*c).expect("an info");
            eprintln!(
                "{id}: {} ({:?}), {} items",
                info.name,
                info.job.as_ref().map(|j| j.identifier().to_owned()),
                round.sim.carried_items(*c).len()
            );
        }
        assert!(!all.is_empty());
        run(&mut round, &content, 120);
        check(&mut round, &all);
        run(&mut round, &content, 5);
        let summary = arrive(&mut round, &content);
        let s = round.session.as_ref().unwrap();
        let left = s.map.locations[from].missions.available().count();
        assert_eq!(left, 0, "over either way");
        assert_eq!(s.campaign().unwrap().crew.characters.len(), 1);
        (summary.missions[0].state, balance(s) - before)
    };
    let reward = |id: &str| content.map.missions.get(id).unwrap().reward;
    let aboard = |r: &mut BuiltRound, all: &[EntityId]| {
        for c in all {
            let b = r.sim.character_brief(*c).unwrap();
            assert!(b.alive && b.sub == Some(r.info.main_sub), "{b:?}");
            assert_eq!(b.team, Team::FriendlyNpc);
        }
    };
    assert_eq!(
        play("escort1", "escort1", &aboard),
        (Some(true), reward("escort1"))
    );
    let dead = |r: &mut BuiltRound, all: &[EntityId]| {
        r.sim.kill_character(all[0]);
    };
    assert_eq!(play("escort-dead", "escort1", &dead), (Some(false), 0));
    // The prisoner's handcuffs lock its hands and it stays calm.
    let cuffed = |r: &mut BuiltRound, all: &[EntityId]| {
        assert!(all.iter().any(|c| r.sim.hands_locked(*c)), "handcuffs");
        aboard(r, all);
    };
    assert_eq!(
        play("prisoners", "escort3", &cuffed),
        (Some(true), reward("escort3"))
    );
    play("terrorists", "escort4", &aboard);
}

/// The first voyage's task "move the submarine" (`event-actions.md` §7): it
/// is done once the submarine is more than 40 m from every outpost
/// (reported from play 2026-12-22).
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn leaving_the_outpost_completes_the_move_task() {
    const TASK: &str = "tutorial.campaign.objective_move";
    let content = content();
    let scratch = Scratch::new("move-task");
    let (session, _, _) = voyage(&content, &scratch, &[]);
    let mut round =
        start_campaign_round(&content, session, &JobContext::detached()).expect("round");
    let main = round.info.main_sub;
    let task = |r: &BuiltRound| {
        let list = r.sim.event_snapshot().objectives;
        list.iter().find(|o| o.id == TASK).map(|o| o.completed)
    };
    round
        .sim
        .start_event("campaign_tutorial_onmission")
        .expect("event");
    run(&mut round, &content, 60);
    assert_eq!(task(&round), Some(false), "still at the outpost");
    let place = |r: &BuiltRound, s: usize| r.sim.physics().submarine_world_position(s);
    let start = place(&round, main).expect("the submarine");
    eprintln!(
        "main {start:?}, outposts {:?} {:?}",
        round.level.start_outpost.and_then(|o| place(&round, o)),
        round.level.end_outpost.and_then(|o| place(&round, o))
    );
    for step in 1..=20 {
        round.sim.move_submarine(main, [600.0, 0.0]);
        run(&mut round, &content, 10);
        eprintln!("{step}: {:?} {:?}", place(&round, main), task(&round));
        if task(&round) == Some(true) {
            return;
        }
    }
    panic!("not completed: {:?}", round.sim.event_round_debug());
}

/// The first outpost's lessons (`round-flow.md` §7.6): once there is a
/// mission and fuel was bought, nothing is left to do, although the last
/// objective, "leave the station", never gets its tick; the button to leave
/// appears where the character stands, in the station (reported from play
/// 2026-12-22 and 2026-12-24), and stays aboard.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_way_out_opens_after_the_first_lessons() {
    use abyssal_content::jobs::Team;
    use abyssal_world::store::PurchasedLine;
    let content = content();
    let scratch = Scratch::new("lessons");
    let crew = [("captain", "Ann"), ("engineer", "Bo")];
    let session = session_with(&content, &scratch, "abyssal", &crew);
    let mut r = start_campaign_round(&content, session, &JobContext::detached()).expect("round");
    let me = r.info.controlled.expect("me");
    let left = |r: &BuiltRound| {
        let list = r.sim.event_snapshot().objectives;
        list.iter()
            .filter(|o| o.can_be_completed && !o.completed)
            .map(|o| o.id.replace("tutorial.campaign.objective_", ""))
            .collect::<Vec<_>>()
    };
    // The engineer explains; then the manager has work.
    for _ in 0..40 {
        for u in run(&mut r, &content, 30).1 {
            if let EventUi::Conversation { id, .. } = u {
                r.sim.event_conversation_response(id, 0);
                r.sim.event_conversation_closed();
            }
        }
    }
    let all = [
        "missions",
        "supplies",
        "supplies_fuelrods",
        "supplies_weldingfuel",
    ];
    assert_eq!(left(&r), all);
    let mut npcs = r.info.npcs.iter();
    let manager = npcs.find(|(_, p)| p.starts_with("outpostmanager"));
    let manager = manager.map(|(id, _)| *id).expect("a manager");
    talk(&mut r, &content, manager);
    assert_eq!(left(&r), all[1..]);
    for item in ["fuelrod", "weldingfueltank"] {
        let line = PurchasedLine {
            item: item.to_owned(),
            quantity: 1,
            immediate: true,
            delivered: true,
            buyer: 0,
            saved: None,
        };
        let trade = &mut r.session.as_mut().expect("a campaign").trade;
        trade.purchased.push(("merchant".to_owned(), vec![line]));
    }
    run(&mut r, &content, 300);
    assert!(left(&r).is_empty(), "{:?}", left(&r));
    let list = r.sim.event_snapshot().objectives;
    assert!(list.iter().any(|o| !o.completed), "leave the station");
    let button = |r: &BuiltRound| r.campaign.button.as_ref().map(|(key, _)| *key);
    let main = r.info.main_sub;
    // Where the others work: not in the airlock.
    let station = r.level.start_outpost.expect("a station");
    let here = r.sim.character_brief(manager).expect("a manager").position;
    assert!(r.sim.teleport_character(me, here));
    run(&mut r, &content, 60);
    assert_eq!(r.sim.character_brief(me).and_then(|b| b.sub), Some(station));
    assert_eq!(button(&r), Some("LeaveLocation"), "in the station");
    // Not where nobody is a friend.
    r.sim.set_outpost_team(station, Team::None);
    run(&mut r, &content, 60);
    assert_eq!(button(&r), None, "in a hostile one");
    let point = r.sim.waypoints().iter().find(|p| p.sub == main).cloned();
    let aboard = r.sim.spawn_point_position(&point.expect("a point aboard"));
    assert!(r.sim.teleport_character(me, aboard));
    run(&mut r, &content, 60);
    assert_eq!(button(&r), Some("LeaveLocation"), "aboard");
}

/// Every text of every mission has all its variables filled in (reported
/// from play 2026-12-23: mineral missions showed theirs). Those of the
/// player-versus-player missions wait for multiplayer.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn no_mission_text_shows_a_variable() {
    use abyssal_content::missions::MissionClass;
    use abyssal_world::map::missions::Mission;
    use abyssal_world::missions::texts;

    let content = content();
    let scratch = Scratch::new("mission-texts");
    let session = new_session(&content, &scratch, "abyssal");
    let t = |k: &str| content.texts.lookup(k);
    let mut minerals = 0;
    for p in &content.map.missions.prefabs {
        if p.class == Some(MissionClass::Combat) {
            continue;
        }
        let m = Mission::new(p, [0, 1]);
        let reward = Some(texts::Reward {
            total: 1500,
            cargo: None,
        });
        let fill = |s: &str| texts::fill(&content.texts, &session.map, &m, reward, s);
        let mut all = vec![
            texts::name(&t, p),
            texts::description(&content, &session.map, &m, reward),
            fill(&p.success_text(&t)),
            fill(&p.failure_text(&t)),
        ];
        all.extend(
            p.sonar_label_text(&t)
                .map(|s| fill(&texts::plain(&t, p, s))),
        );
        all.extend(p.message_texts(&t).into_iter().map(|(_, s)| fill(&s)));
        for s in &all {
            assert!(!s.contains('['), "{}: {s}", p.identifier);
        }
        if p.class == Some(MissionClass::Mineral) {
            minerals += 1;
            eprintln!("{}: {}", all[0], all[1]);
        }
    }
    assert!(minerals > 3, "{minerals}");
}
