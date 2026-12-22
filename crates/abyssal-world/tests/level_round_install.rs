// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The full level pipeline (stages 1–23, `build_level`) over every vanilla
//! level generation parameter set with Humpback as the main sub: no
//! errors, every check value drawn, wall bodies and meshes made, outposts
//! placed and reachable from the main path, the main path passable for the
//! sub (`docs/specs/level-generation.md` §29, `outpost-generation.md`
//! §16). Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test level_round_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use abyssal_core::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use abyssal_content::level_objects::LevelObjectPrefabs;
use abyssal_content::outposts::OutpostContent;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::random::{MtRandom, SyncedStreams};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::World;
use abyssal_world::level::data::{RandomRequest, create_random};
use abyssal_world::level::{
    BuiltLevel, CheckStage, Level, LevelGenContent, LevelLocation, LevelRng, MainSubPlacement,
    RoundContent, RoundRequest, TunnelType, build_level,
};

struct Content {
    level: LevelGenContent,
    prefabs: MapPrefabs,
    outposts: OutpostContent,
    objects: LevelObjectPrefabs,
    humpback: abyssal_xml::Element,
}

fn content() -> Content {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| matches!(p.origin, abyssal_content::PackageOrigin::Vanilla))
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
    let prefabs = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let humpback = abyssal_formats::sub_file::read_submarine_file(
        &install.root.join("Content/Submarines/Humpback.sub"),
    )
    .expect("humpback")
    .root;
    let objects = LevelObjectPrefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    for (_, e) in &objects.errors {
        eprintln!("level objects: {e}");
    }
    Content {
        objects,
        level: LevelGenContent::from_reports(&reports),
        outposts: abyssal_content::outposts::build_from_reports(&reports),
        prefabs,
        humpback,
    }
}

fn reachable(level: &Level, from: usize) -> HashSet<usize> {
    let mut seen = HashSet::default();
    let mut stack = vec![from];
    while let Some(w) = stack.pop() {
        if seen.insert(w) {
            stack.extend(level.waypoints[w].links.iter().copied());
        }
    }
    seen
}

/// Share of main path waypoints with no wall within `r` (sub half size).
fn passable_share(level: &Level, r: f32) -> f32 {
    let main = level.main_path();
    let free = main
        .waypoints
        .iter()
        .filter(|w| {
            let p = level.waypoints[**w].position();
            !level.is_inside_wall(p) && level.too_close_cells(p, r).is_empty()
        })
        .count();
    free as f32 / main.waypoints.len().max(1) as f32
}

fn check(
    built: &BuiltLevel,
    world: &World,
    prefabs: &MapPrefabs,
    sub_half: f32,
    expect_outposts: bool,
    stats: &mut Stats,
) {
    let level = &built.level;
    for stage in CheckStage::ALL {
        if !matches!(stage, CheckStage::LevelGenParams | CheckStage::Size) {
            assert_ne!(level.checks.get(stage), 0, "{stage:?}");
        }
    }
    if level.params.no_level_geometry {
        return;
    }
    assert!(!level.batches.is_empty(), "no wall batches");
    let fixtures: usize = level
        .batches
        .iter()
        .map(|b| level.bodies[b.body].fixtures.len())
        .sum();
    assert!(fixtures > 0, "no wall fixtures");
    assert_eq!(level.meshes.len(), level.batches.len());
    for w in &level.extra_walls {
        assert!(w.body_id.is_some(), "extra wall without a body");
        assert!(w.mesh.is_some(), "extra wall without a mesh");
    }
    assert!(level.top_barrier.is_some() && level.bottom_barrier.is_some());
    assert!(!level.objects.is_empty(), "no level objects");
    for (i, wp) in level.waypoints.iter().enumerate() {
        if wp.removed {
            assert!(wp.links.is_empty());
            continue;
        }
        assert!(wp.entity_id.is_some(), "waypoint {i} has no entity id");
        for &l in &wp.links {
            assert!(level.waypoints[l].links.contains(&i));
        }
    }
    let ids: HashSet<_> = level.waypoints.iter().filter_map(|w| w.entity_id).collect();
    let live = level
        .waypoints
        .iter()
        .filter(|w| w.entity_id.is_some())
        .count();
    assert_eq!(ids.len(), live, "duplicate waypoint ids");
    let main = level.main_path();
    let reach = reachable(level, main.waypoints[0]);
    for t in &level.tunnels {
        if t.tunnel_type != TunnelType::Cave
            && let Some(w) = t.waypoints.first()
        {
            assert!(reach.contains(w), "tunnel not connected");
        }
    }
    if expect_outposts {
        stats.outposts += 1;
        let o = built.start_outpost.expect("start outpost");
        let ring: Vec<usize> = (0..level.waypoints.len())
            .filter(|&w| level.waypoints[w].submarine == Some(o) && !level.waypoints[w].removed)
            .collect();
        assert!(!ring.is_empty(), "no outpost ring");
        let b = abyssal_sim::outpost::dock::own_borders(&world.submarines[o], prefabs);
        if !ring.iter().any(|w| reach.contains(w)) {
            eprintln!("    OUTPOST UNREACHABLE (outpost borders {}x{})", b.w, b.h);
            stats.unreachable_outposts += 1;
        }
    }
    let share = passable_share(level, sub_half);
    if share <= 0.5 {
        eprintln!("    MAIN PATH NARROW: free at {:.0} %", share * 100.0);
        stats.narrow += 1;
    }
}

#[derive(Default)]
struct Stats {
    unreachable_outposts: usize,
    narrow: usize,
    outposts: usize,
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_levels_build_fully() {
    let c = content();
    let round_content = RoundContent {
        level: &c.level,
        prefabs: &c.prefabs,
        outposts: &c.outposts,
        unnamed_sub_name: "Unnamed",
        level_objects: Some(&c.objects),
    };
    let mut generated = 0;
    let mut warnings_total = 0;
    let mut stats = Stats::default();
    let only = std::env::var("LEVEL_PARAMS").ok();
    for p in c.level.params_by_numeric_id() {
        if only
            .as_deref()
            .is_some_and(|o| !o.eq_ignore_ascii_case(&p.identifier))
        {
            continue;
        }
        for (k, seed) in ["a", "testseed", "1537834231"].iter().enumerate() {
            let mut streams = SyncedStreams {
                synced: MtRandom::from_u32(7),
                client_only: Some(MtRandom::from_u32(7)),
            };
            let mut warnings = Vec::new();
            let data = {
                let mut rng = LevelRng::new(&mut streams, seed, true);
                create_random(
                    &c.level,
                    &mut rng,
                    &RandomRequest {
                        seed: (*seed).to_owned(),
                        difficulty: Some(50.0),
                        params: Some(Arc::clone(p)),
                        biome: p.biomes.first().cloned().unwrap_or_default(),
                        ..RandomRequest::default()
                    },
                    &mut warnings,
                )
                .unwrap_or_else(|e| panic!("{}: {e}", p.identifier))
            };
            let mut world = World::new();
            let sub = world
                .load_submarine(&c.humpback, &c.prefabs, [0.0, 1_000_000.0])
                .expect("humpback loads");
            let mut req = RoundRequest::new(&data);
            req.mirror = k == 1;
            req.main_sub = Some(sub);
            req.place_main_sub = MainSubPlacement::Start { dock: true };
            // Campaign-like ends: plain outposts (with unknown locations the
            // outpost parameters are drawn from every set, end-location and
            // unique outposts included).
            let loc = LevelLocation {
                location_type: "outpost".to_owned(),
                has_outpost: true,
                ..LevelLocation::default()
            };
            req.start_location = Some(loc.clone());
            req.end_location = Some(loc);
            let t = Instant::now();
            let built = build_level(&round_content, &req, &mut world, &mut streams)
                .unwrap_or_else(|e| panic!("{} seed {seed}: {e}", p.identifier));
            let level = &built.level;
            let expect_outposts = !p.no_level_geometry && level.has_start_outpost;
            eprintln!(
                "{:<32} {seed:<12} mirrored {:<5} ruins {} outposts {:?}/{:?} walls {} bodies {} wps {} objects {} ({:.0} ms){}",
                p.identifier,
                level.mirrored,
                level.ruins.len(),
                built.start_outpost,
                built.end_outpost,
                level.extra_walls.len(),
                level.bodies.len(),
                level.waypoints.iter().filter(|w| !w.removed).count(),
                level.objects.len(),
                t.elapsed().as_secs_f64() * 1000.0,
                if level.warnings.len() > 4 {
                    format!(" warnings {}", level.warnings.len())
                } else {
                    String::new()
                }
            );
            for w in &level.warnings {
                if !w.contains("not placed yet") {
                    eprintln!("    {w}");
                    warnings_total += 1;
                }
            }
            check(
                &built,
                &world,
                &c.prefabs,
                600.0,
                expect_outposts,
                &mut stats,
            );
            // Deterministic: the same inputs give the same check values.
            if k == 0 && generated % 7 == 0 {
                let mut s2 = SyncedStreams {
                    synced: MtRandom::from_u32(7),
                    client_only: Some(MtRandom::from_u32(7)),
                };
                let mut w2 = World::new();
                let sub2 = w2
                    .load_submarine(&c.humpback, &c.prefabs, [0.0, 1_000_000.0])
                    .expect("loads");
                let mut r2 = req.clone();
                r2.main_sub = Some(sub2);
                let again = build_level(&round_content, &r2, &mut w2, &mut s2).expect("again");
                assert_eq!(again.level.checks, built.level.checks);
            }
            generated += 1;
        }
    }
    eprintln!(
        "{generated} levels, {warnings_total} warnings, {} of {} outposts unreachable, {} narrow main paths",
        stats.unreachable_outposts, stats.outposts, stats.narrow
    );
    assert!(only.is_some() || generated >= 90);
    // Outposts are reachable from the main path.
    assert_eq!(stats.unreachable_outposts, 0);
    assert!(stats.narrow * 10 <= generated.max(1));
}
