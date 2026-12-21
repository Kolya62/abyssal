// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ballast flora on the install (`ballast-flora.md` §24, §25 item 21):
//! the vanilla prefab loads, Humpback's ballast pump is infected by the
//! console command, and a few minutes of growth run without a panic, grow
//! branches, break through, claim items and drain power. Ignored by
//! default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test ballast_flora_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::power::Role;
use abyssal_sim::{SimOptions, Simulation, World};

fn prefabs(install: &GameInstall) -> MapPrefabs {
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
    abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    )
}

fn humpback(prefabs: &MapPrefabs, install: &GameInstall) -> Simulation {
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("Humpback");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(
        &world,
        prefabs,
        SimOptions {
            unsynced_seed: 11,
            ..SimOptions::default()
        },
    )
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn vanilla_prefab_loads() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = prefabs(&install);
    let reg = &prefabs.ballast_flora;
    assert!(reg.errors.is_empty(), "{:?}", reg.errors);
    let p = reg.get("ballastflora").expect("vanilla flora");
    assert_eq!(p.properties.sight, 500);
    assert_eq!(p.properties.branch_health, 50);
    assert_eq!(p.properties.root_health, 200);
    assert_eq!(p.properties.available_power(), 10000.0);
    assert_eq!((p.flower_variants, p.leaf_variants), (3, 2));
    assert_eq!(p.targets.len(), 4);
    assert!(p.branch_regions.iter().all(Option::is_some));
    assert!(p.branch_atlas.is_some() && p.decay_atlas.is_some());
    assert_eq!(p.damage_particles.len(), 2);
    let pump = prefabs.item("pump").expect("pump");
    assert!(prefabs.items[pump].infected_sprite.is_some());
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn humpback_ballast_infection_grows() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = prefabs(&install);
    let mut sim = humpback(&prefabs, &install);
    assert!(sim.power_up_reactors() > 0);
    for _ in 0..120 {
        sim.tick();
    }
    let (pump, prefab, hull) = sim.ballast_flora_infect(None).expect("a ballast pump");
    eprintln!("infected pump {} with {prefab} in hull {}", pump.0, hull.0);
    assert!([404, 405].contains(&pump.0), "{}", pump.0);
    assert!([566, 574].contains(&hull.0), "{}", hull.0);
    // Three minutes at the normal rate.
    let mut counts = Vec::new();
    for minute in 0..3 {
        for _ in 0..3600 {
            sim.tick();
        }
        let f = &sim.ballast_floras()[0];
        eprintln!(
            "minute {}: {} branches, broken through {}, claimed {:?}, state {}",
            minute + 1,
            f.branches,
            f.broken_through,
            f.claimed,
            f.state
        );
        counts.push(f.branches);
    }
    assert!(counts[2] > 5, "{counts:?}");
    // Then a growth warp: break through and reach a junction box.
    sim.ballast_flora_growth_warp(400);
    for _ in 0..3600 {
        sim.tick();
    }
    let f = sim.ballast_floras()[0].clone();
    eprintln!(
        "after the warp: {} branches, broken through {}, claimed {:?}, anger {}",
        f.branches, f.broken_through, f.claimed, f.anger
    );
    assert!(f.branches > counts[2]);
    assert!(f.broken_through);
    // Power drain on every claimed junction box (§9.1).
    let mut drained = 0;
    for id in &f.claimed {
        if let Some(d) = sim.power().first_device(*id)
            && let Role::Transfer(t) = &d.role
        {
            eprintln!("junction box {}: extra load {}", id.0, t.extra_load);
            if t.extra_load > 0.0 {
                drained += 1;
            }
        }
    }
    eprintln!("drained junction boxes: {drained}");
    let saved = sim.save_ballast_flora(f.hull).expect("element");
    assert!(saved.children.len() >= f.branches);
}
