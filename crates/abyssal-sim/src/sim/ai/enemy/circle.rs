// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The circling attack: big worms and the like swim round a submarine,
//! rush at it, fall back and come again, faster each time.
//!
//! Rules: docs/specs/ai-enemy.md §8.7.1.

use abyssal_content::characters::ai::TargetParams;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::perception::{sub_of, world_pos};
use super::{Enemy, dist};
use crate::physics::category;
use crate::sim::ai::body::Body;
use crate::sim::ai::rays::{self, Hulls};
use crate::sim::characters::Ragdoll;
use crate::sim::interaction::reach::Spaces;
use crate::sim::{Physics, STEP};

// Matches original behaviour: constants of ai-enemy.md §8.7.1.
/// Submarines narrower than this (px) are not circled by biters.
const SMALL_SUB: f32 = 1000.0;
const DEFAULT_SIZE: f32 = 100.0;
/// Rotation speeds at the lowest and the highest aggression.
const SPEEDS: [f32; 2] = [0.01, 0.5];
const MAX_SPEED: f32 = 100.0;
/// Part of the fast swimming speed at which a target is too fast to circle.
const TOO_FAST: [f32; 2] = [0.5, 0.3];
/// Heading for the target: cosine of the angle.
const HEADING: f32 = 0.9;
const MIN_REACH: f32 = 2.0;
/// Seconds between two looks for rock on the way round.
const LOOK_INTERVAL: f32 = 0.1;
/// Offsets below this length² (m²) count as none.
const NO_OFFSET: f32 = 0.1;

/// What a circling creature is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    /// Choosing speed, distance and offset of the next round.
    #[default]
    Start,
    /// Straight at the target.
    CloseIn,
    /// Away from it, to win room.
    FallBack,
    /// Round it.
    Advance,
    /// The rush.
    Strike,
}

/// The state of the circling attack.
#[derive(Debug, Clone, Default)]
pub struct Circle {
    /// Phase.
    pub phase: Phase,
    /// Grows with every strike.
    pub aggression: f32,
    /// Where the aggression lies between its bounds, 0–1.
    intensity: f32,
    /// Turn about the target (rad).
    rotation: f32,
    /// Speed of the turn (rad/s).
    speed: f32,
    clockwise: bool,
    /// The other way round was tried already.
    turned: bool,
    /// Point it circles, from the attack position (m).
    offset: Vec2,
    /// How far it backs off (px).
    room: f32,
    /// Time left of the strike (s).
    strike: f32,
    /// It gave up circling.
    broken_off: bool,
    look_timer: f32,
    blocked: bool,
}

impl Circle {
    /// The creature turned to something else (§4.1, §4.2).
    pub(super) fn interrupt(&mut self) {
        if self.broken_off && self.strike <= 0.0 && self.phase != Phase::CloseIn {
            self.phase = Phase::Start;
        }
    }
}

/// What the attack does with the plan of this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Plan {
    /// Where to steer (host frame, m); `None` = the attack position.
    pub steer: Option<Vec2>,
    /// The attack may strike.
    pub can_attack: bool,
    /// The steering is done already.
    pub steered: bool,
}

/// What the phases read of the target.
struct Facts {
    /// Target size (px): it keeps this much more distance.
    size: f32,
    /// Distance² to the target's centre (px²).
    far: f32,
    sub_width: Option<f32>,
    velocity: Vec2,
    max_speed: f32,
    /// Range of the attack limb (px), its cooldown, and whether it bites.
    limb: Option<(f32, f32, bool)>,
}

fn square(v: f32) -> f32 {
    v * v
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn facts(world: &World, e: Entity, body: &Body, en: &Enemy, t: Entity, p: &TargetParams) -> Facts {
    let sub = sub_of(world, t);
    let physics = &world.resource::<Physics>().0;
    let borders = sub.and_then(|s| {
        let info = world.get_resource::<super::SubInfo>()?;
        Some(info.subs.get(s)?.borders)
    });
    let target = world.get::<Ragdoll>(t);
    let centre = sub
        .and_then(|s| physics.submarine_world_position(s))
        .or_else(|| world_pos(world, t))
        .unwrap_or(body.world);
    let size = if p.ignore_target_size {
        0.0
    } else if let Some(b) = borders {
        (b.w.max(b.h) / 2) as f32
    } else {
        target
            .and_then(|rd| rd.collider())
            .map_or(DEFAULT_SIZE, |c| {
                crate::sim::ai::body::collider_size(c.width, c.height, c.radius).0[0] * 100.0
            })
    };
    let velocity = match (sub, target) {
        (Some(s), _) => physics.submarine_velocity(s),
        (None, Some(rd)) => rd.collider().map_or(Vec2::ZERO, |c| {
            crate::sim::characters::ragdoll::velocity(physics.solver(), c.body)
        }),
        _ => Vec2::ZERO,
    };
    let max_speed = world.get::<Ragdoll>(e).map_or(0.0, |rd| {
        let swim = rd
            .anim
            .swim_fast
            .as_ref()
            .map_or(0.0, |a| a.common.movement_speed);
        let limited = crate::sim::ai::controller::ai_movement(
            Vec2::new(1.0, 0.0),
            swim * TOO_FAST[usize::from(sub.is_some())],
            body.in_water,
            body.humanoid,
            [rd.anim.penalties.reduction, 1.0],
        );
        limited.length()
    });
    Facts {
        size,
        far: square(dist(body.world, centre)),
        sub_width: borders.map(|b| b.w as f32),
        velocity,
        max_speed,
        limb: en.limb().map(|l| (l.ai.range, l.ai.cooldown, !l.ai.ranged)),
    }
}

/// The creature's own steering of the last tick.
fn heading(world: &World, e: Entity) -> Vec2 {
    world
        .get::<Ragdoll>(e)
        .map_or(Vec2::ZERO, |r| r.target_movement)
}

/// How many attack ranges away a strike begins.
fn reach(p: &TargetParams, heads_for_target: bool, speed: f32) -> f32 {
    let m = p.circle_strike_distance_multiplier;
    if m < 1.0 {
        return 0.0;
    }
    if !heads_for_target {
        return MIN_REACH;
    }
    if speed > 1.0 {
        // A target that moves comes closer or gets away.
        (m - lerp(0.0, (m - 1.0).max(1.0), (speed / 10.0).clamp(0.0, 1.0))).max(MIN_REACH)
    } else {
        m
    }
}

/// Rock lies on the way to `to`; looked up ten times a second.
fn blocked(world: &World, body: &Body, c: &mut Circle, from: Vec2, to: Vec2) -> bool {
    c.look_timer -= STEP as f32;
    if c.look_timer <= 0.0 {
        c.look_timer = LOOK_INTERVAL;
        // Both points lie in the creature's own frame.
        let shift = Spaces::capture(world).to_solver(body.world, body.sub) - from;
        c.blocked = rays::cast(
            world,
            from + shift,
            to + shift,
            category::LEVEL,
            Hulls::Ignored,
            None,
        )
        .is_some();
    }
    c.blocked
}

fn rotate_about(p: Vec2, centre: Vec2, angle: f32) -> Vec2 {
    let (s, c) = angle.sin_cos();
    let d = p - centre;
    centre + Vec2::new(c * d.x - s * d.y, s * d.x + c * d.y)
}

/// One tick of the pattern (§8.7.1). `distance` = from the attack limb to
/// the attack position (px); `limb` = the one that steers.
#[allow(clippy::too_many_arguments)]
pub(super) fn update(
    world: &mut World,
    e: Entity,
    body: &Body,
    en: &mut Enemy,
    t: Entity,
    limb: Option<usize>,
    attack_pos: [f32; 2],
    distance: f32,
    can_attack: bool,
) -> Plan {
    let mut plan = Plan {
        steer: None,
        can_attack,
        steered: false,
    };
    let cooling = |i: Option<usize>| i.and_then(|i| en.limbs.get(i)).is_some_and(|l| l.cooling());
    let attacks = en.limbs.iter().any(|l| l.running);
    if cooling(en.attack_limb)
        || cooling(en.prev_limb)
        || (attacks && en.circle.phase != Phase::Strike)
    {
        return plan;
    }
    let Some(p) = en.current().cloned() else {
        return plan;
    };
    let f = facts(world, e, body, en, t, &p);
    let bites = f.limb.is_some_and(|l| l.2);
    let mut c = std::mem::take(&mut en.circle);
    let host = super::host_m(world, body, body.world);
    let target = super::host_m(world, body, attack_pos);
    let to_target = {
        let mut d = target - host;
        if d.length_squared() > 0.0 {
            d.normalize();
        }
        d
    };
    let own = heading(world, e);
    let strikes_from = |p: &TargetParams| {
        let along = (own.x * to_target.x + own.y * to_target.y) / own.length();
        reach(p, along > HEADING, f.velocity.x.abs())
    };
    match c.phase {
        Phase::Start => {
            begin(world, en, &p, &mut c);
            if bites {
                plan.can_attack = false;
            }
            c.phase = if bites && f.sub_width.is_some_and(|w| w < SMALL_SUB) {
                c.broken_off = true;
                Phase::CloseIn
            } else if f.far > square(f.size + p.circle_start_distance) {
                Phase::CloseIn
            } else if f.far < square(f.size + c.room) {
                Phase::FallBack
            } else {
                Phase::Advance
            };
        }
        Phase::CloseIn => {
            let near = if p.ignore_target_size {
                p.circle_start_distance * 0.9
            } else {
                f.size + p.circle_start_distance / 2.0
            };
            if let Some((range, cooldown, _)) = f.limb
                && distance > 0.0
                && distance < range * strikes_from(&p)
            {
                c.strike = cooldown;
                c.phase = Phase::Strike;
            } else if !c.broken_off && f.far <= square(near) && f.velocity.length() <= f.max_speed {
                c.phase = Phase::Advance;
            }
            if bites {
                plan.can_attack = false;
            }
        }
        Phase::FallBack => {
            plan.steered = true;
            super::attack::fall_back(world, body, en, attack_pos, false, true);
            let away = en.fallback.map_or(Vec2::ZERO, |mut v| {
                if v.length_squared() > 0.0 {
                    v.normalize();
                }
                -v
            });
            let ahead = host + (en.sizes.look_ahead / 2.0) * away;
            if blocked(world, body, &mut c, host, ahead) || f.far > square(f.size + c.room) {
                c.phase = Phase::Advance;
            } else if bites {
                plan.can_attack = false;
            }
        }
        Phase::Advance => {
            advance(world, body, en, &p, &f, &mut c, &mut plan, [host, target]);
            if bites && c.phase != Phase::Strike && c.phase != Phase::Start {
                plan.can_attack = false;
                let (range, cooldown, _) = f.limb.unwrap_or_default();
                let margin = lerp(0.5, 0.9, c.intensity);
                if distance > 0.0
                    && distance < range * strikes_from(&p)
                    && limb.is_some_and(|l| super::attack::faces(world, e, l, to_target, margin))
                {
                    c.strike = cooldown;
                    c.phase = Phase::Strike;
                }
            }
        }
        Phase::Strike => {
            c.strike -= STEP as f32;
            // Straight on, so that the target can dodge.
            plan.steer = Some(host + own);
            if c.strike <= 0.0 {
                c.phase = Phase::Start;
                c.aggression += en.params.aggression_cumulation;
            }
        }
    }
    en.circle = c;
    plan
}

/// The next round: how fast, how far and round which point.
fn begin(world: &mut World, en: &Enemy, p: &TargetParams, c: &mut Circle) {
    let (low, high) = (en.params.start_aggression, en.params.max_aggression);
    let within = |v: f32| v.max(low).min(high);
    let vague = |world: &mut World, v: f32| within(v * super::rand(world, 0.9, 1.1));
    let level = vague(world, c.aggression);
    c.intensity = if high == low {
        0.0
    } else {
        ((level - low) / (high - low)).clamp(0.0, 1.0)
    };
    c.turned = false;
    // Matches original behaviour: the first round always goes this way.
    c.clockwise = false;
    c.rotation = 0.0;
    c.strike = 0.0;
    c.look_timer = 0.0;
    c.broken_off = false;
    let start = p.circle_start_distance;
    let mut offset = p.circle_max_random_offset;
    if high > low {
        // Matches original behaviour: the share of the aggression goes
        // through the aggression's own bounds once more.
        let k = vague(world, c.intensity);
        let unclamped = |a: f32, b: f32| lerp(a, b, k);
        c.speed = unclamped(SPEEDS[0], SPEEDS[1]) * p.circle_rotation_speed;
        c.room = unclamped(start, start * 0.5);
        offset = unclamped(offset, 0.0);
    } else {
        c.speed = p.circle_rotation_speed;
        c.room = start;
    }
    let mut d = Vec2::new(super::rand(world, -1.0, 1.0), super::rand(world, -1.0, 1.0));
    if d.length_squared() > 0.0 {
        d.normalize();
    }
    c.offset = offset * d;
    let spread = p.circle_random_rotation_factor;
    c.speed *= super::rand(world, 1.0 - spread, 1.0 + spread);
    c.aggression = within(c.aggression);
}

/// Round the target.
#[allow(clippy::too_many_arguments)]
fn advance(
    world: &World,
    body: &Body,
    en: &Enemy,
    p: &TargetParams,
    f: &Facts,
    c: &mut Circle,
    plan: &mut Plan,
    [host, target]: [Vec2; 2],
) {
    let dt = STEP as f32;
    if c.broken_off || f.velocity.length() > f.max_speed {
        c.phase = Phase::CloseIn;
        return;
    }
    if f.far > square(f.size + p.circle_start_distance * 1.2) {
        if p.dynamic_circle_rotation_speed && c.speed < MAX_SPEED {
            c.speed *= 1.0 + dt;
        } else {
            c.phase = Phase::CloseIn;
        }
        return;
    }
    let step = c.speed * dt * if c.clockwise { -1.0 } else { 1.0 };
    if en.params.max_aggression > en.params.start_aggression {
        c.rotation += step;
    } else {
        c.rotation = step;
    }
    let bites = f.limb.is_some_and(|l| l.2);
    let centre = target + c.offset;
    let mut near = if f.size > 0.0 { f.size } else { c.room };
    if f.sub_width.is_some() && f.limb.is_some() && !bites {
        near += c.room / 2.0;
    }
    // Matches original behaviour: a squared distance against a plain one.
    if (host - centre).length_squared() < near * 0.01 {
        if plan.can_attack && bites && f.far < square(f.size + c.room) {
            c.phase = Phase::Strike;
            c.strike = f.limb.map_or(0.0, |l| l.1);
        } else {
            c.phase = Phase::Start;
        }
        return;
    }
    let to = rotate_about(host, centre, c.rotation);
    plan.steer = Some(to);
    if !blocked(world, body, c, host, to) {
        return;
    }
    if !c.turned {
        c.clockwise = !c.clockwise;
        c.turned = true;
    } else if c.speed < 1.0 {
        c.speed *= 1.0 + dt;
    } else if c.offset.length_squared() > NO_OFFSET {
        c.offset = Vec2::ZERO;
    } else if bites {
        c.broken_off = true;
    } else {
        c.phase = Phase::FallBack;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strike_begins_farther_away_when_it_heads_for_the_target() {
        let doc = abyssal_xml::Document::parse(r#"<target circlestrikedistancemultiplier="5"/>"#)
            .unwrap();
        let mut p = TargetParams::read(&doc.root, &mut Vec::new());
        assert_eq!(reach(&p, false, 0.0), 2.0);
        assert_eq!(reach(&p, true, 0.5), 5.0);
        // 5 − lerp(0, 4, 0.5) for a target at 5 m/s, never below 2.
        assert!((reach(&p, true, 5.0) - 3.0).abs() < 1e-5);
        assert_eq!(reach(&p, true, 20.0), 2.0);
        p.circle_strike_distance_multiplier = 0.0;
        assert_eq!(reach(&p, true, 0.0), 0.0);
    }
}
