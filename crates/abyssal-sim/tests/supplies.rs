// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The automatic item placer on hand-written fixtures
//! (`docs/specs/initial-supplies.md` §14, §12.3).

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::crew::parse_start_item_sets;
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_core::collections::HashMap;
use abyssal_core::random::{GameRng, MtRandom, value};
use abyssal_sim::sim::info::SyncedRng;
use abyssal_sim::sim::supplies::{
    PlacedOrigin, RoundStart, SupplyLevel, SupplyLibrary, SupplyMode, TakenItem,
};
use abyssal_sim::sim::{EntityIndex, ItemRef};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

fn prefabs(xml: &str) -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items: &'static Document = Box::leak(Box::new(Document::parse(xml).expect("items")));
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &items.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

fn sim_with(prefabs: &MapPrefabs, subs: &[&str], tweak: impl FnOnce(&mut World)) -> Simulation {
    let mut world = World::new();
    for (k, sub) in subs.iter().enumerate() {
        let doc = Document::parse(sub).expect("sub");
        world
            .load_submarine(&doc.root, prefabs, [k as f32 * 5000.0, 0.0])
            .expect("loads");
    }
    tweak(&mut world);
    Simulation::new(&world, prefabs, SimOptions::default())
}

fn sub(name: &str, attrs: &str, body: &str) -> String {
    format!(
        r#"<Submarine name="{name}" gameversion="1.15.40.0" {attrs}><Hull ID="1" rect="-500,500,1000,1000"/>{body}</Submarine>"#
    )
}

fn ident(sim: &Simulation, prefabs: &MapPrefabs, id: EntityId) -> String {
    let e = sim.world().resource::<EntityIndex>().get(id).expect("item");
    let p = sim.world().get::<ItemRef>(e).expect("item").prefab;
    prefabs.items[p].identifier.clone()
}

fn content_ids(sim: &Simulation, item: EntityId) -> Vec<EntityId> {
    let store = sim.inventories().expect("inventories");
    store
        .owned_by(item)
        .first()
        .and_then(|&inv| store.get(inv))
        .map(|i| i.all_items())
        .unwrap_or_default()
}

fn contents(sim: &Simulation, prefabs: &MapPrefabs, item: EntityId) -> Vec<String> {
    content_ids(sim, item)
        .into_iter()
        .map(|id| ident(sim, prefabs, id))
        .collect()
}

/// How many draws the synced stream made since it was seeded with `seed`
/// (every draw of the placer takes one raw value).
fn draws_since(sim: &Simulation, seed: i32) -> usize {
    let now = sim.world().resource::<SyncedRng>().0.clone();
    for n in 0..10_000 {
        let mut fresh = MtRandom::new(seed).expect("seed");
        for _ in 0..n {
            fresh.raw();
        }
        let mut a = now.clone();
        if (0..4).all(|_| a.raw() == fresh.raw()) {
            return n;
        }
    }
    panic!("stream state not found");
}

const SPRITE: &str = r#"<Sprite texture="x.png" sourcerect="0,0,8,8"/>"#;

fn trace_items() -> String {
    format!(
        r#"<Items>
  <Item identifier="testcab">{SPRITE}<ItemContainer capacity="4"/></Item>
  <Item identifier="testshelf">{SPRITE}<ItemContainer capacity="2" maxstacksize="1"/></Item>
  <Item identifier="testmask">{SPRITE}<Pickable slots="Any"/><ItemContainer capacity="1"/>
    <PreferredContainer primary="testcab" amount="1"/></Item>
  <Item identifier="testtank">{SPRITE}<Pickable slots="Any"/>
    <PreferredContainer primary="testmask" spawnprobability="1"/>
    <PreferredContainer primary="testshelf" minamount="1" maxamount="3"/></Item>
  <Item identifier="testflares">{SPRITE}<Pickable slots="Any"/>
    <PreferredContainer primary="testcab" spawnprobability="0.4385" amount="2"/></Item>
</Items>"#
    )
}

const TRACE_SUB: &str = r#"
  <Item ID="2" name="" identifier="testcab" rect="-100,0,32,32"/>
  <Item ID="3" name="" identifier="testshelf" rect="0,0,32,32"/>
  <Item ID="4" name="" identifier="testcab" rect="100,0,32,32"/>"#;

/// §12.3: the fixture trace with `MTRandom(123)`. The spec stipulates the
/// numeric id order mask, tank, flare; with the real identifier hash
/// (`xml-reading.md` §4.8) `testflare` sorts before `testtank`, so the
/// flare is named `testflares`, whose hash sorts after the tank's.
#[test]
fn fixture_trace_matches_the_spec() {
    let p = prefabs(&trace_items());
    let lib = SupplyLibrary::build(&p);
    let names = |list: &[usize]| -> Vec<&str> {
        list.iter()
            .map(|&i| p.items[i].identifier.as_str())
            .collect()
    };
    assert_eq!(names(&lib.container_first), ["testmask"]);
    assert_eq!(names(&lib.single), ["testtank", "testflares"]);
    let mut sim = sim_with(&p, &[&sub("S", r#"type="Player""#, TRACE_SUB)], |_| {});
    sim.reseed_synced(123);
    let placed = sim.place_supplies(&[0], 0.0, SupplyMode::default(), None);
    assert_eq!(draws_since(&sim, 123), 14);
    let (cab1, shelf1, cab2) = (EntityId(2), EntityId(3), EntityId(4));
    let ids = |item| content_ids(&sim, item);
    let (mask1, mask2) = (ids(cab2)[0], ids(cab1)[0]);
    assert_eq!(contents(&sim, &p, cab1), ["testmask"]);
    assert_eq!(
        contents(&sim, &p, cab2),
        ["testmask", "testflares", "testflares"]
    );
    assert_eq!(contents(&sim, &p, shelf1), ["testtank", "testtank"]);
    assert_eq!(contents(&sim, &p, mask1), ["testtank"]);
    assert_eq!(contents(&sim, &p, mask2), ["testtank"]);
    // Creation order: masks, flares, tanks.
    let order: Vec<String> = placed.iter().map(|&id| ident(&sim, &p, id)).collect();
    assert_eq!(
        order,
        [
            "testmask",
            "testmask",
            "testflares",
            "testflares",
            "testtank",
            "testtank",
            "testtank",
            "testtank"
        ]
    );
    assert!(mask1.0 < mask2.0);
    // The draw values of the table (exact f32 bits).
    let mut mt = MtRandom::new(123).unwrap();
    let d = vec![mt.next_below(3), mt.next_below(2)];
    assert_eq!(d, [1, 0]);
    assert_eq!(value(&mut mt).to_bits(), 0.572_278_7_f32.to_bits());
    assert_eq!(value(&mut mt).to_bits(), 0.856_941_9_f32.to_bits());
    assert_eq!(value(&mut mt).to_bits(), 0.453_702_9_f32.to_bits());
    assert_eq!(mt.next_below(2), 0);
    let skip = value(&mut mt);
    let at_cab2 = value(&mut mt);
    let at_cab1 = value(&mut mt);
    assert!(
        skip >= 0.0 && at_cab2 <= 0.4385 && at_cab1 > 0.4385,
        "{at_cab2} {at_cab1}"
    );
}

fn misc_items() -> String {
    format!(
        r#"<Items>
  <Item identifier="cab">{SPRITE}<ItemContainer capacity="4"/></Item>
  <Item identifier="smallshelf">{SPRITE}<ItemContainer capacity="1" maxstacksize="1"/></Item>
  <Item identifier="fooshelf">{SPRITE}<ItemContainer capacity="2"><Containable items="foo"/></ItemContainer></Item>
  <Item identifier="metalcrate" tags="crate">{SPRITE}<ItemContainer capacity="2"/></Item>
  <Item identifier="holder" tags="holdertag">{SPRITE}<ItemContainer capacity="1"/>
    <PreferredContainer secondary="cab" amount="1"/></Item>
  <Item identifier="fallbackitem">{SPRITE}<Pickable slots="Any"/>
    <PreferredContainer primary="nosuchcab" secondary="cab" amount="1"/></Item>
  <Item identifier="taggedmask">{SPRITE}<ItemContainer capacity="1"/>
    <PreferredContainer primary="cab" amount="1"/></Item>
  <Item identifier="fill">{SPRITE}<Pickable slots="Any"/>
    <PreferredContainer primary="holdertag,smallshelf" amount="1"/></Item>
  <Item identifier="foo">{SPRITE}<Pickable slots="Any"/>
    <PreferredContainer primary="fooshelf" amount="1"/></Item>
  <Item identifier="bar">{SPRITE}<Pickable slots="Any"/>
    <PreferredContainer primary="fooshelf" amount="1"/></Item>
</Items>"#
    )
}

/// §7.2: container-first needs a direct `ItemContainer` and a primary
/// reference by identifier or prefab tag; secondary references and
/// non-containers do not count.
#[test]
fn container_first_classification() {
    let p = prefabs(&misc_items());
    let lib = SupplyLibrary::build(&p);
    let first: Vec<&str> = lib
        .container_first
        .iter()
        .map(|&i| p.items[i].identifier.as_str())
        .collect();
    // `holder` is named by `fill` through its tag; `taggedmask` and
    // `fooshelf` hold items but only `fooshelf` is named, and it has no
    // elements of its own.
    assert_eq!(first, ["holder"]);
    let single: Vec<&str> = lib
        .single
        .iter()
        .map(|&i| p.items[i].identifier.as_str())
        .collect();
    assert_eq!(single.len(), 5);
    assert!(single.contains(&"taggedmask") && !single.contains(&"fooshelf"));
}

/// §7.4: `secondary` only when no autofill container matches `primary`.
#[test]
fn secondary_is_a_fallback() {
    let p = prefabs(&misc_items());
    let body = r#"
      <Item ID="2" name="" identifier="cab" rect="-100,0,32,32"/>
      <Item ID="3" name="" identifier="smallshelf" rect="0,0,32,32"/>"#;
    let mut sim = sim_with(&p, &[&sub("S", r#"type="Player""#, body)], |_| {});
    sim.reseed_synced(5);
    sim.place_supplies(&[0], 0.0, SupplyMode::default(), None);
    let cab = contents(&sim, &p, EntityId(2));
    // No `nosuchcab`: the fallback item goes to the cab (secondary); so do
    // the holder and the tagged mask.
    assert!(cab.contains(&"fallbackitem".to_owned()), "{cab:?}");
    assert!(cab.contains(&"holder".to_owned()), "{cab:?}");
    assert!(cab.contains(&"taggedmask".to_owned()), "{cab:?}");
}

/// Autofill off (instance value) keeps a container out of the pool's
/// matches; full containers leave the pool; a fit failure does not.
#[test]
fn autofill_full_and_fit_rules() {
    let p = prefabs(&misc_items());
    let body = r#"
      <Item ID="2" name="" identifier="cab" rect="-100,0,32,32"><ItemContainer autofill="false"/></Item>
      <Item ID="3" name="" identifier="fooshelf" rect="0,0,32,32"/>"#;
    let mut sim = sim_with(&p, &[&sub("S", r#"type="Player""#, body)], |_| {});
    sim.place_supplies(&[0], 0.0, SupplyMode::default(), None);
    assert!(contents(&sim, &p, EntityId(2)).is_empty());
    // `bar` does not fit the restricted shelf; `foo` still goes there.
    assert_eq!(contents(&sim, &p, EntityId(3)), ["foo"]);
}

/// §7.5 step 4.1: a full container leaves the pool, so a later prefab
/// draws nothing for it.
#[test]
fn full_container_leaves_the_pool() {
    let items = format!(
        r#"<Items>
  <Item identifier="shelf">{SPRITE}<ItemContainer capacity="1" maxstacksize="1"/></Item>
  <Item identifier="a">{SPRITE}<Pickable slots="Any"/><PreferredContainer primary="shelf" amount="3"/></Item>
  <Item identifier="b">{SPRITE}<Pickable slots="Any"/><PreferredContainer primary="shelf" amount="1"/></Item>
</Items>"#
    );
    let p = prefabs(&items);
    let body = r#"<Item ID="2" name="" identifier="shelf" rect="0,0,32,32"/>"#;
    let mut sim = sim_with(&p, &[&sub("S", r#"type="Player""#, body)], |_| {});
    sim.reseed_synced(9);
    let placed = sim.place_supplies(&[0], 0.0, SupplyMode::default(), None);
    assert_eq!(placed.len(), 1);
    // Pool shuffle 0 draws, list shuffle 1 draw; then the first prefab: skip
    // + probability; the second: skip + (probability only if the shelf is
    // still in the pool).
    let first = ident(&sim, &p, placed[0]);
    let draws = draws_since(&sim, 9);
    if first == "a" {
        // `a` filled it (and found it full on the 2nd item): `b` only skips.
        assert_eq!(draws, 1 + 2 + 1);
    } else {
        // `b` placed one, the shelf is full but stays until a prefab finds
        // it full: `a` draws its probability, finds it full, removes it.
        assert_eq!(draws, 1 + 2 + 2);
    }
}

fn quality_items() -> String {
    format!(
        r#"<Items>
  <Item identifier="cab">{SPRITE}<ItemContainer capacity="4"/></Item>
  <Item identifier="gun" maxstacksize="8">{SPRITE}<Pickable slots="Any"/><Quality><QualityStat stattype="Condition" value="0.1"/></Quality>
    <PreferredContainer primary="cab" amount="2"/></Item>
  <Item identifier="bomb" tags="explodesinwater">{SPRITE}<Pickable slots="Any"/>
    <PreferredContainer primary="cab" minamount="1" maxamount="3"/></Item>
</Items>"#
    )
}

/// §7.6: a non-player sub in a level draws the quality once; the second
/// item of the stack reuses it. §7.5 step 2: explosives in a wreck-AI sub
/// consume the probability draw only.
#[test]
fn quality_and_wreck_explosives() {
    let p = prefabs(&quality_items());
    let body = r#"<Item ID="2" name="" identifier="cab" rect="0,0,32,32"/>"#;
    let mut sim = sim_with(&p, &[&sub("W", r#"type="Wreck""#, body)], |_| {});
    sim.set_wreck_ai(0, true);
    sim.reseed_synced(77);
    let level = SupplyLevel {
        difficulty: 100.0,
        biome_max_difficulty: 100.0,
        ..SupplyLevel::default()
    };
    let placed = sim.place_supplies(&[0], 0.0, SupplyMode::default(), Some(&level));
    let names: Vec<String> = placed.iter().map(|&id| ident(&sim, &p, id)).collect();
    assert_eq!(names, ["gun", "gun"]);
    // List shuffle 1; gun: skip + probability + 1 quality; bomb: skip +
    // probability.
    assert_eq!(draws_since(&sim, 77), 1 + 3 + 2);
    let q: Vec<i32> = placed
        .iter()
        .map(|&id| {
            let e = sim.world().resource::<EntityIndex>().get(id).unwrap();
            sim.inventories()
                .map(|_| ())
                .and_then(|()| {
                    sim.world()
                        .get::<abyssal_sim::sim::ItemCondition>(e)
                        .map(|c| ((c.max / 100.0 - 1.0) / 0.1).round() as i32)
                })
                .unwrap()
        })
        .collect();
    assert_eq!(q[0], q[1], "the second gun reuses the first's quality");
}

/// §7.6: a player sub never draws a quality.
#[test]
fn player_sub_has_no_quality_draw() {
    let p = prefabs(&quality_items());
    let body = r#"<Item ID="2" name="" identifier="cab" rect="0,0,32,32"/>"#;
    let mut sim = sim_with(&p, &[&sub("P", r#"type="Player""#, body)], |_| {});
    sim.reseed_synced(77);
    let level = SupplyLevel {
        difficulty: 100.0,
        biome_max_difficulty: 100.0,
        ..SupplyLevel::default()
    };
    sim.place_supplies(&[0], 0.0, SupplyMode::default(), Some(&level));
    // List shuffle 1; gun: skip + probability; bomb: skip + probability +
    // amount (no wreck AI).
    assert_eq!(draws_since(&sim, 77), 1 + 2 + 3);
}

/// §7.7: taken items are removed after placement, matched by container
/// index (non-zero) or by id; draws are unchanged.
#[test]
fn taken_items_are_removed() {
    let p = prefabs(&trace_items());
    let run = |taken: Option<Vec<TakenItem>>| {
        let mut sim = sim_with(&p, &[&sub("S", r#"type="Player""#, TRACE_SUB)], |_| {});
        sim.reseed_synced(123);
        let level = SupplyLevel {
            outpost_level: true,
            taken_items: taken,
            ..SupplyLevel::default()
        };
        let placed = sim.place_supplies(&[0], 0.0, SupplyMode::default(), Some(&level));
        let draws = draws_since(&sim, 123);
        (sim, placed, draws)
    };
    let (sim0, all, draws0) = run(None);
    // cab2 is the third item of the sub: container index 2.
    let flare = all
        .iter()
        .copied()
        .find(|&id| ident(&sim0, &p, id) == "testflares")
        .unwrap();
    let e = sim0.world().resource::<EntityIndex>().get(flare).unwrap();
    let origin = *sim0.world().get::<PlacedOrigin>(e).unwrap();
    assert_eq!((origin.container_index, origin.module_index), (2, -1));
    let mask_in_cab1 = content_ids(&sim0, EntityId(2))[0];
    let taken = vec![
        TakenItem {
            identifier: "testflares".into(),
            original_id: 0,
            container_index: 2,
            module_index: -1,
        },
        // cab1 has index 0: matched by id; its tank goes with it.
        TakenItem {
            identifier: "testmask".into(),
            original_id: mask_in_cab1.0,
            container_index: 0,
            module_index: -1,
        },
    ];
    let (sim, placed, draws) = run(Some(taken));
    assert_eq!(draws, draws0);
    assert_eq!(placed.len(), all.len() - 3);
    assert_eq!(contents(&sim, &p, EntityId(4)), ["testmask", "testflares"]);
    assert!(contents(&sim, &p, EntityId(2)).is_empty());
}

/// §7.5 step 4.4: what is put into an outpost's own cabinet belongs to the
/// cabinet's module, is counted among that module's items, and may be taken
/// where the outpost allows it (audit SU1).
#[test]
fn supplies_of_an_outpost_belong_to_its_modules() {
    use abyssal_sim::sim::supplies::OutpostModules;
    let p = prefabs(&trace_items());
    let mut sim = sim_with(&p, &[&sub("O", r#"type="Outpost""#, TRACE_SUB)], |_| {});
    sim.set_outpost_items(vec![OutpostModules {
        sub: 0,
        allow_stealing: true,
        // cab1 is of module 0, cab2 of module 3.
        modules: HashMap::from_iter([(EntityId(2), 0), (EntityId(4), 3)]),
    }]);
    sim.reseed_synced(123);
    let level = SupplyLevel {
        outpost_level: true,
        friendly_outpost: true,
        ..SupplyLevel::default()
    };
    sim.place_supplies(&[0], 0.0, SupplyMode::default(), Some(&level));
    for (cabinet, module) in [(2, 0), (4, 3)] {
        let inside = content_ids(&sim, EntityId(cabinet));
        assert!(!inside.is_empty());
        for id in inside {
            let e = sim.world().resource::<EntityIndex>().get(id).unwrap();
            let origin = *sim.world().get::<PlacedOrigin>(e).unwrap();
            assert_eq!((origin.module_index, origin.container_index), (module, 0));
            assert!(origin.allow_stealing && origin.spawned_in_non_player);
        }
    }
}

fn start_items() -> String {
    format!(
        r#"<Items>
  <Item identifier="metalcrate" tags="crate">{SPRITE}<ItemContainer capacity="2"/></Item>
  <Item identifier="steelcabinet">{SPRITE}<ItemContainer capacity="4"/></Item>
  <Item identifier="wrench">{SPRITE}<Pickable slots="Any"/>
    <PreferredContainer primary="engcab"/></Item>
  <Item identifier="fuelrod">{SPRITE}<Pickable slots="Any"/></Item>
  <Item identifier="book">{SPRITE}<Pickable slots="Any"/></Item>
  <Item identifier="loose" cargocontaineridentifier="">{SPRITE}<Pickable slots="Any"/></Item>
</Items>"#
    )
}

const SETS: &str = r#"<StartItems>
  <ItemSet identifier="normal" order="1">
    <Item identifier="wrench" amount="2"/>
    <Item identifier="fuelrod" amount="3"/>
    <Item identifier="book" multiplayeronly="true"/>
    <Item identifier="loose"/>
    <Item identifier="unknownthing"/>
  </ItemSet>
</StartItems>"#;

const START_SUB: &str = r#"
  <WayPoint ID="9" x="0" y="0" spawn="Cargo"/>
  <Item ID="2" name="" identifier="steelcabinet" rect="-200,0,32,32" tags="engcab"><ItemContainer autofill="false"/></Item>
  <Item ID="3" name="" identifier="steelcabinet" rect="200,0,32,32" tags="engcab"/>"#;

fn test_mode(sub: usize) -> RoundStart {
    let sets = parse_start_item_sets(&Document::parse(SETS).expect("sets").root);
    RoundStart::test_mode(sub, Arc::new(sets))
}

/// §5: primary container by item list order (autofill ignored), crates
/// created and reused, empty `cargocontaineridentifier` stays loose,
/// multiplayer-only entries skipped in single player.
#[test]
fn start_items_go_to_primary_containers_and_crates() {
    let p = prefabs(&start_items());
    let mut sim = sim_with(&p, &[&sub("S", r#"type="Player""#, START_SUB)], |_| {});
    let report = sim.place_initial_supplies(&test_mode(0));
    assert_eq!(contents(&sim, &p, EntityId(2)), ["wrench", "wrench"]);
    assert!(contents(&sim, &p, EntityId(3)).is_empty());
    let names: Vec<String> = report
        .start_items
        .iter()
        .map(|&id| ident(&sim, &p, id))
        .collect();
    // 2 wrenches, 3 rods, 1 loose; then two crates (2 rods fill the first).
    assert_eq!(
        names,
        [
            "wrench",
            "wrench",
            "fuelrod",
            "fuelrod",
            "fuelrod",
            "loose",
            "metalcrate",
            "metalcrate"
        ]
    );
    let crates: Vec<EntityId> = report.start_items[6..].to_vec();
    assert_eq!(contents(&sim, &p, crates[0]), ["fuelrod", "fuelrod"]);
    assert_eq!(contents(&sim, &p, crates[1]), ["fuelrod"]);
    let store = sim.inventories().unwrap();
    assert!(store.parent(report.start_items[5]).is_none());
    assert!(sim.initial_supplies_spawned(0));
}

/// §5.2 step 1: a missing set falls back to the default; §5.2 step 3:
/// multiplayer-only entries spawn outside single player.
#[test]
fn missing_set_falls_back_and_multiplayer_items() {
    let p = prefabs(&start_items());
    let mut sim = sim_with(&p, &[&sub("S", r#"type="Player""#, START_SUB)], |_| {});
    let mut start = test_mode(0);
    start.start_item_set = Some("nosuchset".into());
    start.mode.single_player = false;
    let report = sim.place_initial_supplies(&start);
    let books = report
        .start_items
        .iter()
        .filter(|&&id| ident(&sim, &p, id) == "book")
        .count();
    assert_eq!(books, 1);
}

/// §4: the flag prevents a second fill; manually outfitted subs and
/// campaigns with two owned subs get nothing; wrecks are filled.
#[test]
fn round_start_rules() {
    let p = prefabs(&start_items());
    let mut sim = sim_with(&p, &[&sub("S", r#"type="Player""#, START_SUB)], |_| {});
    let first = sim.place_initial_supplies(&test_mode(0));
    assert!(!first.start_items.is_empty());
    let second = sim.place_initial_supplies(&test_mode(0));
    assert!(second.start_items.is_empty() && second.passes.is_empty());

    let mut sim = sim_with(
        &p,
        &[&sub(
            "S",
            r#"type="Player" ismanuallyoutfitted="True""#,
            START_SUB,
        )],
        |_| {},
    );
    let r = sim.place_initial_supplies(&test_mode(0));
    assert!(r.start_items.is_empty() && r.passes.is_empty());
    assert!(!sim.initial_supplies_spawned(0));

    let mut sim = sim_with(
        &p,
        &[&sub(
            "S",
            r#"type="Player" initialsuppliesspawned="true""#,
            START_SUB,
        )],
        |_| {},
    );
    assert!(
        sim.place_initial_supplies(&test_mode(0))
            .start_items
            .is_empty()
    );

    let mut sim = sim_with(&p, &[&sub("S", r#"type="Player""#, START_SUB)], |_| {});
    let mut start = test_mode(0);
    start.owned_submarines = 2;
    let r = sim.place_initial_supplies(&start);
    assert!(r.start_items.is_empty() && r.passes.is_empty());

    // A player sub and a wreck: the wreck gets its own pass.
    let wreck = sub("W", r#"type="Wreck""#, "");
    let player = sub("S", r#"type="Player""#, START_SUB);
    let mut sim = sim_with(&p, &[&player, &wreck], |_| {});
    let r = sim.place_initial_supplies(&test_mode(0));
    let subs: Vec<Vec<usize>> = r.passes.iter().map(|(s, _)| s.clone()).collect();
    assert_eq!(subs, [vec![0], vec![1]]);
    assert!(sim.initial_supplies_spawned(1));
}

/// §4 step 3.2: the group is the sub and its docked subs of the same team.
#[test]
fn group_includes_docked_subs_of_the_same_team() {
    let p = prefabs(&start_items());
    let player = sub("S", r#"type="Player""#, START_SUB);
    let drone = sub("D", r#"type="Player""#, "");
    let outpost = sub("O", r#"type="Outpost""#, "");
    let mut sim = sim_with(&p, &[&player, &drone, &outpost], |w| {
        w.submarines[1].parent = Some(0);
        w.submarines[2].parent = Some(0);
    });
    let r = sim.place_initial_supplies(&test_mode(0));
    assert_eq!(r.passes[0].0, [0, 1]);
    assert!(sim.initial_supplies_spawned(1));
    assert!(!sim.initial_supplies_spawned(2));
}

/// §4 step 5: the start outpost is reseeded from its name, so the result
/// does not depend on the stream before.
#[test]
fn start_outpost_is_reseeded_from_its_name() {
    let p = prefabs(&trace_items());
    let run = |seed: i32| {
        let outpost = sub("O", r#"type="Outpost""#, TRACE_SUB);
        let mut sim = sim_with(&p, &[&outpost], |_| {});
        sim.reseed_synced(seed);
        let start = RoundStart {
            mode: SupplyMode::default(),
            level: Some(SupplyLevel {
                outpost_level: true,
                start_outpost: Some(0),
                start_outpost_name: "Port Smith".into(),
                friendly_outpost: true,
                ..SupplyLevel::default()
            }),
            owned_submarines: 1,
            ..RoundStart::default()
        };
        let r = sim.place_initial_supplies(&start);
        assert!(sim.initial_supplies_spawned(0));
        let again = sim.place_initial_supplies(&start);
        assert!(again.passes.is_empty());
        r.passes[0]
            .1
            .iter()
            .map(|&id| (id, ident(&sim, &p, id)))
            .collect::<Vec<_>>()
    };
    assert_eq!(run(1), run(99));
}

/// §9.1: regenerating one container fills it and the containers created in
/// it, without a pool shuffle.
#[test]
fn regenerate_one_container() {
    let p = prefabs(&trace_items());
    let mut sim = sim_with(&p, &[&sub("S", r#"type="Player""#, TRACE_SUB)], |_| {});
    let items = sim.regenerate_loot(EntityId(2), 0, 0.0, SupplyMode::default(), None);
    assert!(!items.is_empty());
    let cab = contents(&sim, &p, EntityId(2));
    assert!(cab.contains(&"testmask".to_owned()));
    let mask = content_ids(&sim, EntityId(2))
        .into_iter()
        .find(|&id| ident(&sim, &p, id) == "testmask")
        .unwrap();
    assert_eq!(contents(&sim, &p, mask), ["testtank"]);
    assert!(contents(&sim, &p, EntityId(4)).is_empty());
}

/// §9.2: suitable containers by kind, then cargo for the rest.
#[test]
fn spawn_in_suitable_containers() {
    let p = prefabs(&misc_items());
    let body = r#"
      <Item ID="2" name="" identifier="cab" rect="-100,0,32,32"/>
      <Item ID="3" name="" identifier="smallshelf" rect="0,0,32,32"/>"#;
    let mut sim = sim_with(&p, &[&sub("S", r#"type="Player""#, body)], |_| {});
    let (items, left) =
        sim.spawn_in_suitable_containers(&abyssal_sim::sim::supplies::SuitableSpawn {
            identifier: "fill".into(),
            amount: 3,
            sub: 0,
            priority_tag: None,
            fallback_tag: Some("cab".into()),
            spawn_in_crates: true,
        });
    // `fill` prefers the small shelf (primary, one slot), then the cab as
    // fallback (4 slots, unstackable).
    assert_eq!(items.len(), 3);
    assert_eq!(left, 0);
    assert_eq!(contents(&sim, &p, EntityId(3)), ["fill"]);
    assert_eq!(contents(&sim, &p, EntityId(2)), ["fill", "fill"]);
}

#[test]
fn value_draws_are_single_raw_draws() {
    let mut a = MtRandom::new(4).unwrap();
    let mut b = MtRandom::new(4).unwrap();
    let _ = value(&mut a);
    let _ = b.next_double();
    assert_eq!(a.raw(), b.raw());
}

/// Round start never stalls on absurd amounts: a start item entry of
/// 100 000 loose items is capped, and an element amount of a million ends
/// when the container is full.
#[test]
fn absurd_amounts_are_bounded() {
    let items = format!(
        r#"<Items>
  <Item identifier="shelf">{SPRITE}<ItemContainer capacity="2"/></Item>
  <Item identifier="pebble" maxstacksize="8" cargocontaineridentifier="">{SPRITE}<Pickable slots="Any"/>
    <PreferredContainer primary="shelf" amount="1000000"/></Item>
</Items>"#
    );
    let p = prefabs(&items);
    let sets = r#"<StartItems><ItemSet identifier="normal"><Item identifier="pebble" amount="100000"/></ItemSet></StartItems>"#;
    let sets = parse_start_item_sets(&Document::parse(sets).expect("sets").root);
    let body = r#"<WayPoint ID="9" x="0" y="0" spawn="Cargo"/><Item ID="2" name="" identifier="shelf" rect="0,0,32,32"/>"#;
    let mut sim = sim_with(&p, &[&sub("S", r#"type="Player""#, body)], |_| {});
    let started = std::time::Instant::now();
    let report = sim.place_initial_supplies(&RoundStart::test_mode(0, Arc::new(sets)));
    assert_eq!(report.start_items.len(), 1024);
    // Pebbles prefer the shelf as primary: the first 16 start items fill it
    // (2 slots × 8), the rest stay loose, and the pass finds it full.
    assert_eq!(contents(&sim, &p, EntityId(2)).len(), 16);
    assert_eq!(report.placed().count(), 0);
    assert!(started.elapsed().as_secs() < 30);
}
