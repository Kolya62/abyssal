// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Scene tests of the solver with hand-built scenes (physics.md §7: game
//! settings, gravity −9.82, 1/1 iterations unless stated, dt = 1/60 as f32).

use abyssal_physics::settings::{GAME_STEP, LINEAR_SLOP};
use abyssal_physics::{
    BodyDef, BodyHandle, BodyType, CircleShape, ContactHandle, ContactListener, FixtureDef,
    FixtureHandle, JointDef, JointKindDef, NoListener, PolygonShape, RevoluteJointDef, Vec2, World,
    WorldDef,
};

fn world(velocity_iterations: u32, position_iterations: u32) -> World {
    World::new(WorldDef {
        velocity_iterations,
        position_iterations,
        ..WorldDef::default()
    })
}

/// A static ground box whose top face is at y = 0.
fn ground(w: &mut World) -> BodyHandle {
    let g = w
        .create_body(&BodyDef {
            position: Vec2::new(0.0, -0.5),
            ..BodyDef::default()
        })
        .expect("ground");
    w.create_fixture(
        g,
        FixtureDef::new(PolygonShape::new_box(20.0, 0.5).expect("box")).density(1.5),
    )
    .expect("fixture");
    g
}

fn dynamic_box(w: &mut World, position: Vec2, half: f32) -> BodyHandle {
    let b = w
        .create_body(&BodyDef {
            body_type: BodyType::Dynamic,
            position,
            ..BodyDef::default()
        })
        .expect("body");
    w.create_fixture(
        b,
        FixtureDef::new(PolygonShape::new_box(half, half).expect("box"))
            .density(10.0)
            .friction(0.5),
    )
    .expect("fixture");
    b
}

fn run(w: &mut World, steps: usize) {
    for _ in 0..steps {
        w.step(GAME_STEP, &mut NoListener);
    }
}

/// Resting height of a box centre on the ground: the two skins (0.01 each)
/// overlap by the linear slop at rest.
fn rest_height(half: f32) -> f32 {
    half + 2.0 * 0.01 - LINEAR_SLOP
}

#[test]
fn falling_box_comes_to_rest_at_the_expected_height_and_sleeps() {
    let mut w = world(1, 1);
    ground(&mut w);
    let b = dynamic_box(&mut w, Vec2::new(0.0, 3.0), 0.5);
    let mut slept_at = None;
    for step in 0..600 {
        w.step(GAME_STEP, &mut NoListener);
        if slept_at.is_none() && !w.body(b).expect("body").is_awake() {
            slept_at = Some(step);
        }
    }
    let body = w.body(b).expect("body");
    let y = body.position().y;
    assert!(
        (y - rest_height(0.5)).abs() <= LINEAR_SLOP,
        "rest height {y}, expected {} ± slop",
        rest_height(0.5)
    );
    // One iteration leaves a tiny asymmetry from the clipping order.
    assert!(body.position().x.abs() < 1e-3);
    assert!(body.angle().abs() < 1e-3);
    assert!(slept_at.is_some(), "the box never fell asleep");
    assert!(!body.is_awake());
    assert_eq!(body.linear_velocity(), Vec2::ZERO);
}

fn stack(w: &mut World, count: usize) -> Vec<BodyHandle> {
    ground(w);
    (0..count)
        .map(|i| {
            dynamic_box(
                w,
                Vec2::new(0.0, 0.5 + 1.0 * i as f32 + 0.02 * i as f32),
                0.5,
            )
        })
        .collect()
}

/// Largest horizontal drift and the height error of the top box.
fn stack_error(w: &World, boxes: &[BodyHandle]) -> (f32, f32) {
    let drift = boxes
        .iter()
        .map(|&b| w.body(b).expect("body").position().x.abs())
        .fold(0.0, f32::max);
    let top = w.body(boxes[boxes.len() - 1]).expect("body").position().y;
    (drift, top)
}

#[test]
fn five_box_stack_with_the_games_one_one_iterations() {
    // The original runs 1 velocity and 1 position iteration. The stack sinks
    // into itself a little more than with 8/3 (about 0.015 m at the top, as
    // each contact is corrected once per step) but stays upright and sleeps
    // after about two seconds.
    let mut w = world(1, 1);
    let boxes = stack(&mut w, 5);
    run(&mut w, 600);
    let (drift, top) = stack_error(&w, &boxes);
    assert!(drift < 0.005, "stack drifted sideways by {drift}");
    let ideal_top = rest_height(0.5) + 4.0 * (1.0 + 2.0 * 0.01 - LINEAR_SLOP);
    assert!(
        (top - ideal_top).abs() < 0.05,
        "top box at {top}, ideal {ideal_top}"
    );
    for &b in &boxes {
        let body = w.body(b).expect("body");
        assert!(body.angle().abs() < 0.005);
        assert!(!body.is_awake());
    }
}

#[test]
fn five_box_stack_with_eight_three_iterations_is_tight() {
    let mut w = world(8, 3);
    let boxes = stack(&mut w, 5);
    run(&mut w, 600);
    let (drift, top) = stack_error(&w, &boxes);
    assert!(drift < 0.01, "stack drifted sideways by {drift}");
    let ideal_top = rest_height(0.5) + 4.0 * (1.0 + 2.0 * 0.01 - LINEAR_SLOP);
    assert!(
        (top - ideal_top).abs() < 0.02,
        "top box at {top}, ideal {ideal_top}"
    );
    // The whole stack goes to sleep.
    assert!(boxes.iter().all(|&b| !w.body(b).expect("body").is_awake()));
}

fn pendulum(w: &mut World) -> (BodyHandle, BodyHandle) {
    let anchor = w
        .create_body(&BodyDef {
            position: Vec2::new(0.0, 10.0),
            ..BodyDef::default()
        })
        .expect("anchor");
    let bob = w
        .create_body(&BodyDef {
            body_type: BodyType::Dynamic,
            position: Vec2::new(3.0, 10.0),
            ..BodyDef::default()
        })
        .expect("bob");
    w.create_fixture(
        bob,
        FixtureDef::new(CircleShape::new(0.25, Vec2::ZERO).expect("circle")).density(10.0),
    )
    .expect("fixture");
    w.create_joint(&JointDef::new(
        anchor,
        bob,
        JointKindDef::Revolute(RevoluteJointDef {
            local_anchor_a: Vec2::ZERO,
            local_anchor_b: Vec2::new(-3.0, 0.0),
            ..RevoluteJointDef::default()
        }),
    ))
    .expect("joint");
    (anchor, bob)
}

#[test]
fn pendulum_on_a_revolute_joint_keeps_its_length() {
    for (vi, pi, tolerance) in [(1, 1, 0.02), (8, 3, 0.005)] {
        let mut w = world(vi, pi);
        let (_, bob) = pendulum(&mut w);
        let mut max_error = 0.0f32;
        let mut min_y = f32::MAX;
        for _ in 0..600 {
            w.step(GAME_STEP, &mut NoListener);
            let p = w.body(bob).expect("bob").position();
            let length = (p - Vec2::new(0.0, 10.0)).length();
            max_error = max_error.max((length - 3.0).abs());
            min_y = min_y.min(p.y);
        }
        assert!(
            max_error < tolerance,
            "{vi}/{pi} iterations: length error {max_error}"
        );
        // It actually swung through the bottom.
        assert!(min_y < 7.1, "{vi}/{pi} iterations: lowest point {min_y}");
    }
}

/// Vetoes every body-level begin event and counts the events.
#[derive(Default)]
struct Veto {
    begins: usize,
    separations: usize,
}

impl ContactListener for Veto {
    fn body_collision(
        &mut self,
        _world: &World,
        _contact: ContactHandle,
        _body: BodyHandle,
        _fixture: FixtureHandle,
        _other: FixtureHandle,
    ) -> bool {
        self.begins += 1;
        false
    }

    fn body_separation(
        &mut self,
        _world: &World,
        _contact: ContactHandle,
        _body: BodyHandle,
        _fixture: FixtureHandle,
        _other: FixtureHandle,
    ) {
        self.separations += 1;
    }
}

#[test]
fn a_vetoing_handler_disables_the_contact_every_step() {
    let mut w = world(1, 1);
    ground(&mut w);
    let b = w
        .create_body(&BodyDef {
            body_type: BodyType::Dynamic,
            position: Vec2::new(0.0, 0.5),
            events: true,
            ..BodyDef::default()
        })
        .expect("body");
    w.create_fixture(
        b,
        FixtureDef::new(PolygonShape::new_box(0.5, 0.5).expect("box")).density(10.0),
    )
    .expect("fixture");
    let mut veto = Veto::default();
    for _ in 0..30 {
        w.step(GAME_STEP, &mut veto);
    }
    // The box falls freely into the ground: the contact never reaches the solver.
    let y = w.body(b).expect("body").position().y;
    let free_fall = 0.5 - 0.5 * 9.82 * (30.0 * GAME_STEP) * (30.0 * GAME_STEP);
    assert!(
        (y - free_fall).abs() < 0.05,
        "the vetoed box was held up (y = {y})"
    );
    // The handler runs again on every step while the shapes overlap (D23),
    // and a vetoed contact never produces a separation event (D24).
    assert!(veto.begins >= 29, "begin handler ran {} times", veto.begins);
    assert_eq!(veto.separations, 0);
    let c = w.contacts().next().expect("contact");
    let contact = w.contact(c).expect("contact");
    assert!(!contact.is_touching() && !contact.is_enabled());
}

fn snapshot(w: &World) -> Vec<u32> {
    let mut out = Vec::new();
    for b in w.bodies() {
        let body = w.body(b).expect("body");
        let p = body.position();
        let v = body.linear_velocity();
        out.extend([
            p.x.to_bits(),
            p.y.to_bits(),
            body.angle().to_bits(),
            v.x.to_bits(),
            v.y.to_bits(),
            body.angular_velocity().to_bits(),
        ]);
    }
    for c in w.contacts() {
        let contact = w.contact(c).expect("contact");
        let m = contact.manifold();
        out.push(m.point_count as u32);
        for p in &m.points[..m.point_count] {
            out.extend([p.normal_impulse.to_bits(), p.tangent_impulse.to_bits()]);
        }
    }
    out
}

fn messy_scene() -> World {
    let mut w = world(1, 1);
    ground(&mut w);
    for i in 0..12 {
        let x = (i % 4) as f32 * 0.9 - 1.3;
        let y = 1.0 + (i / 4) as f32 * 1.3 + (i % 3) as f32 * 0.1;
        let b = w
            .create_body(&BodyDef {
                body_type: BodyType::Dynamic,
                position: Vec2::new(x, y),
                angle: i as f32 * 0.37,
                ..BodyDef::default()
            })
            .expect("body");
        let shape: abyssal_physics::Shape = if i % 3 == 0 {
            CircleShape::new(0.35, Vec2::ZERO).expect("circle").into()
        } else {
            PolygonShape::new_box(0.4, 0.25).expect("box").into()
        };
        w.create_fixture(b, FixtureDef::new(shape).density(5.0).friction(0.4))
            .expect("fixture");
    }
    w
}

#[test]
fn the_same_scene_twice_gives_bit_identical_results() {
    let mut a = messy_scene();
    let mut b = messy_scene();
    for step in 0..400 {
        a.step(GAME_STEP, &mut NoListener);
        b.step(GAME_STEP, &mut NoListener);
        assert_eq!(snapshot(&a), snapshot(&b), "diverged at step {step}");
    }
    assert!(a.contact_count() > 0);
}
