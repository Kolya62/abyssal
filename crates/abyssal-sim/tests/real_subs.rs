// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Loads the install's submarines. Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-sim -- --ignored`.

use std::path::{Path, PathBuf};

use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::physics::hull_bounds;
use abyssal_sim::{EntityId, EntityKind, PhysicsScene, World};

fn vanilla_prefabs(install: &GameInstall) -> MapPrefabs {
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

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_install_sub_loads() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    assert!(files.len() >= 300, "{} files", files.len());
    let mut problems = Vec::new();
    for path in &files {
        let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
        let mut world = World::new();
        match world.load_submarine(&doc.root, &prefabs, [0.0; 2]) {
            Ok(_) => {
                for sub in &world.submarines {
                    // The structure → item conversion warning is expected:
                    // the original reports it for the same files.
                    for issue in sub
                        .issues
                        .iter()
                        .filter(|i| !i.contains("converting to an item"))
                    {
                        problems.push(format!("{}: {issue}", path.display()));
                    }
                }
            }
            Err(e) => problems.push(format!("{}: {e}", path.display())),
        }
    }
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn worked_id_examples() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let load = |name: &str| {
        let path = install.root.join("Content/Submarines").join(name);
        let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        world
    };
    // submarine-format.md §4.8.
    for (file, last) in [
        ("Dugong.sub", 880),
        ("Humpback.sub", 1029),
        ("Azimuth.sub", 978),
    ] {
        let world = load(file);
        let sub = &world.submarines[0];
        assert_eq!(sub.id, EntityId(65_532));
        let mut ids: Vec<u16> = sub.entities.iter().map(|e| e.id.0).collect();
        ids.sort_unstable();
        assert_eq!(ids, (1..=last).collect::<Vec<_>>(), "{file}");
    }
    let world = load("Remora.sub");
    assert_eq!(world.submarines.len(), 2);
    let main = &world.submarines[0];
    let placeholder = main
        .entities
        .iter()
        .find(|e| matches!(e.kind, EntityKind::LinkedSub(_)))
        .expect("placeholder");
    assert_eq!(placeholder.id, EntityId(1414));
    let drone = &world.submarines[1];
    assert_eq!(drone.id, EntityId(65_531));
    let min = drone.entities.iter().map(|e| e.id.0).min();
    let max = drone.entities.iter().map(|e| e.id.0).max();
    assert_eq!((min, max), (Some(1415), Some(1593)));
}

/// physics.md §3.11: after 10 s of simulation every free item of Humpback
/// and Dugong that starts inside the hulls' bounding box must still be
/// inside it (nothing falls through floors).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn physics_items_stay_inside_the_hulls() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let mut report = Vec::new();
    for file in ["Humpback.sub", "Dugong.sub"] {
        let path = install.root.join("Content/Submarines").join(file);
        let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        let mut scene = PhysicsScene::new(&world, &prefabs);
        let dynamic: Vec<EntityId> = scene.dynamic_items().collect();
        for _ in 0..600 {
            scene.step();
        }
        for (index, sub) in world.submarines.iter().enumerate() {
            let Some(bounds) = hull_bounds(sub) else {
                continue;
            };
            // Why items with a <Body> have no free body.
            let (mut with_body, mut attached, mut contained, mut wires, mut disabled) =
                (0, 0, 0, 0, 0);
            for e in &sub.entities {
                if let EntityKind::Item(item) = &e.kind
                    && let Some(spec) = &prefabs.items[item.prefab].body
                {
                    with_body += 1;
                    if e.disabled {
                        disabled += 1;
                    } else if item.attached {
                        attached += 1;
                    } else if item.container.is_some() {
                        contained += 1;
                    } else if item.wire_links > 0 {
                        wires += 1;
                    } else if scene.body(e.id).is_none() {
                        report.push(format!("{file}: item {} has no body ({spec:?})", e.id.0));
                    }
                }
            }
            eprintln!(
                "{file} sub {index}: {with_body} items with <Body>: {attached} attached, \
                 {contained} contained, {wires} connected wires, {disabled} disabled"
            );
            let mut outside = 0;
            let mut count = 0;
            let mut moved = 0;
            for &id in &dynamic {
                if scene.item_submarine(id) != Some(index) {
                    continue;
                }
                count += 1;
                let rest = scene.rest_transform(id).expect("rest");
                let now = scene.item_transform(id).expect("transform");
                let dy = now.position[1] - rest.position[1];
                if dy.abs() > 1.0 || (now.position[0] - rest.position[0]).abs() > 1.0 {
                    moved += 1;
                }
                // An item placed outside every hull belongs to world space in
                // the original (not simulated here); only items that start
                // inside must stay inside.
                if bounds.contains(rest.position) && !bounds.contains(now.position) {
                    outside += 1;
                    let name = match &sub.entity(id).expect("entity").kind {
                        EntityKind::Item(i) => prefabs.items[i.prefab].identifier.clone(),
                        _ => String::new(),
                    };
                    report.push(format!(
                        "{file} sub {index}: item {} ({name}) from {:?} to {:?}",
                        id.0, rest.position, now.position
                    ));
                }
            }
            eprintln!(
                "{file} sub {index}: {count} dynamic items, {moved} moved more than 1 px, \
                 {outside} outside the hulls; {} issues {:?}",
                scene.issues().len(),
                scene.issues()
            );
        }
    }
    assert!(
        report.is_empty(),
        "{} items fell out:\n{}",
        report.len(),
        report.join("\n")
    );
}
