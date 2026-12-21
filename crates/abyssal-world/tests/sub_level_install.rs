// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Humpback in generated vanilla levels: depth damage below crush depth,
//! an impact against a level wall, the sonar's level lines and the body
//! creation order (`docs/specs/wall-damage.md` §4.5, `physics.md` §6.3,
//! `sonar-level-content.md` §4, `level-generation.md` §26). Ignored by
//! default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test sub_level_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use std::sync::Arc;

use abyssal_content::outposts::OutpostContent;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::random::{MtRandom, SyncedStreams};
use abyssal_physics::Vec2 as SimVec2;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::level_bodies::{BodyStep, TOP_BARRIER, body_order};
use abyssal_sim::sim::sub_level::LevelSound;
use abyssal_sim::sim::{EntityOrder, Physics};
use abyssal_sim::{SimOptions, Simulation, World};
use abyssal_world::level::data::{RandomRequest, create_random};
use abyssal_world::level::{
    BuiltLevel, LevelGenContent, LevelLocation, LevelRng, MainSubPlacement, RoundContent,
    RoundRequest, Vec2, build_level,
};
use abyssal_world::round::level::{RoundLevel, build_simulation};

struct Content {
    level: LevelGenContent,
    prefabs: MapPrefabs,
    outposts: OutpostContent,
    humpback: abyssal_xml::Element,
}

fn content() -> Content {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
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
    let prefabs = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let humpback = abyssal_formats::sub_file::read_submarine_file(
        &install.root.join("Content/Submarines/Humpback.sub"),
    )
    .expect("humpback")
    .root;
    Content {
        level: LevelGenContent::from_reports(&reports),
        outposts: abyssal_content::outposts::build_from_reports(&reports),
        prefabs,
        humpback,
    }
}

/// Builds `params` with seed `seed` and Humpback; `outposts` gives the
/// level plain outpost locations at both ends.
fn build(c: &Content, params: &str, seed: &str, outposts: bool) -> (BuiltLevel, World) {
    let p = Arc::clone(c.level.params(params).expect("params"));
    let mut streams = SyncedStreams {
        synced: MtRandom::from_u32(7),
        client_only: Some(MtRandom::from_u32(7)),
    };
    let mut warnings = Vec::new();
    let data = {
        let mut rng = LevelRng::new(&mut streams, seed, true);
        create_random(
            &c.level,
            &mut rng,
            &RandomRequest {
                seed: seed.to_owned(),
                difficulty: Some(50.0),
                params: Some(Arc::clone(&p)),
                biome: p.biomes.first().cloned().unwrap_or_default(),
                ..RandomRequest::default()
            },
            &mut warnings,
        )
        .expect("level data")
    };
    let round_content = RoundContent {
        level: &c.level,
        prefabs: &c.prefabs,
        outposts: &c.outposts,
        unnamed_sub_name: "Unnamed",
        level_objects: None,
    };
    let mut world = World::new();
    let sub = world
        .load_submarine(&c.humpback, &c.prefabs, [0.0, 1_000_000.0])
        .expect("humpback loads");
    let mut req = RoundRequest::new(&data);
    req.client = true;
    req.main_sub = Some(sub);
    req.place_main_sub = MainSubPlacement::Start { dock: false };
    if outposts {
        let loc = LevelLocation {
            location_type: "outpost".to_owned(),
            has_outpost: true,
            ..LevelLocation::default()
        };
        req.start_location = Some(loc.clone());
        req.end_location = Some(loc);
    }
    let built = build_level(&round_content, &req, &mut world, &mut streams).expect("level");
    (built, world)
}

fn simulation(
    c: &Content,
    world: &World,
    built: BuiltLevel,
    initial_depth: Option<i32>,
) -> Simulation {
    let mut options = SimOptions::default();
    options.physics.submarine_forces = true;
    options.physics.level_height = built.level.height as f32;
    let round_level = RoundLevel {
        level: Some(Arc::new(built.level)),
        initial_depth,
        ..RoundLevel::default()
    };
    let (mut sim, issues) = build_simulation(world, &c.prefabs, options, &round_level);
    assert!(issues.is_empty(), "{issues:?}");
    for sub in 0..world.submarines.len() {
        sim.neutralize_ballast(sub);
    }
    sim
}

/// Summed section damage of submarine `sub`'s walls.
fn wall_damage(sim: &Simulation, sub: usize) -> f32 {
    let world = sim.world();
    world
        .resource::<EntityOrder>()
        .structures
        .iter()
        .filter_map(|&e| world.get::<abyssal_sim::sim::walls::WallState>(e))
        .filter(|w| w.sub == sub)
        .map(|w| w.sections.iter().map(|s| s.damage).sum::<f32>())
        .sum()
}

/// A campaign level whose initial depth puts Humpback (crush depth 3500 m
/// unupgraded) ~1000 m past its crush depth: its walls take depth damage
/// every 5–10 s and the hulls count as at damage depth.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_deep_in_a_level_loses_wall_health() {
    let c = content();
    let (built, world) = build(&c, "coldcavernsbasic", "deepseed", false);
    let start_y = world.submarines[0].position[1];
    let hp = built.level.params.height as f32;
    // (−(y − Hp) + initial) ÷ 100 = 4500 m at the start.
    let initial = (450_000.0 + (start_y - hp)) as i32;
    let mut sim = simulation(&c, &world, built, Some(initial));
    let depth = sim.submarine_depth(0).expect("depth");
    eprintln!("Humpback at {depth:.0} m");
    assert!(depth > 4000.0);
    let before = wall_damage(&sim, 0);
    let mut sounds = 0;
    let mut first = None;
    for t in 0..(20 * 60) {
        sim.tick();
        let n = sim
            .drain_level_sounds()
            .iter()
            .filter(|s| matches!(s, LevelSound::WallStrain { .. }))
            .count();
        if n > 0 && first.is_none() {
            first = Some(t + 1);
        }
        sounds += n;
    }
    // physics.md §6.8.5: the damage timer starts at 10 s (no session).
    assert_eq!(first, Some(600), "first wall pass at update 600");
    let after = wall_damage(&sim, 0);
    eprintln!("wall damage {before} → {after}, {sounds} strain sounds");
    assert!(after > before + 100.0, "depth damage in 20 s");
    assert!(sounds > 0);
    let at_depth = sim
        .world()
        .resource::<abyssal_sim::sim::level::DamageDepth>()
        .0
        .first()
        .copied();
    assert_eq!(at_depth, Some(true));
}

/// Humpback driven at 8 m/s head-on toward the closest level wall takes impact
/// damage and queues a collision sound (`physics.md` §6.8.1, §6.8.7; no
/// session, so the first-10-seconds rule does not apply): impact ≥ 9, so
/// the unclamped sound range is ≥ 26 000, and the impact is handed to the
/// client's ice particles.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_driven_into_a_level_wall_takes_impact_damage() {
    let c = content();
    let (built, mut world) = build(&c, "coldcavernsbasic", "impactseed", false);
    let level = built.level.clone();
    // Away from the outposts: the middle of the main path.
    let main = level.main_path();
    let mid = level.waypoints[main.waypoints[main.waypoints.len() / 2]].position();
    world.submarines[0].position = [mid.x, mid.y];
    let mut sim = simulation(&c, &world, built, None);
    let p = sim.physics().submarine_world_position(0).expect("sub");
    // Head-on toward the closest point of a solid wall edge near the sub.
    let q = Vec2::new(p[0], p[1]);
    let g = &level.geometry;
    let mut best: Option<(f32, Vec2)> = None;
    for (i, sub) in world.submarines.iter().enumerate() {
        eprintln!(
            "sub {i}: {} ({}) at {:?}",
            sub.name, sub.sub_type, sub.position
        );
    }
    for cell in level.cells_near(q, 7) {
        if g.cells[cell].body.is_none() {
            continue;
        }
        for &e in &g.cells[cell].edges {
            let e = &g.edges[e];
            if !e.solid {
                continue;
            }
            let t = g.cells[cell].translation;
            let (a, b) = (e.p1 + t, e.p2 + t);
            let ab = b - a;
            let k = ((q - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let c = a + ab * k;
            let dist = c.distance(q);
            // The way there must not cross another submarine (ruins,
            // outposts: a sub–sub contact is not a level impact).
            let blocked = world
                .submarines
                .iter()
                .enumerate()
                .skip(1)
                .any(|(_, other)| {
                    let Some(r) = abyssal_sim::physics::hull_bounds(other) else {
                        return false;
                    };
                    let (x0, y1) = (
                        r.x as f32 + other.position[0],
                        r.y as f32 + other.position[1],
                    );
                    let (x1, y0) = (x0 + r.w as f32, y1 - r.h as f32);
                    (0..=50).any(|i| {
                        let s = q + (c - q) * (i as f32 / 50.0);
                        s.x > x0 - 2000.0
                            && s.x < x1 + 2000.0
                            && s.y > y0 - 2000.0
                            && s.y < y1 + 2000.0
                    })
                });
            if blocked {
                continue;
            }
            if best.is_none_or(|(d, _)| dist < d) {
                best = Some((dist, c));
            }
        }
    }
    let (dist, target) = best.expect("a wall near the start");
    let d = Vec2::new(target.x - p[0], target.y - p[1]).normalize();
    eprintln!("driving from {p:?} toward the wall at {target:?} ({dist:.0} px)");
    let before = wall_damage(&sim, 0);
    let mut collided = None;
    for t in 0..(60 * 60) {
        sim.world_mut()
            .resource_mut::<Physics>()
            .0
            .set_submarine_velocity(0, SimVec2::new(d.x * 8.0, d.y * 8.0));
        sim.tick();
        if let Some(s) = sim
            .drain_level_sounds()
            .into_iter()
            .find(|s| matches!(s, LevelSound::Collision { .. }))
        {
            collided = Some((t, s));
            break;
        }
    }
    let (t, sound) = collided.expect("a level collision within 60 s");
    let after = wall_damage(&sim, 0);
    eprintln!("collision after {t} ticks: {sound:?}; wall damage {before} → {after}");
    assert!(after > before, "impact damage");
    let LevelSound::Collision { damage, range, .. } = sound else {
        unreachable!()
    };
    let impact = damage / 10.0;
    assert!(impact >= 9.0, "impact {impact}");
    assert!((range - abyssal_sim::sim::sub_level::collision_sound_range(impact)).abs() < 1.0);
    assert!(range >= 26_000.0);
    let ice = sim.take_level_ice_impacts();
    assert!(!ice.is_empty(), "ice particles queued");
    assert!(ice.iter().all(|i| i.speed >= 3.0));
}

/// The sonar's level lines around Humpback at the level start (data
/// level, `sonar-level-content.md` §4.2–§4.3).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn sonar_draws_level_lines_around_the_start() {
    let c = content();
    let (built, world) = build(&c, "coldcavernsbasic", "sonarseed", false);
    let p = world.submarines[0].position;
    let q = Vec2::new(p[0], p[1]);
    let lines = abyssal_world::level::sonar::sonar_lines(&built.level, q, 10_000.0, &|_| None);
    let walls = lines.iter().filter(|l| l.line_step == 350.0).count();
    eprintln!(
        "{} lines, {walls} wall faces within LV-6 of the start",
        lines.len()
    );
    assert!(walls > 10);
    for l in &lines {
        assert!(l.a.iter().chain(&l.b).all(|v| v.is_finite()));
    }
}

/// §26: with outposts, the bodies are created main sub → level bodies up
/// to the spires → the outposts → the barriers (and the sea floor wall).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn body_creation_order_interleaves_outposts() {
    let c = content();
    let (built, world) = build(&c, "coldcavernsbasic", "a", true);
    let level = &built.level;
    eprintln!("slots {:?}", level.submarine_body_slots);
    let order = body_order(
        world.submarines.len(),
        level.bodies.len(),
        &level.submarine_body_slots,
    );
    // Print the order compressed into runs.
    let mut runs: Vec<String> = Vec::new();
    let mut i = 0;
    while i < order.len() {
        match order[i] {
            BodyStep::Submarine(s) => {
                runs.push(format!("sub {s} ({})", world.submarines[s].name));
                i += 1;
            }
            BodyStep::Level(start) => {
                let mut end = start;
                while i + 1 < order.len() && order[i + 1] == BodyStep::Level(end + 1) {
                    end += 1;
                    i += 1;
                }
                runs.push(format!("level {start}..={end}"));
                i += 1;
            }
        }
    }
    eprintln!("{}", runs.join(" → "));
    assert_eq!(order[0], BodyStep::Submarine(0));
    let top = level.top_barrier.expect("top barrier");
    assert_eq!(level.bodies[top].user_data, TOP_BARRIER);
    let pos = |s: BodyStep| order.iter().position(|&x| x == s).unwrap();
    for &(sub, slot) in &level.submarine_body_slots {
        assert!(pos(BodyStep::Submarine(sub)) > pos(BodyStep::Level(slot.saturating_sub(1))));
        if world.submarines[sub]
            .sub_type
            .eq_ignore_ascii_case("outpost")
        {
            assert!(pos(BodyStep::Submarine(sub)) < pos(BodyStep::Level(top)));
        }
    }
    // The simulation builds them in that order.
    let start = built.start_outpost;
    let sim = simulation(&c, &world, built, None);
    let bodies: Vec<_> = sim.physics().solver().bodies().collect();
    let at = |h| bodies.iter().position(|&b| b == h).unwrap();
    let main = sim.physics().submarine_body(0).unwrap();
    let first_level = sim.level_bodies().iter().flatten().next().copied().unwrap();
    assert!(at(main) < at(first_level));
    if let Some(o) = start {
        let outpost = sim.physics().submarine_body(o).unwrap();
        let top = sim.level_bodies()[top].unwrap();
        assert!(at(first_level) < at(outpost) && at(outpost) < at(top));
    }
}
