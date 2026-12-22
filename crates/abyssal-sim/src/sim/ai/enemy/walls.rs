// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Walls, holes and entering submarines: the wall target, passable holes,
//! steering through breaches and open doors.
//!
//! Rules: docs/specs/ai-enemy.md §7.1 (wall target), §7.3 (entering),
//! §7.4 (passable hole), §7.5 (steering through a gap, with
//! docs/specs/ai-core.md §3.7), §6.5 step 4 ("other side of the sub").

use abyssal_content::characters::CanEnterSubmarine;
use abyssal_physics::{BodyHandle, Vec2};
use bevy_ecs::prelude::{Entity, World};

use super::perception::{sub_of, world_pos};
use super::{Enemy, WallTarget, dist};
use crate::physics::category;
use crate::sim::ai::body::{Body, origin};
use crate::sim::characters::{CharacterStatics, Ragdoll};
use crate::sim::doors::DoorState;
use crate::sim::interaction::reach::Spaces;
use crate::sim::walls::WallState;
use crate::sim::water::{GapState, HullState};
use crate::sim::{EntityOrder, Physics};

/// A ray hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    /// Body hit.
    pub body: BodyHandle,
    /// Hit point (world px).
    pub point: [f32; 2],
    /// Fraction along the ray.
    pub fraction: f32,
}

/// The closest hit of a visibility ray between two world points cast in
/// the solver space of `space` (§7.1 step 3): walls, repairable walls and
/// level; hull fixtures and subs' outer bodies ignored; sensors hit only
/// with `sensors`.
pub fn cast(
    world: &World,
    from: [f32; 2],
    to: [f32; 2],
    space: Option<usize>,
    sensors: bool,
) -> Option<RayHit> {
    let physics = world.get_resource::<Physics>()?;
    let statics = world.get_resource::<CharacterStatics>();
    let spaces = Spaces::capture(world);
    let a = spaces.to_solver(from, space);
    let b = spaces.to_solver(to, space);
    if (a - b).length_squared() < 1e-6 {
        return None;
    }
    let subs: Vec<BodyHandle> = (0..physics.0.submarine_count())
        .filter_map(|i| physics.0.submarine_body(i))
        .collect();
    let solver = physics.0.solver();
    let mut best: Option<(BodyHandle, Vec2, f32)> = None;
    solver.ray_cast_filtered(
        a,
        b,
        category::WALL | category::REPAIRABLE_WALL | category::LEVEL,
        |fh, point, _, fraction| {
            let Some(f) = solver.fixture(fh) else {
                return -1.0;
            };
            let hull = statics.is_some_and(|s| {
                u16::try_from(f.user_data).is_ok_and(|u| s.hulls.contains(&crate::EntityId(u)))
            });
            if hull || subs.contains(&f.body()) || (f.is_sensor() && !sensors) {
                return -1.0;
            }
            if best.is_none_or(|(_, _, bf)| fraction < bf) {
                best = Some((f.body(), point, fraction));
            }
            fraction
        },
    );
    best.map(|(body, p, fraction)| RayHit {
        body,
        point: spaces.to_world(p, space),
        fraction,
    })
}

/// The wall a body belongs to.
pub fn wall_of_body(world: &World, body: BodyHandle) -> Option<Entity> {
    let physics = world.get_resource::<Physics>()?;
    let walls = world.resource::<EntityOrder>().structures.clone();
    walls.into_iter().find(|&w| {
        world
            .get::<WallState>(w)
            .is_some_and(|s| physics.0.wall_bodies(s.id).contains(&body))
    })
}

/// Section `k` is a passable hole for `required` hole sections (§7.4).
pub fn passable(w: &WallState, k: usize, required: usize) -> bool {
    if !w.is_hole(k) {
        return false;
    }
    let reach = required.saturating_sub(1);
    let mut count = 1;
    for i in 1..=reach {
        if k < i || !w.is_hole(k - i) {
            break;
        }
        count += 1;
    }
    for i in 1..=reach {
        if !w.is_hole(k + i) {
            break;
        }
        count += 1;
    }
    count >= required
}

/// Any section of the wall is a passable hole.
pub fn any_passable(w: &WallState, en: &Enemy) -> bool {
    (0..w.sections.len()).any(|k| passable(w, k, en.sizes.holes))
}

/// §6.5 step 4: the selected door or wall lies on the other side of its
/// sub (a ray from the creature meets something farther from the target
/// than half the sub's borders).
pub fn other_side_of_sub(world: &World, body: &Body, t: Entity) -> bool {
    let Some(sub) = sub_of(world, t) else {
        return false;
    };
    let Some(pos) = world_pos(world, t) else {
        return false;
    };
    let Some(hit) = cast(world, body.world, pos, Some(sub), true) else {
        return false;
    };
    let b = world
        .get_resource::<super::SubInfo>()
        .and_then(|s| s.subs.get(sub).copied())
        .map_or(crate::Rect::default(), |s| s.borders);
    (hit.point[0] - pos[0]).abs() > b.w as f32 / 2.0
        || (hit.point[1] - pos[1]).abs() > b.h as f32 / 2.0
}

/// The attack limb's world position, else the creature's.
pub fn reference_point(world: &World, e: Entity, body: &Body, en: &Enemy) -> [f32; 2] {
    en.limb()
        .and_then(|l| limb_world(world, e, l.limb))
        .unwrap_or(body.world)
}

/// World position of limb `i`.
pub fn limb_world(world: &World, e: Entity, i: usize) -> Option<[f32; 2]> {
    let rd = world.get::<Ragdoll>(e)?;
    let l = rd.limbs.get(i)?;
    let p = world
        .get_resource::<Physics>()?
        .0
        .solver()
        .body(l.body)?
        .position();
    Some(Spaces::capture(world).to_world(p, rd.sub))
}

fn wall_tag(world: &World, w: Entity, tag: &str) -> bool {
    world
        .get_resource::<super::perception::WallTags>()
        .and_then(|t| t.0.get(&w))
        .is_some_and(|t| t.iter().any(|x| x.eq_ignore_ascii_case(tag)))
}

/// `UpdateWallTarget` (§7.1).
pub fn update_wall_target(world: &mut World, e: Entity, body: &Body, en: &mut Enemy) {
    en.wall_target = None;
    let Some(t) = en.selected else {
        return;
    };
    if !en.caps.walls || en.steering.has_valid_path(true, true) {
        return;
    }
    let Some(tpos) = world_pos(world, t) else {
        return;
    };
    let tsub = sub_of(world, t);
    let p = reference_point(world, e, body, en);
    let ragdoll = world
        .get::<Ragdoll>(e)
        .map_or(CanEnterSubmarine::False, |r| r.can_enter());
    let can_enter = en.can_enter(ragdoll);
    let space = if body.sub.is_none() { tsub } else { body.sub };
    let mut rays: Vec<[f32; 2]> = Vec::new();
    let wt = en.params.wall_targeting;
    if wt.target {
        rays.push(tpos);
    }
    if wt.heading
        && let Some(rd) = world.get::<Ragdoll>(e)
        && let Some(pose) = rd.collider_pose(world.resource::<Physics>().0.solver())
    {
        let a = pose.angle + std::f32::consts::FRAC_PI_2;
        let l = 5.0 * en.sizes.look_ahead * 100.0;
        rays.push([p[0] + a.cos() * l, p[1] + a.sin() * l]);
    }
    if wt.steering {
        let s = en.steering.acc;
        rays.push([p[0] + 5.0 * s.x * 100.0, p[1] + 5.0 * s.y * 100.0]);
    }
    let sensors = can_enter == CanEnterSubmarine::False;
    let target_d2 = (tpos[0] - p[0]).powi(2) + (tpos[1] - p[1]).powi(2);
    let mut best: Option<(f32, Entity, usize, [f32; 2])> = None;
    for to in rays {
        let Some(hit) = cast(world, p, to, space, sensors) else {
            continue;
        };
        let Some(wall) = wall_of_body(world, hit.body) else {
            continue;
        };
        let Some(w) = world.get::<WallState>(wall) else {
            continue;
        };
        if Some(w.sub) != tsub {
            continue;
        }
        if body.sub.is_none() {
            let inner = wall_tag(world, wall, "inner");
            if inner && can_enter == CanEnterSubmarine::False {
                continue;
            }
            if !inner && !en.params.target_outer_walls {
                continue;
            }
        }
        let o = origin(world, Some(w.sub));
        let local = [hit.point[0] - o[0], hit.point[1] - o[1]];
        let rects: Vec<crate::Rect> = w.sections.iter().map(|s| s.rect).collect();
        let Some(i) = w.geometry.find_section(&rects, local, false) else {
            continue;
        };
        let mut choice = i;
        let base = w.sections[i].damage;
        for k in i.saturating_sub(2)..=(i + 2) {
            if k >= w.sections.len() {
                continue;
            }
            if w.is_hole(k) {
                if can_enter != CanEnterSubmarine::False && passable(w, k, en.sizes.holes) {
                    choice = k;
                    break;
                }
                continue;
            }
            if w.sections[k].damage > base {
                choice = k;
            }
        }
        let sp = w.geometry.section_position(&w.sections[choice].rect);
        let wp = [sp[0] + o[0], sp[1] + o[1]];
        let d2 = (wp[0] - p[0]).powi(2) + (wp[1] - p[1]).powi(2);
        if d2 > target_d2 {
            continue;
        }
        if best.is_none_or(|b| d2 < b.0) {
            best = Some((d2, wall, choice, sp));
        }
    }
    let Some((_, wall, section, sp)) = best else {
        return;
    };
    let Some(w) = world.get::<WallState>(wall).cloned() else {
        return;
    };
    let o = origin(world, Some(w.sub));
    let me = [body.world[0] - o[0], body.world[1] - o[1]];
    let wc = w.geometry.position();
    let (normal, half) = if w.geometry.horizontal {
        let h = if w.geometry.body_size[1] > 0.0 {
            w.geometry.body_size[1]
        } else {
            w.geometry.rect.h as f32
        };
        ([0.0, (me[1] - wc[1]).signum()], h / 2.0)
    } else {
        let h = if w.geometry.body_size[0] > 0.0 {
            w.geometry.body_size[0]
        } else {
            w.geometry.rect.w as f32
        };
        ([(me[0] - wc[0]).signum(), 0.0], h / 2.0)
    };
    let point = [sp[0] + normal[0] * half, sp[1] + normal[1] * half];
    if en.latch_def.as_ref().is_some_and(|l| l.attach_to_sub) {
        super::latch::set_wall_target(world, en, wall, w.sub, point, normal);
    }
    if can_enter == CanEnterSubmarine::True || (!w.is_hole(section) && !w.all_holes()) {
        if w.no_ai_target && can_enter == CanEnterSubmarine::True {
            let door = world.get::<DoorState>(t).is_some();
            if !door {
                super::ignore(world, en, t);
                super::set_target(world, e, en, None);
            }
        } else {
            en.wall_target = Some(WallTarget {
                wall,
                section,
                point,
            });
        }
    } else {
        super::ignore(world, en, t);
        super::set_target(world, e, en, None);
    }
}

fn gap_world(world: &World, g: &GapState) -> [f32; 2] {
    let c = g.rect.center();
    let o = origin(world, Some(g.sub));
    [c[0] + o[0], c[1] + o[1]]
}

fn hull_centre_world(world: &World, h: Entity) -> Option<[f32; 2]> {
    let hs = world.get::<HullState>(h)?;
    let c = hs.rect.center();
    let o = origin(world, Some(hs.sub));
    Some([c[0] + o[0], c[1] + o[1]])
}

/// Steers through a gap (`ai-core.md` §3.7 gap form, §7.5): true on
/// success.
pub fn steer_through_gap(
    world: &mut World,
    e: Entity,
    body: &Body,
    en: &mut Enemy,
    gap: Entity,
    target: [f32; 2],
    max_distance: Option<f32>,
) -> bool {
    let Some(g) = world.get::<GapState>(gap).cloned() else {
        return false;
    };
    let Some(flow) = g.flow_target else {
        return false;
    };
    let gp = gap_world(world, &g);
    if max_distance.is_some_and(|m| dist(body.world, gp) > m) {
        return false;
    }
    if en.steering.indoor {
        en.steering.reset_path();
    }
    let d = [target[0] - body.world[0], target[1] - body.world[1]];
    let l = d[0].hypot(d[1]);
    if l <= 0.0 || !l.is_finite() {
        return false;
    }
    let dir = Vec2::new(d[0] / l, d[1] / l);
    let longest = en.sizes.width.max(en.sizes.length);
    let tm = world
        .get::<Ragdoll>(e)
        .map_or(Vec2::ZERO, |r| r.target_movement);
    let angle = world.get::<Ragdoll>(e).and_then(|rd| {
        rd.collider_pose(world.resource::<Physics>().0.solver())
            .map(|p| p.angle)
    });
    let mut steered = false;
    if g.size() <= longest
        && let Some(a) = angle
    {
        let fwd = Vec2::new(-a.sin(), a.cos());
        let off = |v: Vec2| {
            let len = v.length();
            len <= 0.0 || (fwd.x * v.x + fwd.y * v.y) / len < std::f32::consts::FRAC_PI_4.cos()
        };
        if off(dir) && off(tm) {
            if body.hull == Some(flow) {
                let c = [target[0] - gp[0], target[1] - gp[1]];
                let cl = c[0].hypot(c[1]).max(f32::EPSILON);
                let jitter = super::rand(world, -0.5, 0.5);
                en.steering.manual(Vec2::new(c[0] / cl + jitter, c[1] / cl));
                steered = true;
            } else if body.hull.is_none() {
                en.steering.manual(-dir);
                steered = true;
            }
        }
    }
    if !steered {
        en.steering.manual(dir);
    }
    en.through_gap = true;
    en.wall_target = None;
    if en.latch.attached || en.latch.target_body.is_some() {
        super::latch::detach(world, e, en, Some(2.0), true);
    }
    en.avoid(world, body, 1.0);
    true
}

/// Steers through a hole section of a wall (§7.5 wall form).
fn steer_through_wall(
    world: &mut World,
    e: Entity,
    body: &Body,
    en: &mut Enemy,
    wall: Entity,
    section: usize,
) -> bool {
    let Some(w) = world.get::<WallState>(wall).cloned() else {
        return false;
    };
    let Some(gap) = w.sections.get(section).and_then(|s| s.gap) else {
        return false;
    };
    let o = origin(world, Some(w.sub));
    let sp = w.geometry.section_position(&w.sections[section].rect);
    let mut target = [sp[0] + o[0], sp[1] + o[1]];
    let limit = (w.geometry.rect.w.min(w.geometry.rect.h)) as f32;
    if dist(body.world, target) > limit {
        return false;
    }
    let Some(flow) = world.get::<GapState>(gap).and_then(|g| g.flow_target) else {
        return false;
    };
    let Some(hc) = hull_centre_world(world, flow) else {
        return false;
    };
    if w.geometry.horizontal {
        target[1] = hc[1];
    } else {
        target[0] = hc[0];
    }
    if !steer_through_gap(world, e, body, en, gap, target, None) {
        return false;
    }
    // The gap's AI target (gaps have none) when already in a hull, else
    // the wall's.
    let new = if body.hull.is_some() {
        None
    } else {
        Some(wall)
    };
    super::set_target(world, e, en, new);
    true
}

/// `TrySteerThroughGaps` (§7.3); only for creatures that can enter.
pub fn try_steer_through_gaps(world: &mut World, e: Entity, body: &Body, en: &mut Enemy) -> bool {
    if let Some(wt) = en.wall_target
        && let Some(w) = world.get::<WallState>(wt.wall)
        && passable(w, wt.section, en.sizes.holes)
        && w.sections[wt.section].gap.is_some()
    {
        return steer_through_wall(world, e, body, en, wt.wall, wt.section);
    }
    let Some(t) = en.selected else {
        return false;
    };
    if let Some(w) = world.get::<WallState>(t) {
        let k = (0..w.sections.len())
            .find(|&k| passable(w, k, en.sizes.holes) && w.sections[k].gap.is_some());
        return match k {
            Some(k) => steer_through_wall(world, e, body, en, t, k),
            None => false,
        };
    }
    let Some(d) = world.get::<DoorState>(t) else {
        return false;
    };
    let Some(gap) = d.gap else {
        return false;
    };
    let open = d.open || d.broken;
    let Some(g) = world.get::<GapState>(gap).cloned() else {
        return false;
    };
    if g.is_room_to_room() || !open {
        return false;
    }
    let Some(flow) = g.flow_target else {
        return false;
    };
    let can_walk = world.get::<Ragdoll>(e).is_some_and(|r| r.params.can_walk);
    let wet = world
        .get::<HullState>(flow)
        .is_some_and(|h| h.water_percentage() > 25.0);
    if !(can_walk || wet) || g.size() <= en.sizes.width {
        return false;
    }
    let Some(hc) = hull_centre_world(world, flow) else {
        return false;
    };
    let max = en.sizes.length.max(100.0);
    steer_through_gap(world, e, body, en, gap, hc, Some(max))
}
