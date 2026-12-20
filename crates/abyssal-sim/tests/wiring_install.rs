// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Humpback's wiring on the install (`docs/specs/wiring.md` §15,
//! `docs/specs/circuit-box.md` §13.1). Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-sim --test
//! wiring_install -- --ignored`.

#![allow(clippy::print_stderr)]

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
use abyssal_sim::sim::wiring::circuit_box::End;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};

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

/// Every connection panel of Humpback holds the links of the `.sub` (wire
/// ids and ends, by connection index), hanging wires included; the
/// circuit box 296 loads its components, wires, labels and overrides.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_wiring_matches_the_sub() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = vanilla_prefabs(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let (panels, _) = sim.wiring_save();
    let mut checked = 0;
    let mut links = 0;
    for item in doc.root.children.iter().filter(|c| c.is("item")) {
        let Some(panel) = item.children.iter().find(|c| c.is("connectionpanel")) else {
            continue;
        };
        let id = EntityId(item.attr("id").and_then(|v| v.parse().ok()).expect("id"));
        let saved = panels
            .iter()
            .find(|p| p.item == id)
            .unwrap_or_else(|| panic!("item {} has no panel", id.0));
        let conns: Vec<_> = panel
            .children
            .iter()
            .filter(|c| c.is("input") || c.is("output"))
            .collect();
        for (k, c) in conns.iter().enumerate() {
            let mut expected: Vec<(EntityId, u8)> = c
                .children_named("link")
                .map(|l| {
                    (
                        EntityId(l.attr("w").and_then(|v| v.parse().ok()).expect("w")),
                        l.attr("i").and_then(|v| v.parse().ok()).expect("i"),
                    )
                })
                .collect();
            expected.sort_by_key(|(w, _)| w.0);
            links += expected.len();
            let got = &saved.connections.get(k).expect("connection").links;
            assert_eq!(got, &expected, "item {} connection {k}", id.0);
        }
        let hanging: Vec<EntityId> = panel
            .attr("disconnectedwires")
            .map(|v| {
                v.split(',')
                    .filter_map(|x| x.trim().parse().ok())
                    .map(EntityId)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(saved.disconnected, hanging, "item {} hanging wires", id.0);
        // The panel interface lists the same wires.
        let view = sim.panel_view(id).expect("panel view");
        for (k, c) in view.connections.iter().enumerate() {
            assert_eq!(c.wires.len(), saved.connections[k].links.len());
        }
        checked += 1;
    }
    eprintln!("{checked} panels, {links} links");
    assert!(
        checked > 150 && links > 250,
        "{checked} panels, {links} links"
    );

    // The circuit box (circuit-box.md §13.1).
    let bx = sim.circuit_box(EntityId(296)).expect("circuit box 296");
    let item = doc
        .root
        .children
        .iter()
        .find(|c| c.attr("id") == Some("296"))
        .expect("item 296");
    let el = item
        .children
        .iter()
        .find(|c| c.is("circuitbox"))
        .expect("element");
    let count = |n: &str| el.children.iter().filter(|c| c.is(n)).count();
    assert_eq!(bx.components.len(), count("component"));
    assert_eq!(bx.components.len(), 14);
    assert_eq!(bx.wires.len(), count("wire"));
    assert_eq!(bx.labels.len(), count("label"));
    assert_eq!(bx.components[5].item, EntityId(302));
    let w6 = bx.wires.iter().find(|w| w.id == 6).expect("wire 6");
    assert_eq!(w6.backing, Some(EntityId(310)));
    assert_eq!(
        w6.to,
        End::Component {
            id: 5,
            name: "signal_in1".into()
        }
    );
    // End 1 = the "to" side: the adder's signal_in1 (connection 0).
    assert_eq!(
        sim.wire_end_items(EntityId(310))[1],
        Some((EntityId(302), 0))
    );
    // Overrides reach the box's panel (TERMINAL_IN in the interface).
    let view = sim.panel_view(EntityId(296)).expect("box panel");
    let in0 = view
        .connections
        .iter()
        .find(|c| c.name == "signal_in0")
        .expect("signal_in0");
    assert_eq!(in0.label_override.as_deref(), Some("terminal_in"));
    assert_eq!(in0.order, -1);
    // The save element reproduces the loaded one's structure.
    let saved = sim.circuit_box_element(EntityId(296)).expect("save");
    assert_eq!(
        saved
            .children
            .iter()
            .filter(|c| c.name == "Component")
            .count(),
        14
    );
    let c5 = saved
        .children
        .iter()
        .find(|c| c.name == "Component" && c.attr("id") == Some("5"))
        .expect("component 5");
    assert_eq!(c5.attr("backingitemid"), Some("5,0"));
    let in_node = saved
        .children
        .iter()
        .find(|c| c.name == "InputNode")
        .expect("input node");
    assert_eq!(in_node.attr("pos"), Some("-626.6631,-42.155884"));
}

fn shipped(
    install: &GameInstall,
) -> (
    Vec<abyssal_content::ContentPackage>,
    abyssal_content::Discovery,
) {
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
    (shipped, discovery)
}

fn content(install: &GameInstall) -> (MapPrefabs, CharacterPrefabs) {
    let (shipped, discovery) = shipped(install);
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

/// `wiring.md` §4: a human with an equipped screwdriver next to Humpback's
/// junction box 368 presses Use: the panel opens and stays open.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_junction_box_panel_opens() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters): (MapPrefabs, CharacterPrefabs) = content(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let o = sim
        .physics()
        .submarine_world_position(0)
        .unwrap_or([0.0; 2]);
    let (r, _) = sim.item_interaction_rects(EntityId(368)).expect("jbox");
    let centre = [r[0] + r[2] / 2.0, r[1] - r[3] / 2.0];
    let ch = sim
        .spawn_character(&characters, "Human", [centre[0] + 135.0, centre[1] + 20.0])
        .expect("human");
    assert!(sim.create_character_inventory(&characters, ch, ""));
    assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    sim.set_controlled(Some(ch));
    let s = sim
        .spawn_item_in_inventory(ch, "screwdriver")
        .expect("screwdriver");
    if !sim.inventories().expect("inv").held_items(ch).contains(&s) {
        assert!(sim.equip_item(ch, s));
    }
    for _ in 0..60 {
        sim.tick();
    }
    let _ = o;
    for _ in 0..4 {
        sim.set_character_cursor(ch, Some(centre));
        sim.tick();
    }
    sim.set_character_cursor(ch, Some(centre));
    sim.set_interaction_input(
        ch,
        InteractionInput {
            use_key: KeyState {
                held: true,
                hit: true,
            },
            ..InteractionInput::default()
        },
    );
    sim.tick();
    // The key stays held for another tick (a real key press).
    sim.set_interaction_input(
        ch,
        InteractionInput {
            use_key: KeyState {
                held: true,
                hit: false,
            },
            ..InteractionInput::default()
        },
    );
    sim.tick();
    sim.set_interaction_input(ch, InteractionInput::default());
    eprintln!(
        "after use: {:?}",
        sim.interaction(ch).map(|v| (v.selected, v.secondary))
    );
    for _ in 0..10 {
        sim.tick();
    }
    eprintln!(
        "later: {:?}",
        sim.interaction(ch).map(|v| (v.selected, v.secondary))
    );
    assert_eq!(sim.panel_in_use(ch), Some(EntityId(368)));
}
