// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests against the user's real game install. Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-content -- --ignored`.

use abyssal_platform::{CaseInsensitiveResolver, GameInstall, OriginalUserData};

fn install() -> GameInstall {
    GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install")
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_vanilla_and_dlc_file_loads_without_errors() {
    let install = install();
    let discovery = abyssal_content::discover(&install, OriginalUserData::locate().as_ref(), &[]);
    assert!(
        discovery.problems.is_empty(),
        "unreadable packages: {:?}",
        discovery.problems
    );
    assert_eq!(
        discovery.core_packages().count(),
        1,
        "exactly one core package"
    );

    let shipped: Vec<_> = discovery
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
    for pkg in &shipped {
        assert!(
            pkg.fatal_errors.is_empty(),
            "{}: {:?}",
            pkg.name,
            pkg.fatal_errors
        );
    }
    let reports = abyssal_content::load_package_files(
        &shipped,
        &discovery.packages,
        &install.root,
        &CaseInsensitiveResolver::new(),
    );
    let errors: Vec<String> = reports
        .iter()
        .flat_map(|r| &r.files)
        .filter_map(|(entry, result)| match result {
            Err(e) => Some(format!("{}: {e}", entry.path.raw())),
            Ok(file) => file
                .xml_error
                .as_ref()
                .map(|e| format!("{}: {e}", entry.path.raw())),
        })
        .collect();
    assert!(errors.is_empty(), "load errors: {errors:#?}");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_targets_the_supported_version() {
    let install = install();
    let discovery = abyssal_content::discover(&install, None, &[]);
    let vanilla = discovery.core_packages().next().expect("vanilla package");
    assert!(vanilla.game_version.is_some_and(|v| v.is_supported()));
}

/// Every mod in `ABYSSAL_TEST_MODS_DIR` (one mod per subfolder, e.g. a
/// steamcmd `workshop/content/602960` folder) that has an `expectedhash` must
/// hash to exactly that value. This verifies the hash algorithm end to end.
#[test]
#[ignore = "needs the game install and ABYSSAL_TEST_MODS_DIR"]
fn mods_hash_to_their_expected_hash() {
    let mods_dir = std::env::var_os("ABYSSAL_TEST_MODS_DIR")
        .map(std::path::PathBuf::from)
        .expect("set ABYSSAL_TEST_MODS_DIR to a folder of mods");
    let install = install();
    let discovery = abyssal_content::discover(&install, None, std::slice::from_ref(&mods_dir));
    let mods: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| p.manifest.starts_with(&mods_dir) && p.expected_hash.is_some())
        .cloned()
        .collect();
    assert!(
        !mods.is_empty(),
        "no mod with expectedhash in {}",
        mods_dir.display()
    );
    let reports = abyssal_content::load_package_files(
        &mods,
        &discovery.packages,
        &install.root,
        &CaseInsensitiveResolver::new(),
    );
    for (pkg, report) in mods.iter().zip(&reports) {
        assert_eq!(
            report.expected_hash_ok(pkg),
            Some(true),
            "{}: computed {}, expected {:?}",
            pkg.name,
            report.hash,
            pkg.expected_hash
        );
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn map_prefabs_load_without_errors() {
    let install = install();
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
    // Core first (priority 0).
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
    assert!(prefabs.errors.is_empty(), "{:#?}", prefabs.errors);
    // map-entity-prefabs.md §7: 1,649 distinct base items; two of the 23
    // DLC overrides (`adminterminal`, `descendantmonitor1`) have no base and
    // add new prefabs. 1,521 structures.
    assert_eq!(prefabs.items.len(), 1_651);
    assert_eq!(prefabs.structures.len(), 1_521);
    let missing: Vec<_> = prefabs
        .structures
        .iter()
        .filter_map(|s| {
            s.sprite
                .as_ref()
                .filter(|sp| sp.texture.is_none())
                .map(|sp| (&s.identifier, &sp.texture_raw))
        })
        .chain(prefabs.items.iter().filter_map(|i| {
            i.sprite
                .as_ref()
                .filter(|sp| sp.texture.is_none())
                .map(|sp| (&i.identifier, &sp.texture_raw))
        }))
        .collect();
    assert!(missing.is_empty(), "{missing:#?}");
}
