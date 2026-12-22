// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The per-state behaviour: idle, escape and flee, eating, following and
//! protecting, the avoid/aggressive family and observing.
//!
//! Rules: docs/specs/ai-enemy.md §4.3 (per-state behaviour), §12 (escape,
//! flee), §13.1 (idle), §13.4 (follow), §14 (eating); the exit search is
//! docs/specs/ai-core.md §3.8.
//!
//! Patrolling is [`super::patrol`], the pose in a shelter [`super::hiding`].

use abyssal_content::characters::ai::AiState;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::attack::{break_doors_on_path, path_seek, update_attack};
use super::perception::{Kind, hull_of, is_chasing, kind_of, perceiving_range, sub_of, world_pos};
use super::{Enemy, dist, host_m};
use crate::sim::ai::body::{Body, origin};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::{EntityOrder, STEP};

// Matches original behaviour: constants of ai-enemy.md §20 and ai-core.md §3.8.
const REACHED_MEMORY: f32 = 50.0;
const FEAR: f32 = 2.0;
const EAT_REACH_CAP: f32 = 2.0;
/// Part of the crush depth from which an idle creature swims up.
const DEEP: f32 = 0.75;
/// Obstacle avoidance weights (`ai-pathfinding.md` §8.1).
const AVOID_SLOW: f32 = 5.0;
const AVOID_FAST: f32 = 15.0;

/// Runs the state (§3 step 11); true = the update aborts (§3 last note).
pub fn run_state(world: &mut World, e: Entity, body: &mut Body, en: &mut Enemy) -> bool {
    en.run = false;
    en.use_steering_length = en.state == AiState::Idle && body.in_water;
    match en.state {
        AiState::Freeze => {
            en.steering.reset();
            false
        }
        AiState::Idle => {
            idle(world, e, body, en, true);
            false
        }
        AiState::Patrol => {
            if !super::patrol::update(world, body, en) {
                idle(world, e, body, en, true);
            }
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
    } else if super::patrol::patrols(&en.params) {
        // It still idles in this update.
        super::set_state(world, e, en, AiState::Patrol);
    }
    // Close to its crush depth it swims straight up (§13.1).
    if !en.steering.indoor
        && world.contains_resource::<crate::sim::level::LevelState>()
        && crate::sim::ai::gear::depth(world, e) > super::crush_depth(world, e) * DEEP
    {
        en.steering.manual(Vec2::new(0.0, 1.0));
        en.avoid(world, body, AVOID_SLOW);
        return;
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
        nav.wander_indoor(radius, false);
    } else {
        wander(world, body, en);
        if body.in_water {
            en.avoid(world, body, AVOID_SLOW);
        }
    }
}

/// Wander that turns back at the level's sides (`ai-pathfinding.md` §6.3).
fn wander(world: &mut World, body: &Body, en: &mut Enemy) {
    let host = world
        .get::<Ragdoll>(body.e)
        .map_or(Vec2::ZERO, |r| r.target_movement);
    let draw = super::value(world);
    let width = world
        .get_resource::<crate::sim::level::LevelState>()
        .map(|l| l.info.width);
    en.steering
        .wander_inside(host, 1.0, draw, width.map(|w| (body.world[0], w)));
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
            if dist(body.world, loc) < REACHED_MEMORY
                || super::bounds::outside_zone(world, en, body.world).is_some()
            {
                super::set_target(world, e, en, None);
                en.last = None;
                return false;
            }
            let host = host_m(world, body, body.world);
            let target = host_m(world, body, loc);
            en.steering.seek_simple(host, target, 5.0);
            en.avoid(world, body, AVOID_FAST);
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
        follow(world, e, body, en, t, tp);
    } else {
        if en.state == AiState::HideTo {
            super::set_state(world, e, en, AiState::Hiding);
        }
        en.margin = (en.margin - STEP as f32).clamp(0.0, r);
        match en.state {
            AiState::GoTo => en.steering.reset(),
            AiState::FleeTo | AiState::Hiding => {
                en.steering.reset();
                let o = entry.as_ref().map_or([0.0; 2], |p| p.offset);
                let at = [tp[0] + o[0], tp[1] + o[1]];
                super::hiding::settle(world, e, body, en, t, at);
            }
            _ => idle(world, e, body, en, true),
        }
    }
    false
}

/// The attacker a protector goes for (§4.3 Protect): the latest one that
/// is neither of its own kind nor of the protected one's. A pet goes for
/// players and friends only when they did real harm.
fn protect_target(world: &World, e: Entity, en: &Enemy, protected: Entity) -> Option<Entity> {
    use crate::sim::ai::hulls::{same_kind, teams_friendly};
    let list = match world.get_resource::<super::EnemyAis>()?.0.get(&protected) {
        Some(ai) => &ai.attackers,
        None => world
            .get_resource::<super::HumanAttackers>()?
            .0
            .get(&protected)?,
    };
    let threshold = en.current().map_or(0.0, |c| c.threshold);
    // `None` outside and in submarines of no team alike.
    let team = |c: Entity| {
        sub_of(world, c)
            .map(|s| crate::sim::ai::conduct::sub_team(world, s))
            .filter(|t| *t != abyssal_content::jobs::Team::None)
    };
    let mine = team(e);
    list.iter().rev().find_map(|&(a, damage)| {
        let ch = world.get::<Character>(a)?;
        if ch.incapacitated || !ch.alive || ch.removed {
            return None;
        }
        if same_kind(world, e, a) || same_kind(world, protected, a) || team(a) != mine {
            return None;
        }
        let friend = crate::sim::events::world::is_player(world, a)
            || teams_friendly(
                crate::sim::info::team_of(world, e),
                crate::sim::info::team_of(world, a),
            );
        (!friend || damage >= threshold).then_some(a)
    })
}

/// Follow (§13.4).
fn follow(world: &mut World, e: Entity, body: &Body, en: &mut Enemy, t: Entity, tp: [f32; 2]) {
    let host = host_m(world, body, body.world);
    let target = host_m(world, body, tp);
    if !en.steering.indoor {
        en.steering.seek_simple(host, target, 5.0);
        if body.in_water {
            en.avoid(world, body, AVOID_FAST);
        }
        return;
    }
    // Swimming in a room the target can be seen from: straight at it.
    let swims = body.in_water || !world.get::<Ragdoll>(e).is_some_and(|r| r.params.can_walk);
    let ruin = body.sub.is_none_or(|s| {
        world
            .get_resource::<super::SubInfo>()
            .and_then(|i| i.subs.get(s))
            .is_some_and(|f| f.ruin)
    });
    let near = kind_of(world, t) == Some(Kind::Character)
        && hull_of(world, t).is_some_and(|h| en.visible.contains(&h));
    if body.hull.is_some() && swims && !ruin && near {
        let mut d = target - host;
        if d.length_squared() > 0.0 {
            d.normalize();
            en.steering.manual(d);
        }
    } else if body.hull.is_some() {
        path_seek(world, body, en, target, 2.0);
    } else {
        path_seek(world, body, en, target, 5.0);
    }
    if en.steering.path_unreachable() {
        super::give_up(world, e, en);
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
            // Too close it backs off at full speed, else it creeps closer.
            en.use_steering_length = d >= 0.75 * a;
            if en.use_steering_length {
                en.steering.manual(0.2 * v);
            } else {
                en.reverse = true;
                en.run = true;
                en.steering.manual(-0.2 * v);
            }
        } else {
            crate::sim::ai::objectives::face(world, e, body.world[0], tp[0]);
        }
        en.observe_timer -= STEP as f32;
        if en.observe_timer < 0.0 {
            super::give_up(world, e, en);
        }
    } else {
        en.run = d > 2.0 * a;
        en.margin = (en.margin - STEP as f32).max(0.0);
        follow(world, e, body, en, t, tp);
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
            wander(world, body, en);
            if body.hull.is_none() {
                en.avoid(world, body, AVOID_SLOW);
            }
        }
    }
}

fn steer_away(world: &mut World, body: &Body, en: &mut Enemy, from: Option<[f32; 2]>) {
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
    en.steering.manual(v);
    en.avoid(world, body, AVOID_SLOW);
}

/// The exit search and steering (`ai-core.md` §3.8); returns "passing".
fn exit_search(world: &mut World, body: &Body, en: &mut Enemy) -> bool {
    let b = super::attack::nav_body(body, en);
    crate::sim::ai::exit::step(world, &b, &mut en.steering, &mut en.escape, &en.visible)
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
            .enumerate()
            .filter(|(_, l)| {
                !l.severed && l.limb_type == abyssal_content::characters::LimbType::Head
            })
            .map(|(i, l)| {
                let at = crate::sim::characters::drag::mouth_position(solver, rd, i);
                let p = spaces.to_world(at, rd.sub);
                let ext = crate::sim::weapons::attack::shape_extent(l.width, l.height, l.radius);
                (p, ext, i)
            })
            .min_by(|a, b| dist(a.0, tp).total_cmp(&dist(b.0, tp)))
    });
    let Some((mouth_pos, mouth_ext, mouth_limb)) = mouth else {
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
            let to = [tp[0] - mouth_pos[0], tp[1] - mouth_pos[1]];
            super::eating::gnaw(world, e, en, t, mouth_limb, to);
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
