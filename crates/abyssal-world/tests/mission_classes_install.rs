// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Vanilla missions of the classes that play in the level
//! (`docs/specs/missions.md` §7.1, §7.4–§7.7, §7.10, §7.11, §7.14): each is
//! started in a generated level, then won and lost. The player's part (to
//! dive somewhere, to shoot) is done by the test. Run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test
//! mission_classes_install -- --ignored --nocapture --test-threads 1`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::EntityId;
use abyssal_sim::sim::EntityIndex;
use abyssal_sim::sim::interaction::ItemInteract;
use abyssal_world::campaign::round_state::{SessionSignal, update};
use abyssal_world::campaign::transition::TransitionKind;
use abyssal_world::flow::JobContext;
use abyssal_world::map::LevelData;
use abyssal_world::map::missions::{Mission, add};
use abyssal_world::missions::{self, RoundMission, Runtime};
use abyssal_world::round::{BuiltRound, RoundContent, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

mod install;
use install::{Scratch, content};

/// Where a mission is played.
#[derive(Clone, Copy)]
enum Where {
    /// On the connection that suits the mission's difficulty best.
    Way,
    /// The same, with a beacon station.
    Beacon,
    /// At an abandoned outpost.
    Abandoned,
}

fn new_session(content: &RoundContent, scratch: &Scratch) -> GameSession {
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
    GameSession::new_campaign(setup, content, 1).expect("session")
}

/// A round with this mission alone.
fn play(content: &RoundContent, scratch: &Scratch, id: &str, place: Where) -> BuiltRound {
    let mut s = new_session(content, scratch);
    let prefab = content.map.missions.get(id).expect(id);
    let map = &mut s.map;
    let fits = |l: &LevelData| {
        let [min, max] = prefab.level_difficulty;
        min as f32 <= l.difficulty && l.difficulty <= max as f32
    };
    let ends = match place {
        Where::Abandoned => {
            let l = (0..map.locations.len())
                .find(|&l| map.locations[l].is_type("abandoned"))
                .expect("an abandoned outpost");
            map.selected_connection = None;
            map.selected_location = None;
            [l, l]
        }
        _ => {
            let c = map
                .connections
                .iter()
                .position(|c| c.level.as_ref().is_some_and(fits))
                .expect("a level of the difficulty");
            let [a, b] = map.connections[c].locations;
            if let Some(l) = map.connections[c].level.as_mut() {
                l.has_beacon_station = matches!(place, Where::Beacon);
                l.is_beacon_active = false;
            }
            map.selected_connection = Some(c);
            map.selected_location = Some(b);
            [a, b]
        }
    };
    map.current_location = Some(ends[0]);
    for l in ends {
        map.locations[l].missions.clear();
    }
    let mut m = Mission::new(prefab, ends);
    m.selected = true;
    add(map, ends[0], m);
    let round = start_campaign_round(content, s, &JobContext::detached()).expect("round");
    let level = round.level.level.as_ref();
    eprintln!(
        "{id}: {} {:.0}",
        level.map_or("-", |l| l.biome.as_str()),
        round
            .campaign
            .level
            .data
            .as_ref()
            .map_or(0.0, |d| d.difficulty)
    );
    eprintln!(
        "  ruins {} at {:?}, {} wrecks, warnings {:?}",
        level.map_or(0, |l| l.ruins.len()),
        level.map(|l| l.ruin_positions.clone()),
        level.map_or(0, |l| l.contents.wrecks.len()),
        round.level.warnings
    );
    round
}

fn run(round: &mut BuiltRound, content: &RoundContent, ticks: usize) {
    for _ in 0..ticks {
        round.sim.tick();
        update(&mut round.view(), content, 1.0 / 60.0);
    }
}

fn mission<'a>(round: &'a BuiltRound, id: &str) -> &'a RoundMission {
    round
        .campaign
        .missions
        .list
        .iter()
        .find(|m| m.mission.prefab.identifier == id)
        .expect(id)
}

/// Ends the round's missions: (completed, failed, what the wallet gained).
fn end(round: &mut BuiltRound, content: &RoundContent, id: &str) -> (bool, bool, i32) {
    let balance = |r: &BuiltRound| {
        let s = r.session.as_ref().unwrap();
        s.campaign().unwrap().wallet.balance
    };
    let before = balance(round);
    missions::end(&mut round.view(), content, TransitionKind::Next);
    let gained = balance(round) - before;
    let m = &mission(round, id).mission;
    eprintln!(
        "  state {}: completed {} failed {} +{gained} mk",
        m.state, m.completed, m.failed
    );
    (m.completed, m.failed, gained)
}

/// The submarine goes to the end of the level.
fn go_to_the_end(round: &mut BuiltRound) {
    let main = round.info.main_sub;
    let level = round.level.level.clone().unwrap();
    let p = round.sim.physics().submarine_world_position(main).unwrap();
    let to = [level.end_exit.x as f32, level.end_exit.y as f32 - 3000.0];
    round.sim.move_submarine(main, [to[0] - p[0], to[1] - p[1]]);
}

fn cargo(round: &BuiltRound) -> Vec<EntityId> {
    let c = round.sim.cargo_containers(round.info.main_sub);
    c.iter().map(|c| c.item).collect()
}

/// Brings an item home: into the crew's hands or the submarine's cargo.
fn bring(round: &mut BuiltRound, item: EntityId) {
    let me = round.info.controlled.unwrap();
    if round.sim.pick_item(me, item) {
        return;
    }
    let boxes = cargo(round);
    let stored = boxes.into_iter().any(|c| round.sim.put_into(c, item));
    assert!(stored, "{:?} fits nowhere", round.sim.mission_item(item));
}

fn salvage(id: &str, place: &str) {
    let content = content();
    let scratch = Scratch::new(&format!("class-{id}"));
    let mut r = play(&content, &scratch, id, Where::Way);
    let items = |r: &BuiltRound| match &mission(r, id).runtime {
        Runtime::Salvage(s) => s.items().collect::<Vec<_>>(),
        o => panic!("{o:?}"),
    };
    let list = items(&r);
    assert!(!list.is_empty(), "{id} has items");
    eprintln!("  {} items", list.len());
    for (n, &i) in list.iter().enumerate() {
        let at = r.sim.mission_item(i).unwrap();
        let sub = at.sub.map(|s| r.records.submarines[s].sub_type.clone());
        if n < 2 {
            eprintln!("  item at {:?} in {sub:?}", at.position);
        }
        match place {
            "" => assert_eq!(sub, None),
            p => assert!(sub.is_some_and(|s| s.eq_ignore_ascii_case(p))),
        }
    }
    assert!(!missions::markers(&r.view(), &content).is_empty(), "marked");
    run(&mut r, &content, 5);
    assert_eq!(mission(&r, id).mission.state, 0);
    // Crates stay packed.
    let loose = |i: &EntityId| {
        let container = r.sim.mission_item(*i).and_then(|i| i.container);
        container.is_none_or(|c| !list.contains(&c))
    };
    for i in list.iter().copied().filter(loose).collect::<Vec<_>>() {
        bring(&mut r, i);
    }
    run(&mut r, &content, 5);
    assert!(mission(&r, id).mission.state > 0, "retrieved");
    let (done, failed, gained) = end(&mut r, &content, id);
    assert!(done && !failed && gained > 0);

    // Left where it lies.
    let mut r = play(&content, &scratch, id, Where::Way);
    run(&mut r, &content, 5);
    let (done, _, gained) = end(&mut r, &content, id);
    assert!(!done && gained == 0);
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn artifacts_of_caves() {
    salvage("salvageartifactcave", "");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn artifacts_of_the_abyss() {
    salvage("salvageartifactabyss", "");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn artifacts_of_ruins() {
    salvage("salvageartifactruins", "ruin");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn terminals_of_wrecks() {
    salvage("salvagewreck1", "wreck");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn lost_cargo_of_wrecks() {
    salvage("lostcargo", "wreck");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_nest_in_a_cave() {
    let id = "crawlernest";
    let content = content();
    let scratch = Scratch::new("class-nest");
    let eggs = |r: &BuiltRound| match &mission(r, id).runtime {
        Runtime::Nest(n) => (n.items(), n.position),
        o => panic!("{o:?}"),
    };
    let mut r = play(&content, &scratch, id, Where::Way);
    let (list, at) = eggs(&r);
    assert!(!list.is_empty());
    let before = r.sim.character_briefs().len();
    let me = r.info.controlled.unwrap();
    r.sim.teleport_character(me, at);
    run(&mut r, &content, 5);
    let guards = r.sim.character_briefs().len() - before;
    eprintln!("  {} eggs, {guards} guards", list.len());
    assert!(guards > 0, "the nest is defended");
    for &e in &list {
        r.sim.set_item_condition(e, 0.0);
    }
    run(&mut r, &content, 5);
    // The submarine still lies at the start exit: 2 at once.
    assert!(mission(&r, id).mission.state >= 1);
    go_to_the_end(&mut r);
    run(&mut r, &content, 5);
    let (done, failed, gained) = end(&mut r, &content, id);
    assert!(done && !failed && gained > 0);

    let mut r = play(&content, &scratch, id, Where::Way);
    run(&mut r, &content, 5);
    let (done, failed, gained) = end(&mut r, &content, id);
    assert!(!done && !failed && gained == 0, "untouched: next time");
}

fn minerals(id: &str) {
    let content = content();
    let scratch = Scratch::new(&format!("class-{id}"));
    let grown = |r: &BuiltRound| match &mission(r, id).runtime {
        Runtime::Mineral(m) => m
            .resources
            .iter()
            .flat_map(|x| x.grown.clone())
            .collect::<Vec<_>>(),
        o => panic!("{o:?}"),
    };
    let collect = |scratch: &Scratch| {
        let mut r = play(&content, scratch, id, Where::Way);
        let list = grown(&r);
        assert!(!list.is_empty());
        eprintln!("  {} resources", list.len());
        assert!(!missions::markers(&r.view(), &content).is_empty(), "marked");
        run(&mut r, &content, 5);
        assert_eq!(mission(&r, id).mission.state, 0);
        for &i in &list {
            bring(&mut r, i);
        }
        run(&mut r, &content, 5);
        assert!(mission(&r, id).mission.state >= 1);
        (r, list)
    };
    let (mut r, _) = collect(&scratch);
    go_to_the_end(&mut r);
    run(&mut r, &content, 5);
    let (done, failed, gained) = end(&mut r, &content, id);
    assert!(done && !failed && gained > 0);

    let (mut r, list) = collect(&scratch);
    for i in list {
        r.sim.remove_mission_item(i);
    }
    let (done, failed, gained) = end(&mut r, &content, id);
    assert!(!done && failed && gained == 0, "lost on the way");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn minerals_on_the_way() {
    minerals("quartzcollection");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn minerals_of_caves() {
    minerals("galenacollection");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_beacon_station_is_switched_on() {
    let id = "beacon";
    let content = content();
    let scratch = Scratch::new("class-beacon");
    let mut r = play(&content, &scratch, id, Where::Beacon);
    assert!(r.sim.beacon_station().is_some(), "the level has a station");
    assert!(!missions::markers(&r.view(), &content).is_empty(), "marked");
    run(&mut r, &content, 60);
    assert_eq!(mission(&r, id).mission.state, 0);
    // Repaired, fuelled and switched on.
    let station = r.sim.beacon_station().unwrap().sub;
    for (i, _) in r.sim.items_in(station) {
        r.sim.set_item_condition(i, 100.0);
    }
    r.sim.prepare_beacon_station(true);
    r.sim.power_up_outpost(station);
    let before = r.sim.character_briefs().len();
    run(&mut r, &content, 900);
    assert_eq!(mission(&r, id).mission.state, 1, "it works");
    eprintln!(
        "  the signal called {} creatures",
        r.sim.character_briefs().len() - before
    );
    let (done, failed, gained) = end(&mut r, &content, id);
    assert!(done && !failed && gained > 0);
    let data = r.session.as_ref().unwrap().round_level.as_ref().unwrap();
    assert!(data.is_beacon_active, "it stays on");

    let mut r = play(&content, &scratch, id, Where::Beacon);
    run(&mut r, &content, 5);
    let (done, failed, gained) = end(&mut r, &content, id);
    assert!(!done && !failed && gained == 0);
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_ruin_is_scanned() {
    let id = "scanruin";
    let content = content();
    let scratch = Scratch::new("class-scan");
    let state = |r: &BuiltRound| match &mission(r, id).runtime {
        Runtime::Scan(s) => (s.open(), s.items.clone()),
        o => panic!("{o:?}"),
    };
    let mut r = play(&content, &scratch, id, Where::Way);
    let (spots, items) = state(&r);
    assert_eq!(spots.len(), 3);
    let scanners: Vec<EntityId> = items
        .into_iter()
        .filter(|&i| r.sim.scanner(i).is_some())
        .collect();
    assert!(!scanners.is_empty(), "the crew has scanners");
    assert_eq!(missions::markers(&r.view(), &content).len(), 3);
    let me = r.info.controlled.unwrap();
    let home = r.sim.character_brief(me).unwrap().position;
    for (n, at) in spots.into_iter().enumerate() {
        // Carried there, put on the wall, left alone until it is done.
        let s = scanners[n % scanners.len()];
        r.sim.teleport_character(me, at);
        assert!(r.sim.pick_item(me, s) || r.sim.carried_items(me).contains(&s));
        run(&mut r, &content, 2);
        r.sim.teleport_character(me, at);
        r.sim.drop_item(s, Some(me));
        let world = r.sim.world_mut();
        let e = world.resource::<EntityIndex>().get(s).unwrap();
        world.get_mut::<ItemInteract>(e).unwrap().attached = true;
        // What hangs on a wall has no body.
        let mut physics = world.resource_mut::<abyssal_sim::sim::Physics>();
        if let Some(b) = physics.0.body(s) {
            let solver = physics.0.solver_mut();
            solver
                .set_enabled(b, false, &mut abyssal_physics::NoListener)
                .unwrap();
        }
        // Nobody survives long down there without a suit.
        r.sim.teleport_character(me, home);
        let mut left = 60 * 60;
        while state(&r).0.len() == 3 - n && left > 0 {
            run(&mut r, &content, 10);
            left -= 10;
        }
        eprintln!(
            "  place {n} {at:?}: {} s, {:?} {:?}",
            (3600 - left) / 60,
            r.sim.scanner(s),
            r.sim.mission_item(s)
        );
        assert_eq!(mission(&r, id).mission.state, n as i32 + 1);
        let e = r.sim.world().resource::<EntityIndex>().get(s).unwrap();
        r.sim
            .world_mut()
            .get_mut::<ItemInteract>(e)
            .unwrap()
            .attached = false;
    }
    let (done, failed, gained) = end(&mut r, &content, id);
    assert!(done && !failed && gained > 0);

    let mut r = play(&content, &scratch, id, Where::Way);
    run(&mut r, &content, 5);
    let (done, failed, gained) = end(&mut r, &content, id);
    assert!(!done && failed && gained == 0);
}

fn clear(id: &str) {
    let content = content();
    let scratch = Scratch::new(&format!("class-{id}"));
    let targets = |r: &BuiltRound| match &mission(r, id).runtime {
        Runtime::Eliminate(e) => (e.items.clone(), e.enemies.clone()),
        o => panic!("{o:?}"),
    };
    let mut r = play(&content, &scratch, id, Where::Way);
    run(&mut r, &content, 5);
    let (items, enemies) = targets(&r);
    eprintln!("  {} items, {} creatures", items.len(), enemies.len());
    assert!(!items.is_empty() || !enemies.is_empty());
    assert_eq!(mission(&r, id).mission.state, 0);
    for i in items {
        r.sim.set_item_condition(i, 0.0);
    }
    for c in enemies {
        r.sim.kill_character(c);
    }
    run(&mut r, &content, 5);
    assert_eq!(mission(&r, id).mission.state, 1);
    let (done, failed, gained) = end(&mut r, &content, id);
    assert!(done && !failed && gained > 0);

    let mut r = play(&content, &scratch, id, Where::Way);
    run(&mut r, &content, 5);
    let (done, _, gained) = end(&mut r, &content, id);
    assert!(!done && gained == 0);
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_ruin_is_cleared() {
    clear("clearruin");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_thalamus_is_killed() {
    clear("clearthalamus1");
}

fn outpost(id: &str) {
    let content = content();
    let scratch = Scratch::new(&format!("class-{id}"));
    let people = |r: &BuiltRound| match &mission(r, id).runtime {
        Runtime::Outpost(o) => (o.people.clone(), o.items.clone()),
        o => panic!("{o:?}"),
    };
    let mut r = play(&content, &scratch, id, Where::Abandoned);
    let (p, items) = people(&r);
    eprintln!(
        "  {} characters: {} to kill, {} to rescue; {} items to destroy",
        p.all.len(),
        p.kill.len(),
        p.rescue.len(),
        items.len()
    );
    assert!(!p.kill.is_empty() || !p.rescue.is_empty() || !items.is_empty());
    run(&mut r, &content, 5);
    assert_eq!(mission(&r, id).mission.state, 0);
    for &c in &p.kill {
        r.sim.kill_character(c);
    }
    for &i in &items {
        r.sim.set_item_condition(i, 0.0);
    }
    let home = r
        .sim
        .character_brief(r.info.controlled.unwrap())
        .unwrap()
        .position;
    for &c in &p.rescue {
        r.sim.teleport_character(c, home);
    }
    run(&mut r, &content, 5);
    assert_eq!(mission(&r, id).mission.state, 1);
    let (done, failed, gained) = end(&mut r, &content, id);
    assert!(done && !failed && gained > 0);

    // Lost: the hostages die, or the enemies are left alone.
    let mut r = play(&content, &scratch, id, Where::Abandoned);
    let (p, _) = people(&r);
    run(&mut r, &content, 5);
    for &c in &p.rescue {
        r.sim.kill_character(c);
    }
    run(&mut r, &content, 5);
    let (done, failed, gained) = end(&mut r, &content, id);
    assert!(!done && gained == 0);
    assert_eq!(failed, !p.rescue.is_empty());
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn bandits_of_an_abandoned_outpost() {
    outpost("abandonedoutposthumans");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn hostages_of_an_abandoned_outpost() {
    outpost("abandonedoutpostrescue");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn monsters_of_an_abandoned_outpost() {
    outpost("abandonedoutpostmudraptor");
}

/// The last level: the crew comes near, destroys the pylons, kills the boss,
/// everything dies with it and the campaign goes on by itself.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_end_of_the_campaign() {
    let id = "end";
    let content = content();
    let scratch = Scratch::new("class-end");
    let start = || {
        let mut s = new_session(&content, &scratch);
        let last = *s.map.end_locations.last().expect("end locations");
        s.map.current_location = Some(last);
        s.map.selected_location = None;
        s.map.selected_connection = None;
        start_campaign_round(&content, s, &JobContext::detached()).expect("round")
    };
    let fight = |r: &BuiltRound| match &mission(r, id).runtime {
        Runtime::End(e) => (
            e.boss.expect("the boss"),
            e.minions.clone(),
            e.pylons.clone(),
        ),
        o => panic!("{o:?}"),
    };
    let mut r = start();
    let (boss, minions, pylons) = fight(&r);
    eprintln!("  {} companions, {} pylons", minions.len(), pylons.len());
    assert!(!minions.is_empty() && !pylons.is_empty());
    assert_eq!(missions::markers(&r.view(), &content).len(), pylons.len());
    run(&mut r, &content, 5);
    let near = {
        let b = r.sim.character_brief(boss).unwrap().position;
        let main = r.info.main_sub;
        let p = r.sim.physics().submarine_world_position(main).unwrap();
        eprintln!(
            "  state {}, {:.0} px from the boss",
            mission(&r, id).mission.state,
            (p[0] - b[0]).hypot(p[1] - b[1])
        );
        [b[0] - 6000.0 - p[0], b[1] - p[1]]
    };
    r.sim.move_submarine(r.info.main_sub, near);
    run(&mut r, &content, 5);
    assert_eq!(mission(&r, id).mission.state, 1, "it is seen");
    for (n, &p) in pylons.iter().enumerate() {
        r.sim.set_item_condition(p, 0.0);
        run(&mut r, &content, 2);
        assert_eq!(mission(&r, id).mission.state, n as i32 + 2);
    }
    assert!(r.sim.character_brief(boss).unwrap().alive);
    run(&mut r, &content, 60 * 16);
    r.sim.kill_character(boss);
    let me = r.info.controlled.unwrap();
    let mut signal = SessionSignal::None;
    let mut ticks = 0;
    while signal == SessionSignal::None && ticks < 60 * 25 {
        if ticks % 60 == 0 {
            r.sim.revive_character(me, true);
        }
        r.sim.tick();
        signal = update(&mut r.view(), &content, 1.0 / 60.0);
        ticks += 1;
    }
    let alive = minions
        .iter()
        .filter(|&&m| r.sim.character_brief(m).is_some_and(|b| b.alive))
        .count();
    eprintln!(
        "  over after {} s: {signal:?}, {alive} companions alive",
        ticks / 60
    );
    assert_eq!(signal, SessionSignal::Transition(TransitionKind::End));
    assert!((60 * 19..=60 * 22).contains(&ticks));
    assert_eq!(alive, 0);
    let (done, failed, _) = end(&mut r, &content, id);
    assert!(done && !failed);

    let mut r = start();
    run(&mut r, &content, 5);
    let (done, _, _) = end(&mut r, &content, id);
    assert!(!done);
}
