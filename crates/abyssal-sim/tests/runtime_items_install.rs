// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Items created at runtime get what loaded items get (item-loop parts in
//! component order, power net devices, repair state): vanilla items spawned
//! into an inventory are compared with the same items loaded from a
//! submarine, and a spawned flashlight lights up when held with a battery.
//! Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test runtime_items_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::items::{ItemParts, Part};
use abyssal_sim::sim::misc_items::MiscParts;
use abyssal_sim::sim::{EntityIndex, EntityOrder, GameId, ItemRef};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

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

const ITEMS: [&str; 6] = [
    "flashlight",
    "handheldsonar",
    "weldingtool",
    "divingmask",
    "batterycell",
    "weldingfueltank",
];

/// What the item loop and the power net know of an item: its slots
/// (component, part kind; device indices left out), its misc parts, its
/// powered components and whether it has repair state.
fn facts(sim: &Simulation, id: EntityId) -> (Vec<(usize, String)>, usize, usize, bool) {
    let world = sim.world();
    let e = world.resource::<EntityIndex>().get(id).expect("item");
    let slots = world.get::<ItemParts>(e).map_or_else(Vec::new, |p| {
        p.slots
            .iter()
            .map(|s| {
                let kind = match s.part {
                    Part::Device(_) => "Device".to_owned(),
                    Part::Logic(_) => "Logic".to_owned(),
                    other => format!("{other:?}"),
                };
                (s.component, kind)
            })
            .collect()
    });
    let misc = world.get::<MiscParts>(e).map_or(0, |p| p.0.len());
    let net = sim.power();
    let devices = net
        .item_index(id)
        .map_or(0, |i| net.items()[i].devices.len());
    let repair = world
        .get::<abyssal_sim::sim::repair::Durability>(e)
        .is_some();
    (slots, misc, devices, repair)
}

fn room(prefabs: &MapPrefabs, items: &str) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          {items}
        </Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, prefabs, SimOptions::default())
}

fn first_of(sim: &Simulation, identifier: &str) -> EntityId {
    let prefab = sim.prefab_index(identifier).expect("prefab");
    let world = sim.world();
    world
        .resource::<EntityOrder>()
        .items
        .iter()
        .find(|&&e| world.get::<ItemRef>(e).is_some_and(|r| r.prefab == prefab))
        .and_then(|&e| world.get::<GameId>(e))
        .map(|g| g.0)
        .expect("item")
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn runtime_items_get_the_parts_of_loaded_items() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let placed: String = ITEMS
        .iter()
        .enumerate()
        .map(|(n, id)| {
            format!(
                r#"<Item ID="{}" name="" identifier="{id}" rect="{},0,16,16"/>"#,
                n + 2,
                n as i32 * 40 - 300
            )
        })
        .collect();
    let loaded = room(&prefabs, &placed);
    let mut sim = room(&prefabs, "");
    let ch = sim
        .spawn_character(&characters, "Human", [0.0, -100.0])
        .expect("human");
    assert!(sim.create_character_inventory(&characters, ch, ""));
    for identifier in ITEMS {
        let spawned = sim
            .spawn_item_in_inventory(ch, identifier)
            .unwrap_or_else(|| panic!("spawn {identifier}"));
        let a = facts(&loaded, first_of(&loaded, identifier));
        let b = facts(&sim, spawned);
        eprintln!("{identifier}: {a:?}");
        assert_eq!(a, b, "{identifier}: loaded vs spawned");
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn spawned_flashlight_lights_when_held() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let mut sim = room(&prefabs, "");
    let ch = sim
        .spawn_character(&characters, "Human", [0.0, -100.0])
        .expect("human");
    assert!(sim.create_character_inventory(&characters, ch, ""));
    assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    let light = sim
        .spawn_item_in_inventory(ch, "flashlight")
        .expect("flashlight");
    sim.spawn_item_in_container(light, 0, "batterycell")
        .expect("battery");
    assert!(sim.equip_item(ch, light));
    for _ in 0..60 {
        sim.tick();
    }
    let k = prefabs
        .items
        .iter()
        .find(|p| p.identifier == "flashlight")
        .and_then(|p| {
            p.components
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case("lightcomponent"))
        })
        .expect("light component");
    let power = sim.component_power(light, k).expect("light is powered");
    eprintln!(
        "flashlight light: {power:?}, active {}",
        sim.component_active(light, k)
    );
    assert!(sim.component_active(light, k), "the light is on");
    assert!(power.voltage >= 0.5, "{power:?}");
}
