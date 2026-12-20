// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Repair tools on the install (`repair-tool.md` §19): every vanilla
//! `<RepairTool>` loads without errors and with the §3.1 values. Ignored by
//! default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test repair_tools_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::repair_tool::{RepairToolDefs, UsableIn};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

fn prefabs(install: &GameInstall) -> MapPrefabs {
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

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_repair_tools_load_with_the_spec_values() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = prefabs(&install);
    let mut count = 0;
    for p in &prefabs.items {
        let defs = RepairToolDefs::parse(p);
        assert!(
            defs.errors.is_empty(),
            "{}: {:?}",
            p.identifier,
            defs.errors
        );
        count += defs.tools.len();
    }
    eprintln!("repair tool components: {count}");
    let tools = |id: &str| {
        let p = prefabs
            .items
            .iter()
            .find(|p| p.identifier.eq_ignore_ascii_case(id))
            .unwrap_or_else(|| panic!("{id}"));
        RepairToolDefs::parse(p)
    };
    let w = tools("weldingtool");
    let t = &w.tools[0];
    assert_eq!(
        (t.range, t.barrel_pos, t.structure_fix_amount),
        (150.0, [35.0, 12.0], 2.0)
    );
    assert_eq!((t.level_wall_fix_amount, t.target_force), (-0.425, 10.0));
    assert!(t.repair_multiple && !t.repair_through_walls && !t.repair_through_holes);
    assert!(t.is_fixable("anything") && t.is_non_fixable("thalamus", &[]));
    assert!(t.light.is_some());
    assert_eq!(w.quality_stat("repairtoolstructurerepairmultiplier"), 0.1);
    let c = tools("plasmacutter");
    let t = &c.tools[0];
    assert_eq!(
        (t.structure_fix_amount, t.max_overlapping_wall_dist),
        (-0.5, 0.0)
    );
    assert!(t.repair_through_holes);
    let e = tools("extinguisher");
    assert_eq!(e.tools.len(), 2);
    assert_eq!(e.tools[0].extinguish_amount, 60.0);
    assert!(!e.tools[0].hit_items && e.tools[0].ignore_characters);
    assert!(!e.tools[1].ignore_characters);
    let f = tools("flamer");
    assert_eq!(f.tools[0].usable_in, UsableIn::Air);
    assert!(!f.tools[0].repair_multiple_walls);
    assert_eq!(f.tools[0].fire_probability, 0.1);
}
