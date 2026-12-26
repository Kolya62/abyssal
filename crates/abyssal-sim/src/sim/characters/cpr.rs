// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! CPR: starting and stopping, the per-tick pose and pumps (animation
//! pass), and the health side (oxygen, pump damage, the revive roll, skill
//! gain) right after the controllers.
//!
//! Rules: docs/specs/cpr-and-dragging.md §4 (CPR), §4.3 (tick counts);
//! docs/specs/character-health.md §11.3; docs/specs/animation.md §14.1.
//!
//! Design: the holder's humanoid controller runs [`animate`] with the
//! target's components lent by the pass; everything that needs the health
//! containers, skills or the synced stream is recorded as a [`CprTick`]
//! and finished by [`finish`] in the same tick, in holder order.

use abyssal_content::afflictions::CprSettings;
use abyssal_content::characters::LimbType;
use abyssal_physics::{BodyHandle, Vec2, World as Solver};
use bevy_ecs::prelude::{Entity, World};

use super::Character;
use super::anim::{AnimState, Animator, PRONE_LEGS, enable_pull, fall_prone, set_pull_target};
use super::drag::{Held, PassResult, flip_target, set_pull_force};
use super::health::{AfflictionRegistry, AttackAffliction, Healths, with_healths};
use super::math::{len, mul};
use super::ragdoll::{Ragdoll, pose, warn_err};
use super::update::Cx;
use crate::EntityId;
use crate::sim::{EntityIndex, STEP, Simulation, TickCount};

/// Kneeling offset beside the target (m, §4.2 step 2).
const KNEEL_OFFSET: f32 = 0.75;
/// … and its dead zone (m).
const KNEEL_DEAD_ZONE: f32 = 0.1;
/// Hands above the target torso (m, step 6).
const HAND_HEIGHT: f32 = 0.2;
/// Head pull above the target head (m, step 9).
const HEAD_HEIGHT: f32 = 0.8;
/// Torso height reduction (m, step 9).
const TORSO_DROP: f32 = 0.1;
/// Pump impulse (step 10.1).
const PUMP_IMPULSE: Vec2 = Vec2 { x: 0.0, y: -20.0 };
/// The network max body velocity that caps impulses (m/s).
// Matches original behaviour: impulses are capped at 64 m/s.
pub const MAX_BODY_VELOCITY: f32 = 64.0;
/// Impact damage lockout after a pump (s).
const PUMP_IMPACT_LOCK: f32 = 0.15;
/// Pump period and revive delay (s, compared with f32 timers).
const PUMP_PERIOD: f32 = 1.0;
const REVIVE_DELAY: f32 = 2.0;
/// Oxygen gain while oxygen is available (per s), the floor with a boost,
/// the stabilisation threshold and the oxygen-available threshold.
const OXYGEN_GAIN: f32 = 0.5;
const OXYGEN_FLOOR: f32 = -10.0;
const OXYGEN_AVAILABLE_OK: f32 = 30.0;
/// Oxygen after a successful revive roll (at least).
const REVIVE_OXYGEN: f32 = 10.0;
/// Minimum game time between CPR skill gains (s).
const SKILL_GAIN_SPACING: f64 = 10.0;
/// `Grab` pull force of the CPR hands (`animation.md` §12.2).
const GRAB_FORCE: f32 = 500.0;

/// One CPR tick's health work (§4.2 steps 7, 8, 10.2, 10.3, 12).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CprTick {
    /// The performer.
    pub holder: Entity,
    /// The patient.
    pub target: Entity,
    /// Tick length.
    pub dt: f32,
    /// A pump happened this tick.
    pub pump: bool,
    /// The anim timer was past the revive delay at the pump.
    pub roll_allowed: bool,
}

/// Oxygen stabilisation per second below −10 (§4.2 step 8).
pub fn stabilisation(s: &CprSettings, skill: f32) -> f32 {
    (skill * s.stabilization_per_skill).clamp(s.stabilization_min, s.stabilization_max)
}

/// Revive chance per pump (§4.2 step 10.3).
pub fn revive_chance(s: &CprSettings, skill: f32, boost: f32) -> f32 {
    (skill * s.revive_chance_per_skill)
        .powf(s.revive_chance_exponent)
        .clamp(s.revive_chance_min, s.revive_chance_max)
        * (1.0 + boost)
}

/// The insufficient-skill damage of one pump, `None` at or above the
/// threshold (§4.2 step 10.2).
pub fn pump_damage(s: &CprSettings, skill: f32) -> Option<f32> {
    (skill < s.damage_skill_threshold)
        .then_some((s.damage_skill_threshold - skill) * s.damage_skill_multiplier)
}

/// Applies an impulse at the body origin, capping the resulting speed at
/// [`MAX_BODY_VELOCITY`].
pub(crate) fn capped_impulse(solver: &mut Solver, body: BodyHandle, impulse: Vec2) {
    let Some(b) = solver.body(body) else {
        return;
    };
    let m = b.mass();
    if m <= 0.0 || !impulse.is_valid() {
        return;
    }
    let mut v = b.linear_velocity() + mul(impulse, 1.0 / m);
    let l = len(v);
    if l > MAX_BODY_VELOCITY {
        v = mul(v, MAX_BODY_VELOCITY / l);
    }
    warn_err("velocity", solver.set_linear_velocity(body, v));
}

/// `Grab(right, left)` (`animation.md` §12.2): both hands disabled, pull
/// joints on with max force 500, each hand gets the other's position.
fn grab(cx: &mut Cx<'_>, rd: &Ragdoll, anim: &mut Animator, right: Vec2, left: Vec2) {
    for (t, p) in [(LimbType::RightHand, left), (LimbType::LeftHand, right)] {
        let Some(h) = rd.limb_of_type(t) else {
            continue;
        };
        if let Some(d) = anim.disabled.get_mut(h) {
            *d = true;
        }
        enable_pull(cx.solver, &rd.limbs[h]);
        set_pull_target(cx.solver, &rd.limbs[h], p);
        set_pull_force(cx.solver, &rd.limbs[h], GRAB_FORCE);
    }
}

/// The CPR animation of one tick (§4.2 steps 1–6, 9–11) for a humanoid
/// holder whose animation is CPR. The drag step ran before (§3).
pub(crate) fn animate(
    cx: &mut Cx<'_>,
    holder: Entity,
    ch: &mut Character,
    rd: &mut Ragdoll,
    anim: &mut Animator,
    held: Option<&mut Held<'_>>,
    out: &mut PassResult,
) {
    // 1. A dead target does not stop CPR.
    let Some(held) = held else {
        anim.state = AnimState::None;
        return;
    };
    let conscious = !held.hold.target_unconscious;
    if conscious && held.ch.alive && held.ch.stun <= 0.0 {
        anim.state = AnimState::None;
        return;
    }
    // 2.
    anim.crouching = true;
    let shift = {
        let a = cx.env.sub_position(held.rd.sub);
        let b = cx.env.sub_position(rd.sub);
        Vec2::new(
            (a[0] - b[0]) * super::DISPLAY_TO_SIM,
            (a[1] - b[1]) * super::DISPLAY_TO_SIM,
        )
    };
    let own = rd
        .collider_pose(cx.solver)
        .map_or(Vec2::ZERO, |p| p.position);
    let target = held
        .rd
        .collider_pose(cx.solver)
        .map_or(own, |p| p.position + shift);
    let mut x = (target + Vec2::new(-rd.dir * KNEEL_OFFSET, 0.0) - own).x;
    if x.abs() < KNEEL_DEAD_ZONE {
        x = 0.0;
    }
    rd.target_movement = Vec2::new(x, 0.0);
    // 3.
    let Some(tt) = held.rd.limb_of_type(LimbType::Torso) else {
        anim.state = AnimState::None;
        return;
    };
    // 4.
    let thead = held
        .rd
        .limb_of_type(LimbType::Head)
        .map(|h| pose(cx.solver, held.rd.limbs[h].body).position + shift);
    let look = thead.unwrap_or(target);
    anim.target_dir = if look.x > own.x { 1.0 } else { -1.0 };
    if anim.cpr_timer <= 0.0 && held.rd.dir == anim.target_dir {
        flip_target(cx, held);
    }
    // 5.
    if held.ch.humanoid {
        let trd: &Ragdoll = held.rd;
        fall_prone(cx.solver, trd, &trd.anim, 1.0, PRONE_LEGS);
    }
    // 6.
    let n = rd.limbs.len();
    if anim.disabled.len() != n {
        anim.clear_disabled(n);
    }
    let head = rd.limb_of_type(LimbType::Head);
    let torso = rd.limb_of_type(LimbType::Torso);
    for i in [head, torso].into_iter().flatten() {
        anim.disabled[i] = true;
    }
    super::humanoid::stand(cx, ch, rd, anim);
    let ttorso_pos = pose(cx.solver, held.rd.limbs[tt].body).position + shift;
    let hands = ttorso_pos + Vec2::new(0.0, HAND_HEIGHT);
    grab(cx, rd, anim, hands, hands);
    // 9.
    if let (Some(h), Some(th)) = (head, thead) {
        set_pull_target(cx.solver, &rd.limbs[h], th + Vec2::new(0.0, HEAD_HEIGHT));
    }
    if let Some(t) = torso {
        let tx = pose(cx.solver, rd.limbs[t].body).position.x;
        let bottom = rd.collider_bottom(cx.solver, ch.upright()).y;
        let h = rd.torso_height.unwrap_or(0.0);
        set_pull_target(
            cx.solver,
            &rd.limbs[t],
            Vec2::new(tx, bottom + h - TORSO_DROP),
        );
    }
    // 10.
    let mut pump = false;
    let roll_allowed = anim.cpr_timer > REVIVE_DELAY;
    if anim.cpr_pump_timer >= PUMP_PERIOD {
        if let Some(t) = torso {
            capped_impulse(cx.solver, rd.limbs[t].body, PUMP_IMPULSE);
        }
        capped_impulse(cx.solver, held.rd.limbs[tt].body, PUMP_IMPULSE);
        held.ch.impact_damage_timer = PUMP_IMPACT_LOCK;
        anim.cpr_pump_timer = 0.0;
        pump = true;
    }
    // 11.
    anim.cpr_pump_timer += cx.dt;
    anim.cpr_timer += cx.dt;
    out.cpr.push(CprTick {
        holder,
        target: held.hold.target,
        dt: cx.dt,
        pump,
        roll_allowed,
    });
}

/// The health side of this tick's CPR (§4.2 steps 7, 8, 10.2, 10.3, 12).
pub(crate) fn finish(world: &mut World, ticks: &[CprTick]) {
    let Some(reg) = world
        .get_resource::<AfflictionRegistry>()
        .map(|r| r.0.clone())
    else {
        return;
    };
    let settings = reg.cpr.clone();
    let time = world
        .get_resource::<TickCount>()
        .map_or(0.0, |t| t.0 as f64 * STEP);
    for t in ticks {
        let skill = crate::sim::info::skill_level(world, t.holder, "medical");
        let boost = crate::sim::info::stat_value(world, t.holder, "cprboost");
        let holder_id = world.get::<Character>(t.holder).map(|c| c.id);
        let Some(target_id) = world.get::<Character>(t.target).map(|c| c.id) else {
            continue;
        };
        let oxygen_ok = world
            .get_resource::<Healths>()
            .and_then(|h| h.0.get(&target_id))
            .is_some_and(|h| h.oxygen_available >= OXYGEN_AVAILABLE_OK);
        // One synced draw per pump that may revive (§4.3).
        let draw = (t.pump && t.roll_allowed && oxygen_ok).then(|| {
            world
                .get_resource_mut::<crate::sim::info::SyncedRng>()
                .map_or(1.0, |mut r| {
                    abyssal_core::random::range_f32(&mut r.0, 0.0, 1.0)
                })
        });
        let mut revived_from_critical = false;
        let damage_prefab = reg.index(&settings.insufficient_skill_affliction);
        with_healths(world, &[t.target], |hc, ch, rd, _, _| {
            let h = &mut *hc.health;
            let prev = h.vitality_read();
            let was_critical = prev < 0.0;
            let in_water = rd.in_water;
            // 8.
            if oxygen_ok {
                let mut o = h.oxygen(in_water) + OXYGEN_GAIN * t.dt;
                if boost >= 1.0 {
                    o = o.max(OXYGEN_FLOOR);
                }
                if o < OXYGEN_FLOOR {
                    o += stabilisation(&settings, skill) * t.dt;
                }
                h.set_oxygen(hc.reg, o, in_water);
            }
            // 10.2, 10.3.
            if t.pump {
                if let (Some(amount), Some(prefab), Some(torso)) = (
                    pump_damage(&settings, skill),
                    damage_prefab,
                    rd.limb_of_type(LimbType::Torso),
                ) {
                    h.clear_last_damage_source();
                    let a = AttackAffliction {
                        source: holder_id,
                        ..AttackAffliction::new(prefab, amount)
                    };
                    h.damage_limb(
                        hc.reg,
                        hc.rng,
                        hc.body,
                        hc.out,
                        torso,
                        &[a],
                        0.0,
                        1.0,
                        None,
                        true,
                    );
                }
                // Success and failure hooks (scripting).
                if let Some(d) = draw
                    && d <= revive_chance(&settings, skill, boost)
                {
                    let o = (h.oxygen(in_water) + REVIVE_OXYGEN).max(REVIVE_OXYGEN);
                    h.set_oxygen(hc.reg, o, in_water);
                }
            }
            // 12.
            if ch.alive || !oxygen_ok {
                h.recalculate_vitality(hc.reg, hc.rng, hc.out);
                if was_critical && h.vitality > 0.0 {
                    revived_from_critical = true;
                }
            }
        });
        if t.pump {
            crate::sim::feats::harmed(world, t.target, None);
        }
        if t.pump
            && let Some(d) = draw
        {
            let worked = d <= revive_chance(&settings, skill, boost);
            crate::sim::scripting::tell_cpr(world, t.holder, worked);
        }
        if revived_from_critical {
            let last = world
                .get::<Ragdoll>(t.holder)
                .map_or(0.0, |rd| rd.anim.last_revive_time);
            if time > last + SKILL_GAIN_SPACING {
                let g = crate::sim::info::skills::site_gain(
                    world,
                    abyssal_content::jobs::settings::GainKind::CprRevive,
                );
                crate::sim::info::skills::increase_skill_level(
                    world, t.holder, "medical", g, false,
                );
                if let Some(mut rd) = world.get_mut::<Ragdoll>(t.holder) {
                    rd.anim.last_revive_time = time;
                }
                crate::sim::feats::revived(world, t.holder);
                // Karma and "forgive the attacker" hooks.
            }
        }
    }
}

/// Can `holder` start CPR (the button's click rule, §4.1)?
fn may_start(world: &World, holder: Entity) -> Option<Entity> {
    let t = super::drag::selected(world, holder)?;
    let ch = world.get::<Character>(t)?;
    let unconscious = world
        .get_resource::<Healths>()
        .and_then(|h| h.0.get(&ch.id))
        .zip(world.get_resource::<AfflictionRegistry>())
        .map_or(super::drag::incapacitated(ch), |(h, r)| h.unconscious(&r.0));
    (unconscious || ch.stun > 0.0).then_some(t)
}

impl Simulation {
    fn cpr_entity(&self, id: EntityId) -> Option<Entity> {
        let e = self.world().get_resource::<EntityIndex>()?.get(id)?;
        self.world().get::<Character>(e).is_some().then_some(e)
    }

    /// The health window's CPR button (`cpr-and-dragging.md` §4.1):
    /// refused (false) when the character holds nobody or the held
    /// character is neither unconscious nor stunned; else toggles the
    /// animation between CPR and none and resets the held character's
    /// pull joints. Returns whether CPR is on afterwards.
    pub fn toggle_cpr(&mut self, character: EntityId) -> bool {
        let Some(e) = self.cpr_entity(character) else {
            return false;
        };
        let Some(t) = may_start(self.world(), e) else {
            return false;
        };
        let on = !self.doing_cpr(character);
        self.set_cpr(character, on);
        if crate::sim::net::actions::asks(self.world()) {
            let asked = crate::sim::net::NetAction::Cpr { character, on };
            crate::sim::net::actions::note(self.world_mut(), asked);
        }
        let world = self.world_mut();
        world.resource_scope(
            |world, mut physics: bevy_ecs::prelude::Mut<crate::sim::Physics>| {
                if let Some(rd) = world.get::<Ragdoll>(t) {
                    rd.reset_pull_joints(physics.0.solver_mut());
                }
            },
        );
        on
    }

    /// Sets the CPR animation on or off without checks (the server's
    /// treatment event, AI rescue; §4.1). The per-tick check stops an
    /// invalid one.
    pub fn set_cpr(&mut self, character: EntityId, on: bool) -> bool {
        let Some(e) = self.cpr_entity(character) else {
            return false;
        };
        let Some(mut rd) = self.world_mut().get_mut::<Ragdoll>(e) else {
            return false;
        };
        if on {
            rd.anim.state = AnimState::Cpr;
        } else if rd.anim.state == AnimState::Cpr {
            rd.anim.state = AnimState::None;
        }
        true
    }

    /// The character's animation is CPR.
    pub fn doing_cpr(&self, character: EntityId) -> bool {
        self.cpr_entity(character)
            .and_then(|e| self.world().get::<Ragdoll>(e))
            .is_some_and(|rd| rd.anim.state == AnimState::Cpr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vanilla() -> CprSettings {
        CprSettings {
            revive_chance_per_skill: 0.007,
            revive_chance_exponent: 2.0,
            revive_chance_min: 0.05,
            revive_chance_max: 0.5,
            stabilization_per_skill: 0.02,
            stabilization_min: 0.5,
            stabilization_max: 2.0,
            damage_skill_threshold: 50.0,
            damage_skill_multiplier: 0.05,
            insufficient_skill_affliction: "internaldamage".to_owned(),
        }
    }

    #[test]
    fn worked_example_numbers() {
        // §9.3.
        let s = vanilla();
        assert!((stabilisation(&s, 30.0) - 0.6).abs() < 1e-6);
        assert!((stabilisation(&s, 50.0) - 1.0).abs() < 1e-6);
        assert!((stabilisation(&s, 10.0) - 0.5).abs() < 1e-6);
        assert!((revive_chance(&s, 30.0, 0.0) - 0.05).abs() < 1e-6);
        assert!((revive_chance(&s, 50.0, 0.0) - 0.1225).abs() < 1e-5);
        assert!((revive_chance(&s, 75.0, 0.0) - 0.275_625).abs() < 1e-5);
        assert!((revive_chance(&s, 102.0, 0.0) - 0.5).abs() < 1e-6);
        assert!((revive_chance(&s, 50.0, 1.0) - 0.245).abs() < 1e-5);
        assert_eq!(pump_damage(&s, 30.0), Some(1.0));
        assert_eq!(pump_damage(&s, 50.0), None);
    }

    #[test]
    fn f32_tick_counts() {
        // §4.3: pumps on CPR ticks 62, 123, 184; the first roll at 123.
        let dt = (1.0 / 60.0) as f32;
        let (mut pump, mut timer) = (0.0f32, 0.0f32);
        let mut pumps = Vec::new();
        let mut rolls = Vec::new();
        for tick in 1..=250 {
            if pump >= PUMP_PERIOD {
                pump = 0.0;
                pumps.push(tick);
                if timer > REVIVE_DELAY {
                    rolls.push(tick);
                }
            }
            pump += dt;
            timer += dt;
        }
        assert_eq!(&pumps[..3], &[62, 123, 184]);
        assert_eq!(rolls[0], 123);
    }
}
