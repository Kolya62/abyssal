// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outpost generation on the install's vanilla content
//! (`docs/specs/outpost-generation.md` §2.6 survey, §22 install checks).
//! Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test outpost_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use std::sync::Arc;

use abyssal_content::outposts::OutpostContent;
use abyssal_content::outposts::modules::Sides;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::random::MtRandom;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::entities::EntityKind;
use abyssal_sim::outpost::{self, OutpostLocation, OutpostRequest};
use abyssal_sim::{Rect, World};

fn content() -> (MapPrefabs, OutpostContent) {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        // The survey of §2.6 is of `Vanilla.xml` only (DLC packages add
        // their own modules).
        .filter(|p| matches!(p.origin, abyssal_content::PackageOrigin::Vanilla))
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
    for report in &reports {
        for (entry, result) in &report.files {
            if !entry.kind.eq_ignore_ascii_case("outpostmodule") {
                continue;
            }
            match result {
                Err(e) => eprintln!("{}: {e}", entry.path.raw()),
                Ok(f) if f.document.is_none() => {
                    eprintln!("{}: {:?}", entry.path.raw(), f.xml_error);
                }
                Ok(f) => {
                    let t = f.document.as_ref().and_then(|d| d.root.attr("type"));
                    if t.map(str::trim) != Some("OutpostModule") {
                        eprintln!("{}: root type {t:?}", entry.path.raw());
                    }
                }
            }
        }
    }
    let prefabs = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    (
        prefabs,
        abyssal_content::outposts::build_from_reports(&reports),
    )
}

/// §2.6: the vanilla survey numbers.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_survey() {
    let (_, c) = content();
    for (_, e) in &c.errors {
        eprintln!("content: {e}");
    }
    // 162 entries in `Vanilla.xml`, two of them (ruin dead ends) commented out.
    assert_eq!(c.modules.len(), 160, "module files");
    let ruins = c.modules.iter().filter(|m| m.info.has_flag("ruin")).count();
    eprintln!("ruin-flagged modules: {ruins}");
    assert_eq!(c.params.len(), 14, "outpost parameter sets");
    assert_eq!(c.ruin_params.len(), 15, "ruin parameter sets");
    assert!(c.duplicate_module_id.is_none());
    let entrances: Vec<&str> = c
        .outposts
        .iter()
        .filter(|o| o.has_tag("OutpostEntrance"))
        .map(|o| o.name.as_str())
        .collect();
    assert_eq!(entrances, vec!["Checkpoint_01"]);
    let pvp = c
        .outposts
        .iter()
        .filter(|o| o.has_tag("PvPOutpost"))
        .count();
    assert_eq!(pvp, 3);
    let hallways: Vec<(&str, f32)> = c
        .modules
        .iter()
        .filter(|m| m.info.has_flag("hallwayhorizontal") || m.info.has_flag("hallwayvertical"))
        .map(|m| (m.name.as_str(), m.info.commonness))
        .collect();
    eprintln!("hallways: {hallways:?}");
    assert!(
        hallways
            .iter()
            .any(|(n, w)| n.starts_with("test_HallwayModule") && *w == 0.0)
    );
    // §2.4.1 orders of the vanilla NPC collections.
    let order = |id: &str| -> Vec<usize> {
        c.params_by_id(id).expect(id).npc_collections[0]
            .iter()
            .map(|e| e.file_index)
            .collect()
    };
    assert_eq!(
        order("outpost"),
        vec![
            0, 3, 6, 7, 1, 4, 8, 12, 13, 14, 11, 9, 10, 5, 18, 17, 2, 20, 16, 19, 15, 23, 26, 21,
            22, 25, 24
        ]
    );
    assert_eq!(
        order("city"),
        vec![
            0, 5, 11, 12, 1, 2, 6, 7, 13, 18, 19, 15, 16, 20, 17, 14, 21, 10, 28, 8, 22, 25, 26, 9,
            24, 3, 4, 23, 27, 33, 38, 29, 32, 31, 30, 37, 36, 35, 34
        ]
    );
    assert_eq!(
        order("militaryoutpost"),
        vec![
            0, 4, 8, 9, 1, 5, 10, 14, 2, 6, 15, 12, 11, 13, 22, 20, 17, 18, 7, 16, 19, 3, 21, 26,
            30, 23, 25, 24, 29, 28, 27
        ]
    );
    // Every referenced NPC resolves.
    for p in &c.params {
        for coll in &p.npc_collections {
            for e in coll {
                assert!(
                    e.resolve(&c.npc_sets).is_some(),
                    "{}: {:?}",
                    p.identifier,
                    e.npc
                );
            }
        }
    }
}

/// Overlap of two hull rects beyond the generator's 32 px tolerance on
/// each side (§11.2: hull bounds shrink by 32 before the test).
fn overlaps(a: &Rect, b: &Rect) -> bool {
    let d = 32;
    a.x + d < b.x + b.w - d
        && b.x + d < a.x + a.w - d
        && a.bottom() + d < b.y - d
        && b.bottom() + d < a.y - d
}

/// Generates vanilla outposts for several seeds and location types: no
/// failures, no fallback, hull overlap only inside modules.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_outposts_generate() {
    let (prefabs, c) = content();
    let factions = vec!["coalition".to_owned(), "separatists".to_owned()];
    let mut fallbacks = 0;
    for (lt, params) in [
        ("Outpost", "outpost"),
        ("Mine", "miningoutpost"),
        ("Research", "researchoutpost"),
        ("Military", "militaryoutpost"),
        ("City", "city"),
        ("Abandoned", "abandonedoutpost"),
    ] {
        for seed in 0..12 {
            let mut world = World::new();
            let mut rng = MtRandom::new(seed * 7919 + 13).expect("seed");
            let req = OutpostRequest {
                content: &c,
                prefabs: &prefabs,
                params: Arc::clone(c.params_by_id(params).expect(params)),
                location_type: c.location_type(lt).cloned(),
                location: Some(OutpostLocation {
                    display_name: Some("Test".into()),
                    primary_faction: Some("coalition".into()),
                    secondary_faction: Some(
                        if seed % 2 == 0 { "clowns" } else { "huskcult" }.into(),
                    ),
                    difficulty: Some(30.0),
                    critically_irradiated: false,
                }),
                only_entrance: false,
                allow_invalid: false,
                level_height: None,
                unnamed_sub_name: "Unnamed".into(),
                factions: factions.clone(),
                choice: None,
            };
            let out = outpost::generate(&mut world, &mut rng, &req).expect("generates");
            let sub = &world.submarines[out.submarine];
            eprintln!(
                "{params} seed {seed}: {} modules, {} attempts, {} entities{}",
                out.modules.len(),
                out.attempts,
                sub.entities.len(),
                out.prebuilt
                    .as_ref()
                    .map(|p| format!(", PRE-BUILT {p}"))
                    .unwrap_or_default()
            );
            if out.prebuilt.is_some() {
                fallbacks += 1;
                for i in &out.issues {
                    eprintln!("  {i}");
                }
                continue;
            }
            // Hulls of different records must not overlap.
            let owner = |id| out.record_entities.iter().position(|r| r.contains(&id));
            let hulls: Vec<_> = sub
                .entities
                .iter()
                .filter(|e| matches!(e.kind, EntityKind::Hull(_)) && !e.disabled)
                .collect();
            for (i, a) in hulls.iter().enumerate() {
                for b in &hulls[i + 1..] {
                    if owner(a.id) != owner(b.id) && overlaps(&a.rect, &b.rect) {
                        panic!(
                            "{params} seed {seed}: hulls {} {:?} (record {:?}) and {} {:?} (record {:?}) overlap; modules {:#?}",
                            a.id.0,
                            a.rect,
                            owner(a.id),
                            b.id.0,
                            b.rect,
                            owner(b.id),
                            out.modules
                        );
                    }
                }
            }
            // A corridor that leads up has a ladder all the way (§12.8).
            for (k, m) in out.modules.iter().enumerate() {
                let vertical = m.own_side == Sides::TOP || m.own_side == Sides::BOTTOM;
                if !vertical || params == "city" {
                    continue;
                }
                let corridor = hulls.iter().filter(|h| {
                    out.record_entities[k]
                        .iter()
                        .rev()
                        .take(m.hallway)
                        .any(|i| *i == h.id)
                });
                for h in corridor {
                    let climbed = sub.entities.iter().any(|e| {
                        !e.disabled
                            && matches!(&e.kind, EntityKind::Item(i) if prefabs.items.get(i.prefab)
                                .is_some_and(|p| p.identifier.contains("ladder")))
                            && e.rect.x < h.rect.x + h.rect.w
                            && e.rect.x + e.rect.w > h.rect.x
                            && e.rect.bottom() <= h.rect.bottom()
                            && e.rect.y + 100 >= h.rect.y
                    });
                    assert!(
                        climbed,
                        "{params} seed {seed}: {} has no ladder: {:?}",
                        m.file, h.rect
                    );
                }
            }
            // Ids are unique.
            let mut ids: Vec<u16> = sub.entities.iter().map(|e| e.id.0).collect();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), sub.entities.len());
        }
    }
    assert_eq!(fallbacks, 0, "outposts fell back to pre-built ones");
}

/// Ruins use the same generator (§3.4).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_ruins_generate() {
    let (prefabs, c) = content();
    for params in &c.ruin_params {
        for seed in 0..3 {
            let mut world = World::new();
            let mut rng = MtRandom::new(seed + 101).expect("seed");
            let req = OutpostRequest {
                content: &c,
                prefabs: &prefabs,
                params: Arc::clone(params),
                location_type: c.location_type("Outpost").cloned(),
                location: None,
                only_entrance: false,
                allow_invalid: false,
                level_height: None,
                unnamed_sub_name: "Unnamed".into(),
                factions: Vec::new(),
                choice: None,
            };
            let out = outpost::generate(&mut world, &mut rng, &req).expect("generates");
            eprintln!(
                "{} seed {seed}: {} modules, {} attempts{}",
                params.identifier,
                out.modules.len(),
                out.attempts,
                out.prebuilt
                    .as_deref()
                    .map(|p| format!(", PRE-BUILT {p}"))
                    .unwrap_or_default()
            );
        }
    }
}

/// §16.2–§16.3: Humpback docks to a generated outpost.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_docks_to_outpost() {
    let (prefabs, c) = content();
    let install = GameInstall::discover(None).expect("install");
    let doc = abyssal_formats::sub_file::read_submarine_file(
        &install.root.join("Content/Submarines/Humpback.sub"),
    )
    .expect("humpback");
    let mut world = World::new();
    let sub = world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut rng = MtRandom::new(5).expect("seed");
    let req = OutpostRequest {
        content: &c,
        prefabs: &prefabs,
        params: Arc::clone(c.params_by_id("outpost").expect("outpost")),
        location_type: c.location_type("Outpost").cloned(),
        location: None,
        only_entrance: false,
        allow_invalid: false,
        level_height: None,
        unnamed_sub_name: "Unnamed".into(),
        factions: Vec::new(),
        choice: None,
    };
    let out = outpost::generate(&mut world, &mut rng, &req).expect("generates");
    let placement = outpost::dock::place_sub_at_outpost(
        &mut world,
        &prefabs,
        &c,
        c.location_type("Outpost").map(|t| t.module_ref()),
        sub,
        &out,
        true,
    );
    eprintln!("{placement:?}, sub at {:?}", world.submarines[sub].position);
    assert!(matches!(placement, outpost::dock::Placement::Docked(..)));
    let sim = abyssal_sim::Simulation::new(&world, &prefabs, abyssal_sim::SimOptions::default());
    let outpost::dock::Placement::Docked(port, _) = placement else {
        return;
    };
    let state = sim.docking_port(port).expect("port");
    assert!(state.docked && state.locked, "{state:?}");
}
