// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Recipes and fabrication on the install's content
//! (`docs/specs/fabricators.md` §14). Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test fabricators_install -- --ignored`.

#![allow(clippy::print_stderr)]

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::fabricators::{FabState, FabricationLibrary, recipe_table};
use abyssal_sim::sim::{EntityIndex, ItemRef};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};

fn content(install: &GameInstall) -> (MapPrefabs, CharacterPrefabs) {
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
    let prefabs = abyssal_content::prefabs::build_from_reports(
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
    (prefabs, characters)
}

/// Every vanilla and Home & Harbor recipe and deconstruction entry loads
/// without errors; the per-fabricator recipe counts and the welding fuel
/// tank hashes of §1.8 and §12.1.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_vanilla_recipe_loads() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = content(&install);
    let mut errors = Vec::new();
    let (mut recipes, mut deconstruct) = (0, 0);
    for p in &prefabs.items {
        errors.extend(p.recipe_errors.iter().cloned());
        recipes += p.recipes.len();
        deconstruct += usize::from(p.deconstruct.is_some());
    }
    eprintln!("{recipes} recipes, {deconstruct} deconstructable items");
    let dlc = prefabs
        .items
        .iter()
        .filter(|p| p.identifier.starts_with("descendant"))
        .count();
    eprintln!("{dlc} descendant prefabs");
    for p in &prefabs.items {
        for w in &p.recipe_warnings {
            eprintln!("warning: {w}");
        }
    }
    assert!(errors.is_empty(), "{errors:?}");
    let tank = prefabs
        .items
        .iter()
        .find(|p| p.identifier == "weldingfueltank")
        .expect("tank");
    let hashes: Vec<u32> = tank.recipes.iter().map(|r| r.hash).collect();
    assert_eq!(hashes, vec![4_003_955_798, 1_740_014_172, 2_062_382_660]);
    let lib = FabricationLibrary::build(&prefabs);
    // The spec's survey (§1.8: 329 / 82 with Home & Harbor) counts raw
    // elements, including the empty `<Fabricate/>` of variants that clear
    // the parent's recipe; the merged tables are a little smaller.
    for (id, want) in [("fabricator", 290..=329), ("medicalfabricator", 40..=82)] {
        let p = prefabs
            .items
            .iter()
            .find(|p| p.identifier == id)
            .expect("fabricator");
        let mut errs = Vec::new();
        let (table, _, _) = recipe_table(&lib, &p.identifier, &p.tags, &mut |lo, _| lo, &mut errs);
        eprintln!("{id}: {} recipes, {} errors", table.len(), errs.len());
        if let Ok(dump) = std::env::var("ABYSSAL_RECIPE_DUMP") {
            let names: Vec<String> = table
                .iter()
                .map(|t| lib.prefabs[t.prefab].identifier.clone())
                .collect();
            let _ = std::fs::write(format!("{dump}.{id}"), names.join("\n"));
        }
        assert!(errs.is_empty(), "{errs:?}");
        assert!(want.contains(&table.len()), "{id}: {}", table.len());
        // Table order: ascending signed hash.
        assert!(
            table
                .windows(2)
                .all(|w| (w[0].hash as i32) < (w[1].hash as i32))
        );
    }
}

fn find(sim: &Simulation, prefabs: &MapPrefabs, identifier: &str) -> EntityId {
    let world = sim.world();
    let index = world.resource::<EntityIndex>();
    index
        .0
        .iter()
        .filter(|(_, e)| {
            world
                .get::<ItemRef>(**e)
                .is_some_and(|r| prefabs.items[r.prefab].identifier == identifier)
        })
        .map(|(id, _)| *id)
        .min_by_key(|id| id.0)
        .expect("item")
}

/// In Humpback a human fabricates a welding fuel tank from its own
/// inventory and deconstructs a crowbar.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_human_fabricates_and_deconstructs() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let fab = find(&sim, &prefabs, "fabricator");
    let decon = find(&sim, &prefabs, "deconstructor");
    // Power is not part of this test: both machines run without a grid.
    for id in [fab, decon] {
        let comps: Vec<usize> = (0..32).collect();
        let mut net = sim.power_mut();
        for c in comps {
            if let Some(d) = net.device_of_mut(id, c) {
                d.power_consumption = 0.0;
            }
        }
    }
    let human = sim
        .spawn_character(&characters, "Human", [0.0, 0.0])
        .expect("human");
    assert!(sim.create_character_inventory(&characters, human, ""));
    let job = abyssal_content::jobs::Job::bare(std::sync::Arc::new(
        abyssal_content::jobs::JobPrefab::new("tester"),
    ));
    assert!(sim.set_character_info(
        human,
        abyssal_content::jobs::CharacterInfo::with_job("Human", "Tester", Some(job)),
    ));
    sim.set_character_skill(human, "mechanical", 50.0);
    assert!(sim.set_character_input(human, Some(MovementInput::default())));
    for identifier in ["aluminium", "aluminium", "ethanol"] {
        sim.spawn_item_in_inventory(human, identifier)
            .expect("material");
    }
    assert!(sim.select_item(human, Some(fab)));
    let view = sim.fabricator_view(fab).expect("fabricator");
    let hash = 4_003_955_798;
    let k = view
        .table
        .iter()
        .position(|t| t.2 == hash)
        .expect("tank recipe");
    let states = sim.fabricator_recipe_states(fab, Some(human));
    assert!(states[k].can, "{:?}", states[k]);
    eprintln!("tank time for the human: {} s", states[k].time);
    assert!(sim.start_fabrication(fab, hash, Some(human), 1));
    let mut ticks = 0;
    while sim.fabricator_view(fab).expect("f").state != FabState::Stopped && ticks < 10_000 {
        sim.tick();
        ticks += 1;
    }
    eprintln!("fabricated in {ticks} ticks");
    let out = sim.fabricator_view(fab).expect("f").output.expect("output");
    let made = sim
        .inventories()
        .expect("i")
        .get(out)
        .expect("o")
        .all_items();
    assert_eq!(made.len(), 1);
    // Deconstruct a crowbar.
    let crowbar = sim
        .spawn_item_in_inventory(human, "crowbar")
        .expect("crowbar");
    assert!(sim.put_in_container(decon, 0, crowbar, Some(human)));
    sim.set_deconstructor_active(decon, true, Some(human));
    assert!(sim.deconstructor(decon).expect("d").active);
    let mut ticks = 0;
    while sim.deconstructor(decon).expect("d").active && ticks < 10_000 {
        sim.tick();
        ticks += 1;
    }
    let store = sim.inventories().expect("i");
    let out = store.owned_by(decon)[1];
    let outputs = store.get(out).expect("o").all_items();
    eprintln!("deconstructed in {ticks} ticks: {} outputs", outputs.len());
    assert!(!outputs.is_empty());
}
