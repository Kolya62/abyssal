// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Developer paths to generated outposts: `abyssal outpost` (a headless
//! dump) and `play --sub X --outpost SEED` (the submarine view docked to a
//! generated outpost).
//!
//! Rules: `docs/specs/outpost-generation.md` §3.2, §4, §16.2–§16.3.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use abyssal_sim::World;

/// The generation request and report moved to the round builder
/// (`abyssal_world::round::outpost`), which campaign rounds share.
pub use abyssal_world::round::outpost::{OutpostOptions, generate_into};

/// `abyssal outpost`: generates an outpost headlessly and prints the
/// module layout (and the docking of `sub`, if given).
pub fn run(
    config: &Path,
    game_dir: Option<&Path>,
    options: &OutpostOptions,
    sub: Option<&PathBuf>,
) -> ExitCode {
    match run_inner(config, game_dir, options, sub) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

#[allow(clippy::print_stdout)]
fn run_inner(
    config: &Path,
    game_dir: Option<&Path>,
    options: &OutpostOptions,
    sub: Option<&PathBuf>,
) -> anyhow::Result<()> {
    let settings = abyssal_config::Settings::load(config).settings;
    let install = abyssal_platform::GameInstall::discover(game_dir)?;
    let content = crate::play::load_content(&install, &settings)?;
    let mut world = World::new();
    let index = match sub {
        Some(s) => {
            let path = crate::view::viewer::find_sub(&install.root, s)
                .ok_or_else(|| anyhow::anyhow!("submarine not found: {}", s.display()))?;
            let doc = abyssal_formats::sub_file::read_submarine_file(&path)?;
            Some(world.load_submarine(&doc.root, &content.prefabs, [0.0; 2])?)
        }
        None => None,
    };
    let report = generate_into(
        &mut world,
        &content.prefabs,
        &content.outposts,
        options,
        index,
    )?;
    println!("{}", report.summary_line());
    for m in &report.outpost.modules {
        println!(
            "  #{:<2} {:<40} previous {:<5} side {:<6} offset ({:.0}, {:.0}) entities {} hallway {}",
            m.index,
            m.file,
            m.previous.map_or("-".to_owned(), |p| p.to_string()),
            m.own_side.name(),
            m.offset[0],
            m.offset[1],
            m.entities,
            m.hallway
        );
    }
    for issue in &report.outpost.issues {
        println!("  issue: {issue}");
    }
    let o = &world.submarines[report.outpost.submarine];
    let (min, max) = o
        .entities
        .iter()
        .fold((u16::MAX, 0), |(a, b), e| (a.min(e.id.0), b.max(e.id.0)));
    println!("  sub id {}, entity ids {min}..={max}", o.id.0);
    if let Some(i) = index {
        println!(
            "  {} at {:?}",
            world.submarines[i].name, world.submarines[i].position
        );
    }
    Ok(())
}
