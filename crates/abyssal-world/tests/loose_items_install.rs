// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Loose items on Humpback in open water, with the install's items: they
//! float, sink and drift, leave and enter the submarine, break in a hard
//! fall, and come back from a save (`docs/specs/physics.md` §6.5, §6.6,
//! §6.9). Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test
//! loose_items_install -- --ignored --nocapture`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use abyssal_core::collections::HashMap;
use std::collections::BTreeMap;
use std::time::Instant;

use abyssal_formats::save::archive::SubEntry;
use abyssal_formats::save::write::gzip;
use abyssal_physics::Vec2;
use abyssal_platform::GameInstall;
use abyssal_sim::sim::components::NO_SUB;
use abyssal_sim::sim::item_view::ItemPlace;
use abyssal_sim::sim::level::{LevelInfo, LevelSetup};
use abyssal_sim::sim::{EntityIndex, ItemCondition, Physics};
use abyssal_sim::{EntityId, EntityKind, SimOptions, Simulation, World};
use abyssal_world::campaign::capture::{ItemIndex, regenerate_sub};
use abyssal_world::campaign::live::Live;
use abyssal_world::round::RoundContent;
use abyssal_xml::Document;

#[path = "install/mod.rs"]
mod install;

fn text_of(name: &str) -> Vec<u8> {
    let install = GameInstall::discover(None).unwrap();
    let path = install.root.join(format!("Content/Submarines/{name}.sub"));
    abyssal_formats::save::inflate(&std::fs::read(path).unwrap()).unwrap()
}

/// A submarine in the middle of open water, no walls near.
fn submarine(content: &RoundContent, name: &str) -> (World, Simulation) {
    load(content, &text_of(name))
}

fn load(content: &RoundContent, text: &[u8]) -> (World, Simulation) {
    let doc = Document::parse(std::str::from_utf8(text).unwrap()).unwrap();
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &content.prefabs, [50_000.0, 50_000.0])
        .unwrap();
    let info = LevelInfo {
        width: 100_000.0,
        height: 100_000.0,
        params_height: 100_000.0,
        bottom: -50_000.0,
        initial_depth: None,
    };
    let sim = Simulation::with_level(
        &world,
        &content.prefabs,
        SimOptions::default(),
        Some(LevelSetup {
            info,
            bodies: &[],
            submarine_slots: &[],
            waypoints: &[],
        }),
    );
    (world, sim)
}

/// The world position of an item.
fn at(sim: &Simulation, id: EntityId) -> [f32; 2] {
    let s = sim.item_draw_state(id).unwrap();
    let o = sim
        .physics()
        .submarine_world_position(s.sub)
        .unwrap_or([0.0; 2]);
    let p = s.body.map_or_else(|| s.rect.center(), |b| b.position);
    [o[0] + p[0], o[1] + p[1]]
}

fn sub_of(sim: &Simulation, id: EntityId) -> usize {
    sim.item_draw_state(id).unwrap().sub
}

fn condition(sim: &Simulation, id: EntityId) -> f32 {
    let world = sim.world();
    let e = world.resource::<EntityIndex>().get(id).unwrap();
    world.get::<ItemCondition>(e).unwrap().value
}

fn throw(sim: &mut Simulation, id: EntityId, v: [f32; 2]) {
    let mut p = sim.world_mut().resource_mut::<Physics>();
    let body = p.0.body(id).unwrap();
    p.0.solver_mut()
        .set_linear_velocity(body, Vec2::new(v[0], v[1]))
        .unwrap();
}

fn ticks(sim: &mut Simulation, n: usize) {
    for _ in 0..n {
        sim.tick();
    }
}

/// A point of the submarine in the world.
fn place(sim: &Simulation, local: [f32; 2]) -> [f32; 2] {
    let o = sim.physics().submarine_world_position(0).unwrap();
    [o[0] + local[0], o[1] + local[1]]
}

/// The middle of Humpback's engine room (1392 × 256 px), whose hatch and
/// ducts are shut.
const ENGINE_ROOM: [f32; 2] = [-1400.0, 56.0];
const HALF_FULL: f32 = 1392.0 * 128.0;
/// Dugong's airlock (x −416…−176, y 152…392): a point beside its outer door
/// on the port side, and the middle of that door.
const AIRLOCK: [f32; 2] = [-380.0, 290.0];
const OUTER_DOOR: [f32; 2] = [-424.0, 256.0];

/// The height of the water's surface in the hull at a world point.
fn surface(world: &World, sim: &Simulation, p: [f32; 2]) -> f32 {
    let o = sim.physics().submarine_world_position(0).unwrap();
    let hull = world.submarines[0]
        .entities
        .iter()
        .find(|e| {
            matches!(e.kind, EntityKind::Hull(_)) && e.rect.contains([p[0] - o[0], p[1] - o[1]])
        })
        .unwrap();
    let water = sim.live_hull(hull.id).unwrap().water;
    o[1] + hull.rect.bottom() as f32 + water / hull.rect.w as f32
}

/// (a) In a flooded room an oxygen tank floats, a wrench sinks, and the
/// water that runs out through an open door takes the tank along.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn things_float_sink_and_drift_in_a_flooded_room() {
    let content = install::content();
    let (world, mut sim) = submarine(&content, "Humpback");
    let room = place(&sim, ENGINE_ROOM);
    // Some of it drains through the duct at x −1456 into the ballast tank;
    // what lies near is held there.
    assert!(sim.edit_water(room, HALF_FULL * 1.7));
    ticks(&mut sim, 60);
    let tank = sim
        .spawn_item_at("oxygentank", [room[0] + 400.0, room[1] - 90.0], Some(0))
        .unwrap();
    let wrench = sim
        .spawn_item_at("wrench", [room[0] + 500.0, room[1] - 20.0], Some(0))
        .unwrap();
    ticks(&mut sim, 900);
    let level = surface(&world, &sim, room);
    let (t, w) = (at(&sim, tank)[1] - level, at(&sim, wrench)[1] - level);
    let floor = place(&sim, [0.0, -72.0])[1] - level;
    eprintln!("against the surface: tank {t:.0} px, wrench {w:.0} px, floor {floor:.0} px");
    // Almost as heavy as water, it hangs its own height (33 px) below the
    // surface: 0.97 of it.
    assert!((-40.0..-24.0).contains(&t), "the tank floats: {t}");
    assert!(t - floor > 40.0, "off the floor");
    assert!(w - floor < 15.0, "the wrench lies on the floor: {w}");
    // The door to the central passage.
    let near_door = place(&sim, [-790.0, 0.0]);
    let drifter = sim.spawn_item_at("oxygentank", near_door, Some(0)).unwrap();
    ticks(&mut sim, 60);
    let before = at(&sim, drifter)[0];
    let door = place(&sim, [-696.0, 32.0]);
    let mut farthest = before;
    for _ in 0..600 {
        // Its own wiring shuts it again at once: hold it open.
        if sim.toggle_door_at(door, 20.0) == Some(false) {
            sim.toggle_door_at(door, 20.0);
        }
        sim.tick();
        farthest = farthest.max(at(&sim, drifter)[0]);
    }
    eprintln!(
        "the current took the tank {:.0} px along",
        farthest - before
    );
    assert!(farthest - before > 60.0, "{before} {farthest}");
}

/// (b) Through the open outer door of the flooded airlock a pushed wrench
/// goes out and sinks into the sea; one thrown at the door from outside
/// comes in, one let go there does not.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn things_go_out_and_in_through_the_airlock() {
    let content = install::content();
    let (_, mut sim) = submarine(&content, "Dugong");
    ticks(&mut sim, 30);
    let wrench = sim
        .spawn_item_at("wrench", place(&sim, AIRLOCK), Some(0))
        .unwrap();
    throw(&mut sim, wrench, [-6.0, 1.0]);
    ticks(&mut sim, 120);
    assert_eq!(sub_of(&sim, wrench), 0, "the closed door holds it");
    let door = place(&sim, OUTER_DOOR);
    assert_eq!(sim.toggle_door_at(door, 20.0), Some(true));
    ticks(&mut sim, 900);
    let wrench = sim
        .spawn_item_at("wrench", place(&sim, AIRLOCK), Some(0))
        .unwrap();
    throw(&mut sim, wrench, [-6.0, 1.0]);
    let mut last = at(&sim, wrench);
    let mut out = None;
    for t in 0..600 {
        sim.tick();
        let now = at(&sim, wrench);
        let step = (now[0] - last[0]).hypot(now[1] - last[1]);
        assert!(step < 30.0, "tick {t}: a jump of {step:.0} px");
        last = now;
        if out.is_none() && sub_of(&sim, wrench) == NO_SUB {
            out = Some((t, now));
        }
    }
    let (t, p) = out.unwrap_or_else(|| panic!("still in: {last:?}, door {door:?}"));
    eprintln!(
        "out after {t} ticks {:.0} px from the door, at the end {:.0} px below it",
        door[0] - p[0],
        door[1] - last[1]
    );
    // Dugong's hull juts out below the door.
    assert!(last[1] < door[1] - 60.0, "it sinks in the sea: {last:?}");
    assert_eq!(sub_of(&sim, wrench), NO_SUB);
    assert!(sim.physics().body(wrench).is_some(), "with a body");

    // The hull itself is solid for it, 8 px further on: it has to be past
    // that edge after one step.
    let outside = [door[0] - 16.0, door[1]];
    for (speed, comes_in) in [(20.0, true), (1.0, false)] {
        let id = sim.spawn_item_at("wrench", outside, None).unwrap();
        assert_eq!(sub_of(&sim, id), NO_SUB);
        throw(&mut sim, id, [speed, 0.5]);
        let inside = (0..60).find(|_| {
            sim.tick();
            sub_of(&sim, id) == 0
        });
        eprintln!(
            "thrown at {speed} m/s: in after {inside:?} ticks, {:?}",
            at(&sim, id)
        );
        assert_eq!(inside.is_some(), comes_in, "{speed} m/s");
    }
}

/// (c) Nitroglycerin (tolerance 6 m/s) stands a short fall and blows up
/// after a long one.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn explosives_feel_a_hard_fall() {
    let content = install::content();
    // The command room is 256 px high, the engine room too.
    let fall = |height: f32, speed: f32| {
        let (_, mut sim) = submarine(&content, "Humpback");
        ticks(&mut sim, 61);
        let floor = place(&sim, [1100.0, -50.0]);
        let id = sim
            .spawn_item_at("nitroglycerin", [floor[0], floor[1] + height], Some(0))
            .unwrap();
        throw(&mut sim, id, [0.0, -speed]);
        let mut blasts = 0;
        for _ in 0..120 {
            sim.tick();
            blasts += sim
                .take_weapon_events()
                .iter()
                .filter(|e| matches!(e, abyssal_sim::sim::weapons::WeaponEvent::Exploded(_)))
                .count();
        }
        let left = sim.item_draw_state(id).map(|_| condition(&sim, id));
        (left, blasts)
    };
    let soft = fall(30.0, 0.0);
    let hard = fall(180.0, 4.0);
    eprintln!("(condition, explosions): soft {soft:?}, hard {hard:?}");
    assert_eq!(soft, (Some(100.0), 0));
    assert!(hard.1 > 0 && hard.0.is_none_or(|c| c <= 0.0), "{hard:?}");
}

fn write(content: &RoundContent, world: &World, sim: &Simulation, text: &[u8]) -> Vec<u8> {
    let items = ItemIndex::new(sim.item_saves());
    let tags = |id: &str| {
        content
            .prefabs
            .item(id)
            .and_then(|i| content.prefabs.items.get(i))
            .map(|p| p.tags.clone())
            .unwrap_or_default()
    };
    let entry = SubEntry {
        name: "Dugong".to_owned(),
        entry_name: "Dugong.sub".to_owned(),
        data: gzip(text),
    };
    let live = Live::new(sim, &content.prefabs);
    let made = regenerate_sub(
        &entry,
        &world.submarines,
        0,
        &items,
        &HashMap::default(),
        Some(&content.prefabs),
        &tags,
        &mut |mut doc| live.write(&mut doc),
    )
    .unwrap();
    abyssal_formats::save::inflate(&made.entry.data).unwrap()
}

/// How many of each kind the submarine holds, loose and stowed.
fn census(content: &RoundContent, sim: &Simulation) -> BTreeMap<(String, bool), usize> {
    let mut out = BTreeMap::new();
    for s in sim.item_draw_states() {
        if s.sub != 0 {
            continue;
        }
        let kind = content.prefabs.items[s.prefab].identifier.clone();
        let loose = s.place == ItemPlace::Free;
        *out.entry((kind, loose)).or_default() += 1;
    }
    out
}

/// (d) What floats, lies about and is stowed is in the save once, where it
/// was; what went into the sea is not.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_save_keeps_every_thing_once() {
    let content = install::content();
    let text = text_of("Dugong");
    let (world, mut sim) = load(&content, &text);
    let room = world.submarines[0]
        .entities
        .iter()
        .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
        .map(|e| e.rect)
        .max_by_key(|r| r.w * r.h)
        .unwrap();
    let middle = place(&sim, room.center());
    assert!(sim.edit_water(middle, (room.w * room.h / 2) as f32));
    let kinds = ["oxygentank", "wrench", "plastic", "antibleeding1", "copper"];
    let mut inside = Vec::new();
    for n in 0..40 {
        let x = middle[0] + room.w as f32 * (n as f32 / 40.0 - 0.5) * 0.8;
        let p = [x, middle[1] + 40.0];
        inside.push(sim.spawn_item_at(kinds[n % 5], p, Some(0)).unwrap());
    }
    let hold = sim
        .spawn_item_at("metalcrate", [middle[0], middle[1] + 80.0], Some(0))
        .unwrap();
    for _ in 0..3 {
        sim.spawn_item_in_container(hold, 0, "copper").unwrap();
    }
    let sea = sim
        .spawn_item_at("steel", place(&sim, [0.0, 2000.0]), None)
        .unwrap();
    // One goes out by itself.
    let door = place(&sim, OUTER_DOOR);
    assert_eq!(sim.toggle_door_at(door, 20.0), Some(true));
    ticks(&mut sim, 900);
    let lost = sim
        .spawn_item_at("titanium", place(&sim, AIRLOCK), Some(0))
        .unwrap();
    throw(&mut sim, lost, [-6.0, 1.0]);
    ticks(&mut sim, 120);
    assert_eq!(sub_of(&sim, sea), NO_SUB);
    assert_eq!(sub_of(&sim, lost), NO_SUB, "{:?}", at(&sim, lost));

    let before = census(&content, &sim);
    let saved = write(&content, &world, &sim, &text);
    let (world2, sim2) = load(&content, &saved);
    let after = census(&content, &sim2);
    assert_eq!(before, after);
    // Where they were.
    let places = |sim: &Simulation, kind: &str| {
        let prefab = sim.prefab_index(kind).unwrap();
        let mut v: Vec<[i32; 2]> = sim
            .item_draw_states()
            .iter()
            .filter(|s| s.prefab == prefab && s.sub == 0 && s.place == ItemPlace::Free)
            .map(|s| {
                let p = s.body.map_or_else(|| s.rect.center(), |b| b.position);
                [p[0].round() as i32, p[1].round() as i32]
            })
            .collect();
        v.sort_unstable();
        v
    };
    for kind in kinds {
        let (a, b) = (places(&sim, kind), places(&sim2, kind));
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            assert!(
                (x[0] - y[0]).abs() <= 2 && (x[1] - y[1]).abs() <= 2,
                "{kind}: {x:?} {y:?}"
            );
        }
    }
    eprintln!(
        "{} things of {} kinds kept",
        after.values().sum::<usize>(),
        after.len()
    );
    // Once more, untouched: nothing is added by loading.
    let again = write(&content, &world2, &sim2, &saved);
    let (_, sim3) = load(&content, &again);
    assert_eq!(census(&content, &sim3), before);
}

/// Things let go at hand height every 48 px along every room stay aboard
/// and come to rest (`docs/specs/physics.md` §6.9.3).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn things_let_go_stay_on_the_floor() {
    let content = install::content();
    let mut lost = BTreeMap::new();
    for name in ["Humpback", "Dugong", "Remora"] {
        for kind in ["metalcrate", "oxygentank", "wrench", "revolverround"] {
            let (world, mut sim) = submarine(&content, name);
            let mut dropped = Vec::new();
            for e in &world.submarines[0].entities {
                let r = e.rect;
                if !matches!(e.kind, EntityKind::Hull(_)) || r.h < 160 {
                    continue;
                }
                for (n, x) in (r.x + 60..r.x + r.w - 60).step_by(48).enumerate() {
                    let height = 90.0 + (n % 5) as f32 * 3.0;
                    let p = place(&sim, [x as f32, r.bottom() as f32 + height]);
                    dropped.push(sim.spawn_item_at(kind, p, Some(0)).unwrap());
                }
            }
            ticks(&mut sim, 300);
            let out = dropped
                .iter()
                .filter(|&&i| sub_of(&sim, i) == NO_SUB)
                .count();
            eprintln!("{name}: {out} of {} {kind} out", dropped.len());
            *lost.entry(kind).or_insert(0) += out;
        }
    }
    assert!(lost.values().all(|&n| n == 0), "{lost:?}");
}

/// 400 loose items in the rooms, a third of the rooms half full of water,
/// and 100 in the sea: the time of a tick with and without them.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn many_loose_items_cost_little() {
    let content = install::content();
    let run = |items: usize| {
        let (world, mut sim) = submarine(&content, "Humpback");
        let hulls: Vec<_> = world.submarines[0]
            .entities
            .iter()
            .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
            .collect();
        let o = sim.physics().submarine_world_position(0).unwrap();
        for (n, h) in hulls.iter().enumerate() {
            if n % 3 == 0 {
                let c = h.rect.center();
                sim.edit_water(
                    [o[0] + c[0], o[1] + c[1]],
                    h.rect.w as f32 * h.rect.h as f32 / 2.0,
                );
            }
        }
        let kinds = ["wrench", "oxygentank", "antibleeding1", "plastic", "copper"];
        let mut made = Vec::new();
        for n in 0..items {
            let kind = kinds[n % kinds.len()];
            let (p, sub) = if n % 5 == 4 {
                (
                    [
                        o[0] - 4000.0 + (n * 16) as f32,
                        o[1] + 2500.0 + (n % 7) as f32 * 60.0,
                    ],
                    None,
                )
            } else {
                let r = hulls[n % hulls.len()].rect;
                let x = r.x as f32 + r.w as f32 * (0.1 + 0.8 * (n as f32 * 0.618).fract());
                let y = r.y as f32 - r.h as f32 * (0.2 + 0.6 * (n as f32 * 0.414).fract());
                ([o[0] + x, o[1] + y], Some(0))
            };
            made.push(sim.spawn_item_at(kind, p, sub).unwrap());
        }
        for _ in 0..60 {
            sim.tick();
        }
        let t = Instant::now();
        for _ in 0..600 {
            sim.tick();
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / 600.0;
        (
            ms,
            made.iter()
                .filter(|&&i| sim.item_draw_state(i).is_some())
                .count(),
        )
    };
    for round in 0..2 {
        let (empty, _) = run(0);
        let (full, left) = run(500);
        eprintln!("round {round}: {empty:.3} ms a tick empty, {full:.3} ms with 500 items");
        assert_eq!(left, 500);
    }
}
