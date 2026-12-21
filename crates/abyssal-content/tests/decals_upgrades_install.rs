// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Vanilla decal prefabs and upgrade modules from the user's install
//! (`decals.md` §3.5, §17 item 11; `upgrades.md` §3.3, §4.5, §18 item 7).
//! Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-content -- --ignored`.

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::upgrades::SubClass;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

type Loaded = (
    GameInstall,
    Vec<abyssal_content::ContentPackage>,
    Vec<abyssal_content::ContentPackage>,
    Vec<abyssal_content::PackageLoadReport>,
    CaseInsensitiveResolver,
);

fn loaded() -> Loaded {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| p.origin == abyssal_content::PackageOrigin::Vanilla)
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
    (install, shipped, discovery.packages, reports, resolver)
}

fn vanilla() -> MapPrefabs {
    let (install, shipped, all, reports, resolver) = loaded();
    abyssal_content::prefabs::build_from_reports(&shipped, &reports, &all, &install.root, &resolver)
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_decal_prefabs() {
    let prefabs = vanilla();
    let d = &prefabs.decals;
    assert!(d.errors.is_empty(), "{:?}", d.errors);
    assert!(d.warnings.is_empty(), "{:?}", d.warnings);
    assert_eq!(d.grime_count(), 16);
    // §3.5: identifier, colour, lifetime, fade-in, fade-out, scale range,
    // sprite count.
    type Row = (&'static str, [u8; 4], f32, f32, f32, f32, f32, usize);
    let table: [Row; 13] = [
        ("blood", [102, 0, 0, 255], 6000.0, 0.0, 20.0, 1.0, 1.5, 3),
        ("blackblood", [0, 0, 0, 255], 6000.0, 0.0, 20.0, 1.0, 1.5, 3),
        ("explosion", [255; 4], 1_000_000.0, 0.0, 20.0, 0.9, 1.1, 1),
        ("burnt", [255; 4], 1_000_000.0, 30.0, 30.0, 0.9, 1.1, 1),
        (
            "fruitsplatter1",
            [128, 63, 0, 255],
            6000.0,
            0.0,
            30.0,
            1.0,
            1.0,
            2,
        ),
        (
            "fruitsplatter_red",
            [128, 0, 0, 230],
            6000.0,
            0.0,
            30.0,
            1.0,
            1.0,
            2,
        ),
        (
            "fruitsplatter_green",
            [0, 255, 0, 230],
            6000.0,
            0.0,
            30.0,
            1.0,
            1.0,
            2,
        ),
        (
            "fruitsplatter_blue",
            [0, 0, 128, 230],
            6000.0,
            0.0,
            30.0,
            1.0,
            1.0,
            2,
        ),
        (
            "fruitsplatter_black",
            [0, 0, 0, 230],
            6000.0,
            0.0,
            30.0,
            1.0,
            1.0,
            2,
        ),
        (
            "fruitsplatter_white",
            [128, 128, 128, 230],
            6000.0,
            0.0,
            30.0,
            1.0,
            1.0,
            2,
        ),
        (
            "fruitsplatter_brown",
            [42, 29, 20, 230],
            6000.0,
            0.0,
            30.0,
            1.0,
            1.0,
            2,
        ),
        (
            "vomitsplatter",
            [255, 255, 255, 200],
            6000.0,
            0.05,
            30.0,
            0.9,
            1.2,
            1,
        ),
        (
            "oilyspatter",
            [215, 161, 3, 255],
            1_000_000.0,
            0.25,
            30.0,
            0.4,
            0.6,
            1,
        ),
    ];
    assert_eq!(d.prefabs.len(), table.len());
    for (id, color, lifetime, fade_in, fade_out, min, max, sprites) in table {
        let p = d.get(id).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(p.color, color, "{id}");
        assert_eq!(
            (p.lifetime, p.fade_in, p.fade_out),
            (lifetime, fade_in, fade_out),
            "{id}"
        );
        assert_eq!((p.min_scale, p.max_scale), (min, max), "{id}");
        assert_eq!(p.sprites.len(), sprites, "{id}");
        for s in &p.sprites {
            assert!(s.texture.is_some(), "{id}: {}", s.texture_raw);
            assert!(!s.uses_whole_texture(), "{id}");
        }
    }
    let blood = d.get("blood").expect("blood");
    assert_eq!(blood.sprites[1].source, [256.0, 254.0, 128.0, 128.0]);
    assert_eq!(
        d.get("vomitsplatter").map(|p| p.sprites[0].source),
        Some([16.0, 16.0, 96.0, 96.0])
    );
    // Every character's blood decal exists (§3.5: `blood` 28×,
    // `blackblood` 12×, empty 9× → the default `blood`).
    let (install, shipped, all, reports, resolver) = loaded();
    let characters = abyssal_content::characters::build_from_reports(
        &shipped,
        &reports,
        &all,
        &install.root,
        &resolver,
    );
    assert!(!characters.species.is_empty());
    for c in &characters.species {
        let id = &c.params.blood_decal;
        assert!(
            id.is_empty() || d.get(id).is_some(),
            "{}: {id}",
            c.identifier
        );
    }
    assert!(
        characters
            .species
            .iter()
            .any(|c| c.params.blood_decal.eq_ignore_ascii_case("blackblood"))
    );
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_upgrade_modules() {
    let prefabs = vanilla();
    let u = &prefabs.upgrades;
    assert!(u.errors.is_empty(), "{:?}", u.errors);
    assert!(u.warnings.is_empty(), "{:?}", u.warnings);
    assert_eq!(u.categories.len(), 15);
    assert_eq!(u.modules.len(), 18);
    // §3.3.
    let walls = u.category("walls").expect("walls");
    assert!(walls.wall && !walls.show_in_customize_tab);
    let electrical = u.category("electricaldevices").expect("electrical");
    assert_eq!(electrical.name_key(), "electricalrepairsheader");
    assert_eq!(electrical.items.len(), 7);
    assert!(
        u.category("weapons")
            .is_some_and(|c| c.show_in_customize_tab)
    );
    assert!(
        u.category("swappablemechanicaldevices")
            .is_some_and(|c| c.show_in_customize_tab)
    );
    // §4.5: max levels per tier and class.
    use SubClass::*;
    type Row = (&'static str, [i32; 3], i32, i32, i32);
    // (module, tier 1/2/3 with class Undefined, attack, scout, transport
    // at tier 1)
    let table: [Row; 18] = [
        ("increasewallhealth", [2, 4, 6], 2, 2, 2),
        ("increasefabricationspeed", [1, 2, 3], 1, 1, 2),
        ("decreasedeconstructiontime", [1, 2, 3], 1, 1, 2),
        ("turretdecreasepowerconsumption", [1, 2, 3], 2, 1, 1),
        ("turretincreaserotationlowskill", [1, 2, 3], 2, 1, 1),
        ("turretincreaseoffsetonselected", [1, 2, 3], 2, 2, 1),
        ("increasereactoroutput", [1, 2, 3], 1, 1, 1),
        ("decreasefuelconsumption", [1, 2, 3], 1, 1, 2),
        ("increasemaxpumpflow", [1, 2, 3], 1, 1, 1),
        ("increaseenginemaxforce", [1, 2, 3], 1, 2, 1),
        ("increasebatterycapacity", [1, 2, 3], 1, 1, 1),
        ("increasesupercapacitorcapacity", [1, 2, 3], 1, 1, 1),
        ("increasebatteryrechargespeed", [1, 2, 3], 1, 1, 1),
        ("increasesupercapacitorrechargespeed", [1, 2, 3], 1, 1, 1),
        ("increaseovervoltageresistance", [1, 2, 3], 1, 1, 1),
        ("decreasedeteriorationspeed", [1, 2, 3], 1, 1, 1),
        ("decreaselowskillfixduration", [1, 2, 3], 1, 1, 1),
        ("enablemineralscanner", [0, 0, 0], 0, 1, 1),
    ];
    for (id, tiers, attack, scout, transport) in table {
        let m = u.module(id).unwrap_or_else(|| panic!("{id}"));
        for (t, want) in tiers.iter().enumerate() {
            assert_eq!(
                m.max_level_for(t as i32 + 1, Undefined, 0, 0),
                *want,
                "{id} tier {}",
                t + 1
            );
        }
        assert_eq!(m.max_level_for(1, Attack, 0, 0), attack, "{id} attack");
        assert_eq!(m.max_level_for(1, Scout, 0, 0), scout, "{id} scout");
        assert_eq!(
            m.max_level_for(1, Transport, 0, 0),
            transport,
            "{id} transport"
        );
        assert!(m.price.is_some(), "{id}");
        assert!(m.decorative_sprites.is_empty(), "{id}");
        assert!(!m.targets.is_empty(), "{id}");
    }
    let wall = u.module("increasewallhealth").expect("wall");
    assert!(u.is_wall_module(wall));
    assert_eq!(wall.resource_costs.len(), 3);
    assert_eq!(
        wall.price.map(|p| (p.increase_low, p.increase_high)),
        Some((0, 400))
    );
    let jb = u.module("increaseovervoltageresistance").expect("jb");
    assert_eq!(jb.targets.len(), 2);
    // Every module's categories exist, and every non-wall category
    // accepts at least one vanilla item.
    for m in &u.modules {
        assert_eq!(
            u.resolved_categories(m).count(),
            m.categories.len(),
            "{}",
            m.identifier
        );
    }
    for c in u.categories.iter().filter(|c| !c.wall) {
        let accepted = prefabs.items.iter().any(|i| {
            let allowed: Vec<String> = i
                .attributes
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("allowedupgrades"))
                .map(|(_, v)| v.split(',').map(|s| s.trim().to_owned()).collect())
                .unwrap_or_default();
            c.accepts_prefab(&i.identifier, &i.tags, &allowed)
        });
        assert!(accepted, "{}", c.identifier);
    }
}
