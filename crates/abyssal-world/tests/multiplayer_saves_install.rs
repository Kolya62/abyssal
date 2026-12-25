// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Multiplayer saves of the original, loaded as a server does, packed again and read as a client
//! does (`docs/specs/net-campaign.md` §13.2, §13.4, §15). Needs `ABYSSAL_GAME_DIR` and
//! `ABYSSAL_MP_SAVE_DIR`, a folder with such saves; they are only read.

#![allow(clippy::print_stderr)]

use std::path::{Path, PathBuf};

use abyssal_formats::save::archive::SaveArchive;
use abyssal_formats::save::list_saves;
use abyssal_world::session::GameSession;
use abyssal_xml::{RawDocument, RawElement};

mod install;
use install::content;

/// Every attribute and element below `el` that is not the same in `other`.
fn differences(el: &RawElement, other: &RawElement, path: &str, out: &mut Vec<String>) {
    let path = format!("{path}/{}", el.name());
    for a in el.attrs() {
        if other.attr(&a.name) != Some(a.value()) {
            let there = other.attr(&a.name);
            out.push(format!("{path}@{}: {:?} / {there:?}", a.name, a.value()));
        }
    }
    let children =
        |e: &RawElement| -> Vec<RawElement> { e.elements().map(|(_, c)| c.clone()).collect() };
    let (mine, theirs) = (children(el), children(other));
    let names =
        |list: &[RawElement]| -> Vec<String> { list.iter().map(|c| c.name().to_owned()).collect() };
    if names(&mine) != names(&theirs) {
        out.push(format!(
            "{path}: {} / {} children",
            mine.len(),
            theirs.len()
        ));
        return;
    }
    for (a, b) in mine.iter().zip(&theirs) {
        differences(a, b, &path, out);
    }
}

fn document(bytes: &[u8]) -> RawElement {
    let entries = abyssal_formats::save::read_entries(bytes).expect("an archive");
    let session = entries.into_iter().find(|e| e.name == "gamesession.xml");
    let session = session.expect("a session document");
    RawDocument::parse_bytes(&session.data).expect("XML").root
}

fn places(s: &GameSession) -> Vec<(String, String, usize)> {
    let all = s.map.locations.iter();
    all.map(|l| {
        let missions = l.missions.available().count();
        (l.name_identifier.clone(), l.location_type.clone(), missions)
    })
    .collect()
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR and ABYSSAL_MP_SAVE_DIR"]
fn the_originals_multiplayer_saves_go_through_server_and_client() {
    let content = content();
    let folder = std::env::var_os("ABYSSAL_MP_SAVE_DIR").map(PathBuf::from);
    let saves = list_saves(&[folder.expect("ABYSSAL_MP_SAVE_DIR")]);
    assert!(!saves.is_empty(), "no saves");
    let mut problems = Vec::new();
    for path in saves {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let nowhere = Path::new("nowhere.save");
        let mut server = GameSession::load_multiplayer(&path, nowhere, &content, 1)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let bytes = std::fs::read(&path).expect("reads");
        let (before, _) = SaveArchive::read(&bytes).expect("reads");
        let time = before.session.save_time;
        let packed = server.pack(&content, time).expect("packs");
        let mut found = Vec::new();
        differences(&document(&bytes), &document(&packed), "", &mut found);
        eprintln!("{name}: {} differences", found.len());
        for d in found.iter().take(12) {
            eprintln!("    {d}");
        }
        // The map is written from the live model and may lack what it does not know; everything
        // else is as it was.
        let outside = found.iter().filter(|d| !d.contains("/map"));
        problems.extend(outside.map(|d| format!("{name}: {d}")));

        let client = GameSession::from_server(&packed, &content, 2)
            .unwrap_or_else(|e| panic!("{name}, client: {e}"));
        assert_eq!(places(&client), places(&server), "{name}");
        assert_eq!(client.map.current_location, server.map.current_location);
        let number = |s: &GameSession| s.archive.session.campaign_id;
        assert!(number(&server).is_some(), "{name}");
        assert_eq!(number(&client), number(&server), "{name}");
        assert!(client.players.is_none() && server.players.is_some());
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
