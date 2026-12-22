// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The end of the campaign with the install's content, from the last level
//! into the first round of the next run (`docs/specs/round-flow.md` §15,
//! `docs/specs/campaign-map.md` §10.6). Run with `ABYSSAL_GAME_DIR=<install>
//! cargo test -p abyssal-world --test campaign_end_install -- --ignored
//! --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_formats::save::session::MetaValue;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_world::campaign::round_state::{SessionSignal, update};
use abyssal_world::campaign::transition::TransitionKind;
use abyssal_world::campaign::{ending, reputation};
use abyssal_world::flow::{FlowCommand, FlowState, JobMode, RoundFlow, RoundMode};
use abyssal_world::map::LevelType;
use abyssal_world::missions::Runtime;
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent};
use abyssal_world::session::{GameSession, NewCampaignSetup};

mod install;
use install::{Scratch, content};

const STORY: &str = "story.told";

/// A campaign that reached the last level, written to `path`.
fn write_save(content: &RoundContent, path: &Path) {
    let root = GameInstall::discover(None)
        .expect("set ABYSSAL_GAME_DIR")
        .root;
    let sub = CaseInsensitiveResolver::new()
        .resolve(&root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let setup = NewCampaignSetup {
        sub,
        save_path: path.to_path_buf(),
        seed: "abyssal".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: vec![("captain".to_owned(), "Ann".to_owned())],
    };
    let mut s = GameSession::new_campaign(setup, content, 1).expect("session");
    // The crew gets its records in a first round.
    let cx = abyssal_world::flow::JobContext::detached();
    let mut round = abyssal_world::round::start_campaign_round(content, s, &cx).expect("round");
    s = round.session.take().unwrap();
    // Long travels.
    let map = &mut s.map;
    for i in 0..map.locations.len() {
        map.discover(i);
        map.visit(i, true, true, false);
        map.locations[i].turns_in_radiation = 3;
    }
    for c in &mut map.connections {
        c.passed = true;
        c.locked = false;
    }
    if let Some(r) = &mut map.radiation {
        r.amount += 500.0;
    }
    map.current_location = map.end_locations.last().copied();
    map.selected_location = None;
    map.selected_connection = None;
    let c = s.campaign_mut().unwrap();
    for f in &content.map.factions {
        reputation::set(c, f, f.min_reputation);
    }
    c.metadata.set(STORY, MetaValue::Bool(true));
    c.metadata.set("upgrade.engine.power", MetaValue::Int(2));
    c.wallet.balance = 4321;
    c.stats.total_passed_levels = 77;
    s.round_level = None;
    s.prepare_for_save(content, 0);
    s.save_request(false)
        .payload
        .write(path, false)
        .expect("save");
}

type Flow = RoundFlow<RoundBuilderImpl>;

fn wait(flow: &mut Flow, done: impl Fn(&mut Flow) -> bool) {
    let started = Instant::now();
    while !done(flow) {
        assert!(started.elapsed() < Duration::from_secs(900), "it hangs");
        std::thread::sleep(Duration::from_millis(20));
        flow.poll();
    }
}

fn wait_ready(flow: &mut Flow) {
    let ready = FlowState::LoadingRound {
        mode: RoundMode::Campaign,
        ready: true,
    };
    wait(flow, |f| {
        assert_ne!(f.state(), FlowState::MainMenu, "{:?}", f.take_events());
        f.state() == ready
    });
    flow.command(FlowCommand::RoundShown).unwrap();
}

/// Destroys the pylons, kills the boss and waits for the end.
fn win(r: &mut BuiltRound, content: &RoundContent) {
    let (boss, pylons) = r
        .campaign
        .missions
        .list
        .iter()
        .find_map(|m| match &m.runtime {
            Runtime::End(e) => Some((e.boss.expect("the boss"), e.pylons.clone())),
            _ => None,
        })
        .expect("the end mission");
    let main = r.info.main_sub;
    let b = r.sim.character_brief(boss).unwrap().position;
    let p = r.sim.physics().submarine_world_position(main).unwrap();
    r.sim
        .move_submarine(main, [b[0] - 6000.0 - p[0], b[1] - p[1]]);
    for p in pylons {
        r.sim.set_item_condition(p, 0.0);
    }
    let me = r.info.controlled.unwrap();
    for tick in 0..60 * 60 {
        if tick == 30 {
            r.sim.kill_character(boss);
        }
        if tick % 30 == 0 {
            r.sim.revive_character(me, true);
        }
        r.sim.tick();
        let signal = update(&mut r.view(), content, 1.0 / 60.0);
        if signal != SessionSignal::None {
            assert_eq!(signal, SessionSignal::Transition(TransitionKind::End));
            r.sim.apply_affliction(me, "bleeding", 20.0, Some(0), true);
            return;
        }
    }
    panic!("the level does not end");
}

/// What `campaign-map.md` §10.6 promises of the reset campaign.
fn assert_reset(s: &GameSession, content: &RoundContent) {
    let map = &s.map;
    assert_eq!(map.current_location, map.start_location);
    assert_eq!(
        (map.selected_location, map.selected_connection),
        (None, None)
    );
    assert_eq!(map.discovered, [map.start_location.unwrap()]);
    for (i, c) in map.connections.iter().enumerate() {
        let level = c.level.as_ref().unwrap();
        let biome = content.map.biome(c.biome.as_deref().unwrap()).unwrap();
        assert!(!c.passed && !level.is_beacon_active, "connection {i}");
        assert!((level.difficulty - biome.adjusted_max_difficulty()).abs() < 0.001);
        assert!(!c.locked, "opened gates stay open");
    }
    for l in &map.locations {
        let level = l.level.as_ref().unwrap();
        let biome = content.map.biome(l.biome.as_deref().unwrap()).unwrap();
        assert!((level.difficulty - biome.adjusted_max_difficulty()).abs() < 0.001);
        assert_eq!(l.turns_in_radiation, 0);
        assert!(level.event_history.is_empty());
    }
    if let (Some(r), Some(p)) = (&map.radiation, &content.map.params.radiation) {
        assert_eq!(r.amount, p.starting_radiation);
    }
    let c = s.campaign().unwrap();
    for f in &content.map.factions {
        let start = f.initial_reputation.trunc();
        assert_eq!(reputation::value(c, f), start, "{}", f.identifier);
    }
    assert!(c.metadata.get(STORY).is_none());
    assert_eq!(
        c.metadata.get("upgrade.engine.power"),
        Some(&MetaValue::Int(2))
    );
    assert!(c.event_log.events.is_empty());
    assert_eq!(c.stats.total_passed_levels, 77);
    assert_eq!(c.crew.characters.len(), 1, "the crew goes on");
}

fn load(path: &Path, content: &RoundContent) -> GameSession {
    GameSession::load(path, path, content, 5).expect("the save loads")
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn from_the_last_level_into_the_next_run() {
    let content = Arc::new(content());
    let scratch = Scratch::new("campaign-end");
    let path = scratch.0.join("Last dive.save");
    write_save(&content, &path);
    let mut flow = Flow::new(
        Arc::new(RoundBuilderImpl::new(Arc::clone(&content))),
        JobMode::Thread,
    );
    flow.set_seed_source(Box::new(|| 3));
    flow.command(FlowCommand::LoadSave {
        load: path.clone(),
        save: path.clone(),
    })
    .unwrap();
    wait_ready(&mut flow);
    let mut round = flow.take_round().expect("the last round");
    assert_eq!(
        round.campaign.level.start,
        round
            .session
            .as_ref()
            .unwrap()
            .map
            .end_locations
            .last()
            .copied()
    );
    win(&mut round, &content);
    flow.return_round(round);
    flow.command(FlowCommand::EndRound(TransitionKind::End))
        .unwrap();
    assert_eq!(flow.state(), FlowState::CampaignEnd);
    wait(&mut flow, |f| !f.snapshot().saving);

    // The file: everything of §10.6, but not yet what follows the save.
    let saved = load(&path, &content);
    assert_reset(&saved, &content);
    let c = saved.campaign().unwrap();
    assert_eq!(ending::endings(&c.metadata), 0, "counted after the save");
    assert!(c.settings.settings.tutorial_enabled);
    assert_eq!(c.wallet.balance / 1000, 4, "{}", c.wallet.balance);
    let health = &c.crew.characters[0].health;
    assert!(!format!("{health:?}").contains("bleeding"), "{health:?}");

    // The credits are over.
    flow.command(FlowCommand::CampaignEndFinished).unwrap();
    wait_ready(&mut flow);
    let round = flow.take_round().expect("the first round of the next run");
    let s = round.session.as_ref().unwrap();
    assert_reset(s, &content);
    assert!(s.first_round, "with its slides and the long look");
    let c = s.campaign().unwrap();
    assert_eq!(ending::endings(&c.metadata), 1);
    assert!(!c.settings.settings.tutorial_enabled);
    let level = round.campaign.level.data.as_ref().unwrap();
    assert_eq!(level.level_type, LevelType::Outpost);
    assert_eq!(round.campaign.level.start, s.map.start_location);
    assert!(round.level.start_outpost.is_some());
    assert!(round.info.controlled.is_some());
    let mission = |m: &abyssal_world::missions::RoundMission| matches!(m.runtime, Runtime::End(_));
    assert!(!round.campaign.missions.list.iter().any(mission));
    let missions: usize = s
        .map
        .locations
        .iter()
        .map(|l| l.missions.available().count())
        .sum();
    eprintln!("{missions} missions on the new map");
    assert!(missions > 0);

    // Save and quit, and come back.
    flow.return_round(round);
    flow.command(FlowCommand::SaveAndQuit).unwrap();
    wait(&mut flow, |f| f.state() == FlowState::MainMenu);
    let again = load(&path, &content);
    assert_reset(&again, &content);
    let c = again.campaign().unwrap();
    assert_eq!(ending::endings(&c.metadata), 1);
    assert!(!c.settings.settings.tutorial_enabled);
    flow.shutdown();
}
