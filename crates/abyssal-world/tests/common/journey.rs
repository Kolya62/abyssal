// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A campaign over three empty locations in generated levels.

use std::sync::Arc;

use abyssal_world::map::{Connection, LevelData, LevelType, Location, MapContent, MapContentFiles};
use abyssal_world::round::{BuiltRound, RoundContent};
use abyssal_world::session::GameSession;
use abyssal_xml::Document;

use super::{content, map, session};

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

/// The fixtures' content with levels.
pub fn campaign_content() -> RoundContent {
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

/// The level of a connection.
pub fn level(seed: &str) -> LevelData {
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
pub fn campaign_session(dir: &std::path::Path) -> GameSession {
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

/// Puts the main sub at the level's end exit.
pub fn drive_to_end_exit(round: &mut BuiltRound) {
    let main = round.info.main_sub;
    let level = round.level.level.clone().unwrap();
    let pos = round.sim.physics().submarine_world_position(main).unwrap();
    let target = [level.end_exit.x as f32, level.end_exit.y as f32];
    round
        .sim
        .move_submarine(main, [target[0] - pos[0], target[1] - pos[1]]);
}

/// A new empty folder.
pub fn tempfile_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("abyssal-campaign-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
