// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a player has chosen to look like is what everybody sees in the round. Needs the game install
//! (`ABYSSAL_GAME_DIR`).
//!
//! Rules: `docs/specs/net-round-start.md`.

#[allow(dead_code, reason = "other tests use the rest")]
mod table;

use abyssal_net::round_messages::NetCharacterInfo;
use abyssal_net::server_settings::{ServerSettings, Setting, Value};
use abyssal_sim::{EntityId, Simulation};
use table::Table;

/// Head tags, the four attachments and the colors of skin, hair and beard.
type Looks = (Vec<String>, [i32; 4], [[u8; 4]; 3]);

fn looks(sim: &Simulation, who: EntityId) -> Looks {
    let info = sim.character_info(who).expect("a person");
    let head = info.head.as_ref().expect("a head");
    let c = &head.choice;
    let colors = [c.skin_color, c.hair_color, c.facial_hair_color];
    (head.tags.clone(), head.list_indices, colors)
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn everybody_looks_as_they_chose() {
    let mut settings = ServerSettings::default();
    let text = |t: &str| Value::Text(t.to_owned());
    settings.set(Setting::SelectedSubmarine, text("Dugong"));
    settings.set(Setting::GameModeIdentifier, text("sandbox"));
    let mut t = Table::new(settings);
    let chosen = NetCharacterInfo {
        head_tags: vec!["head16".to_owned(), "male".to_owned()],
        hair: 11,
        beard: 12,
        skin_color: [119, 73, 41],
        hair_color: [216, 186, 133],
        facial_hair_color: [58, 58, 60],
        ..NetCharacterInfo::default()
    };
    t.join_as("Nemo", "captain", chosen);
    t.join("Ada", "engineer");
    t.until("both are in the lobby", 20.0, |t| {
        { t.guests.iter() }.all(|g| g.session.lobby().clients.len() == 2)
    });
    t.start();
    t.all_play();
    t.pass(1.0);
    let nemo = t.own(0);
    let server = looks(t.server(), nemo);
    for (k, guest) in t.guests.iter().enumerate() {
        let sim = &guest.round.as_ref().expect("a round").round.sim;
        assert_eq!(looks(sim, nemo), server, "guest {k}");
    }
    let (tags, attachments, colors) = server;
    assert_eq!(tags, ["head16", "male"]);
    assert_eq!(attachments, [11, 12, 0, 0]);
    assert_eq!(colors[0], [119, 73, 41, 255]);
    assert_eq!(colors[1], [216, 186, 133, 255]);
    assert_eq!(colors[2], [58, 58, 60, 255]);
}
