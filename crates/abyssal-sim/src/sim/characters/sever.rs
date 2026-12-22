// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Losing limbs: the severance attempt (who may sever what, and when) and
//! what a break does around the joint mechanics of [`Ragdoll::sever`].
//!
//! Rules: `docs/specs/prosthetics.md` §1.1–§1.2 (data, "can be severed
//! alive", further limbs), §2.1 (the attempt), §2.2 (routes), §2.3 (what
//! breaking does), §4.4 (beheading); `docs/specs/ragdoll.md` §9.5 (the
//! break); `docs/specs/attacks-and-explosions.md` §6.1 (attack route).

use abyssal_content::characters::LimbType;
use abyssal_content::status_effects::ActionType;
use abyssal_core::random::value;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::health::{CauseOfDeath, CauseOfDeathType, Healths, with_healths};
use super::ragdoll::{Ragdoll, pose};
use super::{Character, CharacterEvent, math};

/// Speed cap of the impulse a break gives the other limb (m/s): half the
/// max body velocity.
// Matches original behaviour: `prosthetics.md` §2.1 step 6.6.
const BREAK_SPEED_CAP: f32 = 32.0;

/// The severance attributes of a limb (`prosthetics.md` §1.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimbSeverance {
    /// `minseverancedamage` (1).
    pub min_damage: f32,
    /// `minseverancedamagebelowzerovitality` (−1 = unused).
    pub min_damage_below_zero: f32,
    /// `canbeseveredalive` (true).
    pub can_be_severed_alive: bool,
    /// `isamputable` (false).
    pub amputable: bool,
}

impl Default for LimbSeverance {
    fn default() -> Self {
        Self {
            min_damage: 1.0,
            min_damage_below_zero: -1.0,
            can_be_severed_alive: true,
            amputable: false,
        }
    }
}

/// The attributes of limb `limb` (lenient: unparsable values are defaults).
pub fn limb_severance(rd: &Ragdoll, limb: usize) -> LimbSeverance {
    let d = LimbSeverance::default();
    let Some(el) = rd
        .params
        .limbs
        .iter()
        .find(|p| p.id >= 0 && p.id as usize == limb)
        .map(|p| &p.element)
    else {
        return d;
    };
    let f = |name: &str, def: f32| {
        el.attr(name)
            .and_then(|v| v.trim().parse::<f32>().ok())
            .unwrap_or(def)
    };
    let b = |name: &str, def: bool| {
        el.attr(name)
            .and_then(|v| abyssal_xml::values::parse_bool(v).ok())
            .unwrap_or(def)
    };
    LimbSeverance {
        min_damage: f("minseverancedamage", d.min_damage),
        min_damage_below_zero: f(
            "minseverancedamagebelowzerovitality",
            d.min_damage_below_zero,
        ),
        can_be_severed_alive: b("canbeseveredalive", d.can_be_severed_alive),
        amputable: b("isamputable", d.amputable),
    }
}

/// "Can be severed alive" of a limb (§1.2): never the main limb; legs and
/// waist not when the ragdoll can walk and legs may not be severed;
/// otherwise the attribute.
pub fn can_sever_alive(rd: &Ragdoll, limb: usize, allow_severing_legs: bool) -> bool {
    if rd.main_limb() == Some(limb) {
        return false;
    }
    let Some(l) = rd.limbs.get(limb) else {
        return false;
    };
    let leg = matches!(
        l.limb_type,
        LimbType::LeftFoot
            | LimbType::RightFoot
            | LimbType::LeftLeg
            | LimbType::RightLeg
            | LimbType::LeftThigh
            | LimbType::RightThigh
            | LimbType::Legs
            | LimbType::Waist
    );
    if leg && rd.params.can_walk && !allow_severing_legs {
        return false;
    }
    limb_severance(rd, limb).can_be_severed_alive
}

/// The further limbs of `limb` (§1.2): its side of the ragdoll tree,
/// ignoring severance, `limb` first, then depth first in joint order.
pub fn further_limbs(rd: &Ragdoll, limb: usize) -> Vec<usize> {
    let n = rd.limbs.len();
    // The limbs between the main limb and `limb` are excluded: walk the
    // tree from the main limb, ignoring severance, to find `limb`'s parent.
    let Some(main) = rd.main_limb() else {
        return vec![limb];
    };
    let mut parent = vec![usize::MAX; n];
    let mut seen = vec![false; n];
    let mut stack = vec![main];
    seen[main] = true;
    while let Some(x) = stack.pop() {
        for j in rd.joints.iter().flatten() {
            let other = if j.limb_a == x {
                j.limb_b
            } else if j.limb_b == x {
                j.limb_a
            } else {
                continue;
            };
            if other < n && !seen[other] {
                seen[other] = true;
                parent[other] = x;
                stack.push(other);
            }
        }
    }
    let mut out = vec![limb];
    let mut visited = vec![false; n];
    if limb < n {
        visited[limb] = true;
    }
    if limb < n && parent[limb] < n {
        visited[parent[limb]] = true;
    }
    fn walk(rd: &Ragdoll, x: usize, visited: &mut [bool], out: &mut Vec<usize>) {
        for j in rd.joints.iter().flatten() {
            let other = if j.limb_a == x {
                j.limb_b
            } else if j.limb_b == x {
                j.limb_a
            } else {
                continue;
            };
            if other < visited.len() && !visited[other] {
                visited[other] = true;
                out.push(other);
                walk(rd, other, visited, out);
            }
        }
    }
    if limb < n {
        walk(rd, limb, &mut visited, &mut out);
    }
    out
}

/// A severance attempt (§2.1 inputs).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attempt {
    /// Target limb L.
    pub limb: usize,
    /// Probability p.
    pub probability: f32,
    /// Damage d (−1 = not from damage).
    pub damage: f32,
    /// Allow beheading.
    pub allow_beheading: bool,
    /// Caused by damage.
    pub by_damage: bool,
    /// The attacker.
    pub attacker: Option<Entity>,
}

/// What the attempt needs of health.
#[derive(Debug, Clone, Copy)]
struct HealthFacts {
    god_mode: bool,
    vitality: f32,
    allow_severing_legs: bool,
    die_from_beheading: bool,
}

/// §2.1 steps 3–4: the damage threshold and the alive rules of the limb.
fn gate(rd: &Ragdoll, alive: bool, vitality: f32, allow_severing_legs: bool, a: &Attempt) -> bool {
    let l = a.limb;
    let Some(limb) = rd.limbs.get(l) else {
        return false;
    };
    let attrs = limb_severance(rd, l);
    let threshold = if vitality < 0.0 && attrs.min_damage_below_zero >= 0.0 {
        attrs.min_damage_below_zero
    } else {
        attrs.min_damage
    };
    if a.damage > 0.0 && a.damage < threshold {
        return false;
    }
    if alive {
        if limb.limb_type == LimbType::Head && !a.allow_beheading {
            return false;
        }
        if !can_sever_alive(rd, l, allow_severing_legs) && !attrs.amputable {
            return false;
        }
    }
    true
}

/// The pure part of the attempt (§2.1 steps 3–6.4): which joints break
/// with the draw `r`. Returns `None` when the attempt stops early.
fn joints_to_break(
    rd: &Ragdoll,
    alive: bool,
    vitality: f32,
    allow_severing_legs: bool,
    a: &Attempt,
    r: f32,
) -> Option<Vec<usize>> {
    if !gate(rd, alive, vitality, allow_severing_legs, a) {
        return None;
    }
    let l = a.limb;
    let limb = rd.limbs.get(l)?;
    let head = limb.limb_type == LimbType::Head;
    // 6.
    let mut out = Vec::new();
    let mut further: Option<Vec<usize>> = None;
    for (index, j) in rd.joints.iter().enumerate() {
        let Some(j) = j else { continue };
        if j.limb_a != l && j.limb_b != l {
            continue;
        }
        let p = rd.params.joints.get(index);
        if !j.can_be_severed || j.severed {
            continue;
        }
        if alive && p.is_some_and(|p| !p.can_be_severed_alive) {
            continue;
        }
        let reference = if head && limb.id == 0 {
            j.limb_a
        } else {
            j.limb_b
        };
        if reference != l {
            continue;
        }
        let mut q = a.probability;
        if alive {
            let f = further.get_or_insert_with(|| further_limbs(rd, l));
            let blocked = f.iter().filter(|&&x| x != l).any(|&x| {
                !can_sever_alive(rd, x, allow_severing_legs)
                    || (rd.limbs[x].limb_type == LimbType::Head && !a.allow_beheading)
            });
            if blocked {
                return None;
            }
            if a.by_damage {
                q *= p.map_or(0.0, |p| p.severance_probability_modifier);
            }
        }
        if q <= 0.0 || r > q {
            continue;
        }
        out.push(index);
    }
    Some(out)
}

/// The severance attempt (`prosthetics.md` §2.1) on character `e`.
/// Returns whether a joint broke.
pub(crate) fn attempt(world: &mut World, e: Entity, a: &Attempt) -> bool {
    let Some(ch) = world.get::<Character>(e) else {
        return false;
    };
    let (id, alive) = (ch.id, ch.alive);
    let facts = world
        .get_resource::<Healths>()
        .and_then(|h| h.0.get(&id))
        .map(|h| HealthFacts {
            god_mode: h.god_mode,
            vitality: h.vitality,
            allow_severing_legs: h.params.allow_severing_legs,
            die_from_beheading: h.params.die_from_beheading,
        })
        .unwrap_or(HealthFacts {
            god_mode: false,
            vitality: 1.0,
            allow_severing_legs: false,
            die_from_beheading: true,
        });
    // 2.
    if facts.god_mode {
        return false;
    }
    let mut broke: Vec<(usize, Vec<usize>)> = Vec::new();
    super::for_characters(world, &[e], |cx, ch, rd| {
        // 3–4 before the draw; the draw is made only when the attempt
        // gets that far (5).
        if !gate(rd, alive, facts.vitality, facts.allow_severing_legs, a) {
            return;
        }
        let r = value(cx.rng);
        let Some(joints) =
            joints_to_break(rd, alive, facts.vitality, facts.allow_severing_legs, a, r)
        else {
            return;
        };
        let l = a.limb;
        for index in joints {
            let Some(j) = rd.joints.get(index).and_then(|j| j.clone()) else {
                continue;
            };
            let Some(limbs) = rd.sever(cx.solver, index, cx.rng) else {
                continue;
            };
            // 6.6: the other limb takes L's momentum, capped.
            let other = if j.limb_a == l { j.limb_b } else { j.limb_a };
            if let (Some(lb), Some(ob)) = (rd.limbs.get(l), rd.limbs.get(other)) {
                let v = cx
                    .solver
                    .body(lb.body)
                    .map_or(Vec2::ZERO, |b| b.linear_velocity());
                let impulse = math::mul(v, lb.mass);
                if let Some(p) = cx.solver.body(ob.body).map(|b| b.position()) {
                    crate::sim::weapons::attack::capped_impulse(
                        cx.solver,
                        ob.body,
                        impulse,
                        p,
                        BREAK_SPEED_CAP,
                    );
                }
            }
            let (Some(la), Some(lb)) = (rd.limbs.get(j.limb_a), rd.limbs.get(j.limb_b)) else {
                continue;
            };
            let pa = pose(cx.solver, la.body).position;
            let pb = pose(cx.solver, lb.body).position;
            let point = cx.world_px(rd, math::mul(pa + pb, 0.5));
            cx.out.events.push(CharacterEvent::Severed {
                character: ch.id,
                joint: index,
                limbs: limbs.clone(),
                point,
                disable_effects: false,
            });
            broke.push((index, limbs));
        }
    });
    if broke.is_empty() {
        return false;
    }
    let newly: Vec<usize> = broke.iter().flat_map(|(_, l)| l.iter().copied()).collect();
    after_break(world, e, &newly, a.attacker, facts.die_from_beheading);
    true
}

/// The event of a joint severed while existing state is restored
/// (`ragdoll.md` §9.5 "disable sever effects"): the midpoint of the joint's
/// two limbs as they are now.
pub(crate) fn restored_event(
    cx: &super::update::Cx<'_>,
    character: crate::EntityId,
    rd: &Ragdoll,
    joint: usize,
    limbs: Vec<usize>,
) -> Option<CharacterEvent> {
    let j = rd.joints.get(joint)?.as_ref()?;
    let pa = pose(cx.solver, rd.limbs.get(j.limb_a)?.body).position;
    let pb = pose(cx.solver, rd.limbs.get(j.limb_b)?.body).position;
    Some(CharacterEvent::Severed {
        character,
        joint,
        limbs,
        point: cx.world_px(rd, math::mul(pa + pb, 0.5)),
        disable_effects: true,
    })
}

/// What a break does besides the joint (`prosthetics.md` §2.3,
/// `ragdoll.md` §9.5 steps 4 and 8): hands drop their items, worn
/// prostheses serving a severed limb drop, `OnSevered` effects, beheading
/// kills.
pub(crate) fn after_break(
    world: &mut World,
    e: Entity,
    newly: &[usize],
    attacker: Option<Entity>,
    die_from_beheading: bool,
) {
    let Some(rd) = world.get::<Ragdoll>(e) else {
        return;
    };
    let types: Vec<LimbType> = newly
        .iter()
        .filter_map(|&i| rd.limbs.get(i).map(|l| l.limb_type))
        .collect();
    // `ragdoll.md` §9.5 step 4: every limb cut off from the main limb is
    // visited, hands severed earlier included. A hand among them drops
    // what its slot holds (not items stuck in the hand) and the character
    // stops dragging (`cpr-and-dragging.md` §2.4). Matches original
    // behaviour: after one hand is lost, any later sever releases again.
    let cut_hands: Vec<usize> = rd
        .limbs
        .iter()
        .enumerate()
        .filter(|(i, l)| {
            (l.severed || newly.contains(i))
                && matches!(l.limb_type, LimbType::LeftHand | LimbType::RightHand)
        })
        .map(|(i, _)| i)
        .collect();
    super::prosthetics::drop_hand_items(world, e, &cut_hands);
    if !cut_hands.is_empty() {
        super::drag::release(world, e);
    }
    // Prostheses serving a severed limb are dropped (§5.6).
    super::prosthetics::drop_for_limbs(world, e, newly);
    // OnSevered of the limbs, then of the character (attacker as user, hook).
    let _ = attacker;
    for &limb in newly {
        crate::sim::effects::limbs::limb_action(world, e, limb, ActionType::OnSevered, 1.0);
    }
    crate::sim::effects::triggers::character_action(world, e, ActionType::OnSevered, 1.0);
    // Beheading kills (`ragdoll.md` §3.4, cause Unknown).
    if die_from_beheading && types.contains(&LimbType::Head) {
        with_healths(world, &[e], |hc, _, _, _, _| {
            hc.health.kill(
                hc.reg,
                CauseOfDeath {
                    kind: CauseOfDeathType::Unknown,
                    affliction: None,
                    killer: None,
                },
                hc.out,
            );
        });
    }
}

/// Breaks one joint directly (`ragdoll.md` §9.5, without the attempt's
/// checks or draw): the break, the event, and what a break does besides.
/// Eating calls it (`animation.md` §16.8). False when refused.
pub(crate) fn break_joint(world: &mut World, e: Entity, joint: usize) -> bool {
    let die_from_beheading = world
        .get::<Character>(e)
        .and_then(|c| world.get_resource::<Healths>()?.0.get(&c.id))
        .is_none_or(|h| h.params.die_from_beheading);
    let mut newly = None;
    super::for_characters(world, &[e], |cx, ch, rd| {
        let Some(limbs) = rd.sever(cx.solver, joint, cx.rng) else {
            return;
        };
        let Some(Some(j)) = rd.joints.get(joint).cloned() else {
            return;
        };
        if let (Some(la), Some(lb)) = (rd.limbs.get(j.limb_a), rd.limbs.get(j.limb_b)) {
            let pa = pose(cx.solver, la.body).position;
            let pb = pose(cx.solver, lb.body).position;
            let point = cx.world_px(rd, math::mul(pa + pb, 0.5));
            cx.out.events.push(CharacterEvent::Severed {
                character: ch.id,
                joint,
                limbs: limbs.clone(),
                point,
                disable_effects: false,
            });
        }
        newly = Some(limbs);
    });
    let Some(newly) = newly else {
        return false;
    };
    after_break(world, e, &newly, None, die_from_beheading);
    true
}

/// The deliberate route (`<SeverLimb>`, the `amputation` affliction,
/// `prosthetics.md` §2.2): p 1, no damage threshold, beheading allowed.
pub fn deliberate(limb: usize) -> Attempt {
    Attempt {
        limb,
        probability: 1.0,
        damage: -1.0,
        allow_beheading: true,
        by_damage: false,
        attacker: None,
    }
}

/// `<SeverLimb>` / `<BreakLimb>` of a status effect on a character or limb
/// target (`status-effects.md` §11.5; deliberate route of
/// `prosthetics.md` §2.2: not caused by damage, no damage threshold).
pub(crate) fn from_effect(
    world: &mut World,
    target: crate::sim::effects::Target,
    def: &abyssal_content::status_effects::StatusEffectDef,
    user: Option<crate::EntityId>,
) {
    use crate::sim::effects::Target;
    let attacker = user.and_then(|u| world.resource::<crate::sim::EntityIndex>().get(u));
    let attempt_on = |limb: usize| Attempt {
        limb,
        probability: def.sever_limbs_probability,
        damage: -1.0,
        allow_beheading: def.allow_beheading,
        by_damage: false,
        attacker,
    };
    let (e, limbs) = match target {
        Target::Limb(e, k) => (e, vec![usize::from(k)]),
        Target::Character(e) => {
            let Some(rd) = world.get::<Ragdoll>(e) else {
                return;
            };
            if def.target_limbs.is_empty() {
                // Every limb in an unsynced random order, skipping severed
                // and hidden ones.
                let mut list: Vec<usize> = (0..rd.limbs.len())
                    .filter(|&i| !rd.limbs[i].severed && !rd.limbs[i].hidden)
                    .collect();
                let mut rng = world.resource_mut::<crate::sim::Unsynced>();
                abyssal_core::random::shuffle(&mut rng.0, &mut list);
                (e, list)
            } else {
                // The first existing limb of a listed type.
                let first = def.target_limbs.iter().find_map(|&t| {
                    rd.limbs
                        .iter()
                        .enumerate()
                        .filter(|(_, l)| l.limb_type == t)
                        .min_by_key(|(_, l)| l.id)
                        .map(|(i, _)| i)
                });
                (e, first.into_iter().collect())
            }
        }
        _ => return,
    };
    let mut done = 0i32;
    for limb in limbs {
        if def.sever_count >= 0 && done >= def.sever_count {
            break;
        }
        if world
            .get::<Ragdoll>(e)
            .is_some_and(|rd| rd.limbs.get(limb).is_some_and(|l| l.severed))
        {
            continue;
        }
        if attempt(world, e, &attempt_on(limb)) {
            done += 1;
        }
    }
}

/// The joints a severance attempt would break with the draw `r`
/// (`prosthetics.md` §2.1 steps 3–6.4, without breaking anything); `None`
/// when the attempt stops early.
pub fn planned_breaks(
    rd: &Ragdoll,
    alive: bool,
    vitality: f32,
    allow_severing_legs: bool,
    a: &Attempt,
    r: f32,
) -> Option<Vec<usize>> {
    joints_to_break(rd, alive, vitality, allow_severing_legs, a, r)
}

impl crate::Simulation {
    /// A severance attempt on limb `limb` of a character
    /// (`prosthetics.md` §2.1): `damage` −1 for the deliberate route.
    pub fn try_sever_limb(
        &mut self,
        character: crate::EntityId,
        limb: usize,
        probability: f32,
        damage: f32,
        allow_beheading: bool,
        by_damage: bool,
    ) -> bool {
        let Some(e) = self
            .world()
            .resource::<crate::sim::EntityIndex>()
            .get(character)
        else {
            return false;
        };
        attempt(
            self.world_mut(),
            e,
            &Attempt {
                limb,
                probability,
                damage,
                allow_beheading,
                by_damage,
                attacker: None,
            },
        )
    }

    /// The saved `severedjoints` of a character (`prosthetics.md` §9).
    pub fn severed_joints(&self, character: crate::EntityId) -> Option<String> {
        let e = self
            .world()
            .resource::<crate::sim::EntityIndex>()
            .get(character)?;
        Some(super::prosthetics::severed_joints_attribute(
            self.world(),
            e,
        ))
    }

    /// The prosthetic events of this tick (install sounds).
    pub fn prosthetic_events(&self) -> &[super::prosthetics::ProstheticEvent] {
        self.world()
            .get_resource::<super::prosthetics::ProstheticEvents>()
            .map_or(&[], |e| e.events.as_slice())
    }
}
