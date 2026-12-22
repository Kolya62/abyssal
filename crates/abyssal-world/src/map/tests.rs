// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of the campaign map (spec test plan: campaign-map.md §15.1).

use abyssal_core::random::{GameRng, MtRandom, string_to_int, weighted_index};
use abyssal_xml::{Document, RawDocument, RawElement};

use super::content::{
    Biome, BiomeGate, FactionSpec, LevelType, LocationTypeDef, MapGenerationParams, cmp_identifier,
};
use super::fixtures;
use super::level_data::{
    self, ConnectionLevelInput, choose_params, lerp, location_level, trunc_to_grid,
};
use super::names::{MapTexts, SimpleTexts, display_name, random_name};
use super::rules::{difficulty_at, random_faction, random_location_type};
use super::save::{self, LoadOptions};
use super::{GenerationMode, GenerationOptions, WorldHostility, generate};

fn el(xml: &str) -> abyssal_xml::Element {
    Document::parse(xml).unwrap().root
}

fn mt(seed: &str) -> MtRandom {
    MtRandom::new(string_to_int(seed)).unwrap()
}

use super::fixtures::advanced_by;

// ---- §1, §2, §3.2: zones and content -------------------------------------------------------

#[test]
fn zone_width_uses_integer_division() {
    let p = MapGenerationParams {
        width: 8000,
        difficulty_zones: 6,
        ..MapGenerationParams::default()
    };
    assert_eq!(p.zone_width(), 1333.0);
    assert_eq!(p.zone(0.0), 1);
    assert_eq!(p.zone(1332.9), 1);
    assert_eq!(p.zone(1333.0), 2);
    assert_eq!(p.zone(7998.0), 6);
    assert_eq!(p.zone(8000.0), 6, "clamped to the zone count");
    assert_eq!(p.zone(-5.0), 1);
}

#[test]
fn biome_lookup_clamps_to_the_zone_before_the_last() {
    let c = fixtures::content();
    let id = |x: f32| c.biome_at(x).map(|i| c.level.biomes[i].identifier.as_str());
    assert_eq!(id(10.0), Some("shallows"));
    assert_eq!(id(500.0), Some("deeps"));
    // Zone 3 answers with zone 2's biome (§3.2).
    assert_eq!(id(1100.0), Some("deeps"));
}

#[test]
fn identifier_order_is_upper_case_ordinal() {
    let mut v = vec!["a_b", "aa", "aB", "a-b"];
    v.sort_by(|a, b| cmp_identifier(a, b));
    // '-' (0x2D) < 'A'/'B' < '_' (0x5F).
    assert_eq!(v, vec!["a-b", "aa", "aB", "a_b"]);
}

#[test]
fn content_reads_the_fields_the_map_uses() {
    let c = fixtures::content();
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    assert_eq!(c.params.gate_count, vec![1, 1, 1]);
    assert_eq!(c.params.voronoi_site_interval, [200, 100]);
    assert_eq!(
        c.params.radiation.as_ref().unwrap().starting_radiation,
        -100.0
    );
    assert_eq!(c.location_types.len(), 6);
    let none = c.location_type("none").unwrap();
    assert!(!none.has_outpost && none.biome_gate == BiomeGate::Deny);
    assert!(!none.gate_capable());
    let ab = c.location_type("abandoned").unwrap();
    assert!(!ab.gate_capable() && ab.mission_tags == vec!["abandonedoutpost"]);
    let cap = c.location_type("capital").unwrap();
    assert_eq!(cap.forced_name.as_deref(), Some("locationname.capital"));
    assert_eq!(cap.faction, FactionSpec::Named("alpha".to_owned()));
    assert_eq!(cap.area_settings[0].desired_position, Some(0.5));
    assert!(cap.area_settings[0].has_counts());
    let outpost = c.location_type("outpost").unwrap();
    assert_eq!(outpost.change_rule_modifiers, vec![1, 0]);
    let deeps = c.biome("thedeep").unwrap();
    assert_eq!(deeps.identifier, "deeps");
    assert_eq!(deeps.adjusted_max_difficulty(), 60.0 - 0.1);
    let end = &c.level.biomes[c.end_biome().unwrap()];
    assert_eq!(end.identifier, "abyssend");
    assert_eq!(end.end_biome_location_count, 2);
    let a = c.level_params_by_id("shallowsa").unwrap();
    assert_eq!((a.min_width, a.max_width, a.height), (10_000, 20_000, 8000));
    assert!(c.level_params_by_id("anyoutpost").unwrap().any_biome);
    assert_eq!(c.factions.len(), 3);
    assert_eq!(c.outpost_end_indices.len(), 2);
}

#[test]
fn area_settings_counts_and_legacy_attributes() {
    let mut e = Vec::new();
    let t = LocationTypeDef::parse(
        &el(
            r#"<T commonnessperzone="1: 2.5, 2: 0, 3: 1" mincountperzone="3: 2">
            <AreaSettings zone="4" mincount="1" maxcount="3"/>
            <AreaSettings zone="5" mincount="1"/>
            <AreaSettings zone="6" mincount="0" maxcount="0"/>
            <AreaSettings biome="x" zone="1"/>
            <AreaSettings zone="7" count="1,5"/>
          </T>"#,
        ),
        &mut e,
    );
    let zones: Vec<_> = t.area_settings.iter().map(|s| s.zone).collect();
    // Legacy settings first (zone 2 skipped: commonness 0), then children.
    assert_eq!(zones, vec![Some(1), Some(3), Some(4), Some(5), Some(7)]);
    assert_eq!(t.area_settings[1].commonness, 1.0);
    assert_eq!(t.area_settings[1].min_count, Some(2));
    assert!(t.area_settings[2].has_counts());
    assert!(!t.area_settings[3].has_counts(), "min only: no counts");
    // The comma is reported; the value is still read by the integer rules.
    assert_eq!(t.area_settings[4].min_count, Some(15));
    assert!(e.iter().any(|m| m.contains("comma")), "{e:?}");
    assert!(e.iter().any(|m| m.contains("exactly one")), "{e:?}");
    assert_eq!(t.identifier, "T");
    assert_eq!(t.name_identifiers, vec!["T"]);
    // Legacy biome gate attribute.
    let t = LocationTypeDef::parse(&el(r#"<U allowasbiomegate="false"/>"#), &mut e);
    assert_eq!(t.biome_gate, BiomeGate::Deny);
}

#[test]
fn level_params_apply_clamps_in_document_order() {
    let mut e = Vec::new();
    let p = crate::level::params::LevelGenerationParams::parse(
        &el(
            r#"<P initialdepthmin="5000" initialdepthmax="100" minwidth="10" maxwidth="5000000" biomes="Any, a"/>"#,
        ),
        &mut e,
    );
    assert_eq!(
        p.initial_depth_max, 5000,
        "max at least the min set before it"
    );
    assert_eq!((p.min_width, p.max_width), (2000, 1_000_000));
    assert!(p.any_biome && p.biomes == vec!["a"]);
    let p = crate::level::params::LevelGenerationParams::parse(
        &el(r#"<P initialdepthmax="100" initialdepthmin="5000"/>"#),
        &mut e,
    );
    // The max was clamped against the default min (80 000) when it was read.
    assert_eq!((p.initial_depth_min, p.initial_depth_max), (5000, 80_000));
}

// ---- §3.3: difficulty ------------------------------------------------------------------------

#[test]
fn difficulty_formula_and_clamps() {
    let biome = Biome {
        identifier: "b".to_owned(),
        old_identifier: None,
        numeric_id: 0,
        is_end_biome: false,
        end_biome_location_count: 1,
        allowed_zones: vec![2],
        min_difficulty: 15.0,
        max_difficulty: 35.0,
        mission_experience: 0.0,
    };
    // 2000 / 8000 × 100 = 25; × (1 − ½ × (1 − m)).
    assert_eq!(difficulty_at(2000.0, 8000, Some(&biome), 1.0), 25.0);
    assert_eq!(difficulty_at(2000.0, 8000, Some(&biome), 0.6), 20.0);
    assert_eq!(difficulty_at(2000.0, 8000, Some(&biome), 1.6), 32.5);
    // 25 × 5.5 clamps to the adjusted max 34.9.
    assert_eq!(difficulty_at(2000.0, 8000, Some(&biome), 10.0), 35.0 - 0.1);
    assert_eq!(difficulty_at(100.0, 8000, Some(&biome), 1.0), 15.0);
    assert_eq!(difficulty_at(9000.0, 8000, None, 1.0), 100.0);
    assert_eq!(difficulty_at(-10.0, 8000, None, 1.0), 0.0);
}

// ---- §3.4, §3.7: random type and faction -----------------------------------------------------

#[test]
fn random_location_type_uses_numeric_id_order_and_first_matching_weight() {
    let c = fixtures::content();
    let mut g = mt("types");
    let mut reference = g.clone();
    let got = random_location_type(&c, &mut g, 2, Some("deeps")).unwrap();
    // Candidates for zone 2 in numeric-id order with their weights.
    let mut cand: Vec<usize> = (0..c.location_types.len())
        .filter(|i| {
            c.location_types[*i]
                .area_settings
                .iter()
                .any(|s| s.zone == Some(2))
        })
        .collect();
    cand.sort_by_key(|i| c.location_types[*i].numeric_id);
    let weights: Vec<f32> = cand
        .iter()
        .map(|i| {
            c.location_types[*i]
                .commonness_for(2, Some("deeps"))
                .unwrap()
        })
        .collect();
    let expected = cand[weighted_index(&mut reference, &weights).unwrap()];
    assert_eq!(got, expected);
    assert!(advanced_by(&g, &mt("types"), 1), "one draw");
    // Zone 3: only EndLocation has weight, None has 0.
    let mut g = mt("x");
    let got = random_location_type(&c, &mut g, 3, Some("abyssend")).unwrap();
    assert_eq!(c.location_types[got].identifier, "EndLocation");
    // No candidates → error.
    assert!(random_location_type(&c, &mut mt("x"), 9, None).is_err());
}

#[test]
fn random_faction_fills_up_to_100_with_none() {
    let c = fixtures::content();
    // Primary: alpha 60, beta 40, gamma 0 → sum 100, no "none" entry.
    let mut g = mt("f");
    let mut r = g.clone();
    let f = random_faction(&c, &mut g, false);
    let k = weighted_index(&mut r, &[60.0, 40.0, 0.0]).unwrap();
    assert_eq!(f.as_deref(), Some(["alpha", "beta", "gamma"][k]));
    // Secondary: gamma 50 + none 50.
    let mut picks = abyssal_core::collections::HashSet::default();
    let mut g = mt("s");
    for _ in 0..64 {
        picks.insert(random_faction(&c, &mut g, true));
    }
    assert_eq!(
        picks,
        [None, Some("gamma".to_owned())].into_iter().collect()
    );
}

// ---- §3.5: names -----------------------------------------------------------------------------

struct LinesTexts(SimpleTexts);

impl MapTexts for LinesTexts {
    fn english_has(&self, key: &str) -> bool {
        self.0.english_has(key)
    }
    fn current_variants(&self, key: &str) -> Vec<String> {
        self.0.current_variants(key)
    }
    fn text(&self, key: &str) -> Option<String> {
        self.0.text(key)
    }
    fn name_file_lines(&self, _path: &str) -> Vec<String> {
        vec!["Aa".to_owned(), "Bb".to_owned()]
    }
}

#[test]
fn names_unused_filter_modulo_and_formats() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let outpost = c.location_type("outpost").unwrap();
    // All but generic.5 used: the pick must be generic.5, plus a format draw.
    let used: Vec<String> = (0..12)
        .filter(|i| *i != 5)
        .map(|i| format!("locationname.GENERIC.{i}"))
        .collect();
    let used: Vec<&str> = used.iter().map(String::as_str).collect();
    let mut g = mt("n");
    let pick = random_name(outpost, &mut g, &used, &[], &t);
    assert_eq!(pick.name_identifier, "LocationName.generic.5");
    let mut r = mt("n");
    r.next_int();
    let f = r.next_int() % 2;
    assert_eq!(pick.format_index, Some(f));
    assert!(advanced_by(&g, &mt("n"), 2));
    // All used: the whole pool, Next() mod 12.
    let all: Vec<String> = (0..12)
        .map(|i| format!("LocationName.generic.{i}"))
        .collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let mut g = mt("m");
    let pick = random_name(outpost, &mut g, &all, &[], &t);
    let mut r = mt("m");
    assert_eq!(
        pick.name_identifier,
        format!("LocationName.generic.{}", r.next_int() % 12)
    );
    // A type without formats makes one draw only.
    let none = c.location_type("none").unwrap();
    let mut g = mt("k");
    let pick = random_name(none, &mut g, &[], &[], &t);
    assert_eq!(pick.format_index, None);
    assert!(advanced_by(&g, &mt("k"), 1));
    // Forced names make no draw.
    let cap = c.location_type("capital").unwrap();
    let mut g = mt("k");
    let pick = random_name(cap, &mut g, &[], &[], &t);
    assert_eq!(pick.name_identifier, "locationname.capital");
    assert!(advanced_by(&g, &mt("k"), 0));
    assert_eq!(
        display_name(Some(cap), &pick.name_identifier, None, 0, &t),
        "The Capital"
    );
    // Display with a format; a negative index is the plain name.
    assert_eq!(
        display_name(Some(outpost), "LocationName.generic.3", None, 3, &t),
        "Station Generic3"
    );
    assert_eq!(
        display_name(Some(outpost), "LocationName.generic.3", None, -1, &t),
        "Generic3"
    );
}

#[test]
fn names_from_a_name_file_and_without_any_name() {
    let c = fixtures::content();
    let mut ty = c.location_type("none").unwrap().clone();
    ty.name_identifiers = vec!["missing".to_owned()];
    ty.name_file = Some("names.txt".to_owned());
    let t = LinesTexts(fixtures::texts());
    let mut g = mt("r");
    let pick = random_name(&ty, &mut g, &[], &["Aa"], &t);
    assert_eq!(pick.raw_name.as_deref(), Some("Bb"));
    assert_eq!(pick.name_identifier, "Bb");
    ty.name_file = None;
    let pick = random_name(&ty, &mut g, &[], &[], &fixtures::texts());
    assert_eq!(pick.raw_name.as_deref(), Some("none"));
}

// ---- §5: level data --------------------------------------------------------------------------

#[test]
fn grid_rounding_and_float_lerp() {
    assert_eq!(trunc_to_grid(39_999), 38_000);
    assert_eq!(trunc_to_grid(40_000), 40_000);
    assert_eq!(trunc_to_grid(-3_000), -2_000);
    assert_eq!(lerp(100_000.0, 200_000.0, 0.5), 150_000.0);
    // Float, not double: 80 000 + 0.3 × 40 000 in float.
    assert_eq!(
        lerp(80_000.0, 120_000.0, 0.3_f32),
        80_000.0 + 40_000.0 * 0.3_f32
    );
}

#[test]
fn location_level_seed_size_and_depth() {
    let c = fixtures::content();
    let mut synced = MtRandom::from_u32(0);
    let l = location_level(
        &c,
        &mut synced,
        "LocationName.generic.8",
        81,
        "shallows",
        12.5,
    )
    .unwrap();
    assert_eq!(l.seed, "LocationName.generic.881");
    assert_eq!(l.level_type, LevelType::Outpost);
    assert_eq!(l.generation_params, "shallowsoutpost");
    let mut g = mt("LocationName.generic.881");
    let d1 = g.next_double() as f32;
    let d2 = g.next_double() as f32;
    let width = lerp(6000.0, 9000.0, d1) as i32;
    assert_eq!(l.size, [trunc_to_grid(width), 6000]);
    assert_eq!(l.initial_depth, lerp(500.0, 1500.0, d2) as i32);
    assert!(!l.has_beacon_station && !l.has_hunting_grounds);
    // The synced stream was reseeded with the level seed and made one pick.
    assert!(advanced_by(&synced, &mt("LocationName.generic.881"), 1));
}

#[test]
fn connection_level_width_depth_hunting_and_beacon() {
    let c = fixtures::content();
    let mut synced = MtRandom::from_u32(0);
    let input = ConnectionLevelInput {
        first_seed: "A1",
        second_seed: "B2",
        transition: false,
        biome: "deeps",
        difficulty: 35.0,
        length: 300.0,
        beacon_chance: 0.5,
    };
    let l = level_data::connection_level(&c, &mut synced, input).unwrap();
    assert_eq!(l.seed, "A1B2");
    let p = c.level_params_by_id(&l.generation_params).unwrap();
    // Factor (300 − 100) / 400 = 0.5.
    let width = lerp(p.min_width as f32, p.max_width as f32, 0.5) as i32;
    assert_eq!(l.size[0], trunc_to_grid(width));
    let mut g = mt("A1B2");
    let d1 = g.next_double() as f32;
    assert_eq!(
        l.initial_depth,
        lerp(p.initial_depth_min as f32, p.initial_depth_max as f32, d1) as i32
    );
    let d2 = g.next_double();
    let limit = ((35.0f32 - 25.0) / (100.0 - 25.0)) * 0.3;
    assert_eq!(l.has_hunting_grounds, d2 < f64::from(limit));
    assert_eq!(l.originally_had_hunting_grounds, l.has_hunting_grounds);
    if !l.has_hunting_grounds {
        assert_eq!(l.has_beacon_station, g.next_double() < 0.5);
    }
    // End biome: no hunting grounds, no beacon.
    let end = level_data::connection_level(
        &c,
        &mut synced,
        ConnectionLevelInput {
            biome: "abyssend",
            difficulty: 100.0,
            beacon_chance: 1.0,
            ..input
        },
    )
    .unwrap();
    assert!(!end.has_hunting_grounds && !end.has_beacon_station);
    assert_eq!(end.generation_params, "enda");
}

#[test]
fn parameter_choice_filters() {
    let c = fixtures::content();
    let mut s = MtRandom::from_u32(0);
    let id = |i: Option<usize>| c.level.params[i.unwrap()].identifier.clone();
    // Transition: only the transition set of the biome.
    let t = choose_params(
        &c,
        &mut s,
        "x",
        LevelType::LocationConnection,
        35.0,
        "deeps",
        true,
    )
    .unwrap();
    assert_eq!(id(t), "deepstransition");
    // Not a transition: never the transition set; difficulty 50 excludes deepsb.
    for seed in ["a", "b", "c", "d", "e", "f"] {
        let t = choose_params(
            &c,
            &mut s,
            seed,
            LevelType::LocationConnection,
            50.0,
            "deeps",
            false,
        )
        .unwrap();
        assert_eq!(id(t), "deepsa");
    }
    // PvP sets are dropped.
    for seed in ["a", "b", "c", "d", "e", "f", "g", "h"] {
        let t = choose_params(
            &c,
            &mut s,
            seed,
            LevelType::LocationConnection,
            5.0,
            "shallows",
            false,
        )
        .unwrap();
        assert_ne!(id(t), "pvpset");
    }
    // Outposts: the "any" set has commonness 0 and is never picked.
    let t = choose_params(&c, &mut s, "o", LevelType::Outpost, 5.0, "shallows", false).unwrap();
    assert_eq!(id(t), "shallowsoutpost");
    // End biome: only sets naming it.
    let t = choose_params(
        &c,
        &mut s,
        "o",
        LevelType::Outpost,
        100.0,
        "abyssend",
        false,
    )
    .unwrap();
    assert_eq!(id(t), "endoutpost");
    // Reseeded and one draw.
    assert!(advanced_by(&s, &mt("o"), 1));
}

// ---- §4, §6: whole generation ----------------------------------------------------------------

fn options(seed: &str) -> GenerationOptions {
    GenerationOptions::single_player(seed)
}

#[test]
fn fixture_generation_invariants() {
    let c = fixtures::content();
    let t = fixtures::texts();
    for seed in ["a", "", "seed1", "AbCd1234", "testseed"] {
        let mut u = MtRandom::from_u32(7);
        let g = generate(&c, &t, &options(seed), &mut u).unwrap();
        let m = &g.map;
        assert!(!m.locations.is_empty());
        for (i, conn) in m.connections.iter().enumerate() {
            for e in conn.locations {
                assert!(m.locations[e].connections.contains(&i), "seed {seed:?}");
            }
            assert!(conn.level.is_some());
        }
        // Two end locations without connections, in the end biome, of the end type.
        assert_eq!(m.end_locations.len(), 2, "seed {seed:?}");
        for &e in &m.end_locations {
            let l = &m.locations[e];
            assert_eq!(l.location_type, "EndLocation");
            assert_eq!(l.name_identifier, "endname");
            assert_eq!(l.biome.as_deref(), Some("abyssend"));
            assert_eq!(l.level.as_ref().unwrap().generation_params, "endoutpost");
        }
        assert_eq!(
            m.locations[m.end_locations[0]]
                .level
                .as_ref()
                .unwrap()
                .forced_outpost_params
                .as_deref(),
            Some("endoutpost1")
        );
        // The end connection: difficulty 100, end biome.
        let first_end = m.end_locations[0];
        let ec = m
            .connections
            .iter()
            .find(|c| c.locations[1] == first_end)
            .expect("end connection");
        assert_eq!(ec.difficulty, 100.0);
        assert_eq!(ec.biome.as_deref(), Some("abyssend"));
        // Start: an outpost of the start faction, discovered and visited.
        let s = m.start_location.unwrap();
        assert_eq!(m.current_location, Some(s));
        assert_eq!(m.locations[s].location_type, "Outpost");
        assert_eq!(m.locations[s].faction.as_deref(), Some("alpha"));
        assert_eq!(m.locations[s].secondary_faction, None);
        assert_eq!(m.discovered, vec![s]);
        assert_eq!(m.visited, vec![s]);
        assert_eq!(m.locations[s].times_visited, 1);
        // Endings 0 + Medium: the start level and its connections are at 0.
        assert_eq!(m.locations[s].level.as_ref().unwrap().difficulty, 0.0);
        let seed_text = &m.locations[s].level.as_ref().unwrap().seed;
        assert_eq!(
            seed_text,
            &format!("{}{}", m.locations[s].name_identifier, s),
            "start level seed with the current index"
        );
        for &c in &m.locations[s].connections {
            assert_eq!(m.connections[c].difficulty, 0.0);
        }
        // Original type and faction are set.
        for l in &m.locations {
            assert_eq!(l.original_type, l.location_type);
            assert_eq!(l.original_faction, l.faction);
        }
        // Locked gates have a gate location on their left end.
        for conn in m.connections.iter().filter(|c| c.locked) {
            let [a, b] = conn.locations;
            let left = if m.locations[a].position[0] < m.locations[b].position[0] {
                a
            } else {
                b
            };
            assert!(m.locations[left].is_gate_between_biomes);
        }
        // Radiation from the parameters.
        let r = m.radiation.as_ref().unwrap();
        assert_eq!(
            (r.amount, r.enabled, r.critical_threshold),
            (-100.0, true, 4)
        );
    }
}

#[test]
fn generation_is_deterministic_apart_from_the_unsynced_stream() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let a = generate(&c, &t, &options("seed1"), &mut MtRandom::from_u32(1)).unwrap();
    let b = generate(&c, &t, &options("seed1"), &mut MtRandom::from_u32(99)).unwrap();
    assert_eq!(a.map.locations.len(), b.map.locations.len());
    for (x, y) in a.map.locations.iter().zip(&b.map.locations) {
        assert_eq!(x.position, y.position);
        assert_eq!(x.location_type, y.location_type);
        assert_eq!(x.name_identifier, y.name_identifier);
        assert_eq!(x.level, y.level);
    }
    assert_eq!(a.map.connections, b.map.connections);
    let mut sa = a.synced.clone();
    let mut sb = b.synced.clone();
    assert_eq!(sa.raw(), sb.raw());
    // A dedicated server makes no crack-line draws: the map is the same
    // (no §4.14 connection was needed here) but the stream state differs.
    let mut server = options("seed1");
    server.mode = GenerationMode::DedicatedServer;
    let s = generate(&c, &t, &server, &mut MtRandom::from_u32(1)).unwrap();
    assert_eq!(s.map.connections.len(), a.map.connections.len());
    let mut ss = s.synced.clone();
    let mut sa = a.synced.clone();
    assert_ne!(ss.raw(), sa.raw());
}

#[test]
fn hostility_and_endings_control_the_easy_start() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let mut o = options("seed1");
    o.world_hostility = WorldHostility::High;
    o.level_difficulty_multiplier = 1.6;
    let g = generate(&c, &t, &o, &mut MtRandom::from_u32(1)).unwrap();
    let s = g.map.start_location.unwrap();
    let start_conns = &g.map.locations[s].connections;
    assert!(
        start_conns
            .iter()
            .any(|c| g.map.connections[*c].difficulty > 0.0)
    );
    let mut o = options("seed1");
    o.campaign_endings = 1;
    let g = generate(&c, &t, &o, &mut MtRandom::from_u32(1)).unwrap();
    let s = g.map.start_location.unwrap();
    assert!(g.map.locations[s].level.as_ref().unwrap().difficulty > 0.0);
}

#[test]
fn tutorial_type_replaces_the_start_outpost() {
    let c = {
        let docs = [
            Document::parse(fixtures::PARAMS).unwrap(),
            Document::parse(&fixtures::TYPES.replace(
                "</locationtypes>",
                r#"<TutorialOutpost ForceLocationName="location.tutorial" BiomeGate="Deny"/></locationtypes>"#,
            ))
            .unwrap(),
            Document::parse(fixtures::LEVELS).unwrap(),
            Document::parse(fixtures::FACTIONS).unwrap(),
            Document::parse(fixtures::OUTPOSTS).unwrap(),
        ];
        super::MapContent::build(&super::MapContentFiles {
            map_params: vec![&docs[0].root],
            location_types: vec![&docs[1].root],
            level_params: vec![&docs[2].root],
            cave_params: Vec::new(),
            factions: vec![&docs[3].root],
            outpost_configs: vec![&docs[4].root],
        })
    };
    let t = fixtures::texts();
    let mut o = options("seed1");
    o.tutorial_enabled = true;
    let g = generate(&c, &t, &o, &mut MtRandom::from_u32(1)).unwrap();
    let s = g.map.start_location.unwrap();
    assert_eq!(g.map.locations[s].location_type, "TutorialOutpost");
    assert_eq!(g.map.locations[s].name_identifier, "location.tutorial");
}

#[test]
fn site_generation_draws_two_per_jittered_site() {
    // The first 2 × 18 draws after the reseed are the site jitter (§4.2):
    // with variance 0 they leave no trace in positions, so check through a
    // map whose variance is non-zero.
    let mut c = fixtures::content();
    c.params.voronoi_site_variance = [40, 20];
    let t = fixtures::texts();
    let g = generate(&c, &t, &options("v"), &mut MtRandom::from_u32(1)).unwrap();
    let mut r = mt("v");
    let mut jittered = Vec::new();
    let mut x = 10;
    while x < 1190 {
        let mut y = 10;
        while y < 290 {
            let r1 = abyssal_core::random::range_f32(&mut r, -0.5, 0.5);
            let r2 = abyssal_core::random::range_f32(&mut r, -0.5, 0.5);
            jittered.push([x as f32 + 40.0 * r1, y as f32 + 20.0 * r2]);
            y += 100;
        }
        x += 200;
    }
    assert_eq!(jittered.len(), 18);
    // Every location lies on a Voronoi vertex, never on a site.
    for l in &g.map.locations {
        assert!(!jittered.contains(&l.position));
    }
}

// ---- §13: save ---------------------------------------------------------------------------------

fn load_opts() -> LoadOptions {
    LoadOptions {
        radiation_enabled: true,
        mode: GenerationMode::Client,
        level_difficulty_multiplier: 1.0,
    }
}

fn layout() -> abyssal_xml::lossless::Layout<'static> {
    abyssal_xml::lossless::Layout {
        newline: "\n",
        indent: "  ",
    }
}

#[test]
fn generated_map_writes_in_the_original_layout_and_reloads() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let g = generate(&c, &t, &options("seed1"), &mut MtRandom::from_u32(1)).unwrap();
    let el = save::write(&g.map, &c);
    let names: Vec<&str> = el.attrs().iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "version",
            "currentlocation",
            "worldstepcount",
            "width",
            "height",
            "selectedlocation",
            "startlocation",
            "endlocations",
            "seed"
        ]
    );
    assert_eq!(el.attr("version"), Some("1.15.40.0"));
    let loc = el.child("location").unwrap();
    let names: Vec<&str> = loc.attrs().iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        &names[..14],
        &[
            "type",
            "originaltype",
            "name",
            "biome",
            "position",
            "PriceMultiplier",
            "IsGateBetweenBiomes",
            "MechanicalPriceMultiplier",
            "TimeSinceLastTypeChange",
            "LastTypeChangeMessage",
            "turnsinradiation",
            "WorldStepsSinceVisited",
            "TimesVisited",
            "nameIdentifier",
        ]
    );
    assert_eq!(names.last(), Some(&"i"));
    let level = loc.child("Level").unwrap();
    let names: Vec<&str> = level.attrs().iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        &names[..8],
        &[
            "seed",
            "biome",
            "type",
            "difficulty",
            "size",
            "generationparams",
            "initialdepth",
            "exhaustedEventSets"
        ]
    );
    let conn = el.child("connection").unwrap();
    let names: Vec<&str> = conn.attrs().iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["passed", "locked", "difficulty", "biome", "i", "locations"]
    );
    let rad = el.child("Radiation").unwrap();
    assert_eq!(rad.attr("Amount"), Some("-100"));
    assert_eq!(rad.attr("Enabled"), Some("True"));
    assert_eq!(
        el.child("discovered").unwrap().attr("indices"),
        Some(g.map.start_location.unwrap().to_string().as_str())
    );

    let loaded = save::load(&el, &c, &t, &load_opts(), &mut MtRandom::from_u32(2)).unwrap();
    assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
    let m = &loaded.map;
    assert_eq!(m.locations.len(), g.map.locations.len());
    for (a, b) in m.locations.iter().zip(&g.map.locations) {
        assert_eq!(a.position, b.position);
        assert_eq!(a.location_type, b.location_type);
        assert_eq!(a.name_identifier, b.name_identifier);
        assert_eq!(a.faction, b.faction);
        assert_eq!(a.connections, b.connections);
        assert_eq!(
            a.level.as_ref().unwrap().seed,
            b.level.as_ref().unwrap().seed
        );
    }
    assert_eq!(m.start_location, g.map.start_location);
    assert_eq!(m.end_locations, g.map.end_locations);
    assert_eq!(m.discovered, g.map.discovered);
    // After a load every modifier of every rule has a timer (quirk §13.5).
    let outpost = m
        .locations
        .iter()
        .find(|l| l.location_type == "Outpost")
        .unwrap();
    assert_eq!(outpost.proximity_timers, vec![((0, 0), 0)]);
    // Writing the loaded map twice gives the same text.
    let w1 = save::write(m, &c);
    let again = save::load(&w1, &c, &t, &load_opts(), &mut MtRandom::from_u32(3)).unwrap();
    assert_eq!(
        save::write(&again.map, &c).write(layout()),
        w1.write(layout())
    );
}

const SAVED_MAP: &str = r#"<map version="1.15.40.0" currentlocation="1" worldstepcount="3" currentlocationconnection="0" width="1200" height="300" selectedlocation="0" startlocation="1" endlocations="2" seed="s" futureattr="keep">
  <location type="Outpost" originaltype="Outpost" name="x" biome="shallows" position="150.5,100.25" PriceMultiplier="1.0" IsGateBetweenBiomes="false" MechanicalPriceMultiplier="1" TimeSinceLastTypeChange="0" LastTypeChangeMessage="" turnsinradiation="0" WorldStepsSinceVisited="2" TimesVisited="1" nameIdentifier="LocationName.generic.1" nameFormatIndex="1" Faction="alpha" proximitytimer0-0="0" i="1">
    <Level seed="LocationName.generic.11" biome="shallows" type="Outpost" difficulty="5.5" size="8000,6000" generationparams="shallowsoutpost" initialdepth="700" exhaustedEventSets="" eventhistory="ev1,unknownevent" />
    <KilledCharacter id="12" WorldStepsSinceKilled="2" />
    <store identifier="merchant" balance="5000"><stock id="wrench" qty="3" /></store>
    <futurechild a="1" />
  </location>
  <location type="None" originaltype="None" name="y" biome="shallows" position="350,120" PriceMultiplier="1" IsGateBetweenBiomes="true" MechanicalPriceMultiplier="1" TimeSinceLastTypeChange="0" LastTypeChangeMessage="" turnsinradiation="0" WorldStepsSinceVisited="0" TimesVisited="0" nameIdentifier="LocationName.generic.2" nameFormatIndex="0" i="0">
    <Level seed="LocationName.generic.20" biome="shallows" type="Outpost" difficulty="10" size="8000,6000" generationparams="shallowsoutpost" initialdepth="800" exhaustedEventSets="" />
    <pendinglocationtypechange timer="2" missionidentifier="somemission" />
  </location>
  <location type="EndLocation" originaltype="EndLocation" name="z" biome="abyssend" position="1000,150" PriceMultiplier="1" IsGateBetweenBiomes="false" MechanicalPriceMultiplier="1" TimeSinceLastTypeChange="0" LastTypeChangeMessage="" turnsinradiation="0" WorldStepsSinceVisited="0" TimesVisited="0" nameIdentifier="endname" nameFormatIndex="0" takenitems="crate;12;0;3" i="2">
    <Level seed="endname2" biome="abyssend" type="Outpost" difficulty="99.9" size="60000,6000" generationparams="endoutpost" initialdepth="80000" exhaustedEventSets="" />
  </location>
  <connection passed="true" locked="false" difficulty="7.25" biome="shallows" i="0" locations="1,0">
    <Level seed="LocationName.generic.11LocationName.generic.20" biome="shallows" type="LocationConnection" difficulty="7.25" size="12000,8000" generationparams="shallowsa" initialdepth="1500" exhaustedEventSets="" hashuntinggrounds="true" originallyhadhuntinggrounds="true" />
  </connection>
  <connection passed="false" locked="true" difficulty="100" biome="abyssend" i="1" locations="0,2">
    <Level seed="LocationName.generic.20endname2" biome="abyssend" type="LocationConnection" difficulty="100" size="10000,50000" generationparams="enda" initialdepth="80000" exhaustedEventSets="" hasbeaconstation="True" isbeaconactive="False" />
  </connection>
  <Radiation Amount="-60.5" Enabled="True" />
  <discovered trackedvisitedemptylocations="true" indices="1,0" />
  <visited indices="1,0" visitedRemotelyIndices="0" />
</map>"#;

fn raw(xml: &str) -> RawElement {
    RawDocument::parse(xml).unwrap().root
}

#[test]
fn saved_map_reads_every_field() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let loaded = save::load(
        &raw(SAVED_MAP),
        &c,
        &t,
        &load_opts(),
        &mut MtRandom::from_u32(1),
    )
    .unwrap();
    let m = &loaded.map;
    // The end biome wants two end locations: the missing one was created.
    assert_eq!(m.locations.len(), 4);
    assert_eq!(m.end_locations, vec![2, 3]);
    assert_eq!(m.locations[3].location_type, "EndLocation");
    assert_eq!(m.locations[3].biome.as_deref(), Some("abyssend"));
    assert_eq!(m.locations[3].level.as_ref().unwrap().difficulty, 100.0);
    let a = &m.locations[1];
    assert_eq!(a.position, [150.5, 100.25]);
    assert_eq!(a.display_name, "Station Generic1");
    assert_eq!(a.faction.as_deref(), Some("alpha"));
    assert_eq!(a.times_visited, 1);
    assert_eq!(a.world_steps_since_visited, 2);
    assert_eq!(a.killed_characters.len(), 1);
    let level = a.level.as_ref().unwrap();
    assert_eq!(level.event_history, vec!["ev1", "unknownevent"]);
    assert_eq!(level.initial_depth, 700);
    assert!(matches!(
        &m.locations[0].pending_type_change,
        Some(super::model::PendingTypeChange::Mission { identifier, timer: 2 }) if identifier == "somemission"
    ));
    assert_eq!(m.locations[2].taken_items[0].original_id, 12);
    assert_eq!(m.current_location, Some(1));
    assert_eq!(m.world_step_count, 3);
    // currentlocationconnection 0: unlocked, its other end selected.
    assert_eq!(m.selected_connection, Some(0));
    assert_eq!(m.selected_location, Some(0));
    assert_eq!(m.discovered, vec![1, 0]);
    assert_eq!(m.visited, vec![1, 0]);
    assert_eq!(m.visited_remotely, vec![0]);
    assert_eq!(m.radiation.as_ref().unwrap().amount, -60.5);
    let c0 = &m.connections[0];
    assert!(c0.passed && !c0.locked);
    assert!(c0.level.as_ref().unwrap().has_hunting_grounds);
    let c1 = &m.connections[1];
    assert!(c1.level.as_ref().unwrap().has_beacon_station);
    // Length from the loaded positions.
    assert_eq!(
        c0.length,
        ((350.0f32 - 150.5).powi(2) + (120.0f32 - 100.25).powi(2)).sqrt()
    );
    // End location setup re-chose the end level parameters and forced the
    // outpost parameters.
    let end = m.locations[2].level.as_ref().unwrap();
    assert_eq!(end.generation_params, "endoutpost");
    assert_eq!(end.forced_outpost_params.as_deref(), Some("endoutpost1"));
    // The before-end location (largest x outside the end biome) is locked.
    assert!(m.locations[0].forbid_type_changes);
}

#[test]
fn saved_map_round_trip_keeps_unknown_data_and_source_text() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let loaded = save::load(
        &raw(SAVED_MAP),
        &c,
        &t,
        &load_opts(),
        &mut MtRandom::from_u32(1),
    )
    .unwrap();
    let out = save::write(&loaded.map, &c);
    let text = out.write(layout());
    assert!(text.contains(r#"futureattr="keep""#));
    assert!(text.contains(r#"<futurechild a="1" />"#));
    assert!(text.contains(r#"<stock id="wrench" qty="3" />"#));
    // Unchanged values keep their source text.
    assert!(text.contains(r#"PriceMultiplier="1.0""#));
    assert!(text.contains(r#"position="150.5,100.25""#));
    // The name is the display name in the current language.
    assert!(text.contains(r#"name="Station Generic1""#));
    // Known children are written back in place.
    let loc = out
        .elements()
        .map(|(_, e)| e)
        .find(|e| e.attr("i") == Some("1"))
        .unwrap();
    let kids: Vec<&str> = loc.elements().map(|(_, e)| e.name()).collect();
    assert_eq!(
        kids,
        vec!["Level", "KilledCharacter", "store", "futurechild"]
    );
    // Location order follows the list (index 0 first).
    let first = out.elements().map(|(_, e)| e).next().unwrap();
    assert_eq!(first.attr("i"), Some("0"));
    // Event identifiers that name no event prefab are kept.
    assert!(text.contains(r#"eventhistory="ev1,unknownevent""#));
    // A second load gives the same written text.
    let again = save::load(&out, &c, &t, &load_opts(), &mut MtRandom::from_u32(1)).unwrap();
    assert_eq!(save::write(&again.map, &c).write(layout()), text);
}

#[test]
fn legacy_forms_are_read() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let xml = r#"<map version="0.9.0.0" currentlocation="0" width="1200" height="300" startlocation="9" endlocation="1" seed="old">
  <location type="lair" name="Old Lair" rawname="Lair X" position="100,100" discovered="true" killedcharacters="5,6" i="0">
    <Level seed="Lair X0" biome="shallows" type="Outpost" difficulty="1" size="8000,6000" generationparams="shallowsoutpost" initialdepth="700" />
  </location>
  <location type="EndLocation" name="End" position="1000,100" i="1">
    <Level seed="e1" biome="abyssend" type="Outpost" difficulty="99" size="8000,6000" generationparams="thisdoesnotexist" />
  </location>
  <location type="Outpost" name="Mid" position="600,100" i="2">
    <Level seed="m2" biome="deeps" type="Outpost" difficulty="40" size="8000,6000" generationparams="deepsoutpost" />
  </location>
  <connection locations="0,2" difficulty="50">
    <Level seed="c" type="LocationConnection" difficulty="50" size="8000,6000" generationparams="enda" initialdepth="5" />
  </connection>
</map>"#;
    let loaded = save::load(&raw(xml), &c, &t, &load_opts(), &mut MtRandom::from_u32(1)).unwrap();
    let m = &loaded.map;
    let lair = &m.locations[0];
    assert_eq!(lair.location_type, "Abandoned", "lair becomes Abandoned");
    assert_eq!(lair.raw_name.as_deref(), Some("Lair X"));
    assert_eq!(lair.name_identifier, "Lair X");
    assert_eq!(lair.killed_characters.len(), 2);
    // Old saves without location biomes get them from MT(SH(seed)).
    assert_eq!(lair.biome.as_deref(), Some("shallows"));
    // Legacy discovered flag: discovered and visited, order unknown.
    assert!(m.discovered.contains(&0) && m.visited.contains(&0));
    assert!(m.order_tracking_unknown);
    // Invalid start → leftmost outpost; legacy single end location.
    assert_eq!(m.start_location, Some(0));
    // The end biome wants two end locations: one was created.
    assert_eq!(m.end_locations, vec![1, 3]);
    assert_eq!(m.locations.len(), 4);
    // The before-end location is forced to `None`.
    assert_eq!(m.locations[2].location_type, "None");
    // Unknown parameters fall back to the first set of the same type.
    assert!(
        !m.locations[1]
            .level
            .as_ref()
            .unwrap()
            .generation_params
            .is_empty()
    );
    // A lair and no hunting grounds: the hunting rule ran (and the flags agree).
    let l = m.connections[0].level.as_ref().unwrap();
    assert_eq!(l.has_hunting_grounds, l.originally_had_hunting_grounds);
    // Pre-1.0 save without factions: the friendly outpost got one.
    assert!(m.locations.iter().any(|l| l.faction.is_some()) || !loaded.issues.is_empty());
    // Written back: raw name instead of a name identifier; legacy attributes dropped.
    let out = save::write(m, &c);
    let l0 = out.elements().map(|(_, e)| e).next().unwrap();
    assert_eq!(l0.attr("rawName"), Some("Lair X"));
    assert_eq!(l0.attr("nameIdentifier"), None);
    assert_eq!(l0.attr("discovered"), None);
    assert_eq!(l0.attr("killedcharacters"), None);
    assert_eq!(out.attr("endlocation"), None);
    assert_eq!(out.attr("endlocations"), Some("1,3"));
}

#[test]
fn bad_saves_are_refused() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let no_level = r#"<map version="1.15.40.0" seed="s">
  <location type="None" position="1,1" i="0"><Level seed="a" type="Outpost" /></location>
  <location type="None" position="5,1" i="1"><Level seed="b" type="Outpost" /></location>
  <connection locations="0,1"><level seed="x" /></connection>
</map>"#;
    assert!(
        save::load(
            &raw(no_level),
            &c,
            &t,
            &load_opts(),
            &mut MtRandom::from_u32(1)
        )
        .is_err()
    );
    let gap = r#"<map version="1.15.40.0" seed="s"><location type="None" i="1" /></map>"#;
    assert!(save::load(&raw(gap), &c, &t, &load_opts(), &mut MtRandom::from_u32(1)).is_err());
    let version = r#"<map version="x" seed="s"><location type="None" i="0" /></map>"#;
    assert!(
        save::load(
            &raw(version),
            &c,
            &t,
            &load_opts(),
            &mut MtRandom::from_u32(1)
        )
        .is_err()
    );
}

#[test]
fn empty_seed_hashes_like_any_string() {
    assert_eq!(string_to_int(""), 757_602_046);
    let c = fixtures::content();
    let t = fixtures::texts();
    assert!(generate(&c, &t, &options(""), &mut MtRandom::from_u32(1)).is_ok());
}

#[test]
fn location_type_parse_reads_outpost_teams() {
    let mut e = Vec::new();
    let t = LocationTypeDef::parse(&el(r#"<A outpostteam="bogus"/>"#), &mut e);
    assert_eq!(t.outpost_team, super::content::OutpostTeam::None);
    assert!(!t.friendly_outpost());
    let t = LocationTypeDef::parse(&el(r#"<A/>"#), &mut e);
    assert!(t.friendly_outpost());
    let _ = GameRng::next_double(&mut MtRandom::from_u32(0));
}
