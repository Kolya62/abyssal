// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Campaign map checks on the install's vanilla content and the user's own
//! single-player save (`docs/specs/campaign-map.md` §15.2–§15.3). Ignored
//! by default; the save is read from a copy in a temporary folder, never
//! written. Run with
//! `ABYSSAL_GAME_DIR=<install> ABYSSAL_SAVE_DIR=<save folder> cargo test -p abyssal-world --test map_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use std::path::PathBuf;

use abyssal_content::PackageOrigin;
use abyssal_core::random::MtRandom;
use abyssal_formats::save::{SESSION_ENTRY, list_saves, read_entries};
use abyssal_l10n::{TextFile, TextStore};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_world::map::content::LevelType;
use abyssal_world::map::level_data::initial_depth;
use abyssal_world::map::save::{self, LoadOptions};
use abyssal_world::map::{
    GenerationMode, GenerationOptions, MapContent, StoreTexts, WorldHostility, generate,
};
use abyssal_xml::{RawDocument, RawElement};

/// Vanilla content and English texts.
fn content() -> (MapContent, TextStore) {
    content_of(false)
}

/// Vanilla (and the DLC packages if `dlc`) content and English texts.
fn content_of(dlc: bool) -> (MapContent, TextStore) {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(p.origin, PackageOrigin::Vanilla)
                || (dlc && matches!(p.origin, PackageOrigin::Dlc))
        })
        .cloned()
        .collect();
    shipped.sort_by_key(|p| !p.is_core);
    let resolver = CaseInsensitiveResolver::new();
    let reports = abyssal_content::load_package_files(
        &shipped,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let mut texts = Vec::new();
    for report in &reports {
        for (entry, result) in &report.files {
            if entry.kind.eq_ignore_ascii_case("text")
                && let Ok(f) = result
                && let Some(doc) = &f.document
            {
                texts.push(TextFile::from_element(&doc.root));
            }
        }
    }
    let content = MapContent::from_reports(&reports);
    for e in &content.errors {
        eprintln!("content: {e}");
    }
    (content, TextStore::build(&texts, "English"))
}

/// The `<map>` element of the first save in `ABYSSAL_SAVE_DIR`, read from a
/// copy.
fn saved_map() -> Option<RawElement> {
    let dir = PathBuf::from(std::env::var_os("ABYSSAL_SAVE_DIR")?);
    let save = list_saves(std::slice::from_ref(&dir)).into_iter().next()?;
    let scratch = std::env::temp_dir().join(format!("abyssal-map-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    let copy = scratch.join("copy.save");
    std::fs::copy(&save, &copy).unwrap();
    let bytes = std::fs::read(&copy).unwrap();
    let _ = std::fs::remove_dir_all(&scratch);
    let entries = read_entries(&bytes).unwrap();
    let session = entries.iter().rev().find(|e| e.name == SESSION_ENTRY)?;
    let doc = RawDocument::parse_bytes(&session.data).unwrap();
    let campaign = doc
        .root
        .elements()
        .map(|(_, e)| e)
        .find(|e| e.is("SinglePlayerCampaign"))?
        .clone();
    campaign.child("map").cloned()
}

fn levels(map: &RawElement) -> Vec<RawElement> {
    let mut out = Vec::new();
    for (_, c) in map.elements() {
        if c.is("location") || c.is("connection") {
            out.extend(
                c.elements()
                    .map(|(_, e)| e)
                    .filter(|e| e.is("Level"))
                    .cloned(),
            );
        }
    }
    out
}

/// §5.1/§5.2 and §15.3: every initial depth of the observed save follows
/// from the level seed and the parameter set, in float arithmetic.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR and ABYSSAL_SAVE_DIR"]
fn saved_initial_depths_match() {
    let Some(map) = saved_map() else {
        eprintln!("ABYSSAL_SAVE_DIR not set or no save; skipped");
        return;
    };
    let (content, _) = content();
    let mut total = 0;
    let mut matched = 0;
    for level in levels(&map) {
        let seed = level.attr("seed").unwrap();
        let ty = LevelType::parse(level.attr("type").unwrap()).unwrap();
        let params = content
            .level_params_by_id(level.attr("generationparams").unwrap())
            .expect("known parameter set");
        let saved: i32 = level.attr("initialdepth").unwrap().parse().unwrap();
        let computed = initial_depth(params, seed, ty).unwrap();
        total += 1;
        if computed == saved {
            matched += 1;
        } else {
            eprintln!("{seed}: saved {saved}, computed {computed}");
        }
    }
    eprintln!("initial depths: {matched}/{total}");
    assert_eq!(total, 299);
    assert_eq!(matched, total);
}

/// §15.2 (Abyssal side): vanilla 1.15.40.0 content, with and without the
/// DLC, generates a valid map for a set of seeds in both modes, and the
/// written map loads back to the same graph.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn vanilla_generation_for_many_seeds() {
    for dlc in [false, true] {
        let (content, store) = content_of(dlc);
        let texts = StoreTexts {
            english: &store,
            current: &store,
        };
        assert!(content.location_type("uusi-turcu").is_some());
        assert_eq!(
            content.location_type("descendantoutpost").is_some(),
            dlc,
            "Home & Harbor adds DescendantOutpost"
        );
        for seed in [
            "a", "", "bGkV2dbh", "Kx81pQzA", "00000000", "zzzzzzzz", "mApSeEd1", "Q3r7t9Lm",
            "AbCdEfGh", "12345678", "seedSEED",
        ] {
            for mode in [GenerationMode::Client, GenerationMode::DedicatedServer] {
                let mut opts = GenerationOptions::single_player(seed);
                opts.mode = mode;
                let mut unsynced = MtRandom::from_u32(3);
                let g = generate(&content, &texts, &opts, &mut unsynced)
                    .unwrap_or_else(|e| panic!("seed {seed:?}: {e}"));
                let m = &g.map;
                assert_eq!(m.end_locations.len(), 2, "seed {seed:?}");
                let gates = m.connections.iter().filter(|c| c.locked).count();
                assert!((4..=10).contains(&gates), "seed {seed:?}: {gates} gates");
                let s = m.start_location.unwrap();
                assert!(m.locations[s].is_type("outpost"));
                assert_eq!(content.params.zone(m.locations[s].position[0]), 1);
                for &e in &m.end_locations {
                    assert!(m.locations[e].is_type("endlocation"));
                    assert_eq!(m.locations[e].name_identifier, "eyeofeuropa");
                }
                let uusi = m
                    .locations
                    .iter()
                    .filter(|l| l.is_type("uusi-turcu"))
                    .count();
                assert_eq!(uusi, 1, "seed {seed:?}: one Uusi-Turcu");
                let written = save::write(m, &content);
                let opts = LoadOptions {
                    radiation_enabled: true,
                    mode,
                    level_difficulty_multiplier: 1.0,
                };
                let again = save::load(&written, &content, &texts, &opts, &mut unsynced).unwrap();
                assert!(again.issues.is_empty(), "{:?}", again.issues);
                assert_eq!(again.map.connections.len(), m.connections.len());
                for (a, b) in again.map.connections.iter().zip(&m.connections) {
                    assert_eq!(
                        (a.locations, a.locked, a.difficulty, &a.biome),
                        (b.locations, b.locked, b.difficulty, &b.biome)
                    );
                    let (la, lb) = (a.level.as_ref().unwrap(), b.level.as_ref().unwrap());
                    assert_eq!(
                        (&la.seed, la.size, la.initial_depth, la.has_beacon_station),
                        (&lb.seed, lb.size, lb.initial_depth, lb.has_beacon_station)
                    );
                }
            }
            eprintln!("dlc {dlc} seed {seed:?}: ok");
        }
    }
}

/// §13.5–§13.7: the observed save loads, writes back and loads again to
/// the same model.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR and ABYSSAL_SAVE_DIR"]
fn saved_map_round_trip() {
    let Some(el) = saved_map() else {
        eprintln!("ABYSSAL_SAVE_DIR not set or no save; skipped");
        return;
    };
    let (content, store) = content();
    let texts = StoreTexts {
        english: &store,
        current: &store,
    };
    let opts = LoadOptions {
        radiation_enabled: false,
        mode: GenerationMode::Client,
        level_difficulty_multiplier: 1.0,
    };
    let mut unsynced = MtRandom::from_u32(1);
    let loaded = save::load(&el, &content, &texts, &opts, &mut unsynced).unwrap();
    for i in &loaded.issues {
        eprintln!("issue: {i}");
    }
    let map = &loaded.map;
    assert_eq!(map.locations.len(), 119);
    assert_eq!(map.connections.len(), 180);
    assert_eq!(map.end_locations, vec![47, 12]);
    assert_eq!(map.start_location, Some(117));
    assert_eq!(map.current_location, Some(117));
    assert_eq!(map.selected_connection, Some(176));
    let written = save::write(map, &content);
    let again = save::load(&written, &content, &texts, &opts, &mut unsynced).unwrap();
    assert_eq!(again.map.locations.len(), map.locations.len());
    for (a, b) in again.map.locations.iter().zip(&map.locations) {
        assert_eq!(a.location_type, b.location_type);
        assert_eq!(a.name_identifier, b.name_identifier);
        assert_eq!(a.position, b.position);
        assert_eq!(a.faction, b.faction);
        assert_eq!(a.connections, b.connections);
        let (la, lb) = (a.level.as_ref().unwrap(), b.level.as_ref().unwrap());
        assert_eq!(la.seed, lb.seed);
        assert_eq!(la.initial_depth, lb.initial_depth);
        assert_eq!(la.event_history, lb.event_history);
    }
    for (a, b) in again.map.connections.iter().zip(&map.connections) {
        assert_eq!(a.locations, b.locations);
        assert_eq!(a.difficulty, b.difficulty);
        assert_eq!(a.locked, b.locked);
    }
    // A second write is byte-identical.
    let layout = abyssal_xml::lossless::Layout {
        newline: "\n",
        indent: "  ",
    };
    assert_eq!(
        save::write(&again.map, &content).write(layout),
        written.write(layout)
    );
}

/// §15.2–§15.3: generate the observed save's seed and compare with the
/// save. The save was written by 1.13.4.0, whose content lacks the
/// `uusi-turcu` and `newiapetus` location types (their counted-type draws
/// would shift the stream) and whose map has no zone border sites (§4.3);
/// with both emulated, Abyssal reproduces positions, list order, names,
/// biomes, gates, factions, difficulties, level seeds, parameter sets,
/// depths, beacons and hunting grounds. Known differences: the types of
/// three of the four retyped gates (§4.17), the outpost level sizes (the
/// 1.13.4.0 outpost parameter sets differ), the end connection's
/// difficulty (§16 item 1) and one secondary faction drawn on the
/// unsynced stream (§6.3, decision 1 (a)).
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR and ABYSSAL_SAVE_DIR"]
fn generate_observed_seed() {
    let Some(el) = saved_map() else {
        eprintln!("ABYSSAL_SAVE_DIR not set or no save; skipped");
        return;
    };
    let (mut content, store) = content();
    content.params.border_sites = false;
    content.location_types.retain(|t| {
        !t.identifier.eq_ignore_ascii_case("uusi-turcu")
            && !t.identifier.eq_ignore_ascii_case("newiapetus")
    });
    let texts = StoreTexts {
        english: &store,
        current: &store,
    };
    let opts = GenerationOptions {
        seed: el.attr("seed").unwrap().to_owned(),
        level_difficulty_multiplier: 1.0,
        world_hostility: WorldHostility::Medium,
        tutorial_enabled: false,
        radiation_enabled: false,
        campaign_endings: 0,
        single_player: true,
        mode: GenerationMode::Client,
    };
    let mut unsynced = MtRandom::from_u32(1);
    let map = generate(&content, &texts, &opts, &mut unsynced)
        .unwrap()
        .map;
    let saved: Vec<&RawElement> = el
        .elements()
        .map(|(_, e)| e)
        .filter(|e| e.is("location"))
        .collect();
    let saved_conns: Vec<&RawElement> = el
        .elements()
        .map(|(_, e)| e)
        .filter(|e| e.is("connection"))
        .collect();
    assert_eq!(map.locations.len(), saved.len());
    assert_eq!(map.connections.len(), saved_conns.len());
    assert_eq!(map.start_location, Some(117));
    assert_eq!(map.end_locations, vec![47, 12]);
    let level = |e: &RawElement| {
        e.elements()
            .map(|(_, c)| c)
            .find(|c| c.is("Level"))
            .cloned()
            .unwrap()
    };
    let flag = |v: Option<&str>| v.is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let mut diffs: std::collections::BTreeMap<&str, Vec<usize>> = Default::default();
    for (i, loc) in map.locations.iter().enumerate() {
        let s = saved
            .iter()
            .find(|s| s.attr("i") == Some(i.to_string().as_str()))
            .unwrap();
        let lv = level(s);
        let l = loc.level.as_ref().unwrap();
        let mut d = |k: &'static str, same: bool| {
            if !same {
                diffs.entry(k).or_default().push(i);
            }
        };
        let pos = abyssal_xml::values::parse_vec2(s.attr("position").unwrap()).unwrap();
        d("position", pos == loc.position);
        d("type", s.attr("type") == Some(loc.location_type.as_str()));
        d(
            "name",
            s.attr("nameIdentifier") == Some(loc.name_identifier.as_str()),
        );
        d(
            "format",
            s.attr("nameFormatIndex") == Some(loc.name_format_index.to_string().as_str()),
        );
        d("biome", s.attr("biome") == loc.biome.as_deref());
        d(
            "gate",
            flag(s.attr("isgatebetweenbiomes")) == loc.is_gate_between_biomes,
        );
        d("faction", s.attr("faction") == loc.faction.as_deref());
        d(
            "secondary faction",
            s.attr("secondaryfaction") == loc.secondary_faction.as_deref(),
        );
        d("level seed", lv.attr("seed") == Some(l.seed.as_str()));
        d(
            "level difficulty",
            lv.attr("difficulty").unwrap().parse::<f32>().unwrap() == l.difficulty,
        );
        d(
            "level params",
            lv.attr("generationparams") == Some(l.generation_params.as_str()),
        );
        d(
            "level size",
            lv.attr("size") == Some(format!("{},{}", l.size[0], l.size[1]).as_str()),
        );
        d(
            "level depth",
            lv.attr("initialdepth") == Some(l.initial_depth.to_string().as_str()),
        );
    }
    for (i, c) in map.connections.iter().enumerate() {
        let s = saved_conns[i];
        let lv = level(s);
        let l = c.level.as_ref().unwrap();
        let mut d = |k: &'static str, same: bool| {
            if !same {
                diffs.entry(k).or_default().push(i);
            }
        };
        let ends = format!("{},{}", c.locations[0], c.locations[1]);
        d("conn locations", s.attr("locations") == Some(ends.as_str()));
        d("conn locked", flag(s.attr("locked")) == c.locked);
        d("conn biome", s.attr("biome") == c.biome.as_deref());
        d(
            "conn difficulty",
            s.attr("difficulty").unwrap().parse::<f32>().unwrap() == c.difficulty,
        );
        d("conn seed", lv.attr("seed") == Some(l.seed.as_str()));
        d(
            "conn params",
            lv.attr("generationparams") == Some(l.generation_params.as_str()),
        );
        d(
            "conn size",
            lv.attr("size") == Some(format!("{},{}", l.size[0], l.size[1]).as_str()),
        );
        d(
            "conn depth",
            lv.attr("initialdepth") == Some(l.initial_depth.to_string().as_str()),
        );
        d(
            "conn beacon",
            flag(lv.attr("hasbeaconstation")) == l.has_beacon_station,
        );
        d(
            "conn hunting",
            flag(lv.attr("hashuntinggrounds")) == l.has_hunting_grounds,
        );
    }
    for (k, v) in &diffs {
        eprintln!("differs: {k}: {} {:?}", v.len(), &v[..v.len().min(12)]);
    }
    let allowed = ["type", "level size", "conn difficulty", "secondary faction"];
    for k in diffs.keys() {
        assert!(allowed.contains(k), "unexpected difference in {k}");
    }
    assert_eq!(diffs.get("type").map_or(0, Vec::len), 3, "retyped gates");
    assert_eq!(
        diffs.get("conn difficulty"),
        Some(&vec![179]),
        "end connection"
    );
}
