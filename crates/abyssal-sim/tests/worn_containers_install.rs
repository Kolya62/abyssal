// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Worn oxygen gear on the install (`status-effects.md` §4.3, §16.4;
//! `character-health.md` §9.1): in Humpback with no oxygen in the hulls, a
//! human in a diving suit and a human in a diving mask, each with an oxygen
//! tank, keep breathing for 60 s while the tanks drain 0.3 per second; with
//! an empty tank the wearer suffocates. Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test worn_containers_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::{EntityIndex, EntityOrder, HullState, ItemCondition};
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

fn condition(sim: &Simulation, id: EntityId) -> f32 {
    let world = sim.world();
    let e = world.resource::<EntityIndex>().get(id).expect("item");
    world.get::<ItemCondition>(e).expect("condition").value
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_divers_breathe_from_their_tanks() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let origin = sim
        .physics()
        .submarine_world_position(0)
        .unwrap_or([0.0; 2]);
    let [left, bottom, width] = {
        let ecs = sim.world();
        ecs.resource::<EntityOrder>()
            .hulls
            .iter()
            .filter_map(|&e| ecs.get::<HullState>(e))
            .map(|h| {
                [
                    h.rect.x as f32,
                    (h.rect.y - h.rect.h) as f32,
                    h.rect.w as f32,
                ]
            })
            .max_by(|a, b| a[2].total_cmp(&b[2]))
            .expect("hulls")
    };
    // (gear, tank condition): suit, mask, suit with an empty tank.
    let kits = [
        ("divingsuit", 100.0),
        ("divingmask", 100.0),
        ("divingsuit", 0.0),
    ];
    let mut divers = Vec::new();
    for (n, (gear, tank_condition)) in kits.iter().enumerate() {
        let x = left + width * (0.25 + 0.25 * n as f32) + origin[0];
        let at = [x, bottom + 100.0 + origin[1]];
        let ch = sim
            .spawn_character(&characters, "Human", at)
            .expect("human");
        assert!(sim.create_character_inventory(&characters, ch, ""));
        assert!(sim.set_character_input(ch, Some(MovementInput::default())));
        let g = sim.spawn_item_in_inventory(ch, gear).expect("gear");
        let tank = sim
            .spawn_item_in_container(g, 0, "oxygentank")
            .expect("tank");
        assert!(sim.equip_item(ch, g), "equip {gear}");
        if *tank_condition < 100.0 {
            let world = sim.world_mut();
            let e = world.resource::<EntityIndex>().get(tank).expect("tank");
            if let Some(mut c) = world.get_mut::<ItemCondition>(e) {
                c.value = *tank_condition;
            }
        }
        divers.push((ch, tank, *gear));
    }
    let start: Vec<f32> = divers.iter().map(|d| condition(&sim, d.1)).collect();
    for _ in 0..(60 * 60) {
        {
            let world = sim.world_mut();
            let mut q = world.query::<&mut HullState>();
            for mut h in q.iter_mut(world) {
                h.oxygen = 0.0;
            }
        }
        sim.tick();
    }
    let reg = sim.affliction_prefabs().expect("afflictions").clone();
    for (k, (ch, tank, gear)) in divers.iter().enumerate() {
        let h = sim.character_health(*ch).expect("health");
        let drained = start[k] - condition(&sim, *tank);
        eprintln!(
            "{gear} (tank {}): oxygen {}, unconscious {}, tank −{drained}",
            start[k],
            h.oxygen(false),
            h.unconscious(&reg)
        );
        if start[k] > 0.0 {
            assert!(!h.unconscious(&reg), "{gear}: unconscious");
            assert!(h.oxygen(false) > 50.0, "{gear}: oxygen {}", h.oxygen(false));
            // 0.3 per second for 60 s.
            assert!((drained - 18.0).abs() < 0.5, "{gear}: drained {drained}");
        } else {
            assert!(h.oxygen(false) < 0.0, "{gear}: oxygen {}", h.oxygen(false));
        }
    }
}
