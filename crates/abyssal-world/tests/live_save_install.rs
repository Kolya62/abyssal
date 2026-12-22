// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine written from the running round (`submarine-format.md`
//! §4.9 steps 3b, 3c), on the install's own submarines: one nothing
//! happened to keeps its text, and what happened comes back after loading.
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test
//! live_save_install -- --ignored --nocapture`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use abyssal_core::collections::HashMap;
use std::path::PathBuf;

use abyssal_formats::save::archive::SubEntry;
use abyssal_formats::save::write::gzip;
use abyssal_platform::GameInstall;
use abyssal_sim::sim::live_save::LiveComponent;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_world::campaign::capture::{ItemIndex, regenerate_sub};
use abyssal_world::campaign::live::Live;
use abyssal_world::round::RoundContent;
use abyssal_xml::{Document, Element};

#[path = "install/mod.rs"]
mod install;

struct Loaded {
    world: World,
    sim: Simulation,
    entry: SubEntry,
}

fn load(content: &RoundContent, text: &[u8], name: &str) -> Loaded {
    let doc = Document::parse(std::str::from_utf8(text).unwrap()).unwrap();
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &content.prefabs, [0.0; 2])
        .unwrap();
    let sim = Simulation::new(&world, &content.prefabs, SimOptions::default());
    Loaded {
        world,
        sim,
        entry: SubEntry {
            name: name.to_owned(),
            entry_name: format!("{name}.sub"),
            data: gzip(text),
        },
    }
}

fn write(content: &RoundContent, l: &Loaded) -> Vec<u8> {
    let items = ItemIndex::new(l.sim.item_saves());
    let tags = |id: &str| {
        content
            .prefabs
            .item(id)
            .and_then(|i| content.prefabs.items.get(i))
            .map(|p| p.tags.clone())
            .unwrap_or_default()
    };
    let live = Live::new(&l.sim, &content.prefabs);
    let made = regenerate_sub(
        &l.entry,
        &l.world.submarines,
        0,
        &items,
        &HashMap::default(),
        Some(&content.prefabs),
        &tags,
        &mut |mut doc| live.write(&mut doc),
    )
    .unwrap();
    abyssal_formats::save::inflate(&made.entry.data).unwrap()
}

/// The text of a submarine of the install, written once by our writer (so
/// that only the live state can differ later).
fn source(content: &RoundContent, name: &str) -> Vec<u8> {
    let install = GameInstall::discover(None).unwrap();
    let path: PathBuf = install.root.join(format!("Content/Submarines/{name}.sub"));
    let text = abyssal_formats::save::inflate(&std::fs::read(path).unwrap()).unwrap();
    write(content, &load(content, &text, name))
}

fn differences(a: &Element, b: &Element, path: &str, out: &mut Vec<String>) {
    for (k, v) in &b.attributes {
        if a.attr(k) != Some(v) {
            out.push(format!("{path} {k}: {:?} -> {v:?}", a.attr(k)));
        }
    }
    if a.children.len() != b.children.len() {
        out.push(format!(
            "{path}: {} -> {} children",
            a.children.len(),
            b.children.len()
        ));
        return;
    }
    for (x, y) in a.children.iter().zip(&b.children) {
        let id = y.attr("ID").or_else(|| y.attr("identifier")).unwrap_or("");
        differences(x, y, &format!("{path}/{}{id}", y.name), out);
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn an_untouched_submarine_keeps_its_text() {
    let content = install::content();
    for name in ["Humpback", "Dugong", "Azimuth", "Remora"] {
        let install = GameInstall::discover(None).unwrap();
        let path = install.root.join(format!("Content/Submarines/{name}.sub"));
        let original = abyssal_formats::save::inflate(&std::fs::read(path).unwrap()).unwrap();
        let parse = |t: &[u8]| {
            Document::parse(std::str::from_utf8(t).unwrap())
                .unwrap()
                .root
        };
        // Against the original's file: only what loading itself changes.
        let first = write(&content, &load(&content, &original, name));
        let mut out = Vec::new();
        differences(&parse(&original), &parse(&first), "", &mut out);
        eprintln!("{name}: {} differences from the file", out.len());
        for d in out.iter().take(25) {
            eprintln!("  {d}");
        }
        // Written again: nothing left to change.
        let second = write(&content, &load(&content, &first, name));
        let mut out = Vec::new();
        differences(&parse(&first), &parse(&second), "", &mut out);
        assert!(out.is_empty(), "{name}: {:#?}", &out[..out.len().min(20)]);
    }
}

/// Components of one kind over all items: (item, component, attribute) →
/// value.
fn states(sim: &Simulation) -> Vec<(EntityId, LiveComponent)> {
    sim.item_draw_states()
        .iter()
        .flat_map(|i| sim.live_components(i.id).into_iter().map(|c| (i.id, c)))
        .collect()
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn what_happened_comes_back_after_loading() {
    let content = install::content();
    let text = source(&content, "Humpback");
    let mut l = load(&content, &text, "Humpback");
    // Half a minute with the reactor running, the doors open, a leak and a
    // stain.
    assert_eq!(l.sim.power_up_reactors(), 1);
    assert!(l.sim.set_all_doors(true) > 5);
    let walls: Vec<EntityId> = l.world.submarines[0]
        .entities
        .iter()
        .map(|e| e.id)
        .filter(|id| l.sim.wall(*id).is_some_and(|w| w.has_body && !w.platform))
        .collect();
    let wall = walls[walls.len() / 2];
    assert!(l.sim.damage_wall_section(wall, 0, 60.0, None));
    let hull = l.sim.snapshot().hulls[3].id;
    let rect = l.world.submarines[0].entity(hull).unwrap().rect;
    let c = rect.center();
    assert!(l.sim.add_decal_at("blood", [c[0], c[1]], 0.7, None));
    for _ in 0..1800 {
        l.sim.tick();
    }
    let after = write(&content, &l);
    let again = load(&content, &after, "Humpback");
    // Walls.
    let damage = l.sim.live_wall(wall).unwrap();
    assert!(!damage.is_empty(), "the wall took damage");
    assert_eq!(again.sim.live_wall(wall).unwrap(), damage);
    // Hulls.
    for h in l.sim.snapshot().hulls {
        let (a, b) = (
            l.sim.live_hull(h.id).unwrap(),
            again.sim.live_hull(h.id).unwrap(),
        );
        assert!((a.water - b.water).abs() < 1.5, "{:?}: {a:?} {b:?}", h.id);
        assert!((a.oxygen - b.oxygen).abs() < 1.5, "{:?}: {a:?} {b:?}", h.id);
        assert_eq!(a.decals.len(), b.decals.len(), "{:?}", h.id);
    }
    assert_eq!(again.sim.live_hull(hull).unwrap().decals.len(), 1);
    // Components.
    let (a, b) = (states(&l.sim), states(&again.sim));
    assert_eq!(a.len(), b.len());
    let mut wrong = Vec::new();
    let mut changed = 0;
    let before = load(&content, &text, "Humpback");
    for (((id, x), (_, y)), (_, z)) in a.iter().zip(&b).zip(&states(&before.sim)) {
        for (p, q) in x.attributes.iter().zip(&y.attributes) {
            let f = |t: &str| t.parse::<f32>().ok();
            let same = p.value == q.value
                || f(&p.value)
                    .zip(f(&q.value))
                    .is_some_and(|(m, n)| (m - n).abs() <= 1e-2 * m.abs().max(1.0));
            if !same {
                wrong.push(format!(
                    "{id:?} {} {}: {} came back as {}",
                    x.name, p.name, p.value, q.value
                ));
            }
        }
        if x.attributes != z.attributes {
            changed += 1;
        }
    }
    eprintln!("{changed} components changed in the round");
    assert!(changed > 15);
    assert!(wrong.is_empty(), "{wrong:#?}");
    // The reactor runs on.
    let on = b.iter().any(|(_, c)| {
        c.name.eq_ignore_ascii_case("reactor")
            && c.attributes
                .iter()
                .any(|a| a.name == "PowerOn" && a.value == "True")
    });
    assert!(on);
    // The wires are where they were.
    assert_eq!(l.sim.wiring_save().0, again.sim.wiring_save().0);
}

/// Rewiring: a wire taken off one end is still off after loading.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn rewiring_comes_back_after_loading() {
    let content = install::content();
    let text = source(&content, "Dugong");
    let mut l = load(&content, &text, "Dugong");
    let (panels, _) = l.sim.wiring_save();
    let (item, wire) = panels
        .iter()
        .find_map(|p| {
            let link = p.connections.iter().find_map(|c| c.links.first())?;
            Some((p.item, link.0))
        })
        .unwrap();
    l.sim.disconnect_wire_from(wire, item);
    let changed = l.sim.wiring_save().0;
    assert_ne!(panels, changed);
    let after = write(&content, &l);
    let again = load(&content, &after, "Dugong");
    assert_eq!(again.sim.wiring_save().0, changed);
}
