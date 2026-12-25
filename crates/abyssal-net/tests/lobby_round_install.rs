// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A lobby round is the same on every side (`docs/specs/net-round-start.md` §4.1, §7).
//!
//! The expected numbers were sent by an original 1.15.40.0 dedicated server (its
//! `Startgamefinalize` and first spawns). A client whose numbers differ is thrown out of the
//! round, so this is the test that says whether Abyssal can play with original clients at all.
//! Run with `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-net --test lobby_round_install -- --ignored`.

use abyssal_net::{Layout, Layouts, level_checks_in_wire_order};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_world::flow::JobContext;
use abyssal_world::round::{
    MultiplayerSetup, RoundContent, Side, build_multiplayer_round, load_round_content,
};

/// The level check values of the server, in wire order.
const SERVER_CHECKS: [i32; 19] = [
    -585071309, -362689296, 1519792592, 1948369987, 1078414555, 202060504, 563770803, 294487627,
    1519792592, 1583053127, 582537271, 1948369987, 2003489971, 1332097116, 1519792592, 1519792592,
    185079793, 79086241, 1963899497,
];

/// The id of the first entity the server spawned: every id below belongs to the shared round.
const FIRST_SPAWNED_ID: u16 = 6061;

fn setup(content_root: &std::path::Path, side: Side) -> MultiplayerSetup {
    let sub = |name: &str| {
        CaseInsensitiveResolver::new()
            .resolve(&content_root.join(format!("Content/Submarines/{name}.sub")))
            .expect("the submarine")
            .path
    };
    MultiplayerSetup {
        duel: None,
        perks: Default::default(),
        exchanges: None,
        sub: sub("Azimuth"),
        shuttle: Some(sub("Hemulen")),
        game_mode: "sandbox".to_owned(),
        seed: 88,
        level_seed: "9SJ809Yx".to_owned(),
        difficulty: 0.0,
        biome: String::new(),
        unsynced_seed: 1,
        side,
        players: 1,
        missions: Vec::new(),
        mission_ids: None,
    }
}

fn load() -> (RoundContent, std::path::PathBuf) {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = load_round_content(&install).expect("round content");
    (content, install.root)
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_client_builds_the_round_of_an_original_server() {
    let (content, root) = load();
    let built = build_multiplayer_round(
        &content,
        &setup(&root, Side::Client),
        &JobContext::detached(),
        &mut |_| {},
    )
    .expect("the round");
    let level = built.round.level.level.as_deref().expect("a level");
    assert_eq!(level_checks_in_wire_order(&level.checks), SERVER_CHECKS);

    let layouts = Layouts::of_round(&content, &built.round);
    assert!(matches!(layouts.get(979), Some(Layout::Level(3))));
    assert!(matches!(layouts.get(980), Some(Layout::LevelObjects(_))));
    // Ids are given out without holes, and the next one is the server's first spawn.
    for id in 1..FIRST_SPAWNED_ID {
        assert!(layouts.get(id).is_some(), "nothing has the id {id}");
    }
    assert!(layouts.get(FIRST_SPAWNED_ID).is_none());
}
