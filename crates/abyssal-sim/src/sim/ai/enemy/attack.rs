// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Attacking: target position, valid attacks, attack-limb choice,
//! cooldown and after-attack behaviour, approach, execution, and the limb
//! attack itself (timer, hit detection, forces, cooldown draws).
//!
//! Rules: docs/specs/ai-enemy.md §8 (the AI side), §9 (the limb attack),
//! §8.11 (breaking doors on the path).
//!
//! Circling is [`super::circle`], held weapons are [`super::weapon`].
//! Not implemented: network events (§19).

use abyssal_content::characters::ai::{AfterAttack, AiState, AttackContext, HitDetection};
use abyssal_content::characters::{CanEnterSubmarine, LimbType};
use abyssal_content::talents::stats::StatType;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::perception::{Kind, character_behind, hull_of, kind_of, sub_of, world_pos};
use super::walls::{cast, limb_world};
use super::{Enemy, EnemyEvent, EnemyEvents, dist, host_m};
use crate::sim::ai::body::{Body, origin};
use crate::sim::ai::hulls::friendly;
use crate::sim::characters::{Character, Ragdoll, blink};
use crate::sim::doors::DoorState;
use crate::sim::interaction::reach::Spaces;
use crate::sim::walls::WallState;
use crate::sim::weapons::attack::{self as hits, Hit, capped_impulse};
use crate::sim::{ItemRef, Physics, STEP};

// Matches original behaviour: constants of ai-enemy.md §20.
const RESELECT: f32 = 3.0;
const REACH_TIMEOUT: f32 = 10.0;
const ROOT_MOTION_DY: f32 = 50.0;
const IN_RANGE_PREFERENCE: f32 = 10.0;
const MIN_MAX_DISTANCE: f32 = 1000.0;
const AVOID_FAST: f32 = 15.0;
const AVOID_ATTACK: f32 = 30.0;
/// Closer than this (px) the approach looks for a wall or door ahead.
const BLOCK_CHECK: f32 = 2000.0;
/// Too close for a ranged attacker that keeps its distance (px).
const RANGED_TOO_CLOSE: f32 = 250.0;
/// Extra cost per outside node for a monster inside a player's submarine.
const STAY_INSIDE: f32 = 50.0;

/// The creature's attack contexts (§8.2.1).
pub fn context_fits(c: AttackContext, in_water: bool, inside: bool) -> bool {
    match c {
        AttackContext::Any | AttackContext::NotDefined => true,
        AttackContext::Water => in_water,
        AttackContext::Ground => !in_water,
        AttackContext::Inside => inside,
        AttackContext::Outside => !inside,
    }
}

/// The attack position of the selected target (§8.1 steps 2–3).
fn attack_position(world: &World, en: &Enemy, t: Entity) -> Option<[f32; 2]> {
    if let Some(wt) = en.wall_target {
        let w = world.get::<WallState>(wt.wall)?;
        let o = origin(world, Some(w.sub));
        return Some([wt.point[0] + o[0], wt.point[1] + o[1]]);
    }
    world_pos(world, t)
}

/// Validity of a limb attack against `t` (§8.2).
pub fn valid(
    world: &World,
    e: Entity,
    body: &Body,
    en: &Enemy,
    li: usize,
    t: Entity,
    attack_pos: [f32; 2],
) -> bool {
    let Some(la) = en.limbs.get(li) else {
        return false;
    };
    if la.cooldown > 0.0 {
        return false;
    }
    if !context_fits(la.ai.context, body.in_water, body.hull.is_some()) {
        return false;
    }
    let Some(kind) = kind_of(world, t) else {
        return false;
    };
    let tt = la.ai.target_type;
    let accepts = tt.any
        || match kind {
            Kind::Character => tt.character,
            Kind::Wall | Kind::Hull => tt.structure,
            Kind::Item => tt.structure || tt.item,
        };
    if !accepts {
        return false;
    }
    let d = &la.attack.def;
    match kind {
        Kind::Item if !la.ai.ranged && d.item_damage <= 0.0 => return false,
        Kind::Wall if !la.ai.ranged && d.structure_damage <= 0.0 => return false,
        _ => {}
    }
    let only_self = kind != Kind::Character;
    if !super::perception::attack_conditionals_pass(world, &la.ai.conditionals, e, t, only_self) {
        return false;
    }
    if la.ai.ranged {
        let Some(aim) = pointing(world, e, la.limb, attack_pos) else {
            return false;
        };
        if (la.ai.min_range > 0.0 && aim.distance < la.ai.min_range)
            || aim.angle > la.ai.required_angle.to_radians()
        {
            return false;
        }
    }
    if la.ai.root_motion() {
        let other_hull = hull_of(world, t) != body.hull;
        match kind {
            Kind::Character => {
                let down = world
                    .get::<Character>(t)
                    .is_some_and(|c| c.ragdolled || c.stun > 0.0 || !c.alive || c.incapacitated);
                if other_hull || down {
                    return false;
                }
            }
            Kind::Item if other_hull => return false,
            _ => {}
        }
        if (attack_pos[1] - body.world[1]).abs() > ROOT_MOTION_DY {
            return false;
        }
    }
    true
}

/// Where a limb points relative to a target (§8.10).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pointing {
    /// Angle between the limb's front and the target (rad).
    pub angle: f32,
    /// Distance from the limb (px).
    pub distance: f32,
}

/// The front direction of a limb: its rotation corrected by the sprite's
/// orientation and the facing (rad).
pub(super) fn front_angle(rd: &Ragdoll, limb: usize, rotation: f32) -> Option<f32> {
    let l = rd.limbs.get(limb)?;
    let turned = if l.dir < 0.0 {
        rotation - std::f32::consts::PI
    } else {
        rotation
    };
    Some(turned - front_offset(rd, limb) * rd.dir)
}

/// Sprite orientation − 90° (rad): the limb's own, else the ragdoll's.
fn front_offset(rd: &Ragdoll, limb: usize) -> f32 {
    let own = rd
        .limbs
        .get(limb)
        .and_then(|l| rd.params.limbs.iter().find(|p| p.id as usize == l.id))
        .and_then(|p| p.element.attr("spriteorientation"))
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite());
    own.unwrap_or(rd.params.spritesheet_orientation)
        .to_radians()
        - std::f32::consts::FRAC_PI_2
}

/// The angle and distance from limb `limb` to a world point.
pub fn pointing(world: &World, e: Entity, limb: usize, to: [f32; 2]) -> Option<Pointing> {
    let rd = world.get::<Ragdoll>(e)?;
    let at = limb_world(world, e, limb)?;
    let rotation = world
        .resource::<Physics>()
        .0
        .solver()
        .body(rd.limbs.get(limb)?.body)?
        .angle();
    let front = front_angle(rd, limb, rotation)?;
    let d = [to[0] - at[0], to[1] - at[1]];
    let distance = d[0].hypot(d[1]);
    let cos = if distance > 0.0 {
        (front.cos() * d[0] + front.sin() * d[1]) / distance
    } else {
        1.0
    };
    Some(Pointing {
        angle: cos.clamp(-1.0, 1.0).acos(),
        distance,
    })
}

/// A limb points along `dir` (a unit vector): cosine above `margin`.
pub(super) fn faces(world: &World, e: Entity, limb: usize, dir: Vec2, margin: f32) -> bool {
    let angle = world.get::<Ragdoll>(e).and_then(|rd| {
        let solver = world.resource::<Physics>().0.solver();
        let body = solver.body(rd.limbs.get(limb)?.body)?;
        front_angle(rd, limb, body.angle())
    });
    angle.is_some_and(|a| a.cos() * dir.x + a.sin() * dir.y > margin)
}

/// The limb the approach steers by: a biting limb in range, else the head.
fn steering_limb(world: &World, e: Entity, en: &Enemy, can_attack: bool) -> Option<usize> {
    if let Some(l) = en.limb().filter(|l| can_attack && !l.ai.ranged) {
        return Some(l.limb);
    }
    let rd = world.get::<Ragdoll>(e)?;
    rd.limb_of_type(LimbType::Head)
        .or_else(|| rd.limb_of_type(LimbType::Torso))
}

/// The limbs a ranged attack aims with (§8.10).
fn aiming_limbs(rd: &Ragdoll, la: &super::LimbAttack) -> Vec<usize> {
    let list = &la.ai.aim_with_limbs;
    if list.is_empty() || list.as_slice() == [-1] {
        return vec![la.limb];
    }
    list.iter()
        .filter_map(|&i| usize::try_from(i).ok())
        .filter(|&i| i < rd.limbs.len())
        .collect()
}

/// Aims a ranged attack (§8.10): the aim input, and the aiming limbs turn
/// toward the target.
pub(super) fn aim_ranged(world: &mut World, e: Entity, la: &super::LimbAttack, target: [f32; 2]) {
    if let Some(mut st) = world.get_mut::<crate::sim::interaction::Interactor>(e) {
        st.input.aim.held = true;
    }
    if la.ai.aim_rotation_torque <= 0.0 {
        return;
    }
    let mut turns = Vec::new();
    if let Some(rd) = world.get::<Ragdoll>(e) {
        for i in aiming_limbs(rd, la) {
            let Some(p) = limb_world(world, e, i) else {
                continue;
            };
            let l = &rd.limbs[i];
            let mut angle = (target[1] - p[1]).atan2(target[0] - p[0]);
            if l.dir < 0.0 {
                angle -= std::f32::consts::PI;
            }
            turns.push((l.body, angle + front_offset(rd, i) * l.dir));
        }
    }
    let solver = world.resource_mut::<Physics>().into_inner().0.solver_mut();
    for (body, angle) in turns {
        crate::sim::characters::anim::rotate(solver, body, angle, la.ai.aim_rotation_torque, true);
    }
}

/// A living friend stands between the limb and the target (§8.7).
fn friend_in_line(world: &World, e: Entity, limb: usize, body: &Body, to: [f32; 2]) -> bool {
    let Some(from) = limb_world(world, e, limb) else {
        return false;
    };
    crate::sim::ai::rays::characters_between(world, from, to, body.sub)
        .into_iter()
        .any(|c| {
            c != e && world.get::<Character>(c).is_some_and(|c| c.alive) && friendly(world, e, c)
        })
}

/// Choice of the attack limb (§8.3); `ignore` = a limb to skip.
pub fn choose_limb(
    world: &mut World,
    e: Entity,
    body: &Body,
    en: &Enemy,
    t: Entity,
    attack_pos: [f32; 2],
    ignore: Option<usize>,
) -> Option<usize> {
    let severed: Vec<bool> = world
        .get::<Ragdoll>(e)
        .map(|rd| {
            en.limbs
                .iter()
                .map(|l| rd.limbs.get(l.limb).is_none_or(|x| x.severed))
                .collect()
        })
        .unwrap_or_default();
    let candidates: Vec<usize> = (0..en.limbs.len())
        .filter(|&i| Some(i) != ignore && !severed.get(i).copied().unwrap_or(true))
        .filter(|&i| valid(world, e, body, en, i, t, attack_pos))
        .collect();
    if en.params.random_attack {
        let weights: Vec<f32> = candidates
            .iter()
            .map(|&i| en.limbs[i].ai.priority)
            .collect();
        let mut rng = world.resource_mut::<crate::sim::Unsynced>();
        return abyssal_core::random::weighted_index(&mut rng.0, &weights).map(|k| candidates[k]);
    }
    let simple = world.get::<Ragdoll>(e).is_some_and(|r| r.simple_physics);
    let mut best: Option<(usize, f32)> = None;
    for i in candidates {
        let la = &en.limbs[i];
        let b = 1.0 + la.ai.priority;
        let score = if simple {
            b
        } else {
            let p = limb_world(world, e, la.limb).unwrap_or(body.world);
            limb_score(la, p, attack_pos, body.in_water, b)
        };
        if best.is_none_or(|(_, s)| score > s) {
            best = Some((i, score));
        }
    }
    best.map(|(i, _)| i)
}

/// The score of one limb (§8.3).
pub fn limb_score(
    la: &super::LimbAttack,
    limb: [f32; 2],
    attack_pos: [f32; 2],
    in_water: bool,
    b: f32,
) -> f32 {
    let d = dist(limb, attack_pos);
    let range = la.ai.range;
    let m = (range * 3.0).max(MIN_MAX_DISTANCE);
    if d > m {
        return 0.0;
    }
    if la.ai.ranged {
        let min = la.ai.min_preferred_range;
        let factor = if la.ai.priority_ignores_distance {
            f32::from(u8::from(d <= range && d > min))
        } else if d < min {
            let t = d / min;
            0.01 + 0.99 * t * t
        } else {
            1.0 - ((d - min) / (m - min)).clamp(0.0, 1.0)
        };
        return b * factor;
    }
    if d <= range {
        if !in_water && (attack_pos[1] - limb[1]).abs() > la.ai.damage_range {
            return 0.0;
        }
        return b * IN_RANGE_PREFERENCE;
    }
    if la.ai.priority_ignores_distance {
        b
    } else {
        b * (1.0 - (d - range) / (m - range))
    }
}

/// Sets the attack limb (§8.4).
pub fn set_limb(world: &mut World, e: Entity, en: &mut Enemy, li: Option<usize>) {
    let same = li == en.attack_limb;
    if !same || li.is_some_and(|i| en.limbs[i].cooldown <= 0.0) {
        if !same {
            crate::sim::characters::drag::release(world, e);
            en.prev_limb = en.attack_limb;
        }
        en.fallback = None;
    }
    en.attack_limb = li;
    en.reverse = li.is_some_and(|i| en.limbs[i].ai.reverse);
}

/// The target limb of a character target (§8.8).
pub fn target_limb(world: &World, e: Entity, en: &Enemy, t: Entity) -> Option<usize> {
    let la = en.limb()?;
    let from = limb_world(world, e, la.limb)?;
    let rd = world.get::<Ragdoll>(t)?;
    let solver = world.resource::<Physics>().0.solver();
    let spaces = Spaces::capture(world);
    let wanted = la.ai.target_limb_type;
    let any_of_type = wanted != LimbType::None && rd.limbs.iter().any(|l| l.limb_type == wanted);
    let mut best: Option<(usize, f32)> = None;
    for (i, l) in rd.limbs.iter().enumerate() {
        if l.severed || l.hidden || (any_of_type && l.limb_type != wanted) {
            continue;
        }
        let Some(b) = solver.body(l.body) else {
            continue;
        };
        let p = spaces.to_world(b.position(), rd.sub);
        let pri = rd
            .params
            .limbs
            .iter()
            .find(|p| p.id as usize == l.id)
            .and_then(|p| p.element.attr("attackpriority"))
            .and_then(|v| v.trim().parse::<f32>().ok())
            .unwrap_or(1.0)
            .max(0.1);
        let v = ((p[0] - from[0]).powi(2) + (p[1] - from[1]).powi(2)) / pri;
        if best.is_none_or(|(_, b)| v < b) {
            best = Some((i, v));
        }
    }
    best.map(|(i, _)| i)
}

/// The fall-back / follow-through steering (§8.6), round obstacles in
/// water unless it backs off or `avoid` is off.
pub fn fall_back(
    world: &mut World,
    body: &Body,
    en: &mut Enemy,
    attack_pos: [f32; 2],
    follow: bool,
    avoid: bool,
) {
    let fb = *en.fallback.get_or_insert_with(|| {
        Vec2::new(
            (attack_pos[0] - body.world[0]) * 0.01,
            (attack_pos[1] - body.world[1]) * 0.01,
        )
    });
    let mut v = if follow { fb } else { -fb };
    if v.length_squared() <= 0.0 || !v.is_valid() {
        v = Vec2::new(0.0, 1.0);
    } else {
        v.normalize();
    }
    en.steering.manual(v);
    if body.in_water && !en.reverse && avoid {
        en.avoid(world, body, AVOID_FAST);
    }
}

/// "Just changed" (§8.5): the value before the last assignment exists and
/// is neither the current target nor an item/owner relation of it.
fn target_changed(world: &World, en: &Enemy) -> bool {
    let (Some(p), Some(s)) = (en.previous, en.selected) else {
        return en.previous.is_some();
    };
    if p == s {
        return false;
    }
    character_behind(world, p) != Some(s) && character_behind(world, s) != Some(p)
}

enum Fallback {
    Stop,
    FallBack,
    FollowThrough,
    Idle,
}

fn run_fallback(
    world: &mut World,
    e: Entity,
    body: &mut Body,
    en: &mut Enemy,
    f: Fallback,
    pos: [f32; 2],
) {
    match f {
        Fallback::Stop => en.steering.reset(),
        Fallback::FallBack => fall_back(world, body, en, pos, false, true),
        Fallback::FollowThrough => fall_back(world, body, en, pos, true, true),
        Fallback::Idle => super::states::idle(world, e, body, en, false),
    }
}

/// The attack update (§8). Runs for Attack and for the aggressive states
/// within attack range.
pub fn update_attack(world: &mut World, e: Entity, body: &mut Body, en: &mut Enemy) {
    let dt = STEP as f32;
    // §8.1.
    let Some(mut t) = en.selected else {
        super::set_state(world, e, en, AiState::Idle);
        return;
    };
    if kind_of(world, t).is_none() || en.entry.is_none() {
        super::set_state(world, e, en, AiState::Idle);
        super::set_target(world, e, en, None);
        return;
    }
    if kind_of(world, t) == Some(Kind::Item)
        && let Some(owner) = character_behind(world, t)
    {
        if friendly(world, e, owner) {
            super::set_target(world, e, en, None);
            super::set_state(world, e, en, AiState::Idle);
            return;
        }
        super::set_target(world, e, en, Some(owner));
        t = owner;
    }
    let Some(mut attack_pos) = attack_position(world, en, t) else {
        return;
    };
    let ragdoll = world
        .get::<Ragdoll>(e)
        .map_or(CanEnterSubmarine::False, |r| r.can_enter());
    // §8.1 step 4 reads the ragdoll's value (a latched crawler still aims
    // at the selected wall's centre, §21.1).
    if ragdoll == CanEnterSubmarine::True {
        if super::walls::try_steer_through_gaps(world, e, body, en) {
            return;
        }
    } else if en.wall_target.is_none()
        && let Some(w) = world.get::<WallState>(t)
    {
        match (0..w.sections.len()).find(|&k| !w.is_hole(k)) {
            Some(k) => {
                let p = w.geometry.section_position(&w.sections[k].rect);
                let o = origin(world, Some(w.sub));
                attack_pos = [p[0] + o[0], p[1] + o[1]];
            }
            None => {
                super::give_up(world, e, en);
                return;
            }
        }
    }
    // §8.5: cooldown and after-attack behaviour.
    let cooling = |i: Option<usize>| i.is_some_and(|i| en.limbs[i].cooling());
    let mut can_attack = !body.climbing;
    let mut pursue_now = false;
    let running = cooling(en.attack_limb) || cooling(en.prev_limb);
    if running && (en.prev_limb.is_none() || en.attack_limb.is_none() || cooling(en.attack_limb)) {
        let li = en.attack_limb.or(en.prev_limb).unwrap_or(0);
        let la = en.limbs[li].clone();
        if la.cooldown >= la.ai.cooldown + la.random_part - la.ai.after_attack_delay {
            return;
        }
        en.after_timer += dt;
        let behaviour = if la.ai.after_attack_secondary_delay > 0.0
            && en.after_timer > la.ai.after_attack_secondary_delay
        {
            la.ai.after_attack_secondary
        } else {
            la.ai.after_attack
        };
        if behaviour != AfterAttack::Eat {
            crate::sim::characters::drag::release(world, e);
        }
        let until = |world: &mut World, en: &mut Enemy| -> Option<usize> {
            if la.secondary > 0.0 || la.ai.secondary_cooldown <= 0.0 || target_changed(world, en) {
                return None;
            }
            choose_limb(world, e, body, en, t, attack_pos, Some(li))
        };
        match behaviour {
            AfterAttack::Wait => {
                en.steering.reset();
                return;
            }
            AfterAttack::Eat => {
                let severed = world
                    .get::<Ragdoll>(e)
                    .is_some_and(|rd| rd.limbs.get(la.limb).is_none_or(|l| l.severed));
                if severed {
                    crate::sim::characters::drag::release(world, e);
                    super::set_state(world, e, en, AiState::Idle);
                } else {
                    super::states::eat(world, e, body, en);
                }
                return;
            }
            AfterAttack::Pursue | AfterAttack::PursueIfCanAttack => {
                let pursue = behaviour == AfterAttack::Pursue;
                if la.ai.secondary_cooldown <= 0.0 {
                    if pursue {
                        can_attack = false;
                        pursue_now = true;
                    } else {
                        fall_back(world, body, en, attack_pos, true, true);
                        return;
                    }
                } else if la.secondary <= 0.0 {
                    if target_changed(world, en) {
                        if pursue {
                            en.attack_limb = None;
                            can_attack = false;
                        } else {
                            fall_back(world, body, en, attack_pos, true, true);
                            return;
                        }
                    } else {
                        match choose_limb(world, e, body, en, t, attack_pos, Some(li)) {
                            Some(o) => set_limb(world, e, en, Some(o)),
                            None if pursue => {
                                can_attack = false;
                                pursue_now = true;
                            }
                            None => {
                                fall_back(world, body, en, attack_pos, true, true);
                                return;
                            }
                        }
                    }
                } else {
                    can_attack = false;
                }
            }
            AfterAttack::WaitUntilCanAttack
            | AfterAttack::FallBackUntilCanAttack
            | AfterAttack::FollowThroughUntilCanAttack
            | AfterAttack::ReverseUntilCanAttack
            | AfterAttack::IdleUntilCanAttack => {
                let f = match behaviour {
                    AfterAttack::WaitUntilCanAttack => Fallback::Stop,
                    AfterAttack::FollowThroughUntilCanAttack => Fallback::FollowThrough,
                    AfterAttack::IdleUntilCanAttack => Fallback::Idle,
                    _ => Fallback::FallBack,
                };
                if behaviour == AfterAttack::ReverseUntilCanAttack {
                    en.reverse = true;
                }
                match until(world, en) {
                    Some(o) => set_limb(world, e, en, Some(o)),
                    None => {
                        run_fallback(world, e, body, en, f, attack_pos);
                        return;
                    }
                }
            }
            AfterAttack::FollowThrough | AfterAttack::FollowThroughWithoutObstacleAvoidance => {
                let avoid = behaviour == AfterAttack::FollowThrough;
                fall_back(world, body, en, attack_pos, true, avoid);
                return;
            }
            AfterAttack::FallBack | AfterAttack::Reverse => {
                if behaviour == AfterAttack::Reverse {
                    en.reverse = true;
                }
                fall_back(world, body, en, attack_pos, false, true);
                return;
            }
        }
    } else if !running {
        en.fallback = None;
    }
    // §8.7: the attack limb.
    if can_attack {
        let severed = en.limb().is_some_and(|la| {
            world
                .get::<Ragdoll>(e)
                .is_some_and(|rd| rd.limbs.get(la.limb).is_none_or(|l| l.severed))
        });
        if severed {
            en.attack_limb = None;
        }
        en.reselect_timer -= dt;
        let attacking = en.limbs.iter().any(|l| l.running);
        let reselect = en.attack_limb.is_none()
            || (en.reselect_timer <= 0.0 && !attacking && !running)
            || en.attack_limb.is_some_and(|li| {
                !valid(world, e, body, en, li, t, attack_pos) && !en.limbs[li].running
            });
        if reselect {
            let li = choose_limb(world, e, body, en, t, attack_pos, None);
            set_limb(world, e, en, li);
            en.reselect_timer = RESELECT * super::rand(world, 0.9, 1.1);
        }
        can_attack = en.limb().is_some_and(|l| l.cooldown <= 0.0);
    }
    let simple = world.get::<Ragdoll>(e).is_some_and(|r| r.simple_physics);
    if !simple && blocked_ahead(world, body, en, t, attack_pos) {
        super::give_up(world, e, en);
        return;
    }
    let kind = kind_of(world, t);
    let mut target_limb_index = None;
    if !simple && en.wall_target.is_none() && kind == Some(Kind::Character) && en.limb().is_some() {
        match target_limb(world, e, en, t) {
            Some(l) => {
                target_limb_index = Some(l);
                if let Some(p) = limb_world(world, t, l) {
                    attack_pos = p;
                }
            }
            None => {
                super::give_up(world, e, en);
                return;
            }
        }
    }
    // Distance.
    let mut distance = 0.0;
    if let Some(la) = en.limb().filter(|l| l.cooldown <= 0.0) {
        let from = if simple {
            body.world
        } else {
            limb_world(world, e, la.limb).unwrap_or(body.world)
        };
        let lead = lead(world, body, en, t, la, from, attack_pos);
        distance = dist(from, [attack_pos[0] + lead[0], attack_pos[1] + lead[1]]);
        let range = la.ai.range;
        can_attack = can_attack && distance < range;
        if can_attack && !body.in_water {
            let facing = (attack_pos[0] - body.world[0]).signum();
            let walks = world.get::<Ragdoll>(e).is_some_and(|r| r.params.can_walk);
            if walks && facing != 0.0 && facing != body.dir {
                can_attack = false;
            }
        }
        let la = la.clone();
        if can_attack {
            en.reach_timer = 0.0;
            if en.params.aggressive_boarding
                && world
                    .get::<DoorState>(t)
                    .is_some_and(|d| d.open || d.broken)
            {
                can_attack = false;
            }
        }
        // Reach timeout (Straight pattern).
        let straight = en.current().is_none_or(|c| {
            c.attack_pattern == abyssal_content::characters::ai::AttackPattern::Straight
        });
        if straight && !can_attack && distance < 5.0 * range {
            let own = body.velocity.length_squared();
            let tv = target_velocity(world, t).length_squared();
            if own < 0.1 || own > tv {
                en.reach_timer += dt;
                if en.reach_timer > REACH_TIMEOUT {
                    en.reach_timer = 0.0;
                    super::give_up(world, e, en);
                    return;
                }
            }
        }
        // Crouch to reach somebody lower in the same room (§8.7).
        if body.humanoid && distance < 2.0 * range && kind == Some(Kind::Character) {
            let dx = (attack_pos[0] - from[0]).abs();
            let dy = attack_pos[1] - from[1];
            if body.hull.is_some()
                && hull_of(world, t) == body.hull
                && dy < -range / 2.0
                && dx <= range
                && let Some(mut rd) = world.get_mut::<Ragdoll>(e)
            {
                rd.anim.crouching = true;
            }
        }
        if can_attack && la.ai.ranged {
            can_attack = pointing(world, e, la.limb, attack_pos)
                .is_some_and(|p| p.angle < la.ai.required_angle.to_radians())
                && !(la.ai.avoid_friendly_fire
                    && friend_in_line(
                        world,
                        e,
                        la.limb,
                        body,
                        world_pos(world, t).unwrap_or(attack_pos),
                    ));
        } else if can_attack
            // Melee inside against a character: a wall in between blocks.
            && body.hull.is_some()
            && kind == Some(Kind::Character)
            && en.wall_target.is_none()
            && cast(world, body.world, attack_pos, body.sub, false).is_some()
        {
            can_attack = false;
        }
    }
    // Steering.
    can_attack = steer(
        world, e, body, en, t, attack_pos, distance, can_attack, pursue_now,
    );
    if en.selected != Some(t) || en.state == AiState::Idle {
        return;
    }
    if let Some(la) = en.limb().filter(|l| l.ai.ranged).cloned() {
        aim_ranged(world, e, &la, attack_pos);
    }
    if can_attack {
        execute(
            world,
            e,
            body,
            en,
            t,
            target_limb_index,
            attack_pos,
            distance,
        );
    } else if let Some(li) = en.attack_limb
        && en.limbs[li].running
    {
        en.limbs[li].running = false;
        en.limbs[li].timer = 0.0;
    }
}

/// The margin for a target that swims away (§8.7), px: the attack takes
/// some time to land.
fn lead(
    world: &World,
    body: &Body,
    en: &Enemy,
    t: Entity,
    la: &super::LimbAttack,
    from: [f32; 2],
    to: [f32; 2],
) -> [f32; 2] {
    let spare = la.ai.range - la.ai.damage_range;
    if body.sub.is_some() || spare <= 0.0 || dist(from, to) <= la.ai.damage_range {
        return [0.0; 2];
    }
    let v = match en.wall_target.and_then(|w| world.get::<WallState>(w.wall)) {
        Some(w) => world.resource::<Physics>().0.submarine_velocity(w.sub),
        None => target_velocity(world, t),
    };
    let speeds = v.length() * body.velocity.length();
    let dot = (v.x * body.velocity.x + v.y * body.velocity.y) / speeds;
    if speeds <= 0.0 || !dot.is_finite() || dot <= 0.0 {
        return [0.0; 2];
    }
    // Matches original behaviour: the velocity in m/s times pixels.
    let k = spare * la.ai.duration * dot;
    [v.x * k, v.y * k]
}

/// A monster outside that can break neither walls nor doors, close to a
/// target inside, runs into one of them (§8.7).
fn blocked_ahead(world: &World, body: &Body, en: &Enemy, t: Entity, attack_pos: [f32; 2]) -> bool {
    let breaks_walls = en.caps.walls && en.params.target_outer_walls;
    if en.params.can_open_doors
        || body.sub.is_some()
        || en.wall_target.is_some()
        || (breaks_walls && en.caps.doors)
        || dist(body.world, attack_pos) >= BLOCK_CHECK
    {
        return false;
    }
    let (Some(sub), Some(tp)) = (sub_of(world, t), world_pos(world, t)) else {
        return false;
    };
    let mut d = Vec2::new(
        (tp[0] - body.world[0]) * 0.01,
        (tp[1] - body.world[1]) * 0.01,
    );
    let reach = 2.0 * body.front();
    if d.length() > reach {
        d.normalize();
        d = reach * d;
    }
    let from = Spaces::capture(world).to_solver(body.world, Some(sub));
    let Some(hit) = crate::sim::ai::rays::visibility(world, from, from + d, false) else {
        return false;
    };
    if super::walls::wall_of_body(world, hit.body).is_some() {
        return !breaks_walls;
    }
    !en.caps.doors && crate::sim::ai::rays::is_door(world, hit.body)
}

fn target_velocity(world: &World, t: Entity) -> Vec2 {
    if let Some(rd) = world.get::<Ragdoll>(t) {
        let solver = world.resource::<Physics>().0.solver();
        return rd.collider().map_or(Vec2::ZERO, |c| {
            crate::sim::characters::ragdoll::velocity(solver, c.body)
        });
    }
    sub_of(world, t).map_or(Vec2::ZERO, |s| {
        world.resource::<Physics>().0.submarine_velocity(s)
    })
}

/// The steering part of §8.7; returns whether the attack may strike.
#[allow(clippy::too_many_arguments)]
fn steer(
    world: &mut World,
    e: Entity,
    body: &mut Body,
    en: &mut Enemy,
    t: Entity,
    attack_pos: [f32; 2],
    distance: f32,
    mut can_attack: bool,
    pursue: bool,
) -> bool {
    let limb = en.limb().cloned();
    let steering_limb = steering_limb(world, e, en, can_attack);
    if limb.as_ref().is_some_and(|l| l.ai.retreat) {
        fall_back(world, body, en, attack_pos, false, true);
        return can_attack;
    }
    let range = limb.as_ref().map_or(f32::INFINITY, |l| l.ai.range);
    let ranged = limb.as_ref().is_some_and(|l| l.ai.ranged);
    if en.steering.indoor {
        if break_doors_on_path(world, e, body, en, t) {
            return false;
        }
        let margin = (range * 0.9).min(300.0);
        if en.through_gap {
            let host = host_m(world, body, body.world);
            let target = host_m(world, body, attack_pos);
            en.steering.seek_simple(host, target, 10.0);
            return can_attack;
        }
        if !can_attack || distance > margin {
            let walks = world.get::<Ragdoll>(e).is_some_and(|r| r.params.can_walk);
            let visible = hull_of(world, t).is_some_and(|h| en.visible.contains(&h));
            let straight = kind_of(world, t) == Some(Kind::Character)
                && body.hull.is_some()
                && !in_ruin(world, body)
                && (body.in_water || pursue || !walks)
                && visible
                && line_of_sight(world, body, en, attack_pos);
            let host = host_m(world, body, body.world);
            let target = host_m(world, body, attack_pos);
            if straight {
                let mut d = target - host;
                if d.length_squared() > 0.0 {
                    d.normalize();
                    en.steering.manual(d);
                }
            } else {
                path_seek(world, body, en, target, 2.0);
                if en.steering.dirty && en.steering.path.is_some() {
                    // Still planning: straight on; in an airlock without
                    // the speed it already has, or it drifts out again.
                    if beside_open_sea_door(world, body) {
                        en.steering.reset();
                    }
                    let mut d = target - host;
                    if d.length_squared() > 0.0 {
                        d.normalize();
                        en.steering.manual(d);
                    }
                } else if en.steering.path_unreachable() {
                    super::give_up(world, e, en);
                }
            }
        } else if ranged
            && let Some(at) = limb.as_ref().and_then(|l| limb_world(world, e, l.limb))
            && !(body.dir > 0.0 && attack_pos[0] > at[0] + margin
                || body.dir < 0.0 && attack_pos[0] < at[0] - margin)
        {
            // Too close to shoot.
            fall_back(world, body, en, attack_pos, false, true);
        } else {
            en.steering.reset();
        }
        return can_attack;
    }
    // Outdoor. The steering limb leads, not the collider: no overshooting.
    let mut steer_pos = attack_pos;
    let simple = world.get::<Ragdoll>(e).is_some_and(|r| r.simple_physics);
    if !simple && let Some(p) = steering_limb.and_then(|l| limb_world(world, e, l)) {
        steer_pos[0] += body.world[0] - p[0];
        steer_pos[1] += body.world[1] - p[1];
    }
    if let Some(entry) = en.current().cloned()
        && entry.attack_pattern == abyssal_content::characters::ai::AttackPattern::Sweep
        && entry.sweep_distance > 0.0
        && body.hull.is_none()
    {
        let amp = entry.sweep_strength
            * ((entry.sweep_distance - distance) / entry.sweep_distance).clamp(0.0, 1.0);
        if amp > 0.0 {
            en.sweep_time += STEP as f32 * entry.sweep_speed;
            // Matches original behaviour: the amplitude counts as radians.
            let a = en.sweep_time.sin() * amp;
            let d = [attack_pos[0] - body.world[0], attack_pos[1] - body.world[1]];
            let (s, c) = a.sin_cos();
            steer_pos = [
                body.world[0] + d[0] * c - d[1] * s,
                body.world[1] + d[0] * s + d[1] * c,
            ];
        } else {
            en.sweep_time = super::rand(world, -1000.0, 1000.0) * entry.sweep_speed;
        }
    }
    let host = host_m(world, body, body.world);
    let mut target = host_m(world, body, steer_pos);
    if body.hull.is_none()
        && en.current().is_some_and(|c| {
            c.attack_pattern == abyssal_content::characters::ai::AttackPattern::Circle
        })
    {
        let plan = super::circle::update(
            world,
            e,
            body,
            en,
            t,
            steering_limb,
            attack_pos,
            distance,
            can_attack,
        );
        can_attack = plan.can_attack;
        if plan.steered {
            return can_attack;
        }
        target = plan.steer.unwrap_or(target);
    }
    let straight = en.current().is_none_or(|c| {
        c.attack_pattern == abyssal_content::characters::ai::AttackPattern::Straight
    });
    if let Some(la) = limb.as_ref().filter(|l| l.ai.ranged && straight) {
        let holds = matches!(
            la.ai.after_attack,
            AfterAttack::FallBack
                | AfterAttack::FallBackUntilCanAttack
                | AfterAttack::IdleUntilCanAttack
                | AfterAttack::Wait
                | AfterAttack::WaitUntilCanAttack
        );
        let outside = body.hull.is_none();
        if holds && can_attack && distance < (0.25 * range).min(RANGED_TOO_CLOSE) {
            en.reverse = true;
            fall_back(world, body, en, attack_pos, false, true);
        } else if !holds || (!can_attack && outside) || distance > 0.9 * range {
            en.steering.seek_simple(host, target, 10.0);
        } else {
            // In range: hold the position and face the target.
            en.steering.reset();
            if let Some(p) = world_pos(world, t) {
                crate::sim::ai::objectives::face(world, e, body.world[0], p[0]);
            }
        }
    } else if !can_attack || distance > (0.9 * range).min(100.0) {
        en.steering.seek_simple(host, target, 10.0);
    }
    if body.hull.is_none() {
        // Not the wall behind the target.
        let diver = kind_of(world, t) == Some(Kind::Character) && sub_of(world, t).is_none();
        let far = distance == 0.0 || distance > en.sizes.look_ahead * 100.0;
        if diver || far || ranged {
            let look = (distance * 0.01).min(en.sizes.look_ahead);
            crate::sim::ai::rays::avoid(world, body, &mut en.steering, look, AVOID_ATTACK);
        }
    }
    can_attack
}

fn in_ruin(world: &World, body: &Body) -> bool {
    body.sub.is_some_and(|s| {
        world
            .get_resource::<super::SubInfo>()
            .and_then(|i| i.subs.get(s))
            .is_some_and(|f| f.ruin)
    })
}

/// The creature's hull has a fully open door to the outside.
fn beside_open_sea_door(world: &World, body: &Body) -> bool {
    use crate::sim::water::{GapState, HullState};
    let Some(h) = body.hull.and_then(|h| world.get::<HullState>(h)) else {
        return false;
    };
    let doors: Vec<Entity> = h
        .gaps
        .iter()
        .copied()
        .filter(|&g| {
            world
                .get::<GapState>(g)
                .is_some_and(|s| !s.is_room_to_room() && s.open >= 1.0)
        })
        .collect();
    !doors.is_empty()
        && world
            .resource::<crate::sim::EntityOrder>()
            .items
            .iter()
            .any(|&i| {
                world
                    .get::<DoorState>(i)
                    .and_then(|d| d.gap)
                    .is_some_and(|g| doors.contains(&g))
            })
}

/// The 0.2 s cached line of sight (§5.4).
pub(super) fn line_of_sight(world: &World, body: &Body, en: &mut Enemy, to: [f32; 2]) -> bool {
    if en.los.0 > 0.0 {
        en.los.0 -= STEP as f32;
        return en.los.1;
    }
    let v = cast(world, body.world, to, body.sub, false).is_none();
    en.los = (0.2, v);
    v
}

/// The creature's body with its own door rules (`ai-pathfinding.md` §7.3).
pub fn nav_body(body: &Body, en: &Enemy) -> Body {
    let mut b = body.clone();
    b.break_doors = en.caps.doors;
    b.can_interact &= en.params.can_open_doors;
    b.humanoid_ai = false;
    b
}

/// Indoor path seek with the creature's own door rules.
pub fn path_seek(world: &mut World, body: &Body, en: &mut Enemy, target: Vec2, weight: f32) {
    let Some(graph) = world
        .get_resource::<crate::sim::ai::WaypointGraph>()
        .map(|g| g.0.clone())
    else {
        return;
    };
    let b = nav_body(body, en);
    // Start on the creature's side of the hull (`ai-pathfinding.md` §7.4).
    let passing = body.sub.is_some() && body.hull.is_none();
    let inside = body.hull.is_some();
    let start = move |n: &crate::sim::ai::pathfinder::Node| passing || n.hull.is_some() == inside;
    let in_player_sub = body.hull.is_some()
        && body.sub.is_some_and(|s| {
            world
                .get_resource::<super::SubInfo>()
                .and_then(|i| i.subs.get(s))
                .is_some_and(|f| f.player)
        });
    let opts = crate::sim::ai::nav::SeekOptions {
        check_visibility: true,
        start: Some(&start),
        outside_penalty: if in_player_sub { STAY_INSIDE } else { 0.0 },
        ..Default::default()
    };
    let visible = en.visible.clone();
    let mut nav = crate::sim::ai::nav::Nav {
        world,
        body: &b,
        steering: &mut en.steering,
        graph: &graph,
        visible: &visible,
        priority: en.path_priority,
    };
    nav.seek(target, weight, &opts);
}

/// Breaking doors on the path (§8.11).
pub fn break_doors_on_path(
    world: &mut World,
    e: Entity,
    body: &Body,
    en: &mut Enemy,
    t: Entity,
) -> bool {
    if !en.caps.doors || !en.steering.has_valid_path(true, true) {
        return false;
    }
    if hull_of(world, t).is_some() && hull_of(world, t) == body.hull {
        return false;
    }
    let Some(graph) = world
        .get_resource::<crate::sim::ai::WaypointGraph>()
        .map(|g| g.0.clone())
    else {
        return false;
    };
    let Some(path) = en.steering.path.clone() else {
        return false;
    };
    // A fence at the node comes before any door.
    let here = path.current().and_then(|n| graph.nodes.get(n));
    let fence = here.and_then(|n| crate::sim::misc_items::fence::in_the_way(world, n.id));
    if let Some(fence) = fence.filter(|f| en.selected != Some(*f)) {
        let priority = en.memory_of(t).map(|m| m.priority);
        super::select_target(world, e, en, fence, priority);
        super::set_state(world, e, en, AiState::Attack);
        en.attack_limb = None;
        return true;
    }
    let nodes = [path.current(), path.next()];
    for n in nodes.into_iter().flatten() {
        let Some(door) = graph.nodes.get(n).and_then(|n| n.door) else {
            continue;
        };
        let Some(d) = world.get::<DoorState>(door) else {
            continue;
        };
        if d.open || d.broken {
            continue;
        }
        // Only the first door of the two counts; one the creature may open
        // in a sub of its own team stays whole.
        let own = body.sub.is_some_and(|s| {
            crate::sim::ai::conduct::sub_team(world, s) == crate::sim::info::team_of(world, e)
        });
        if (own && crate::sim::ai::nav::door_has_access(world, e, door))
            || en.selected == Some(door)
        {
            return false;
        }
        let priority = en.memory_of(t).map(|m| m.priority);
        super::select_target(world, e, en, door, priority);
        super::set_state(world, e, en, AiState::Attack);
        en.attack_limb = None;
        return true;
    }
    false
}

/// §8.9 and §9: execution.
#[allow(clippy::too_many_arguments)]
fn execute(
    world: &mut World,
    e: Entity,
    body: &Body,
    en: &mut Enemy,
    t: Entity,
    target_limb: Option<usize>,
    attack_pos: [f32; 2],
    distance: f32,
) {
    let Some(li) = en.attack_limb else {
        return;
    };
    en.active_attack = Some((
        en.limbs[li].ai.submarine_impact_multiplier,
        en.limbs[li].ai.duration,
    ));
    // §7.2: the wall-target switch.
    if let Some(wt) = en.wall_target
        && en.selected != Some(wt.wall)
    {
        let priority = en
            .selected
            .and_then(|s| en.memory_of(s))
            .map(|m| m.priority);
        super::select_target(world, e, en, wt.wall, priority);
        super::set_state(world, e, en, AiState::Attack);
        en.attack_limb = None;
        return;
    }
    let kind = kind_of(world, t);
    if !matches!(kind, Some(Kind::Character | Kind::Item | Kind::Wall)) {
        super::ignore(world, en, t);
        return;
    }
    // A ranged attack may ask for a closer aim than its choice did (§8.10).
    let la = &en.limbs[li];
    if la.ai.ranged && la.ai.required_angle_to_shoot > 0.0 {
        let first = world
            .get::<Ragdoll>(e)
            .and_then(|rd| aiming_limbs(rd, la).first().copied());
        let aimed = first
            .and_then(|l| pointing(world, e, l, attack_pos))
            .is_some_and(|p| p.angle <= la.ai.required_angle_to_shoot.to_radians());
        if !aimed {
            return;
        }
    }
    if !super::weapon::attack(world, e, body, en, t) {
        return;
    }
    if !en.limbs[li].running {
        if let Some(id) = world.get::<Character>(e).map(|c| c.id)
            && let Some(mut ev) = world.get_resource_mut::<EnemyEvents>()
        {
            ev.0.push(EnemyEvent::AttackSound { character: id });
        }
        en.attack_event_timer = 0.0;
        let limb = en.limbs[li].limb;
        super::told::note_attack(world, e, limb, Some(t), target_limb, None);
    }
    let result = limb_attack(
        world,
        e,
        body,
        &mut en.limbs[li],
        &mut en.after_timer,
        Some(t),
        target_limb,
        attack_pos,
        distance,
    );
    let Some((damage, killed)) = result else {
        return;
    };
    if en.limbs[li].cooldown > 0.0 {
        let pause = en.limbs[li].ai.cooldown.min(1.5);
        super::weapon::set_timer(world, en, pause);
    }
    // §8.9 step 7: latch onto a character, greed.
    if kind == Some(Kind::Character)
        && en
            .latch_def
            .as_ref()
            .is_some_and(|l| l.attach_to_characters)
        && sub_of(world, t) == body.sub
    {
        super::latch::set_character_target(world, en, t);
    }
    if en.limbs[li].ai.ranged {
        return;
    }
    let alive = world.get::<Character>(t).is_none_or(|c| c.alive);
    let pos = world_pos(world, t).unwrap_or(attack_pos);
    let greed = en.params.aggression_greed;
    if damage > 0.0 && !killed && alive {
        let health = match kind {
            Some(Kind::Character) => super::vitality(world, t).unwrap_or(1.0),
            Some(Kind::Wall) => world.get::<WallState>(t).map_or(1.0, |w| w.max_health),
            _ => world
                .get::<crate::sim::ItemCondition>(t)
                .map_or(1.0, |c| c.value),
        }
        .max(1.0);
        let mut gain = damage / health * greed;
        if kind != Some(Kind::Character) {
            gain /= 2.0;
        }
        let m = en.memory_mut(t, pos, false);
        m.priority = (m.priority + gain).clamp(1.0, 100.0);
    } else {
        let m = en.memory_mut(t, pos, false);
        m.priority = (m.priority - (m.priority / 2.0).max(1.0)).clamp(1.0, 100.0);
        if m.priority <= 1.0 {
            super::ignore(world, en, t);
        }
    }
}

/// Starts the cooldown with its random parts (§9.3): two unsynced draws.
pub fn start_cooldown(world: &mut World, la: &mut super::LimbAttack) {
    let c = la.ai.cooldown;
    let f = la.ai.cooldown_random_factor;
    let v1 = super::value(world);
    la.random_part = -c * f + (2.0 * c * f) * v1;
    la.cooldown = c + la.random_part;
    let s = la.ai.secondary_cooldown;
    let v2 = super::value(world);
    la.secondary = s + (-s * f + 2.0 * s * f * v2);
}

fn ease(name: &str, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match name.to_ascii_lowercase().as_str() {
        "smooth" | "smoothstep" | "easeinout" => t * t * (3.0 - 2.0 * t),
        "smoother" | "smootherstep" => t * t * t * (t * (6.0 * t - 15.0) + 10.0),
        "easein" => t * t,
        "easeout" => 1.0 - (1.0 - t) * (1.0 - t),
        _ => t,
    }
}

/// The root force at a phase (§9.4): quadratic Bézier of start, middle,
/// end with eased `t`.
pub fn root_force(a: &abyssal_content::characters::ai::LimbAttackAi, t: f32) -> [f32; 2] {
    let t = ease(&a.root_transition_easing, t);
    let u = 1.0 - t;
    let (s, m, e) = (
        a.root_force_world_start,
        a.root_force_world_middle,
        a.root_force_world_end,
    );
    [
        u * u * s[0] + 2.0 * u * t * m[0] + t * t * e[0],
        u * u * s[1] + 2.0 * u * t * m[1] + t * t * e[1],
    ]
}

/// The limb attack (§9), into nothing without a target. Returns (damage,
/// killed) on a hit.
#[allow(clippy::too_many_arguments)]
pub(super) fn limb_attack(
    world: &mut World,
    e: Entity,
    body: &Body,
    attack: &mut super::LimbAttack,
    after_timer: &mut f32,
    t: Option<Entity>,
    target_limb: Option<usize>,
    attack_pos: [f32; 2],
    distance: f32,
) -> Option<(f32, bool)> {
    let dt = STEP as f32;
    let was_running = attack.running;
    let mut l = attack.clone();
    if !was_running {
        l.timer = 0.0;
    }
    l.running = true;
    l.timer += dt;
    if l.timer >= l.ai.duration {
        stop(&mut l);
        *after_timer = 0.0;
        start_cooldown(world, &mut l);
    }
    *attack = l;
    let la = attack.clone();
    if la.ai.blink {
        blink::on_attack(world, e, la.limb, &la.ai.apply_force_on_limbs);
    }
    let limb_pos = limb_world(world, e, la.limb).unwrap_or(body.world);
    let kind = t.and_then(|t| kind_of(world, t));
    let hit = t.is_some_and(|t| match la.ai.hit_detection {
        HitDetection::None => true,
        HitDetection::Distance => {
            distance < la.ai.damage_range && {
                let tsub = sub_of(world, t);
                let space = if tsub.is_some() && body.sub.is_none() {
                    tsub
                } else {
                    body.sub
                };
                let ray = cast(world, limb_pos, attack_pos, space, false);
                match kind {
                    Some(Kind::Item) if world.get::<DoorState>(t).is_some() => true,
                    Some(Kind::Item) => {
                        let id = super::perception::game_id(world, t);
                        let own = id.and_then(|id| world.resource::<Physics>().0.body(id));
                        ray.is_none_or(|r| Some(r.body) == own)
                    }
                    Some(Kind::Wall) => {
                        ray.is_none_or(|r| super::walls::wall_of_body(world, r.body).is_some())
                    }
                    _ => ray.is_none(),
                }
            }
        }
        HitDetection::Contact => contact(world, e, la.limb, t),
    });
    if hit {
        super::told::note_attack(world, e, la.limb, t, target_limb, Some(attack_pos));
    }
    let result = t.filter(|_| hit).map(|t| {
        let r = strike(world, e, &la, t, target_limb, limb_pos);
        // The hit ends the attack.
        let mut l = attack.clone();
        stop(&mut l);
        *after_timer = 0.0;
        start_cooldown(world, &mut l);
        *attack = l;
        r
    });
    // The forces come after the hit, with the timer as it is now: the last
    // tick of an attack pushes with the start of the curve (quirk).
    let la = attack.clone();
    if !(la.ai.apply_forces_only_once && was_running) {
        apply_forces(world, e, &la, attack_pos);
    }
    leap(world, e, &la);
    if !la.running {
        land(world, e, &la);
    }
    // An attack without hit detection never counts as a hit.
    result.filter(|_| la.ai.hit_detection != HitDetection::None)
}

/// Ends a running attack.
fn stop(la: &mut super::LimbAttack) {
    la.running = false;
    la.timer = 0.0;
}

/// Carries the attack out (§9.4): (damage, killed).
pub(super) fn strike(
    world: &mut World,
    e: Entity,
    la: &super::LimbAttack,
    t: Entity,
    target_limb: Option<usize>,
    limb_pos: [f32; 2],
) -> (f32, bool) {
    let kind = kind_of(world, t);
    let attack = la.attack.clone();
    let natural = if la.ai.ranged {
        StatType::NaturalRangedAttackMultiplier
    } else {
        StatType::NaturalMeleeAttackMultiplier
    };
    let h = Hit {
        attack: &attack,
        multiplier: 1.0 + crate::sim::info::stat_value(world, e, natural.key()),
        attacker: Some(e),
        source: None,
        penetration: 0.0,
        dt: 1.0,
    };
    hits::set_source_limb(
        world,
        &attack,
        Some(crate::sim::effects::Target::Limb(e, la.limb as u16)),
    );
    let was_alive = world.get::<Character>(t).is_some_and(|c| c.alive);
    let outcome = match kind {
        Some(Kind::Character) => match target_limb {
            Some(l) => hits::attack_limb(world, &h, t, l, limb_pos),
            None => hits::attack_character(world, &h, t, limb_pos),
        },
        Some(Kind::Item) => {
            let damaged = world
                .get::<ItemRef>(t)
                .and_then(|r| {
                    world
                        .get_resource::<crate::sim::weapons::WeaponLibrary>()
                        .and_then(|l| l.facts.get(r.prefab))
                        .map(|f| f.durability.damaged_by_monsters)
                })
                .unwrap_or(true);
            if damaged {
                hits::attack_item(world, &h, t, limb_pos)
            } else {
                hits::Outcome::default()
            }
        }
        Some(Kind::Wall) => hits::attack_structure(world, &h, t, limb_pos),
        _ => hits::Outcome::default(),
    };
    let killed = was_alive && world.get::<Character>(t).is_some_and(|c| !c.alive);
    let broken_item = kind == Some(Kind::Item)
        && world
            .get::<crate::sim::ItemCondition>(t)
            .is_some_and(|c| c.value <= 0.0);
    (outcome.damage, killed || broken_item)
}

/// The limb touches one of the target's bodies (§9.2 Contact).
fn contact(world: &World, e: Entity, limb: usize, t: Entity) -> bool {
    let Some(lb) = world
        .get::<Ragdoll>(e)
        .and_then(|rd| rd.limbs.get(limb).map(|l| l.body))
    else {
        return false;
    };
    let physics = &world.resource::<Physics>().0;
    let mut bodies = Vec::new();
    if let Some(rd) = world.get::<Ragdoll>(t) {
        bodies.extend(rd.limbs.iter().filter(|l| !l.severed).map(|l| l.body));
    } else if let Some(w) = world.get::<WallState>(t) {
        bodies.extend(physics.wall_bodies(w.id).iter().copied());
        if world.get::<Ragdoll>(e).is_some_and(|r| r.sub.is_none())
            && let Some(b) = physics.submarine_body(w.sub)
        {
            bodies.push(b);
        }
    } else if let Some(id) = super::perception::game_id(world, t)
        && let Some(b) = physics.body(id)
    {
        bodies.push(b);
    }
    let solver = physics.solver();
    let Some(b) = solver.body(lb) else {
        return false;
    };
    b.contacts().any(|c| {
        solver.contact(c).is_some_and(|c| {
            c.is_touching()
                && [c.fixture_a(), c.fixture_b()].iter().any(|&f| {
                    solver
                        .fixture(f)
                        .is_some_and(|f| f.body() != lb && bodies.contains(&f.body()))
                })
        })
    })
}

/// Forces of an attack (§9.4).
fn apply_forces(world: &mut World, e: Entity, la: &super::LimbAttack, attack_pos: [f32; 2]) {
    let Some(rd) = world.get::<Ragdoll>(e) else {
        return;
    };
    let spaces = Spaces::capture(world);
    let target = spaces.to_solver(attack_pos, rd.sub);
    let facing = rd.dir;
    let limbs: Vec<(abyssal_physics::BodyHandle, f32, Vec2)> =
        if la.ai.apply_force_on_limbs.is_empty() {
            rd.limbs
                .get(la.limb)
                .map(|l| (l.body, mult(rd, l.id), l.pull_anchor))
                .into_iter()
                .collect()
        } else {
            la.ai
                .apply_force_on_limbs
                .iter()
                .filter_map(|&i| {
                    let l = rd.limbs.iter().find(|l| l.id as i32 == i && !l.severed)?;
                    Some((l.body, mult(rd, l.id), l.pull_anchor))
                })
                .collect()
        };
    let mut physics = world.resource_mut::<Physics>();
    let solver = physics.0.solver_mut();
    for (b, m, anchor) in limbs {
        let Some(body) = solver.body(b) else {
            continue;
        };
        let p = body.position();
        let lm = body.mass();
        // At the pull point, so the limb turns into the strike.
        let at = body.world_point(anchor);
        if la.ai.torque != 0.0 {
            let _ = solver.apply_torque(b, lm * facing * la.ai.torque * m);
        }
        if la.ai.force != 0.0 {
            let mut d = target - p;
            if d.length_squared() > 0.0 {
                d.normalize();
                capped_impulse(
                    solver,
                    b,
                    (lm * la.ai.force * m) * d,
                    at,
                    crate::sim::weapons::MAX_VELOCITY,
                );
            }
        }
    }
}

/// The root force of an attack (§9.4): an impulse of the whole mass on the
/// main limb in every tick, which is what makes a crawler leap.
fn leap(world: &mut World, e: Entity, la: &super::LimbAttack) {
    let rf = root_force(&la.ai, la.timer / la.ai.duration.max(f32::EPSILON));
    if rf == [0.0; 2] {
        return;
    }
    let Some((main, collider, dir, mass)) = world.get::<Ragdoll>(e).and_then(|rd| {
        let m = rd.main_limb()?;
        Some((rd.limbs[m].body, rd.collider()?.body, rd.dir, rd.mass))
    }) else {
        return;
    };
    let solver = world.resource_mut::<Physics>().into_inner().0.solver_mut();
    let Some(at) = solver.body(collider).map(|b| b.position()) else {
        return;
    };
    let impulse = Vec2::new(rf[0] * dir * mass, rf[1] * mass);
    capped_impulse(solver, main, impulse, at, crate::sim::weapons::MAX_VELOCITY);
}

/// The end of a melee attack (§9.4): the collider follows to where the main
/// limb has landed.
fn land(world: &mut World, e: Entity, la: &super::LimbAttack) {
    if la.ai.ranged {
        return;
    }
    let Some((main, collider)) = world.get::<Ragdoll>(e).and_then(|rd| {
        let m = rd.main_limb()?;
        Some((rd.limbs[m].body, rd.collider()?.body))
    }) else {
        return;
    };
    let solver = world.resource_mut::<Physics>().into_inner().0.solver_mut();
    let (Some(m), Some((c, angle))) = (
        solver.body(main).map(|b| b.position()),
        solver.body(collider).map(|b| (b.position(), b.angle())),
    ) else {
        return;
    };
    // Matches original behaviour: from 0.1 m on.
    if (m - c).length_squared() > 0.1 * 0.1 {
        let _ = solver.set_transform_ignore_contacts(collider, m, angle);
    }
}

fn mult(rd: &Ragdoll, id: usize) -> f32 {
    rd.params
        .limbs
        .iter()
        .find(|p| p.id as usize == id)
        .and_then(|p| p.element.attr("attackforcemultiplier"))
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(1.0)
}
