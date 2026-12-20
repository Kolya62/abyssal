// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Unit tests of the pure rules of `docs/specs/repair-tool.md`: the pick
//! queries and fixture filter (§5), the barrel offset and the hull
//! correction (§4.4), the active timer (§4.6), the extinguish sampling
//! (§6.5), the item bar comparison (§9.2) and the f32 numbers of §7 and
//! §18.

use abyssal_content::prefabs::repair_tool::RepairToolDef;
use abyssal_physics::{
    BodyDef, BodyHandle, BodyType, Filter, FixtureDef, FixtureHandle, PolygonShape, Vec2,
    World as Solver, WorldDef,
};

use super::fix::bar_nearly_equal;
use super::pick::{LastPick, PickFilter, all, closest, passes};
use super::ray::{barrel_offset, segment_rect_intersection};
use super::{ACTIVE_TIME, STEP};
use crate::Rect;
use crate::physics::category;

/// A static box at `center` (sim) with half sizes `half` and `categories`.
fn static_box(
    solver: &mut Solver,
    center: Vec2,
    half: [f32; 2],
    categories: u32,
    sensor: bool,
) -> (BodyHandle, FixtureHandle) {
    let body = solver
        .create_body(&BodyDef {
            body_type: BodyType::Static,
            position: center,
            ..BodyDef::default()
        })
        .expect("body");
    let shape = PolygonShape::new_box(half[0], half[1]).expect("shape");
    let fx = solver
        .create_fixture(
            body,
            FixtureDef::new(shape)
                .filter(Filter {
                    categories,
                    mask: category::ALL,
                    group: 0,
                })
                .sensor(sensor),
        )
        .expect("fixture");
    (body, fx)
}

fn any(_: &Solver, _: FixtureHandle) -> bool {
    true
}

fn filter<'a>(mask: Option<u32>, ignored: &'a [BodyHandle], inside: bool) -> PickFilter<'a> {
    PickFilter {
        mask,
        ignore_sensors: false,
        ignored,
        custom: &any,
        allow_inside: inside,
    }
}

const TOOL_MASK: u32 = category::WALL
    | category::ITEM
    | category::LEVEL
    | category::REPAIRABLE_WALL
    | category::ITEM_BLOCKING
    | category::CHARACTER;

#[test]
fn closest_hit_clips_to_the_nearest_accepted_fixture() {
    let mut s = Solver::new(WorldDef::default());
    let (far, _) = static_box(
        &mut s,
        Vec2::new(3.0, 0.0),
        [0.1, 1.0],
        category::WALL,
        false,
    );
    let (near, _) = static_box(
        &mut s,
        Vec2::new(1.0, 0.0),
        [0.1, 1.0],
        category::WALL,
        false,
    );
    let f = filter(Some(TOOL_MASK), &[], false);
    let (hit, last) = closest(&s, Vec2::ZERO, Vec2::new(5.0, 0.0), &f);
    let hit = hit.expect("hit");
    assert_eq!(hit.body, near);
    assert!((hit.fraction - 0.9 / 5.0).abs() < 1e-5);
    assert_eq!(last.fixture, Some(hit.fixture));
    assert!((last.position.x - 0.9).abs() < 1e-5);
    // Ignoring the near body finds the far one.
    let ignored = [near];
    let f = filter(Some(TOOL_MASK), &ignored, false);
    assert_eq!(
        closest(&s, Vec2::ZERO, Vec2::new(5.0, 0.0), &f)
            .0
            .map(|h| h.body),
        Some(far)
    );
    // Nothing hit: fraction 1 at the end, zero normal.
    let (hit, last) = closest(&s, Vec2::new(0.0, 5.0), Vec2::new(5.0, 5.0), &f);
    assert!(hit.is_none());
    assert_eq!(last.fraction, 1.0);
    assert_eq!(last.position, Vec2::new(5.0, 5.0));
    assert_eq!(last.normal, Vec2::ZERO);
}

#[test]
fn inside_fixture_counts_at_fraction_zero() {
    let mut s = Solver::new(WorldDef::default());
    let (b, _) = static_box(&mut s, Vec2::ZERO, [1.0, 1.0], category::WALL, false);
    let f = filter(Some(TOOL_MASK), &[], true);
    let (hit, last) = closest(&s, Vec2::ZERO, Vec2::new(4.0, 0.0), &f);
    let hit = hit.expect("inside");
    assert_eq!((hit.body, hit.fraction), (b, 0.0));
    // Normal = ray direction.
    assert_eq!(last.normal, Vec2::new(1.0, 0.0));
    // Without the flag a ray starting inside a polygon reports nothing.
    let f = filter(Some(TOOL_MASK), &[], false);
    assert!(closest(&s, Vec2::ZERO, Vec2::new(4.0, 0.0), &f).0.is_none());
}

#[test]
fn plain_item_fixtures_and_platforms_are_never_picked() {
    let mut s = Solver::new(WorldDef::default());
    let (_, item) = static_box(
        &mut s,
        Vec2::new(1.0, 0.0),
        [0.1, 1.0],
        category::ITEM,
        false,
    );
    let (_, platform) = static_box(
        &mut s,
        Vec2::new(2.0, 0.0),
        [0.1, 1.0],
        category::PLATFORM,
        false,
    );
    let (_, damageable) = static_box(
        &mut s,
        Vec2::new(3.0, 0.0),
        [0.1, 1.0],
        category::CHARACTER,
        false,
    );
    let f = filter(Some(TOOL_MASK), &[], false);
    assert!(!passes(&s, item, &f));
    assert!(!passes(&s, platform, &f));
    assert!(passes(&s, damageable, &f));
    // §5.3 rule 3: categories ⊂ mask or mask ⊂ categories.
    let (_, both) = static_box(
        &mut s,
        Vec2::new(4.0, 0.0),
        [0.1, 1.0],
        category::WALL | category::PROJECTILE,
        false,
    );
    assert!(!passes(&s, both, &f));
    let f = filter(Some(category::WALL), &[], false);
    assert!(passes(&s, both, &f));
    // Sensors only when not ignored.
    let (_, sensor) = static_box(
        &mut s,
        Vec2::new(5.0, 0.0),
        [0.1, 1.0],
        category::WALL,
        true,
    );
    assert!(passes(&s, sensor, &f));
    let f = PickFilter {
        ignore_sensors: true,
        ..filter(Some(category::WALL), &[], false)
    };
    assert!(!passes(&s, sensor, &f));
}

#[test]
fn all_hits_sorted_with_stale_last_pick() {
    let mut s = Solver::new(WorldDef::default());
    let (a, _) = static_box(
        &mut s,
        Vec2::new(1.0, 0.0),
        [0.1, 1.0],
        category::WALL,
        false,
    );
    let (b, _) = static_box(
        &mut s,
        Vec2::new(2.0, 0.0),
        [0.1, 1.0],
        category::WALL,
        false,
    );
    let (c, _) = static_box(
        &mut s,
        Vec2::new(3.0, 0.0),
        [0.1, 1.0],
        category::WALL,
        false,
    );
    let f = filter(Some(TOOL_MASK), &[], true);
    let prev = LastPick {
        fraction: 0.123,
        ..LastPick::default()
    };
    let (hits, last) = all(&s, Vec2::ZERO, Vec2::new(5.0, 0.0), &f, prev);
    assert_eq!(hits.bodies, vec![a, b, c]);
    assert!((hits.dist(b) - 1.9 / 5.0).abs() < 1e-5);
    // The last pick is the last reported fixture, one of the three.
    assert!(last.fixture.is_some());
    assert!(
        [0.9f32, 1.9, 2.9]
            .iter()
            .any(|x| (last.fraction - x / 5.0).abs() < 1e-5)
    );
    // A body not in the list reads 0.
    assert_eq!(hits.dist(BodyHandle::default()), 0.0);
    // Nothing hit: the previous last pick stays.
    let (hits, last) = all(&s, Vec2::new(0.0, 5.0), Vec2::new(5.0, 5.0), &f, prev);
    assert!(hits.bodies.is_empty());
    assert_eq!(last, prev);
}

#[test]
fn barrel_offset_mirrors_and_rotates() {
    let mut errors = Vec::new();
    let el = abyssal_xml::Document::parse(r#"<RepairTool barrelpos="35,12"/>"#)
        .expect("xml")
        .root;
    let def = RepairToolDef::parse(&el, 0, &mut errors);
    // No body: unchanged.
    assert_eq!(barrel_offset(&def, None, -1.0), [35.0, 12.0]);
    assert_eq!(barrel_offset(&def, Some(0.0), 1.0), [35.0, 12.0]);
    // Facing left: x negated, then rotated.
    assert_eq!(barrel_offset(&def, Some(0.0), -1.0), [-35.0, 12.0]);
    let b = barrel_offset(&def, Some(std::f32::consts::FRAC_PI_2), 1.0);
    assert!((b[0] + 12.0).abs() < 1e-4 && (b[1] - 35.0).abs() < 1e-4);
}

#[test]
fn hull_edge_intersection_order_and_limits() {
    // Hull x −100…100, y 0…−200 (top edge at 0).
    let r = Rect {
        x: -100,
        y: 0,
        w: 200,
        h: 200,
    };
    // Leaving through the top.
    assert_eq!(
        segment_rect_intersection([0.0, -100.0], [0.0, 50.0], &r),
        Some([0.0, 0.0])
    );
    // Through the right edge.
    let p = segment_rect_intersection([50.0, -100.0], [150.0, -100.0], &r).expect("right");
    assert_eq!(p, [100.0, -100.0]);
    // A segment ending exactly on an edge crosses it (sign 0).
    assert!(segment_rect_intersection([0.0, -100.0], [100.0, -100.0], &r).is_some());
    // Inside without crossing.
    assert!(segment_rect_intersection([0.0, -100.0], [10.0, -110.0], &r).is_none());
    // A vertical segment along a vertical edge: the slope is infinite,
    // the crossing coordinate NaN, the range test fails; it still crosses
    // the bottom edge.
    let p = segment_rect_intersection([100.0, -100.0], [100.0, -300.0], &r);
    assert_eq!(p, Some([100.0, -200.0]));
}

#[test]
fn active_timer_lasts_seven_updates() {
    // §4.6: f32 0.1 − 6 dt > 0, the 7th update turns the tool off.
    let mut t = ACTIVE_TIME;
    for _ in 0..6 {
        t -= STEP;
    }
    assert!(t > 0.0, "{t}");
    t -= STEP;
    assert!(t <= 0.0);
}

#[test]
fn extinguish_sampling_gives_ten_samples_at_full_range() {
    // §6.5: f32 sums of 0.1 while ≤ 1.
    let mut x = 0.0f32;
    let mut n = 0;
    while x <= 1.0 {
        n += 1;
        x += 0.1;
    }
    assert_eq!(n, 10);
}

#[test]
fn item_bar_nearly_equal() {
    // §9.2.
    assert!(bar_nearly_equal(0.5, 0.5));
    assert!(bar_nearly_equal(0.0, 0.00005));
    assert!(!bar_nearly_equal(0.0, 0.0002));
    assert!(bar_nearly_equal(0.00003, -0.00004));
    assert!(bar_nearly_equal(1.0, 1.00005));
    assert!(!bar_nearly_equal(1.0, 0.9995));
    // A step of 0.0025 (plasma cutter on a door) passes the test.
    assert!(!bar_nearly_equal(0.9975, 1.0));
}

#[test]
fn wall_fix_amount_f32_order() {
    // §7.1: fix = amount × (1 + stat) × (1 + quality), then × dos.
    let fix: f32 = 2.0 * (1.0 + 0.0) * (1.0 + 3.0 * 0.1);
    assert!((fix * 0.55 - 1.43).abs() < 1e-6, "{}", fix * 0.55);
    // §18.1: 1.1 per tick from damage 90: below 20 after 64 ticks, 0
    // after 82.
    let mut d = 90.0f32;
    let mut gap_closed = None;
    for tick in 1..=200 {
        d = (d - 2.0 * 0.55).max(0.0);
        if gap_closed.is_none() && d < 20.0 {
            gap_closed = Some(tick);
        }
        if d == 0.0 {
            assert_eq!(tick, 82);
            break;
        }
    }
    assert_eq!(gap_closed, Some(64));
    // §7.3: burns per tick.
    assert_eq!(2.5 * STEP, 0.041_666_668);
    assert_eq!(4.0 * STEP, 0.066_666_67);
}
