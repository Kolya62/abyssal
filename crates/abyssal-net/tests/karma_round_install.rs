// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Karma through a whole server: a player breaks the submarine, everybody who may know it sees the
//! karma fall, and in the end the player is thrown out. Needs the game install
//! (`ABYSSAL_GAME_DIR`).
//!
//! Rules: `docs/specs/net-karma.md`.

#[allow(dead_code, reason = "other tests use the rest")]
mod table;

use abyssal_net::client_session::Phase;
use abyssal_net::headers::DisconnectReason;
use abyssal_net::server_settings::{ServerSettings, Setting, Value};
use abyssal_sim::{EntityId, Simulation};
use table::Table;

const ANN: usize = 0;
const BEN: usize = 1;

/// Ben's karma as `reader` sees it.
fn bens_karma(t: &Table, reader: usize) -> f32 {
    let lobby = t.guests[reader].session.lobby();
    let ben = lobby.clients.iter().find(|c| c.name == "Ben");
    ben.map_or(-1.0, |c| c.karma)
}

/// Ben breaks more of the walls than counts in a second, and nobody has to drown for it.
fn break_walls(t: &mut Table) {
    let ben = t.own(BEN);
    let sim = t.server();
    // The submarine's come first.
    let walls: Vec<(EntityId, usize)> = { sim.net_walls().take(20) }
        .flat_map(|w| (0..w.sections.len()).map(|k| (w.id, k)))
        .collect();
    for &(wall, section) in &walls {
        assert!(sim.damage_wall_section(wall, section, 60.0, Some(ben)));
    }
    for &(wall, section) in &walls {
        assert!(sim.damage_wall_section(wall, section, -60.0, None));
    }
    t.pass(2.1);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn whoever_breaks_the_submarine_has_to_go() {
    let mut settings = ServerSettings::default();
    settings.set(Setting::SelectedSubmarine, Value::Text("Dugong".to_owned()));
    settings.set(Setting::KarmaEnabled, Value::Bool(true));
    settings.set(Setting::KicksBeforeBan, Value::Int(1));
    // No mending while the test looks.
    settings.set(Setting::KarmaIncrease, Value::Float(0.0));
    settings.set(Setting::KarmaDecay, Value::Float(0.0));
    let mut t = Table::new(settings);
    t.join("Ann", "captain");
    t.join("Ben", "engineer");
    t.until("both in the lobby", 10.0, |t| {
        { t.guests.iter() }.all(|g| g.session.lobby().clients.len() == 2)
    });
    t.start();
    t.until("the round", 60.0, |t| {
        { t.guests.iter() }
            .all(|g| *g.session.phase() == Phase::Round && g.session.round().is_some())
    });
    t.until("both have characters", 30.0, |t| {
        { t.guests.iter() }.all(|g| g.session.round().and_then(|r| r.own()).is_some())
    });
    t.pass(2.0);
    assert_eq!(bens_karma(&t, ANN), 100.0);

    break_walls(&mut t);
    // Ann, the owner, may see the log and so the karma; Ben may not.
    assert!(
        (bens_karma(&t, ANN) - 85.0).abs() < 0.1,
        "{}",
        bens_karma(&t, ANN)
    );
    assert_eq!(bens_karma(&t, BEN), 100.0);
    let mut k = 1;
    while bens_karma(&t, ANN) > 39.0 {
        assert!(k < 12, "it does not fall: {}", bens_karma(&t, ANN));
        break_walls(&mut t);
        k += 1;
    }
    // Below 40 comes the itch, for everybody to see.
    let ben = t.own(BEN);
    let itches = |sim: &Simulation| sim.space_herpes(ben) > 0.0;
    assert!(itches(t.server()));
    let round = t.guests[ANN].round.as_ref().expect("a round");
    assert!(itches(&round.round.sim), "Ann's machine knows it too");
    while t.guests[BEN].left.is_none() {
        assert!(k < 20, "nobody throws Ben out");
        break_walls(&mut t);
        k += 1;
    }
    let left = t.guests[BEN].left.as_ref().expect("out");
    assert_eq!(left.reason, DisconnectReason::Kicked);
    assert_eq!(left.additional_information, "KarmaKicked~[banthreshold]=1");
    let warned = |texts: &[String]| texts.iter().any(|t| t.contains("KarmaBanWarning"));
    assert!(warned(&t.guests[BEN].read), "{:?}", t.guests[BEN].read);
    assert!(!warned(&t.guests[ANN].read));
    // Ben may come back, with neutral karma.
    t.join("Ben", "engineer");
    t.until("Ben is back", 10.0, |t| bens_karma(t, ANN) >= 0.0);
    assert_eq!(bens_karma(&t, ANN), 50.0);
}
