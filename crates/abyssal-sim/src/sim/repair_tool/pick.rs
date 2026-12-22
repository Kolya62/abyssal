// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The two game ray queries the tool uses: the closest hit and all hits,
//! with the shared fixture filter and the global "last pick" state.
//!
//! Rules: `docs/specs/repair-tool.md` §5.

use abyssal_core::collections::HashMap;

use abyssal_physics::{Aabb, BodyHandle, FixtureHandle, Vec2, World as Solver};
use bevy_ecs::prelude::{Resource, World};

use crate::physics::category;
use crate::sim::Physics;

/// The global last-pick state (§5): written by every pick query (§17
/// item 5: kept as a simulation resource so stale values carry over).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub struct LastPick {
    /// Picked position (sim units, in the space of the query).
    pub position: Vec2,
    /// Fraction along the ray.
    pub fraction: f32,
    /// Surface normal (zero when nothing was hit).
    pub normal: Vec2,
    /// The picked fixture.
    pub fixture: Option<FixtureHandle>,
}

/// One accepted fixture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PickHit {
    /// Its body.
    pub body: BodyHandle,
    /// The fixture.
    pub fixture: FixtureHandle,
    /// Fraction along the ray.
    pub fraction: f32,
    /// Hit point (sim).
    pub point: Vec2,
    /// Surface normal.
    pub normal: Vec2,
}

/// The inputs of a pick besides the segment.
pub struct PickFilter<'a> {
    /// Category mask; `None` = every category.
    pub mask: Option<u32>,
    /// Sensors are skipped.
    pub ignore_sensors: bool,
    /// Bodies that are never hit.
    pub ignored: &'a [BodyHandle],
    /// Extra rule; false rejects the fixture.
    pub custom: &'a dyn Fn(&Solver, FixtureHandle) -> bool,
    /// Fixtures containing the start point count (fraction 0).
    pub allow_inside: bool,
}

/// The fixture filter shared by both queries (§5.3).
pub fn passes(solver: &Solver, fixture: FixtureHandle, filter: &PickFilter<'_>) -> bool {
    let Some(f) = solver.fixture(fixture) else {
        return false;
    };
    if filter.ignore_sensors && f.is_sensor() {
        return false;
    }
    let cats = f.filter().categories;
    // Plain item bodies are never picked.
    if cats == category::NONE || cats == category::ITEM {
        return false;
    }
    if !(filter.custom)(solver, fixture) {
        return false;
    }
    if let Some(mask) = filter.mask
        && cats & mask != mask
        && mask & cats != cats
    {
        return false;
    }
    if filter.ignored.contains(&f.body()) {
        return false;
    }
    let platform_wanted = filter.mask.is_some_and(|m| m & category::PLATFORM != 0);
    !(cats & category::PLATFORM != 0 && !platform_wanted)
}

/// The first fixture (in query order) that passes the filter and whose
/// shape contains `p` (§5.1 step 2), skipping `skip` bodies.
fn inside(
    solver: &Solver,
    p: Vec2,
    filter: &PickFilter<'_>,
    skip: &[BodyHandle],
) -> Option<FixtureHandle> {
    let aabb = Aabb {
        lower_bound: Vec2::new(p.x - 0.001, p.y - 0.001),
        upper_bound: Vec2::new(p.x + 0.001, p.y + 0.001),
    };
    let mut candidates = Vec::new();
    solver.query_aabb(&aabb, |fx| {
        candidates.push(fx);
        true
    });
    candidates.into_iter().find(|&fx| {
        let Some(f) = solver.fixture(fx) else {
            return false;
        };
        if skip.contains(&f.body()) || !passes(solver, fx, filter) {
            return false;
        }
        solver
            .body(f.body())
            .is_some_and(|b| f.shape().test_point(b.transform(), p))
    })
}

fn mask_bits(filter: &PickFilter<'_>) -> u32 {
    filter.mask.unwrap_or(u32::MAX)
}

/// Closest hit (`PickBody`, §5.1). Updates [`LastPick`] unless the segment
/// is degenerate.
pub fn pick_body(
    world: &mut World,
    start: Vec2,
    end: Vec2,
    filter: &PickFilter<'_>,
) -> Option<PickHit> {
    let d = end - start;
    if d.x * d.x + d.y * d.y < 0.0001 {
        return None;
    }
    let (hit, last) = {
        let physics = world.get_resource::<Physics>()?;
        closest(physics.0.solver(), start, end, filter)
    };
    world.insert_resource(last);
    hit
}

/// §5.1 on a solver: the hit and the new last-pick value.
pub fn closest(
    solver: &Solver,
    start: Vec2,
    end: Vec2,
    filter: &PickFilter<'_>,
) -> (Option<PickHit>, LastPick) {
    let d = end - start;
    if filter.allow_inside
        && let Some(fx) = inside(solver, start, filter, &[])
    {
        let len = (d.x * d.x + d.y * d.y).sqrt();
        let normal = if len > 0.0 {
            Vec2::new(d.x / len, d.y / len)
        } else {
            Vec2::ZERO
        };
        let body = solver.fixture(fx).map(|f| f.body()).unwrap_or_default();
        let hit = PickHit {
            body,
            fixture: fx,
            fraction: 0.0,
            point: start,
            normal,
        };
        let last = LastPick {
            position: start,
            fraction: 0.0,
            normal,
            fixture: Some(fx),
        };
        return (Some(hit), last);
    }
    let mut best: Option<PickHit> = None;
    solver.ray_cast_filtered(
        start,
        end,
        mask_bits(filter),
        |fx, point, normal, fraction| {
            if !passes(solver, fx, filter) {
                return -1.0;
            }
            if best.is_none_or(|b| fraction < b.fraction) {
                let body = solver.fixture(fx).map(|f| f.body()).unwrap_or_default();
                best = Some(PickHit {
                    body,
                    fixture: fx,
                    fraction,
                    point,
                    normal,
                });
            }
            fraction
        },
    );
    let last = match best {
        Some(h) => LastPick {
            position: start + h.fraction * d,
            fraction: h.fraction,
            normal: h.normal,
            fixture: Some(h.fixture),
        },
        None => LastPick {
            position: end,
            fraction: 1.0,
            normal: Vec2::ZERO,
            fixture: None,
        },
    };
    (best, last)
}

/// The result of [`pick_bodies`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AllHits {
    /// Bodies sorted by distance (stable), one entry per accepted fixture.
    pub bodies: Vec<BodyHandle>,
    /// Fraction per body (the last fixture of a body wins).
    pub dist: HashMap<BodyHandle, f32>,
}

impl AllHits {
    /// `dist` of a body; 0 when it is not in the list (§5.2 step 5).
    pub fn dist(&self, body: BodyHandle) -> f32 {
        self.dist.get(&body).copied().unwrap_or(0.0)
    }
}

/// All hits (`PickBodies`, §5.2). The last pick becomes the last accepted
/// fixture in traversal order, whatever its fraction; it is left untouched
/// when nothing passes.
pub fn pick_bodies(world: &mut World, start: Vec2, end: Vec2, filter: &PickFilter<'_>) -> AllHits {
    let (hits, last) = {
        let Some(physics) = world.get_resource::<Physics>() else {
            return AllHits::default();
        };
        let prev = world
            .get_resource::<LastPick>()
            .copied()
            .unwrap_or_default();
        all(physics.0.solver(), start, end, filter, prev)
    };
    world.insert_resource(last);
    hits
}

/// §5.2 on a solver, given the previous last pick.
pub fn all(
    solver: &Solver,
    start: Vec2,
    mut end: Vec2,
    filter: &PickFilter<'_>,
    previous: LastPick,
) -> (AllHits, LastPick) {
    let d = end - start;
    if d.x * d.x + d.y * d.y < 0.00001 {
        end = Vec2::new(end.x + 0.001, end.y);
    }
    let mut out = AllHits::default();
    let mut last = previous;
    solver.ray_cast_filtered(
        start,
        end,
        mask_bits(filter),
        |fx, point, normal, fraction| {
            if !passes(solver, fx, filter) {
                return -1.0;
            }
            let body = solver.fixture(fx).map(|f| f.body()).unwrap_or_default();
            out.bodies.push(body);
            out.dist.insert(body, fraction);
            last = LastPick {
                position: point,
                fraction,
                normal,
                fixture: Some(fx),
            };
            1.0
        },
    );
    if filter.allow_inside
        && let Some(fx) = inside(solver, start, filter, &out.bodies)
    {
        let body = solver.fixture(fx).map(|f| f.body()).unwrap_or_default();
        out.bodies.push(body);
        out.dist.insert(body, 0.0);
        last = LastPick {
            position: start,
            fraction: 0.0,
            normal: last.normal,
            fixture: Some(fx),
        };
    }
    // Stable sort (§17 item 14).
    let dist = out.dist.clone();
    out.bodies.sort_by(|a, b| {
        let x = dist.get(a).copied().unwrap_or(0.0);
        let y = dist.get(b).copied().unwrap_or(0.0);
        x.total_cmp(&y)
    });
    (out, last)
}
