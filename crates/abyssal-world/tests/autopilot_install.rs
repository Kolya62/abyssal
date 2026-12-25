// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The autopilot with a vanilla submarine in a generated level
//! (`docs/specs/engine-steering.md` §9): "go to level end" leaves the start
//! and travels along the main path without hard wall impacts. Run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test autopilot_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Instant;

use abyssal_content::PackageOrigin;
use abyssal_l10n::{TextFile, TextStore};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::EntityId;
use abyssal_sim::sim::Destination;
use abyssal_world::flow::JobContext;
use abyssal_world::map::MapContent;
use abyssal_world::round::test_round::build_test_round;
use abyssal_world::round::{BuiltRound, RoundContent, RoundTexts, TestLevel, TestSetup};

/// Vanilla content (and the DLC) as the round builder reads it.
fn content() -> RoundContent {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| matches!(p.origin, PackageOrigin::Vanilla | PackageOrigin::Dlc))
        .cloned()
        .collect();
    shipped.sort_by_key(|p| !p.is_core);
    let resolver = CaseInsensitiveResolver::new();
    let installed = &discovery.packages;
    let reports =
        abyssal_content::load_package_files(&shipped, installed, &install.root, &resolver);
    let mut texts = Vec::new();
    let mut item_files = Vec::new();
    for report in &reports {
        for (entry, result) in &report.files {
            let Ok(f) = result else { continue };
            let Some(doc) = &f.document else { continue };
            if entry.kind.eq_ignore_ascii_case("text") {
                texts.push(TextFile::from_element(&doc.root));
            } else if entry.kind.eq_ignore_ascii_case("startitems") {
                item_files.push((
                    report.package,
                    abyssal_content::crew::read_start_item_file(&doc.root),
                ));
            }
        }
    }
    let prefabs = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        installed,
        &install.root,
        &resolver,
    );
    let characters = abyssal_content::characters::build_from_reports(
        &shipped,
        &reports,
        installed,
        &install.root,
        &resolver,
    );
    let crew = abyssal_content::jobs::build_from_reports(
        &shipped,
        &reports,
        installed,
        &install.root,
        &resolver,
        &characters,
    );
    let outposts = abyssal_content::outposts::build_from_reports(&reports);
    let map = MapContent::from_reports(&reports);
    let presets = std::fs::read(install.root.join("Data/campaignsettings.xml"))
        .ok()
        .and_then(|b| abyssal_xml::Document::parse_bytes(&b).ok())
        .map(|d| abyssal_config::campaign::CampaignPresets::parse(&d.root))
        .expect("Data/campaignsettings.xml");
    RoundContent {
        game_version: abyssal_core::TARGET_GAME_VERSION,
        events: None,
        prefabs: Arc::new(prefabs),
        characters: Arc::new(characters),
        crew: Arc::new(crew),
        outposts: Arc::new(outposts),
        map: Arc::new(map),
        item_sets: Arc::new(abyssal_content::crew::merge_start_item_files(&item_files)),
        presets: Arc::new(presets),
        texts: Arc::new(RoundTexts {
            english: TextStore::build(&texts, "English"),
            current: TextStore::build(&texts, "English"),
        }),
        content_packages: shipped.iter().map(|p| p.name.clone()).collect(),
        level_objects: Some(Arc::new(
            abyssal_content::level_objects::LevelObjectPrefabs::build_from_reports(
                &shipped,
                &reports,
                installed,
                &install.root,
                &resolver,
            ),
        )),
    }
}

/// The arc length of the point of `path` nearest to `p`, and its distance.
fn progress(path: &[[f32; 2]], p: [f32; 2]) -> (f32, f32) {
    let mut best = (0.0, f32::INFINITY);
    let mut before = 0.0;
    for w in path.windows(2) {
        let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let l = d[0].hypot(d[1]);
        let t = if l > 0.0 {
            (((p[0] - w[0][0]) * d[0] + (p[1] - w[0][1]) * d[1]) / (l * l)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let at = [w[0][0] + d[0] * t, w[0][1] + d[1] * t];
        let dist = (p[0] - at[0]).hypot(p[1] - at[1]);
        if dist < best.1 {
            best = (before + l * t, dist);
        }
        before += l;
    }
    best
}

fn build(content: &RoundContent, seed: &str) -> BuiltRound {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let sub = CaseInsensitiveResolver::new()
        .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let setup = TestSetup {
        sub,
        reactor_on: true,
        supplies: None,
        supplies_seed: None,
        start_item_set: String::new(),
        unsynced_seed: 3,
        outpost: None,
        level: Some(TestLevel {
            seed: seed.to_owned(),
            params: Some("coldcavernsbasic".to_owned()),
            difficulty: Some(20.0),
            mirror: false,
        }),
    };
    build_test_round(content, setup, &JobContext::detached()).expect("test round")
}

fn terminal(round: &BuiltRound) -> EntityId {
    let main = round.info.main_sub;
    round.records.submarines[main]
        .entities
        .iter()
        .map(|e| e.id)
        .find(|&id| round.sim.steering(id).is_some())
        .expect("a nav terminal")
}

/// The gap (px, 0 = touching) between the borders of submarines `a` and
/// `b` along the axis where they are farther apart.
fn gap(round: &BuiltRound, a: usize, b: usize) -> f32 {
    let physics = round.sim.physics();
    let get = |i: usize| {
        let p = physics.submarine_world_position(i).unwrap();
        let r = physics.submarine_borders(i).unwrap();
        // Left, right, bottom, top.
        [
            p[0] + r.x as f32,
            p[0] + (r.x + r.w) as f32,
            p[1] + r.bottom() as f32,
            p[1] + r.y as f32,
        ]
    };
    let (a, b) = (get(a), get(b));
    let x = (a[0] - b[1]).max(b[0] - a[1]);
    let y = (a[2] - b[3]).max(b[2] - a[3]);
    x.max(y).max(0.0)
}

/// Two levels without ice spires on the way (spires stop the autopilot by
/// design: the terminal then advises to destroy them or steer by hand).
/// Hard contacts happen only at the outposts of the two ends, where the
/// route's end nodes lie; never against the level's walls on the way.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn humpback_travels_to_the_level_end() {
    let content = content();
    for (seed, minutes) in [("abyssal", 4), ("1", 5)] {
        let mut round = build(&content, seed);
        let main = round.info.main_sub;
        let nav = terminal(&round);
        // Round start: holding its position.
        let s = round.sim.steering(nav).unwrap();
        assert!(s.autopilot() && s.maintain_pos());
        let at = |r: &BuiltRound| r.sim.physics().submarine_world_position(main).unwrap();
        let start = at(&round);
        // The sonar shows the sub's own docking ports and the outposts'
        // (`machine-interfaces.md` §7.7).
        let ports = round.sim.sonar_ports(main);
        let near = |p: [f32; 2], sub: usize| {
            let o = round.sim.physics().submarine_world_position(sub).unwrap();
            let b = round.sim.physics().submarine_borders(sub).unwrap();
            (p[0] - o[0]).abs() <= b.w as f32 && (p[1] - o[1]).abs() <= b.h as f32
        };
        eprintln!("seed {seed}: ports {ports:?}");
        assert!(ports.iter().any(|p| near(p.position, main)));
        let outpost = round.level.start_outpost.expect("a start outpost");
        assert!(
            ports
                .iter()
                .any(|p| near(p.position, outpost) && !p.horizontal)
        );
        for _ in 0..300 {
            round.sim.tick();
        }
        let held = at(&round);
        assert!((held[0] - start[0]).hypot(held[1] - start[1]) < 500.0);
        assert!(
            round
                .sim
                .select_destination(nav, Destination::LevelEnd, None)
        );
        round.sim.tick();
        let (path, _) = round.sim.autopilot_path(nav).expect("a path");
        let total: f32 = path
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum();
        let begin = Instant::now();
        let ends = [round.level.start_outpost, round.level.end_outpost];
        let (mut slowest, mut far, mut hardest) = (0.0f32, 0.0f32, 0.0f32);
        let mut previous = round.sim.physics().submarine_velocity(main);
        for t in 0..minutes * 3600 {
            let tick = Instant::now();
            round.sim.tick();
            slowest = slowest.max(tick.elapsed().as_secs_f32() * 1000.0);
            let v = round.sim.physics().submarine_velocity(main);
            // A sudden change of velocity is an impact.
            let step = (v.x - previous.x).hypot(v.y - previous.y);
            previous = v;
            far = far.max(progress(&path, at(&round)).0);
            let outpost = ends
                .iter()
                .flatten()
                .map(|&o| gap(&round, main, o))
                .fold(f32::INFINITY, f32::min);
            if step > 0.3 {
                eprintln!(
                    "seed {seed}, {} s: contact {step:.2} m/s at {:?}, {outpost:.0} px from an outpost",
                    t / 60,
                    at(&round)
                );
            }
            if outpost > 100.0 {
                hardest = hardest.max(step);
            }
        }
        eprintln!(
            "seed {seed}: {:.0} of {:.0} m in {minutes} min, hardest contact on the way \
             {hardest:.2} m/s, {:.1} s real time, slowest tick {slowest:.1} ms",
            far / 100.0,
            total / 100.0,
            begin.elapsed().as_secs_f32()
        );
        assert!(far > total * 0.8, "only {far} of {total} px");
        assert!(hardest < 0.3, "hit something at {hardest} m/s");
        let s = round.sim.steering(nav).unwrap();
        assert!(s.autopilot() && s.level_end_selected());
    }
}

/// What the original's formulas make of one tick of the submarine's motion:
/// buoyancy (`physics.md` §6.4), drag and the engines' thrust
/// (`engine-steering.md` §4.2), written down a second time on purpose.
fn expected_acceleration(round: &BuiltRound, engines: &[EntityId]) -> [f32; 2] {
    let main = round.info.main_sub;
    let physics = round.sim.physics();
    let v = physics.submarine_velocity(main);
    let world = round.sim.world();
    let hulls = &world.resource::<abyssal_sim::sim::EntityOrder>().hulls;
    let own = hulls
        .iter()
        .filter_map(|&h| world.get::<abyssal_sim::sim::HullState>(h))
        .filter(|h| h.sub == main);
    let (water, volume) = own.fold((0.0f32, 0.0f32), |(w, a), h| (w + h.water, a + h.volume()));
    let b = 0.07 - water / volume;
    let b = if b > 0.0 { b * 2.0 } else { b.max(-0.5) };
    let thrust: f32 = engines
        .iter()
        .filter_map(|&e| round.sim.engine(e))
        .map(|e| e.last_thrust[0])
        .sum();
    [
        thrust / physics.submarine_mass(main) - v.x.signum() * v.x * v.x * 0.01,
        b * 10.0 - v.y.signum() * v.y * v.y * 0.05,
    ]
}

/// The autopilot runs into the outpost at the end of the level at 1–3 m/s.
/// So does the original's (`engine-steering.md` §9.7): nothing brakes
/// before the last node, and the avoidance of other submarines begins 20 %
/// of the two sizes away. This follows the last part of the way and checks
/// each tick against the formulas.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn humpback_meets_the_outpost_as_the_formulas_say() {
    let content = content();
    let mut round = build(&content, "abyssal");
    let main = round.info.main_sub;
    let nav = terminal(&round);
    let end = round.level.end_outpost.expect("an end outpost");
    let engines: Vec<EntityId> = round.records.submarines[main]
        .entities
        .iter()
        .map(|e| e.id)
        .filter(|&id| round.sim.engine(id).is_some())
        .collect();
    assert!(
        round
            .sim
            .select_destination(nav, Destination::LevelEnd, None)
    );
    let physics = round.sim.physics();
    let at = physics.submarine_world_position(end).unwrap();
    let size = |s: usize| {
        let b = physics.submarine_borders(s).unwrap();
        [b.w as f32, b.h as f32]
    };
    let (own, other) = (size(main), size(end));
    eprintln!("the outpost: {other:?} px at {at:?}; the submarine: {own:?} px");
    let (mut worst, mut ticks, mut entered) = (0.0f32, 0, None);
    for t in 0..6 * 3600 {
        let before = round.sim.physics().submarine_velocity(main);
        round.sim.tick();
        let distance = gap(&round, main, end);
        if distance > 3000.0 {
            continue;
        }
        let after = round.sim.physics().submarine_velocity(main);
        let step = [after.x - before.x, after.y - before.y];
        let expected = expected_acceleration(&round, &engines);
        let p = round.sim.physics().submarine_world_position(main).unwrap();
        let near = (0..2).all(|k| (p[k] - at[k]).abs() <= (own[k] + other[k]) / 2.0 * 1.2);
        if near && entered.is_none() {
            entered = Some((distance, after.x.hypot(after.y)));
        }
        if t % 30 == 0 || step[0].hypot(step[1]) > 0.3 {
            let (path, i) = round.sim.autopilot_path(nav).unwrap_or_default();
            eprintln!(
                "{:.1} s: {distance:.0} px away, v ({:.2}, {:.2}), a ({:.3}, {:.3}), by the \
                 formulas ({:.3}, {:.3}), node {i} of {}, avoiding {near}",
                t as f32 / 60.0,
                after.x,
                after.y,
                step[0] * 60.0,
                step[1] * 60.0,
                expected[0],
                expected[1],
                path.len()
            );
        }
        if distance <= 1.0 || step[0].hypot(step[1]) > 0.3 {
            break;
        }
        ticks += 1;
        for k in 0..2 {
            worst = worst.max((step[k] * 60.0 - expected[k]).abs());
        }
    }
    let (distance, speed) = entered.expect("the outpost was reached");
    eprintln!("avoidance began {distance:.0} px away at {speed:.2} m/s; worst error {worst:.4}");
    assert!(ticks > 60);
    assert!(worst < 0.05, "off by {worst} m/s²");
}
