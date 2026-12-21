// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The automatic item placer on the install's content
//! (`docs/specs/initial-supplies.md` §11, §12.1, §14). Ignored by default;
//! run with `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim
//! --test supplies_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::crew::{StartItemSet, parse_start_item_sets};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::supplies::{RoundStart, SupplyLibrary, SupplyMode};
use abyssal_sim::sim::{EntityIndex, ItemRef};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};

fn prefabs(install: &GameInstall, core_only: bool) -> MapPrefabs {
    let discovery = abyssal_content::discover(install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(
                p.origin,
                abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
            ) && (!core_only || p.is_core)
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

fn start_sets(install: &GameInstall) -> Arc<Vec<StartItemSet>> {
    let path = install.root.join("Content/Items/StartItems.xml");
    let text = std::fs::read_to_string(path).expect("StartItems.xml");
    let doc = abyssal_xml::Document::parse(&text).expect("parses");
    Arc::new(parse_start_item_sets(&doc.root))
}

fn load(prefabs: &MapPrefabs, path: &Path) -> Option<Simulation> {
    let doc = abyssal_formats::sub_file::read_submarine_file(path).ok()?;
    let mut world = World::new();
    world.load_submarine(&doc.root, prefabs, [0.0; 2]).ok()?;
    Some(Simulation::new(&world, prefabs, SimOptions::default()))
}

fn ident(sim: &Simulation, prefabs: &MapPrefabs, id: EntityId) -> String {
    let e = sim.world().resource::<EntityIndex>().get(id).expect("item");
    let p = sim.world().get::<ItemRef>(e).expect("item").prefab;
    prefabs.items[p].identifier.clone()
}

fn contents(sim: &Simulation, prefabs: &MapPrefabs, item: u16) -> Vec<String> {
    let store = sim.inventories().expect("inventories");
    store
        .owned_by(EntityId(item))
        .first()
        .and_then(|&inv| store.get(inv))
        .map(|i| i.all_items())
        .unwrap_or_default()
        .into_iter()
        .map(|id| ident(sim, prefabs, id))
        .collect()
}

fn counts(sim: &Simulation, prefabs: &MapPrefabs, ids: &[EntityId]) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for &id in ids {
        *out.entry(ident(sim, prefabs, id)).or_insert(0) += 1;
    }
    out
}

/// §11 / §7.2: prefabs with elements and container-first prefabs.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn preferred_container_counts() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    for (core_only, with, first) in [(true, 554, 36), (false, 673, 41)] {
        let p = prefabs(&install, core_only);
        let errors: Vec<_> = p
            .items
            .iter()
            .flat_map(|i| i.supplies.errors.iter())
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        let lib = SupplyLibrary::build(&p);
        let names: Vec<&str> = lib
            .container_first
            .iter()
            .map(|&i| p.items[i].identifier.as_str())
            .collect();
        eprintln!(
            "core only {core_only}: {} with elements, container-first {names:?}",
            lib.container_first.len() + lib.single.len()
        );
        // The spec's survey (§11) counted 551 / 684 with a throwaway
        // script; the merged prefabs give 554 / 673 (reported to the spec
        // session; the container-first counts agree).
        assert_eq!(lib.container_first.len() + lib.single.len(), with);
        assert_eq!(lib.container_first.len(), first);
    }
}

/// §12.1: Humpback at a single-player campaign start with "Normal"
/// supplies.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_campaign_start() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let p = prefabs(&install, false);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    for seed in [1, 2, 3, 12345] {
        let mut sim = load(&p, &path).expect("Humpback loads");
        sim.reseed_synced(seed);
        let mut start = RoundStart::test_mode(0, start_sets(&install));
        start.mode = SupplyMode {
            campaign: true,
            pvp: false,
            single_player: true,
        };
        start.start_item_set = Some("normal".into());
        let report = sim.place_initial_supplies(&start);
        assert_eq!(report.start_items.len(), 60, "pass 1, no crate");
        assert_eq!(report.passes.len(), 1);
        let placed = &report.passes[0].1;
        let c = counts(&sim, &p, placed);
        eprintln!("seed {seed}: {} placed: {c:?}", placed.len());
        let expect = [
            ("divingmask", 7),
            ("divingsuit", 6),
            ("oxygentank", 32),
            ("batterycell", 3),
            ("weldingfueltank", 2),
            ("revolverround", 12),
            ("spear", 6),
            ("healthscanner", 1),
            ("electriciansgoggles", 1),
        ];
        for (id, n) in expect {
            assert_eq!(c.get(id).copied().unwrap_or(0), n, "{id}");
        }
        assert_eq!(placed.len(), 73);
        assert_eq!(c.get("extinguisher"), None);
        assert_eq!(c.get("railgunshell"), None);
        // Containers of the table.
        let has = |item: u16, id: &str, n: usize| {
            let got = contents(&sim, &p, item).iter().filter(|x| *x == id).count();
            assert_eq!(got, n, "{item}: {id}");
        };
        for id in ["harpoongun", "stunbaton", "divingknife", "revolver"] {
            has(417, id, 1);
        }
        has(417, "revolverround", 6);
        has(419, "plasmacutter", 1);
        has(419, "flashlight", 1);
        has(419, "divingmask", 2);
        for cab in [418, 555, 556, 1028, 1029] {
            has(cab, "divingmask", 1);
        }
        for shelf in 424..=429 {
            has(shelf, "oxygentank", 3);
        }
        for locker in 430..=435 {
            has(locker, "divingsuit", 1);
        }
        has(440, "fuelrod", 6);
        has(442, "weldingtool", 2);
        has(442, "electriciansgoggles", 1);
        has(423, "healthscanner", 1);
        assert!(contents(&sim, &p, 450).is_empty() && contents(&sim, &p, 452).is_empty());
        let shelf = contents(&sim, &p, 451);
        assert_eq!(shelf.len(), 3, "{shelf:?}");
        assert_eq!(contents(&sim, &p, 436), ["extinguisher"]);
        assert!(sim.initial_supplies_spawned(0));
    }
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

/// The test-mode run (§1.2: non-campaign rules) on every submarine file of
/// the install: player subs get start items and supplies, other types a
/// pass of their own; nothing panics and the flags are set.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_install_sub_gets_supplies() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let p = prefabs(&install, false);
    let sets = start_sets(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    let (mut subs, mut start_items, mut placed) = (0, 0, 0);
    for path in &files {
        let Some(mut sim) = load(&p, path) else {
            continue;
        };
        subs += 1;
        let report = sim.place_initial_supplies(&RoundStart::test_mode(0, sets.clone()));
        start_items += report.start_items.len();
        placed += report.placed().count();
        let info = &sim.supply_subs().expect("subs").0[0];
        if !info.manually_outfitted
            && !matches!(
                info.sub_type,
                abyssal_sim::sim::supplies::SubType::Outpost
                    | abyssal_sim::sim::supplies::SubType::OutpostModule
            )
        {
            assert!(sim.initial_supplies_spawned(0), "{}", path.display());
        }
        // The world keeps ticking with the new items.
        for _ in 0..3 {
            sim.tick();
        }
    }
    eprintln!("{subs} subs: {start_items} start items, {placed} placed items");
    assert!(subs > 250);
}

/// Coilgun harpoon boxes have no probability for player containers (only
/// wreck containers, `initial-supplies.md` §6.1–§6.3, §7.4), so a campaign
/// start never spawns them into a vanilla player sub (user report: two on
/// the Dugong's ammo shelf).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn no_harpoon_boxes_in_player_subs() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let p = prefabs(&install, false);
    for name in ["Dugong", "Humpback", "Orca", "Typhon", "Winterhalter"] {
        let path = install.root.join(format!("Content/Submarines/{name}.sub"));
        let Some(mut sim) = load(&p, &path) else {
            continue;
        };
        sim.reseed_synced(1);
        let mut start = RoundStart::test_mode(0, start_sets(&install));
        start.mode = SupplyMode {
            campaign: true,
            pvp: false,
            single_player: true,
        };
        start.start_item_set = Some("normal".into());
        let report = sim.place_initial_supplies(&start);
        let mut placed: Vec<EntityId> = report.start_items.clone();
        for (_, ids) in &report.passes {
            placed.extend(ids.iter().copied());
        }
        let c = counts(&sim, &p, &placed);
        assert_eq!(c.get("coilgunharpoonbox"), None, "{name}: {c:?}");
    }
}

/// The Dugong's own coilgun ammo boxes (ids 862, 863 in the `.sub`) keep
/// their prefab, and the campaign start puts two hidden
/// `coilgunharpoonbox_strong` boxes on the ammo shelf: that variant (meant
/// for NPC subs) declares `primary="ammoboxcontainer" amount="2"` without a
/// probability, which means probability 1 (`initial-supplies.md` §6.1), and
/// the placer does not skip hidden items. Original behaviour (user report
/// 2026-12-21: "two harpoon boxes on the shelf").
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn dugong_shelf_gets_the_strong_harpoon_quirk() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let p = prefabs(&install, false);
    let path = install.root.join("Content/Submarines/Dugong.sub");
    let mut sim = load(&p, &path).expect("Dugong loads");
    for id in [862u16, 863] {
        assert_eq!(ident(&sim, &p, EntityId(id)), "coilgunammobox", "item {id}");
    }
    sim.reseed_synced(1);
    let mut start = RoundStart::test_mode(0, start_sets(&install));
    start.mode = SupplyMode {
        campaign: true,
        pvp: false,
        single_player: true,
    };
    start.start_item_set = Some("normal".into());
    sim.place_initial_supplies(&start);
    let shelf = contents(&sim, &p, 149);
    let strong = shelf
        .iter()
        .filter(|x| *x == "coilgunharpoonbox_strong")
        .count();
    assert_eq!(strong, 2, "shelf 149: {shelf:?}");
    assert!(!shelf.iter().any(|x| x == "coilgunharpoonbox"), "{shelf:?}");
}
