// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Worked examples and test plan of `docs/specs/particles.md` (§13, §16)
//! and `docs/specs/gap-particles.md` (§13, §17), on hand-written prefabs.

use std::f32::consts::{FRAC_PI_2, PI};
use std::path::PathBuf;

use abyssal_content::prefabs::particles::{
    DrawOrder, DrawTarget, ParticleBlend, ParticleFile, ParticlePrefabs,
};
use abyssal_sim::EntityId;
use abyssal_xml::Document;

use super::draw::{CALLS, Filter, vertex_color};
use super::emitter::{EmitCall, EmitterState, emit};
use super::gaps::GapEmitter;
use super::{AnchorPose, Attachment, Env, EnvGap, EnvHull, ParticleSystem, Spawn};

const STEP: f32 = 1.0 / 60.0;

/// Fixture prefabs: our own copies of the four gap prefabs with the
/// numbers of `particles.md` §2.7, plus test prefabs.
const PREFABS: &str = r#"<particles>
  <watersplash lifetime="1.25" startsizemin="0.15,0.15" startsizemax="0.3,0.3"
    sizechangemin="0.9,0.9" sizechangemax="1.2,1.2" growtime="0.05" startrotationmin="0"
    startrotationmax="360" velocitychange="0,-9.8" velocitychangewater="0,-9.8" usecollision="true"
    collisionradius="30" friction="0.01" restitution="0.2" startcolor="255,255,255,255"
    endcolor="255,255,255,0" drawtarget="Air">
    <sprite texture="a.png" sourcerect="0,0,128,128"/>
  </watersplash>
  <waterdrop lifetime="5" startsize="0.4,0.2" sizechange="-0.02,-0.02" growtime="0.1"
    rotatetodirection="true" velocitychange="0,-9.8" velocitychangewater="0,-5" waterdrag="0.3"
    usecollision="true" collisionradius="10" deleteoncollision="true" startcolor="255,255,255,125"
    endcolor="255,255,255,0" drawtarget="Air">
    <sprite texture="a.png" sourcerect="0,0,32,32"/>
  </waterdrop>
  <waterspatter lifetime="1.0" startdelaymin="0" startdelaymax="0.2" startsizemin="0.8,0.8"
    startsizemax="1,1" growtime="0.1" startrotationmin="-20" startrotationmax="20"
    startcolor="255,255,255,200" endcolor="255,255,255,200" drawtarget="Air" drawontop="true"
    animduration="1.0" loopanim="true">
    <animatedsprite texture="s.png" sourcerect="0,0,1024,1024" columns="4" rows="8" origin="0.1,0.5"/>
  </waterspatter>
  <bubbles lifetime="3" startsizemin="0.6,0.6" startsizemax="1,1" sizechangemin="0.1,0.1"
    sizechangemax="0.3,0.3" growtime="0.1" startrotationmin="0" startrotationmax="360"
    velocitychange="0,0.1" usecollision="true" collisionradius="25" deleteoncollision="true"
    startcolor="255,255,255,200" endcolor="255,255,255,0" drawtarget="Water" priority="-1">
    <sprite texture="b.png" sourcerect="0,0,103,119"/>
  </bubbles>
  <plain lifetime="10"><sprite texture="p.png" sourcerect="0,0,10,10"/></plain>
  <dragged lifetime="10" waterdrag="0.3"><sprite texture="p.png" sourcerect="0,0,10,10"/></dragged>
  <falling lifetime="10" velocitychange="0,-9.8"><sprite texture="p.png" sourcerect="0,0,10,10"/></falling>
  <bouncer lifetime="10" usecollision="true" collisionradius="5" friction="0.1" restitution="0.5">
    <sprite texture="p.png" sourcerect="0,0,10,10"/></bouncer>
  <deleter lifetime="10" usecollision="true" collisionradius="5" deleteoncollision="true">
    <sprite texture="p.png" sourcerect="0,0,10,10"/></deleter>
  <important lifetime="10" priority="5"><sprite texture="p.png" sourcerect="0,0,10,10"/></important>
  <always lifetime="10" drawalways="true"><sprite texture="p.png" sourcerect="0,0,10,10"/></always>
  <short lifetime="0.05"><sprite texture="p.png" sourcerect="0,0,10,10"/></short>
  <middle lifetime="1" usemiddlecolor="true" startcolor="0,0,0,255" middlecolor="100,100,100,255"
    endcolor="200,200,200,255"><sprite texture="p.png" sourcerect="0,0,10,10"/></middle>
  <hold lifetime="10" animduration="1" loopanim="false">
    <spritesheet texture="s.png" sourcerect="0,0,40,10" columns="4" rows="1"/></hold>
  <spawner lifetime="10">
    <sprite texture="p.png" sourcerect="0,0,10,10"/>
    <particleemitter particle="plain" particlespersecond="10"/>
  </spawner>
</particles>"#;

fn prefabs() -> ParticlePrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let doc = Document::parse(PREFABS).expect("fixture");
    let p = ParticlePrefabs::build(&[ParticleFile {
        root: &doc.root,
        priority: 0,
        resolve: &none,
    }]);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    p
}

fn system(limit: i32) -> ParticleSystem {
    ParticleSystem::new(prefabs(), limit, 1)
}

/// A large view around the origin (nothing culled).
const BIG_VIEW: [f32; 4] = [-100_000.0, 100_000.0, 200_000.0, 200_000.0];

fn hull(rect: [i32; 4], water: f32) -> EnvHull {
    let bottom = (rect[1] - rect[3]) as f32;
    EnvHull {
        rect,
        sub: 0,
        surface: bottom + water / rect[2] as f32,
        water,
        gaps: Vec::new(),
        linked: Vec::new(),
    }
}

fn gap(id: u16, rect: [i32; 4], horizontal: bool, links: Vec<usize>) -> EnvGap {
    EnvGap {
        id: EntityId(id),
        creation: u32::from(id),
        rect,
        sub: 0,
        horizontal,
        open: 1.0,
        target: links.first().copied(),
        links,
        force: [0.0; 2],
        smoothed: [0.0; 2],
        opened: 0.0,
        higher: 0.0,
        lower: 0.0,
        emission: None,
    }
}

fn env(hulls: Vec<EnvHull>, gaps: Vec<EnvGap>) -> Env {
    Env {
        hulls,
        gaps,
        sub_offset: vec![[0.0; 2]],
        sub_velocity: vec![[0.0; 2]],
        view: BIG_VIEW,
    }
}

fn spawn(s: &mut ParticleSystem, env: &Env, name: &str, at: [f32; 2], v: [f32; 2]) -> usize {
    let prefab = s.prefab_index(name).expect("prefab");
    s.create(env, Spawn::at(prefab, at, v)).expect("created")
}

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

// --- particles.md §13 -------------------------------------------------

#[test]
fn drag_example() {
    // §13.1: 300 px/s in water (outside = water), waterdrag 0.3.
    let e = env(Vec::new(), Vec::new());
    let mut s = system(100);
    let i = spawn(&mut s, &e, "dragged", [0.0; 2], [300.0, 0.0]);
    s.update(&e, STEP, 100);
    let p = s.particle(i).unwrap();
    assert!(close(p.velocity[0], 295.5, 1e-3), "{:?}", p.velocity);
}

#[test]
fn gravity_and_water_air_switch() {
    // §13.2: (0, −9.8) m/s² → vy −= 16.333 per tick, in air above a dry
    // hull's surface.
    let e = env(vec![hull([0, 200, 400, 200], 0.0)], Vec::new());
    let mut s = system(100);
    let i = spawn(&mut s, &e, "falling", [100.0, 100.0], [0.0; 2]);
    assert_eq!(s.particle(i).unwrap().hull, Some(0));
    s.update(&e, STEP, 100);
    assert!(close(s.particle(i).unwrap().velocity[1], -16.3333, 1e-3));
    // Waterdrop: −5 m/s² in water (below a surface at 100).
    let e = env(vec![hull([0, 200, 400, 200], 40_000.0)], Vec::new());
    let mut s = system(100);
    let i = spawn(&mut s, &e, "waterdrop", [100.0, 50.0], [0.0; 2]);
    s.update(&e, STEP, 100);
    // Then quadratic water drag 0.3 (§6.5).
    let v = 500.0f32 / 60.0;
    let expected = -(v - v * v * 0.3 * 0.01 / 60.0);
    assert!(close(s.particle(i).unwrap().velocity[1], expected, 1e-5));
}

#[test]
fn colour_examples() {
    // §13.3: alpha 255 → 0; at half life the byte is 127, drawn 63.
    let e = env(Vec::new(), Vec::new());
    let mut s = system(100);
    let i = spawn(&mut s, &e, "watersplash", [0.0; 2], [0.0; 2]);
    {
        let p = s.particle_mut(i).unwrap();
        p.lifetime_left = p.lifetime_total * 0.5;
    }
    s.update(&e, STEP, 100);
    let p = s.particle(i).unwrap();
    assert_eq!(p.color[3], 127);
    assert_eq!(vertex_color(p.color, p.color_multiplier)[3], 63);
    assert_eq!(
        vertex_color([255, 255, 255, 200], [1.0; 4]),
        [255, 255, 255, 156]
    );
    // Middle colour: start → middle in the first half.
    let i = spawn(&mut s, &e, "middle", [0.0; 2], [0.0; 2]);
    {
        let p = s.particle_mut(i).unwrap();
        p.lifetime_left = 0.75;
    }
    s.update(&e, STEP, 100);
    // t = 0.75 → lerp(middle, start, 0.5) = 50.
    assert_eq!(s.particle(i).unwrap().color[0], 50);
}

#[test]
fn grow_and_alpha_truncation_delete() {
    // §13.4: growtime 0.05, one update → s(1/3) = 0.259 of the size.
    let e = env(Vec::new(), Vec::new());
    let mut s = system(100);
    let i = spawn(&mut s, &e, "watersplash", [0.0; 2], [0.0; 2]);
    s.update(&e, STEP, 100);
    let p = s.particle(i).unwrap();
    let age = p.lifetime_total - p.lifetime_left;
    let t = age / 0.05;
    assert!(close(t * t * (3.0 - 2.0 * t), 0.259, 1e-3));
    // §6.9: after 75 updates the f32 lifetime left is a hair above 0 and
    // the alpha byte still 3; the 76th update truncates the alpha to 0.
    let mut ticks = 1;
    while s.count() > 0 {
        let last = s.particle(0).map(|p| (p.lifetime_left, p.color[3]));
        s.update(&e, STEP, 100);
        ticks += 1;
        if s.count() == 0 {
            let (left, alpha) = last.unwrap();
            assert!(left > 0.0 && left < STEP, "{left}");
            assert_eq!(alpha, 3);
        }
    }
    assert_eq!(ticks, 76);
}

#[test]
fn animation_loop_and_hold() {
    // §13.5: 32 frames in 1 s, after 10 updates (no start delay) frame 5.
    let e = env(Vec::new(), Vec::new());
    let mut s = system(100);
    let i = spawn(&mut s, &e, "waterspatter", [0.0; 2], [0.0; 2]);
    s.particle_mut(i).unwrap().start_delay = 0.0;
    for _ in 0..10 {
        s.update(&e, STEP, 100);
    }
    assert_eq!(s.particle(i).unwrap().frame, 5);
    // No loop: the last frame is held.
    let mut s = system(100);
    let i = spawn(&mut s, &e, "hold", [0.0; 2], [0.0; 2]);
    for _ in 0..120 {
        s.update(&e, STEP, 100);
    }
    assert_eq!(s.particle(i).unwrap().frame, 3);
}

#[test]
fn collision_schedule() {
    // §13.6: speed (300, 0) → 0.05 s; 10 px/s → 0.4 s.
    let e = env(vec![hull([0, 1000, 10_000, 1000], 0.0)], Vec::new());
    let mut s = system(100);
    let i = spawn(&mut s, &e, "bouncer", [100.0, 500.0], [300.0, 0.0]);
    s.update(&e, STEP, 100);
    assert!(close(s.particle(i).unwrap().collision_timer, 0.05, 1e-6));
    let j = spawn(&mut s, &e, "bouncer", [5000.0, 500.0], [0.0, 10.0]);
    s.update(&e, STEP, 100);
    assert!(close(s.particle(j).unwrap().collision_timer, 0.4, 1e-6));
}

#[test]
fn creation_culling() {
    // §13.7: view (0, 1000, 1920, 1080); a splash at (3000, 500) moving
    // left ends at 2625 > 2420.
    let mut e = env(Vec::new(), Vec::new());
    e.view = [0.0, 1000.0, 1920.0, 1080.0];
    let mut s = system(100);
    let splash = s.prefab_index("watersplash").unwrap();
    assert!(
        s.create(&e, Spawn::at(splash, [3000.0, 500.0], [-300.0, 0.0]))
            .is_none()
    );
    assert!(
        s.create(&e, Spawn::at(splash, [2400.0, 500.0], [-300.0, 0.0]))
            .is_some()
    );
    // Tracer points extend the box.
    let mut t = Spawn::at(splash, [3000.0, 500.0], [0.0; 2]);
    t.tracer = Some([[3000.0, 500.0], [2000.0, 500.0]]);
    assert!(s.create(&e, t).is_some());
    // drawalways skips culling.
    let always = s.prefab_index("always").unwrap();
    assert!(
        s.create(&e, Spawn::at(always, [1e6, 1e6], [0.0; 2]))
            .is_some()
    );
}

#[test]
fn limit_and_priority() {
    // §13.8 scaled down: a full pool of bubbles (priority −1).
    let e = env(Vec::new(), Vec::new());
    let mut s = system(4);
    for _ in 0..4 {
        spawn(&mut s, &e, "bubbles", [0.0; 2], [0.0; 2]);
    }
    let serial0 = s.particle(0).unwrap().serial;
    let splash = s.prefab_index("watersplash").unwrap();
    assert!(
        s.create(&e, Spawn::at(splash, [0.0; 2], [0.0; 2]))
            .is_none()
    );
    let bubbles = s.prefab_index("bubbles").unwrap();
    assert!(
        s.create(&e, Spawn::at(bubbles, [0.0; 2], [0.0; 2]))
            .is_none()
    );
    let important = s.prefab_index("important").unwrap();
    let slot = s.create(&e, Spawn::at(important, [0.0; 2], [0.0; 2]));
    assert_eq!(slot, Some(3), "slot 0 removed, the last moved into it");
    assert!(s.live().all(|p| p.serial != serial0));
    // drawalways replaces a non-"always" particle even at priority 0.
    let always = s.prefab_index("always").unwrap();
    assert!(
        s.create(&e, Spawn::at(always, [0.0; 2], [0.0; 2]))
            .is_some()
    );
    // Limits below 4 are ignored; shrinking keeps the lowest slots.
    s.set_limit(3);
    assert_eq!(s.limit(), 4);
    let mut small = system(6);
    for _ in 0..6 {
        spawn(&mut small, &e, "plain", [0.0; 2], [0.0; 2]);
    }
    let first: Vec<u64> = (0..4).map(|i| small.particle(i).unwrap().serial).collect();
    small.set_limit(4);
    assert_eq!(small.count(), 4);
    assert_eq!(
        (0..4)
            .map(|i| small.particle(i).unwrap().serial)
            .collect::<Vec<_>>(),
        first
    );
    // A limit never set (< 4 at start-up): nothing is ever created.
    let mut none = system(2);
    assert_eq!(none.limit(), 0);
    assert!(
        none.create(&e, Spawn::at(important, [0.0; 2], [0.0; 2]))
            .is_none()
    );
}

#[test]
fn removal_skips_the_swapped_particle() {
    // §6: the particle swapped into a removed slot is not updated this tick.
    let e = env(Vec::new(), Vec::new());
    let mut s = system(10);
    let short = spawn(&mut s, &e, "short", [0.0; 2], [0.0; 2]);
    assert_eq!(short, 0);
    spawn(&mut s, &e, "plain", [0.0; 2], [0.0; 2]);
    let last = spawn(&mut s, &e, "plain", [0.0; 2], [0.0; 2]);
    let moved = s.particle(last).unwrap().serial;
    while s.count() == 3 {
        s.update(&e, STEP, 10);
    }
    assert_eq!(s.count(), 2);
    let p = s.particle(0).unwrap();
    assert_eq!(p.serial, moved);
    let other = s.particle(1).unwrap();
    assert_ne!(other.serial, moved);
    assert!(
        close(p.lifetime_left - other.lifetime_left, STEP, 1e-6),
        "one tick younger"
    );
}

#[test]
fn hull_collisions_and_gaps() {
    // Hull 200 × 100 with a horizontal gap on its right wall.
    let mut h = hull([0, 100, 200, 100], 0.0);
    h.gaps = vec![0];
    let right = hull([204, 100, 200, 100], 0.0);
    let mut g = gap(9, [198, 100, 8, 100], true, vec![0, 1]);
    g.open = 0.75;
    let mut e = env(vec![h, right], vec![g]);
    // Bounce off the floor: y = bottom + r, vy = |vy| × 0.5, vx × 0.9.
    let mut s = system(10);
    let i = spawn(&mut s, &e, "bouncer", [100.0, 2.0], [60.0, -120.0]);
    s.update(&e, STEP, 10);
    let p = s.particle(i).unwrap();
    assert_eq!(p.position[1], 5.0);
    assert!(close(p.velocity[1], 60.0, 1e-4));
    assert!(close(p.velocity[0], 54.0, 1e-4));
    // Right wall with a breach-like gap (open 0.75): bounce.
    let i = spawn(&mut s, &e, "bouncer", [196.0, 50.0], [120.0, 0.0]);
    s.update(&e, STEP, 10);
    let p = s.particle(i).unwrap();
    assert_eq!(p.position[0], 195.0);
    assert!(close(p.velocity[0], -60.0, 1e-4));
    // A deleting particle is removed.
    let n = s.count();
    spawn(&mut s, &e, "deleter", [196.0, 50.0], [120.0, 0.0]);
    s.update(&e, STEP, 10);
    assert_eq!(s.count(), n);
    // Open door: passes into the gap, then into the right hull.
    e.gaps[0].open = 1.0;
    let mut s = system(10);
    let i = spawn(&mut s, &e, "bouncer", [196.0, 50.0], [120.0, 0.0]);
    s.update(&e, STEP, 10);
    let p = s.particle(i).unwrap();
    assert_eq!(p.hull, Some(0), "inside the gap, still in the first rect");
    assert_eq!(p.position[0], 198.0, "not pushed back");
    for _ in 0..10 {
        s.update(&e, STEP, 10);
    }
    assert_eq!(s.particle(i).unwrap().hull, Some(1), "changed hull");
    // Outside particle hitting a hull is pushed out.
    let mut s = system(10);
    let prefab = s.prefab_index("bouncer").unwrap();
    let mut sp = Spawn::at(prefab, [-50.0, 50.0], [600.0, 0.0]);
    sp.hull_guess = None;
    let i = s.create(&e, sp).unwrap();
    // Outside: no hull (point is left of the hull).
    assert_eq!(s.particle(i).unwrap().hull, None);
    for _ in 0..12 {
        s.update(&e, STEP, 10);
    }
    let p = s.particle(i).unwrap();
    assert_eq!(p.hull, None, "never enters");
    assert!(p.velocity[0] < 0.0, "bounced back");
    assert!(
        p.position[0] <= 0.0 || p.position[0] >= 200.0,
        "{:?}",
        p.position
    );
}

#[test]
fn emitter_rate_burst_and_delay() {
    let e = env(Vec::new(), Vec::new());
    let mut s = system(1000);
    let em = abyssal_content::prefabs::particles::EmitterPrefab::parse(
        &Document::parse(r#"<emitter particle="plain" particlespersecond="10"/>"#)
            .unwrap()
            .root,
    );
    let mut st = EmitterState::default();
    let mut timer = 0.0f32;
    for _ in 0..120 {
        let before = s.count();
        emit(&mut s, &e, &em, &mut st, &EmitCall::new(STEP, [0.0; 2]));
        // The accumulator rule of §3.2 step 5 in f32.
        timer += STEP;
        let mut expected = 0;
        while timer > 0.1 {
            expected += 1;
            timer -= 0.1;
        }
        assert_eq!(s.count() - before, expected);
    }
    assert!((19..=20).contains(&s.count()), "{}", s.count());
    // Burst: 2.5 × 1 → 3 particles, then nothing until the interval passes.
    let em = abyssal_content::prefabs::particles::EmitterPrefab::parse(
        &Document::parse(
            r#"<emitter particle="plain" particleamount="5" emitinterval="0.05" initialdelay="0.02"/>"#,
        )
        .unwrap()
        .root,
    );
    let mut st = EmitterState::default();
    let mut call = EmitCall::new(STEP, [0.0; 2]);
    call.amount_multiplier = 0.5;
    let before = s.count();
    emit(&mut s, &e, &em, &mut st, &call);
    emit(&mut s, &e, &em, &mut st, &call);
    assert_eq!(s.count(), before, "initial delay");
    emit(&mut s, &e, &em, &mut st, &call);
    assert_eq!(s.count() - before, 3);
    emit(&mut s, &e, &em, &mut st, &call);
    emit(&mut s, &e, &em, &mut st, &call);
    assert_eq!(s.count() - before, 3);
    emit(&mut s, &e, &em, &mut st, &call);
    assert_eq!(s.count() - before, 6);
    // Draw order forwarding: the prefab's own order wins, else the
    // emitter's.
    let em = abyssal_content::prefabs::particles::EmitterPrefab::parse(
        &Document::parse(r#"<emitter particle="plain" particleamount="1" drawontop="true" scalemultiplier="2,3"/>"#)
            .unwrap()
            .root,
    );
    let mut st = EmitterState::default();
    let slot = s.count();
    emit(&mut s, &e, &em, &mut st, &EmitCall::new(STEP, [0.0; 2]));
    let p = s.particle(slot).unwrap();
    assert_eq!(p.draw_order, DrawOrder::Foreground);
    assert_eq!(p.size, [2.0, 3.0]);
}

#[test]
fn sub_emitters_emit_from_the_particle() {
    let e = env(Vec::new(), Vec::new());
    let mut s = system(100);
    spawn(&mut s, &e, "spawner", [10.0, 20.0], [0.0; 2]);
    for _ in 0..30 {
        s.update(&e, STEP, 100);
    }
    // 10/s for 0.5 s: 4 or 5 particles.
    assert!((5..=6).contains(&s.count()), "{}", s.count());
    assert!(s.live().all(|p| p.position == [10.0, 20.0]));
}

#[test]
fn draw_filter_table() {
    let e = env(vec![hull([0, 100, 100, 100], 0.0)], Vec::new());
    let mut s = system(10);
    let inside = spawn(&mut s, &e, "bubbles", [50.0, 50.0], [0.0; 2]);
    let outside = spawn(&mut s, &e, "bubbles", [500.0, 50.0], [0.0; 2]);
    let (a, b) = (
        s.particle(inside).unwrap().clone(),
        s.particle(outside).unwrap().clone(),
    );
    let accepts = |f: &Filter, p| f.accepts(p, ParticleBlend::AlphaBlend, DrawTarget::WATER);
    // behind subs: outside only; water copy: inside only; air calls: none.
    assert!(!accepts(&CALLS[0], &a) && accepts(&CALLS[0], &b));
    assert!(accepts(&CALLS[2], &a) && !accepts(&CALLS[2], &b));
    assert!(!accepts(&CALLS[3], &a));
    // Foreground water particles pass both the outside and inside calls.
    let mut fg = a.clone();
    fg.draw_order = DrawOrder::Foreground;
    assert!(accepts(&CALLS[0], &fg) && accepts(&CALLS[2], &fg));
    // Background ones are never drawn by these calls.
    let mut bg = b.clone();
    bg.draw_order = DrawOrder::Background;
    // Only the level background call draws the background order.
    let drawn: Vec<bool> = CALLS.iter().map(|c| accepts(c, &bg)).collect();
    assert_eq!(drawn.iter().position(|d| *d), Some(8));
    assert_eq!(drawn.iter().filter(|d| **d).count(), 1);
    // Additive air particles: scene and light map, all of them.
    let add = |f: &Filter, p| f.accepts(p, ParticleBlend::Additive, DrawTarget::BOTH);
    let hits: Vec<usize> = (0..8).filter(|&i| add(&CALLS[i], &b)).collect();
    assert_eq!(hits, vec![1, 4, 6, 7]);
    let hits: Vec<usize> = (0..8).filter(|&i| add(&CALLS[i], &a)).collect();
    assert_eq!(hits, vec![4, 5, 6, 7]);
}

// --- gap-particles.md §13 ---------------------------------------------

fn emit_once(s: &mut ParticleSystem, g: &mut GapEmitter, e: &mut Env, dt: f32) {
    e.gaps[0].emission = Some((dt, 0));
    g.emit(s, e);
}

fn by_prefab(s: &ParticleSystem, name: &str) -> Vec<super::Particle> {
    let i = s.prefabs().index(name).unwrap();
    s.live().filter(|p| p.prefab == i).cloned().collect()
}

#[test]
fn small_breach_drips_from_the_second_run() {
    // §13.1.
    let mut h = hull([0, 100, 200, 100], 0.0);
    h.gaps = vec![0];
    let mut g = gap(1, [198, 50, 4, 50], true, vec![0]);
    g.open = 0.5;
    g.force = [-104.17, 0.0];
    g.smoothed = g.force;
    g.higher = 0.0;
    g.lower = 50.0;
    let mut e = env(vec![h], vec![g]);
    let mut s = system(1500);
    let mut ge = GapEmitter::default();
    e.hulls[0].water = 833.3;
    emit_once(&mut s, &mut ge, &mut e, 8.0 * STEP);
    assert_eq!(s.count(), 0, "T = 0.1333 < 0.2");
    e.hulls[0].water = 1250.0;
    emit_once(&mut s, &mut ge, &mut e, 4.0 * STEP);
    assert_eq!(s.count(), 3, "drop or splash, spatter, bubble");
    let spatter = &by_prefab(&s, "waterspatter")[0];
    assert_eq!(spatter.position, [199.0, 25.0]);
    assert!(close(spatter.rotation - PI, 0.0, 20f32.to_radians() + 1e-4));
    // Start size 0.8–1 × clamp(104.17 / 200, 0.5, 1) = 0.52.
    assert!(
        (0.8 * 0.5208..=0.5209).contains(&spatter.size[0]),
        "{:?}",
        spatter.size
    );
    let bubble = &by_prefab(&s, "bubbles")[0];
    assert_eq!(bubble.position[0], 199.0);
    assert!((1.0..=50.0).contains(&bubble.position[1]));
    assert_eq!(bubble.velocity, [-104.17, 0.0]);
}

#[test]
fn open_outside_gap_heavy_flow_counts() {
    // §13.2.
    let mut h = hull([0, 200, 400, 200], 6666.7);
    h.gaps = vec![0];
    let mut g = gap(1, [398, 150, 4, 100], true, vec![0]);
    g.force = [-500.0, 0.0];
    g.smoothed = g.force;
    g.opened = 1.0 - 8.0 / 60.0;
    g.lower = 150.0;
    let mut e = env(vec![h], vec![g]);
    let mut s = system(1500);
    let mut ge = GapEmitter::default();
    emit_once(&mut s, &mut ge, &mut e, 8.0 * STEP);
    assert_eq!(by_prefab(&s, "watersplash").len(), 12);
    assert_eq!(by_prefab(&s, "waterspatter").len(), 12);
    assert!(by_prefab(&s, "bubbles").is_empty(), "6666.7 ≤ 8000");
    for p in by_prefab(&s, "watersplash") {
        assert!((-350.0..=-250.0).contains(&p.velocity[0]));
        assert_eq!(p.position[0], 399.0);
    }
    e.hulls[0].water = 10_000.0;
    e.gaps[0].opened = 0.8;
    let before = by_prefab(&s, "watersplash").len();
    emit_once(&mut s, &mut ge, &mut e, 4.0 * STEP);
    assert_eq!(by_prefab(&s, "watersplash").len() - before, 6);
    let mut xs: Vec<f32> = by_prefab(&s, "bubbles")
        .iter()
        .map(|p| p.position[0])
        .collect();
    xs.sort_by(|a, b| b.total_cmp(a));
    assert_eq!(xs, vec![389.0, 379.0, 369.0, 359.0, 349.0, 339.0]);
    for p in by_prefab(&s, "bubbles") {
        assert!((66.0..=134.0).contains(&p.position[1]), "{:?}", p.position);
    }
}

#[test]
fn hatch_heavy_vertical_counts() {
    // §13.3: U above, D below; 17 groups on the first run.
    let mut u = hull([0, 300, 300, 100], 10_000.0);
    let mut d = hull([0, 200, 300, 200], 4266.7);
    u.gaps = vec![0];
    d.gaps = vec![0];
    let mut g = gap(1, [100, 202, 128, 4], false, vec![0, 1]);
    g.target = Some(1);
    g.force = [0.0, -200.0];
    g.smoothed = g.force;
    let mut e = env(vec![u, d], vec![g]);
    let mut s = system(1500);
    let mut ge = GapEmitter::default();
    emit_once(&mut s, &mut ge, &mut e, 8.0 * STEP);
    let splashes = by_prefab(&s, "watersplash");
    assert_eq!(splashes.len(), 17);
    assert_eq!(s.count(), 17, "no spatter (128 > 96), no bubbles");
    for p in &splashes {
        assert_eq!(p.position[1], 199.0);
        assert!((100.0..=228.0).contains(&p.position[0]) && p.position[0].fract() == 0.0);
        assert!((-140.0..=-100.0).contains(&p.velocity[1]));
        assert!((0.15 * 2.56..=0.3 * 2.56 + 1e-4).contains(&p.size[0]));
    }
    // §8 step 1: flow pointing away from the target: the timer grows, no
    // emission, then a burst.
    let mut s = system(1500);
    let mut ge = GapEmitter::default();
    e.gaps[0].smoothed = [0.0, 200.0];
    for _ in 0..3 {
        emit_once(&mut s, &mut ge, &mut e, 8.0 * STEP);
    }
    assert_eq!(s.count(), 0);
    e.gaps[0].smoothed = [0.0, -200.0];
    emit_once(&mut s, &mut ge, &mut e, 8.0 * STEP);
    // T = 4 × 0.1333 = 0.5333; interval 1/128 → 68 groups.
    assert_eq!(by_prefab(&s, "watersplash").len(), 68);
}

#[test]
fn door_between_rooms_horizontal() {
    // §13.4.
    let mut a = hull([0, 100, 200, 100], 16_000.0);
    let mut b = hull([202, 100, 200, 100], 0.0);
    a.gaps = vec![0];
    b.gaps = vec![0];
    let mut g = gap(1, [198, 100, 4, 100], true, vec![0, 1]);
    g.target = Some(1);
    g.force = [400.0, 0.0];
    g.smoothed = g.force;
    // The spec uses lower = 0; 60 keeps every splash (jittered up to 10
    // down) inside B, so the first group is seen.
    g.higher = 80.0;
    g.lower = 60.0;
    let mut e = env(vec![a, b], vec![g]);
    let mut s = system(1500);
    let mut ge = GapEmitter::default();
    let mut ticks = 0;
    while s.count() == 0 {
        emit_once(&mut s, &mut ge, &mut e, STEP);
        ticks += 1;
    }
    // 10/s: in f32 six steps sum to exactly 0.1 = the interval, so the
    // first group comes on the 7th tick.
    assert_eq!(ticks, 7, "10/s");
    let p = &by_prefab(&s, "watersplash")[0];
    assert_eq!(p.position[0], 203.0);
    assert!((50.0..=80.0).contains(&p.position[1]), "{:?}", p.position);
    assert!((200.0..=280.0).contains(&p.velocity[0]));
    assert!(
        by_prefab(&s, "waterspatter").is_empty(),
        "100 > 96, room-to-room"
    );
}

#[test]
fn exits_density_and_idle() {
    let mut a = hull([0, 100, 200, 100], 16_000.0);
    let mut b = hull([202, 100, 200, 100], 0.0);
    a.gaps = vec![0];
    b.gaps = vec![0];
    let mut g = gap(1, [198, 100, 4, 100], true, vec![0, 1]);
    g.target = Some(1);
    g.force = [400.0, 0.0];
    g.smoothed = g.force;
    g.higher = 80.0;
    g.lower = 60.0;
    let mut e = env(vec![a, b], vec![g]);
    // Editor-linked rooms: nothing at all (no draw either).
    e.hulls[0].linked = vec![1];
    let mut s = system(1500);
    let mut ge = GapEmitter::default();
    for _ in 0..60 {
        emit_once(&mut s, &mut ge, &mut e, STEP);
    }
    assert_eq!(s.count(), 0);
    // A third hull linking both.
    e.hulls[0].linked = vec![2];
    e.hulls.push(hull([0, 500, 10, 10], 0.0));
    e.hulls[2].linked = vec![0, 1];
    for _ in 0..60 {
        emit_once(&mut s, &mut ge, &mut e, STEP);
    }
    assert_eq!(s.count(), 0);
    e.hulls[0].linked.clear();
    e.hulls[2].linked.clear();
    // Density: with half the pool full the rate is a quarter.
    let mut s = system(8);
    for _ in 0..4 {
        spawn(&mut s, &e, "plain", [5000.0, 5000.0], [0.0; 2]);
    }
    let mut ge = GapEmitter::default();
    let mut ticks = 0;
    while by_prefab(&s, "watersplash").is_empty() && ticks < 100 {
        emit_once(&mut s, &mut ge, &mut e, STEP);
        ticks += 1;
    }
    assert!((24..=25).contains(&ticks), "2.5/s: {ticks}");
    // Idle resets the timer.
    let mut s = system(1500);
    let mut ge = GapEmitter::default();
    for _ in 0..5 {
        emit_once(&mut s, &mut ge, &mut e, STEP);
    }
    e.gaps[0].smoothed = [5.0, 0.0];
    emit_once(&mut s, &mut ge, &mut e, STEP);
    e.gaps[0].smoothed = [400.0, 0.0];
    emit_once(&mut s, &mut ge, &mut e, STEP);
    assert_eq!(s.count(), 0, "the timer started again");
}

// --- Abyssal: attached particles (particles.md §6.2 note, turrets.md §13) --

/// Creates `name` at `at` with velocity `v` in the frame of `attach`.
fn spawn_attached(
    s: &mut ParticleSystem,
    env: &Env,
    name: &str,
    at: [f32; 2],
    v: [f32; 2],
    attach: Attachment,
) -> usize {
    let prefab = s.prefab_index(name).expect("prefab");
    let spawn = Spawn {
        attach: Some(attach),
        ..Spawn::at(prefab, at, v)
    };
    s.create(env, spawn).expect("created")
}

#[test]
fn attached_particle_turns_with_the_barrel() {
    let e = env(Vec::new(), Vec::new());
    let mut s = system(100);
    let turret = EntityId(7);
    // Barrel pivot (100, 50) pointing right (rotation 0, `turrets.md`
    // §3.1); a flash at the barrel tip 40 px along it, moving 60 px/s
    // along the shot.
    let pivot = [100.0, 50.0];
    s.set_anchor(
        turret,
        AnchorPose {
            origin: pivot,
            rotation: 0.0,
        },
    );
    let attach = Attachment {
        anchor: turret,
        origin: pivot,
        rotation: Some(0.0),
    };
    let tip = [140.0, 50.0];
    let a = spawn_attached(&mut s, &e, "plain", tip, [60.0, 0.0], attach);
    let b = spawn(&mut s, &e, "plain", tip, [60.0, 0.0]);
    let serial = |s: &ParticleSystem, i: usize| s.particle(i).expect("live").serial;
    let (sa, sb) = (serial(&s, a), serial(&s, b));
    // One tick of its own motion: 1 px along the barrel.
    s.update(&e, STEP, 100);
    // The barrel turns 90° clockwise (now pointing down) and the
    // submarine carries the pivot 10 px right.
    s.refresh_anchors(|id| {
        (id == turret).then_some(AnchorPose {
            origin: [110.0, 50.0],
            rotation: FRAC_PI_2,
        })
    });
    s.interpolate(1.0);
    let find = |serial: u64| s.live().find(|p| p.serial == serial).expect("live");
    let (pos, rot) = s.placed(find(sa), &e);
    // 41 px along the barrel, which now points down from (110, 50).
    assert!(
        close(pos[0], 110.0, 1e-3) && close(pos[1], 9.0, 1e-3),
        "{pos:?}"
    );
    assert!(close(rot, FRAC_PI_2, 1e-6), "{rot}");
    // The particle's own simulation is unchanged.
    assert!(close(find(sa).position[0], 141.0, 1e-3));
    // An unattached particle stays where it was emitted.
    let (pos, rot) = s.placed(find(sb), &e);
    assert!(
        close(pos[0], 141.0, 1e-3) && close(pos[1], 50.0, 1e-3),
        "{pos:?}"
    );
    assert_eq!(rot, 0.0);
}

#[test]
fn attachment_frames_hulls_fixed_firing_and_children() {
    // A hull of a submarine whose `Position` is (1000, 0): the stored
    // (hidden) frame is world − (1000, 0).
    let mut e = env(vec![hull([-100, 100, 400, 200], 0.0)], Vec::new());
    e.sub_offset = vec![[1000.0, 0.0]];
    let mut s = system(100);
    let turret = EntityId(3);
    let pose = |x: f32, r: f32| AnchorPose {
        origin: [x, 0.0],
        rotation: r,
    };
    s.set_anchor(turret, pose(1000.0, 0.0));
    let turning = Attachment {
        anchor: turret,
        origin: [1000.0, 0.0],
        rotation: Some(0.0),
    };
    let i = spawn_attached(&mut s, &e, "plain", [1020.0, 0.0], [0.0; 2], turning);
    let p = s.particle(i).expect("live");
    assert_eq!(p.hull, Some(0));
    assert_eq!(p.attach.map(|a| a.origin), Some([0.0, 0.0]), "hidden frame");
    let si = p.serial;
    // A fixed firing position: the particle follows the pivot only.
    let fixed = Attachment {
        rotation: None,
        ..turning
    };
    let j = spawn_attached(&mut s, &e, "plain", [1020.0, 0.0], [0.0; 2], fixed);
    let sj = s.particle(j).expect("live").serial;
    s.set_anchor(turret, pose(1005.0, PI));
    s.interpolate(1.0);
    let find = |serial: u64| s.live().find(|p| p.serial == serial).expect("live");
    let (pos, rot) = s.placed(find(si), &e);
    assert!(
        close(pos[0], 985.0, 1e-3) && close(pos[1], 0.0, 1e-3),
        "{pos:?}"
    );
    assert!(close(rot, PI, 1e-6));
    let (pos, rot) = s.placed(find(sj), &e);
    assert!(
        close(pos[0], 1025.0, 1e-3) && close(pos[1], 0.0, 1e-3),
        "{pos:?}"
    );
    assert_eq!(rot, 0.0);
    // Sub-emitted particles share their parent's frame.
    let mut s = system(100);
    let e = env(Vec::new(), Vec::new());
    s.set_anchor(turret, pose(0.0, 0.0));
    let at_origin = Attachment {
        origin: [0.0, 0.0],
        ..turning
    };
    spawn_attached(&mut s, &e, "spawner", [10.0, 0.0], [0.0; 2], at_origin);
    for _ in 0..30 {
        s.update(&e, STEP, 100);
    }
    assert!(s.count() > 1);
    assert!(s.live().all(|p| p.attach == Some(at_origin)));
    // Once every attached particle is gone, the frame is forgotten.
    let mut s = system(100);
    s.set_anchor(turret, pose(0.0, 0.0));
    spawn_attached(&mut s, &e, "short", [0.0; 2], [0.0; 2], at_origin);
    for _ in 0..10 {
        s.update(&e, STEP, 100);
    }
    assert_eq!(s.count(), 0);
    s.refresh_anchors(|_| Some(pose(1.0, 1.0)));
    assert!(s.anchors.is_empty());
}
