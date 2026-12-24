// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The DLC's own resources through a hundred world steps
//! (`docs/specs/home-harbor/02-resources.md`), read from the install.

use abyssal_content::PackageOrigin;
use abyssal_content::home_harbor::{HomeHarbor, ItemCatalog};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_world::home_harbor::{Generator, Place, Population, Stock};

/// The DLC's data with every item, and the generators of its items: the
/// component's name, the item and the element.
fn data() -> (HomeHarbor, Vec<(String, String, abyssal_xml::Element)>) {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| matches!(p.origin, PackageOrigin::Vanilla | PackageOrigin::Dlc))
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
    let mut d = HomeHarbor::from_reports(&reports);
    let items = prefabs.items.iter();
    d.items = ItemCatalog::new(items.map(|i| (i.identifier.as_str(), i.tags.as_slice())));
    let mut generators = Vec::new();
    for item in &prefabs.items {
        for c in &item.components {
            if let Some(g) = c.element.child("resourcegenerator") {
                generators.push((c.name.clone(), item.identifier.clone(), g.clone()));
            }
        }
    }
    (d, generators)
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn outposts_live_through_a_hundred_steps() {
    let (d, _) = data();
    assert_eq!(d.errors, []);
    for (location_type, player_owned) in [
        ("PlayerOutpost", true),
        ("Outpost", false),
        ("City", false),
        ("Military", false),
        ("Mine", false),
        ("Research", false),
    ] {
        let mut p = Place {
            index: 0,
            location_type: location_type.to_owned(),
            biome: "coldcaverns".to_owned(),
            faction: (!player_owned).then(|| "coalition".to_owned()),
            player_owned,
            population: Population {
                base: 14,
                initial: 12,
                killed: 0,
            },
            // Nobody has been there: the data's stand-ins count.
            facilities: None,
            missions: Default::default(),
        };
        let mut s = Stock::new(&d, &mut p, "locationname.a", [100.25, -40.5]);
        let mut rng = abyssal_core::random::MtRandom::from_u32(7);
        let mut chance = move || rng.next_range(0, 1000) as f32 / 1000.0;
        let mut sent = 0;
        for step in 1..=100 {
            s.world_step(&d, &mut p, step, &mut chance, &mut |_, _, _, _| {
                sent += 1;
            });
            s.collect_tax(&d, &p, step);
            for r in &d.resources {
                let amount = s.amount(&d, &p, &r.identifier);
                assert!(
                    amount.is_finite() && (amount >= 0.0 || amount == -1.0),
                    "{location_type}, step {step}: {} = {amount}",
                    r.identifier
                );
            }
        }
        let mut errors = Vec::new();
        let back = Stock::load(&d, &p, &s.save(&d), &mut errors);
        assert_eq!(errors.len(), 0);
        let mut shown = Vec::new();
        for r in d.resources.iter().filter(|r| s.has(&d, &r.identifier)) {
            let items = r.kind == "ItemResource" || r.kind == "CombinedResource";
            if r.kind == "SimpleResource" && !items {
                let [a, b] = [&s, &back].map(|s| s.amount(&d, &p, &r.identifier));
                assert_eq!(a, b, "{}", r.identifier);
            }
            if r.shown {
                let amount = s.amount(&d, &p, &r.identifier);
                shown.push(format!("{} {amount:.1}", r.identifier));
            }
        }
        eprintln!(
            "{location_type}: {}; {sent} missions tried, {} lines in the log",
            shown.join(", "),
            s.log.steps().iter().map(|l| l.1.len()).sum::<usize>()
        );
    }
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn every_generator_of_the_dlc_works() {
    let (d, generators) = data();
    assert!(generators.len() >= 20, "{}", generators.len());
    let mut p = Place {
        index: 0,
        location_type: "PlayerOutpost".to_owned(),
        biome: "coldcaverns".to_owned(),
        faction: None,
        player_owned: true,
        population: Population {
            base: 20,
            initial: 12,
            killed: 0,
        },
        facilities: None,
        missions: Default::default(),
    };
    let mut s = Stock::new(&d, &mut p, "locationname.a", [100.25, -40.5]);
    let mut hashes = Vec::new();
    let mut all = Vec::new();
    for (component, item, element) in &generators {
        let mut errors = Vec::new();
        let mut g = Generator::load(element, &|_| None, &mut errors);
        assert_eq!(errors, [""; 0], "{component} of {item}");
        g.active = true;
        g.skill_level = 60.0;
        for product in &g.def.products {
            let known = d.resource(&product.resource).is_some();
            assert!(known, "{item} makes {}", product.resource);
            for (name, _) in &product.items {
                assert!(!d.items.named(name).is_empty(), "{item} makes {name}");
            }
        }
        for r in &g.def.recipes {
            hashes.push(r.hash);
            for i in r.uses.iter().chain(&r.makes) {
                assert!(!d.items.named(&i.item).is_empty(), "{item}: {}", i.item);
            }
        }
        all.push((item, g));
    }
    let recipes = hashes.len();
    hashes.sort_unstable();
    hashes.dedup();
    assert_eq!(
        hashes.len(),
        recipes,
        "every recipe has a number of its own"
    );
    let mut points = 0;
    for step in 1..=20 {
        let mut less = Default::default();
        for (_, g) in &mut all {
            points += g.step(&d, &mut s, &mut p, &mut less, step);
        }
        s.world_step(&d, &mut p, step, &mut || 0.5, &mut |_, _, _, _| {});
    }
    assert!(points > 0);
    let food: Vec<String> = s
        .items(&d, "food")
        .chain(s.items(&d, "preparedfood"))
        .map(|(item, n)| format!("{item} {n:.0}"))
        .collect();
    eprintln!(
        "{} generators, {recipes} recipes; after 20 steps {points} research points; {}",
        all.len(),
        food.join(", ")
    );
    for r in d.resources.iter().filter(|r| r.kind == "ItemResource") {
        let n: f32 = s.items(&d, &r.identifier).map(|x| x.1).sum();
        assert!(n.is_finite() && n >= 0.0);
        eprint!("{} {n:.1}; ", r.identifier);
    }
    eprintln!();
}
