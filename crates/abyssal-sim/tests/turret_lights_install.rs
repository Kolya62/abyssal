// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Install tests (`ABYSSAL_GAME_DIR`): saved values of nested turret lights
//! and of turrets reach the loader and the simulation, and Humpback's
//! periscope toggles the searchlight beam.
//!
//! Rules: `docs/specs/submarine-format.md` §3.3.2; `docs/specs/turrets.md`
//! §2.1, §11; `docs/specs/signal-components.md` §20.

use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::{EntityId, EntityKind, SimOptions, Simulation, World};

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

fn load(install: &GameInstall, prefabs: &MapPrefabs, sub: &str) -> World {
    let path = CaseInsensitiveResolver::new()
        .resolve(&install.root.join(format!("Content/Submarines/{sub}.sub")))
        .expect("sub")
        .path;
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, prefabs, [0.0; 2])
        .expect("loads");
    world
}

fn item(world: &World, id: u16) -> &abyssal_sim::entities::Item {
    world.submarines[0]
        .entities
        .iter()
        .find(|e| e.id == EntityId(id))
        .and_then(|e| match &e.kind {
            EntityKind::Item(i) => Some(i),
            _ => None,
        })
        .unwrap_or_else(|| panic!("item {id}"))
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn saved_turret_values_win() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = prefabs(&install);
    // Humpback's coilgun 584 saves its light with Range="2048" (prefab 2500).
    let world = load(&install, &prefabs, "Humpback");
    let coilgun = item(&world, 584);
    let p = &prefabs.items[coilgun.prefab];
    let names: Vec<&str> = p.components.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["LightComponent", "Turret", "ConnectionPanel"]);
    assert_eq!(coilgun.lights[0].range, 2048.0);
    assert_eq!(coilgun.lights[0].color, [255, 204, 204, 255]);
    // R-29's flak cannon fires every 1.7 s (Reload="1.7", prefab 2).
    let world = load(&install, &prefabs, "R-29");
    let flak = world.submarines[0]
        .entities
        .iter()
        .find(|e| match &e.kind {
            EntityKind::Item(i) => prefabs.items[i.prefab]
                .identifier
                .eq_ignore_ascii_case("flakcannon"),
            _ => false,
        })
        .map(|e| e.id)
        .expect("flak cannon");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    sim.tick();
    let st = sim.turret_state(flak).expect("turret");
    let reload = st.instance.as_deref().expect("instance").reload;
    assert!((reload - 1.7).abs() < 1e-6, "{reload}");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_periscope_toggles_the_searchlight() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = prefabs(&install);
    let world = load(&install, &prefabs, "Humpback");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    for _ in 0..10 {
        sim.tick();
    }
    let searchlight = EntityId(478);
    let periscope = EntityId(535);
    let on = |sim: &Simulation| sim.light(searchlight, 0).expect("searchlight light").0;
    let before = on(&sim);
    // The beam draws 50 kW (power.md §5.3 table); report its voltage.
    if let Some(d) = sim.power().device_of(searchlight, 0) {
        eprintln!(
            "searchlight: on {before}, consumption {}, voltage {}",
            d.power_consumption,
            sim.power().voltage(d)
        );
    }
    // The periscope's trigger_out reaches the searchlight's `toggle`
    // through wire 1011.
    assert!(sim.send_signal(periscope, "trigger_out", "1"));
    assert_ne!(on(&sim), before, "the first click toggles the beam");
    // A held trigger (every tick) does not flip it again
    // (IgnoreContinuousToggle).
    for _ in 0..5 {
        sim.send_signal(periscope, "trigger_out", "1");
        sim.tick();
    }
    assert_ne!(on(&sim), before);
    // Released for more than 0.1 s, a new click toggles back.
    for _ in 0..10 {
        sim.tick();
    }
    assert!(sim.send_signal(periscope, "trigger_out", "1"));
    assert_eq!(on(&sim), before);
}
