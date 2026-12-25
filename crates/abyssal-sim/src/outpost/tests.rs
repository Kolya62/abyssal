// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of outpost generation on hand-written fixture modules
//! (`docs/specs/outpost-generation.md` §22).

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::outposts::OutpostContent;
use abyssal_content::outposts::modules::{SubFile, sort_by_numeric_id};
use abyssal_content::outposts::params::OutpostGenerationParams;
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_core::random::{GameRng, MtRandom};
use abyssal_xml::Document;

use super::select::{CountContext, Entries, PickContext, select_module_counts};
use super::*;

const FIXTURES: &[(&str, &str)] = &[
    (
        "airlock.xml",
        include_str!("../../tests/fixtures/outposts/airlock.xml"),
    ),
    (
        "module_a.xml",
        include_str!("../../tests/fixtures/outposts/module_a.xml"),
    ),
    (
        "module_b.xml",
        include_str!("../../tests/fixtures/outposts/module_b.xml"),
    ),
    (
        "hallway_h.xml",
        include_str!("../../tests/fixtures/outposts/hallway_h.xml"),
    ),
    (
        "hallway_v.xml",
        include_str!("../../tests/fixtures/outposts/hallway_v.xml"),
    ),
];
const PARAMS: &str = include_str!("../../tests/fixtures/outposts/params.xml");

fn none(_: &str) -> Option<PathBuf> {
    None
}

fn prefabs() -> MapPrefabs {
    let items = Document::parse(
        r#"<Items>
          <Item identifier="door"><Sprite texture="d.png" sourcerect="0,0,8,100"/><Door/></Item>
          <Item identifier="lamp"><Sprite texture="l.png" sourcerect="0,0,16,16"/><LightComponent range="100"/></Item>
        </Items>"#,
    )
    .unwrap();
    let structures = Document::parse(
        r#"<prefabs><wall identifier="wall" body="true"><Sprite texture="w.png" sourcerect="0,0,64,64" depth="0.1"/></wall></prefabs>"#,
    )
    .unwrap();
    let items: &'static Document = Box::leak(Box::new(items));
    let structures: &'static Document = Box::leak(Box::new(structures));
    MapPrefabs::build(&[
        PrefabFile {
            root: &items.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        },
        PrefabFile {
            root: &structures.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        },
    ])
}

fn content() -> OutpostContent {
    let mut c = OutpostContent::default();
    for (name, text) in FIXTURES {
        let doc = Document::parse(text).unwrap();
        c.modules.push(SubFile::new(
            PathBuf::from(name),
            0,
            Arc::new(doc.root.clone()),
        ));
    }
    assert!(sort_by_numeric_id(&mut c.modules).is_none());
    let doc = Document::parse(PARAMS).unwrap();
    for el in &doc.root.children {
        let mut errors = Vec::new();
        c.params.push(Arc::new(OutpostGenerationParams::parse(
            el,
            false,
            &mut errors,
        )));
        assert!(errors.is_empty(), "{errors:?}");
    }
    c
}

fn request<'a>(c: &'a OutpostContent, p: &'a MapPrefabs, params: &str) -> OutpostRequest<'a> {
    OutpostRequest {
        content: c,
        prefabs: p,
        params: Arc::clone(c.params_by_id(params).unwrap()),
        location_type: None,
        location: None,
        only_entrance: false,
        allow_invalid: false,
        level_height: None,
        unnamed_sub_name: "Unnamed".into(),
        factions: Vec::new(),
        choice: None,
    }
}

/// Number of draws `rng` advanced from `seed`.
fn draws_since(seed: i32, rng: &MtRandom) -> usize {
    let mut probe = MtRandom::new(seed).unwrap();
    let mut target = rng.clone();
    let next = target.next_double();
    for n in 0..10_000 {
        if probe.clone().next_double() == next {
            return n;
        }
        probe.next_double();
    }
    usize::MAX
}

#[test]
fn module_file_order_uses_the_stem_hash() {
    let c = content();
    let ids: Vec<u32> = c.modules.iter().map(|m| m.numeric_id).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
    // Case is preserved: a different spelling gives another id.
    let doc = Document::parse(FIXTURES[0].1).unwrap();
    let upper = SubFile::new(PathBuf::from("AIRLOCK.xml"), 0, Arc::new(doc.root));
    let lower = c.modules.iter().find(|m| m.stem == "airlock").unwrap();
    assert_ne!(upper.numeric_id, lower.numeric_id);
    // Duplicate ids are reported.
    let mut dup = vec![lower.clone(), lower.clone()];
    assert!(sort_by_numeric_id(&mut dup).is_some());
}

#[test]
fn module_counts_draws_and_sort() {
    let c = content();
    let ctx = PickContext {
        modules: &c.modules,
        location_type: None,
    };
    let available: Vec<usize> = (0..c.modules.len()).collect();
    // "fixture": 3 total, no optional: one pass of no draws, then one sort
    // key per entry.
    let params = c.params_by_id("fixture").unwrap();
    let mut rng = MtRandom::new(11).unwrap();
    let mut entries = Entries::new(params);
    let list = select_module_counts(
        &mut rng,
        params,
        &mut entries,
        &available,
        &ctx,
        &CountContext::default(),
        &mut Vec::new(),
    );
    assert_eq!(list, vec![0, 1, 2], "first, then by order");
    assert_eq!(draws_since(11, &rng), 3);
    // "fillers": total 5, one optional (mandatory 4): passes draw the
    // optional once each; the sort draws once per entry; each filler one.
    let params = c.params_by_id("fillers").unwrap();
    let mut rng = MtRandom::new(3).unwrap();
    let mut entries = Entries::new(params);
    let list = select_module_counts(
        &mut rng,
        params,
        &mut entries,
        &available,
        &ctx,
        &CountContext::default(),
        &mut Vec::new(),
    );
    assert_eq!(list.len(), 5);
    assert_eq!(list[0], 0, "the first count goes first");
    assert!(
        !entries.is_filler(*list.last().unwrap()),
        "fillers never go last"
    );
    let fillers = list.iter().filter(|&&e| entries.is_filler(e)).count();
    // Passes run until one adds nothing; the optional entry draws in each
    // (also after it was added): 2 passes, or 3 when it came in pass 2.
    let with_b = list.contains(&2);
    let sorted = 5 - fillers;
    let passes = draws_since(3, &rng) - sorted - fillers;
    assert!(passes == 2 || (with_b && passes == 3), "{passes}");
}

#[test]
fn picks_follow_the_rules() {
    let c = content();
    let ctx = PickContext {
        modules: &c.modules,
        location_type: None,
    };
    let mut rng = MtRandom::new(1).unwrap();
    // Empty list: nothing, no draw.
    assert_eq!(ctx.pick3(&mut rng, &[], "airlock"), None);
    assert_eq!(draws_since(1, &rng), 0);
    // The zero-weight hallway is still picked.
    let hallway = c
        .modules
        .iter()
        .position(|m| m.stem == "hallway_h")
        .unwrap();
    let all: Vec<usize> = (0..c.modules.len()).collect();
    assert_eq!(
        ctx.pick3(&mut rng, &all, "hallwayhorizontal"),
        Some(hallway)
    );
    assert_eq!(draws_since(1, &rng), 1);
    // Attachment: "b" may follow "a" but not a hallway.
    let a = c.modules.iter().position(|m| m.stem == "module_a").unwrap();
    let b = c.modules.iter().position(|m| m.stem == "module_b").unwrap();
    assert_eq!(
        ctx.pick_attach(&mut rng, Some(a), &all, "b", Sides::LEFT, false, false),
        Some(b)
    );
    assert_eq!(
        ctx.pick_attach(
            &mut rng,
            Some(hallway),
            &all,
            "b",
            Sides::LEFT,
            false,
            false
        ),
        None
    );
    // ... unless allow-attach-to may be ignored.
    assert_eq!(
        ctx.pick_attach(&mut rng, Some(hallway), &all, "b", Sides::LEFT, false, true),
        Some(b)
    );
    // No gap on the side: nothing.
    assert_eq!(
        ctx.pick_attach(&mut rng, Some(a), &all, "b", Sides::TOP, true, true),
        None
    );
}

#[test]
fn generates_the_fixture_outpost() {
    let c = content();
    let p = prefabs();
    let mut world = World::new();
    let mut rng = MtRandom::new(42).unwrap();
    let out = generate(&mut world, &mut rng, &request(&c, &p, "fixture")).unwrap();
    assert!(out.prebuilt.is_none(), "{:?}", out.issues);
    assert_eq!(out.modules.len(), 3, "{:?}", out.modules);
    assert_eq!(out.modules[0].file, "FixAirlock");
    assert_eq!(out.modules[0].previous, None);
    for m in &out.modules[1..] {
        assert!(m.previous.is_some());
    }
    let sub = &world.submarines[out.submarine];
    assert_eq!(sub.id, EntityId(65_532));
    assert_eq!(sub.sub_type, "Outpost");
    // Module ids are compacted per module from offset 1: the airlock
    // takes 1..8 (8 entities, ids 1..9 with 8 missing → 8 values).
    let first: Vec<u16> = sub.entities.iter().take(8).map(|e| e.id.0).collect();
    assert_eq!(first, (1..=8).collect::<Vec<u16>>());
    // Ids are unique.
    let mut ids: Vec<u16> = sub.entities.iter().map(|e| e.id.0).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), sub.entities.len());
    // Water between 10 and 50 % in every hull; full of air, the stretched
    // hallways too.
    for e in &sub.entities {
        if let EntityKind::Hull(h) = &e.kind {
            let v = (e.rect.w * e.rect.h) as f32;
            assert!((h.oxygen - v).abs() < 1.0, "{} of {v}", h.oxygen);
            assert!(
                h.water >= v * 0.1 - 1.0 && h.water <= v * 0.5 + 1.0,
                "{}",
                h.water
            );
        }
    }
    // The door joint got a hallway: module "a" is 200 px away from its
    // neighbour, so a hallway hull exists between them.
    let a = out
        .modules
        .iter()
        .position(|m| m.file == "FixModuleA")
        .unwrap();
    assert!(out.modules[a].hallway > 0 || out.modules.iter().any(|m| m.hallway > 0));
    // Same seed, same outpost.
    let mut world2 = World::new();
    let mut rng2 = MtRandom::new(42).unwrap();
    let out2 = generate(&mut world2, &mut rng2, &request(&c, &p, "fixture")).unwrap();
    assert_eq!(out.modules, out2.modules);
    assert_eq!(world.submarines[0].entities, world2.submarines[0].entities);
}

#[test]
fn hallway_entities_fill_from_the_offset() {
    // §15: hallway entities take the first free id from O, filling holes
    // left by skipped entities first.
    let c = content();
    let p = prefabs();
    for seed in 0..20 {
        let mut world = World::new();
        let mut rng = MtRandom::new(seed).unwrap();
        let out = generate(&mut world, &mut rng, &request(&c, &p, "fixture")).unwrap();
        let sub = &world.submarines[out.submarine];
        let mut ids: Vec<u16> = sub.entities.iter().map(|e| e.id.0).collect();
        ids.sort_unstable();
        // No holes: hallways and new waypoints fill them.
        assert_eq!(ids.first(), Some(&1));
        let max = *ids.last().unwrap();
        assert!(usize::from(max) <= ids.len() + 2, "seed {seed}: {ids:?}");
    }
}

#[test]
fn gap_choice_and_overlap_predicates() {
    use super::geometry::BRect;
    let c = content();
    let p = prefabs();
    let mut world = World::new();
    let mut rng = MtRandom::new(7).unwrap();
    let out = generate(&mut world, &mut rng, &request(&c, &p, "fixture")).unwrap();
    // Joined modules sit at a module width plus at least the hallway.
    for m in &out.modules[1..] {
        let len = (m.offset[0].powi(2) + m.offset[1].powi(2)).sqrt();
        assert!(len >= 200.0, "{m:?}");
    }
    let a = BRect {
        x: 0,
        y: 0,
        w: 100,
        h: 100,
    };
    assert!(!a.shrunk(32).intersects(&BRect { x: 36, ..a }.shrunk(32)));
}

#[test]
fn filler_outposts_and_hidden_position() {
    let c = content();
    let p = prefabs();
    let mut world = World::new();
    let mut rng = MtRandom::new(9).unwrap();
    let out = generate(&mut world, &mut rng, &request(&c, &p, "fillers")).unwrap();
    assert!(out.prebuilt.is_none());
    assert!(out.modules.len() >= 3, "{:?}", out.issues);
    // A second outpost takes the next sub id and starts after the first.
    let first_max = world.submarines[0]
        .entities
        .iter()
        .map(|e| e.id.0)
        .max()
        .unwrap();
    let out2 = generate(&mut world, &mut rng, &request(&c, &p, "fixture")).unwrap();
    let sub2 = &world.submarines[out2.submarine];
    assert_eq!(sub2.id, EntityId(65_531));
    assert_eq!(sub2.entities[0].id.0, first_max + 1);
}

#[test]
fn hidden_places_leave_room_for_walls_too() {
    // The wall reaches 200 px above the only hull; the place of the next submarine depends on it.
    let xml = r#"<Submarine name="Tower">
      <Hull ID="1" rect="0,100,100,100"/>
      <Structure name="wall" identifier="wall" ID="2" rect="0,300,64,64"/>
    </Submarine>"#;
    let doc = Document::parse(xml).unwrap();
    let prefabs = prefabs();
    let mut world = World::default();
    for _ in 0..3 {
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("a submarine");
    }
    let places = crate::physics::hidden_positions(&world, &prefabs, 1000.0);
    assert_eq!(
        places,
        [
            [50_000.0, 16_000.0],
            [-50_000.0, 21_300.0],
            [50_000.0, 26_600.0]
        ]
    );
}
