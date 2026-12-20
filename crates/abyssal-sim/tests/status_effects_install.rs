// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Status effects on every install submarine and on vanilla characters
//! (`docs/specs/status-effects.md` §18 test 17 at run time). Ignored by
//! default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test status_effects_install -- --ignored --nocapture`.

use std::path::{Path, PathBuf};

use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::effects::ItemFx;
use abyssal_sim::sim::{EntityOrder, HullState, ItemCondition};
use abyssal_sim::{SimOptions, Simulation, World};

fn shipped(
    install: &GameInstall,
) -> (
    Vec<abyssal_content::ContentPackage>,
    abyssal_content::Discovery,
) {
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
    (shipped, discovery)
}

fn vanilla(install: &GameInstall) -> (MapPrefabs, abyssal_content::characters::CharacterPrefabs) {
    let (shipped, discovery) = shipped(install);
    let resolver = CaseInsensitiveResolver::new();
    let reports = abyssal_content::load_package_files(
        &shipped,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let items = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let characters = abyssal_content::characters::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    (items, characters)
}

fn sub_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            sub_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "sub") {
            out.push(path);
        }
    }
}

/// Every item condition and hull value stays finite and in range.
fn check_state(sim: &Simulation, name: &str) {
    let w = sim.world();
    let order = w.resource::<EntityOrder>();
    for &e in &order.items {
        if let Some(c) = w.get::<ItemCondition>(e) {
            assert!(
                c.value.is_finite() && c.value >= 0.0 && c.value <= c.max.max(0.0) + 1e-3,
                "{name}: item condition {c:?}"
            );
        }
    }
    for &e in &order.hulls {
        if let Some(h) = w.get::<HullState>(e) {
            assert!(
                h.water.is_finite() && h.oxygen.is_finite(),
                "{name}: hull water {} oxygen {}",
                h.water,
                h.oxygen
            );
        }
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn every_install_sub_runs_status_effects() {
    const TICKS: usize = 300;
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = vanilla(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    let (mut subs, mut with_fx, mut hooks, mut max_duration, mut max_delayed) = (0, 0, 0, 0, 0);
    for path in &files {
        let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
        let mut world = World::new();
        if world.load_submarine(&doc.root, &prefabs, [0.0; 2]).is_err() {
            continue;
        }
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        subs += 1;
        with_fx += {
            let w = sim.world();
            w.resource::<EntityOrder>()
                .items
                .iter()
                .filter(|&&e| w.get::<ItemFx>(e).is_some())
                .count()
        };
        for _ in 0..TICKS {
            sim.tick();
            hooks += sim.effect_hooks().len();
            let lists = sim.effect_lists().expect("lists");
            max_duration = max_duration.max(lists.duration.len());
            max_delayed = max_delayed.max(lists.delayed.len());
        }
        check_state(&sim, &name);
    }
    eprintln!(
        "{subs} subs, {with_fx} items with effects, {hooks} hooks, at most {max_duration} duration / {max_delayed} delayed entries"
    );
    assert!(subs >= 300, "{subs} subs");
}

/// A human and vanilla monsters in Humpback: species effects, affliction
/// effects and the cascade run without NaN or panics.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn vanilla_characters_run_status_effects_in_humpback() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = vanilla(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let mut spawned = Vec::new();
    for species in ["human", "crawler", "mudraptor", "husk", "watcher", "moloch"] {
        match sim.spawn_character(&characters, species, [0.0, 0.0]) {
            Ok(id) => spawned.push(id),
            Err(e) => eprintln!("{species}: {e}"),
        }
    }
    assert!(!spawned.is_empty());
    for id in &spawned {
        // Afflictions with periodic and active status effects.
        for (aff, s) in [
            ("burn", 30.0),
            ("bleeding", 20.0),
            ("huskinfection", 40.0),
            ("opiateaddiction", 50.0),
        ] {
            sim.apply_affliction(*id, aff, s, None, true);
        }
    }
    let mut hooks = 0;
    for _ in 0..600 {
        sim.tick();
        hooks += sim.effect_hooks().len();
    }
    for c in sim.snapshot().characters {
        assert!(
            c.collider.position.iter().all(|v| v.is_finite()),
            "{}: {:?}",
            c.species,
            c.collider.position
        );
        if let Some(h) = sim.character_health(c.id) {
            assert!(h.vitality.is_finite(), "{}: vitality", c.species);
        }
    }
    check_state(&sim, "Humpback");
    eprintln!("{} characters, {hooks} hooks", spawned.len());
}
