// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! World behaviour tests: filtering, the fork's body/joint API differences,
//! events and deferred changes (physics.md §2.2, §4.2–§4.8, test plan §7).

use abyssal_physics::settings::GAME_STEP;
use abyssal_physics::{
    BodyDef, BodyHandle, BodyType, CircleShape, ContactHandle, ContactListener, Filter, FixtureDef,
    FixtureHandle, JointDef, JointHandle, JointKindDef, MouseJointDef, NoListener, PhysicsError,
    PolygonShape, PrismaticJointDef, RevoluteJointDef, Vec2, WeldJointDef, World, WorldDef,
};

fn body(w: &mut World, body_type: BodyType, position: Vec2) -> BodyHandle {
    w.create_body(&BodyDef {
        body_type,
        position,
        ..BodyDef::default()
    })
    .expect("body")
}

fn boxed(w: &mut World, b: BodyHandle, half: f32, filter: Filter) -> FixtureHandle {
    w.create_fixture(
        b,
        FixtureDef::new(PolygonShape::new_box(half, half).expect("box"))
            .density(10.0)
            .filter(filter),
    )
    .expect("fixture")
}

/// Two overlapping boxes; returns the number of contacts after one step.
fn overlap_contacts(filter_a: Filter, filter_b: Filter) -> usize {
    let mut w = World::default();
    let a = body(&mut w, BodyType::Dynamic, Vec2::ZERO);
    let b = body(&mut w, BodyType::Dynamic, Vec2::new(0.5, 0.0));
    boxed(&mut w, a, 0.5, filter_a);
    boxed(&mut w, b, 0.5, filter_b);
    w.step(GAME_STEP, &mut NoListener);
    w.contact_count()
}

#[test]
fn category_and_mask_filtering() {
    let wall = Filter {
        categories: 0x1,
        mask: 0x7FFF_FFFF,
        group: 0,
    };
    let collider = Filter {
        categories: 0x2,
        mask: 0x1 | 0x80,
        group: 0,
    };
    let item = Filter {
        categories: 0x10,
        mask: 0x1 | 0x80 | 0x4 | 0x100,
        group: 0,
    };
    assert_eq!(overlap_contacts(wall, collider), 1);
    assert_eq!(overlap_contacts(collider, item), 0);
    assert_eq!(overlap_contacts(wall, item), 1);
}

#[test]
fn body_level_prefilter_ignores_groups_d8() {
    // Same positive group: the fixture rule says "collide" regardless of the
    // masks, but the body-level pre-filter (cached masks) drops the pair first.
    let a = Filter {
        categories: 0x1,
        mask: 0,
        group: 5,
    };
    let b = Filter {
        categories: 0x2,
        mask: 0,
        group: 5,
    };
    assert!(a.should_collide(&b));
    assert_eq!(overlap_contacts(a, b), 0);

    // With mixed per-fixture masks on the candidate body the pre-filter does
    // not apply and the group rule decides.
    let mut w = World::default();
    let qa = body(&mut w, BodyType::Dynamic, Vec2::ZERO);
    let qb = body(&mut w, BodyType::Dynamic, Vec2::new(0.5, 0.0));
    boxed(&mut w, qa, 0.5, a);
    boxed(&mut w, qb, 0.5, b);
    // A second, far-away fixture with a different mask on body B.
    w.create_fixture(
        qb,
        FixtureDef::new(
            PolygonShape::new_oriented_box(0.1, 0.1, Vec2::new(30.0, 0.0), 0.0).expect("box"),
        )
        .filter(Filter { mask: 0x4, ..b }),
    )
    .expect("fixture");
    assert_eq!(w.body(qb).expect("body").cached_filter(), (0x2, 0));
    w.step(GAME_STEP, &mut NoListener);
    // Body A queries body B's leaf: B's mask is not uniform → no pre-filter;
    // body B queries A's leaf: A's mask is uniform and B's categories are
    // uniform → dropped from that side. The first discovery wins, so the
    // contact exists if either side reports it.
    assert_eq!(w.contact_count(), 1);
}

#[test]
fn joints_block_collision_even_when_disabled_d30() {
    let mut w = World::default();
    let a = body(&mut w, BodyType::Dynamic, Vec2::ZERO);
    let b = body(&mut w, BodyType::Dynamic, Vec2::new(0.5, 0.0));
    boxed(&mut w, a, 0.5, Filter::default());
    boxed(&mut w, b, 0.5, Filter::default());
    let j = w
        .create_joint(&JointDef::new(
            a,
            b,
            JointKindDef::Revolute(RevoluteJointDef::default()),
        ))
        .expect("joint");
    w.set_joint_enabled(j, false).expect("joint");
    w.step(GAME_STEP, &mut NoListener);
    assert_eq!(w.contact_count(), 0);

    // Collide-connected joints let them touch.
    let mut w = World::default();
    let a = body(&mut w, BodyType::Dynamic, Vec2::ZERO);
    let b = body(&mut w, BodyType::Dynamic, Vec2::new(0.5, 0.0));
    boxed(&mut w, a, 0.5, Filter::default());
    boxed(&mut w, b, 0.5, Filter::default());
    let mut def = JointDef::new(a, b, JointKindDef::Revolute(RevoluteJointDef::default()));
    def.collide_connected = true;
    w.create_joint(&def).expect("joint");
    w.step(GAME_STEP, &mut NoListener);
    assert_eq!(w.contact_count(), 1);
}

#[test]
fn disabled_joints_are_not_solved_but_link_islands_d30() {
    let mut w = World::default();
    let anchor = body(&mut w, BodyType::Static, Vec2::new(0.0, 10.0));
    let bob = body(&mut w, BodyType::Dynamic, Vec2::new(0.0, 9.0));
    w.create_fixture(
        bob,
        FixtureDef::new(CircleShape::new(0.2, Vec2::ZERO).expect("circle")).density(1.0),
    )
    .expect("fixture");
    // Another dynamic body linked by a disabled joint, far away and asleep.
    let sleeper = w
        .create_body(&BodyDef {
            body_type: BodyType::Dynamic,
            position: Vec2::new(50.0, 0.0),
            awake: false,
            ..BodyDef::default()
        })
        .expect("body");
    let j = w
        .create_joint(&JointDef::new(
            anchor,
            bob,
            JointKindDef::Revolute(RevoluteJointDef {
                local_anchor_b: Vec2::new(0.0, 1.0),
                ..RevoluteJointDef::default()
            }),
        ))
        .expect("joint");
    let link = w
        .create_joint(&JointDef::new(
            bob,
            sleeper,
            JointKindDef::Weld(WeldJointDef::default()),
        ))
        .expect("joint");
    w.set_joint_enabled(link, false).expect("joint");
    w.step(GAME_STEP, &mut NoListener);
    // The disabled weld still pulled the sleeper into the bob's island.
    assert!(w.body(sleeper).expect("body").is_awake());
    // The sleeper falls freely: the disabled weld applies no force.
    for _ in 0..30 {
        w.step(GAME_STEP, &mut NoListener);
    }
    assert!(w.body(sleeper).expect("body").position().y < -1.0);
    // The bob hangs from the enabled revolute joint.
    assert!((w.body(bob).expect("body").position().y - 9.0).abs() < 0.05);
    // Disabling the revolute joint lets the bob fall.
    w.set_joint_enabled(j, false).expect("joint");
    for _ in 0..30 {
        w.step(GAME_STEP, &mut NoListener);
    }
    assert!(w.body(bob).expect("body").position().y < 8.0);
}

#[derive(Default)]
struct BrokeCounter {
    broken: Vec<(JointHandle, f32)>,
}

impl ContactListener for BrokeCounter {
    fn joint_broke(&mut self, _world: &World, joint: JointHandle, force: f32) {
        self.broken.push((joint, force));
    }
}

#[test]
fn breakable_joint_breaks_and_reports_d31() {
    let mut w = World::default();
    let anchor = body(&mut w, BodyType::Static, Vec2::new(0.0, 10.0));
    let weight = body(&mut w, BodyType::Dynamic, Vec2::new(0.0, 9.0));
    boxed(&mut w, weight, 0.25, Filter::default()); // 2.5 kg
    let mut def = JointDef::new(
        anchor,
        weight,
        JointKindDef::Prismatic(PrismaticJointDef {
            local_anchor_a: Vec2::new(0.0, -1.0),
            local_axis_a: Vec2::new(1.0, 0.0),
            ..PrismaticJointDef::default()
        }),
    );
    def.breakpoint = 10.0; // N; the weight pulls with about 24.6 N
    let j = w.create_joint(&def).expect("joint");
    let mut events = BrokeCounter::default();
    for _ in 0..5 {
        w.step(GAME_STEP, &mut events);
    }
    assert_eq!(events.broken.len(), 1);
    assert_eq!(events.broken[0].0, j);
    assert!(events.broken[0].1 > 10.0);
    assert!(!w.joint(j).expect("joint").is_enabled());

    // The default break point never breaks.
    let mut w = World::default();
    let anchor = body(&mut w, BodyType::Static, Vec2::new(0.0, 10.0));
    let weight = body(&mut w, BodyType::Dynamic, Vec2::new(0.0, 9.0));
    boxed(&mut w, weight, 0.25, Filter::default());
    let j = w
        .create_joint(&JointDef::new(
            anchor,
            weight,
            JointKindDef::Prismatic(PrismaticJointDef {
                local_anchor_a: Vec2::new(0.0, -1.0),
                ..PrismaticJointDef::default()
            }),
        ))
        .expect("joint");
    let mut events = BrokeCounter::default();
    for _ in 0..60 {
        w.step(GAME_STEP, &mut events);
    }
    assert!(events.broken.is_empty());
    assert!(w.joint(j).expect("joint").is_enabled());
}

#[test]
fn weld_with_infinite_mass_body_b_does_not_move_b_d32() {
    let mut w = World::new(WorldDef {
        gravity: Vec2::ZERO,
        ..WorldDef::default()
    });
    let a = body(&mut w, BodyType::Dynamic, Vec2::new(0.0, 0.0));
    let b = body(&mut w, BodyType::Dynamic, Vec2::new(1.0, 0.0));
    boxed(&mut w, a, 0.25, Filter::default());
    boxed(&mut w, b, 0.25, Filter::default());
    w.create_joint(&JointDef::new(
        a,
        b,
        JointKindDef::Weld(WeldJointDef {
            local_anchor_a: Vec2::new(0.5, 0.0),
            local_anchor_b: Vec2::new(-0.5, 0.0),
            body_b_infinite_mass: true,
            ..WeldJointDef::default()
        }),
    ))
    .expect("joint");
    w.set_linear_velocity(b, Vec2::new(0.0, 1.0)).expect("body");
    for _ in 0..30 {
        w.step(GAME_STEP, &mut NoListener);
    }
    // B keeps its velocity; A is dragged along.
    let vb = w.body(b).expect("body").linear_velocity();
    assert_eq!(vb, Vec2::new(0.0, 1.0));
    let pa = w.body(a).expect("body").position();
    assert!((pa.y - 0.5).abs() < 0.05, "A at {pa:?}");
}

#[test]
fn single_body_mouse_joint_pulls_toward_the_target_d33() {
    let mut w = World::default();
    let b = body(&mut w, BodyType::Dynamic, Vec2::new(0.0, 0.0));
    boxed(&mut w, b, 0.25, Filter::default());
    let mass = w.body(b).expect("body").mass();
    let j = w
        .create_joint(&JointDef::mouse(
            b,
            MouseJointDef {
                target: Vec2::ZERO,
                max_force: 1000.0 * mass,
                frequency_hz: 5.0,
                damping_ratio: 0.7,
            },
        ))
        .expect("joint");
    w.set_mouse_target(j, Vec2::new(2.0, 1.0)).expect("joint");
    for _ in 0..180 {
        w.step(GAME_STEP, &mut NoListener);
    }
    let p = w.body(b).expect("body").position();
    assert!((p - Vec2::new(2.0, 1.0)).length() < 0.05, "body at {p:?}");
    assert_eq!(w.joint(j).expect("joint").body_b(), None);
    // A mouse joint with a second body is refused.
    let other = body(&mut w, BodyType::Dynamic, Vec2::ZERO);
    let mut def = JointDef::mouse(b, MouseJointDef::default());
    def.body_b = Some(other);
    assert_eq!(w.create_joint(&def), Err(PhysicsError::UnexpectedBodyB));
}

#[test]
fn damping_uses_the_clamped_linear_factor_d17() {
    let mut w = World::new(WorldDef {
        gravity: Vec2::ZERO,
        ..WorldDef::default()
    });
    let frozen = w
        .create_body(&BodyDef {
            body_type: BodyType::Dynamic,
            linear_velocity: Vec2::new(3.0, 0.0),
            linear_damping: 90.0,
            ..BodyDef::default()
        })
        .expect("body");
    let damped = w
        .create_body(&BodyDef {
            body_type: BodyType::Dynamic,
            position: Vec2::new(10.0, 0.0),
            linear_velocity: Vec2::new(3.0, 0.0),
            linear_damping: 1.0,
            ..BodyDef::default()
        })
        .expect("body");
    w.step(GAME_STEP, &mut NoListener);
    assert_eq!(w.body(frozen).expect("body").linear_velocity(), Vec2::ZERO);
    let v = w.body(damped).expect("body").linear_velocity().x;
    assert_eq!(v, 3.0 * (1.0 - GAME_STEP * 1.0));
}

#[test]
fn ignore_gravity_and_gravity_scale_d27() {
    let mut w = World::default();
    let floating = w
        .create_body(&BodyDef {
            body_type: BodyType::Dynamic,
            ignore_gravity: true,
            ..BodyDef::default()
        })
        .expect("body");
    let light = w
        .create_body(&BodyDef {
            body_type: BodyType::Dynamic,
            gravity_scale: 0.1,
            ..BodyDef::default()
        })
        .expect("body");
    w.step(GAME_STEP, &mut NoListener);
    assert_eq!(
        w.body(floating).expect("body").linear_velocity(),
        Vec2::ZERO
    );
    let v = w.body(light).expect("body").linear_velocity().y;
    assert_eq!(v, GAME_STEP * (0.1 * -9.82));
    assert!(w.set_gravity_scale(light, f32::NAN).is_err());
    assert!(w.set_gravity_scale(light, f32::INFINITY).is_err());
    w.set_ignore_ccd(light, true).expect("body");
    assert!(w.body(light).expect("body").ignores_ccd());
}

#[test]
fn force_without_point_acts_at_the_body_origin_d29() {
    let mut w = World::new(WorldDef {
        gravity: Vec2::ZERO,
        ..WorldDef::default()
    });
    let b = body(&mut w, BodyType::Dynamic, Vec2::ZERO);
    // Centre of mass at (1, 0), away from the origin.
    w.create_fixture(
        b,
        FixtureDef::new(
            PolygonShape::new_oriented_box(0.5, 0.5, Vec2::new(1.0, 0.0), 0.0).expect("box"),
        )
        .density(1.0),
    )
    .expect("fixture");
    w.set_awake(b, false).expect("body");
    w.apply_force_at_origin(b, Vec2::new(0.0, 10.0))
        .expect("body");
    let body = w.body(b).expect("body");
    assert!(body.is_awake());
    // torque = cross(origin − centre, F) = cross((−1, 0), (0, 10)) = −10.
    assert_eq!(body.torque(), -10.0);
    // An impulse without a point acts at the centre: no spin.
    w.apply_linear_impulse_to_center(b, Vec2::new(0.0, 1.0))
        .expect("body");
    assert_eq!(w.body(b).expect("body").angular_velocity(), 0.0);
}

#[test]
fn static_bodies_report_their_summed_mass_d13() {
    let mut w = World::default();
    let s = body(&mut w, BodyType::Static, Vec2::ZERO);
    boxed(&mut w, s, 0.5, Filter::default()); // 1 m² × 10
    boxed(&mut w, s, 1.0, Filter::default()); // 4 m² × 10
    let body = w.body(s).expect("body");
    assert_eq!(body.mass(), 50.0);
    assert_eq!(body.inv_mass(), 0.0);
    assert_eq!(body.inv_inertia(), 0.0);
    assert_eq!(body.local_center(), Vec2::ZERO);
    let k = body_with(&mut w, BodyType::Kinematic);
    assert_eq!(w.body(k).expect("body").mass(), 0.0);
}

fn body_with(w: &mut World, t: BodyType) -> BodyHandle {
    let b = body(w, t, Vec2::new(5.0, 5.0));
    boxed(w, b, 0.5, Filter::default());
    b
}

#[test]
fn capsule_mass_sums_three_overlapping_fixtures_in_order_d12() {
    let mut w = World::default();
    let b = body(&mut w, BodyType::Dynamic, Vec2::ZERO);
    let (r, h) = (0.25f32, 1.0f32);
    w.create_fixture(
        b,
        FixtureDef::new(PolygonShape::new_box(r, h / 2.0).expect("box")).density(10.0),
    )
    .expect("fixture");
    for y in [h / 2.0, -h / 2.0] {
        w.create_fixture(
            b,
            FixtureDef::new(CircleShape::new(r, Vec2::new(0.0, y)).expect("circle")).density(10.0),
        )
        .expect("fixture");
    }
    let m = w.body(b).expect("body").mass();
    let expected = 10.0 * (2.0 * r * h) + 2.0 * (10.0 * std::f32::consts::PI * r * r);
    assert!((m - expected).abs() < 1e-4);
    assert_eq!(w.body(b).expect("body").fixtures().len(), 3);
}

#[test]
fn set_transform_runs_a_pair_search_d28() {
    let mut w = World::default();
    let a = body(&mut w, BodyType::Static, Vec2::ZERO);
    boxed(&mut w, a, 0.5, Filter::default());
    let b = body(&mut w, BodyType::Dynamic, Vec2::new(10.0, 0.0));
    boxed(&mut w, b, 0.5, Filter::default());
    w.step(GAME_STEP, &mut NoListener);
    assert_eq!(w.contact_count(), 0);
    w.set_transform(b, Vec2::new(0.5, 0.0), 0.0).expect("body");
    assert_eq!(w.contact_count(), 1);

    let mut w = World::default();
    let a = body(&mut w, BodyType::Static, Vec2::ZERO);
    boxed(&mut w, a, 0.5, Filter::default());
    let b = body(&mut w, BodyType::Dynamic, Vec2::new(10.0, 0.0));
    boxed(&mut w, b, 0.5, Filter::default());
    w.step(GAME_STEP, &mut NoListener);
    w.set_transform_ignore_contacts(b, Vec2::new(0.5, 0.0), 0.0)
        .expect("body");
    assert_eq!(w.contact_count(), 0);
    // Found at the end of the next step's solve.
    w.step(GAME_STEP, &mut NoListener);
    assert_eq!(w.contact_count(), 1);
}

#[test]
fn proxy_aabb_is_the_creation_time_copy_d9() {
    let mut w = World::default();
    let b = body(&mut w, BodyType::Dynamic, Vec2::new(0.0, 0.0));
    let f = boxed(&mut w, b, 0.5, Filter::default());
    let before = w.fixture_proxy_aabb(f, 0).expect("proxy");
    for _ in 0..30 {
        w.step(GAME_STEP, &mut NoListener);
    }
    assert!(w.body(b).expect("body").position().y < -0.5);
    assert_eq!(w.fixture_proxy_aabb(f, 0), Some(before));
}

/// Records every event as a string, in order.
#[derive(Default)]
struct Recorder {
    log: Vec<String>,
}

impl ContactListener for Recorder {
    fn fixture_collision(
        &mut self,
        _w: &World,
        _c: ContactHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) -> bool {
        self.log
            .push(format!("fix-begin {} {}", fixture.index(), other.index()));
        true
    }
    fn body_collision(
        &mut self,
        _w: &World,
        _c: ContactHandle,
        body: BodyHandle,
        _fixture: FixtureHandle,
        _other: FixtureHandle,
    ) -> bool {
        self.log.push(format!("body-begin {}", body.index()));
        true
    }
    fn fixture_separation(
        &mut self,
        _w: &World,
        _c: ContactHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) {
        self.log
            .push(format!("fix-sep {} {}", fixture.index(), other.index()));
    }
    fn body_separation(
        &mut self,
        _w: &World,
        _c: ContactHandle,
        body: BodyHandle,
        _fixture: FixtureHandle,
        _other: FixtureHandle,
    ) {
        self.log.push(format!("body-sep {}", body.index()));
    }
}

#[test]
fn begin_and_separation_event_order_d23_d24() {
    let mut w = World::default();
    let ground = w
        .create_body(&BodyDef {
            events: true,
            ..BodyDef::default()
        })
        .expect("body");
    let g = w
        .create_fixture(
            ground,
            FixtureDef::new(PolygonShape::new_box(5.0, 0.5).expect("box")).events(true),
        )
        .expect("fixture");
    let b = w
        .create_body(&BodyDef {
            body_type: BodyType::Dynamic,
            position: Vec2::new(0.0, 0.99),
            events: true,
            ..BodyDef::default()
        })
        .expect("body");
    let c = w
        .create_fixture(
            b,
            FixtureDef::new(CircleShape::new(0.5, Vec2::ZERO).expect("circle"))
                .density(1.0)
                .events(true),
        )
        .expect("fixture");
    let mut rec = Recorder::default();
    w.step(GAME_STEP, &mut rec);
    // Polygon–circle: the polygon (ground) is fixture A (D26).
    assert_eq!(
        rec.log,
        vec![
            format!("fix-begin {} {}", g.index(), c.index()),
            format!("fix-begin {} {}", c.index(), g.index()),
            format!("body-begin {}", ground.index()),
            format!("body-begin {}", b.index()),
        ]
    );
    rec.log.clear();
    // Destroying the touching body fires the separation events.
    w.destroy_body(b, &mut rec).expect("body");
    assert_eq!(
        rec.log,
        vec![
            format!("fix-sep {} {}", g.index(), c.index()),
            format!("fix-sep {} {}", c.index(), g.index()),
            format!("body-sep {}", ground.index()),
            format!("body-sep {}", b.index()),
        ]
    );
    assert_eq!(w.contact_count(), 0);
}

#[test]
fn disabling_a_body_removes_proxies_and_contacts() {
    let mut w = World::default();
    let a = body(&mut w, BodyType::Static, Vec2::ZERO);
    boxed(&mut w, a, 0.5, Filter::default());
    let b = body(&mut w, BodyType::Dynamic, Vec2::new(0.5, 0.5));
    boxed(&mut w, b, 0.5, Filter::default());
    w.step(GAME_STEP, &mut NoListener);
    assert_eq!(w.contact_count(), 1);
    assert_eq!(w.proxy_count(), 2);
    w.set_enabled(b, false, &mut NoListener).expect("body");
    assert_eq!(w.contact_count(), 0);
    assert_eq!(w.proxy_count(), 1);
    w.step(GAME_STEP, &mut NoListener);
    w.set_enabled(b, true, &mut NoListener).expect("body");
    assert_eq!(w.proxy_count(), 2);
    w.step(GAME_STEP, &mut NoListener);
    assert_eq!(w.contact_count(), 1);
}

#[test]
fn deferred_adds_and_removes_apply_at_the_next_step_d35() {
    let mut w = World::default();
    let b = w
        .create_body_deferred(&BodyDef {
            body_type: BodyType::Dynamic,
            ..BodyDef::default()
        })
        .expect("body");
    boxed(&mut w, b, 0.5, Filter::default());
    assert_eq!(w.body_count(), 0);
    assert_eq!(w.proxy_count(), 0);
    w.step(GAME_STEP, &mut NoListener);
    assert_eq!(w.body_count(), 1);
    assert_eq!(w.proxy_count(), 1);
    // It was simulated in that step.
    assert!(w.body(b).expect("body").linear_velocity().y < 0.0);

    w.destroy_body_deferred(b).expect("body");
    assert!(w.body(b).is_some());
    w.step(GAME_STEP, &mut NoListener);
    assert!(w.body(b).is_none());
    assert_eq!(w.body_count(), 0);
    assert_eq!(w.proxy_count(), 0);
}

#[test]
fn bodies_keep_creation_order_after_removal_d34() {
    let mut w = World::default();
    let bodies: Vec<BodyHandle> = (0..5)
        .map(|i| body(&mut w, BodyType::Dynamic, Vec2::new(i as f32 * 3.0, 0.0)))
        .collect();
    w.destroy_body(bodies[1], &mut NoListener).expect("body");
    let order: Vec<BodyHandle> = w.bodies().collect();
    assert_eq!(order, vec![bodies[0], bodies[2], bodies[3], bodies[4]]);
    // A new body goes to the end even when it reuses a freed slot.
    let n = body(&mut w, BodyType::Dynamic, Vec2::ZERO);
    assert_eq!(w.bodies().last(), Some(n));
}

#[test]
fn stale_handles_and_bad_input_are_errors() {
    let mut w = World::default();
    let b = body(&mut w, BodyType::Dynamic, Vec2::ZERO);
    w.destroy_body(b, &mut NoListener).expect("body");
    assert_eq!(
        w.set_linear_velocity(b, Vec2::ZERO),
        Err(PhysicsError::InvalidBody)
    );
    assert!(w.body(b).is_none());
    assert!(
        w.create_body(&BodyDef {
            position: Vec2::new(f32::NAN, 0.0),
            ..BodyDef::default()
        })
        .is_err()
    );
    let a = body(&mut w, BodyType::Dynamic, Vec2::ZERO);
    assert_eq!(
        w.create_joint(&JointDef::new(
            a,
            a,
            JointKindDef::Weld(WeldJointDef::default())
        )),
        Err(PhysicsError::SameBody)
    );
    // A NaN step is ignored.
    w.step(f32::NAN, &mut NoListener);
}

#[test]
fn revolute_limits_and_motor() {
    let mut w = World::default();
    let anchor = body(&mut w, BodyType::Static, Vec2::new(0.0, 10.0));
    let arm = body(&mut w, BodyType::Dynamic, Vec2::new(1.0, 10.0));
    boxed(&mut w, arm, 0.25, Filter::default());
    let j = w
        .create_joint(&JointDef::new(
            anchor,
            arm,
            JointKindDef::Revolute(RevoluteJointDef {
                local_anchor_b: Vec2::new(-1.0, 0.0),
                enable_limit: true,
                lower_angle: -0.5,
                upper_angle: 0.5,
                ..RevoluteJointDef::default()
            }),
        ))
        .expect("joint");
    for _ in 0..240 {
        w.step(GAME_STEP, &mut NoListener);
    }
    // Gravity swings the arm down until the lower limit holds it.
    let angle = w.revolute_joint_angle(j).expect("angle");
    assert!((angle + 0.5).abs() < 0.05, "angle {angle}");

    // A strong motor drives it to the upper limit.
    w.set_motor_enabled(j, true).expect("joint");
    w.set_max_motor_torque(j, 1000.0).expect("joint");
    w.set_motor_speed(j, 2.0).expect("joint");
    for _ in 0..120 {
        w.step(GAME_STEP, &mut NoListener);
    }
    let angle = w.revolute_joint_angle(j).expect("angle");
    assert!((angle - 0.5).abs() < 0.05, "angle {angle}");
    assert!(w.set_mouse_target(j, Vec2::ZERO).is_err());
}
