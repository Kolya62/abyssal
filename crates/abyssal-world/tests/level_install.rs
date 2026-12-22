// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level generation (stages 1–13) from the vanilla level generation
//! parameters: every parameter set, several seeds, mirrored and not; no
//! errors and the level invariants hold (`docs/specs/level-generation.md`
//! §29). Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test level_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use abyssal_core::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use abyssal_core::random::{MtRandom, SyncedStreams};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_world::level::data::{RandomRequest, create_random};
use abyssal_world::level::graph::CellType;
use abyssal_world::level::{
    CheckStage, DVec2, GenerationInput, Level, LevelGenContent, LevelRng, TunnelType, Vec2,
    generate_geometry,
};

fn content(install: &GameInstall) -> LevelGenContent {
    let discovery = abyssal_content::discover(install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(
                p.origin,
                abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
            )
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
    LevelGenContent::from_reports(&reports)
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

fn check(level: &Level) {
    let geo = &level.geometry;
    if !level.mirrored {
        let mut y = 500;
        while y < level.height {
            let mut x = 500;
            while x < level.width {
                let p = Vec2::new(x as f32, y as f32);
                // The cell of the nearest site contains the point. Border
                // cells are skipped: their site may lie outside (the inside
                // test walks to the site, across the border edge), and the
                // corner of their added border edges follows point 1 only
                // (§10.2 step 3), which can cut through the cell.
                let pd = DVec2::new(f64::from(p.x), f64::from(p.y));
                let nearest = level
                    .cells
                    .iter()
                    .copied()
                    .min_by(|a, b| {
                        geo.site_pos(*a)
                            .distance_squared(pd)
                            .total_cmp(&geo.site_pos(*b).distance_squared(pd))
                    })
                    .expect("cells");
                let border = geo.cells[nearest]
                    .edges
                    .iter()
                    .any(|e| geo.edges[*e].adjacent(nearest).is_none());
                if !border {
                    assert!(geo.contains(nearest, p), "{p:?} is not in its cell");
                }
                x += 4000;
            }
            y += 4000;
        }
    }
    for &c in &level.solid_cells {
        assert_eq!(geo.cells[c].cell_type, CellType::Solid);
    }
    for &c in &level.path_cells {
        assert!(matches!(
            geo.cells[c].cell_type,
            CellType::Path | CellType::Removed
        ));
    }
    let main = level.main_path();
    assert!(!main.cells.is_empty());
    for c in &main.cells {
        let cell = &geo.cells[*c];
        assert!(cell.cell_type != CellType::Solid || cell.island);
    }
    for (i, wp) in level.waypoints.iter().enumerate() {
        for &l in &wp.links {
            assert!(level.waypoints[l].links.contains(&i));
        }
    }
    let main_reach = reachable(level, main.waypoints[0]);
    for t in &level.tunnels {
        if t.tunnel_type != TunnelType::Cave
            && let Some(w) = t.waypoints.first()
        {
            assert!(main_reach.contains(w));
        }
    }
    for s in [
        CheckStage::GenStart,
        CheckStage::TunnelGen1,
        CheckStage::VoronoiGen,
        CheckStage::VoronoiGen3,
    ] {
        assert_ne!(level.checks.get(s), 0, "{s:?}");
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_parameter_sets_generate() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let c = content(&install);
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    assert!(c.params.len() >= 30, "{} parameter sets", c.params.len());
    assert!(!c.biomes.is_empty() && !c.caves.is_empty());
    let mut generated = 0;
    for p in c.params_by_numeric_id() {
        for (k, seed) in ["a", "testseed", "1537834231"].iter().enumerate() {
            let mut streams = SyncedStreams {
                synced: MtRandom::from_u32(7),
                client_only: Some(MtRandom::from_u32(7)),
            };
            let mut rng = LevelRng::new(&mut streams, seed, true);
            let mut warnings = Vec::new();
            let biome = p.biomes.first().cloned().unwrap_or_default();
            let data = create_random(
                &c,
                &mut rng,
                &RandomRequest {
                    seed: (*seed).to_owned(),
                    difficulty: Some(50.0),
                    params: Some(Arc::clone(p)),
                    biome,
                    ..RandomRequest::default()
                },
                &mut warnings,
            )
            .unwrap_or_else(|e| panic!("{}: {e}", p.identifier));
            let input = GenerationInput {
                data: &data,
                caves: &c.caves,
                mirror: k == 1,
                main_sub_borders: Some(abyssal_world::level::Rect::new(0, 0, 3000, 1200)),
                has_start_outpost: true,
                has_end_outpost: true,
                mission_requires_cave: false,
                mission_requires_ruin: false,
                client: true,
            };
            let t = Instant::now();
            let level = generate_geometry(&input, &mut rng)
                .unwrap_or_else(|e| panic!("{} seed {seed}: {e}", p.identifier));
            eprintln!(
                "{:<32} {seed:<12} {:>6}x{:<6} mirrored {:<5} cells {:>5} solid {:>5} waypoints {:>5} caves {} islands {} ({:.0} ms)",
                p.identifier,
                level.width,
                level.height,
                level.mirrored,
                level.cells.len(),
                level.solid_cells.len(),
                level.waypoints.len(),
                level.caves.len(),
                level.abyss_islands.len(),
                t.elapsed().as_secs_f64() * 1000.0
            );
            if !p.no_level_geometry {
                check(&level);
            }
            generated += 1;
        }
    }
    assert!(generated >= 90);
}
