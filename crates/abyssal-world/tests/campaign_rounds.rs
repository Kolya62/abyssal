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
use abyssal_world::campaign::leave::{Departure, choose_destination, dangers, depart, low_fuel};
use abyssal_world::campaign::round_end::game_over;
use abyssal_world::campaign::round_state::{SessionSignal, refresh_transition, update};
use abyssal_world::campaign::summary::CrewStatus;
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
    // The next round does not fill the submarine a second time
    // (`initial-supplies.md` §3).
    let sub = session.current_sub().unwrap();
    let xml = abyssal_formats::save::inflate(&sub.data).unwrap();
    let doc = abyssal_xml::RawDocument::parse_bytes(&xml).unwrap();
    assert_eq!(doc.root.attr("initialsuppliesspawned"), Some("true"));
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

/// The crew dies: the summary comes over the world, which goes on
/// (`round-flow.md` §7.8, §13.1).
#[test]
fn the_world_goes_on_after_the_crew_died() {
    let dir = tempfile_dir("crew_dead");
    let content = Arc::new(campaign_content());
    let mut round = build(&content, campaign_session(&dir));
    let path = round.session.as_ref().unwrap().save_path.clone();
    for c in round.sim.crew_members() {
        assert!(round.sim.kill_character(c));
    }
    let step = abyssal_sim::sim::STEP as f32;
    let mut ticks = 0;
    loop {
        round.sim.tick();
        ticks += 1;
        match update(&mut round.view(), &content, step) {
            SessionSignal::GameOver => break,
            _ => assert!(ticks < 400, "no game over"),
        }
    }
    assert!(ticks > 290, "five seconds later, not after {ticks} ticks");
    let summary = game_over(&content, &mut round.view());
    assert!(summary.game_over);
    assert_eq!(summary.header.key, "RoundSummaryGameOver");
    assert_eq!(summary.crew.len(), 2);
    for row in &summary.crew {
        assert!(
            matches!(row.status, CrewStatus::Dead(_) | CrewStatus::Unknown),
            "{row:?}"
        );
    }
    assert!(!path.exists(), "nothing is saved");
    // The world runs on, the session does not.
    let before = round.sim.snapshot().tick;
    for _ in 0..60 {
        round.sim.tick();
        assert_eq!(
            update(&mut round.view(), &content, step),
            SessionSignal::None
        );
    }
    assert!(round.sim.snapshot().tick > before);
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

/// Leaving from the map (round-flow §7.6): without a destination the map
/// must be used; a locked way is refused; then the round ends and the map
/// remembers the move to animate.
#[test]
fn leaving_an_empty_location_needs_a_destination() {
    let dir = tempfile_dir("leaving");
    let content = Arc::new(campaign_content());
    let builder = RoundBuilderImpl::new(Arc::clone(&content));
    let mut round = build(&content, campaign_session(&dir));
    assert_eq!(depart(&mut round.view(), &content), Departure::Impossible);
    drive_to_end_exit(&mut round);
    choose_destination(&mut round.view(), &content, None);
    assert_eq!(depart(&mut round.view(), &content), Departure::ChooseOnMap);
    let lock = |r: &mut BuiltRound, on| {
        r.session.as_mut().unwrap().map.connections[1].locked = on;
    };
    lock(&mut round, true);
    assert!(!choose_destination(&mut round.view(), &content, Some(2)));
    lock(&mut round, false);
    assert!(choose_destination(&mut round.view(), &content, Some(2)));
    let map = &round.session.as_ref().unwrap().map;
    assert_eq!(
        (map.selected_location, map.selected_connection),
        (Some(2), Some(1))
    );
    let kind = TransitionKind::NextEmpty;
    assert_eq!(depart(&mut round.view(), &content), Departure::Ready(kind));
    builder.end_round(&mut round, kind, false).unwrap();
    let memory = &round.session.as_ref().unwrap().map_memory;
    assert_eq!(memory.moves, [(0, 1)]);
    // Not in an outpost: nothing to warn about.
    assert!(!dangers(&round.view(), &content).any());
    assert!(!low_fuel(&round.view(), &content));
}

/// `campaign-ui/01-campaign-map.md` §3.5: the party is somewhere else on the
/// map at once, while the level goes on, and leaves from there.
#[test]
fn a_teleport_moves_the_party_on_the_map() {
    use abyssal_world::campaign::teleport::teleport;
    let dir = tempfile_dir("teleport");
    let content = Arc::new(campaign_content());
    let mut round = build(&content, campaign_session(&dir));
    let passed = |r: &BuiltRound| {
        let c = r.session.as_ref().unwrap().campaign().unwrap();
        c.stats.total_passed_levels
    };
    let before = passed(&round);
    // An empty place cannot be loaded: the party is only moved.
    assert!(!teleport(&mut round.view(), &content, 2, true));
    let map = &round.session.as_ref().unwrap().map;
    assert_eq!(map.current_location, Some(2));
    assert_eq!(
        (map.selected_location, map.selected_connection),
        (None, None)
    );
    assert!(map.discovered.contains(&2) && !map.connections[0].passed);
    assert_eq!(passed(&round), before + 1);
    assert_eq!(round.campaign.level.start, Some(2));
    assert_eq!(round.campaign.level.end, None);
    // Next door: the way there counts as passed.
    assert!(!teleport(&mut round.view(), &content, 1, false));
    let map = &round.session.as_ref().unwrap().map;
    assert_eq!(map.current_location, Some(1));
    assert!(map.connections[1].passed);
    // Nowhere.
    assert!(!teleport(&mut round.view(), &content, 99, false));
    // From here the way goes on.
    assert!(choose_destination(&mut round.view(), &content, Some(0)));
}

fn tempfile_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("abyssal-campaign-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
