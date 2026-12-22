// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine body's own side of its contacts with characters, and what
//! the submarine does with the limb impacts it queues.
//!
//! Rules: docs/specs/physics.md §6.7: the character check (§6.7.2), the
//! adjacent-gap search (§6.7.3), the deferred entry into a hull's space
//! (§6.7.4), the impact queue (§6.7.5), limb impacts (§6.7.6) and
//! `ApplyImpact` on the crew (§6.7.7).
//!
//! The check runs inside the physics step (as part of
//! [`super::contact::CharacterContacts`]); entries and limb impacts are
//! written to resources right after the step. Entries run in
//! `TickSet::Deferred` of the same tick; limb impacts are processed with
//! the level impacts in one record-ordered queue by
//! [`crate::sim::sub_level`] (§6.8.6) at the start of the next tick's
//! physics stage, where the submarine update sits in the original's order
//! (§6.1 step 11). `ApplyImpact`'s ranged structure damage and collision
//! sound (§6.7.7 step 6) are run there too, once per call.
//!
//! Limbs pinned against level cells (§6.7.6 steps 3–5) and items (§6.7.7
//! step 5) are there as well. Camera shake and spin are the client's
//! ([`crate::sim::camera::CameraImpacts`]).

use abyssal_physics::{BodyHandle, Vec2, World as Solver};
use bevy_ecs::prelude::{Entity, Resource};
use bevy_ecs::world::World;

use crate::EntityId;

use super::env::Env;
use super::math::{dot, len, mul, normalize};
use super::ragdoll::{Ragdoll, velocity, warn_err};
use super::{Character, for_characters, update};

// Matches original behaviour: the gap search radius of the character check
// (§6.7.2 step 6).
const GAP_DISTANCE: f32 = 200.0;
// Matches original behaviour: limb impacts need mass × multiplier above this
// (§6.7.6 step 2).
const LIMB_IMPACT_MASS: f32 = 10.0;
// Matches original behaviour: ApplyImpact constants (§6.7.7).
const MIN_IMPACT: f32 = 3.0;
const MAX_IMPULSE: f32 = 5.0;
const VELOCITY_CAP: f32 = 10.0;
const KNOCKBACK_COOLDOWN: f32 = 5.0;
const DAMAGE_IMPACT: f32 = 5.0;

/// One limb contact the submarine queued (§6.7.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimbHit {
    /// Submarine index.
    pub sub: usize,
    /// The limb's character.
    pub character: Entity,
    /// Limb id.
    pub limb: usize,
    /// Sub body velocity − limb body velocity at the touch (sim).
    pub velocity: Vec2,
    /// First world-manifold point (world, sim).
    pub point: Vec2,
    /// Record order among every impact the step queued (§6.8.6).
    pub seq: u64,
}

/// Limb impacts waiting for the next submarine update.
#[derive(Resource, Debug, Default)]
pub struct SubmarineImpacts(pub Vec<LimbHit>);

/// Deferred entries of this tick: character, hull entity (§6.7.4).
#[derive(Resource, Debug, Default)]
pub struct PendingEntries(pub Vec<(Entity, Entity)>);

/// Damage `ApplyImpact` deals to a crew member (§6.7.7 step 4), applied by
/// health right after the submarine impacts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrewHit {
    /// The character.
    pub character: EntityId,
    /// Impact-damage affliction strength (may be negative).
    pub amount: f32,
    /// Stun seconds.
    pub stun: f32,
    /// Point that picks the hit limb, in display px. The original passes
    /// the sim point here; reproduced, so it is the sim point's numbers.
    pub point: [f32; 2],
}

/// Crew hits of this tick's submarine impacts.
#[derive(Resource, Debug, Default)]
pub struct CrewHits(pub Vec<CrewHit>);

/// Inserts the resources.
pub(crate) fn insert_resources(world: &mut World) {
    world.insert_resource(SubmarineImpacts::default());
    world.insert_resource(PendingEntries::default());
    world.insert_resource(CrewHits::default());
    crate::sim::camera::insert_resources(world);
}

/// §6.7.3: the first gap of `list` adjacent to world point `q` (px) within
/// `distance`.
pub(crate) fn find_adjacent_gap(
    env: &Env,
    list: impl IntoIterator<Item = usize>,
    q: [f32; 2],
    distance: f32,
    room_to_room: bool,
) -> Option<usize> {
    list.into_iter().find(|&i| {
        let Some(g) = env.gaps.get(i) else {
            return false;
        };
        if g.open == 0.0 || (g.room_to_room() && !room_to_room) || g.in_intact_wall {
            return false;
        }
        let w = env.sub(g.sub).world;
        let x = (w[0] + g.rect.x as f32).trunc();
        let y = (w[1] + g.rect.y as f32).trunc();
        let (gw, gh) = (g.rect.w as f32, g.rect.h as f32);
        if g.horizontal {
            let cx = x + (g.rect.w / 2) as f32;
            y - gh < q[1] && q[1] < y && (cx - q[0]).abs() < distance
        } else {
            let cy = y - (g.rect.h / 2) as f32;
            x < q[0] && q[0] < x + gw && (cy - q[1]).abs() < distance
        }
    })
}

/// What the character check needs to know about the character.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CheckInput {
    /// The character is inside a submarine.
    pub inside: bool,
    /// Ragdoll `canentersubmarine`.
    pub can_enter: abyssal_content::characters::CanEnterSubmarine,
    /// Fixture B's body is this character's collider.
    pub b_is_collider: bool,
    /// Fixture B's body is a limb of this character whose limb
    /// `canentersubmarine` is false.
    pub b_is_blocked_limb: bool,
    /// Fixture A is a wall fixture whose sections are all holes.
    pub a_all_holes: bool,
    /// Unit normal from fixture A to fixture B.
    pub normal: Vec2,
    /// First manifold point (world, sim).
    pub point: Vec2,
    /// The collider's linear velocity.
    pub collider_velocity: Vec2,
}

/// Outcome of the character check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Check {
    /// Enable the contact.
    Collide,
    /// Disable the contact.
    Pass,
    /// Disable the contact and move the character into this hull's space.
    Enter(usize),
}

/// §6.7.2: the submarine handler's decision for one character contact.
pub(crate) fn character_check(env: &Env, sub: usize, c: &CheckInput) -> Check {
    use abyssal_content::characters::CanEnterSubmarine as Can;
    if c.inside {
        return Check::Pass;
    }
    match c.can_enter {
        Can::False => return Check::Collide,
        Can::Partial if c.b_is_collider || c.b_is_blocked_limb => return Check::Collide,
        _ => {}
    }
    let n = c.normal;
    let p = c.point;
    let heading = normalize(c.collider_velocity);
    let px = |v: Vec2| [v.x * 100.0, v.y * 100.0];
    let probes = [p - mul(n, 0.1), p - n, p + heading];
    let hull = probes.iter().find_map(|&q| env.find_hull(px(q), None));
    if !c.a_all_holes {
        let q = px(p);
        let found = match hull {
            Some(h) => find_adjacent_gap(
                env,
                env.hulls[h].gaps.iter().copied(),
                q,
                GAP_DISTANCE,
                false,
            ),
            None => find_adjacent_gap(
                env,
                (0..env.gaps.len()).filter(|&g| env.gaps[g].sub == sub),
                q,
                GAP_DISTANCE,
                false,
            ),
        };
        if found.is_none() {
            return Check::Collide;
        }
    }
    if c.can_enter == Can::Partial {
        return if c.b_is_collider {
            Check::Collide
        } else {
            Check::Pass
        };
    }
    hull.map_or(Check::Pass, Check::Enter)
}

/// §6.7.4: runs the deferred entries of this tick (`TickSet::Deferred`).
pub(crate) fn deferred_entries(world: &mut World) {
    let pending = match world.get_resource_mut::<PendingEntries>() {
        Some(mut p) if !p.0.is_empty() => std::mem::take(&mut p.0),
        _ => return,
    };
    for (e, hull) in pending {
        // The AI's can-enter value: False while latched onto a sub
        // (`ai-enemy.md` §7.6).
        if crate::sim::ai::enemy::refuses_entry(world, e) {
            continue;
        }
        for_characters(world, &[e], |cx, ch, rd| {
            let Some(h) = cx.env.hull(hull) else {
                return;
            };
            let r = cx.env.hull_world_rect(h);
            let centre = [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
            update::find_hull(cx, ch, rd, Some(centre), false);
            ch.hull = rd.hull;
        });
    }
}

/// §6.7.6 steps 1–2 for one queued limb record of the submarine whose
/// body is `sub_body`: the impact and its direction (from the limb toward
/// the sub), or `None` when the record does nothing (limb gone, too
/// light, static sub body). The caller runs `ApplyImpact` on the sub and
/// each docked sub.
pub(crate) fn limb_impact(
    world: &World,
    solver: &Solver,
    sub_body: BodyHandle,
    hit: &LimbHit,
) -> Option<(f32, Vec2)> {
    let rd = world.get::<Ragdoll>(hit.character)?;
    let (mut mass, limb_position) = rd
        .limbs
        .iter()
        .find(|l| l.id == hit.limb)
        .and_then(|l| solver.body(l.body))
        .map(|b| (b.mass(), b.position()))?;
    // During an enemy AI's active attack: the largest of the limb, main
    // limb and collider masses, and the attack's
    // `submarineimpactmultiplier` (§6.7.6 step 1, `ai-enemy.md` §9.6).
    let attacking = world
        .get_resource::<crate::sim::ai::enemy::EnemyAis>()
        .and_then(|a| a.0.get(&hit.character))
        .is_some_and(|en| en.active_attack.is_some());
    if attacking {
        let body_mass = |b: Option<BodyHandle>| {
            b.and_then(|b| solver.body(b))
                .map_or(0.0, abyssal_physics::Body::mass)
        };
        let main = body_mass(rd.main_limb().and_then(|i| rd.limbs.get(i)).map(|l| l.body));
        let collider = body_mass(rd.collider().map(|c| c.body));
        mass = mass.max(main).max(collider);
    }
    let multiplier = crate::sim::ai::enemy::impact_multiplier(world, hit.character);
    if mass * multiplier <= LIMB_IMPACT_MASS {
        return None;
    }
    let b = solver.body(sub_body)?;
    if b.body_type() == abyssal_physics::BodyType::Static {
        return None;
    }
    let d = b.position() - limb_position;
    let dir = if d.length_squared() < 0.0001 {
        Vec2::new(0.0, 1.0)
    } else {
        normalize(d)
    };
    let impact = dot(hit.velocity, mul(dir, -1.0)).min(50.0) * (mass / 300.0).min(1.0) * multiplier;
    Some((impact, dir))
}

/// §6.7.7 steps 1–4 on submarine `sub` (step 6, the ranged structure
/// damage, and step 5, the items, are the caller's: `crate::sim::sub_level`).
/// Returns the impulse, `None` when the call stopped at step 1 or 2 (then
/// the other steps do not run either).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_impact(
    world: &mut World,
    solver: &mut Solver,
    order: &[Entity],
    (sub, center): (usize, Vec2),
    impact: f32,
    dir: Vec2,
    point: Vec2,
    hits: &mut Vec<CrewHit>,
) -> Option<Vec2> {
    if impact < MIN_IMPACT {
        return None;
    }
    let mut impulse = mul(dir, impact * 0.5);
    let l = len(impulse);
    if l > MAX_IMPULSE {
        impulse = mul(impulse, MAX_IMPULSE / l);
    }
    if !impulse.is_valid() {
        tracing::warn!("submarine {sub}: invalid impact impulse");
        return None;
    }
    let mut camera_impacts = Vec::new();
    let tilts = crate::sim::docking::tilts_when_hit(world, sub);
    let held: Vec<Entity> = order
        .iter()
        .copied()
        .filter(|&e| held_in_place(world, e))
        .collect();
    let mut q = world.query::<(&mut Character, &Ragdoll)>();
    for &e in order {
        let Ok((mut ch, rd)) = q.get_mut(world, e) else {
            continue;
        };
        if rd.sub != Some(sub) {
            continue;
        }
        if ch.knockback_cooldown > 0.0 {
            continue;
        }
        ch.knockback_cooldown = KNOCKBACK_COOLDOWN;
        // The client camera's shake and spin (`camera.md` §11).
        camera_impacts.push(crate::sim::camera::CameraImpact {
            character: ch.id,
            sub,
            impact,
            point: [point.x, point.y],
            impulse: [impulse.x, impulse.y],
            body_center: [center.x, center.y],
            tilts,
        });
        for l in rd.limbs.iter().filter(|l| !l.severed) {
            push(solver, l.body, impulse);
        }
        if held.contains(&e) {
            continue;
        }
        if let Some(c) = rd.collider() {
            push(solver, c.body, impulse);
        }
        if let Some((amount, stun)) =
            crew_damage(impact, len(impulse), ch.impact_tolerance, ch.max_vitality)
        {
            hits.push(CrewHit {
                character: ch.id,
                amount,
                stun,
                point: [point.x, point.y],
            });
        }
    }
    if !camera_impacts.is_empty()
        && let Some(mut out) = world.get_resource_mut::<crate::sim::camera::CameraImpacts>()
    {
        out.0.extend(camera_impacts);
    }
    Some(impulse)
}

/// §6.7.7 step 4: a character that holds on to something: a ladder, or a
/// chair, bed or periscope that puts its limbs in place.
fn held_in_place(world: &World, e: Entity) -> bool {
    use crate::sim::interaction::{Interactor, data::ItemInteract};
    if world
        .get::<Ragdoll>(e)
        .is_some_and(|rd| rd.anim.ladder.is_some())
    {
        return true;
    }
    let places_limbs = |item: Entity| {
        world.get::<ItemInteract>(item).is_some_and(|i| {
            i.first_controller()
                .and_then(|k| i.components[k].controller.as_ref())
                .is_some_and(|c| !c.limb_positions.is_empty())
        })
    };
    world.get::<Interactor>(e).is_some_and(|i| {
        [i.secondary, i.selected]
            .into_iter()
            .flatten()
            .any(places_limbs)
    })
}

/// §6.7.7 step 4: the crew damage and stun of a submarine impact, from
/// impact 5 up (the tolerance is never halved, there is no impact timer).
fn crew_damage(impact: f32, impulse: f32, tolerance: f32, max_vitality: f32) -> Option<(f32, f32)> {
    (impact >= DAMAGE_IMPACT).then(|| {
        (
            ((impact - tolerance) * 10.0).min(0.1 * max_vitality),
            (impulse * 0.2).min(2.0),
        )
    })
}

/// Adds `dv` to a body's velocity, capped at 10 m/s.
fn push(solver: &mut Solver, body: BodyHandle, dv: Vec2) {
    let mut v = velocity(solver, body) + dv;
    let l = len(v);
    if l > VELOCITY_CAP {
        v = mul(v, VELOCITY_CAP / l);
    }
    warn_err("impact velocity", solver.set_linear_velocity(body, v));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// physics.md §6.7.7 examples (human: T 7.5, max vitality 100).
    #[test]
    fn crew_damage_examples() {
        // Impulse: half the impact, at most 5 (8 → 4, 20 → 5).
        let impulse = |impact: f32| (impact * 0.5).min(MAX_IMPULSE);
        let hit = |impact: f32| crew_damage(impact, impulse(impact), 7.5, 100.0);
        assert_eq!(hit(8.0), Some((5.0, 0.8)));
        assert_eq!(hit(20.0), Some((10.0, 1.0)));
        assert_eq!(hit(4.9), None, "knockback only");
    }
    use crate::entities::Rect;
    use crate::sim::characters::env::{GapInfo, HullInfo, SubSpace};
    use abyssal_content::characters::CanEnterSubmarine as Can;

    /// The §6.7.9 setup: sub at (−40 000, −15 000) px, one hull, one door
    /// gap on its right wall.
    fn env(open: f32) -> Env {
        let mut env = Env::default();
        env.subs.push(SubSpace {
            world: [-40_000.0, -15_000.0],
            hidden: [0.0, 0.0],
            velocity: Vec2::ZERO,
        });
        env.hulls.push(HullInfo {
            entity: Entity::from_raw_u32(1).expect("valid"),
            sub: 0,
            rect: Rect {
                x: 0,
                y: -20,
                w: 200,
                h: 200,
            },
            surface: -220.0,
            water: 0.0,
            volume: 40_000.0,
            water_percentage: 0.0,
            gaps: vec![0],
        });
        env.gaps.push(GapInfo {
            sub: 0,
            rect: Rect {
                x: 200,
                y: -40,
                w: 16,
                h: 160,
            },
            horizontal: true,
            open,
            links: vec![0],
            smoothed_force: [0.0; 2],
            has_door: true,
            in_intact_wall: false,
        });
        env.rebuild_index();
        env
    }

    fn input(can_enter: Can, point_px: [f32; 2]) -> CheckInput {
        CheckInput {
            inside: false,
            can_enter,
            b_is_collider: false,
            b_is_blocked_limb: false,
            a_all_holes: false,
            normal: Vec2::new(1.0, 0.0),
            point: Vec2::new(point_px[0] / 100.0, point_px[1] / 100.0),
            collider_velocity: Vec2::ZERO,
        }
    }

    #[test]
    fn example_a_entry_through_open_door() {
        let env = env(1.0);
        let c = input(Can::True, [-39_799.5, -15_100.0]);
        assert_eq!(character_check(&env, 0, &c), Check::Enter(0));
    }

    #[test]
    fn example_b_closed_door_collides() {
        let env = env(0.0);
        let c = input(Can::True, [-39_799.5, -15_100.0]);
        assert_eq!(character_check(&env, 0, &c), Check::Collide);
    }

    #[test]
    fn example_c_distance_rules() {
        let env = env(1.0);
        // Below the gap: the strict vertical test fails.
        let c = input(Can::True, [-39_799.5, -15_230.0]);
        assert_eq!(character_check(&env, 0, &c), Check::Collide);
        // Inside vertically, 242 px from the gap centre.
        let q = [-39_792.0 + 242.0, -15_100.0];
        assert_eq!(find_adjacent_gap(&env, [0], q, 200.0, false), None);
        let q = [-39_792.0 + 199.0, -15_100.0];
        assert_eq!(find_adjacent_gap(&env, [0], q, 200.0, false), Some(0));
    }

    #[test]
    fn cannot_enter_and_inside_rules() {
        let env = env(1.0);
        let mut c = input(Can::False, [-39_799.5, -15_100.0]);
        assert_eq!(character_check(&env, 0, &c), Check::Collide);
        c.can_enter = Can::True;
        c.inside = true;
        assert_eq!(character_check(&env, 0, &c), Check::Pass);
    }

    #[test]
    fn partial_limbs_pass_and_colliders_collide() {
        let env = env(1.0);
        let mut c = input(Can::Partial, [-39_799.5, -15_100.0]);
        assert_eq!(character_check(&env, 0, &c), Check::Pass);
        c.b_is_collider = true;
        assert_eq!(character_check(&env, 0, &c), Check::Collide);
        c.b_is_collider = false;
        c.b_is_blocked_limb = true;
        assert_eq!(character_check(&env, 0, &c), Check::Collide);
    }

    #[test]
    fn example_f_all_holes_needs_no_gap() {
        let env = env(0.0);
        let mut c = input(Can::True, [-39_799.5, -15_100.0]);
        c.a_all_holes = true;
        assert_eq!(character_check(&env, 0, &c), Check::Enter(0));
        // Far from any hull and still: no contact, no entry.
        let mut c = input(Can::True, [-30_000.0, -15_100.0]);
        c.a_all_holes = true;
        assert_eq!(character_check(&env, 0, &c), Check::Pass);
    }

    #[test]
    fn intact_breach_is_skipped() {
        let mut env = env(1.0);
        env.gaps[0].in_intact_wall = true;
        let c = input(Can::True, [-39_799.5, -15_100.0]);
        assert_eq!(character_check(&env, 0, &c), Check::Collide);
    }
}
