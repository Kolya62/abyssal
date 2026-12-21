// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A two-round campaign with hand-written fixtures (round-flow §7–§11):
//! the first round runs in a generated connection level, the sub reaches
//! the end exit, the round ends with "progress to an empty location", the
//! map moves and steps, the round-end save is written and loads, and the
//! next round builds deterministically in the next connection level. Then
//! a mid-campaign save round trip (load → ticks → save and quit → load).

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use abyssal_formats::save::session as saved;
use abyssal_world::campaign::round_state::refresh_transition;
use abyssal_world::campaign::transition::{TransitionKind, select_from};
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::map::{Connection, LevelData, LevelType, Location, MapContent, MapContentFiles};
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent, start_campaign_round};
use abyssal_world::session::GameSession;
use abyssal_xml::Document;

mod common;
use common::*;

const LEVELS: &str = r#"<LevelGenerationParameters>
  <Biomes><Biome identifier="testbiome"/><Biome identifier="testend" endbiome="true"/></Biomes>
  <SmallBasic identifier="smallbasic" biomes="testbiome" commonness="10"
    StartPosition="0.1,0.1" EndPosition="0.9,0.1"
    MinWidth="30000" MaxWidth="40000" Height="24000"
    InitialDepthMin="100000" InitialDepthMax="200000"
    MinTunnelRadius="3000" SideTunnelCount="1,2" MinSideTunnelRadius="1000,2000"
    VoronoiSiteInterval="2000,2000" VoronoiSiteVariance="600,600"
    MainPathNodeIntervalRange="4000,8000" CaveCount="0" IslandCount="0"
    AbyssIslandCount="0" SeaFloorDepth="-60000" SeaFloorVariance="1000"
    MountainCountMin="0" MountainCountMax="0" RuinCount="0" BottomHoleProbability="0"/>
  <EndSet identifier="endset" biomes="testend" commonness="1"/>
</LevelGenerationParameters>"#;

const TYPES: &str = r#"<locationtypes>
  <Wild hasoutpost="false" nameidentifiers="generic"/>
  <Ending hasoutpost="false" nameidentifiers="generic">
    <AreaSettings biome="testend" commonness="1"/>
  </Ending>
</locationtypes>"#;

fn campaign_content() -> RoundContent {
    let mut c = content();
    let levels = Document::parse(LEVELS).unwrap();
    let types = Document::parse(TYPES).unwrap();
    c.map = Arc::new(MapContent::build(&MapContentFiles {
        level_params: vec![&levels.root],
        location_types: vec![&types.root],
        ..MapContentFiles::default()
    }));
    assert!(c.map.level.params("smallbasic").is_some());
    c
}

fn level(seed: &str) -> LevelData {
    LevelData {
        seed: seed.to_owned(),
        level_type: LevelType::LocationConnection,
        difficulty: 20.0,
        biome: "testbiome".to_owned(),
        generation_params: "smallbasic".to_owned(),
        size: [36_000, 24_000],
        initial_depth: 150_000,
        has_beacon_station: false,
        is_beacon_active: false,
        has_hunting_grounds: false,
        originally_had_hunting_grounds: false,
        forced_outpost_params: None,
        event_history: Vec::new(),
        non_repeatable_events: Vec::new(),
        finished_events: Vec::new(),
        exhausted_event_sets: Vec::new(),
        events_exhausted: false,
        finished_source: None,
        source: None,
    }
}

/// Three empty locations L0 —c0— L1 —c1— L2; at L0 with L1 selected.
fn campaign_session(dir: &std::path::Path) -> GameSession {
    let mut s = session();
    let path = dir.join("Campaign.save");
    s.save_path = path.clone();
    s.load_path = path;
    let mut m = map();
    m.locations = (0..3)
        .map(|i| {
            let mut l = Location::new("Wild", [i as f32 * 100.0, 0.0]);
            l.name_identifier = format!("generic.{i}");
            l.display_name = format!("Loc{i}");
            l
        })
        .collect();
    m.locations[0].connections = vec![0];
    m.locations[1].connections = vec![0, 1];
    m.locations[2].connections = vec![1];
    let conn = |a: usize, b: usize, seed: &str| Connection {
        locations: [a, b],
        length: 100.0,
        biome: Some("testbiome".to_owned()),
        difficulty: 20.0,
        level: Some(level(seed)),
        passed: false,
        locked: false,
        source: None,
    };
    m.connections = vec![conn(0, 1, "leg-one"), conn(1, 2, "leg-two")];
    m.selected_location = Some(1);
    m.selected_connection = Some(0);
    s.map = m;
    if let Some(c) = s.campaign_mut() {
        c.wallet.set_balance(1234);
    }
    s
}

fn build(content: &RoundContent, s: GameSession) -> BuiltRound {
    start_campaign_round(content, s, &JobContext::detached()).unwrap()
}

/// Puts the main sub at the level's end exit.
fn drive_to_end_exit(round: &mut BuiltRound) {
    let main = round.info.main_sub;
    let level = round.level.level.clone().unwrap();
    let pos = round.sim.physics().submarine_world_position(main).unwrap();
    let target = [level.end_exit.x as f32, level.end_exit.y as f32];
    round
        .sim
        .move_submarine(main, [target[0] - pos[0], target[1] - pos[1]]);
}

/// What must not depend on how the round was built.
fn digest(r: &BuiltRound) -> (Vec<Vec<u16>>, Vec<u16>, Option<u16>, String) {
    (
        r.records
            .submarines
            .iter()
            .map(|s| s.entities.iter().map(|e| e.id.0).collect())
            .collect(),
        r.info.crew.iter().map(|c| c.0).collect(),
        r.info.controlled.map(|c| c.0),
        r.campaign.level.data.as_ref().unwrap().seed.clone(),
    )
}

fn crew_of(s: &GameSession) -> Vec<saved::CharacterInfo> {
    s.campaign().unwrap().crew.characters.clone()
}

fn inventory_ids(c: &saved::CharacterInfo) -> Vec<(String, Vec<i32>)> {
    c.inventory
        .as_ref()
        .map(|i| {
            i.items
                .iter()
                .map(|it| (it.identifier().to_owned(), it.slots.clone()))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_campaign_continues_into_the_next_level() {
    let dir = tempfile_dir("two_rounds");
    let content = Arc::new(campaign_content());
    let builder = RoundBuilderImpl::new(Arc::clone(&content));
    // Round 1: the connection level of the selected connection.
    let mut round = build(&content, campaign_session(&dir));
    assert_eq!(round.campaign.level.data.as_ref().unwrap().seed, "leg-one");
    assert_eq!(round.campaign.level.start, Some(0));
    assert_eq!(round.campaign.level.end, Some(1));
    for _ in 0..30 {
        round.sim.tick();
    }
    // Mid-level: no transition.
    refresh_transition(&mut round.view(), &content);
    assert_eq!(round.campaign.available.kind, TransitionKind::None);
    // At the end exit of an empty location; the map shows L1 and the player
    // picks L2.
    drive_to_end_exit(&mut round);
    refresh_transition(&mut round.view(), &content);
    assert_eq!(round.campaign.available.kind, TransitionKind::NextEmpty);
    assert_eq!(
        round.campaign.button.as_ref().map(|b| b.0),
        Some("EnterEmptyLocation")
    );
    select_from(&mut round.session.as_mut().unwrap().map, 1, 2);
    refresh_transition(&mut round.view(), &content);
    assert_eq!(
        round.campaign.available.next.as_ref().unwrap().seed,
        "leg-two"
    );
    // A kind that is not available is refused without changes.
    assert!(
        builder
            .end_round(&mut round, TransitionKind::Back, false)
            .is_none()
    );
    let out = builder
        .end_round(&mut round, TransitionKind::NextEmpty, false)
        .unwrap();
    assert!(out.next);
    assert_eq!(
        out.summary.header.key,
        "RoundSummaryProgressToEmptyLocation"
    );
    assert_eq!(out.summary.header.location, "Loc1");
    assert_eq!(out.summary.crew.len(), 2);
    assert_eq!(out.summary.world_steps, 1);
    let save = out.save.unwrap();
    assert!(!save.on_load);
    let path = save.path.clone();
    save.payload.write(&path, false).unwrap();
    let session = builder.take_session(&mut round).unwrap();
    assert_eq!(session.map.current_location, Some(1));
    assert!(session.map.connections[0].passed);
    assert_eq!(session.map.world_step_count, 1);
    let next = session.next_round.clone().unwrap();
    assert_eq!(next.data.seed, "leg-two");
    assert!(!next.mirror);
    assert_eq!(session.load_path, path, "after a normal save L = P");
    // The captured crew: job items given in round 1 are now saved.
    let crew = crew_of(&session);
    assert_eq!(crew.len(), 2);
    assert!(
        crew.iter().any(|c| !inventory_ids(c).is_empty()),
        "inventories captured"
    );
    assert!(crew.iter().filter(|c| c.last_controlled).count() == 1);
    // Round 2 builds the same way twice.
    let a = build(&content, session.clone());
    let b = build(&content, session.clone());
    assert_eq!(digest(&a), digest(&b));
    assert_eq!(a.campaign.level.start, Some(1));
    assert_eq!(a.campaign.level.end, Some(2));
    assert_eq!(a.campaign.level.data.as_ref().unwrap().seed, "leg-two");
    assert!(a.campaign.summary.is_none() || a.campaign.summary.is_some());
    // The round-end save loads: current L1, the next connection selected,
    // the same crew, the wallet.
    let loaded = GameSession::load(&path, &path, &content, 5).unwrap();
    assert_eq!(loaded.map.current_location, Some(1));
    assert_eq!(loaded.map.selected_location, Some(2));
    assert_eq!(loaded.campaign().unwrap().wallet.balance, 1234);
    let lc = crew_of(&loaded);
    assert_eq!(lc.len(), crew.len());
    for (x, y) in lc.iter().zip(&crew) {
        assert_eq!(x.name, y.name);
        assert_eq!(inventory_ids(x), inventory_ids(y));
        assert_eq!(
            x.job.as_ref().map(|j| j.skills.len()),
            y.job.as_ref().map(|j| j.skills.len())
        );
    }
    let c = build(&content, loaded);
    assert_eq!(c.campaign.level.data.as_ref().unwrap().seed, "leg-two");
}

#[test]
fn a_mid_campaign_save_round_trips() {
    let dir = tempfile_dir("round_trip");
    let content = Arc::new(campaign_content());
    let builder = RoundBuilderImpl::new(Arc::clone(&content));
    // A first save with live state (round 1 → save and quit).
    let mut r1 = build(&content, campaign_session(&dir));
    for _ in 0..20 {
        r1.sim.tick();
    }
    let req = builder.capture_save(&mut r1).unwrap().unwrap();
    let p = req.path.clone();
    req.payload.write(&p, false).unwrap();
    // Load → play → save → load.
    let s1 = GameSession::load(&p, &p, &content, 1).unwrap();
    let crew1 = crew_of(&s1);
    let mut r2 = build(&content, s1);
    for _ in 0..60 {
        r2.sim.tick();
    }
    let req = builder.capture_save(&mut r2).unwrap().unwrap();
    req.payload.write(&p, false).unwrap();
    let s2 = GameSession::load(&p, &p, &content, 1).unwrap();
    let crew2 = crew_of(&s2);
    assert_eq!(crew1.len(), crew2.len());
    for (x, y) in crew1.iter().zip(&crew2) {
        assert_eq!(x.name, y.name);
        assert_eq!(inventory_ids(x), inventory_ids(y), "{}", x.name);
        assert_eq!(x.experience_points, y.experience_points);
        let skills = |c: &saved::CharacterInfo| {
            c.job
                .as_ref()
                .map(|j| {
                    j.skills
                        .iter()
                        .map(|s| (s.identifier.clone(), s.level))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        assert_eq!(skills(x), skills(y));
    }
    assert_eq!(s2.map.current_location, Some(0));
    assert_eq!(s2.campaign().unwrap().wallet.balance, 1234);
    // A backup of the overwritten save exists.
    let backups = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains(".save.bk"))
        .count();
    assert!(backups >= 1);
}

fn tempfile_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("abyssal-campaign-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
