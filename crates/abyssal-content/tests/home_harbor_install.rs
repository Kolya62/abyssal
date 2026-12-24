// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The Home & Harbor DLC's own files (`docs/specs/home-harbor/01-data-and-saves.md`
//! §8), read from the install.

use std::collections::BTreeMap;

use abyssal_content::home_harbor::modules::ModulePlan;
use abyssal_content::home_harbor::{HomeHarbor, ResearchState};
use abyssal_content::{ContentPath, PackageOrigin};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

fn install() -> GameInstall {
    GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install")
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn the_dlcs_own_files_load() {
    let install = install();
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
    let h = HomeHarbor::from_reports(&reports);
    assert_eq!(h.errors, []);

    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for r in &h.resources {
        *kinds.entry(&r.kind).or_default() += 1;
    }
    let expected = [
        ("CombinedResource", 5),
        ("FacilityResource", 40),
        ("FurnishedHullResource", 6),
        ("ItemResource", 21),
        ("LightingResource", 1),
        ("LinkedResource", 3),
        ("MissionResource", 3),
        ("NPCResource", 1),
        ("ResearchPointResource", 1),
        ("SimpleResource", 10),
        ("VariableResource", 29),
    ];
    assert_eq!(kinds.into_iter().collect::<Vec<_>>(), expected);
    assert_eq!((h.economy.len(), h.technologies.len()), (0, 34));
    assert_eq!((h.trees.len(), h.recipes.len()), (1, 13));
    assert_eq!((h.catalogs.len(), h.swappables.len()), (2, 13));

    // The names the files use for each other.
    for r in h.resources.iter().filter(|r| !r.shown_as.is_empty()) {
        assert!(h.resource(&r.shown_as).is_some(), "{}", r.identifier);
    }
    let outside: Vec<&str> = h
        .technologies
        .iter()
        .filter(|t| !h.trees[0].shows(t))
        .map(|t| t.identifier.as_str())
        .collect();
    let expected = ["clowndecoration", "huskdecoration"];
    assert_eq!(outside, expected, "those no window shows");
    for t in &h.technologies {
        for p in t.prerequisites.iter().flat_map(|p| &p.technologies) {
            assert!(h.technology(p).is_some(), "{} needs {p}", t.identifier);
        }
    }
    for row in h.trees[0].tiers.iter().flat_map(|t| &t.rows).flatten() {
        assert!(h.technology(row).is_some(), "the tree names {row}");
    }
    let needs = h.recipes.iter().map(|r| &r.technology);
    let needs = needs.chain(h.modules.iter().map(|m| &m.technology));
    let needs = needs.chain(h.catalogs.iter().map(|c| &c.technology));
    let needs = needs.chain(h.swappables.iter().map(|s| &s.technology));
    for t in needs.filter(|t| !t.is_empty()) {
        assert!(h.technology(t).is_some(), "no technology {t}");
    }
    let (research, _) = ResearchState::new(&h);
    assert_eq!(research.list.len(), 1, "one is known from the start");

    // The modules' files.
    assert_eq!(h.modules.len(), 165);
    let sold = h.modules.iter().filter(|m| m.sold).count();
    let mut openings = 0;
    for m in &h.modules {
        let path = ContentPath::new(&m.file)
            .resolve(&shipped[m.package], &install.root, &discovery.packages)
            .expect(&m.file);
        let found = resolver.resolve(&path).expect(&m.file);
        let doc = abyssal_formats::sub_file::read_submarine_file(&found.path).expect(&m.file);
        let plan = ModulePlan::read(&doc.root).expect("a hull");
        if m.sold {
            assert!(!plan.openings.is_empty(), "{} joins nothing", m.identifier);
            assert!(!m.category.is_empty(), "{}", m.identifier);
        }
        openings += plan.openings.len();
    }
    eprintln!("{sold} modules are sold; {openings} openings in all");
}
