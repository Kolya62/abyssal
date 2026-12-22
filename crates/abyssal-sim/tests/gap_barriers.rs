// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Openings of a hand-written submarine that lead into rock or against
//! another one hold characters back, until the submarine has moved away.
//! Rules: `docs/specs/hull-water.md` §5.4.

mod weapon_support;

use abyssal_sim::level_bodies::{LEVEL_CELL_TAG, LevelBodySpec, LevelFixtureSpec, LevelShape};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::level::{LevelInfo, LevelSetup};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use weapon_support::{characters, map_prefabs, walker};

/// A room x −400…400 with an opening in the right side and a long floor.
const ROOM: &str = r#"<Submarine name="Room" gameversion="1.15.40.0">
  <Hull ID="1" rect="-400,200,800,400"/>
  <Structure ID="2" name="" identifier="wall" rect="-416,-200,832,32"/>
  <Gap ID="3" rect="384,200,32,400" horizontal="true" open="1"/>
</Submarine>"#;

/// Another vessel, 416 px wide; its place is its middle.
const OTHER: &str = r#"<Submarine name="Other" gameversion="1.15.40.0">
  <Hull ID="1" rect="16,400,400,800"/>
  <Structure ID="2" name="" identifier="wall" rect="0,400,16,800"/>
</Submarine>"#;

/// The left side of what lies before the opening, 60 px from it.
const EDGE: f32 = 460.0;

fn rock() -> LevelBodySpec {
    let mut spec = LevelBodySpec::new_static([0.0, 0.0], LEVEL_CELL_TAG);
    let (l, r) = (EDGE / 100.0, EDGE / 100.0 + 10.0);
    spec.fixtures.push(LevelFixtureSpec {
        shape: LevelShape::Polygon(vec![[l, -10.0], [r, -10.0], [r, 10.0], [l, 10.0]]),
        density: 5.0,
        user_data: LEVEL_CELL_TAG,
    });
    spec
}

fn sim(bodies: &[LevelBodySpec], other: bool) -> Simulation {
    let prefabs = map_prefabs();
    let mut world = World::new();
    let mut load = |xml: &str, at: [f32; 2]| {
        let doc = Document::parse(xml).expect("sub");
        world
            .load_submarine(&doc.root, &prefabs, at)
            .expect("loads");
    };
    load(ROOM, [0.0; 2]);
    if other {
        load(OTHER, [EDGE + 208.0, 0.0]);
    }
    let info = LevelInfo {
        width: 100_000.0,
        height: 100_000.0,
        params_height: 100_000.0,
        bottom: -50_000.0,
        initial_depth: None,
    };
    Simulation::with_level(
        &world,
        &prefabs,
        SimOptions::default(),
        Some(LevelSetup {
            info,
            bodies,
            submarine_slots: &[],
            waypoints: &[],
        }),
    )
}

fn at(sim: &Simulation, id: EntityId) -> ([f32; 2], Option<usize>) {
    let all = sim.snapshot().characters;
    let c = all.iter().find(|c| c.id == id).expect("walker");
    (c.collider.position, c.submarine)
}

/// Walks right for four seconds from x = 200: the farthest x and whether
/// the submarine was left.
fn walk_out(sim: &mut Simulation, id: EntityId) -> (f32, bool) {
    sim.set_character_input(
        id,
        Some(MovementInput {
            right: true,
            ..MovementInput::default()
        }),
    );
    let (mut farthest, mut left) = (f32::MIN, false);
    for _ in 0..240 {
        sim.tick();
        let (p, sub) = at(sim, id);
        farthest = farthest.max(p[0]);
        left |= sub.is_none();
    }
    (farthest, left)
}

#[test]
fn nobody_steps_out_into_rock_or_another_hull() {
    let chars = characters();
    // Open water: out it goes.
    let mut open = sim(&[], false);
    let id = walker(&mut open, &chars, 200.0, true);
    let (x, left) = walk_out(&mut open, id);
    assert!(left && x > EDGE, "{x}");
    for (bodies, other) in [(vec![rock()], false), (vec![], true)] {
        let mut s = sim(&bodies, other);
        let id = walker(&mut s, &chars, 200.0, true);
        let (x, _) = walk_out(&mut s, id);
        assert!(x < EDGE, "held back (other vessel: {other}): {x}");
        assert!(x > 380.0, "but the way to the wall is free: {x}");
    }
}

/// The barrier alone holds a character: the rock is in world space, the
/// character still in the submarine's own.
#[test]
fn the_barrier_goes_when_the_submarine_moves_away() {
    let chars = characters();
    let mut s = sim(&[rock()], false);
    let id = walker(&mut s, &chars, 200.0, true);
    let (x, _) = walk_out(&mut s, id);
    assert!(x < EDGE, "{x}");
    s.set_character_input(id, Some(MovementInput::default()));
    s.move_submarine(0, [-2000.0, 0.0]);
    assert!(s.teleport_character(id, [-1800.0, -85.0]));
    let (x, left) = walk_out(&mut s, id);
    assert!(left && x > EDGE - 2000.0, "{x}");
}
