// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The install's mission prefabs (`docs/specs/missions.md` §16.2): counts,
//! classes, names and icons. Run with `ABYSSAL_GAME_DIR=<install> cargo test
//! -p abyssal-content --test missions_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use std::collections::BTreeMap;

use abyssal_content::PackageOrigin;
use abyssal_content::missions::{MissionClass, build_from_reports};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn every_shipped_mission_loads() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let resolver = CaseInsensitiveResolver::new();
    for dlc in [false, true] {
        let mut shipped: Vec<_> = discovery
            .packages
            .iter()
            .filter(|p| {
                p.origin == PackageOrigin::Vanilla || (dlc && p.origin == PackageOrigin::Dlc)
            })
            .cloned()
            .collect();
        shipped.sort_by_key(|p| !p.is_core);
        let installed = &discovery.packages;
        let reports =
            abyssal_content::load_package_files(&shipped, installed, &install.root, &resolver);
        let c = build_from_reports(&shipped, &reports, installed, &install.root, &resolver);
        let mut classes: BTreeMap<String, usize> = BTreeMap::new();
        for p in &c.prefabs {
            let class = p.class.expect("a class");
            *classes.entry(format!("{class:?}")).or_default() += 1;
        }
        eprintln!("{} prefabs (DLC {dlc}): {classes:?}", c.prefabs.len());
        eprintln!("errors {:?}\nwarnings {:?}", c.errors, c.warnings);
        assert!(c.errors.is_empty());
        for p in &c.prefabs {
            let Some(icon) = &p.presentation.icon else {
                eprintln!("no icon: {}", p.identifier);
                continue;
            };
            let file = icon.element.attr("texture").unwrap();
            assert!(
                std::path::Path::new(file).is_file(),
                "{}: {file}",
                p.identifier
            );
        }
        if !dlc {
            // 138 missions and 3 PvP ones (§2.2, §2.8).
            assert_eq!(c.prefabs.len(), 141);
            let of = |k: MissionClass| classes.get(&format!("{k:?}")).copied().unwrap_or(0);
            assert_eq!(of(MissionClass::Salvage), 15);
            assert_eq!(of(MissionClass::Monster), 28);
            assert_eq!(of(MissionClass::Cargo), 13);
            assert_eq!(of(MissionClass::AbandonedOutpost), 19);
            assert_eq!(of(MissionClass::EliminateTargets), 3);
            assert_eq!(of(MissionClass::SubmarineEncounter), 11);
            assert_eq!(of(MissionClass::Combat), 3);
        }
        let mut actions: BTreeMap<&str, usize> = BTreeMap::new();
        for a in c.prefabs.iter().flat_map(|p| p.result_actions()) {
            *actions.entry(a.name.as_str()).or_default() += 1;
        }
        eprintln!("actions run by results: {actions:?}");
    }
}
