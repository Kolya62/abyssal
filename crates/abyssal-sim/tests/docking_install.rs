// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Docking ports on the install's linked subs (`docs/specs/docking-port.md`
//! §18.1, §20 items 5 and 13). Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test docking_install -- --ignored`.

#![allow(clippy::print_stderr)]

use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::{EntityId, Rect, SimOptions, Simulation, World};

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

fn load(name: &str) -> (World, MapPrefabs) {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = prefabs(&install);
    let path = install.root.join(format!("Content/Submarines/{name}.sub"));
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    (world, prefabs)
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}

/// §18.1: the drone is placed at (1428, −733), docks and locks at load
/// with the exact hull geometry, then undocks and redocks.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn kastrull_drone_loads_docked_and_redocks() {
    let (world, prefabs) = load("Kastrull");
    assert_eq!(world.submarines.len(), 2, "Kastrull + drone");
    let drone = &world.submarines[1];
    assert_eq!(drone.position, [1428.0, -733.0]);
    let (parent, child) = drone.docked_at_load.expect("docked at load");
    assert_eq!(parent, EntityId(523));
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let port = sim.docking_port(child).expect("drone port");
    assert!(port.docked && port.locked && port.owner, "{port:?}");
    assert_eq!(port.partner, Some(EntityId(523)));
    assert_eq!(port.dir, 1);
    assert_eq!(sim.docking_port(EntityId(523)).map(|p| p.dir), Some(-1));
    // Hulls in local coordinates: R0 in the drone, R1 in Kastrull.
    assert_eq!(port.hulls[0], (1, rect(-96, 209, 128, 69)));
    assert_eq!(port.hulls[1], (0, rect(1332, -443, 128, 95)));
    assert_eq!(port.gap, Some(rect(-96, 211, 128, 4)));
    assert!(port.gap_linked);
    assert_eq!(sim.docked_to(0), vec![1]);
    assert_eq!(sim.docked_to(1), vec![0]);
    eprintln!("messages: {:?}", sim.docking_messages());
    // The weld holds the drone in place.
    for _ in 0..120 {
        sim.tick();
    }
    let a = sim
        .physics()
        .submarine_world_position(0)
        .expect("test value");
    let b = sim
        .physics()
        .submarine_world_position(1)
        .expect("test value");
    assert!(
        ((b[0] - a[0]) - 1428.0).abs() < 1.0 && ((b[1] - a[1]) + 733.0).abs() < 1.0,
        "{a:?} {b:?}"
    );
    // Undock with the drone port's toggle.
    assert!(sim.deliver_signal(child, "toggle", "1"));
    let port = sim.docking_port(child).expect("test value");
    assert!(!port.docked && port.partner.is_none() && port.hulls.is_empty());
    assert!(sim.docked_to(0).is_empty());
    let kastrull = sim.docking_port(EntityId(523)).expect("test value");
    assert!(!kastrull.docked && kastrull.partner.is_none());
    // Cooldown: a toggle right away is ignored.
    sim.deliver_signal(child, "toggle", "1");
    assert!(!sim.docking_port(child).expect("test value").docked);
    for _ in 0..10 {
        sim.tick();
    }
    // Redock: the ports are still within tolerance.
    assert!(sim.deliver_signal(child, "toggle", "1"));
    let port = sim.docking_port(child).expect("test value");
    assert!(port.docked && !port.locked, "soft phase first: {port:?}");
    for _ in 0..90 {
        sim.tick();
        if sim.docking_port(child).is_some_and(|p| p.locked) {
            break;
        }
    }
    let port = sim.docking_port(child).expect("test value");
    assert!(port.locked, "locked again: {port:?}");
    assert_eq!(port.hulls.len(), 2);
    assert_eq!(sim.docked_to(1), vec![0]);
}

/// Remora and its drone (horizontal ports) load docked too.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn remora_drone_loads_docked() {
    let (world, prefabs) = load("Remora");
    assert!(world.submarines.len() >= 2);
    let (_, child) = world.submarines[1].docked_at_load.expect("docked at load");
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let port = sim.docking_port(child).expect("drone port");
    eprintln!("remora drone port: {port:?}; {:?}", sim.docking_messages());
    assert!(port.docked && port.locked);
    assert!(port.horizontal);
    assert_eq!(port.hulls.len(), 2, "{:?}", sim.docking_messages());
    assert!(port.gap_linked);
}

/// §7.1: the docked drone's grid joins Remora's through the port's wire,
/// so the reactor carries both loads (about 4 MW at the start instead of
/// 1.9 MW) and produces power.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn remora_reactor_powers_the_docked_drone() {
    let (world, prefabs) = load("Remora");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let ids: Vec<EntityId> = sim.snapshot().reactors.iter().map(|r| r.id).collect();
    for id in &ids {
        let mut r = sim.reactor_mut(*id).expect("reactor");
        r.power_on = true;
        r.auto_temp = true;
    }
    let mut peak = 0.0f32;
    for _ in 0..2400 {
        sim.tick();
        peak = peak.max(sim.snapshot().reactors[0].load);
    }
    let r = sim.snapshot().reactors[0];
    eprintln!("peak load {peak}; {r:?}");
    assert!(peak > 3000.0, "the drone's load is on the grid: {peak}");
    assert!(r.output > 0.0, "{r:?}");
}

/// The shuttle's terminal knows the drone docked to its submarine, over
/// wires in Kastrull and over radio in Remora (`engine-steering.md` §11).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn terminals_know_their_drones() {
    for name in ["Kastrull", "Remora"] {
        let (world, prefabs) = load(name);
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        for _ in 0..5 {
            sim.tick();
        }
        let docked: Vec<(EntityId, Vec<usize>)> = sim
            .items_with_tag("navterminal")
            .into_iter()
            .filter(|&t| sim.submarine_of_item(t) == Some(0))
            .map(|t| (t, sim.docked_at_terminal(t)))
            .collect();
        eprintln!("{name}: {docked:?}");
        assert!(
            docked.iter().any(|(_, d)| !d.is_empty()),
            "{name}: {docked:?}"
        );
    }
}
