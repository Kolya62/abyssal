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

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_install_sub_simulates_water() {
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    let (mut subs, mut linked, mut outside) = (0, 0, 0);
    let mut flooding = Vec::new();
    for path in &files {
        let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
        let mut world = World::new();
        if world.load_submarine(&doc.root, &prefabs, [0.0; 2]).is_err() {
            continue;
        }
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        let order = sim.world().resource::<abyssal_sim::sim::EntityOrder>();
        for &g in &order.gaps {
            match sim
                .world()
                .get::<abyssal_sim::sim::GapState>(g)
                .map(|g| g.links.len())
            {
                Some(2) => linked += 1,
                Some(1) => outside += 1,
                _ => {}
            }
        }
        let before: f32 = sim.snapshot().hulls.iter().map(|h| h.water).sum();
        for _ in 0..300 {
            sim.tick();
        }
        let snapshot = sim.snapshot();
        for h in &snapshot.hulls {
            assert!(
                h.water.is_finite() && h.oxygen.is_finite() && h.draw_surface.is_finite(),
                "{}: hull {:?} {h:?}",
                path.display(),
                h.id
            );
            assert!(h.waves.iter().all(|w| w.is_finite()), "{}", path.display());
        }
        let after: f32 = snapshot.hulls.iter().map(|h| h.water).sum();
        // Pumps pumping out destroy water (pumps-vents-oxygen.md §3.3).
        let pumping_out = snapshot
            .pumps
            .iter()
            .any(|p| p.active && p.flow_percentage < 0.0);
        assert!(
            pumping_out || after + 1.0 >= before * 0.999,
            "{}: {before} → {after}",
            path.display()
        );
        if after > before + 1.0 {
            flooding.push(format!(
                "{} (+{:.0})",
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                after - before
            ));
        }
        subs += 1;
    }
    eprintln!("{subs} subs, {linked} room-to-room gaps, {outside} room-to-outside gaps");
    eprintln!(
        "taking water through open outside gaps: {}",
        flooding.join(", ")
    );
    assert!(subs >= 300);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_doors_toggle() {
    use abyssal_sim::sim::{DoorState, EntityOrder, LocalRect};
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let pos = world.submarines[0].position;
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let doors: Vec<_> = {
        let order = sim.world().resource::<EntityOrder>();
        order
            .items
            .iter()
            .filter(|&&e| sim.world().get::<DoorState>(e).is_some())
            .copied()
            .collect()
    };
    let snap = sim.snapshot();
    eprintln!(
        "{} doors, {} in snapshot, sub at {pos:?}",
        doors.len(),
        snap.doors.len()
    );
    let mut toggled = 0;
    for &e in &doors {
        let r = sim.world().get::<LocalRect>(e).expect("rect").0;
        let c = r.center();
        let d = sim.world().get::<DoorState>(e).expect("door").clone();
        let world_point = [c[0] + pos[0], c[1] + pos[1]];
        let result = sim.toggle_door_at(world_point, 0.0);
        let links = d
            .gap
            .and_then(|g| sim.world().get::<abyssal_sim::sim::GapState>(g))
            .map(|g| (g.links.len(), g.rect, g.horizontal));
        eprintln!(
            "door at {world_point:?} rect {r:?} open={} gap(links, rect, horizontal)={links:?} → {result:?}",
            d.open,
        );
        if result.is_some() {
            toggled += 1;
        }
    }
    for _ in 0..30 {
        sim.tick();
    }
    let snap = sim.snapshot();
    let moved = snap
        .doors
        .iter()
        .filter(|d| d.amount > 0.0 && d.amount < 1.0 || d.open)
        .count();
    eprintln!("toggled {toggled}, now open/moving {moved}");
    assert!(toggled > 0);
}

/// power.md §15: grids build for every install sub and 300 ticks of the
/// solve keep every voltage finite.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn every_install_sub_builds_power_grids() {
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    let (mut subs, mut grids, mut devices, mut wires) = (0, 0, 0, 0);
    let mut problems = Vec::new();
    for path in &files {
        let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
        let mut world = World::new();
        if world.load_submarine(&doc.root, &prefabs, [0.0; 2]).is_err() {
            continue;
        }
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        for issue in &sim.power().issues {
            problems.push(format!("{}: {issue}", path.display()));
        }
        sim.tick();
        let first = sim.power().grid_count();
        for _ in 1..300 {
            sim.tick();
        }
        let net = sim.power();
        for g in net.grids() {
            assert!(
                g.voltage.is_finite() && g.power.is_finite() && g.load.is_finite(),
                "{}: grid {g:?}",
                path.display()
            );
        }
        for p in sim.snapshot().powered {
            assert!(
                p.voltage.is_finite() && p.power.is_finite(),
                "{}: {p:?}",
                path.display()
            );
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if ["Dugong.sub", "Humpback.sub", "Azimuth.sub", "R-29.sub"].contains(&name.as_str()) {
            let powered = net
                .devices()
                .iter()
                .filter(|d| net.has_power(d) && d.power_consumption > 0.0)
                .count();
            eprintln!(
                "{name}: {} grids after tick 1, {} after 300, {} powered components ({powered} consumers with power), {} wires",
                first,
                net.grid_count(),
                net.devices().len(),
                net.wires().len()
            );
        }
        grids += net.grid_count();
        devices += net.devices().len();
        wires += net.wires().len();
        subs += 1;
    }
    eprintln!("{subs} subs: {grids} grids, {devices} powered components, {wires} wires");
    for p in &problems {
        eprintln!("{p}");
    }
    assert!(subs >= 300);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_install_sub_breaches_walls() {
    // wall-damage.md §16 install tests: sections of every body wall, then a
    // few walls of every sub damaged to 15 / 60 / 100 %, 300 ticks of water.
    use abyssal_sim::sim::walls::BreachGap;
    use abyssal_sim::sim::{EntityOrder, GapState, WallState};
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    let (mut subs, mut walls, mut sections, mut no_body) = (0, 0, 0, 0);
    let (mut gaps, mut outside, mut inside, mut unlinked, mut holes) = (0, 0, 0, 0, 0);
    let mut long_walls = Vec::new();
    for path in &files {
        let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
        let mut world = World::new();
        if world.load_submarine(&doc.root, &prefabs, [0.0; 2]).is_err() {
            continue;
        }
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        let mut targets = Vec::new();
        let order = sim.world().resource::<EntityOrder>().structures.clone();
        for e in order {
            let Some(w) = sim.world().get::<WallState>(e) else {
                continue;
            };
            if !w.has_body || w.platform {
                continue;
            }
            walls += 1;
            sections += w.sections.len();
            no_body += w.sections.iter().filter(|s| s.no_body).count();
            if w.sections.len() > 255 {
                long_walls.push((w.id, w.indestructible));
            }
            if !w.indestructible {
                targets.push((w.id, w.sections.len(), w.max_health));
            }
        }
        // Up to five walls spread over the wall list.
        let step = (targets.len() / 5).max(1);
        for &(id, count, max) in targets.iter().step_by(step).take(5) {
            for i in 0..count {
                let ratio = [0.15, 0.6, 1.0][i % 3];
                sim.damage_wall_section(id, i, max * ratio, None);
            }
            let w = sim.wall(id).expect("wall");
            holes += (0..count).filter(|&i| w.is_hole(i)).count();
        }
        let order = sim.world().resource::<EntityOrder>().gaps.clone();
        for g in order {
            if sim.world().get::<BreachGap>(g).is_none() {
                continue;
            }
            gaps += 1;
            match sim.world().get::<GapState>(g).map(|s| s.links.len()) {
                Some(1) => outside += 1,
                Some(2) => inside += 1,
                _ => unlinked += 1,
            }
        }
        for _ in 0..300 {
            sim.tick();
        }
        for h in &sim.snapshot().hulls {
            assert!(
                h.water.is_finite() && h.oxygen.is_finite() && h.draw_surface.is_finite(),
                "{}: hull {:?} {h:?}",
                path.display(),
                h.id
            );
            assert!(h.waves.iter().all(|w| w.is_finite()), "{}", path.display());
        }
        // The bought hull repair (§4.5): SetDamage(0) without events on
        // every section. Indestructible walls are repaired too (§2), but
        // `fixwalls` (−100 000 per section) would not fully repair the
        // 1 000 000-health ruin walls.
        let all: Vec<_> = sim
            .world()
            .resource::<EntityOrder>()
            .structures
            .iter()
            .filter_map(|&e| {
                sim.world()
                    .get::<WallState>(e)
                    .map(|w| (w.id, w.sections.len()))
            })
            .collect();
        let quiet = abyssal_sim::sim::DamageFlags {
            create_network_event: false,
            create_explosion_effect: false,
            ..Default::default()
        };
        for (id, count) in all {
            for i in 0..count {
                sim.set_wall_damage(id, i, 0.0, None, quiet);
            }
        }
        let left = sim
            .world()
            .resource::<EntityOrder>()
            .gaps
            .iter()
            .filter(|&&g| sim.world().get::<BreachGap>(g).is_some())
            .count();
        assert_eq!(left, 0, "{}: repair leaves breach gaps", path.display());
        subs += 1;
    }
    eprintln!(
        "{subs} subs: {walls} body walls, {sections} sections, {no_body} without a physics body"
    );
    eprintln!(
        "breach gaps: {gaps} ({outside} room-to-outside, {inside} room-to-room, {unlinked} unlinked), {holes} holes"
    );
    eprintln!("walls with more than 255 sections: {long_walls:?}");
    assert!(subs >= 300);
    assert!(long_walls.iter().all(|(_, indestructible)| *indestructible));
    assert!(
        outside + inside > 0 && unlinked * 4 < gaps,
        "most breach gaps link a hull"
    );
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn every_install_sub_runs_pumps_vents_and_oxygen() {
    use abyssal_sim::sim::machines;
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    let (mut subs, mut pumps, mut vents, mut generators) = (0, 0, 0, 0);
    let (mut pumping, mut producing) = (0, 0);
    for path in &files {
        let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
        let mut world = World::new();
        if world.load_submarine(&doc.root, &prefabs, [0.0; 2]).is_err() {
            continue;
        }
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        let (p, v, g) = machines::counts(sim.world());
        for _ in 0..300 {
            sim.tick();
        }
        let snapshot = sim.snapshot();
        for h in &snapshot.hulls {
            assert!(
                !h.water.is_nan() && !h.oxygen.is_nan() && !h.lethal.is_nan(),
                "{}: hull {:?} {h:?}",
                path.display(),
                h.id
            );
        }
        pumping += snapshot
            .pumps
            .iter()
            .filter(|p| p.current_flow != 0.0)
            .count();
        producing += snapshot
            .oxygen_generators
            .iter()
            .filter(|g| g.current_flow > 0.0)
            .count();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if ["Dugong.sub", "Humpback.sub", "Azimuth.sub", "R-29.sub"].contains(&name.as_str()) {
            let flows: Vec<String> = snapshot
                .pumps
                .iter()
                .map(|p| format!("{}%/{:.1}", p.flow_percentage, p.current_flow))
                .collect();
            let outputs: Vec<f32> = snapshot
                .oxygen_generators
                .iter()
                .map(|g| g.current_flow)
                .collect();
            eprintln!(
                "{name}: {p} pumps [{}], {v} vents, {g} generators {outputs:?}",
                flows.join(", ")
            );
        }
        pumps += p;
        vents += v;
        generators += g;
        subs += 1;
    }
    eprintln!(
        "{subs} subs: {pumps} pumps ({pumping} moving water at tick 300), {vents} vents, \
         {generators} oxygen generators ({producing} producing)"
    );
    assert!(subs >= 300);
}
