// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Every plant of the install from seed to fruit, and dead without care
//! (`docs/specs/growables.md`). Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-sim --test gardening_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use std::time::Instant;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

fn prefabs() -> MapPrefabs {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let discovery = abyssal_content::discover(&install, None, &[]);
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

/// A room with `count` planters of a kind on the floor and a grow light
/// over each.
fn room(prefabs: &MapPrefabs, planter: &str, count: usize) -> Simulation {
    let wall = prefabs
        .structures
        .iter()
        .find(|s| s.body && s.identifier.contains("wall"))
        .map(|s| s.identifier.clone())
        .expect("a wall prefab");
    let width = 1000.max(count * 300 + 200);
    let mut items = String::new();
    for k in 0..count {
        let x = 100 + k * 300;
        let (a, b) = (10 + k * 2, 11 + k * 2);
        items += &format!(
            r#"<Item ID="{a}" name="" identifier="{planter}" rect="{x},-135,120,64"><Holdable attached="true"/></Item>
               <Item ID="{b}" name="" identifier="growlight" rect="{x},150,100,24"/>"#
        );
    }
    let xml = format!(
        r#"<Submarine name="Garden" gameversion="1.15.40.0">
          <Hull ID="1" rect="0,200,{width},400"/>
          <Structure ID="2" name="" identifier="{wall}" rect="-16,-200,{},32"/>
          {items}
        </Submarine>"#,
        width + 32
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, prefabs, SimOptions::default())
}

fn all(sim: &Simulation, kind: &str) -> Vec<EntityId> {
    let kind = sim.prefab_index(kind).expect("prefab");
    sim.item_draw_states()
        .iter()
        .filter(|i| i.prefab == kind)
        .map(|i| i.id)
        .collect()
}

/// Seconds until `f` holds, `limit` at most; `each` runs every second.
fn seconds(
    sim: &mut Simulation,
    limit: u32,
    mut each: impl FnMut(&mut Simulation),
    mut f: impl FnMut(&Simulation) -> bool,
) -> Option<u32> {
    (0..limit).find(|_| {
        each(sim);
        (0..60).for_each(|_| sim.tick());
        f(sim)
    })
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_plant_grows_from_seed_to_fruit_and_dies_without_care() {
    let prefabs = prefabs();
    let mut kinds: Vec<&abyssal_content::prefabs::ItemPrefab> = prefabs
        .items
        .iter()
        .map(|p| &**p)
        .filter(|p| p.growable.is_some())
        .collect();
    kinds.sort_by(|a, b| a.identifier.cmp(&b.identifier));
    assert!(kinds.len() >= 10, "{}", kinds.len());
    let mut problems = Vec::new();
    for kind in kinds {
        let id = kind.identifier.as_str();
        let def = kind.growable.as_ref().expect("plant");
        assert!(def.warnings.is_empty(), "{id}: {:?}", def.warnings);
        if def.products.is_empty() {
            eprintln!("{id}: bears nothing");
            continue;
        }
        // Good conditions, 50 times as fast.
        let mut sim = room(&prefabs, "largeplanter", 1);
        let (pot, lamp) = (all(&sim, "largeplanter")[0], all(&sim, "growlight")[0]);
        let seed = sim.spawn_item_in_container(pot, 0, id).expect("seed");
        sim.garden_mut().speed = 50.0;
        let p = def.props.clone();
        let sunny = p.not_enough_light > 0.0;
        let middle = |a: f32, b: f32| if b >= 1.0 { b } else { (a + b) / 2.0 };
        let water = middle(p.too_dry, p.overwater);
        let food = (p.underfertilized + p.overfertilized) / 2.0;
        let care = |s: &mut Simulation| {
            s.edit_planter(pot, |x| {
                x.set_water(water * x.def.max_water);
                x.set_fertilizer(food * x.def.fertilizer_capacity);
            });
            s.set_item_condition(lamp, if sunny { 100.0 } else { 0.0 });
        };
        let powered = |s: &mut Simulation| {
            care(s);
            power(s, lamp);
        };
        let grown = seconds(&mut sim, 600, powered, |s| {
            s.plant(seed).is_some_and(|p| p.grown || p.decayed)
        });
        let plant = sim.plant(seed).expect("plant");
        let (vines, vitality) = (plant.vines.len(), plant.vitality());
        if !plant.grown || plant.decayed || vines != p.maximum_vines as usize {
            let soil = sim.planter_soil(pot);
            problems.push(format!(
                "{id}: {grown:?} s, {vines} of {} vines, vitality {vitality}, {soil:?}",
                p.maximum_vines
            ));
            continue;
        }
        let fruit = |s: &Simulation| -> usize {
            def.products
                .iter()
                .map(|p| {
                    let k = s.prefab_index(&p.identifier).expect("a product");
                    let items = s.item_draw_states();
                    items
                        .iter()
                        .filter(|i| i.prefab == k && i.id != seed)
                        .count()
                })
                .sum()
        };
        let borne = seconds(&mut sim, 900, powered, |s| fruit(s) > 0);
        if borne.is_none() {
            problems.push(format!("{id}: no fruit"));
        }
        // Neglected it dries out and dies; damage knows no other speed.
        let mut sim = room(&prefabs, "largeplanter", 1);
        let pot = all(&sim, "largeplanter")[0];
        let seed = sim.spawn_item_in_container(pot, 0, id).expect("seed");
        sim.garden_mut().speed = 50.0;
        let dead = seconds(
            &mut sim,
            600,
            |_| (),
            |s| s.plant(seed).is_some_and(|p| p.decayed),
        );
        if dead.is_none() {
            problems.push(format!("{id}: lives without water"));
        }
        eprintln!(
            "{id}: {vines} vines after {:?} s, fruit {:?} s later (× 50); without care dead after {:?} s",
            grown.unwrap_or(0),
            borne.unwrap_or(0),
            dead.unwrap_or(0)
        );
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Makes a lamp that hangs on no grid need none.
fn power(sim: &mut Simulation, lamp: EntityId) {
    for k in 0..12 {
        if let Some(d) = sim.power_mut().device_of_mut(lamp, k) {
            d.power_consumption = 0.0;
        }
    }
}

/// What a big garden costs: `ABYSSAL_GARDEN` planters (40).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn tick_time_of_a_big_garden() {
    let prefabs = prefabs();
    let count = std::env::var("ABYSSAL_GARDEN")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40);
    let mut sim = room(&prefabs, "smallplanter", count);
    let pots = all(&sim, "smallplanter");
    for lamp in all(&sim, "growlight") {
        power(&mut sim, lamp);
    }
    let measure = |sim: &mut Simulation| {
        (0..300).for_each(|_| sim.tick());
        let mut worst = 0.0f64;
        let start = Instant::now();
        for _ in 0..1200 {
            let one = Instant::now();
            sim.tick();
            worst = worst.max(one.elapsed().as_secs_f64() * 1e3);
        }
        (start.elapsed().as_secs_f64() * 1e3 / 1200.0, worst)
    };
    let empty = measure(&mut sim);
    for &p in &pots {
        sim.spawn_item_in_container(p, 0, "creepingorangevineseed")
            .expect("seed");
    }
    let care = |s: &mut Simulation| {
        for &p in &pots {
            s.edit_planter(p, |x| {
                x.set_water(50.0);
                x.set_fertilizer(50.0);
            });
        }
    };
    sim.garden_mut().speed = 100.0;
    seconds(&mut sim, 400, care, |s| {
        pots.iter()
            .all(|p| s.planted_in(*p)[0].is_some_and(|e| s.plant(e).is_some_and(|p| p.grown)))
    });
    sim.garden_mut().speed = 1.0;
    let sown = pots.iter().filter(|p| sim.planted_in(**p)[0].is_some());
    assert_eq!(sown.count(), count);
    let vines: usize = sim.plants().iter().map(|p| p.plant.vines.len()).sum();
    let full = measure(&mut sim);
    assert_eq!(vines, count * 24);
    eprintln!("{count} planters: empty {empty:.3?} ms (mean, worst); {vines} vines: {full:.3?} ms");
    assert!(full.0 < empty.0 + 1.0, "{empty:?} -> {full:?}");
}
