// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character infos on the install's content (`docs/specs/character-info.md`
//! §16.1, §18 tests 14–16). Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-sim --test character_info_install -- --ignored`.

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::jobs::{CrewContent, Team};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::info::IdCard;
use abyssal_sim::sim::interaction::reach;
use abyssal_sim::sim::{EntityIndex, ItemRef};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};

fn content(install: &GameInstall) -> (MapPrefabs, CharacterPrefabs, CrewContent) {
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
    let crew = abyssal_content::jobs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
        &characters,
    );
    (prefabs, characters, crew)
}

/// §18 test 14 and 16: every `Jobs` file, the skill settings, the
/// personality traits and the human names load without content errors.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn crew_content_loads_without_errors() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (_, characters, crew) = content(&install);
    assert!(crew.errors.is_empty(), "{:?}", crew.errors);
    assert_eq!(crew.jobs.jobs.len(), 16 + 8);
    assert_eq!(crew.traits.traits.len(), 8);
    assert_eq!(crew.skill_settings.single_round_multiplier, 5.0);
    assert!(crew.names("human").is_some(), "human names");
    let human = characters.get("human").expect("human");
    assert!(abyssal_content::jobs::info::has_specifier_tags(
        &human.element
    ));
}

fn item_id(sim: &Simulation, prefabs: &MapPrefabs, id: EntityId) -> String {
    let e = sim.world().resource::<EntityIndex>().get(id).expect("e");
    let p = sim.world().get::<ItemRef>(e).expect("item").prefab;
    prefabs.items[p].identifier.clone()
}

/// §16.1 / §18 test 15: the Humpback test-mode crew.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn humpback_test_crew_mechanic() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters, crew) = content(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    sim.set_crew_content(Arc::new(crew), false, false);
    let ids = sim.spawn_test_crew(&characters, 0);
    let jobs: Vec<String> = ids
        .iter()
        .map(|&id| {
            sim.character_info(id)
                .and_then(|i| i.job.as_ref())
                .map(|j| j.identifier().to_owned())
                .expect("job")
        })
        .collect();
    assert_eq!(jobs, ["captain", "engineer", "mechanic"]);
    let mechanic = ids[2];
    let info = sim.character_info(mechanic).expect("info").clone();
    assert_eq!(info.team, Team::Team1);
    assert!(info.start_items_given);
    assert!(
        !info.name.is_empty() && info.name.contains(' '),
        "{}",
        info.name
    );
    assert!(info.head.is_some());
    // Spawn point 625 (`id_mechanic`).
    let point = sim
        .waypoints()
        .iter()
        .find(|p| p.job.as_deref() == Some("mechanic"))
        .expect("mechanic point")
        .clone();
    let at = sim.spawn_point_position(&point);
    let snap = sim.snapshot();
    let c = snap
        .characters
        .iter()
        .find(|c| c.id == mechanic)
        .expect("snapshot");
    assert!(
        (c.collider.position[0] - at[0]).abs() < 40.0
            && (c.collider.position[1] - at[1]).abs() < 120.0,
        "{:?} vs {at:?}",
        c.collider.position
    );
    assert_eq!(
        c.info.as_ref().map(|i| i.name.clone()),
        Some(info.name.clone())
    );

    // Items (variant 0 or 1): 9 in the inventory, tank and fuel tank
    // combined into their tools.
    let store = sim.inventories().expect("inventories");
    let inv = store.character_inventory(mechanic).expect("inventory");
    let top: Vec<String> = store
        .get(inv)
        .expect("inv")
        .all_items()
        .into_iter()
        .map(|i| item_id(&sim, &prefabs, i))
        .collect();
    assert_eq!(top.len(), 9, "{top:?}");
    for wanted in [
        "idcard",
        "baseballcap",
        "headset",
        "toolbelt",
        "wrench",
        "screwdriver",
        "weldingtool",
        "plasmacutter",
    ] {
        assert!(top.iter().any(|t| t == wanted), "{wanted}: {top:?}");
    }
    assert!(top.iter().any(|t| t.starts_with("bluejumpsuit")));
    let card = store
        .get(inv)
        .expect("inv")
        .all_items()
        .into_iter()
        .find(|&i| item_id(&sim, &prefabs, i) == "idcard")
        .expect("card");
    let card_e = sim.world().resource::<EntityIndex>().get(card).expect("e");
    let tags = sim
        .world()
        .resource::<abyssal_sim::sim::inventory::Placements>()
        .0
        .get(&card)
        .map(|p| p.tags.clone())
        .unwrap_or_default();
    for wanted in [
        format!("name:{}", info.name),
        "id_mechanic".into(),
        "jobid:mechanic".into(),
    ] {
        assert!(tags.contains(&wanted), "{wanted}: {tags:?}");
    }
    let k = sim.world().get::<IdCard>(card_e).expect("card");
    assert_eq!(k.team, Team::Team1);
    assert_eq!(k.owner_name, info.name);

    // Salary and the cap: §16.1 levels give 1995 and mechanical 53.7.
    for (s, v) in [
        ("mechanical", 43.7),
        ("electrical", 33.1),
        ("weapons", 15.5),
        ("medical", 21.2),
        ("helm", 7.5),
    ] {
        assert!(sim.set_character_skill(mechanic, s, v));
    }
    let info = sim.character_info(mechanic).expect("info");
    assert_eq!(info.compute_salary(0.0, 1.0), 1995);
    let eff = sim.skill_level(mechanic, "mechanical");
    assert!((eff - 53.7).abs() < 1e-4, "{eff}");
    assert!((sim.skill_level(mechanic, "electrical") - 33.1).abs() < 1e-4);

    // Access: the armoury door (id_security / id_captain) refuses the
    // mechanic and lets the captain through.
    let door = world.submarines[0]
        .entities
        .iter()
        .find(|e| {
            matches!(&e.kind, abyssal_sim::EntityKind::Item(i)
                if prefabs.items[i.prefab].identifier == "doorwbuttons")
                && sim
                    .world()
                    .resource::<EntityIndex>()
                    .get(e.id)
                    .and_then(|d| {
                        sim.world()
                            .get::<abyssal_sim::sim::interaction::data::ItemInteract>(d)
                    })
                    .is_some_and(|ii| {
                        ii.components.iter().any(|c| {
                            c.required
                                .iter()
                                .any(|r| r.identifiers.iter().any(|i| i == "id_captain"))
                        })
                    })
        })
        .map(|e| e.id);
    if let Some(door) = door {
        let d = sim
            .world()
            .resource::<EntityIndex>()
            .get(door)
            .expect("door");
        let ii = sim
            .world()
            .get::<abyssal_sim::sim::interaction::data::ItemInteract>(d)
            .expect("ii");
        let k = ii
            .components
            .iter()
            .position(|c| {
                c.required
                    .iter()
                    .any(|r| r.identifiers.iter().any(|i| i == "id_captain"))
            })
            .expect("k");
        let entity = |id: EntityId| sim.world().resource::<EntityIndex>().get(id).expect("c");
        assert!(!reach::has_required_items(sim.world(), entity(mechanic), d, k).0);
        assert!(reach::has_required_items(sim.world(), entity(ids[0]), d, k).0);
    } else {
        panic!("no door requiring id_captain found");
    }
}
