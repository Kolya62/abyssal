// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Vanilla submarine encounters (`docs/specs/missions.md` §7.9,
//! `docs/specs/ship-command.md`): the enemy submarine is chosen, crewed and
//! commanded, and the mission is won and lost. Run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test
//! missions_pirates_install -- --ignored --nocapture --test-threads 1`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use std::time::Instant;

use abyssal_content::jobs::Team;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::ship_command::{CommandView, State, Work};
use abyssal_world::campaign::round_state::update;
use abyssal_world::campaign::transition::TransitionKind;
use abyssal_world::flow::JobContext;
use abyssal_world::map::missions::{Mission, add};
use abyssal_world::missions::encounter::{DONE, Encounter, FOUND};
use abyssal_world::missions::{self, Runtime};
use abyssal_world::round::{BuiltRound, RoundContent, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

mod install;
use install::{Scratch, content};

/// A round on the connection whose difficulty is closest to `difficulty`.
fn play(content: &RoundContent, scratch: &Scratch, id: &str, difficulty: f32) -> BuiltRound {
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
        seed: "abyssal".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: vec![("captain".to_owned(), "Ann".to_owned())],
    };
    let mut s = GameSession::new_campaign(setup, content, 1).expect("session");
    let map = &mut s.map;
    let far = |c: &abyssal_world::map::Connection| {
        c.level
            .as_ref()
            .map_or(f32::MAX, |l| (l.difficulty - difficulty).abs())
    };
    let c = (0..map.connections.len())
        .min_by(|&a, &b| far(&map.connections[a]).total_cmp(&far(&map.connections[b])))
        .unwrap();
    let ends = map.connections[c].locations;
    map.current_location = Some(ends[0]);
    map.selected_connection = Some(c);
    map.selected_location = Some(ends[1]);
    for l in ends {
        map.locations[l].missions.clear();
    }
    let mut m = Mission::new(content.map.missions.get(id).expect(id), ends);
    m.selected = true;
    add(map, ends[0], m);
    let mut r = start_campaign_round(content, s, &JobContext::detached()).expect("round");
    // As the game's view does it (`view/crew.rs`).
    let mut orders = abyssal_content::orders::OrderPrefabs::default();
    let doc = std::fs::read_to_string(root.join("Content/Orders.xml")).unwrap();
    let doc = abyssal_xml::Document::parse(doc.trim_start_matches('\u{feff}')).unwrap();
    orders.add_file(&doc.root);
    r.sim.set_order_prefabs(std::sync::Arc::new(orders));
    r
}

fn encounter<'a>(r: &'a BuiltRound, id: &str) -> (&'a Encounter, i32) {
    let m = r
        .campaign
        .missions
        .list
        .iter()
        .find(|m| m.mission.prefab.identifier == id)
        .expect(id);
    match &m.runtime {
        Runtime::Encounter(e) => (e, m.mission.state),
        o => panic!("{o:?}"),
    }
}

fn command(r: &BuiltRound, id: &str) -> CommandView {
    let c = encounter(r, id).0.command.expect("a commander");
    r.sim.ship_command(c).expect("a command")
}

/// Ticks; returns the mean and the longest one (ms).
fn run(r: &mut BuiltRound, content: &RoundContent, ticks: usize) -> [f64; 2] {
    let (mut sum, mut max) = (0.0, 0.0f64);
    for _ in 0..ticks {
        let t = Instant::now();
        r.sim.tick();
        update(&mut r.view(), content, 1.0 / 60.0);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        sum += ms;
        max = max.max(ms);
    }
    [sum / ticks as f64, max]
}

fn place(r: &BuiltRound, sub: usize) -> [f32; 2] {
    r.sim.physics().submarine_world_position(sub).unwrap()
}

fn balance(r: &BuiltRound) -> i32 {
    let s = r.session.as_ref().unwrap();
    s.campaign().unwrap().wallet.balance
}

fn describe(r: &BuiltRound, id: &str) {
    let (e, state) = encounter(r, id);
    let sub = e.sub.expect("a submarine");
    let v = command(r, id);
    eprintln!(
        "{id}: {} at {:?}, {} people, patrol {:?}, reward {}, state {state}, {:?}",
        r.records.submarines[sub].name,
        place(r, sub),
        e.crew.len(),
        e.patrol,
        e.reward,
        v.state
    );
    for (work, importance, who) in &v.duties {
        let who = who.and_then(|c| r.sim.member_state(c));
        eprintln!(
            "  {work:?} {importance:.0} {:?}",
            who.map(|m| m.job.unwrap_or_default())
        );
    }
    eprintln!("  nobody can: {:?}", v.missing);
}

/// The first minutes of a pirate vessel, and the fight's two ends.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn pirates_patrol_and_are_beaten() {
    let id = "pirate2";
    let content = content();
    let scratch = Scratch::new("pirates");
    let mut r = play(&content, &scratch, id, 40.0);
    let (e, _) = encounter(&r, id);
    let sub = e.sub.expect("a submarine");
    let crew = e.crew.clone();
    assert!(
        crew.len() >= 6,
        "captain, guards, mechanic, engineer, medic"
    );
    assert_eq!(e.reward, 4000);
    assert_eq!(r.sim.submarine_team(sub), Team::Team2);
    let level = r.level.level.clone().unwrap();
    let start = place(&r, sub);
    let p = abyssal_world::level::math::Vec2::new(start[0], start[1]);
    assert!(!level.is_inside_wall(p), "in open water");
    assert!(!missions::markers(&r.view(), &content).is_empty(), "marked");
    // Pirate walls and furniture only.
    let hidden = |l: &str| {
        let mut n = r.records.submarines[sub]
            .entities
            .iter()
            .filter(|e| e.layer.eq_ignore_ascii_case(l));
        n.clone().count() > 0 && n.all(|e| e.disabled)
    };
    assert!(hidden("Coalition") && hidden("Separatists") && !hidden("Pirates"));
    let time = run(&mut r, &content, 60 * 60);
    describe(&r, id);
    eprintln!("  {:.2} ms a tick, at most {:.1}", time[0], time[1]);
    let v = command(&r, id);
    let who = |w: fn(&Work) -> bool| v.duties.iter().find(|d| w(&d.0)).and_then(|d| d.2);
    assert!(
        who(|w| matches!(w, Work::Steer(_))).is_some(),
        "somebody steers"
    );
    assert_ne!(v.state, State::Stationary);
    let moved = {
        let p = place(&r, sub);
        (p[0] - start[0]).hypot(p[1] - start[1])
    };
    eprintln!("  it went {moved:.0} px in a minute");
    assert!(moved > 300.0, "it is on its way");
    let alive = |r: &BuiltRound| {
        crew.iter()
            .filter(|&&c| r.sim.character_brief(c).is_some_and(|b| b.alive))
            .count()
    };
    assert_eq!(alive(&r), crew.len(), "nobody died by themselves");

    // The crew comes near: found.
    let p = place(&r, sub);
    let main = r.info.main_sub;
    let q = place(&r, main);
    r.sim
        .move_submarine(main, [p[0] - 6000.0 - q[0], p[1] - q[1]]);
    run(&mut r, &content, 2);
    assert_eq!(encounter(&r, id).1, FOUND);
    // The captain falls: somebody else takes over.
    let captain = command(&r, id).commander;
    r.sim.kill_character(captain);
    run(&mut r, &content, 2);
    let next = command(&r, id).commander;
    assert!(next != captain && crew.contains(&next));
    for &c in &crew {
        r.sim.kill_character(c);
    }
    run(&mut r, &content, 2);
    assert_eq!(encounter(&r, id).1, DONE);
    let before = balance(&r);
    missions::end(&mut r.view(), &content, TransitionKind::Next);
    let m = &r.campaign.missions.list[0].mission;
    assert!(m.completed && !m.failed);
    assert_eq!(balance(&r) - before, 4000);

    // They got away.
    let mut r = play(&content, &scratch, id, 40.0);
    run(&mut r, &content, 5);
    let before = balance(&r);
    missions::end(&mut r.view(), &content, TransitionKind::Next);
    let m = &r.campaign.missions.list[0].mission;
    assert!(!m.completed && m.failed && balance(&r) == before);
}

/// Every kind of encounter and difficulty finds a place and a crew.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn every_encounter_has_its_submarine() {
    let content = content();
    let scratch = Scratch::new("encounters");
    for (id, difficulty) in [
        ("pirate1", 15.0),
        ("pirate2", 75.0),
        ("coalitionattack1", 30.0),
        // The DLC takes the vanilla ones away and brings its own.
        ("coalitiontransportfood1", 30.0),
        ("coalition_caveencounter1", 45.0),
        ("separatists_wreckencounter1", 60.0),
    ] {
        let mut r = play(&content, &scratch, id, difficulty);
        {
            let (e, _) = encounter(&r, id);
            eprintln!("{id}: {:?} {:?} {}", e.sub, e.command, e.crew.len());
        }
        run(&mut r, &content, 60 * 15);
        describe(&r, id);
        let (e, _) = encounter(&r, id);
        assert!(e.crew.len() >= 4);
        assert!(command(&r, id).duties.iter().any(|d| d.2.is_some()));
        // Friendly crews let you live, and warn you first.
        if !id.starts_with("pirate") && !id.contains("attack") {
            let sub = e.sub.unwrap();
            assert_eq!(r.sim.submarine_team(sub), Team::FriendlyNpc);
            let host = r.sim.character_brief(e.crew[0]).unwrap().position;
            let me = r.info.controlled.unwrap();
            r.sim.teleport_character(me, host);
            run(&mut r, &content, 60 * 22);
            let hostile = r.sim.ai_hostile_teams(encounter(&r, id).0.crew[1]);
            assert_eq!(hostile, [Team::Team1], "they were patient for 20 s");
        }
    }
}

/// Within reach of its enemy the crew mans the turrets and fires.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_crew_mans_its_guns() {
    use abyssal_sim::sim::weapons::WeaponEvent;
    let id = "pirate2";
    let content = content();
    let scratch = Scratch::new("pirate-guns");
    let mut r = play(&content, &scratch, id, 40.0);
    let sub = encounter(&r, id).0.sub.unwrap();
    let main = r.info.main_sub;
    let me = r.info.controlled.unwrap();
    let (p, q) = (place(&r, sub), place(&r, main));
    r.sim
        .move_submarine(main, [p[0] - 4000.0 - q[0], p[1] - q[1]]);
    let guns: Vec<_> = command(&r, id)
        .duties
        .iter()
        .filter_map(|d| match d.0 {
            Work::Gun(g) => Some(g),
            _ => None,
        })
        .collect();
    let (mut manned, mut first_shot, mut shots, mut deaths) = (0, None, 0, 0);
    for second in 0..90 {
        for _ in 0..60 {
            run(&mut r, &content, 1);
            for e in r.sim.take_weapon_events() {
                if matches!(e, WeaponEvent::Fired { item, .. } if guns.contains(&item)) {
                    first_shot.get_or_insert(second);
                    shots += 1;
                }
            }
        }
        if !r.sim.character_alive(me) {
            deaths += 1;
        }
        r.sim.revive_character(me, true);
        let v = command(&r, id);
        let now = v
            .duties
            .iter()
            .filter(|d| matches!(d.0, Work::Gun(_)) && d.2.is_some())
            .count();
        manned = manned.max(now);
        if second % 15 == 14 {
            describe(&r, id);
        }
    }
    eprintln!(
        "  {manned} guns manned, {shots} shots, the first after {first_shot:?} s, {deaths} deaths"
    );
    assert!(
        command(&r, id).missing.is_empty(),
        "the AI knows every order"
    );
    assert!(manned > 0, "somebody is at a gun");
    assert!(shots > 0, "and shoots");
}

/// `ship-command.md` §7: pirates close to the player's submarine send their
/// best shots over in boarding pods.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn pirates_come_aboard_in_pods() {
    use abyssal_sim::sim::weapons::WeaponEvent;
    let id = "pirate2";
    let content = content();
    let scratch = Scratch::new("pirate-pods");
    let mut r = play(&content, &scratch, id, 40.0);
    let sub = encounter(&r, id).0.sub.unwrap();
    let main = r.info.main_sub;
    let me = r.info.controlled.unwrap();
    let (p, q) = (place(&r, sub), place(&r, main));
    r.sim
        .move_submarine(main, [p[0] - 4000.0 - q[0], p[1] - q[1]]);
    let anchored = place(&r, main);
    let launchers = r.sim.items_with_tag("boardinglauncher");
    assert!(!launchers.is_empty());
    let mut boarders = Vec::new();
    let (mut launched, mut aboard) = (None, None);
    for second in 0..300 {
        for _ in 0..60 {
            run(&mut r, &content, 1);
            for e in r.sim.take_weapon_events() {
                if matches!(e, WeaponEvent::Fired { item, .. } if launchers.contains(&item)) {
                    launched.get_or_insert(second);
                    eprintln!("  {second} s: a pod leaves");
                }
            }
        }
        r.sim.revive_character(me, true);
        // Nobody steers the player's submarine. It stays at its depth with its
        // middle below the launcher: near its ends the original's rough
        // check (`ship-command.md` §7) also launches pods that miss.
        let now = place(&r, main);
        let above = launchers
            .first()
            .and_then(|&l| r.sim.item_world_position(l))
            .map_or(anchored[0], |l| l[0]);
        r.sim
            .move_submarine(main, [above - now[0], anchored[1] - now[1]]);
        for c in command(&r, id).boarders {
            if !boarders.contains(&c) {
                boarders.push(c);
            }
        }
        if second % 20 == 0 {
            let v = command(&r, id);
            for &b in &boarders {
                eprintln!(
                    "  {second} s {:?}: {b:?} at {:?} sub {:?} {}",
                    v.state,
                    r.sim.npc_position(b),
                    r.sim.member_state(b).map(|m| m.sub),
                    r.sim.ai_debug(b)
                );
            }
        }
        if boarders
            .iter()
            .any(|&b| r.sim.member_state(b).and_then(|m| m.sub) == Some(main))
        {
            aboard = Some(second);
            break;
        }
    }
    eprintln!("  {boarders:?}: launched after {launched:?} s, aboard after {aboard:?} s");
    assert!(launched.is_some(), "a pod leaves");
    assert!(aboard.is_some(), "somebody gets in");
}
