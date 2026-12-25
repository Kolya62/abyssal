// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Latching onto submarine walls, cave walls and characters.
//!
//! Rules: docs/specs/ai-enemy.md §15 (targets, per-update rules, attach
//! geometry, detach checks), §15.7 (effects elsewhere).
//!
//! Not implemented: mirroring joints on a facing change, `OnLatched`
//! effects (vanilla has none). Network events: [`super::told`].

use abyssal_content::characters::LimbType;
use abyssal_content::characters::ai::AiState;
use abyssal_physics::{
    BodyHandle, BodyType, JointDef, JointHandle, JointKindDef, RevoluteJointDef, Vec2, WeldJointDef,
};
use bevy_ecs::prelude::{Entity, World};

use super::Enemy;
use crate::physics::category;
use crate::sim::Physics;
use crate::sim::ai::body::{Body, origin};
use crate::sim::characters::Ragdoll;
use crate::sim::characters::health::{AttackAffliction, with_healths};
use crate::sim::interaction::reach::Spaces;
use crate::sim::walls::WallState;

// Matches original behaviour: latch constants of ai-enemy.md §20.
/// Seconds between two looks for a cave wall (§15.4 step 5).
const LOOK_INTERVAL: f32 = 5.0;
/// Weight of the obstacle avoidance on the way to it (looking 1 m ahead).
const AVOID_ON_THE_WAY: f32 = 0.1;
/// A frozen creature stops moving after this time (s).
const FREEZE_AFTER: f32 = 5.0;
const CHECK_INTERVAL: f32 = 5.0;
const ATTACH_REACH: f32 = 1.2;
const BROKEN_JOINT_DISTANCE: f32 = 10.0;
const JOINT_FREQUENCY: f32 = 10.0;
const JOINT_DAMPING: f32 = 0.5;
const MOTOR_TORQUE: f32 = 0.25;

/// Latch state (§15.2).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Latch {
    /// Attached now.
    pub attached: bool,
    /// Target sub (wall latching).
    pub sub: Option<usize>,
    /// Target wall.
    pub wall: Option<Entity>,
    /// Target character.
    pub character: Option<Entity>,
    /// Target body.
    pub target_body: Option<BodyHandle>,
    /// Attach point: sub-local px for walls, world px for characters.
    pub point: Option<[f32; 2]>,
    /// Surface normal.
    pub normal: [f32; 2],
    /// Joints.
    pub joints: Vec<JointHandle>,
    /// Attach cooldown.
    pub cooldown: f32,
    /// Detach-check timer.
    pub check_timer: f32,
    /// Seconds latched.
    pub latched_for: f32,
    /// The target is a cave wall.
    pub rock: bool,
    /// Seconds to the next look for a cave wall.
    pub look_timer: f32,
}

/// Sets a sub wall as the latch target (§15.3).
pub fn set_wall_target(
    world: &mut World,
    en: &mut Enemy,
    wall: Entity,
    sub: usize,
    point: [f32; 2],
    normal: [f32; 2],
) {
    if en.latch.attached && en.latch.wall == Some(wall) {
        // Same wall: keep the joint (a new reset would drop the creature
        // from the hull it is biting).
        return;
    }
    drop_joints(world, en);
    reset_target(en);
    en.latch.wall = Some(wall);
    en.latch.sub = Some(sub);
    en.latch.target_body = world.resource::<Physics>().0.submarine_body(sub);
    en.latch.point = Some(point);
    en.latch.normal = normal;
}

/// What a monster is attached to: `Some(Some(character))`, `Some(None)` for
/// a wall, `None` when it is free.
pub fn attached(world: &World, e: Entity) -> Option<Option<Entity>> {
    let ais = world.get_resource::<super::EnemyAis>()?;
    let l = &ais.0.get(&e)?.latch;
    l.attached.then_some(l.character)
}

/// The monster `e` is attached to the character `who`.
pub fn latched_to(world: &World, e: Entity, who: Entity) -> bool {
    world
        .get_resource::<super::EnemyAis>()
        .and_then(|a| a.0.get(&e))
        .is_some_and(|en| en.latch.attached && en.latch.character == Some(who))
}

/// Sets a character as the latch target after a hit (§15.3).
pub fn set_character_target(world: &mut World, en: &mut Enemy, t: Entity) {
    if en.latch.attached && en.latch.character == Some(t) {
        return;
    }
    drop_joints(world, en);
    reset_target(en);
    let Some(rd) = world.get::<Ragdoll>(t) else {
        return;
    };
    let Some(main) = rd.main_limb() else {
        return;
    };
    en.latch.character = Some(t);
    en.latch.target_body = Some(rd.limbs[main].body);
    en.latch.point = super::perception::world_pos(world, t);
}

/// Sets a cave wall as the latch target: the rock behind a place (world px)
/// on it. Nothing if there is none.
pub fn set_rock_target(world: &mut World, en: &mut Enemy, point: [f32; 2], normal: [f32; 2]) {
    drop_joints(world, en);
    reset_target(en);
    let Some(body) = rock_behind(world, point, normal) else {
        return;
    };
    en.latch.rock = true;
    en.latch.point = Some(point);
    en.latch.normal = normal;
    en.latch.target_body = Some(body);
}

fn reset_target(en: &mut Enemy) {
    en.latch.wall = None;
    en.latch.sub = None;
    en.latch.character = None;
    en.latch.target_body = None;
    en.latch.point = None;
    en.latch.rock = false;
}

/// The nearest place on the cave walls around the creature (§15.4 step 5):
/// where the line to a cell's centre enters the cell, with the direction
/// away from the rock and the rock's body.
fn nearest_rock(world: &World, at: [f32; 2]) -> Option<([f32; 2], [f32; 2], BodyHandle)> {
    let level = world.get_resource::<crate::sim::level::LevelState>()?;
    let near = level.runtime.as_ref()?.cells_near(at, 1);
    let mut best: Option<([f32; 2], [f32; 2], f32)> = None;
    for c in &near.cells {
        let crossed = near.edges[c.edges.clone()]
            .iter()
            .find_map(|&[a, b]| Some((crossing(a, b, at, c.center)?, a, b)));
        let Some((p, a, b)) = crossed else {
            continue;
        };
        let d = super::dist(at, p);
        if best.is_some_and(|b| b.2 <= d) {
            continue;
        }
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let l = ex.hypot(ey).max(f32::EPSILON);
        let mut n = [-ey / l, ex / l];
        if n[0] * (p[0] - c.center[0]) + n[1] * (p[1] - c.center[1]) < 0.0 {
            n = [-n[0], -n[1]];
        }
        best = Some((p, n, d));
    }
    let (p, n, _) = best?;
    Some((p, n, rock_behind(world, p, n)?))
}

/// The body of the rock behind a place (world px) on its surface.
fn rock_behind(world: &World, p: [f32; 2], n: [f32; 2]) -> Option<BodyHandle> {
    let solver = world.get_resource::<Physics>()?.0.solver();
    let m = |k: f32| Vec2::new((p[0] + n[0] * k) * 0.01, (p[1] + n[1] * k) * 0.01);
    let mut body = None;
    solver.ray_cast_filtered(
        m(20.0),
        m(-20.0),
        category::LEVEL,
        |f, _, _, fraction| match solver.fixture(f) {
            Some(fx) if !fx.is_sensor() => {
                body = Some(fx.body());
                fraction
            }
            _ => -1.0,
        },
    );
    body
}

/// Where segment `a`–`b` crosses segment `c`–`d`.
fn crossing(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> Option<[f32; 2]> {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let det = r[0] * s[1] - r[1] * s[0];
    if det == 0.0 {
        return None;
    }
    let q = [c[0] - a[0], c[1] - a[1]];
    let t = (q[0] * s[1] - q[1] * s[0]) / det;
    let u = (q[0] * r[1] - q[1] * r[0]) / det;
    let on = 0.0..=1.0;
    (on.contains(&t) && on.contains(&u)).then(|| [a[0] + t * r[0], a[1] + t * r[1]])
}

/// The idle part of the update: a creature of the caves hangs on to a wall.
fn cling(world: &mut World, e: Entity, body: &Body, en: &mut Enemy, dt: f32, to_walls: bool) {
    if !(to_walls && body.sub.is_none()) {
        en.latch.point = None;
    } else if !en.latch.attached {
        en.latch.look_timer -= dt;
        if en.latch.look_timer < 0.0 {
            en.latch.look_timer = LOOK_INTERVAL;
            en.latch.point = None;
            if let Some((p, n, b)) = nearest_rock(world, body.world) {
                reset_target(en);
                en.latch.rock = true;
                en.latch.point = Some(p);
                en.latch.normal = n;
                en.latch.target_body = Some(b);
            }
        }
    }
    let Some(p) = en.latch.point.filter(|_| en.latch.target_body.is_some()) else {
        if en.latch.attached {
            detach(world, e, en, None, false);
        }
        return;
    };
    if en.latch.cooldown > 0.0 {
        if en.latch.attached {
            en.steering.reset();
        }
        return;
    }
    let size = world
        .get::<Ragdoll>(e)
        .and_then(|rd| rd.collider().map(|c| c.radius.max(c.width).max(c.height)))
        .unwrap_or(0.0);
    if super::dist(body.world, p) * 0.01 < size * ATTACH_REACH {
        attach(world, e, en);
        en.steering.reset();
    } else {
        if en.latch.attached {
            detach(world, e, en, None, false);
        }
        crate::sim::ai::rays::avoid(world, body, &mut en.steering, 1.0, AVOID_ON_THE_WAY);
        let host = super::host_m(world, body, body.world);
        let target = super::host_m(world, body, p);
        en.steering.seek_simple(host, target, 1.0);
    }
}

/// `freezewhenlatched`: on a wall that does not move it hangs still.
fn freeze(world: &mut World, e: Entity, en: &Enemy) {
    let Some(rd) = world.get::<Ragdoll>(e).cloned() else {
        return;
    };
    let mut physics = world.resource_mut::<Physics>();
    let solver = physics.0.solver_mut();
    let still = en
        .latch
        .target_body
        .and_then(|b| solver.body(b))
        .is_some_and(|b| b.body_type() == BodyType::Static);
    if still {
        for l in &rd.limbs {
            let _ = solver.set_linear_velocity(l.body, Vec2::ZERO);
            let _ = solver.set_angular_velocity(l.body, 0.0);
        }
    }
}

fn drop_joints(world: &mut World, en: &mut Enemy) {
    if !en.latch.joints.is_empty()
        && let Some(mut physics) = world.get_resource_mut::<Physics>()
    {
        let solver = physics.0.solver_mut();
        for j in en.latch.joints.drain(..) {
            let _ = solver.destroy_joint(j);
        }
    }
    en.latch.joints.clear();
    en.latch.attached = false;
    en.latch.latched_for = 0.0;
}

/// Detaching (§15.6): removes the joints, optional cooldown, optional reset
/// of the target data.
pub fn detach(world: &mut World, e: Entity, en: &mut Enemy, cooldown: Option<f32>, reset: bool) {
    let _ = e;
    drop_joints(world, en);
    if let Some(c) = cooldown {
        en.latch.cooldown = c;
    }
    if reset {
        reset_target(en);
    }
}

/// The attach limb (`attachlimb` name or type, else the main limb).
fn attach_limb(rd: &Ragdoll, en: &Enemy) -> Option<usize> {
    let name = en
        .latch_def
        .as_ref()
        .map(|l| l.attach_limb.trim().to_owned())?;
    if !name.is_empty() {
        for (i, l) in rd.limbs.iter().enumerate() {
            if l.severed {
                continue;
            }
            let p = rd.params.limbs.iter().find(|p| p.id as usize == l.id);
            if p.is_some_and(|p| p.name.eq_ignore_ascii_case(&name))
                || format!("{:?}", l.limb_type).eq_ignore_ascii_case(&name)
            {
                return Some(i);
            }
        }
    }
    let _ = LimbType::None;
    rd.main_limb()
}

/// The published attach position (world px).
pub(super) fn attach_world(world: &World, en: &Enemy) -> Option<[f32; 2]> {
    let p = en.latch.point?;
    match en.latch.sub {
        Some(s) => {
            let o = origin(world, Some(s));
            Some([p[0] + o[0], p[1] + o[1]])
        }
        None => Some(p),
    }
}

/// Attaching (§15.5).
pub fn attach(world: &mut World, e: Entity, en: &mut Enemy) {
    let Some(def) = en.latch_def.clone() else {
        return;
    };
    let (Some(target), Some(point)) = (en.latch.target_body, attach_world(world, en)) else {
        return;
    };
    if en.latch.cooldown > 0.0 || en.latch.attached {
        return;
    }
    let Some(rd) = world.get::<Ragdoll>(e) else {
        return;
    };
    // Bodies in different spaces cannot be joined.
    if rd.sub.is_some() && en.latch.sub.is_some() {
        return;
    }
    let Some(li) = attach_limb(rd, en) else {
        return;
    };
    let limb = rd.limbs[li].clone();
    let dir = rd.dir;
    let limb_scale = rd.params.limb_scale;
    let collider = rd.collider().map(|c| (c.body, c.width, c.height, c.radius));
    let space = rd.sub;
    let spaces = Spaces::capture(world);
    let p = spaces.to_solver(point, space);
    let n = Vec2::new(en.latch.normal[0], en.latch.normal[1]);
    // Matches original behaviour: the limb scale is applied twice (§22 item 20).
    let mut local = Vec2::new(
        def.local_attach_pos[0] * limb.scale * limb_scale * 0.01,
        def.local_attach_pos[1] * limb.scale * limb_scale * 0.01,
    );
    if dir < 0.0 {
        local.x = -local.x;
    }
    let base = (-n.y).atan2(-n.x) - std::f32::consts::FRAC_PI_2;
    let limb_angle = base + def.attach_limb_rotation.to_radians() * dir;
    let limb_pos = p + local.length() * n;
    let mut physics = world.resource_mut::<Physics>();
    let solver = physics.0.solver_mut();
    let _ = solver.set_transform(limb.body, limb_pos, limb_angle);
    let Some(tb) = solver.body(target) else {
        return;
    };
    let target_local = tb.local_point(p);
    let weld = |a: BodyHandle, la: Vec2, lb: Vec2, angle: f32, tb_angle: f32| {
        JointDef::new(
            a,
            target,
            JointKindDef::Weld(WeldJointDef {
                local_anchor_a: la,
                local_anchor_b: lb,
                reference_angle: tb_angle - angle,
                frequency_hz: JOINT_FREQUENCY,
                damping_ratio: JOINT_DAMPING,
                body_b_infinite_mass: true,
            }),
        )
    };
    let tb_angle = tb.angle();
    let mut joints = Vec::new();
    if let Ok(j) = solver.create_joint(&weld(limb.body, local, target_local, limb_angle, tb_angle))
    {
        joints.push(j);
    }
    if let Some((cb, w, h, r)) = collider {
        let (size, _) = crate::sim::ai::body::collider_size(w, h, r);
        let front = size[1] / 2.0;
        let cpos = p + front * n;
        let _ = solver.set_transform(cb, cpos, base);
        let Some(tb) = solver.body(target) else {
            return;
        };
        let cl = tb.local_point(cpos);
        let def_j = if def.weld {
            weld(cb, Vec2::ZERO, cl, base, tb_angle)
        } else {
            JointDef::new(
                cb,
                target,
                JointKindDef::Revolute(RevoluteJointDef {
                    local_anchor_a: Vec2::ZERO,
                    local_anchor_b: cl,
                    reference_angle: tb_angle - base,
                    enable_motor: true,
                    max_motor_torque: MOTOR_TORQUE,
                    ..RevoluteJointDef::default()
                }),
            )
        };
        if let Ok(j) = solver.create_joint(&def_j) {
            joints.push(j);
        }
    }
    en.latch.joints = joints;
    en.latch.attached = true;
    en.latch.check_timer = if def.max_attach_duration > 0.0 {
        def.max_attach_duration
    } else {
        0.0
    };
}

/// The latch update (§15.4), full physics only.
pub fn update(world: &mut World, e: Entity, body: &Body, en: &mut Enemy, dt: f32) {
    let Some(def) = en.latch_def.clone() else {
        return;
    };
    // 1.
    if let Some(c) = en.latch.character {
        let csub = world.get::<Ragdoll>(c).and_then(|r| r.sub);
        if csub != body.sub {
            detach(world, e, en, None, true);
        }
    }
    if body.sub.is_some() && en.latch.sub.is_some() {
        detach(world, e, en, None, true);
    }
    // 2.
    if en.latch.attached {
        en.latch.latched_for += dt;
        if def.freeze_when_latched && en.latch.latched_for > FREEZE_AFTER {
            freeze(world, e, en);
        }
        let broken = {
            let solver = world.resource::<Physics>().0.solver();
            en.latch.joints.iter().any(|&j| {
                match (solver.joint_anchor_a(j), solver.joint_anchor_b(j)) {
                    (Some(a), Some(b)) => (a - b).length() > BROKEN_JOINT_DISTANCE,
                    _ => true,
                }
            })
        };
        if broken {
            detach(world, e, en, None, true);
        } else if let Some(c) = en.latch.character {
            match en.limb() {
                None => detach(world, e, en, Some(1.0), true),
                Some(la) => {
                    let lp = super::walls::limb_world(world, e, la.limb).unwrap_or(body.world);
                    let tp = super::perception::world_pos(world, c).unwrap_or(lp);
                    if super::dist(lp, tp) > 2.0 * la.ai.damage_range {
                        detach(world, e, en, Some(1.0), true);
                    }
                }
            }
        }
    }
    // 3.
    en.latch.cooldown -= dt;
    en.latch.check_timer -= dt;
    // 4.
    if let Some(c) = en.latch.character {
        en.latch.point = super::perception::world_pos(world, c);
    }
    // 5.
    match en.state {
        AiState::Idle => cling(world, e, body, en, dt, def.attach_to_walls),
        AiState::Attack | AiState::Aggressive => {
            let can = !en.through_gap
                && en.latch.point.is_some()
                && (def.attach_to_sub || def.attach_to_characters)
                && en.latch.target_body.is_some()
                && !en.latch.attached;
            if can && let Some(la) = en.limb() {
                let lp = super::walls::limb_world(world, e, la.limb).unwrap_or(body.world);
                let reference = match en.latch.character {
                    Some(c) => super::perception::world_pos(world, c),
                    None => attach_world(world, en),
                };
                if reference.is_some_and(|r| super::dist(lp, r) <= la.ai.damage_range) {
                    attach(world, e, en);
                }
            }
        }
        _ => detach(world, e, en, None, true),
    }
    // 6. Detach checks.
    if en.latch.attached && en.latch.check_timer <= 0.0 {
        en.latch.cooldown = def.cooldown;
        let mut off = def.max_attach_duration > 0.0;
        if !off
            && let (Some(wall), Some(_)) = (en.latch.wall, en.latch.sub)
            && let Some(w) = world.get::<WallState>(wall)
        {
            let lp = attach_limb_local(world, e, en, w.sub);
            let rects: Vec<crate::Rect> = w.sections.iter().map(|s| s.rect).collect();
            if let Some(k) = lp.and_then(|p| w.geometry.find_section(&rects, p, true))
                && super::walls::passable(w, k, en.sizes.holes)
            {
                off = true;
            }
        }
        if !off && let Some(s) = en.latch.sub {
            let speed = world.resource::<Physics>().0.submarine_velocity(s).length();
            if speed > def.max_deattach_speed {
                off = true;
            } else if speed > def.min_deattach_speed {
                let p = (speed - def.min_deattach_speed)
                    / (def.max_deattach_speed - def.min_deattach_speed).max(f32::EPSILON);
                if super::value(world) < p {
                    off = true;
                    shaken_off(world, e, def.damage_on_detach, def.detach_stun);
                    en.latch.cooldown = (2.0 * def.detach_stun).max(def.cooldown);
                }
            }
        }
        if off {
            let cd = en.latch.cooldown;
            detach(world, e, en, Some(cd), true);
        }
        en.latch.check_timer = CHECK_INTERVAL;
    }
}

fn attach_limb_local(world: &World, e: Entity, en: &Enemy, sub: usize) -> Option<[f32; 2]> {
    let rd = world.get::<Ragdoll>(e)?;
    let li = attach_limb(rd, en)?;
    let p = super::walls::limb_world(world, e, li)?;
    let o = origin(world, Some(sub));
    Some([p[0] - o[0], p[1] - o[1]])
}

/// Internal damage and stun when shaken off (§15.4 step 6).
fn shaken_off(world: &mut World, e: Entity, damage: f32, stun: f32) {
    with_healths(world, &[e], |hc, _, _, _, _| {
        for (id, s) in [("internaldamage", damage), ("stun", stun)] {
            if s <= 0.0 {
                continue;
            }
            if let Some(p) = hc.reg.index(id) {
                let t = AttackAffliction::new(p, s);
                hc.health
                    .apply_affliction(hc.reg, hc.rng, hc.body, hc.out, None, &t, false);
            }
        }
    });
}
