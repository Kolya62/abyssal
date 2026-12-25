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

/// Every submarine file stores the size the original measured when it was saved
/// (`outpost-generation.md` §16.5.1). Files of the current versions store the solid size, which
/// level generation uses: ours must be exact. Older versions counted walls without a body too, so
/// their files must match one of the two sizes, up to the few whose prefabs changed since.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn borders_match_the_saved_dimensions() {
    /// The first version that stores the solid size.
    const SOLID_SINCE: [u32; 2] = [15, 24];
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    let (mut exact, mut old) = (0, 0);
    let (mut wrong, mut changed) = (Vec::new(), Vec::new());
    for path in &files {
        let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
        let Some(saved) = doc.root.attr("dimensions") else {
            continue;
        };
        let saved: Vec<i32> = saved
            .split(',')
            .filter_map(|v| v.trim().parse::<f32>().ok())
            .map(|v| v as i32)
            .collect();
        let version: Vec<u32> = doc
            .root
            .attr("gameversion")
            .unwrap_or_default()
            .split('.')
            .filter_map(|v| v.parse().ok())
            .collect();
        let mut world = World::new();
        let index = world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        let sub = &world.submarines[index];
        let solid = abyssal_sim::outpost::dock::own_borders(sub, &prefabs);
        let visible = abyssal_sim::outpost::dock::visible_borders(sub, &prefabs);
        let line = format!(
            "{} {version:?}: saved {saved:?}, solid [{}, {}], visible [{}, {}]",
            path.file_name().unwrap_or_default().to_string_lossy(),
            solid.w,
            solid.h,
            visible.w,
            visible.h
        );
        let is_solid = saved == [solid.w, solid.h];
        if version.get(1..3) >= Some(&SOLID_SINCE[..]) {
            if is_solid {
                exact += 1;
            } else {
                wrong.push(line);
            }
        } else if is_solid || saved == [visible.w, visible.h] {
            old += 1;
        } else {
            changed.push(line);
        }
    }
    eprintln!(
        "{exact} current files exact, {old} older ones match, {} do not:\n{}",
        changed.len(),
        changed.join("\n")
    );
    assert!(wrong.is_empty(), "current files:\n{}", wrong.join("\n"));
    assert!(exact >= 40 && changed.len() * 10 < old, "{exact} {old}");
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
        // Submarine id enumeration matches the loaded submarines, in load order.
        assert_eq!(
            scene.submarine_ids().collect::<Vec<_>>(),
            world.submarines.iter().map(|s| s.id).collect::<Vec<_>>()
        );
        for _ in 0..600 {
            scene.step();
        }
        for (index, sub) in world.submarines.iter().enumerate() {
            // The by-id submarine body lookup matches the load-index one (networked lookup).
            assert_eq!(
                scene.submarine_body_by_id(sub.id),
                scene.submarine_body(index)
            );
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

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn every_install_sub_burns() {
    use abyssal_sim::sim::{EntityOrder, HullFires, HullState};
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    let (mut subs, mut started, mut refused) = (0, 0, 0);
    let (mut burning, mut out, mut spread_hulls, mut widest) = (0, 0, 0, 0.0f32);
    let (mut lone, mut lone_expected) = (0, 0);
    for path in &files {
        let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
        let mut world = World::new();
        if world.load_submarine(&doc.root, &prefabs, [0.0; 2]).is_err() {
            continue;
        }
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        let hulls = sim.world().resource::<EntityOrder>().hulls.clone();
        if hulls.is_empty() {
            continue;
        }
        // The first, middle and last hull: 30 px above the floor, centred
        // (the sub sits at the origin, so local = world).
        let mut picks = vec![0, hulls.len() / 2, hulls.len() - 1];
        picks.dedup();
        let mut lit = Vec::new();
        for &i in &picks {
            let Some(h) = sim.world().get::<HullState>(hulls[i]) else {
                continue;
            };
            let r = h.rect;
            let point = [r.x as f32 + r.w as f32 / 2.0, h.bottom() + 30.0];
            match sim.start_fire(point, None) {
                Some(_) => {
                    started += 1;
                    lit.push(hulls[i]);
                }
                None => refused += 1,
            }
        }
        for _ in 0..600 {
            sim.tick();
        }
        let snapshot = sim.snapshot();
        for h in &snapshot.hulls {
            assert!(
                h.water.is_finite() && h.oxygen.is_finite() && !h.lethal.is_nan(),
                "{}: hull {:?} {h:?}",
                path.display(),
                h.id
            );
        }
        for &e in &hulls {
            let (Some(h), Some(f)) = (
                sim.world().get::<HullState>(e),
                sim.world().get::<HullFires>(e),
            ) else {
                continue;
            };
            assert!(f.real.len() <= 16, "{}", path.display());
            let r = h.rect;
            for fire in &f.real {
                let [x, y] = fire.position;
                let [w, hh] = fire.size;
                assert!(x.is_finite() && y.is_finite() && w.is_finite() && hh.is_finite());
                // Authority removes fires under 1 px; height stays 10…50
                // unless the floor cuts it; the size limit keeps the fire
                // inside the room.
                assert!(w >= 1.0, "{}: {fire:?}", path.display());
                assert!(hh <= 50.0, "{}: {fire:?}", path.display());
                assert!(x >= r.x as f32 && x + w <= (r.x + r.w) as f32 + 1e-3);
                assert!(y <= r.y as f32 && y - hh >= h.bottom() - 1e-3);
                widest = widest.max(w);
            }
            // A lone fire in a dry room that kept ≥ 20 % oxygen grew at
            // 20 px/s for 10 s: 10 + 200. Rooms narrower than 240 px slow
            // the growth once an edge reaches a wall; merged fires from
            // spreading are wider.
            if lit.contains(&e)
                && r.w >= 240
                && f.real.len() == 1
                && h.water == 0.0
                && h.oxygen / h.volume() >= 0.2
            {
                lone += 1;
                if (f.real[0].size[0] - 210.0).abs() < 0.5 {
                    lone_expected += 1;
                }
            }
            if !f.real.is_empty() {
                burning += 1;
                if !lit.contains(&e) {
                    spread_hulls += 1;
                }
            } else if lit.contains(&e) {
                out += 1;
            }
        }
        subs += 1;
    }
    eprintln!(
        "{subs} subs: {started} fires started ({refused} refused: no hull or under water); \
         after 600 ticks {burning} hulls burning ({spread_hulls} reached by spreading), \
         {out} lit hulls without fire, widest fire {widest:.1} px; \
         {lone_expected}/{lone} lone fires in dry rooms at 10 + 20 px/s × 10 s"
    );
    assert!(subs >= 300);
    assert!(burning > 0);
}

/// The install's character prefabs (vanilla and DLC packages).
fn vanilla_characters(install: &GameInstall) -> abyssal_content::characters::CharacterPrefabs {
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
    abyssal_content::characters::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    )
}

/// `ragdoll.md` §5–§7, §12: a human and three vanilla monsters spawned in
/// Humpback's largest rooms for 10 s. Nothing may become NaN, limbs must
/// stay near their collider (within the distance check's reset distance)
/// and inside the hulls (characters in the sub) or in the water (outside).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn characters_stay_together_in_humpback() {
    use abyssal_sim::sim::{CharacterEvent, HullState};
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let characters = vanilla_characters(&install);
    assert!(characters.errors.is_empty(), "{:?}", characters.errors);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    // Hulls by area, largest first (world = local: the sub is at the origin).
    let mut rects: Vec<_> = sim
        .world()
        .iter_entities()
        .filter_map(|e| e.get::<HullState>().map(|h| h.rect))
        .collect();
    rects.sort_by_key(|r| std::cmp::Reverse(r.w * r.h));
    let species = ["Human", "Crawler", "Mudraptor", "Hammerhead"];
    let mut ids = Vec::new();
    for (name, rect) in species.iter().zip(&rects) {
        let c = rect.center();
        let id = sim
            .spawn_character(&characters, name, c)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        ids.push((*name, id));
    }
    let mut impacts = 0;
    for _ in 0..600 {
        sim.tick();
        impacts += sim
            .take_character_events()
            .iter()
            .filter(|e| matches!(e, CharacterEvent::ImpactDamage { .. }))
            .count();
    }
    let snapshot = sim.snapshot();
    // The hulls move with the submarine: a creature pressed against its
    // outside (the hammerhead, pushed out of a hull and pulled together by
    // its swim animation) pushes it.
    let sub = sim
        .physics()
        .submarine_world_position(0)
        .unwrap_or([0.0; 2]);
    let inside = |p: [f32; 2], margin: f32| {
        let p = [p[0] - sub[0], p[1] - sub[1]];
        rects.iter().any(|r| {
            p[0] >= r.x as f32 - margin
                && p[0] <= (r.x + r.w) as f32 + margin
                && p[1] <= r.y as f32 + margin
                && p[1] >= r.bottom() as f32 - margin
        })
    };
    let mut problems = Vec::new();
    for (name, id) in &ids {
        let c = snapshot
            .characters
            .iter()
            .find(|c| c.id == *id)
            .expect("in snapshot");
        let (_, rd) = sim.character(*id).expect("character");
        let size = rd.collider().map_or(0.0, |c| c.max_size());
        let reset = 5.0 * (2.0 * size).max(1.0) * 100.0;
        let col = c.collider.position;
        let mut farthest: f32 = 0.0;
        for l in &c.limbs {
            let p = l.body.position;
            if !(p[0].is_finite() && p[1].is_finite() && l.body.rotation.is_finite()) {
                problems.push(format!("{name}: limb {} is not finite", l.index));
                continue;
            }
            let d = (p[0] - col[0]).hypot(p[1] - col[1]);
            farthest = farthest.max(d);
            if d > reset {
                problems.push(format!(
                    "{name}: limb {} is {d:.0} px from the collider",
                    l.index
                ));
            }
            if c.submarine.is_some() && !inside(p, 64.0) {
                problems.push(format!(
                    "{name}: limb {} at {p:?} is outside the hulls",
                    l.index
                ));
            }
        }
        if c.submarine.is_none() && !c.in_water {
            problems.push(format!("{name}: outside but not in water"));
        }
        eprintln!(
            "{name} {}: sub {:?} hull {:?} collider ({:.1}, {:.1}) on ground {} in water {} \
             stun {:.2} limbs {} farthest limb {farthest:.1} px (reset {reset:.0}) mass {:.1} kg",
            id.0,
            c.submarine,
            c.hull.map(|h| h.0),
            col[0],
            col[1],
            c.on_ground,
            c.in_water,
            c.stun,
            c.limbs.len(),
            rd.mass,
        );
    }
    eprintln!(
        "impact damage events: {impacts}; submarine at {:?} moving {:?} m/s",
        sim.physics().submarine_world_position(0),
        sim.physics().submarine_velocity(0)
    );
    let human = &snapshot.characters[0];
    assert!(
        human.on_ground,
        "the human stands on a floor: {:?}",
        human.collider
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));

    // Animation (`animation.md`): the standing human keeps its pose, then
    // walks right.
    use abyssal_content::characters::LimbType;
    use abyssal_sim::sim::characters::MovementInput;
    let pose = |c: &abyssal_sim::sim::CharacterSnapshot| {
        let y = |t: LimbType| {
            c.limbs
                .iter()
                .filter(|l| l.limb_type == t)
                .map(|l| l.body.position[1])
                .next()
                .unwrap_or(f32::NAN)
        };
        let feet = y(LimbType::LeftFoot).max(y(LimbType::RightFoot));
        (
            y(LimbType::Head),
            y(LimbType::Torso),
            y(LimbType::Waist),
            feet,
        )
    };
    let (head, torso, waist, feet) = pose(human);
    // Collider r 15 px, h 55 px, 70 px above the floor (jointscale 0.5).
    let floor_y = human.collider.position[1] - 27.5 - 15.0 - 70.0;
    eprintln!(
        "human standing: head {:.1} torso {:.1} waist {:.1} feet {:.1} px above the floor \
         (collider y {:.1})",
        head - floor_y,
        torso - floor_y,
        waist - floor_y,
        feet - floor_y,
        human.collider.position[1]
    );
    assert!(
        head > torso && torso > waist && waist > feet,
        "standing pose: head {head} torso {torso} waist {waist} feet {feet}"
    );
    let human_id = ids[0].1;
    let sub_x = |sim: &Simulation| {
        sim.physics()
            .submarine_world_position(0)
            .map_or(0.0, |p| p[0])
    };
    let x0 = human.collider.position[0] - sub_x(&sim);
    let walk = MovementInput {
        right: true,
        ..MovementInput::default()
    };
    assert!(sim.set_character_input(human_id, Some(walk)));
    let mut steps = 0;
    for _ in 0..300 {
        sim.tick();
        steps += sim
            .take_character_events()
            .iter()
            .filter(
                |e| matches!(e, CharacterEvent::Step { character, .. } if *character == human_id),
            )
            .count();
    }
    let snapshot = sim.snapshot();
    let human = snapshot
        .characters
        .iter()
        .find(|c| c.id == human_id)
        .expect("human");
    let (_, rd) = sim.character(human_id).expect("human");
    let (head, torso, waist, feet) = pose(human);
    // Relative to the (drifting) submarine.
    let dx = human.collider.position[0] - sub_x(&sim) - x0;
    eprintln!(
        "human walking 300 ticks: moved {dx:.1} px in the sub, movement {:?} m/s, walk phase {:.2}, \
         {steps} steps, on ground {}, head {:.1} torso {:.1} waist {:.1} feet {:.1} (collider y {:.1})",
        rd.movement,
        rd.anim.walk_pos,
        human.on_ground,
        head,
        torso,
        waist,
        feet,
        human.collider.position[1]
    );
    assert!(dx > 100.0, "the human walked {dx} px");
    assert!(
        head > torso && torso > waist && waist > feet,
        "walking pose: head {head} torso {torso} waist {waist} feet {feet}"
    );
    for l in &human.limbs {
        let p = l.body.position;
        assert!(
            p[0].is_finite() && p[1].is_finite() && l.body.rotation.is_finite(),
            "limb {} is not finite",
            l.index
        );
        let d = (p[0] - human.collider.position[0]).hypot(p[1] - human.collider.position[1]);
        assert!(
            d < 200.0,
            "limb {:?} is {d:.0} px from the collider",
            l.limb_type
        );
    }
}

/// `character-health.md` §9.4 in Humpback: a human in a submarine without
/// oxygen goes unconscious 1.4 s + 25 s after spawning (oxygen available
/// falls below 30 at 50/s, then oxygen −5/s) and dies 75 s later; in a
/// flooded room the oxygen falls too. Either death is recorded as
/// Affliction/`oxygenlow` (§11.1: 1.15.40.0 never produces Suffocation or
/// Drowning). With air, breathing uses 700 oxygen per second.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn humans_suffocate_and_drown_in_humpback() {
    use abyssal_sim::sim::HullState;
    use abyssal_sim::sim::characters::health::{CauseOfDeathType, HealthEvent};
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let characters = vanilla_characters(&install);
    assert!(characters.afflictions.errors.is_empty());
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let largest = |sim: &mut Simulation| {
        let mut rects: Vec<_> = sim
            .world_mut()
            .query::<&HullState>()
            .iter(sim.world())
            .map(|h| h.rect)
            .collect();
        rects.sort_by_key(|r| std::cmp::Reverse(r.w * r.h));
        rects[0]
    };
    let set_hulls = |sim: &mut Simulation, oxygen: Option<f32>, flood: bool| {
        let mut q = sim.world_mut().query::<&mut HullState>();
        for mut h in q.iter_mut(sim.world_mut()) {
            if let Some(o) = oxygen {
                h.set_oxygen(o);
            }
            if flood {
                let v = h.volume();
                h.set_water(v);
            }
        }
    };
    let total_oxygen = |sim: &mut Simulation| -> f32 {
        let mut q = sim.world_mut().query::<&HullState>();
        q.iter(sim.world()).map(|h| h.oxygen).sum()
    };

    // 1. Breathing uses hull oxygen. The sub's oxygen generators refill
    // the hulls (`pumps-vents-oxygen.md`), so they are broken for the
    // measurement.
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let generators: Vec<_> = sim
        .world_mut()
        .query::<(
            &abyssal_sim::sim::GameId,
            &abyssal_sim::sim::OxygenGeneratorState,
        )>()
        .iter(sim.world())
        .map(|(id, _)| id.0)
        .collect();
    assert!(!generators.is_empty());
    for g in generators {
        sim.set_item_condition(g, 0.0);
    }
    let rect = largest(&mut sim);
    let id = sim
        .spawn_character(&characters, "Human", rect.center())
        .expect("human");
    let before = total_oxygen(&mut sim);
    for _ in 0..600 {
        sim.tick();
    }
    let used = before - total_oxygen(&mut sim);
    eprintln!("oxygen used in 10 s: {used:.0}");
    assert!((used - 7000.0).abs() < 200.0, "{used}");
    let h = sim.character_health(id).expect("health");
    assert_eq!(h.max_vitality, 100.0);
    assert!(h.vitality > 99.0, "{}", h.vitality);
    let snap = sim.snapshot();
    let health = snap.characters[0].health.as_ref().expect("health snapshot");
    assert!(health.alive && !health.unconscious);
    assert_eq!(health.oxygen, 100.0);
    // A fire under the human burns it (`fire.md` §9.1): about
    // sqrt(min(w, 500)) burn per second spread over the limbs.
    let feet = snap.characters[0]
        .limbs
        .iter()
        .map(|l| l.body.position[1])
        .fold(f32::INFINITY, f32::min);
    let at = [snap.characters[0].collider.position[0], feet];
    assert!(sim.start_fire(at, Some([100.0, 50.0])).is_some());
    for _ in 0..60 {
        sim.tick();
    }
    let snap = sim.snapshot();
    let health = snap.characters[0].health.as_ref().expect("health");
    let burn: f32 = health
        .afflictions
        .iter()
        .filter(|a| a.identifier == "burn")
        .map(|a| a.strength)
        .sum();
    eprintln!(
        "burn after 1 s in a fire: {burn:.2}, vitality {:.2}",
        health.vitality
    );
    assert!(burn > 5.0, "{burn}");

    // 2. No oxygen anywhere: unconscious at 26.4 s, dead at 101.4 s.
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let id = sim
        .spawn_character(&characters, "Human", rect.center())
        .expect("human");
    let mut unconscious = None;
    let mut died = None;
    for tick in 1..=7000u32 {
        set_hulls(&mut sim, Some(0.0), false);
        sim.tick();
        let snap = sim.snapshot();
        let health = snap.characters[0].health.as_ref().expect("health");
        if unconscious.is_none() && health.unconscious {
            unconscious = Some(tick as f32 / 60.0);
            eprintln!("unconscious at {:.3} s: {:?}", tick as f32 / 60.0, health);
        }
        if !health.alive {
            died = Some(tick as f32 / 60.0);
            break;
        }
    }
    let (unconscious, died) = (unconscious.expect("unconscious"), died.expect("dies"));
    eprintln!("suffocation: unconscious {unconscious:.3} s, dead {died:.3} s");
    assert!((unconscious - 26.4).abs() < 0.1, "{unconscious}");
    assert!((died - 101.4).abs() < 0.1, "{died}");
    let events = sim.take_health_events();
    assert!(
        events.iter().any(|e| matches!(
            e,
            HealthEvent::Died {
                character,
                cause: CauseOfDeathType::Affliction,
                affliction: Some(a),
                ..
            } if *character == id && a == "oxygenlow"
        )),
        "{events:?}"
    );
    assert!(!sim.character(id).expect("character").0.alive);

    // 3. A flooded submarine: the head is under water and oxygen falls;
    // the cause is the same.
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    set_hulls(&mut sim, None, true);
    let id = sim
        .spawn_character(&characters, "Human", rect.center())
        .expect("human");
    let mut low = false;
    let mut cause = None;
    for _ in 0..(60 * 130) {
        set_hulls(&mut sim, None, true);
        sim.tick();
        let h = sim.character_health(id).expect("health");
        low |= h.oxygen(true) < 90.0;
        if h.dead {
            cause = h.cause_of_death.as_ref().map(|c| c.kind);
            break;
        }
    }
    assert!(low, "oxygen falls under water");
    assert_eq!(cause, Some(CauseOfDeathType::Affliction));
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn every_install_sub_runs_signals() {
    use abyssal_sim::sim::signals::logic::LogicParts;
    use abyssal_sim::{SimOptions, Simulation};
    const TICKS: u64 = 300;
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    let (mut subs, mut components) = (0u64, 0u64);
    let (mut sends, mut deliveries, mut deferred, mut dropped) = (0u64, 0u64, 0u64, 0u64);
    for path in &files {
        let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
        let mut world = World::new();
        if world.load_submarine(&doc.root, &prefabs, [0.0; 2]).is_err() {
            continue;
        }
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        let count: usize = {
            let w = sim.world_mut();
            let mut q = w.query::<&LogicParts>();
            q.iter(w).map(|p| p.0.len()).sum()
        };
        for _ in 0..TICKS {
            sim.tick();
        }
        let stats = sim.signal_stats();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if ["Dugong.sub", "Humpback.sub", "Azimuth.sub", "R-29.sub"].contains(&name.as_str()) {
            eprintln!(
                "{name}: {count} signal components, {} walks/tick, {} deliveries/tick, \
                 {} deferred, {} dropped",
                stats.sends / TICKS,
                stats.deliveries / TICKS,
                stats.deferred,
                stats.dropped
            );
        }
        components += count as u64;
        sends += stats.sends;
        deliveries += stats.deliveries;
        deferred += stats.deferred;
        dropped += stats.dropped;
        subs += 1;
    }
    eprintln!(
        "{subs} subs × {TICKS} ticks: {components} signal components, \
         {} walks and {} deliveries per sub and tick, {deferred} deferred, {dropped} dropped",
        sends / (subs * TICKS).max(1),
        deliveries / (subs * TICKS).max(1)
    );
    assert!(subs >= 300);
    assert!(sends > 0);
}

/// reactor.md, engine-steering.md, sonar.md on every install sub: every
/// reactor with fuel is switched on with automatic control (most saved
/// subs leave the reactor off for the crew), 600 ticks run, and the
/// reactors must warm up and supply their grids without NaN.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn every_install_sub_runs_reactors_engines_and_sonar() {
    use abyssal_sim::sim::ItemCondition;
    use abyssal_sim::{SimOptions, Simulation};
    const TICKS: usize = 600;
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    let mut subs = 0;
    let (mut with_reactor, mut fuelled, mut saved_on) = (0, 0, 0);
    let (mut producing, mut powered_grid) = (0, 0);
    let (mut engines, mut sonars) = (0, 0);
    let mut cold = Vec::new();
    let mut unexplained = 0;
    for path in &files {
        let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
        let mut world = World::new();
        if world.load_submarine(&doc.root, &prefabs, [0.0; 2]).is_err() {
            continue;
        }
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        subs += 1;
        let snap = sim.snapshot();
        engines += snap.engines.len();
        sonars += world.submarines[0]
            .entities
            .iter()
            .filter(|e| sim.sonar(e.id).is_some())
            .count();
        if snap.reactors.is_empty() {
            continue;
        }
        with_reactor += 1;
        let mut fuelled_ids = Vec::new();
        for r in &snap.reactors {
            let state = sim.reactor(r.id).expect("reactor");
            let fuel: f32 = state
                .contents
                .iter()
                .filter(|c| {
                    sim.world()
                        .get::<ItemCondition>(c.entity)
                        .is_some_and(|k| k.value > 0.0)
                })
                .filter_map(|c| c.fuel)
                .sum();
            if fuel > 0.0 {
                fuelled_ids.push((r.id, r.power_on && r.auto_temp));
            }
        }
        if fuelled_ids.is_empty() {
            continue;
        }
        fuelled += 1;
        if fuelled_ids.iter().any(|(_, on)| *on) {
            saved_on += 1;
        }
        for (id, _) in &fuelled_ids {
            let mut r = sim.reactor_mut(*id).expect("reactor");
            r.power_on = true;
            r.auto_temp = true;
        }
        for _ in 0..TICKS {
            sim.tick();
        }
        // A sub with a docked linked sub carries both loads through the
        // docking port (`docking-port.md` §7.1; Remora: 3.7 MW instead of
        // 1.9 MW), so its reactor needs longer to warm up.
        if world.submarines.iter().any(|s| s.docked_at_load.is_some()) {
            for _ in 0..TICKS {
                sim.tick();
            }
        }
        let snap = sim.snapshot();
        for r in &snap.reactors {
            assert!(
                r.temperature.is_finite()
                    && r.output.is_finite()
                    && r.load.is_finite()
                    && r.fission_rate.is_finite()
                    && r.turbine_output.is_finite(),
                "{}: {r:?}",
                path.display()
            );
        }
        for e in &snap.engines {
            assert!(e.force.is_finite(), "{}: {e:?}", path.display());
        }
        for s in &snap.steering {
            assert!(
                s.target_velocity.iter().all(|v| v.is_finite()),
                "{}: {s:?}",
                path.display()
            );
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let out: f32 = snap
            .reactors
            .iter()
            .filter(|r| fuelled_ids.iter().any(|(id, _)| *id == r.id))
            .map(|r| r.output)
            .sum();
        if out > 0.0 {
            producing += 1;
        } else {
            let r = &snap.reactors[0];
            let entity = sim
                .world()
                .resource::<abyssal_sim::sim::EntityIndex>()
                .get(r.id)
                .expect("reactor entity");
            let broken = sim
                .world()
                .get::<ItemCondition>(entity)
                .is_none_or(|c| c.value <= 0.0);
            let why = if broken {
                "broken"
            } else if r.load <= 0.0 {
                "no load"
            } else {
                unexplained += 1;
                "?"
            };
            cold.push(format!(
                "{name} ({why}: T {:.1}, F {:.1}, t {:.1}, load {:.0})",
                r.temperature, r.fission_rate, r.turbine_output, r.load
            ));
        }
        let net = sim.power();
        let grid_on = fuelled_ids.iter().any(|(id, _)| {
            net.connection_named(*id, "power_out")
                .and_then(|c| net.grid_of(c))
                .is_some_and(|g| g.voltage >= 0.5 && g.power > 0.0)
        });
        if grid_on {
            powered_grid += 1;
        }
        if ["Dugong.sub", "Humpback.sub", "Azimuth.sub", "R-29.sub"].contains(&name.as_str()) {
            let r = &snap.reactors[0];
            eprintln!(
                "{name}: T {:.2}, F {:.2}, t {:.2}, output {:.0} kW of load {:.0} kW",
                r.temperature, r.fission_rate, r.turbine_output, r.output, r.load
            );
        }
    }
    eprintln!(
        "{subs} subs: {with_reactor} with a reactor, {fuelled} with fuel ({saved_on} saved on with auto temp); \
         after {TICKS} ticks {producing} produce power, {powered_grid} have a powered grid (voltage ≥ 0.5); \
         {engines} engines, {sonars} sonars"
    );
    if !cold.is_empty() {
        eprintln!("not producing: {}", cold.join(", "));
    }
    assert!(subs >= 300);
    // Intact fuelled reactors with something to supply all produce power;
    // broken (wreck) reactors and reactors without load stay at 0 output.
    assert_eq!(unexplained, 0, "{}", cold.join(", "));
}

/// Container contents of every install sub go through the container rules
/// (`item-containers.md` §10.2): the only items left outside are legacy
/// slot indices beyond the capacity.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_install_sub_fills_containers() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    let mut total = abyssal_sim::sim::inventory::load::ContainerLoadReport::default();
    let mut refusals = Vec::new();
    let mut legacy_subs = Vec::new();
    for path in &files {
        let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
        let mut world = World::new();
        if world.load_submarine(&doc.root, &prefabs, [0.0; 2]).is_err() {
            continue;
        }
        for sub in &world.submarines {
            let r = &sub.containers;
            total.containers += r.containers;
            total.listed += r.listed;
            total.inserted += r.inserted;
            total.legacy_slots += r.legacy_slots;
            total.refused += r.refused;
            total.missing += r.missing;
            if r.legacy_slots > 0 {
                legacy_subs.push(format!(
                    "{} ({:?}): {}",
                    sub.name, sub.game_version, r.legacy_slots
                ));
            }
            for refusal in &r.refusals {
                refusals.push(format!("{}: {refusal}", path.display()));
            }
            // Records agree: every contained id points back at its container.
            for e in &sub.entities {
                if let EntityKind::Item(item) = &e.kind {
                    for slots in &item.containers {
                        for id in slots.iter().flatten() {
                            let inner = sub.entity(*id).expect("contained entity");
                            let EntityKind::Item(i) = &inner.kind else {
                                panic!("contained non-item");
                            };
                            assert_eq!(i.container, Some(e.id));
                        }
                    }
                }
            }
        }
    }
    eprintln!(
        "{} files: {} containers, {} listed, {} inserted, {} legacy-slot items left outside, \
         {} refused, {} missing",
        files.len(),
        total.containers,
        total.listed,
        total.inserted,
        total.legacy_slots,
        total.refused,
        total.missing
    );
    for l in &legacy_subs {
        eprintln!("legacy slots: {l}");
    }
    assert!(
        refusals.is_empty(),
        "{} refusals:\n{}",
        refusals.len(),
        refusals.join("\n")
    );
}

/// `physics.md` §6.4.1 and §6.7: with the original's level-less forces
/// (buoyancy and drag, ballast neutralised) a hammerhead pushed out of
/// Humpback and pressing on its hull can no longer speed the sub up
/// without limit, and the crew inside stays sane.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn a_hammerhead_against_humpback_does_not_run_it_away() {
    use abyssal_sim::sim::HullState;
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let characters = vanilla_characters(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut options = SimOptions::default();
    options.physics.submarine_forces = true;
    let mut sim = Simulation::new(&world, &prefabs, options);
    // This test is about contact physics: a hammerhead with the enemy AI
    // attacks and breaches the hull (`ai-enemy.md`), which floods and sinks
    // the sub. Keep it passive here.
    sim.set_enemy_ai_enabled(false);
    let neutralised = sim.neutralize_ballast(0);
    let water = |sim: &Simulation| -> f32 {
        sim.world()
            .iter_entities()
            .filter_map(|e| e.get::<HullState>().map(|h| h.water))
            .sum()
    };
    eprintln!("neutralised {neutralised}, water {:.0}", water(&sim));
    let mut rects: Vec<_> = sim
        .world()
        .iter_entities()
        .filter_map(|e| e.get::<HullState>().map(|h| h.rect))
        .collect();
    rects.sort_by_key(|r| std::cmp::Reverse(r.w * r.h));
    let human = sim
        .spawn_character(&characters, "Human", rects[0].center())
        .expect("human");
    sim.spawn_character(&characters, "Hammerhead", rects[1].center())
        .expect("hammerhead");
    let mut top = 0.0f32;
    for tick in 0..3600 {
        sim.tick();
        let v = sim.physics().submarine_velocity(0);
        assert!(v.x.is_finite() && v.y.is_finite(), "tick {tick}");
        top = top.max(v.length());
        if tick % 600 == 0 {
            eprintln!(
                "tick {tick}: water {:.0} v ({:.3}, {:.3})",
                water(&sim),
                v.x,
                v.y
            );
        }
    }
    let v = sim.physics().submarine_velocity(0);
    let h = sim
        .snapshot()
        .characters
        .into_iter()
        .find(|c| c.id == human)
        .expect("human");
    eprintln!(
        "sub velocity after 60 s ({:.3}, {:.3}) m/s, top {top:.3}; human sub {:?}",
        v.x, v.y, h.submarine
    );
    // Before drag the push reached 0.6–1 m/s in 10 s and kept growing.
    assert!(top < 2.0, "top speed {top}");
    assert_eq!(h.submarine, Some(0));
}

/// `physics.md` §3.4.1, `ragdoll.md` §8.2 step 7: walking along the upper
/// floor (y −72) of Humpback over the top end of `stairsleft3` (rect
/// −617,14,254,343; the slope's high end is at (−617, −75)) neither sticks
/// nor climbs.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn walking_over_the_top_of_humpback_stairs() {
    use abyssal_sim::sim::characters::MovementInput;
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let characters = vanilla_characters(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let id = sim
        .spawn_character(&characters, "Human", [-300.0, 0.0])
        .expect("human");
    for _ in 0..120 {
        sim.tick();
    }
    let pos = |sim: &Simulation| {
        sim.snapshot()
            .characters
            .into_iter()
            .find(|c| c.id == id)
            .map(|c| c.collider.position)
            .expect("human")
    };
    let start = pos(&sim);
    let walk = |sim: &mut Simulation, input: MovementInput, ticks: usize| {
        sim.set_character_input(id, Some(input));
        let mut track = Vec::new();
        for t in 0..ticks {
            sim.tick();
            if t % 30 == 0 {
                track.push(pos(sim));
            }
        }
        track
    };
    let left = MovementInput {
        left: true,
        ..MovementInput::default()
    };
    let track = walk(&mut sim, left, 240);
    let end = pos(&sim);
    eprintln!("standing at {start:?}; walking left: {track:?}");
    // The collider rides about 110 px above the floor (y −72).
    assert!(
        start[1] > -72.0 && start[1] < 100.0,
        "not on the upper floor: {start:?}"
    );
    assert!(end[0] < -640.0, "stuck at the stairs: {start:?} → {end:?}");
    assert!(
        (end[1] - start[1]).abs() < 15.0,
        "left the floor: {start:?} → {end:?}"
    );
    let right = MovementInput {
        right: true,
        ..MovementInput::default()
    };
    walk(&mut sim, right, 240);
    let back = pos(&sim);
    eprintln!("back at {back:?}");
    assert!(back[0] > -400.0, "stuck walking back: {end:?} → {back:?}");
    assert!(
        (back[1] - start[1]).abs() < 15.0,
        "left the floor: {back:?}"
    );
}

/// Humpback's door 1012 is driven by motion detector 1013 (`set_state`,
/// `signal-components.md` §21). With the level-less sub forces the sub
/// drifts (`physics.md` §6.4.1); the sensor must follow the moving sub and
/// still open the door when a human walks past.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn motion_door_opens_on_a_drifting_humpback() {
    use abyssal_sim::sim::characters::MovementInput;
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let characters = vanilla_characters(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut options = SimOptions::default();
    options.physics.submarine_forces = true;
    let mut sim = Simulation::new(&world, &prefabs, options);
    sim.neutralize_ballast(0);
    for _ in 0..600 {
        sim.tick();
    }
    let drift = sim.physics().submarine_world_position(0).expect("sub body");
    eprintln!("sub drifted to {drift:?}");
    assert!(drift[1].abs() > 50.0, "the sub should drift: {drift:?}");
    let door = |sim: &Simulation| {
        sim.snapshot()
            .doors
            .iter()
            .find(|d| d.id == EntityId(1012))
            .map(|d| d.open)
            .expect("door 1012")
    };
    assert!(!door(&sim));
    // On the upper floor left of the door (x −300 local; further left is
    // the stairwell, which would take the human down the stairs).
    let human = sim
        .spawn_character(&characters, "Human", [drift[0] - 300.0, drift[1]])
        .expect("human");
    for _ in 0..60 {
        sim.tick();
    }
    sim.set_character_input(
        human,
        Some(MovementInput {
            right: true,
            ..MovementInput::default()
        }),
    );
    let mut opened = false;
    for _ in 0..600 {
        sim.tick();
        opened |= door(&sim);
    }
    assert!(opened, "door 1012 never opened");
}

/// `ragdoll.md` §6.5, §8.3 example E on the install's human: standing on
/// Humpback's upper-deck walkway over the stairwell (y −72, right of the
/// stairs) and holding S drops the human through the platform to the
/// lower deck 2.56 m below (y −328). The levitation catches the collider
/// before it reaches the floor: no impact damage.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn dropping_one_deck_in_humpback_does_not_hurt() {
    use abyssal_sim::sim::CharacterEvent;
    use abyssal_sim::sim::characters::MovementInput;
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let characters = vanilla_characters(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let id = sim
        .spawn_character(&characters, "Human", [-340.0, 40.0])
        .expect("human");
    let y = |sim: &Simulation| {
        sim.snapshot()
            .characters
            .into_iter()
            .find(|c| c.id == id)
            .map(|c| c.collider.position[1])
            .expect("human")
    };
    for _ in 0..90 {
        sim.tick();
    }
    sim.take_character_events();
    let start = y(&sim);
    assert!(start > -72.0 && start < 100.0, "on the walkway: {start}");
    let down = MovementInput {
        down: true,
        ..MovementInput::default()
    };
    sim.set_character_input(id, Some(down));
    let mut lowest = start;
    let mut hurt = Vec::new();
    for _ in 0..150 {
        sim.tick();
        lowest = lowest.min(y(&sim));
        hurt.extend(
            sim.take_character_events()
                .into_iter()
                .filter(|e| matches!(e, CharacterEvent::ImpactDamage { .. })),
        );
    }
    let end = y(&sim);
    // Standing on the lower deck: the collider floats 112.5 px above it.
    assert!((end - (-328.0 + 112.5)).abs() < 10.0, "landed at {end}");
    // Collider bottom 42.5 px below its centre: it never touched the floor.
    assert!(lowest > -328.0 + 80.0, "came down to {lowest}");
    assert!(hurt.is_empty(), "{hurt:?}");
}

/// `character-health.md` §5.5.1 vanilla data: every human limb carries
/// × 0.5 (gunshot, lacerations, blunt trauma) and × 0.75 (bleeding, bite
/// wounds); `prosthetics.md` §1.3: the elbow and knee modifiers 0.1.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_human_limbs_have_their_damage_modifiers() {
    use abyssal_sim::sim::HullState;
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let characters = vanilla_characters(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let rect = {
        let mut rects: Vec<_> = sim
            .world_mut()
            .query::<&HullState>()
            .iter(sim.world())
            .map(|h| h.rect)
            .collect();
        rects.sort_by_key(|r| std::cmp::Reverse(r.w * r.h));
        rects[0]
    };
    let id = sim
        .spawn_character(&characters, "Human", rect.center())
        .expect("human");
    sim.tick();
    let world = sim.world();
    let e = world
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(id)
        .expect("human");
    let ch = world
        .get::<abyssal_sim::sim::characters::Character>(e)
        .expect("character");
    let rd = world
        .get::<abyssal_sim::sim::characters::Ragdoll>(e)
        .expect("ragdoll");
    for (i, mods) in ch.armour.iter().enumerate() {
        assert!(mods.len() >= 2, "limb {i}: {} modifiers", mods.len());
        let blunt = mods
            .iter()
            .find(|m| m.matches("blunttrauma", "damage"))
            .expect("blunt trauma modifier");
        assert_eq!(blunt.damage_multiplier, 0.5);
        let bite = mods
            .iter()
            .find(|m| m.matches("bitewounds", "damage"))
            .expect("bite modifier");
        assert_eq!(bite.damage_multiplier, 0.75);
    }
    let elbow = rd
        .params
        .joints
        .iter()
        .filter(|j| j.severance_probability_modifier > 0.0)
        .count();
    assert_eq!(elbow, 4, "elbows and knees");
}

/// `Simulation::power_up_reactors` (`reactor.md` §13): Humpback's reactor,
/// saved off, runs hot on automatic control right after the power-up and
/// keeps the grid powered.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_reactor_powers_up_immediately() {
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let ids: Vec<_> = sim.snapshot().reactors.iter().map(|r| r.id).collect();
    assert!(!ids.is_empty(), "Humpback has a reactor");
    assert!(
        ids.iter()
            .all(|&id| !sim.reactor(id).expect("reactor").power_on)
    );
    assert_eq!(sim.power_up_reactors(), ids.len());
    for &id in &ids {
        let r = sim.reactor(id).expect("reactor");
        assert!(r.power_on && r.auto_temp);
        assert!(r.temperature() > 0.0, "heated up: {}", r.temperature());
        assert!(r.fission_rate() > 0.0, "fission runs: {}", r.fission_rate());
        // The grid load is still 0 (no power phase ran), so automatic
        // control keeps the turbine at 0 until the first ticks (§13).
    }
    for _ in 0..600 {
        sim.tick();
    }
    for &id in &ids {
        let r = sim.reactor(id).expect("reactor");
        assert!(r.fission_rate() > 0.0, "still running after 10 s");
        assert!(
            r.turbine_output() > 0.0,
            "turbine follows the load: {}",
            r.turbine_output()
        );
        assert!(!r.temperature_critical(), "no overheating");
    }
}

/// `reactor.md` §8.2: an overheating Humpback reactor on manual 100 / 0
/// melts down and its OnBroken effect explodes (it still has fuel at the
/// moment of the condition write): the 750 px blast and the 2000 px EMP /
/// radiation blast.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_reactor_meltdown_explodes() {
    use abyssal_sim::sim::weapons::WeaponEvent;
    use abyssal_sim::{SimOptions, Simulation};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let id = sim.snapshot().reactors[0].id;
    sim.power_up_reactors();
    {
        let mut r = sim.reactor_mut(id).expect("reactor");
        r.auto_temp = false;
        r.target_fission_rate = 100.0;
        r.target_turbine_output = 0.0;
    }
    let mut explosions = 0;
    for _ in 0..(60 * 60) {
        if let Some(mut r) = sim.reactor_mut(id) {
            r.target_fission_rate = 100.0;
            r.target_turbine_output = 0.0;
        }
        sim.tick();
        explosions += sim
            .take_weapon_events()
            .iter()
            .filter(|e| matches!(e, WeaponEvent::Exploded(_)))
            .count();
    }
    assert!(explosions >= 2, "meltdown exploded {explosions} times");
}
