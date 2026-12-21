// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Generates a level from the install's content and writes a text summary
//! and an SVG of the cells, wall bodies, extra walls, tunnels, waypoints,
//! ruins and outposts. By default the whole pipeline (`build_level`) runs
//! with Humpback as the main sub; `--geometry-only` stops after stage 13.
//!
//! `ABYSSAL_GAME_DIR=<install> cargo run --release -p abyssal-world --example level_dump --
//!  --seed testseed --params coldcavernsbasic [--mirror] [--difficulty 50] [--sub Humpback]
//!  [--geometry-only] [--out level.svg]`

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::sync::Arc;

use abyssal_core::random::{MtRandom, SyncedStreams};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::World;
use abyssal_world::level::data::{RandomRequest, create_random};
use abyssal_world::level::{
    GenerationInput, LevelGenContent, LevelRng, MainSubPlacement, Rect, RoundContent, RoundRequest,
    build_level, debug, generate_geometry,
};

fn main() {
    let mut seed = "testseed".to_owned();
    let mut params_id = String::new();
    let mut mirror = false;
    let mut difficulty = 50.0f32;
    let mut out = "level.svg".to_owned();
    let mut sub_name = "Humpback".to_owned();
    let mut geometry_only = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seed" => seed = args.next().unwrap_or_default(),
            "--params" => params_id = args.next().unwrap_or_default(),
            "--mirror" => mirror = true,
            "--difficulty" => {
                difficulty = args.next().and_then(|v| v.parse().ok()).unwrap_or(50.0);
            }
            "--out" => out = args.next().unwrap_or_default(),
            "--sub" => sub_name = args.next().unwrap_or_default(),
            "--geometry-only" => geometry_only = true,
            other => {
                eprintln!("unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    let Ok(install) = GameInstall::discover(None) else {
        eprintln!("set ABYSSAL_GAME_DIR to the game install");
        std::process::exit(1);
    };
    let discovery = abyssal_content::discover(&install, None, &[]);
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
    let content = LevelGenContent::from_reports(&reports);
    let params = if params_id.is_empty() {
        None
    } else {
        match content.params(&params_id) {
            Some(p) => Some(Arc::clone(p)),
            None => {
                let mut ids: Vec<&str> = content
                    .params
                    .iter()
                    .map(|p| p.identifier.as_str())
                    .collect();
                ids.sort_unstable();
                eprintln!(
                    "unknown parameter set {params_id}; known: {}",
                    ids.join(", ")
                );
                std::process::exit(2);
            }
        }
    };
    let biome = params
        .as_ref()
        .and_then(|p| p.biomes.first().cloned())
        .unwrap_or_default();
    let mut streams = SyncedStreams {
        synced: MtRandom::from_u32(0),
        client_only: Some(MtRandom::from_u32(0)),
    };
    let mut rng = LevelRng::new(&mut streams, &seed, true);
    let mut warnings = Vec::new();
    let data = match create_random(
        &content,
        &mut rng,
        &RandomRequest {
            seed,
            difficulty: Some(difficulty),
            params,
            biome,
            ..RandomRequest::default()
        },
        &mut warnings,
    ) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("level data: {e}");
            std::process::exit(1);
        }
    };
    for w in &warnings {
        eprintln!("warning: {w}");
    }
    if geometry_only {
        let input = GenerationInput {
            data: &data,
            caves: &content.caves,
            mirror,
            main_sub_borders: None,
            has_start_outpost: true,
            has_end_outpost: true,
            mission_requires_cave: false,
            mission_requires_ruin: false,
            client: true,
        };
        match generate_geometry(&input, &mut rng) {
            Ok(level) => {
                print!("{}", debug::summary(&level));
                write(&out, &debug::to_svg(&level));
            }
            Err(e) => {
                eprintln!("generation failed: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    drop(rng);
    let prefabs = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let outposts = abyssal_content::outposts::build_from_reports(&reports);
    let objects = abyssal_content::level_objects::LevelObjectPrefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let mut world = World::new();
    let main_sub = if sub_name.is_empty() {
        None
    } else {
        let path = install
            .root
            .join(format!("Content/Submarines/{sub_name}.sub"));
        match abyssal_formats::sub_file::read_submarine_file(&path) {
            Ok(doc) => world
                .load_submarine(&doc.root, &prefabs, [0.0, 1_000_000.0])
                .map_err(|e| eprintln!("{sub_name}: {e}"))
                .ok(),
            Err(e) => {
                eprintln!("{}: {e}", path.display());
                None
            }
        }
    };
    let round_content = RoundContent {
        level: &content,
        prefabs: &prefabs,
        outposts: &outposts,
        unnamed_sub_name: "Unnamed",
        level_objects: Some(&objects),
    };
    let mut req = RoundRequest::new(&data);
    req.mirror = mirror;
    req.main_sub = main_sub;
    req.place_main_sub = MainSubPlacement::Start { dock: true };
    match build_level(&round_content, &req, &mut world, &mut streams) {
        Ok(built) => {
            print!("{}", debug::summary(&built.level));
            for w in &built.level.warnings {
                println!("warning: {w}");
            }
            for g in &built.generated_outposts {
                println!(
                    "outpost sub {} params {} modules {} attempts {} prebuilt {:?}",
                    g.submarine,
                    g.params,
                    g.modules.len(),
                    g.attempts,
                    g.prebuilt
                );
                for m in &g.modules {
                    println!("  {} offset {:?}", m.file, m.offset);
                }
            }
            let mut boxes = Vec::new();
            for (i, sub) in world.submarines.iter().enumerate() {
                let b = abyssal_sim::outpost::dock::own_borders(sub, &prefabs);
                let x = sub.position[0] as i32 + b.x;
                let top = sub.position[1] as i32 + b.y;
                let label = if Some(i) == built.start_outpost {
                    format!("start: {}", sub.name)
                } else if Some(i) == built.end_outpost {
                    format!("end: {}", sub.name)
                } else {
                    sub.name.clone()
                };
                println!(
                    "sub {i} {label:?} type {} at {:?} borders {:?}",
                    sub.sub_type, sub.position, b
                );
                boxes.push((Rect::new(x, top - b.h, b.w, b.h), label));
            }
            write(&out, &debug::to_svg_with(&built.level, &boxes));
        }
        Err(e) => {
            eprintln!("generation failed: {e}");
            std::process::exit(1);
        }
    }
}

fn write(out: &str, svg: &str) {
    if let Err(e) = std::fs::write(out, svg) {
        eprintln!("cannot write {out}: {e}");
        std::process::exit(1);
    }
    println!("wrote {out}");
}
