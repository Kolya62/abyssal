// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wrecks, their Thalamus and the beacon station on a fixture level with
//! made-up submarines (`docs/specs/level-ruins-wrecks.md` §3–§5, §7).

use std::sync::Arc;

use abyssal_content::level_subs::{LevelSubFile, WreckAiConfig};
use abyssal_content::outposts::OutpostContent;
use abyssal_content::outposts::modules::{SubFile, sort_by_numeric_id};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_core::random::string_to_int;
use abyssal_sim::EntityKind;
use abyssal_xml::Document;

use super::tests::{check_after, content, count, data, streams};
use super::*;

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" resizehorizontal="true"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
  <flesh identifier="flesh" tags="blobback" category="Thalamus"><Sprite texture="w.png" sourcerect="0,0,16,16" depth="0.8"/></flesh>
</prefabs>"#;

const ITEMS: &str = r#"<Items>
  <Item identifier="gun" category="Thalamus" tags="turret"><Sprite texture="a.png" sourcerect="0,0,40,40"/><Turret/></Item>
  <Item identifier="loader" category="Thalamus"><Sprite texture="a.png" sourcerect="0,0,40,40"/>
    <ItemContainer capacity="2"><Containable items="spike"/></ItemContainer></Item>
  <Item identifier="spike" tags="blob"><Sprite texture="a.png" sourcerect="0,0,10,10"/></Item>
  <Item identifier="badspike" tags="spike,blob"><Sprite texture="a.png" sourcerect="0,0,10,10"/></Item>
  <Item identifier="organ" category="Thalamus" tags="blobspawner"><Sprite texture="a.png" sourcerect="0,0,40,40"/></Item>
  <Item identifier="mind" tags="blob,blobbrain" scale="0.5"><Sprite texture="a.png" sourcerect="0,0,200,200"/></Item>
  <Item identifier="lamp"><Sprite texture="a.png" sourcerect="0,0,20,20"/></Item>
</Items>"#;

/// Three rooms in a row, 600 × 300 each, on a floor.
const WRECK: &str = r#"<Submarine name="Old" gameversion="1.15.40.0" type="Wreck" WreckContainsThalamus="Yes">
  <Hull ID="1" rect="-900,150,600,300"/>
  <Hull ID="2" rect="-300,150,600,300"/>
  <Hull ID="3" rect="300,150,600,300" water="90000"/>
  <Structure ID="4" name="" identifier="wall" rect="-900,-150,1800,16" crushdepth="3500"/>
  <Item ID="5" name="" identifier="gun" rect="-700,100,40,40" linked="6" conditionpercentage="10"/>
  <Item ID="6" name="" identifier="loader" rect="-600,100,40,40" conditionpercentage="0"/>
  <Item ID="7" name="" identifier="organ" rect="-500,100,40,40" LayerHidden="x"/>
  <Item ID="8" name="" identifier="lamp" rect="0,100,20,20"/>
  <WayPoint ID="9" x="0" y="0" spawn="Corpse"/>
</Submarine>"#;

fn file(name: &str, xml: &str) -> LevelSubFile {
    let doc = Document::parse(xml).expect("sub");
    LevelSubFile::new(SubFile::new(
        format!("{name}.sub").into(),
        0,
        Arc::new(doc.root),
    ))
}

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<std::path::PathBuf> { None };
    let (s, i) = (
        Document::parse(STRUCTURES).expect("structures"),
        Document::parse(ITEMS).expect("items"),
    );
    let part = |root, kind| PrefabFile {
        root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind,
    };
    MapPrefabs::build(&[
        part(&s.root, PrefabKind::Structure),
        part(&i.root, PrefabKind::Item),
    ])
}

struct Built {
    level: Level,
    world: abyssal_sim::World,
    trace: Vec<rng::Draw>,
    prefabs: MapPrefabs,
}

fn build(
    seed: &str,
    thalamus: f32,
    change: impl FnOnce(&mut OutpostContent, &mut RoundRequest<'_>),
) -> Built {
    let c = content();
    let mut d = data(&c, seed, "smallbasic");
    let mut p = (*d.params).clone();
    p.thalamus_probability = thalamus;
    p.wreck_flooding_hull_min_water_percentage = 0.25;
    p.wreck_flooding_hull_max_water_percentage = 0.5;
    p.wreck_hull_flooding_chance = 1.0;
    p.ruin_count = 0;
    p.cave_count = 0;
    d.params = Arc::new(p);
    // Wide enough for a place 14 000 px away from both ends.
    d.size = (100_000, 40_000);
    let prefabs = prefabs();
    let mut outposts = OutpostContent::default();
    outposts.level_subs.wrecks = vec![file("Old", WRECK)];
    let ai = Document::parse(
        r#"<WreckAIConfig Entity="blob" Brain="blobbrain" Spawner="blobspawner"
             BrainRoomBackground="blobback" ForbiddenAmmunition="badspike"/>"#,
    )
    .expect("config");
    outposts.level_subs.wreck_ai = vec![Arc::new(WreckAiConfig::parse(&ai.root))];
    let mut req = RoundRequest::new(&d);
    change(&mut outposts, &mut req);
    let rc = RoundContent {
        level: &c,
        prefabs: &prefabs,
        outposts: &outposts,
        unnamed_sub_name: "Unnamed",
        level_objects: None,
    };
    let mut world = abyssal_sim::World::new();
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, seed, false);
    rng.enable_trace();
    let built = round::build_level_with(&rc, &req, &mut world, &mut rng).expect("fixture level");
    let trace = rng.take_trace();
    Built {
        level: built.level,
        world,
        trace,
        prefabs,
    }
}

/// A seed where the fixture wreck finds a place.
fn placed(thalamus: f32) -> Built {
    ["a", "testseed", "1537834231", "b", "c", "d"]
        .into_iter()
        .map(|s| build(s, thalamus, |_, _| {}))
        .find(|b| !b.level.contents.wrecks.is_empty())
        .expect("one of the seeds takes the wreck")
}

fn water(b: &Built, k: usize) -> f32 {
    let sub = &b.world.submarines[b.level.contents.wrecks[0].submarine];
    sub.entities
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Hull(h) => Some(h.water / (e.rect.w * e.rect.h) as f32),
            _ => None,
        })
        .nth(k)
        .expect("hull")
}

#[test]
fn a_wreck_rests_on_the_ground_away_from_the_ends() {
    let b = placed(0.0);
    let w = &b.level.contents.wrecks[0];
    let sub = &b.world.submarines[w.submarine];
    assert_eq!((w.file.as_str(), sub.sub_type.as_str()), ("Old", "Wreck"));
    let p = Vec2::new(sub.position[0], sub.position[1]);
    for end in [b.level.start, b.level.end] {
        assert!(p.distance(end.to_vec2()) >= sub_on_path::MIN_DISTANCE * 1.414);
    }
    assert!(
        b.level
            .positions_of_interest
            .iter()
            .any(|q| { q.position_type == PositionType::Wreck && q.position == p.trunc() })
    );
    // A wall lies within the submarine's height below its floor.
    let under = p - Vec2::new(0.0, 300.0);
    assert!(
        b.level.is_inside_wall(under) || !b.level.too_close_cells(under, 400.0).is_empty(),
        "nothing under the wreck at {p:?}"
    );
    // No Thalamus: its items are gone and their ids are free.
    assert!(w.thalamus.is_none());
    let left: Vec<&str> = sub
        .entities
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Item(i) => Some(b.prefabs.items[i.prefab].identifier.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(left, ["lamp"]);
    let taken = sub.entities.len();
    assert_eq!(taken, 6);
    // §4.4 step 2: dry rooms get 25–50 %, the third keeps its half.
    assert!((0.25..=0.5).contains(&water(&b, 0)));
    assert!((0.25..=0.5).contains(&water(&b, 1)));
    assert_eq!(water(&b, 2), 0.5);
    assert_eq!(count(&b.trace, "wrecks.flood"), 2);
    // §4.5: its walls hold 1000 m more than its depth.
    let depth = b.level.real_world_depth(p.y, None);
    assert_eq!(
        b.world.crush_depth(w.submarine, &b.prefabs),
        (depth + 1000.0).max(b.level.real_world_depth(0.0, None) + 1000.0)
    );
}

#[test]
fn a_thalamus_grows_in_a_wreck() {
    let b = placed(1.0);
    let w = &b.level.contents.wrecks[0];
    let sub = &b.world.submarines[w.submarine];
    let t = w.thalamus.as_ref().expect("a Thalamus");
    let brain = sub.entity(t.brain.expect("brain")).expect("entity");
    // The first room holds an organ, the third is as good as the second but
    // farther from the middle: both can be drawn, the first never.
    let room = sub
        .entities
        .iter()
        .position(|e| matches!(e.kind, EntityKind::Hull(_)) && e.rect.contains(brain.rect.center()))
        .expect("room");
    assert!(room == 1 || room == 2, "room {room}");
    assert_eq!(water(&b, room), 1.0, "the brain's room is flooded");
    assert_eq!(water(&b, 0), 1.0, "the organ's room is flooded");
    // Gun, loader, organ, two spikes of the loader and the brain; the
    // forbidden kind is never chosen.
    assert_eq!(t.turrets.len(), 1);
    assert_eq!(t.organs.len(), 1);
    assert_eq!(count(&b.trace, "thalamus.ammo"), 2);
    let names: Vec<&str> = t
        .items
        .iter()
        .filter_map(|&i| match &sub.entity(i)?.kind {
            EntityKind::Item(i) => Some(b.prefabs.items[i.prefab].identifier.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["gun", "loader", "organ", "spike", "spike", "mind"]);
    let EntityKind::Item(loader) = &sub.entity(t.items[1]).expect("loader").kind else {
        panic!("not an item");
    };
    assert_eq!(loader.condition, 100.0, "repaired with the turret");
    assert!(loader.contained.iter().all(|s| s.len() == 1));
    // The background covers the room, a little in front.
    let back = sub.entity(t.structures[0]).expect("background");
    assert_eq!(back.rect, sub.entities[room].rect);
    assert_eq!(back.sprite_depth, Some(0.8 - 0.01));
}

#[test]
fn missions_and_the_difficulty_choose_the_wrecks() {
    // Nothing fits: no wrecks and no draws.
    let b = build("a", 0.0, |o, _| {
        o.level_subs.wrecks[0].min_difficulty = 60.0;
    });
    assert!(b.level.contents.wrecks.is_empty());
    assert_eq!(count(&b.trace, "wrecks.count"), 0);
    // A forced wreck goes first even when it does not fit.
    let b = build("a", 0.0, |o, r| {
        let mut other = file("Other", WRECK);
        other.min_difficulty = 60.0;
        o.level_subs.wrecks.push(other);
        r.wrecks.forced = Some("other".to_owned());
    });
    assert!(b.level.contents.wrecks.iter().all(|w| w.file == "Other"));
    // A mission that needs a Thalamus gets one without the chance.
    let seeds = ["a", "testseed", "1537834231", "b", "c", "d"];
    let b = seeds
        .into_iter()
        .map(|s| build(s, 0.0, |_, r| r.wrecks.thalamus = true))
        .find(|b| !b.level.contents.wrecks.is_empty())
        .expect("a place");
    assert!(b.level.contents.wrecks[0].thalamus.is_some());
}

#[test]
fn the_beacon_station_is_drawn_only_when_wanted() {
    let station = |o: &mut OutpostContent| {
        o.level_subs.wrecks.clear();
        let mut subs: Vec<SubFile> = ["One", "Two", "Three"]
            .into_iter()
            .map(|n| file(n, WRECK).file)
            .collect();
        assert!(sort_by_numeric_id(&mut subs).is_none());
        o.level_subs.beacons = subs.into_iter().map(LevelSubFile::new).collect();
        // One of them is for missions only.
        o.level_subs.beacons[1].mission_tags = vec!["special".to_owned()];
    };
    let b = build("a", 0.0, |o, _| station(o));
    assert!(b.level.contents.beacon.is_none());
    assert_eq!(count(&b.trace, "beacon.file"), 0);
    assert_eq!(
        b.level.checks.get(CheckStage::TopAndBottom),
        check_after(string_to_int("a"), 0)
    );
    let mut found = 0;
    for seed in ["a", "testseed", "1537834231", "b", "c", "d"] {
        let b = build(seed, 0.0, |o, r| {
            station(o);
            r.beacon.required = true;
            r.beacon.in_middle = true;
        });
        assert_eq!(count(&b.trace, "beacon.file"), 1);
        // In the middle there is no shuffle: only the pick is drawn, unless
        // the waypoints are shuffled again after 90 attempts.
        assert_eq!(
            b.level.checks.get(CheckStage::TopAndBottom),
            check_after(string_to_int(seed), 1),
            "{seed}"
        );
        match &b.level.contents.beacon {
            Some(s) => {
                found += 1;
                assert_ne!(s.file, b.level.warnings.join(""), "a name");
                let sub = &b.world.submarines[s.submarine];
                assert_eq!(sub.sub_type, "BeaconStation");
            }
            None => assert!(b.level.contents.beacon_failed),
        }
    }
    assert!(found > 0);
}
