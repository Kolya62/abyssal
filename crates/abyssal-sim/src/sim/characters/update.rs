// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The ragdoll update of one tick (the second pass of
//! [`crate::sim::TickSet::Animation`]).
//!
//! Rules: docs/specs/ragdoll.md §5 (steps), §6 (floor and levitation), §7
//! (water, buoyancy, drag, gap flow forces, limb loop), §8.3 (impacts),
//! §9.4 (body at rest), §12.1 (hull detection), §12.2 (teleport).
//!
//! The outside barriers of gaps (step 8) are in `crate::sim::gap_barriers`.
//! Not done (hooks for later specs): network positions (§5 step 4), client
//! visuals (steps 10, 18), level barriers (step 11, no level yet), status effects and attack
//! cooldowns of the limb update (§3.3 steps 2 and 5).

use abyssal_content::characters::{CanEnterSubmarine, LimbType};
use abyssal_core::random::{MtRandom, range_f32};
use abyssal_physics::{BodyHandle, FixtureHandle, Vec2, World as Solver};
use bevy_ecs::prelude::Entity;

use crate::EntityId;
use crate::physics::category;

use super::env::{CharacterStatics, Env};
use super::math::{dot, len, mul, normalize};
use super::ragdoll::{
    Part, Pose, Ragdoll, apply_capped_force, enabled, pose, reset_dynamics, set_pose, velocity,
    warn_err,
};
use super::{Character, CharacterEvent, DISPLAY_TO_SIM, SIM_TO_DISPLAY};

// Matches original behaviour: constants of ragdoll.md §14.
const SPEED_CAP: f32 = 64.0;
const BUOYANCY: f32 = 9.6;
const DRAG_CAP_PER_KG: f32 = 500.0;
const ANGULAR_DRAG: f32 = 0.08;
const FLOW_STUN_THRESHOLD: f32 = 5.0;
const FLOW_STUN: f32 = 0.5;
const FLOW_TOLERANCE_UP: f32 = 5.0;
const FLOW_TOLERANCE_DOWN: f32 = 1.0;
const FLOW_DISTANCE_FACTOR: f32 = 0.5;
const FLOW_FORCE: f32 = 0.035;
const LEVITATION_GAIN: f32 = 5.0;
const IMPACT_LOCKOUT: f32 = 0.25;
const OUTSIDE_GAP_MARGIN: f32 = 150.0;
const PUSH_OUT_MARGIN: f32 = 32.0;
const WAVE_SPACING: f32 = 32.0;

/// Sign with 0 for 0 (Rust's `signum` gives ±1 for ±0).
pub(crate) fn sign(x: f32) -> f32 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// What a pass produces for the rest of the world.
#[derive(Debug, Default)]
pub(crate) struct PassOut {
    /// Water-entry waves: hull, column, velocity change (§7.3 step 3).
    pub waves: Vec<(Entity, usize, f32)>,
    /// Events for health and effects.
    pub events: Vec<CharacterEvent>,
    /// Limbs that crossed a water surface (§7.3 step 3).
    pub splashes: Vec<Splash>,
}

/// [`CharacterEvent::Splash`] with the hull's entity.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Splash {
    pub character: EntityId,
    pub hull: Entity,
    pub at: [f32; 2],
    pub velocity: [f32; 2],
}

/// Everything one character's update works with.
pub(crate) struct Cx<'a> {
    pub solver: &'a mut Solver,
    pub env: &'a Env,
    pub statics: &'a CharacterStatics,
    pub rng: &'a mut MtRandom,
    pub time: f64,
    pub dt: f32,
    pub out: &'a mut PassOut,
}

impl Cx<'_> {
    /// World position (px) of a body in the ragdoll's space.
    pub fn world_px(&self, rd: &Ragdoll, p: Vec2) -> [f32; 2] {
        let o = self.env.sub_position(rd.sub);
        [p.x * SIM_TO_DISPLAY + o[0], p.y * SIM_TO_DISPLAY + o[1]]
    }
}

/// Water forces on a body (§7.2): buoyancy, quadratic drag, angular drag.
/// `h`, `r`: the body's height and radius (m).
pub(crate) fn water_forces(solver: &mut Solver, body: BodyHandle, multiplier: f32, h: f32, r: f32) {
    let Some(b) = solver.body(body) else {
        return;
    };
    let mass = b.mass();
    let v = b.linear_velocity();
    let w = b.angular_velocity();
    let mut force = Vec2::new(0.0, mass * BUOYANCY * multiplier);
    if v.length_squared() > 0.00001 {
        let speed = v.length();
        let magnitude =
            ((2.0 * speed) * (2.0 * speed) * (h + 2.0 * r).max(h)).min(DRAG_CAP_PER_KG * mass);
        force += mul(normalize(v), -magnitude);
    }
    apply_capped_force(solver, body, force, SPEED_CAP);
    warn_err(
        "torque",
        solver.apply_torque(body, -ANGULAR_DRAG * w * mass),
    );
}

/// One character's ragdoll update (§5).
pub(crate) fn update(cx: &mut Cx<'_>, ch: &mut Character, rd: &mut Ragdoll) {
    // 1. Skip.
    if !ch.enabled || ch.removed || rd.frozen || rd.invalid {
        return;
    }
    let Some(collider) = rd.collider().map(|c| c.body) else {
        return;
    };
    if cx.solver.body(collider).is_none() {
        return;
    }
    // 2. Impacts of the last step.
    ch.jolt = Default::default();
    apply_impacts(cx, ch, rd);
    // 3. Validity.
    if !check_validity(cx, rd) {
        return;
    }
    // 5. Distance from the collider.
    distance_check(cx, rd);
    // 6. Categories.
    rd.refresh_categories(cx.solver, rd.hull.is_some());
    // 7. Hull detection.
    find_hull(cx, ch, rd, None, false);
    // 9. Body at rest.
    body_at_rest(cx, ch, rd);
    // 12. Collider speed clamp.
    let Some(collider) = rd.collider().map(|c| c.body) else {
        return;
    };
    let v = velocity(cx.solver, collider);
    let clamped = Vec2::new(
        v.x.clamp(-SPEED_CAP, SPEED_CAP),
        v.y.clamp(-SPEED_CAP, SPEED_CAP),
    );
    if clamped != v {
        warn_err("velocity", cx.solver.set_linear_velocity(collider, clamped));
    }
    // 13. Floor and water.
    floor_and_water(cx, ch, rd);
    // 14. Gap flow forces.
    flow_forces(cx, ch, rd);
    // 15. Collider water forces.
    collider_water_forces(cx, ch, rd);
    // 16. Limb loop.
    limb_loop(cx, ch, rd);
    // 17. Levitation.
    levitate(cx, ch, rd);
    // 18.
    rd.force_not_standing = false;
}

/// §8.3: impacts queued during the last step.
fn apply_impacts(cx: &mut Cx<'_>, ch: &mut Character, rd: &mut Ragdoll) {
    let impacts = std::mem::take(&mut rd.impacts);
    let collider_on = rd.collider().is_some_and(|c| enabled(cx.solver, c.body));
    for imp in impacts {
        if ch.impact_damage_timer > 0.0 {
            continue;
        }
        if imp.other_dynamic_item {
            continue;
        }
        let counts = matches!(imp.own, Part::Collider(_)) || !collider_on;
        if !counts {
            continue;
        }
        if let Some((amount, excess)) = impact_damage(
            imp.velocity,
            imp.normal,
            ch.impact_tolerance,
            ch.stun_value() > 0.0,
            ch.max_vitality,
        ) {
            let limb = match imp.own {
                Part::Limb(i) => Some(i),
                Part::Collider(_) => None,
            };
            cx.out.events.push(CharacterEvent::ImpactDamage {
                character: ch.id,
                amount,
                point: cx.world_px(rd, imp.point),
                limb,
                velocity: [imp.velocity.x, imp.velocity.y],
            });
            ch.strongest_impact = ch.strongest_impact.max(excess);
            ch.impact_damage_timer = IMPACT_LOCKOUT;
        }
        // Harmless ones reach the view too (they calm a stronger shake).
        ch.jolt.impact = Some(ch.strongest_impact);
    }
}

/// §8.3 steps 3–4: the damage of one impact and its excess over the
/// tolerance (for the stun), `None` at or below the tolerance. The impact is
/// v · (−n) taken literally (§8.4: a reversed normal gives no damage); the
/// tolerance is halved while stunned or ragdolled.
pub(crate) fn impact_damage(
    velocity: Vec2,
    normal: Vec2,
    tolerance: f32,
    stunned: bool,
    max_vitality: f32,
) -> Option<(f32, f32)> {
    let impact = dot(velocity, mul(normal, -1.0));
    let tolerance = if stunned { tolerance * 0.5 } else { tolerance };
    (impact > tolerance).then(|| {
        (
            ((impact - tolerance) * 10.0).min(0.1 * max_vitality),
            impact - tolerance,
        )
    })
}

fn body_invalid(solver: &Solver, body: BodyHandle) -> (bool, bool) {
    let Some(b) = solver.body(body) else {
        return (false, false);
    };
    let p = b.position();
    let position_bad = !p.is_valid() || p.x.abs() > 1e10 || p.y.abs() > 1e10;
    let v = b.linear_velocity();
    let velocity_bad = !v.is_valid() || v.x.abs() > 1000.0 || v.y.abs() > 1000.0;
    let w = b.angular_velocity();
    let bad = position_bad
        || velocity_bad
        || !b.angle().is_finite()
        || !w.is_finite()
        || w.abs() > 1000.0;
    (bad, position_bad)
}

/// §5 step 3. Returns false when the ragdoll just became invalid.
fn check_validity(cx: &mut Cx<'_>, rd: &mut Ragdoll) -> bool {
    let Some(collider) = rd.collider().map(|c| c.body) else {
        return false;
    };
    let mut found = None;
    let (bad, position_bad) = body_invalid(cx.solver, collider);
    if bad {
        reset_dynamics(cx.solver, collider);
        found = Some(position_bad);
    } else {
        for l in &rd.limbs {
            let (bad, position_bad) = body_invalid(cx.solver, l.body);
            if bad {
                reset_dynamics(cx.solver, l.body);
                found = Some(position_bad);
                break;
            }
        }
    }
    let Some(position_bad) = found else {
        return true;
    };
    tracing::warn!("ragdoll: invalid body state, resetting the ragdoll");
    rd.invalid_ticks += 1;
    let active = rd.active_collider;
    if (position_bad || rd.invalid_ticks > 3)
        && let Some(c) = rd.colliders.get_mut(active)
    {
        set_pose(cx.solver, c.body, &mut c.prev, Vec2::ZERO, 0.0);
    }
    let at = rd
        .collider_pose(cx.solver)
        .map_or(Vec2::ZERO, |p| p.position);
    for l in &mut rd.limbs {
        set_pose(cx.solver, l.body, &mut l.prev, at, 0.0);
        reset_dynamics(cx.solver, l.body);
    }
    if rd.invalid_ticks > 3 {
        rd.invalid = true;
        rd.set_frozen(cx.solver, true, cx.dt);
        return false;
    }
    super::build::place_rest_pose(rd, cx.solver);
    true
}

/// §5 step 5: keeps the limbs near the collider.
fn distance_check(cx: &mut Cx<'_>, rd: &mut Ragdoll) {
    let (Some(c), Some(main)) = (rd.collider().cloned(), rd.main_limb()) else {
        return;
    };
    let cp = pose(cx.solver, c.body).position;
    let mp = pose(cx.solver, rd.limbs[main].body).position;
    let allowed = (2.0 * c.max_size()).max(1.0);
    let reset = 5.0 * allowed;
    let d = cp - mp;
    let dist = len(d);
    let mut snap = dist > reset;
    if !snap && dist > 0.3 && cx.time - rd.last_obstacle_hit >= 1.0 {
        let mut hit = false;
        cx.solver
            .ray_cast_filtered(cp, mp, category::WALL, |_, _, _, _| {
                hit = true;
                0.0
            });
        if hit {
            rd.last_obstacle_hit = cx.time;
            snap = true;
        }
    }
    if snap {
        rd.place_gliding(cx.solver, cp, true);
    } else if dist > allowed {
        let dir = normalize(d);
        for l in &rd.limbs {
            if l.severed {
                continue;
            }
            warn_err(
                "limb mask",
                cx.solver.set_collides_with(l.body, category::NONE),
            );
            apply_capped_force(cx.solver, l.body, mul(dir, l.mass * 10.0), 10.0);
        }
        rd.collisions_off = true;
    } else if rd.collisions_off {
        rd.place_gliding(cx.solver, cp, false);
        rd.collisions_off = false;
        rd.categories = category::NONE;
    }
}

/// §12.1 hull detection. `at`: a world position (px) instead of the
/// collider's; `set_in_water` as on spawn.
pub(crate) fn find_hull(
    cx: &mut Cx<'_>,
    ch: &mut Character,
    rd: &mut Ragdoll,
    at: Option<[f32; 2]>,
    set_in_water: bool,
) {
    let p = match at {
        Some(p) => p,
        None => {
            let Some(c) = rd.collider_pose(cx.solver) else {
                return;
            };
            cx.world_px(rd, c.position)
        }
    };
    if !p[0].is_finite() || !p[1].is_finite() {
        tracing::warn!(
            "character {}: hull lookup at a non-finite position",
            ch.id.0
        );
        return;
    }
    let current = rd.hull.and_then(|h| cx.env.hull(h));
    let new = cx.env.find_hull(p, current);
    if set_in_water {
        let below = new.is_none_or(|h| {
            let hull = &cx.env.hulls[h];
            p[1] < cx.env.sub(hull.sub).world[1] + hull.surface
        });
        if below {
            rd.in_water = true;
        }
    }
    if new == current {
        return;
    }
    let new_sub = new.map(|h| cx.env.hulls[h].sub);
    // 5. Cannot enter: push the collider out.
    if rd.can_enter() == CanEnterSubmarine::False && new_sub.is_some() {
        if let Some(h) = new {
            push_out(cx, rd, h, p);
        }
        return;
    }
    // 6. Partial creatures never switch into a submarine's space.
    if rd.can_enter() != CanEnterSubmarine::True {
        return;
    }
    // 7. Spaces.
    let old_sub = current.map(|h| cx.env.hulls[h].sub);
    match (old_sub, new_sub) {
        (Some(o), None) => {
            if must_wait(cx, rd, o, current, p) {
                return;
            }
            let s = cx.env.sub(o);
            rd.teleport(cx.solver, s.position_sim(), s.velocity);
            ch.impact_damage_timer = IMPACT_LOCKOUT;
        }
        (None, Some(n)) => {
            let s = cx.env.sub(n);
            rd.teleport(
                cx.solver,
                mul(s.position_sim(), -1.0),
                mul(s.velocity, -1.0),
            );
            ch.impact_damage_timer = IMPACT_LOCKOUT;
        }
        (Some(o), Some(n)) if o != n => {
            let mv = cx.env.sub(o).position_sim() - cx.env.sub(n).position_sim();
            rd.teleport(cx.solver, mv, Vec2::ZERO);
            ch.impact_damage_timer = IMPACT_LOCKOUT;
        }
        _ => {}
    }
    // 8. Set the hull.
    rd.hull = new.map(|h| cx.env.hulls[h].entity);
    rd.sub = new_sub;
}
/// §12.1 step 7: a character on its way out stays in the submarine's space
/// while it, or one of its limbs, is still at an open gap.
fn must_wait(cx: &Cx<'_>, rd: &Ragdoll, sub: usize, old: Option<usize>, p: [f32; 2]) -> bool {
    let near = |i: usize, p: [f32; 2], margin: f32| {
        let g = &cx.env.gaps[i];
        if g.open == 0.0 || g.in_intact_wall {
            return false;
        }
        let r = cx.env.gap_world_rect(i);
        let c = cx.env.gap_world_center(i);
        if g.horizontal {
            p[1] > r[3] && p[1] < r[1] && (c[0] - p[0]).abs() < margin
        } else {
            p[0] > r[0] && p[0] < r[2] && (c[1] - p[1]).abs() < margin
        }
    };
    if (0..cx.env.gaps.len()).any(|i| cx.env.gaps[i].sub == sub && near(i, p, OUTSIDE_GAP_MARGIN)) {
        return true;
    }
    let Some(old) = old else {
        return false;
    };
    rd.limbs.iter().filter(|l| !l.severed).any(|l| {
        let e = l.extent();
        let margin = (e[0] + e[1]) * SIM_TO_DISPLAY;
        let lp = cx.world_px(rd, pose(cx.solver, l.body).position);
        cx.env.hulls[old].gaps.iter().any(|&g| near(g, lp, margin))
    })
}

/// §12.1 step 5: pushes the collider of a creature that cannot enter out
/// of the hull (limbs follow through the distance check).
fn push_out(cx: &mut Cx<'_>, rd: &mut Ragdoll, hull: usize, p: [f32; 2]) {
    let r = cx.env.hull_world_rect(hull);
    let c = [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
    let (w, h) = (r[2] - r[0], r[1] - r[3]);
    let d = Vec2::new(p[0] - c[0], p[1] - c[1]);
    let dir = if d.length() < 0.001f32.sqrt() {
        Vec2::new(0.0, 1.0)
    } else {
        normalize(d)
    };
    let hw = w / 2.0 + PUSH_OUT_MARGIN;
    let hh = h / 2.0 + PUSH_OUT_MARGIN;
    let tx = if dir.x != 0.0 {
        hw / dir.x.abs()
    } else {
        f32::INFINITY
    };
    let ty = if dir.y != 0.0 {
        hh / dir.y.abs()
    } else {
        f32::INFINITY
    };
    let t = tx.min(ty);
    if t > w.max(h) {
        return;
    }
    let target_px = [c[0] + dir.x * t, c[1] + dir.y * t];
    let o = cx.env.sub_position(rd.sub);
    let target = Vec2::new(
        (target_px[0] - o[0]) * DISPLAY_TO_SIM,
        (target_px[1] - o[1]) * DISPLAY_TO_SIM,
    );
    let active = rd.active_collider;
    if let Some(col) = rd.colliders.get_mut(active) {
        let angle = pose(cx.solver, col.body).angle;
        // A normal transform set: it runs a pair search.
        warn_err("push out", cx.solver.set_transform(col.body, target, angle));
        col.prev = Pose {
            position: target,
            angle,
        };
    }
}

/// §9.4 body at rest.
fn body_at_rest(cx: &mut Cx<'_>, ch: &Character, rd: &mut Ragdoll) {
    if rd.simple_physics {
        return;
    }
    let collider_moving = rd
        .collider()
        .is_some_and(|c| velocity(cx.solver, c.body).length_squared() > 0.01);
    let awake = |l: &super::ragdoll::Limb| !(l.severed && l.fade_timer >= l.fade_time);
    if rd.in_water || collider_moving || ch.alive || rd.dragged {
        rd.rest_timer = 0.0;
        for l in &rd.limbs {
            if awake(l) {
                warn_err(
                    "limb",
                    cx.solver
                        .set_enabled(l.body, true, &mut abyssal_physics::NoListener),
                );
            }
        }
        return;
    }
    let still = rd.limbs.iter().all(|l| {
        !enabled(cx.solver, l.body) || velocity(cx.solver, l.body).length_squared() < 0.001
    });
    if still {
        rd.rest_timer += cx.dt;
        if rd.rest_timer > 1.0 {
            for l in &rd.limbs {
                warn_err(
                    "limb",
                    cx.solver
                        .set_enabled(l.body, false, &mut abyssal_physics::NoListener),
                );
            }
        }
    }
}

/// §6.1 and §7.1 (step 13).
fn floor_and_water(cx: &mut Cx<'_>, ch: &Character, rd: &mut Ragdoll) {
    if rd.force_standing {
        rd.in_water = false;
        rd.head_in_water = false;
        let ignore_stairs = rd.stairs.is_none();
        refresh_floor(cx, ch, rd, ignore_stairs);
    } else if rd.hull.is_none() {
        rd.in_water = true;
        rd.head_in_water = true;
    } else {
        rd.in_water = false;
        rd.head_in_water = false;
        let ignore_stairs = rd.stairs.is_none();
        refresh_floor(cx, ch, rd, ignore_stairs);
        water_state(cx, ch, rd);
    }
}

/// §6.1 throttle around the floor ray.
fn refresh_floor(cx: &mut Cx<'_>, ch: &Character, rd: &mut Ragdoll, ignore_stairs: bool) {
    let Some(c) = rd.collider_pose(cx.solver) else {
        return;
    };
    rd.floor_timer -= cx.dt;
    let due = rd.floor_timer < 0.0
        || ignore_stairs != rd.floor_check_ignore_stairs
        || rd.ignore_platforms != rd.floor_check_ignore_platforms
        || len(c.position - rd.floor_check_position) > 0.1;
    if !due {
        return;
    }
    rd.floor_y = floor_ray(cx, ch, rd, ignore_stairs);
    rd.floor_timer = range_f32(cx.rng, 0.9, 1.1);
    rd.floor_check_ignore_stairs = ignore_stairs;
    rd.floor_check_ignore_platforms = rd.ignore_platforms;
    rd.floor_check_position = c.position;
}

/// Length of the floor ray (§6.2): 2 × the largest of the collider height
/// from the floor and the grounded head and torso heights.
pub(crate) fn floor_ray_length(rd: &Ragdoll) -> f32 {
    ray_length(
        rd.params.collider_height_from_floor_sim(),
        rd.head_height,
        rd.torso_height,
    )
}

/// [`floor_ray_length`] from its inputs (m).
pub(crate) fn ray_length(chff: f32, head: Option<f32>, torso: Option<f32>) -> f32 {
    let mut m = chff;
    for v in [head, torso].into_iter().flatten() {
        if v.is_finite() {
            m = m.max(v);
        }
    }
    2.0 * m
}

/// §6.3: standing on a floor hit `stand_y` below a collider centre at `y`.
pub(crate) fn on_ground(y: f32, stand_y: f32, h: f32, r: f32, chff: f32) -> bool {
    y - stand_y <= h / 2.0 + r + chff + 0.1
}

/// §6.2–§6.3: the floor ray. Returns `floorY` (m).
fn floor_ray(cx: &mut Cx<'_>, ch: &Character, rd: &mut Ragdoll, ignore_stairs: bool) -> f32 {
    rd.on_ground = false;
    rd.stairs = None;
    rd.floor_fixture = None;
    let Some(c) = rd.collider().cloned() else {
        return rd.floor_y;
    };
    let start = pose(cx.solver, c.body).position;
    let end = Vec2::new(start.x, start.y - floor_ray_length(rd));
    let bottom = rd.collider_bottom(cx.solver, ch.upright()).y;
    let target_y = rd.target_movement.y;
    let raw_target_y = rd.target_movement.y;
    let in_water = rd.in_water;
    let ignore_platforms = rd.ignore_platforms;
    let in_sub = rd.sub.is_some();
    let dragged = rd.dragged;
    let mut candidate: Option<(FixtureHandle, f32, Option<EntityId>)> = None;
    let mut closest: Option<f32> = None;
    let mut normal = Vec2::new(0.0, 1.0);
    let mask = category::STAIRS | category::PLATFORM | category::WALL | category::LEVEL;
    let statics = cx.statics;
    let sub_bodies = &cx.env.sub_bodies;
    let solver: &Solver = cx.solver;
    solver.ray_cast_filtered(start, end, mask, |fh, _point, n, fraction| {
        let Some(f) = solver.fixture(fh) else {
            return -1.0;
        };
        let cat = f.filter().categories;
        let body = solver.body(f.body());
        let id = EntityId(body.map_or(0, |b| b.user_data as u16));
        let info = statics.structures.get(&id);
        let closer = candidate.is_none_or(|(_, best, _)| fraction < best);
        if cat & category::STAIRS != 0 {
            if in_water && target_y < 0.5 {
                return -1.0;
            }
            if let Some(st) = info
                && closer
                && !dragged
                && (bottom >= st.bottom + 0.30 || target_y > 0.5)
            {
                candidate = Some((fh, fraction, Some(id)));
            }
            if ignore_stairs {
                return -1.0;
            }
        } else if cat & category::PLATFORM != 0 {
            let top = info.map_or(f32::NEG_INFINITY, |s| s.top);
            if !ignore_platforms && closer && (bottom >= top - 0.16 || raw_target_y > 0.0) {
                candidate = Some((fh, fraction, None));
            }
            if (bottom < top - 0.16 && raw_target_y <= 0.0)
                || (ignore_platforms && target_y < -0.5)
                || start.y < top
            {
                return -1.0;
            }
        } else if cat & (category::WALL | category::LEVEL) != 0 {
            let sub_body = sub_bodies.contains(&Some(f.body()));
            if f.filter().mask & category::CHARACTER == 0 || (sub_body && in_sub) || f.is_sensor() {
                return -1.0;
            }
            if closer {
                candidate = Some((fh, fraction, None));
            }
        } else {
            return -1.0;
        }
        normal = n;
        closest = Some(fraction);
        fraction
    });
    rd.floor_normal = normal;
    if let Some((fh, fraction, stairs)) = candidate {
        rd.floor_fixture = Some(fh);
        rd.stand_on_floor_y = start.y + (end.y - start.y) * fraction;
        rd.on_ground = on_ground(
            start.y,
            rd.stand_on_floor_y,
            c.height,
            c.radius,
            rd.params.collider_height_from_floor_sim(),
        );
        if rd.on_ground && stairs.is_some() {
            rd.stairs = stairs;
        }
    }
    match closest {
        Some(fraction) => start.y + (end.y - start.y) * fraction,
        None => {
            rd.floor_normal = Vec2::new(0.0, 1.0);
            match rd.hull.and_then(|h| cx.env.hull(h)) {
                None => -1000.0,
                Some(h) => lowered_hull_bottom(cx, h, start) * DISPLAY_TO_SIM,
            }
        }
    }
}

/// The hull bottom lowered through fully open, door-less vertical gaps
/// below the character (§6.3; only gaps of the hull itself), in hidden px.
fn lowered_hull_bottom(cx: &Cx<'_>, hull: usize, at: Vec2) -> f32 {
    let x = at.x * SIM_TO_DISPLAY;
    let y = at.y * SIM_TO_DISPLAY;
    let mut bottom = cx.env.hull_hidden_rect(hull)[3];
    for &gi in &cx.env.hulls[hull].gaps {
        let g = &cx.env.gaps[gi];
        if g.horizontal || !g.room_to_room() || g.open < 1.0 || g.has_door {
            continue;
        }
        let o = cx.env.sub(g.sub).hidden;
        let left = o[0] + g.rect.x as f32;
        let right = left + g.rect.w as f32;
        let centre_y = o[1] + g.rect.y as f32 - g.rect.h as f32 / 2.0;
        if !(x > left && x < right) || centre_y >= y {
            continue;
        }
        if let Some(&lower) = g.links.iter().find(|&&h| h != hull) {
            bottom = bottom.min(cx.env.hull_hidden_rect(lower)[3]);
        }
    }
    bottom
}

/// §7.1 surface walk: (surface, ceiling) in hidden px.
pub(crate) fn surface_walk(env: &Env, hull: usize, x: f32, collider_y: f32) -> (f32, f32) {
    let top = env.hull_hidden_rect(hull)[1];
    let mut surface = env.hull_surface_hidden(hull);
    let mut ceiling = top;
    let threshold = (collider_y + 1.0) * SIM_TO_DISPLAY;
    let almost_full = top - surface < 5.0;
    let mut visited = vec![hull];
    walk(
        env,
        hull,
        hull,
        x,
        threshold,
        almost_full,
        &mut surface,
        &mut ceiling,
        &mut visited,
    );
    (surface, ceiling)
}

#[allow(clippy::too_many_arguments)]
fn walk(
    env: &Env,
    walked: usize,
    current: usize,
    x: f32,
    threshold: f32,
    almost_full: bool,
    surface: &mut f32,
    ceiling: &mut f32,
    visited: &mut Vec<usize>,
) {
    if *surface > threshold {
        return;
    }
    let hull_top = env.hull_hidden_rect(walked)[1];
    for &gi in &env.hulls[walked].gaps {
        let g = &env.gaps[gi];
        if g.horizontal || g.open <= 0.0 {
            continue;
        }
        let o = env.sub(g.sub).hidden;
        if o[1] + (g.rect.y as f32) < hull_top {
            continue;
        }
        let left = o[0] + g.rect.x as f32;
        if x < left || x > left + g.rect.w as f32 {
            continue;
        }
        if !g.room_to_room() {
            *ceiling += 100_000.0;
            if almost_full {
                *surface += 100_000.0;
            }
            return;
        }
        let Some(&next) = g
            .links
            .iter()
            .find(|&&h| h != walked && h != current && !visited.contains(&h))
        else {
            continue;
        };
        if almost_full {
            *surface = surface.max(env.hull_surface_hidden(next));
        }
        *ceiling = ceiling.max(env.hull_hidden_rect(next)[1]);
        visited.push(next);
        walk(
            env,
            next,
            current,
            x,
            threshold,
            almost_full,
            surface,
            ceiling,
            visited,
        );
    }
}

/// Stand height for the in-water decision (§7.1 step 3).
fn stand_height(rd: &Ragdoll) -> f32 {
    if let Some(h) = rd.head_height.filter(|h| h.is_finite()) {
        return h;
    }
    if let Some(t) = rd.torso_height.filter(|t| t.is_finite()) {
        return t;
    }
    rd.collider().map_or(0.0, |c| {
        0.5 * (c.width + 2.0 * c.radius).max(c.height + 2.0 * c.radius)
    })
}

/// §7.1 in water and head in water from the hull surface.
fn water_state(cx: &mut Cx<'_>, ch: &Character, rd: &mut Ragdoll) {
    let Some(h) = rd.hull.and_then(|h| cx.env.hull(h)) else {
        return;
    };
    // A NaN percentage (zero-area hull) counts as dry.
    if cx.env.hulls[h].water_percentage.partial_cmp(&0.001) != Some(std::cmp::Ordering::Greater) {
        return;
    }
    let Some(c) = rd.collider_pose(cx.solver) else {
        return;
    };
    let (surface_px, ceiling_px) =
        surface_walk(cx.env, h, c.position.x * SIM_TO_DISPLAY, c.position.y);
    let surface = surface_px * DISPLAY_TO_SIM;
    let ceiling = ceiling_px * DISPLAY_TO_SIM;
    let mut floor = rd.floor_y;
    if rd.target_movement.y < 0.0 {
        let bottom = rd.collider_bottom(cx.solver, ch.upright());
        floor = floor.min(bottom.y);
        let hull_bottom = cx.env.hull_hidden_rect(h)[3] * DISPLAY_TO_SIM;
        if floor < hull_bottom {
            let o = cx.env.sub_position(rd.sub);
            let p = [
                bottom.x * SIM_TO_DISPLAY + o[0],
                bottom.y * SIM_TO_DISPLAY + o[1],
            ];
            if let Some(found) = cx.env.find_hull(p, None) {
                floor = cx.env.hull_hidden_rect(found)[3] * DISPLAY_TO_SIM;
            }
        }
    }
    let stand = stand_height(rd);
    if c.position.y < surface && (surface - floor > 0.8 * stand || ceiling - floor < 0.8 * stand) {
        rd.in_water = true;
    }
}

/// One gap's contribution to the flow force (§7.4 step 1): `l` is its
/// smoothed flow force, `d` the px distance from the main limb.
pub(crate) fn gap_flow(l: Vec2, d: f32) -> Vec2 {
    let k = (l.length() - FLOW_DISTANCE_FACTOR * d).max(0.0) * FLOW_FORCE;
    mul(normalize(l), k)
}

/// Flow and stun tolerances (§7.4).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct FlowState {
    pub flow_tolerance: f32,
    pub stun_tolerance: f32,
}

/// §7.4 steps 2–7: the summed gap force `f` → the force to apply, and
/// whether the character gets the flow stun.
pub(crate) fn flow_response(
    mut f: Vec2,
    can_move: bool,
    resistance: f32,
    wet_fraction: f32,
    in_water: bool,
    state: &mut FlowState,
    dt: f32,
) -> (Vec2, bool) {
    if can_move {
        f = mul(f, 2.0);
    }
    f = mul(f, 1.0 - resistance.clamp(0.0, 1.0));
    let m = f.length();
    let mut stun = false;
    if m * wet_fraction - state.stun_tolerance > FLOW_STUN_THRESHOLD {
        stun = true;
        state.stun_tolerance = state.stun_tolerance.max(m);
    }
    if m > 0.0001 {
        f = mul(normalize(f), (m - state.flow_tolerance).max(0.0));
    }
    if state.flow_tolerance <= 1.5 * m && in_water {
        state.flow_tolerance += FLOW_TOLERANCE_UP * dt;
        state.stun_tolerance = state.stun_tolerance.max(state.flow_tolerance);
    } else {
        state.flow_tolerance = (state.flow_tolerance - FLOW_TOLERANCE_DOWN * dt).max(0.0);
        state.stun_tolerance = (state.stun_tolerance - FLOW_TOLERANCE_DOWN * dt).max(0.0);
    }
    (f, stun)
}

/// Camera shake of the summed gap force (`camera.md` §11): the force as the
/// stun sees it, before the character gets used to it.
// Matches original behaviour: a tenth of the force, at most 5, times the
// share of the limbs that are in water.
fn flow_shake(f: Vec2, can_move: bool, resistance: f32, wet_fraction: f32) -> f32 {
    let k = if can_move { 2.0 } else { 1.0 } * (1.0 - resistance.clamp(0.0, 1.0));
    (f.length() * k / 10.0).min(5.0) * wet_fraction
}

/// §7.4 gap flow forces.
fn flow_forces(cx: &mut Cx<'_>, ch: &mut Character, rd: &mut Ragdoll) {
    let Some(h) = rd.hull.and_then(|h| cx.env.hull(h)) else {
        return;
    };
    let Some(main) = rd.main_limb() else {
        return;
    };
    let mp = cx.world_px(rd, pose(cx.solver, rd.limbs[main].body).position);
    let mut f = Vec2::ZERO;
    for &gi in &cx.env.hulls[h].gaps {
        let g = &cx.env.gaps[gi];
        let l = Vec2::new(g.smoothed_force[0], g.smoothed_force[1]);
        if g.open <= 0.0 || l.length_squared() < 0.01 {
            continue;
        }
        let gc = cx.env.gap_world_center(gi);
        let d = (gc[0] - mp[0]).hypot(gc[1] - mp[1]);
        f += gap_flow(l, d);
    }
    let count = rd.limbs.len().max(1) as f32;
    let wet = rd.limbs.iter().filter(|l| l.in_water).count() as f32 / count;
    let mut state = FlowState {
        flow_tolerance: rd.flow_tolerance,
        stun_tolerance: rd.stun_tolerance,
    };
    if rd.in_water {
        ch.jolt.flow = flow_shake(f, ch.can_move(rd), ch.flow_resistance, wet);
    }
    let (f, stun) = flow_response(
        f,
        ch.can_move(rd),
        ch.flow_resistance,
        wet,
        rd.in_water,
        &mut state,
        cx.dt,
    );
    rd.flow_tolerance = state.flow_tolerance;
    rd.stun_tolerance = state.stun_tolerance;
    if stun && ch.set_stun(ch.stun.max(FLOW_STUN), false, cx.dt) {
        rd.reset_pull_joints(cx.solver);
    }
    if f.length_squared() <= 0.001 || rd.mass <= 0.0 {
        return;
    }
    if let Some(c) = rd.collider() {
        let cm = cx.solver.body(c.body).map_or(0.0, |b| b.mass());
        apply_capped_force(cx.solver, c.body, mul(f, cm / rd.mass), SPEED_CAP);
    }
    for l in &rd.limbs {
        if l.in_water {
            apply_capped_force(
                cx.solver,
                l.body,
                mul(f, l.mass / rd.mass * count),
                SPEED_CAP,
            );
        }
    }
}

/// §5 step 15.
fn collider_water_forces(cx: &mut Cx<'_>, ch: &Character, rd: &Ragdoll) {
    let Some(c) = rd.collider() else {
        return;
    };
    let p = pose(cx.solver, c.body).position;
    let wet = match rd.hull.and_then(|h| cx.env.hull(h)) {
        None => true,
        Some(h) => {
            let hull = &cx.env.hulls[h];
            hull.water > 0.95 * hull.volume || cx.env.hull_surface_hidden(h) > p.y * SIM_TO_DISPLAY
        }
    };
    if wet {
        water_forces(
            cx.solver,
            c.body,
            ch.buoyancy_multiplier(),
            c.height,
            c.radius,
        );
    }
}

/// §7.3 limb loop, with the limb update of §3.3.
fn limb_loop(cx: &mut Cx<'_>, ch: &Character, rd: &mut Ragdoll) {
    let current = rd.hull.and_then(|h| cx.env.hull(h));
    let multiplier = ch.buoyancy_multiplier();
    let outside_any = ch.hull.is_none();
    let sub_pos = cx.env.sub_position(rd.sub);
    let categories = rd.categories;
    for i in 0..rd.limbs.len() {
        let body = rd.limbs[i].body;
        let lp = pose(cx.solver, body).position;
        let world = [
            lp.x * SIM_TO_DISPLAY + sub_pos[0],
            lp.y * SIM_TO_DISPLAY + sub_pos[1],
        ];
        let new_hull = if current.is_none() {
            None
        } else {
            cx.env.find_hull(world, current)
        };
        let was = rd.limbs[i].in_water;
        let mut wet = false;
        let is_head = rd.limbs[i].limb_type == LimbType::Head;
        if !rd.force_standing {
            match new_hull {
                None => {
                    wet = true;
                    if is_head {
                        rd.head_in_water = true;
                    }
                }
                Some(h) => {
                    let hull = &cx.env.hulls[h];
                    let r = cx.env.hull_hidden_rect(h);
                    let x = lp.x * SIM_TO_DISPLAY;
                    let y = lp.y * SIM_TO_DISPLAY;
                    let strictly_inside = x > r[0] && x < r[2] && y < r[1] && y > r[3];
                    if hull.water > 0.0 && strictly_inside {
                        let surface = cx.env.hull_surface_hidden(h);
                        if y < surface {
                            wet = true;
                            rd.surface_y = surface;
                            if is_head {
                                rd.head_in_water = true;
                            }
                        }
                        let v = velocity(cx.solver, body);
                        let crossed = wet != was && rd.limbs[i].hull == Some(hull.entity);
                        if crossed && v.y.abs() > 5.0 {
                            cx.out.splashes.push(Splash {
                                character: ch.id,
                                hull: hull.entity,
                                at: [world[0], surface - y + world[1]],
                                velocity: [v.x, v.y],
                            });
                            let column = ((x - r[0]) / WAVE_SPACING).floor();
                            if v.y < 0.0 && column >= 0.0 {
                                let impulse = v.y * rd.limbs[i].mass;
                                cx.out.waves.push((
                                    hull.entity,
                                    column as usize,
                                    impulse.clamp(-5.0, 5.0),
                                ));
                            }
                        }
                    }
                }
            }
        }
        let limb = &mut rd.limbs[i];
        limb.in_water = wet;
        limb.hull = new_hull.map(|h| cx.env.hulls[h].entity);
        // §3.3 step 3.
        if limb.in_water {
            water_forces(cx.solver, body, multiplier, limb.height, limb.radius);
        }
        // §3.3 step 4.
        if limb.severed {
            limb.fade_timer += cx.dt;
            if limb.fade_timer >= limb.fade_time {
                warn_err(
                    "limb",
                    cx.solver
                        .set_enabled(body, false, &mut abyssal_physics::NoListener),
                );
            } else if outside_any && cx.env.find_hull(world, None).is_some() {
                limb.fade_timer = limb.fade_time;
            }
        } else if ch.alive {
            if let Some(p) = super::blink::params(&rd.params.limbs, i) {
                super::blink::tick(&mut limb.blink, p, cx.dt);
            }
            super::limbs::tick(cx.solver, limb, categories, cx.dt);
        }
    }
}

/// §6.5: the height the collider centre floats at.
pub(crate) fn levitation_target(
    stand_on_floor_y: f32,
    angle: f32,
    h: f32,
    r: f32,
    chff: f32,
) -> f32 {
    stand_on_floor_y + angle.cos().abs() * h / 2.0 + r + chff
}

/// §6.5: extra downward pull when walking down a slope.
pub(crate) fn slope_pull(movement_x: f32, n: Vec2) -> f32 {
    if n.y > 0.0 && n.y < 1.0 && sign(movement_x) == sign(n.x) {
        (movement_x * n.x.abs()).abs() / 5.0
    } else {
        0.0
    }
}

/// §6.5: the collider's new vertical velocity, `None` inside the dead band.
pub(crate) fn levitation_velocity(y: f32, target: f32, pull: f32, on_stairs: bool) -> Option<f32> {
    if (y - target - pull).abs() <= 0.01 {
        return None;
    }
    let mut vy = (target - y) * LEVITATION_GAIN;
    if on_stairs && target < y {
        vy = sign(vy);
    }
    Some(vy - pull * LEVITATION_GAIN)
}

/// §6.5 levitation.
fn levitate(cx: &mut Cx<'_>, ch: &mut Character, rd: &mut Ragdoll) {
    if rd.in_water || !ch.input_allowed() || !rd.levitating {
        return;
    }
    let Some(c) = rd.collider().cloned() else {
        return;
    };
    let p = pose(cx.solver, c.body);
    let v = velocity(cx.solver, c.body);
    if rd.on_ground && v.y > -ch.impact_tolerance {
        let target = levitation_target(
            rd.stand_on_floor_y,
            p.angle,
            c.height,
            c.radius,
            rd.params.collider_height_from_floor_sim(),
        );
        let pull = slope_pull(rd.movement.x, rd.floor_normal);
        if let Some(vy) = levitation_velocity(p.position.y, target, pull, rd.stairs.is_some()) {
            warn_err(
                "velocity",
                cx.solver.set_linear_velocity(c.body, Vec2::new(v.x, vy)),
            );
        }
    } else if v == Vec2::ZERO && !rd.simple_physics {
        // "Probably stuck": ragdolled; bots hold the ragdoll input.
        ch.ragdolled = true;
        ch.ragdoll_input = true;
    }
}

#[cfg(test)]
mod tests {
    use abyssal_physics::{BodyDef, BodyType, CircleShape, FixtureDef, PolygonShape, WorldDef};

    use super::*;

    fn close(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn currents_shake_the_view() {
        let f = Vec2::new(12.0, 16.0);
        // Twice as strong for whoever stands against it.
        assert!((flow_shake(f, false, 0.0, 1.0) - 2.0).abs() < 1e-6);
        assert!((flow_shake(f, true, 0.0, 0.5) - 2.0).abs() < 1e-6);
        assert!((flow_shake(f, true, 0.5, 1.0) - 2.0).abs() < 1e-6);
        assert_eq!(flow_shake(mul(f, 100.0), true, 0.0, 1.0), 5.0);
        assert_eq!(flow_shake(f, true, 0.0, 0.0), 0.0);
    }

    #[test]
    fn sign_of_zero_is_zero() {
        assert_eq!(sign(0.0), 0.0);
        assert_eq!(sign(-0.0), 0.0);
        assert_eq!(sign(2.0), 1.0);
        assert_eq!(sign(-3.0), -1.0);
    }

    /// §7.2 worked example: capsule r 10 px, h 30 px, density 10.
    #[test]
    fn water_forces_worked_example() {
        let mut solver = Solver::new(WorldDef::default());
        let body = solver
            .create_body(&BodyDef {
                body_type: BodyType::Dynamic,
                ..BodyDef::default()
            })
            .expect("body");
        let shapes = [
            abyssal_physics::Shape::from(PolygonShape::new_box(0.1, 0.15).expect("box")),
            CircleShape::new(0.1, Vec2::new(0.0, 0.15))
                .expect("c")
                .into(),
            CircleShape::new(0.1, Vec2::new(0.0, -0.15))
                .expect("c")
                .into(),
        ];
        for shape in shapes {
            solver
                .create_fixture(body, FixtureDef::new(shape).density(10.0))
                .expect("fixture");
        }
        let mass = solver.body(body).expect("b").mass();
        assert!(close(mass, 1.22832, 1e-4), "{mass}");
        solver
            .set_linear_velocity(body, Vec2::new(0.0, -2.0))
            .expect("v");
        solver.set_angular_velocity(body, 3.0).expect("w");
        water_forces(&mut solver, body, 1.0, 0.3, 0.1);
        let b = solver.body(body).expect("b");
        // Buoyancy 11.792 N + drag 4² × max(0.5, 0.3) = 8 N.
        assert!(close(b.force().y, 19.792, 2e-3), "{:?}", b.force());
        assert!(close(b.force().x, 0.0, 1e-6));
        assert!(close(b.torque(), -0.2948, 1e-3), "{}", b.torque());
        assert!(close(b.force().y / mass / 60.0, 0.2686, 1e-3));
    }

    /// §6.5 worked examples.
    /// §8.3 worked examples A–D (vanilla human: T 7.5, max vitality 100).
    #[test]
    fn impact_damage_worked_examples() {
        let up = Vec2::new(0.0, 1.0);
        let hit = |vy: f32, n: Vec2, t: f32, stunned: bool| {
            impact_damage(Vec2::new(0.0, vy), n, t, stunned, 100.0)
        };
        // A.
        assert_eq!(hit(-8.0, up, 7.5, false), Some((5.0, 0.5)));
        let (amount, _) = hit(-8.2, up, 7.5, false).expect("damage");
        assert_eq!(amount, 6.999_998);
        assert_eq!(hit(-12.0, up, 7.5, false), Some((10.0, 4.5)));
        assert_eq!(hit(-7.5, up, 7.5, false), None, "strictly greater");
        // B: stunned or ragdolled → T 3.75.
        assert_eq!(hit(-5.0, up, 7.5, true), Some((10.0, 1.25)));
        assert_eq!(hit(-5.0, up, 7.5, false), None);
        // C: a reversed polygon–polygon normal never hurts.
        assert_eq!(hit(-12.0, Vec2::new(0.0, -1.0), 7.5, false), None);
        // D: default tolerance 50.
        assert_eq!(hit(-50.0, up, 50.0, false), None);
        assert!(hit(-50.5, up, 50.0, false).is_some());
    }

    #[test]
    fn levitation_worked_examples() {
        let target = levitation_target(0.0, 0.0, 0.6, 0.2, 0.45);
        assert!(close(target, 0.95, 1e-6));
        let vy = levitation_velocity(0.90, target, 0.0, false).expect("outside the band");
        assert!(close(vy, 0.25, 1e-5));
        // Walking left down a slope with normal (−0.2, 0.98).
        let pull = slope_pull(-2.0, Vec2::new(-0.2, 0.98));
        assert!(close(pull, 0.08, 1e-6));
        let vy = levitation_velocity(0.90, target, pull, false).expect("outside the band");
        assert!(close(vy, -0.15, 1e-5));
        // Uphill (sign differs) or flat: no pull.
        assert_eq!(slope_pull(2.0, Vec2::new(-0.2, 0.98)), 0.0);
        assert_eq!(slope_pull(2.0, Vec2::new(0.0, 1.0)), 0.0);
        // Dead band.
        assert_eq!(levitation_velocity(0.955, target, 0.0, false), None);
        // On stairs going down: −1 m/s.
        let vy = levitation_velocity(1.5, target, 0.0, true).expect("v");
        assert!(close(vy, -1.0, 1e-6));
    }

    /// §6.3 worked example.
    #[test]
    fn floor_ray_and_on_ground_examples() {
        assert!(close(ray_length(0.45, Some(1.4), None), 2.8, 1e-6));
        assert!(close(ray_length(0.45, None, Some(f32::NAN)), 0.9, 1e-6));
        // Collider h 0.6, r 0.2, CHFF 0.45: stand height 0.95, on ground up
        // to 1.05 below the centre.
        assert!(on_ground(0.0, -1.05, 0.6, 0.2, 0.45));
        assert!(!on_ground(0.0, -1.06, 0.6, 0.2, 0.45));
    }

    /// §7.4 worked example over 300 ticks of steady flow.
    #[test]
    fn flow_force_worked_example() {
        let dt = 1.0 / 60.0;
        let f = gap_flow(Vec2::new(300.0, 0.0), 200.0);
        assert!(close(f.x, 7.0, 1e-4) && f.y == 0.0, "{f:?}");
        assert_eq!(gap_flow(Vec2::new(300.0, 0.0), 600.0), Vec2::ZERO);
        let mut state = FlowState::default();
        let (first, stun) = flow_response(f, true, 0.0, 1.0, true, &mut state, dt);
        assert!(stun);
        assert!(close(first.x, 14.0, 1e-3));
        assert!(close(state.stun_tolerance, 14.0, 1e-3));
        assert!(close(state.flow_tolerance, 5.0 / 60.0, 1e-6));
        // Distribution (ragdoll 30 kg, collider 20 kg, a 3 kg limb, 10 limbs).
        assert!(close(first.x * 20.0 / 30.0, 9.333, 1e-3));
        assert!(close(first.x * 3.0 / 30.0 * 10.0, 14.0, 1e-3));
        let mut stuns = 1;
        let mut zero_at = None;
        let mut peak: f32 = 0.0;
        for tick in 1..300 {
            let (force, stun) = flow_response(f, true, 0.0, 1.0, true, &mut state, dt);
            stuns += usize::from(stun);
            if zero_at.is_none() && force.x <= 0.0 {
                zero_at = Some(tick);
            }
            peak = peak.max(state.flow_tolerance);
        }
        assert_eq!(stuns, 1, "a single stun");
        // Fades to 0 after 14 / 5 = 2.8 s (168 ticks).
        let zero = zero_at.expect("faded");
        assert!((167..=169).contains(&zero), "{zero}");
        // The tolerance stops rising at 1.5 × 14 = 21 (4.2 s).
        assert!(close(peak, 21.0, 0.1), "{peak}");
    }
}
