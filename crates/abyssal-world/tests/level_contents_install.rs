// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level contents over the vanilla level generation parameter sets
//! (`docs/specs/level-resources.md`, `docs/specs/level-ruins-wrecks.md`).
//! Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test level_contents_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

mod install;

use std::sync::Arc;
use std::time::Instant;

use abyssal_core::random::{MtRandom, SyncedStreams};
use abyssal_sim::sim::EntityOrder;
use abyssal_sim::sim::characters::Character;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::{EntityId, EntityKind, SimOptions, Simulation, World};
use abyssal_world::level::data::{RandomRequest, create_random};
use abyssal_world::level::{
    BuiltLevel, LevelData, LevelLocation, LevelRng, MainSubPlacement, RoundRequest, build_level,
};
use abyssal_world::round::RoundContent;
use abyssal_world::round::level::{RoundLevel, build_simulation, populate};

fn streams() -> SyncedStreams {
    SyncedStreams {
        synced: MtRandom::from_u32(7),
        client_only: Some(MtRandom::from_u32(7)),
    }
}

/// The level data of a parameter set in its first biome.
fn data(c: &RoundContent, params: &str, seed: &str, difficulty: f32) -> LevelData {
    let set = c
        .map
        .level
        .params_by_numeric_id()
        .into_iter()
        .find(|p| p.identifier.eq_ignore_ascii_case(params))
        .cloned()
        .unwrap_or_else(|| panic!("no level parameters {params}"));
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, seed, true);
    create_random(
        &c.map.level,
        &mut rng,
        &RandomRequest {
            seed: seed.to_owned(),
            difficulty: Some(difficulty),
            biome: set.biomes.first().cloned().unwrap_or_default(),
            params: Some(Arc::clone(&set)),
            ..RandomRequest::default()
        },
        &mut Vec::new(),
    )
    .unwrap_or_else(|e| panic!("{params}: {e}"))
}

/// Builds a level with Humpback as the main submarine.
fn build(c: &RoundContent, data: &LevelData, mirror: bool) -> (BuiltLevel, World, f64) {
    build_with(c, data, mirror, |_| {})
}

/// The same with changed wishes.
fn build_with(
    c: &RoundContent,
    data: &LevelData,
    mirror: bool,
    change: impl FnOnce(&mut RoundRequest<'_>),
) -> (BuiltLevel, World, f64) {
    let install = abyssal_platform::GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let humpback = abyssal_formats::sub_file::read_submarine_file(
        &install.root.join("Content/Submarines/Humpback.sub"),
    )
    .expect("humpback")
    .root;
    let mut world = World::new();
    let sub = world
        .load_submarine(&humpback, &c.prefabs, [0.0, 1_000_000.0])
        .expect("humpback loads");
    let mut req = RoundRequest::new(data);
    req.mirror = mirror;
    req.main_sub = Some(sub);
    req.place_main_sub = MainSubPlacement::Start { dock: true };
    let loc = LevelLocation {
        location_type: "outpost".to_owned(),
        has_outpost: true,
        ..LevelLocation::default()
    };
    req.start_location = Some(loc.clone());
    req.end_location = Some(loc);
    change(&mut req);
    let content = abyssal_world::level::RoundContent {
        level: &c.map.level,
        prefabs: &c.prefabs,
        outposts: &c.outposts,
        unnamed_sub_name: "Unnamed",
        level_objects: c.level_objects.as_deref(),
    };
    let t = Instant::now();
    let built = build_level(&content, &req, &mut world, &mut streams()).expect("level builds");
    (built, world, t.elapsed().as_secs_f64() * 1000.0)
}

/// Prints every check value of the vanilla parameter sets, to compare two
/// versions of the generator.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn check_values_dump() {
    let c = install::content();
    let mut total = 0.0;
    for p in c.map.level.params_by_numeric_id() {
        for (seed, mirror) in [("a", false), ("testseed", true)] {
            let d = data(&c, &p.identifier, seed, 50.0);
            let (built, _, ms) = build(&c, &d, mirror);
            total += ms;
            eprintln!(
                "CHECK {} {seed} beacon {} {:?}",
                p.identifier, d.has_beacon_station, built.level.checks
            );
        }
    }
    eprintln!("TOTAL {total:.0} ms");
}

/// Resources on every vanilla parameter set (`level-resources.md` §5): the
/// clusters keep the rules, abyss and cap counts match, piezo crystals grow
/// only in the Great Sea, and only what the biome's table lists appears.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn resources_follow_the_tables() {
    use abyssal_content::prefabs::level_resource::ResourcePlacement;
    use abyssal_world::level::LevelType;
    let c = install::content();
    let mut ores = 0;
    let mut plants = 0;
    let (mut filled, mut levels) = (0, 0);
    for p in c.map.level.params_by_numeric_id() {
        for (k, seed) in ["a", "testseed"].into_iter().enumerate() {
            let d = data(&c, &p.identifier, seed, 50.0);
            let (built, world, _) = build(&c, &d, k == 1);
            let l = &built.level;
            let contents = &l.contents;
            let mut counts = std::collections::BTreeMap::new();
            for i in &contents.items {
                let prefab = &c.prefabs.items[i.prefab];
                *counts.entry(prefab.identifier.clone()).or_insert(0) += 1;
                let rows = ResourcePlacement::of(prefab);
                let common = rows.commonness(&p.identifier, &l.biome);
                assert!(
                    common.is_some_and(|x| x.can_appear())
                        || rows.fixed(&p.identifier, &l.biome).is_some(),
                    "{} does not grow in {}",
                    prefab.identifier,
                    l.biome
                );
                assert!(world.ids.contains(i.id));
                let tag = |t: &str| prefab.tags.iter().any(|x| x == t);
                ores += usize::from(tag("ore"));
                plants += usize::from(tag("plant"));
            }
            let on_paths: usize = contents
                .path_points
                .iter()
                .flat_map(|p| &p.clusters)
                .map(|k| k.items.len())
                .sum();
            assert!(on_paths <= p.item_count.max(0) as usize);
            let hosted = contents
                .items
                .iter()
                .filter(|i| i.host_wall.is_some())
                .count();
            eprintln!(
                "{:<28} {seed:<9} {:>4} items ({on_paths} of {} on paths, {} abyss clusters, \
                 {} points, {hosted} on destructible walls) {} kinds",
                p.identifier,
                contents.items.len(),
                p.item_count,
                contents.abyss_resources.len(),
                contents.path_points.len(),
                counts.len()
            );
            assert!(
                contents.abyss_resources.len() <= p.abyss_resource_clusters_max.max(0) as usize
            );
            let crystals = counts.get("piezocrystal").copied().unwrap_or(0);
            if l.biome.eq_ignore_ascii_case("thegreatsea") && !p.no_level_geometry {
                assert!(crystals <= 23, "{crystals} piezo crystals");
            } else {
                assert_eq!(crystals, 0);
            }
            if p.level_type == LevelType::Outpost {
                assert_eq!(on_paths, 0);
            }
            // Points in the caves of the abyss never get a first cluster, and
            // the others only by chance (§5.4, §5.5): a level can be empty.
            filled += usize::from(on_paths > 0);
            levels += usize::from(contents.path_points.len() >= 10);
        }
    }
    eprintln!("{filled} of {levels} levels with paths have resources on them");
    assert!(filled * 10 >= levels * 8);
    assert!(ores > 1000 && plants > 500, "{ores} ores, {plants} plants");
}

/// Every character of the round.
fn characters(sim: &Simulation) -> Vec<EntityId> {
    let world = sim.world();
    world
        .resource::<EntityOrder>()
        .characters
        .iter()
        .filter_map(|&e| world.get::<Character>(e).map(|c| c.id))
        .collect()
}

/// The simulation of a built level with its inhabitants.
fn simulate(
    c: &RoundContent,
    built: BuiltLevel,
    world: &World,
    beacon: Option<bool>,
) -> (Simulation, RoundLevel) {
    let mut options = SimOptions::default();
    options.physics.submarine_forces = true;
    options.physics.level_height = built.level.height as f32;
    let round_level = RoundLevel {
        level: Some(Arc::new(built.level)),
        beacon,
        ..RoundLevel::default()
    };
    let (mut sim, _) = build_simulation(world, &c.prefabs, options, &round_level);
    sim.set_crew_content(Arc::clone(&c.crew), false, false);
    populate(c, &mut sim, world, &round_level);
    (sim, round_level)
}

/// Wrecks over seeds and biomes (`level-ruins-wrecks.md` §3, §4, §6): the
/// count stays in the limits, the files fit the difficulty, the rooms are
/// flooded by the rules and the corpses lie inside.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn wrecks_and_corpses_follow_the_rules() {
    let c = install::content();
    let (mut wrecks, mut thalami, mut corpses, mut purses) = (0, 0, 0, 0);
    for set in [
        "coldcavernsbasic",
        "ridgebasic",
        "plateaubasic",
        "wastesbasic",
        "wastesabyss",
    ] {
        for seed in ["a", "b", "testseed", "c", "d", "e"] {
            let d = data(&c, set, seed, 50.0);
            let p = Arc::clone(&d.params);
            let (built, world, _) = build(&c, &d, false);
            let list = &built.level.contents.wrecks;
            assert!(list.len() as i32 <= p.max_wreck_count, "{set} {seed}");
            for w in list {
                let file = c
                    .outposts
                    .level_subs
                    .wrecks
                    .iter()
                    .find(|f| f.file.name == w.file)
                    .unwrap_or_else(|| panic!("{} is no wreck", w.file));
                assert!(file.placeable(50.0), "{}", w.file);
                thalami += usize::from(w.thalamus.is_some());
            }
            wrecks += list.len();
            let expected: Vec<usize> = list.iter().map(|w| w.submarine).collect();
            let (mut sim, level) = simulate(&c, built, &world, None);
            let dead: Vec<_> = characters(&sim)
                .into_iter()
                .filter(|&id| sim.character_info(id).is_some())
                .collect();
            let most = p.max_corpse_count.max(0) as usize * expected.len();
            assert!(dead.len() <= most, "{} corpses, at most {most}", dead.len());
            for &id in &dead {
                let (state, ragdoll) = sim.character(id).expect("corpse");
                assert!(!state.alive);
                purses += i32::from(sim.carried_money(id) > 0);
                let sub = ragdoll.sub;
                assert!(sub.is_some_and(|s| expected.contains(&s)), "{sub:?}");
            }
            eprintln!(
                "{set} {seed}: {} wrecks of {}–{} ({} without a place), {} corpses",
                level.level.as_ref().expect("level").contents.wrecks.len(),
                p.min_wreck_count,
                p.max_wreck_count,
                level
                    .level
                    .as_ref()
                    .expect("level")
                    .contents
                    .wrecks_without_place,
                dead.len()
            );
            corpses += dead.len();
            for _ in 0..30 {
                sim.tick();
            }
        }
    }
    eprintln!(
        "TOTAL {wrecks} wrecks, {thalami} with a Thalamus, {corpses} corpses, {purses} with money"
    );
    assert!(wrecks > 0 && corpses > 0 && purses > 0);
}

/// A wanted beacon station is placed, works when the level data says so and
/// stops when events wreck it (§7).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn beacon_stations_work() {
    let c = install::content();
    let mut placed = 0;
    for (set, seed) in [
        ("coldcavernsbasic", "a"),
        ("coldcavernsbasic", "b"),
        ("ridgebasic", "a"),
        ("plateaubasic", "testseed"),
    ] {
        let mut d = data(&c, set, seed, 30.0);
        d.has_beacon_station = true;
        for active in [true, false] {
            let (built, world, _) = build(&c, &d, false);
            let Some(b) = built.level.contents.beacon.clone() else {
                assert!(built.level.contents.beacon_failed);
                eprintln!("{set} {seed}: no place for a beacon station");
                continue;
            };
            placed += 1;
            let (mut sim, _) = simulate(&c, built, &world, Some(active));
            // The reactor starts without a load and warms up to it.
            let mut ready = None;
            for tick in 1..=60 * 30 {
                sim.tick();
                if sim.beacon_active() && ready.is_none() {
                    ready = Some(tick);
                }
            }
            let station = sim.beacon_station().cloned().expect("station");
            let power = |id: EntityId| {
                let net = sim.power();
                net.first_device(id)
                    .map(|d| (net.has_power(d), net.relative_voltage(d)))
            };
            let reactors: Vec<_> = world.submarines[b.submarine]
                .entities
                .iter()
                .filter_map(|e| sim.reactor(e.id))
                .map(|r| (r.power_on, r.available_fuel, r.temperature()))
                .collect();
            eprintln!(
                "{set} {seed}: {} active {} (first at tick {ready:?}), sonar {:?} (transducers {}), {} transducers {:?}, \
                 reactors {reactors:?}",
                b.file,
                sim.beacon_active(),
                station
                    .sonar
                    .map(|s| (sim.sonar(s).map(|s| s.active), power(s))),
                station
                    .sonar
                    .and_then(|s| sim.sonar(s))
                    .is_some_and(|s| s.use_transducers),
                station.transducers.len(),
                station
                    .transducers
                    .iter()
                    .map(|&t| power(t))
                    .collect::<Vec<_>>(),
            );
            assert_eq!(sim.beacon_active(), active, "{}", b.file);
        }
    }
    assert!(placed > 0);
}

/// A wreck with a Thalamus fills with cells, fires at a submarine in reach
/// and dies with its brain (§5.4, §5.5).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_thalamus_defends_its_wreck() {
    let c = install::content();
    for seed in ["a", "b", "testseed", "c", "d", "e"] {
        let d = data(&c, "ridgebasic", seed, 60.0);
        let (built, world, _) = build_with(&c, &d, false, |r| {
            r.wrecks.any = true;
            r.wrecks.thalamus = true;
            // Free to be moved: a docked submarine is held by its joint.
            r.place_main_sub = MainSubPlacement::Start { dock: false };
        });
        let Some(w) = built
            .level
            .contents
            .wrecks
            .iter()
            .find(|w| w.thalamus.is_some())
            .cloned()
        else {
            continue;
        };
        let t = w.thalamus.clone().expect("checked");
        let (mut sim, _) = simulate(&c, built, &world, None);
        // Above the wreck, clear of its walls: the two never overlap.
        let edges = |sub: usize| {
            let list = &world.submarines[sub].entities;
            let walls = || {
                list.iter()
                    .filter(|e| matches!(e.kind, EntityKind::Structure(_) | EntityKind::Hull(_)))
            };
            (
                walls().map(|e| e.rect.y).max().unwrap_or(0) as f32,
                walls().map(|e| e.rect.y - e.rect.h).min().unwrap_or(0) as f32,
            )
        };
        let place = |sim: &Simulation, s| sim.physics().submarine_world_position(s).expect("sub");
        let (at, own) = (place(&sim, w.submarine), place(&sim, 0));
        let y = at[1] + edges(w.submarine).0 - edges(0).1 + 500.0;
        sim.move_submarine(0, [at[0] - own[0], y - own[1]]);
        let mut fired = false;
        let clock = Instant::now();
        for _ in 0..60 * 30 {
            sim.tick();
            fired |= sim
                .take_weapon_events()
                .iter()
                .any(|e| matches!(e, WeaponEvent::Fired { item, .. } if t.turrets.contains(item)));
        }
        let v = sim.thalami().remove(0);
        eprintln!(
            "{seed}: {} with {} turrets, {} cells, {} organs, fired {fired}, 30 s in {:?}",
            w.file,
            t.turrets.len(),
            v.cells.len(),
            v.organs,
            clock.elapsed()
        );
        assert!(v.alive && !v.cells.is_empty() && fired);
        sim.set_item_condition(t.brain.expect("brain"), 0.0);
        sim.tick();
        let after = sim.thalami().remove(0);
        assert!(!after.alive && after.cells.is_empty());
        for id in v.cells {
            assert!(sim.character(id).is_none_or(|(c, _)| !c.alive));
        }
        return;
    }
    panic!("no seed placed a wreck with a Thalamus");
}

/// A submarine in a spore cloud gets its running ballast pump infected
/// (`level-objects.md` §5.3 step 7, `ballast-flora.md` §3.2).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn spore_clouds_infect_running_ballast_pumps() {
    let c = install::content();
    let objects = c.level_objects.clone().expect("level objects");
    let spores = |prefab: usize| {
        objects.prefabs[prefab]
            .triggers
            .iter()
            .position(|t| t.element.attr("infectidentifier").is_some())
    };
    for set in [
        "ridgebasic",
        "greatseabasic",
        "wastesbasic",
        "coldcavernsbasic",
    ] {
        for seed in ["a", "b", "testseed"] {
            let d = data(&c, set, seed, 50.0);
            let (built, world, _) = build_with(&c, &d, false, |r| {
                r.place_main_sub = MainSubPlacement::Start { dock: false };
            });
            let clouds: Vec<[f32; 2]> = built
                .level
                .objects
                .iter()
                .filter_map(|o| {
                    let p = o.triggers[spores(o.prefab)?];
                    Some([p.x, p.y])
                })
                .collect();
            let Some(&at) = clouds.first() else {
                continue;
            };
            let (mut sim, _) = simulate(&c, built, &world, None);
            sim.power_up_reactors();
            let own = sim.physics().submarine_world_position(0).expect("sub");
            sim.move_submarine(0, [at[0] - own[0], at[1] - own[1]]);
            let pumps: Vec<EntityId> = world.submarines[0]
                .entities
                .iter()
                .map(|e| e.id)
                .filter(|&id| sim.pump(id).is_some_and(|p| p.ballast_tag))
                .collect();
            assert!(!pumps.is_empty());
            // 5 % a second: five minutes are enough.
            let mut infected = None;
            for tick in 0..60 * 300 {
                for &p in &pumps {
                    if let Some(mut p) = sim.pump_mut(p) {
                        p.flow_percentage = if tick % 240 < 120 { 60.0 } else { -60.0 };
                    }
                }
                sim.tick();
                if !sim.ballast_floras().is_empty() {
                    infected = Some(tick / 60);
                    break;
                }
            }
            let floras = sim.ballast_floras();
            eprintln!(
                "{set} {seed}: {} clouds, infected after {infected:?} s: {:?}",
                clouds.len(),
                floras.iter().map(|f| &f.prefab).collect::<Vec<_>>()
            );
            assert!(infected.is_some());
            return;
        }
    }
    panic!("no level with a spore cloud");
}
