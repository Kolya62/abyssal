// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The resource stage on a fixture level with made-up resources
//! (`docs/specs/level-resources.md` §5–§8).

use std::sync::Arc;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_core::random::string_to_int;
use abyssal_sim::EntityId;
use abyssal_xml::Document;

use super::tests::{check_after, content, count, data, streams};
use super::*;

const ITEMS: &str = r#"<Items>
  <Item identifier="oreone" tags="ore" scale="0.5">
    <Sprite texture="a.png" sourcerect="0,0,100,80"/>
    <Body radius="40" width="20"/>
    <LevelResource deattachduration="4" randomoffsetfromwall="80">
      <Commonness commonness="1" abyss="1"/>
    </LevelResource>
    <Holdable attachable="true" reattachable="false" aimpos="0,0"/>
  </Item>
  <Item identifier="oretwo" tags="ore" scale="0.5">
    <Sprite texture="a.png" sourcerect="0,0,100,80"/>
    <Body radius="25"/>
    <LevelResource><Commonness commonness="0.2" cave="0"/></LevelResource>
    <Holdable attachable="true"/>
  </Item>
  <Item identifier="leafone" tags="plant" scale="0.5">
    <Sprite texture="a.png" sourcerect="0,0,60,60"/>
    <Body radius="25"/>
    <LevelResource><Commonness commonness="1" cave="0.5"/></LevelResource>
    <Holdable attachable="true"/>
  </Item>
  <Item identifier="crystal">
    <Sprite texture="a.png" sourcerect="0,0,200,200"/>
    <Body width="100" height="100" bodytype="Static"/>
    <LevelResource>
      <Commonness leveltype="testbiome" fixedquantity="true" clusterquantity="3" clustersize="1"/>
    </LevelResource>
  </Item>
  <Item identifier="bodiless">
    <Sprite texture="a.png" sourcerect="0,0,20,20"/>
    <LevelResource><Commonness commonness="1"/></LevelResource>
    <Holdable attachable="true"/>
  </Item>
  <Item identifier="rock"><Sprite texture="a.png" sourcerect="0,0,20,20"/></Item>
</Items>"#;

fn prefabs() -> MapPrefabs {
    let doc = Document::parse(ITEMS).expect("fixture");
    let none = |_: &str| -> Option<std::path::PathBuf> { None };
    MapPrefabs::build(&[PrefabFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }])
}

fn build(
    prefabs: &MapPrefabs,
    seed: &str,
    tweak: impl FnOnce(&mut LevelGenerationParams),
) -> (Level, Vec<rng::Draw>, abyssal_sim::World) {
    let c = content();
    let mut d = data(&c, seed, "smallbasic");
    let mut p = (*d.params).clone();
    p.resource_interval_range = IPoint::new(3000, 5000);
    p.cave_resource_interval_range = IPoint::new(1500, 2500);
    p.abyss_resource_clusters_min = 2;
    p.abyss_resource_clusters_max = 2;
    p.resource_spawn_chance = 0.8;
    p.item_count = 40;
    tweak(&mut p);
    d.params = Arc::new(p);
    let outposts = abyssal_content::outposts::OutpostContent::default();
    let rc = RoundContent {
        level: &c,
        prefabs,
        outposts: &outposts,
        unnamed_sub_name: "Unnamed",
        level_objects: None,
    };
    let mut world = abyssal_sim::World::new();
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, seed, false);
    rng.enable_trace();
    let built = round::build_level_with(&rc, &RoundRequest::new(&d), &mut world, &mut rng)
        .expect("fixture level");
    let trace = rng.take_trace();
    (built.level, trace, world)
}

fn draws(trace: &[rng::Draw]) -> usize {
    trace
        .iter()
        .filter(|d| d.tag.starts_with("resources."))
        .count()
}

#[test]
fn every_draw_of_the_stage_is_accounted_for() {
    let prefabs = prefabs();
    for seed in ["a", "testseed", "1537834231"] {
        let (level, trace, world) = build(&prefabs, seed, |_| {});
        let c = &level.contents;
        // The stage starts with a reseed, so its check value follows from
        // its number of draws alone.
        assert_eq!(
            level.checks.get(CheckStage::GenerateItems),
            check_after(string_to_int(seed), draws(&trace)),
            "{seed}"
        );
        // Per placed cluster of n items: n − 1 overlaps, a start and a wall
        // offset for each item (§6.1).
        assert!(c.items.len() > 10, "{seed}: {} items", c.items.len());
        assert_eq!(count(&trace, "resources.wall_offset"), c.items.len());
        let clusters = count(&trace, "resources.start");
        assert_eq!(count(&trace, "resources.overlap"), c.items.len() - clusters);
        // Ids: the next free ones, in creation order, all taken.
        for w in c.items.windows(2) {
            assert_eq!(w[0].id.0 + 1, w[1].id.0);
        }
        assert!(c.items.iter().all(|i| world.ids.contains(i.id)));
        // Fixed ones first, then the abyss, then the path points up to the
        // cap.
        let id = |i: &LevelItem| prefabs.items[i.prefab].identifier.as_str();
        let crystals = c.items.iter().take_while(|i| id(i) == "crystal").count();
        assert_eq!(crystals, 3);
        assert!(c.items[..crystals].iter().all(|i| !i.attached));
        assert!(c.items[crystals..].iter().all(|i| i.attached));
        let abyss: usize = c.abyss_resources.iter().map(|a| a.items.len()).sum();
        let path: usize = c
            .path_points
            .iter()
            .flat_map(|p| &p.clusters)
            .map(|a| a.items.len())
            .sum();
        assert_eq!(crystals + abyss + path, c.items.len());
        assert!(path <= 40);
        // What cannot attach is reported and left out.
        assert!(
            !c.items
                .iter()
                .any(|i| id(i) == "bodiless" || id(i) == "rock")
        );
        assert!(level.warnings.iter().any(|w| w.contains("bodiless")));
    }
}

#[test]
fn clusters_keep_to_their_places() {
    let prefabs = prefabs();
    let (level, _, _) = build(&prefabs, "testseed", |_| {});
    let c = &level.contents;
    let geo = &level.geometry;
    let mut edges = abyssal_core::collections::HashSet::default();
    let mut filled = 0;
    for p in &c.path_points {
        assert!(p.has_resources || p.clusters.is_empty());
        assert!(p.clusters.len() <= 4);
        filled += p.clusters.len();
        // One family per point: ores or plants.
        let tags: Vec<&str> = p
            .clusters
            .iter()
            .flat_map(|k| &k.items)
            .flat_map(|&i| &prefabs.items[c.items[i].prefab].tags)
            .map(String::as_str)
            .collect();
        assert!(tags.windows(2).all(|w| w[0] == w[1]), "{tags:?}");
        for k in &p.clusters {
            assert!(edges.insert(k.location.edge), "an edge is used once");
            assert!(k.location.centre.y >= level.abyss.start as f32);
            let e = &geo.edges[k.location.edge];
            assert!(e.solid && !e.outside_level);
        }
        // Only the first cluster has to lie on the point's own tunnel.
        if let Some(k) = p.clusters.first() {
            let e = &geo.edges[k.location.edge];
            assert!(match p.tunnel_type {
                TunnelType::MainPath => e.next_to_main_path,
                TunnelType::SidePath => e.next_to_side_path,
                TunnelType::Cave => e.next_to_cave,
            });
        }
    }
    assert!(filled > 0);
    for k in &c.abyss_resources {
        assert!(k.location.centre.y <= level.abyss.start as f32);
        assert!(edges.insert(k.location.edge));
        assert!((3..=6).contains(&k.items.len()));
    }
    // Every item sits in front of its wall, close to it: at most the body
    // extent and half the random offset (17.5 + 40 px) and a truncation.
    for k in level.resource_clusters() {
        let e = &geo.edges[k.location.edge];
        let n = geo.edge_normal(k.location.edge, Some(k.location.cell));
        for &i in &k.items {
            let r = c.items[i].rect.center();
            let d = (Vec2::new(r[0], r[1]) - e.p1).dot(n);
            assert!((-32.0..=60.0).contains(&d), "{d}");
        }
    }
}

#[test]
fn no_resources_still_makes_path_points() {
    let prefabs = prefabs();
    let (level, trace, _) = build(&prefabs, "a", |p| p.item_count = 0);
    let c = &level.contents;
    assert!(!c.path_points.is_empty());
    assert!(c.path_points.iter().all(|p| p.clusters.is_empty()));
    assert_eq!(count(&trace, "resources.path_prefab"), 0);
    // Fixed and abyss ones do not count against the cap.
    assert!(!c.items.is_empty() && !c.abyss_resources.is_empty());
    let ids: Vec<EntityId> = c.items.iter().map(|i| i.id).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]));
}
