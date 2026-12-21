// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The per-state behaviour: idle, escape and flee, eating, following and
//! protecting, the avoid/aggressive family and observing.
//!
//! Rules: docs/specs/ai-enemy.md §4.3 (per-state behaviour), §12 (escape,
//! flee), §13.1 (idle), §13.4 (follow), §14 (eating); the exit search is
//! docs/specs/ai-core.md §3.8.
//!
//! Not implemented: patrol (§13.2; Patrol behaves like Idle), play dead and
//! hiding poses (§13.3; PlayDead only ragdolls), the crush-depth and level
//! edge rules (no levels), eating items' pull and removal (items are only
//! damaged), FleeTo/HideTo poses.

use abyssal_content::characters::ai::AiState;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::attack::{break_doors_on_path, path_seek, update_attack};
use super::perception::{Kind, hull_of, is_chasing, kind_of, perceiving_range, world_pos};
use super::{Enemy, dist, host_m};
use crate::sim::ai::body::{Body, origin};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::doors::DoorState;
use crate::sim::water::{GapState, HullState};
use crate::sim::{EntityOrder, STEP};

// Matches original behaviour: constants of ai-enemy.md §20 and ai-core.md §3.8.
const REACHED_MEMORY: f32 = 50.0;
const FEAR: f32 = 2.0;
const EXIT_RETRY: f32 = 2.0;
const EXIT_CLOSE: f32 = 100.0;
const EXIT_PASSING: f32 = 250.0;
const EAT_REACH_CAP: f32 = 2.0;

/// Runs the state (§3 step 11); true = the update aborts (§3 last note).
pub fn run_state(world: &mut World, e: Entity, body: &mut Body, en: &mut Enemy) -> bool {
    en.run = false;
    en.use_steering_length = en.state == AiState::Idle && body.in_water;
    match en.state {
        AiState::Freeze => {
            en.steering.reset();
            false
        }
        AiState::Idle | AiState::Patrol => {
            idle(world, e, body, en, true);
            false
        }
        AiState::PlayDead => {
            if let Some(mut ch) = world.get_mut::<Character>(e) {
                ch.ragdoll_input = true;
            }
            false
        }
        AiState::Attack => {
            let cooling = en.limb().is_some_and(|l| l.cooling());
            let full = en.limb().is_some_and(|l| l.ai.full_speed_after_attack);
            en.run = !cooling || full;
            update_attack(world, e, body, en);
            false
        }
        AiState::Eat => {
            eat(world, e, body, en);
            false
        }
        AiState::Escape | AiState::Flee => {
            en.run = true;
            escape(world, e, body, en);
            false
        }
        AiState::Avoid | AiState::PassiveAggressive | AiState::Aggressive => {
            avoid_family(world, e, body, en)
        }
        AiState::Protect
        | AiState::Follow
        | AiState::GoTo
        | AiState::FleeTo
        | AiState::HideTo
        | AiState::Hiding => follow_family(world, e, body, en),
        AiState::Observe => observe(world, e, body, en),
    }
}

/// Idle (§13.1); `follow_last` = follow the last target's memory.
pub fn idle(world: &mut World, e: Entity, body: &Body, en: &mut Enemy, follow_last: bool) {
    let dt = STEP as f32;
    if en.can_play_dead && body.sub.is_some() {
        en.play_dead_timer -= dt;
        if en.play_dead_timer <= 0.0 {
            super::set_state(world, e, en, AiState::PlayDead);
            return;
        }
    }
    if follow_last && follow_last_target(world, e, body, en) {
        return;
    }
    if body.climbing {
        return;
    }
    if en.steering.indoor && !body.in_water {
        let (lo, hi) = (
            en.params.idle_stand_still_duration,
            en.params.idle_stand_still_interval,
        );
        if en.wander_timer <= 0.0 && lo[0] > 0.0 {
            en.stand_timer = super::rand(world, lo[0], lo[1]);
            en.wander_timer = super::rand(world, hi[0], hi[1]);
        }
        if en.stand_timer > 0.0 {
            en.stand_timer -= dt;
            en.steering.reset();
            return;
        }
        en.wander_timer -= dt;
        let Some(graph) = world
            .get_resource::<crate::sim::ai::WaypointGraph>()
            .map(|g| g.0.clone())
        else {
            return;
        };
        let visible = en.visible.clone();
        let radius = en.sizes.length.max(100.0);
        let mut nav = crate::sim::ai::nav::Nav {
            world,
            body,
            steering: &mut en.steering,
            graph: &graph,
            visible: &visible,
            priority: 1.0,
        };
        nav.wander_indoor(radius, true);
    } else {
        let host = world
            .get::<Ragdoll>(e)
            .map_or(Vec2::ZERO, |r| r.target_movement);
        let draw = super::value(world);
        en.steering.wander(host, 1.0, draw);
    }
}

/// §13.1 step 3; true when it steered (done).
fn follow_last_target(world: &mut World, e: Entity, body: &Body, en: &mut Enemy) -> bool {
    let Some(t) = en.selected.or(en.last) else {
        return false;
    };
    if en.prev_state != AiState::Attack || body.hull.is_some() {
        return false;
    }
    let prev = en
        .prev_limb
        .or(en.attack_limb)
        .and_then(|i| en.limbs.get(i));
    let allowed = prev.is_none_or(|l| {
        l.ai.after_attack != abyssal_content::characters::ai::AfterAttack::FallBack
            || l.cooldown <= 0.0
    });
    if !allowed {
        return false;
    }
    match en.memory_of(t).map(|m| m.location) {
        Some(loc) => {
            if dist(body.world, loc) < REACHED_MEMORY {
                super::set_target(world, e, en, None);
                en.last = None;
                return false;
            }
            let host = host_m(world, body, body.world);
            let target = host_m(world, body, loc);
            en.steering.seek_simple(host, target, 5.0);
            true
        }
        None => {
            super::set_target(world, e, en, None);
            en.last = None;
            false
        }
    }
}

/// Avoid, PassiveAggressive, Aggressive (§4.3); true = abort.
fn avoid_family(world: &mut World, e: Entity, body: &mut Body, en: &mut Enemy) -> bool {
    let Some(t) = en.selected.filter(|&t| kind_of(world, t).is_some()) else {
        super::set_state(world, e, en, AiState::Idle);
        return true;
    };
    let Some(tp) = world_pos(world, t) else {
        return true;
    };
    let d = dist(body.world, tp);
    if let Some(la) = en.limb()
        && d <= la.ai.range
    {
        en.run = true;
        if en.state == AiState::Avoid {
            escape(world, e, body, en);
        } else {
            update_attack(world, e, body, en);
        }
        return false;
    }
    let chased = world
        .resource::<EntityOrder>()
        .characters
        .clone()
        .into_iter()
        .any(|c| is_chasing(world, c, e));
    let entry = en.current().cloned();
    let r = match entry.as_ref() {
        Some(p) if p.react_distance > 0.0 && !chased => p.react_distance,
        _ => perceiving_range(world, en, t),
    };
    if d <= r {
        let a = entry.as_ref().map_or(r / 2.0, |p| {
            if p.attack_distance > 0.0 {
                p.attack_distance
            } else {
                r / 2.0
            }
        });
        if en.state == AiState::Aggressive || (en.state == AiState::PassiveAggressive && d <= a) {
            en.run = true;
            update_attack(world, e, body, en);
        } else {
            let avoid = en.params.avoid_time;
            super::set_state(world, e, en, AiState::Escape);
            en.avoid_timer = avoid * 0.5 * super::rand(world, 0.75, 1.25);
            en.run = chased || d < r / 2.0;
        }
    } else {
        idle(world, e, body, en, true);
    }
    false
}

/// Protect, Follow, GoTo, FleeTo, HideTo, Hiding (§4.3); true = abort.
fn follow_family(world: &mut World, e: Entity, body: &mut Body, en: &mut Enemy) -> bool {
    let Some(t) = en.selected.filter(|&t| kind_of(world, t).is_some()) else {
        super::set_state(world, e, en, AiState::Idle);
        return true;
    };
    if en.state == AiState::Protect
        && kind_of(world, t) == Some(Kind::Character)
        && let Some(attacker) = protect_target(world, e, en, t)
    {
        let priority = en.current().map_or(0.0, |c| c.priority) * 2.0;
        super::reactions::change_target_state(world, en, attacker, AiState::Attack, Some(priority));
        super::select_target(world, e, en, attacker, None);
        super::set_state(world, e, en, AiState::Attack);
        super::walls::update_wall_target(world, e, body, en);
        return true;
    }
    let Some(tp) = world_pos(world, t) else {
        return true;
    };
    let mut d = (tp[0] - body.world[0]).abs();
    let mut dy = (tp[1] - body.world[1]).abs();
    if body.hull.is_some()
        && dy > 50.0
        && hull_of(world, t).is_none_or(|h| !en.visible.contains(&h))
    {
        dy *= 3.0;
    }
    d += dy;
    let entry = en.current().cloned();
    let mut r = match entry.as_ref() {
        Some(p) if p.react_distance > 0.0 => p.react_distance,
        _ => perceiving_range(world, en, t),
    };
    if let Some(p) = &entry {
        r += p.offset[0].hypot(p.offset[1]);
    }
    if d > r + en.margin {
        en.margin = if matches!(
            en.state,
            AiState::FleeTo | AiState::HideTo | AiState::Hiding | AiState::GoTo
        ) {
            0.0
        } else {
            r
        };
        if en.state == AiState::Hiding {
            super::set_state(world, e, en, AiState::HideTo);
        }
        en.run = true;
        follow(world, e, body, en, tp);
    } else {
        if en.state == AiState::HideTo {
            super::set_state(world, e, en, AiState::Hiding);
        }
        en.margin = (en.margin - STEP as f32).clamp(0.0, r);
        match en.state {
            AiState::GoTo | AiState::FleeTo | AiState::Hiding => en.steering.reset(),
            _ => idle(world, e, body, en, true),
        }
    }
    false
}

/// The attacker a protector goes for (§4.3 Protect).
fn protect_target(world: &World, e: Entity, en: &Enemy, protected: Entity) -> Option<Entity> {
    let ais = world.get_resource::<super::EnemyAis>()?;
    let list = &ais.0.get(&protected)?.attackers;
    let threshold = en.current().map_or(0.0, |c| c.threshold);
    list.iter().rev().find_map(|&(a, damage)| {
        let ch = world.get::<Character>(a)?;
        let ok = ch.alive
            && !ch.incapacitated
            && !ch.removed
            && !ch.species.eq_ignore_ascii_case(&en.species)
            && world
                .get::<Character>(protected)
                .is_some_and(|p| !p.species.eq_ignore_ascii_case(&ch.species))
            && (!crate::sim::ai::hulls::friendly(world, e, a) || damage >= threshold);
        ok.then_some(a)
    })
}

/// Follow (§13.4).
fn follow(world: &mut World, e: Entity, body: &Body, en: &mut Enemy, tp: [f32; 2]) {
    let host = host_m(world, body, body.world);
    let target = host_m(world, body, tp);
    if en.steering.indoor {
        path_seek(world, body, en, target, 2.0);
        if en.steering.path_unreachable() {
            super::give_up(world, e, en);
        }
    } else {
        en.steering.seek_simple(host, target, 5.0);
    }
}

/// Observe (§4.3); true = abort.
fn observe(world: &mut World, e: Entity, body: &mut Body, en: &mut Enemy) -> bool {
    let Some(t) = en.selected.filter(|&t| kind_of(world, t).is_some()) else {
        super::set_state(world, e, en, AiState::Idle);
        return true;
    };
    let Some(tp) = world_pos(world, t) else {
        return true;
    };
    let d = dist(body.world, tp);
    let entry = en.current().cloned();
    let r = match entry.as_ref() {
        Some(p) if p.react_distance > 0.0 => p.react_distance,
        _ => perceiving_range(world, en, t),
    };
    let a = entry.as_ref().map_or(r / 2.0, |p| {
        if p.attack_distance > 0.0 {
            p.attack_distance
        } else {
            r / 2.0
        }
    });
    if d > r {
        idle(world, e, body, en, true);
    } else if d <= a + en.margin {
        en.margin = a;
        en.steering.reset();
        if body.in_water {
            let mut v = Vec2::new(
                (tp[0] - body.world[0]) * 0.01,
                (tp[1] - body.world[1]) * 0.01,
            );
            if v.length_squared() > 0.0 {
                v.normalize();
            }
            if d < 0.75 * a {
                en.reverse = true;
                en.run = true;
                en.steering.manual(-0.2 * v);
            } else {
                en.steering.manual(0.2 * v);
            }
            en.use_steering_length = true;
        }
        en.observe_timer -= STEP as f32;
        if en.observe_timer < 0.0 {
            super::give_up(world, e, en);
        }
    } else {
        en.run = d > 2.0 * a;
        en.margin = (en.margin - STEP as f32).max(0.0);
        follow(world, e, body, en, tp);
    }
    false
}

/// Escape (§12.1).
pub fn escape(world: &mut World, e: Entity, body: &Body, en: &mut Enemy) {
    let Some(t) = en.selected.filter(|&t| kind_of(world, t).is_some()) else {
        super::set_state(world, e, en, AiState::Idle);
        return;
    };
    let tp = world_pos(world, t);
    let is_char = kind_of(world, t) == Some(Kind::Character);
    if is_char && let Some(p) = tp {
        let m = en.memory_mut(t, p, false);
        m.priority = (m.priority + FEAR * STEP as f32).clamp(1.0, 100.0);
    }
    let passing = exit_search(world, body, en);
    if !passing {
        if is_char && hull_of(world, t).is_some() && hull_of(world, t) == body.hull {
            steer_away(world, body, en, tp);
            return;
        }
        if break_doors_on_path(world, e, body, en, t) {
            return;
        }
    }
    if en.escape.gap.is_none() {
        if is_char {
            steer_away(world, body, en, tp);
        } else {
            let host = world
                .get::<Ragdoll>(e)
                .map_or(Vec2::ZERO, |r| r.target_movement);
            let draw = super::value(world);
            en.steering.wander(host, 1.0, draw);
        }
    }
}

fn steer_away(world: &World, body: &Body, en: &mut Enemy, from: Option<[f32; 2]>) {
    en.steering.reset();
    let mut v = from.map_or(Vec2::new(0.0, 1.0), |p| {
        Vec2::new(body.world[0] - p[0], body.world[1] - p[1])
    });
    if body.hull.is_some() && !body.in_water {
        v.y = 0.0;
    }
    if v.length_squared() <= 0.0 || !v.is_valid() {
        v = Vec2::new(0.0, 1.0);
    }
    v.normalize();
    let _ = world;
    en.steering.manual(v);
}

fn gap_world(world: &World, g: &GapState) -> [f32; 2] {
    let c = g.rect.center();
    let o = origin(world, Some(g.sub));
    [c[0] + o[0], c[1] + o[1]]
}

/// The exit search and steering (`ai-core.md` §3.8); returns "passing".
fn exit_search(world: &mut World, body: &Body, en: &mut Enemy) -> bool {
    let dt = STEP as f32;
    if en.escape.searched {
        en.escape.timer -= dt;
        if en.escape.timer <= 0.0 {
            en.escape.searched = false;
        }
    }
    if body.hull.is_some() && en.steering.indoor {
        if !en.escape.searched {
            let gaps = world.resource::<EntityOrder>().gaps.clone();
            let mut b = body.clone();
            b.break_doors = en.caps.doors;
            let mut best: Option<(f32, Entity)> = None;
            for g in gaps {
                if Some(g) == en.escape.gap || en.escape.unreachable.contains(&g) {
                    continue;
                }
                let Some(gs) = world.get::<GapState>(g) else {
                    continue;
                };
                if Some(gs.sub) != body.sub || gs.is_room_to_room() {
                    continue;
                }
                let door = world
                    .resource::<EntityOrder>()
                    .items
                    .iter()
                    .copied()
                    .find(|&i| world.get::<DoorState>(i).is_some_and(|d| d.gap == Some(g)));
                let ok = match door {
                    Some(d) => crate::sim::ai::nav::can_access_door(world, &b, d),
                    None => gs.open >= 1.0 && gs.size() >= en.sizes.min_gap,
                };
                if !ok {
                    continue;
                }
                if gs.flow_target == body.hull {
                    best = Some((0.0, g));
                    break;
                }
                let d2 = {
                    let p = gap_world(world, gs);
                    (p[0] - body.world[0]).powi(2) + (p[1] - body.world[1]).powi(2)
                };
                if en.escape.gap.is_none() && best.is_none_or(|(bd, _)| d2 < bd) {
                    best = Some((d2, g));
                }
            }
            if let Some((_, g)) = best {
                en.escape.gap = Some(g);
            }
            en.escape.searched = true;
            en.escape.timer = EXIT_RETRY;
        } else if let Some(g) = en.escape.gap
            && world
                .get::<GapState>(g)
                .is_some_and(|gs| gs.flow_target != body.hull)
            && en.steering.path_unreachable()
        {
            en.escape.unreachable.push(g);
            en.escape.gap = None;
            en.escape.searched = false;
        }
    }
    let Some(g) = en.escape.gap else {
        en.escape = super::EscapeState::default();
        return false;
    };
    let Some(gs) = world.get::<GapState>(g).cloned() else {
        en.escape.gap = None;
        return false;
    };
    let gp = gap_world(world, &gs);
    let d = [gp[0] - body.world[0], gp[1] - body.world[1]];
    let len = d[0].hypot(d[1]);
    let close = len < EXIT_CLOSE;
    let closed_door = world.resource::<EntityOrder>().items.iter().any(|&i| {
        world
            .get::<DoorState>(i)
            .is_some_and(|ds| ds.gap == Some(g) && !ds.open && !ds.broken)
    });
    if body.hull.is_none()
        || (close && !closed_door)
        || !en.steering.indoor
        || en.steering.path_unreachable()
        || en.steering.path_finished()
    {
        en.steering.reset();
        en.steering.reset_path();
        let v = if body.hull.is_none() || close {
            match gs.flow_target.and_then(|h| world.get::<HullState>(h)) {
                Some(h) => {
                    let c = h.rect.center();
                    let o = origin(world, Some(h.sub));
                    Vec2::new(gp[0] - (c[0] + o[0]), gp[1] - (c[1] + o[1]))
                }
                None => Vec2::new(-d[0], -d[1]),
            }
        } else {
            Vec2::new(d[0], d[1])
        };
        let mut v = v;
        if v.length_squared() > 0.0 {
            v.normalize();
            en.steering.manual(v);
        }
        return len < EXIT_PASSING;
    }
    let target = host_m(world, body, gp);
    path_seek(world, body, en, target, 1.0);
    false
}

/// Eating (§14).
pub fn eat(world: &mut World, e: Entity, body: &Body, en: &mut Enemy) {
    let Some(t) = en.selected.filter(|&t| kind_of(world, t).is_some()) else {
        crate::sim::characters::drag::release(world, e);
        super::set_state(world, e, en, AiState::Idle);
        return;
    };
    let kind = kind_of(world, t);
    if !matches!(kind, Some(Kind::Character | Kind::Item)) {
        crate::sim::characters::drag::release(world, e);
        super::give_up(world, e, en);
        return;
    }
    let Some(tp) = world_pos(world, t) else {
        return;
    };
    // Mouth limb: the head closest to the target.
    let mouth = world.get::<Ragdoll>(e).and_then(|rd| {
        let solver = world.resource::<crate::sim::Physics>().0.solver();
        let spaces = crate::sim::interaction::reach::Spaces::capture(world);
        rd.limbs
            .iter()
            .filter(|l| !l.severed && l.limb_type == abyssal_content::characters::LimbType::Head)
            .filter_map(|l| {
                let p = spaces.to_world(solver.body(l.body)?.position(), rd.sub);
                let ext = crate::sim::weapons::attack::shape_extent(l.width, l.height, l.radius);
                Some((p, ext))
            })
            .min_by(|a, b| dist(a.0, tp).total_cmp(&dist(b.0, tp)))
    });
    let Some((mouth_pos, mouth_ext)) = mouth else {
        tracing::warn!("enemy AI: no mouth limb to eat with");
        crate::sim::characters::drag::release(world, e);
        super::give_up(world, e, en);
        return;
    };
    let collider_ext = en.sizes.length.max(en.sizes.width) / 200.0;
    let allowed =
        mouth_ext.max((collider_ext + body.height_from_floor * 0.01).min(EAT_REACH_CAP)) * 100.0;
    let los = super::walls::cast(world, mouth_pos, tp, body.sub, false).is_none();
    let too_far = !los
        || if body.in_water {
            dist(mouth_pos, tp) > allowed
        } else {
            (tp[0] - mouth_pos[0]) * body.dir > allowed
        };
    let host = host_m(world, body, body.world);
    let target = host_m(world, body, tp);
    if too_far {
        crate::sim::characters::drag::release(world, e);
        if en.steering.indoor {
            if !break_doors_on_path(world, e, body, en, t) {
                path_seek(world, body, en, target, 2.0);
            }
        } else {
            en.steering.seek_simple(host, target, 2.0);
        }
        return;
    }
    match kind {
        Some(Kind::Character) => {
            if crate::sim::characters::drag::selected(world, e) != Some(t) {
                crate::sim::characters::drag::select(world, e, t);
            }
        }
        _ => {
            let speed = world
                .get::<crate::sim::interaction::Interactor>(e)
                .map_or(10.0, |s| s.eating_speed);
            if let Some(c) = world.get::<crate::sim::ItemCondition>(t).map(|c| c.value) {
                crate::sim::repair::set_condition(world, t, c - 0.02 * speed * STEP as f32);
            }
        }
    }
    let mut v = target - host;
    if v.length_squared() > 0.0 {
        v.normalize();
        en.steering.manual(3.0 * v);
    }
    let _ = origin;
}

/// The creature is fleeing or escaping.
pub fn fleeing(en: &Enemy) -> bool {
    matches!(en.state, AiState::Flee | AiState::Escape)
}

/// A character's ragdoll is dead.
pub fn dead(world: &World, t: Entity) -> bool {
    world.get::<Character>(t).is_some_and(|c| !c.alive)
}
