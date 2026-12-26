// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The per-tick health steps: pressure, oxygen available, the health
//! update with every affliction's update and the special classes.
//!
//! Rules: `docs/specs/character-health.md` §7 (update order, reductions,
//! karma), §8 (bleeding and bloodloss), §9 (oxygen), §12 (pressure,
//! implosion); `docs/specs/afflictions.md` §4 (periodic effects), §5.2
//! (instance update), §7 (bleeding, husk, space herpes, buff duration).
//! Status effects are hooks: their timers run, nothing is applied.

use abyssal_content::afflictions::{AfflictionClass, AfflictionPrefabs, lerp, nearly_equal};
use abyssal_content::characters::LimbType;
use abyssal_core::random::{MtRandom, range_f32, value, vector};

use super::container::{
    AfflictionEffectRequest, AttackAffliction, BodyView, CauseOfDeath, CauseOfDeathType,
    CharacterHealth, HealthEffect, HealthOut, names,
};
use super::instance::HuskStage;

/// Oxygen available below which a character loses oxygen (§1.1).
pub const INSUFFICIENT_OXYGEN: f32 = 30.0;
/// Oxygen lost per second while conscious.
pub const OXYGEN_LOSS: f32 = 5.0;
/// Oxygen gained per second.
pub const OXYGEN_GAIN: f32 = 10.0;
/// Max change of oxygen available per second.
pub const OXYGEN_EASING: f32 = 50.0;
/// Hull oxygen a breathing character uses per second.
pub const HULL_OXYGEN_USE: f32 = 700.0;
/// Hull lethal pressure at which characters take pressure damage.
pub const LETHAL_PRESSURE: f32 = 80.0;
/// Pressure kill delay (s).
pub const PRESSURE_KILL_DELAY: f32 = 5.0;
/// Pressure timer at which a character implodes.
pub const IMPLOSION_TIMER: f32 = 100.0;
/// Seconds pressure protection lasts without being set again.
pub const PROTECTION_LIFETIME: f64 = 0.1;
/// Real-world depth used without a level (m).
pub const DEPTH_WITHOUT_LEVEL: f32 = 1.0;
/// Velocity cap of convulsion impulses: half the max body velocity (m/s).
pub const CONVULSION_CAP: f32 = 0.5 * 64.0;
/// Seconds between husk final-stage damage ticks.
const HUSK_FINAL_INTERVAL: f32 = 0.1;

/// The husk final-damage cooldown (`afflictions.md` §7.2 step 6): a hit
/// when the timer is ≤ 0 (then it is set to 0.1 s), else the timer is
/// lowered by dt. In f32 at dt 1/60 it takes 7 decrements, so hits land on
/// every 8th tick.
pub(crate) fn husk_final_due(timer: &mut f32, dt: f32) -> bool {
    if *timer > 0.0 {
        *timer -= dt;
        return false;
    }
    *timer = HUSK_FINAL_INTERVAL;
    true
}

/// The hull values breathing and pressure read and write.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HullAir {
    /// Oxygen volume.
    pub oxygen: f32,
    /// Hull volume.
    pub volume: f32,
    /// Water percentage.
    pub water_percentage: f32,
    /// Lethal pressure 0…100.
    pub lethal: f32,
}

impl HullAir {
    /// Oxygen percentage (100 for a zero-volume hull).
    pub fn oxygen_percentage(&self) -> f32 {
        if self.volume <= 0.0 {
            100.0
        } else {
            self.oxygen / self.volume * 100.0
        }
    }
}

impl CharacterHealth {
    /// Pressure (§12.2) for a character in `hull` (`None` = outside) at
    /// real-world depth `depth`. Returns true when it imploded.
    #[allow(clippy::too_many_arguments)]
    pub fn update_pressure(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        hull: Option<&HullAir>,
        depth: f32,
        dt: f32,
        out: &mut HealthOut,
    ) -> bool {
        if !self.needs_air {
            // §12.4: the crush-depth branch for characters that do not need
            // air is unreachable (they are always immune).
            return false;
        }
        let immune = self.has_flag(reg, names::IMMUNE_TO_PRESSURE) || self.god_mode;
        let protected = immune || self.pressure_protection >= depth;
        let lethal = match hull {
            None => Some(100.0),
            Some(h) if h.lethal >= LETHAL_PRESSURE => Some(h.lethal),
            Some(_) => None,
        };
        let (false, Some(pressure)) = (protected, lethal) else {
            self.pressure_timer = 0.0;
            return false;
        };
        // Matches original behaviour: organ damage starts at 0.1 × the kill
        // delay and grows with the timer.
        if self.pressure_timer > 0.1 * PRESSURE_KILL_DELAY
            && let Some(organ) = self.known.organdamage
        {
            let t = AttackAffliction::new(organ, self.pressure_timer / 10.0 * dt);
            self.apply_affliction(reg, rng, body, out, body.main_limb, &t, true);
        }
        self.pressure_timer += pressure / PRESSURE_KILL_DELAY * dt;
        if self.pressure_timer >= IMPLOSION_TIMER {
            self.implode(reg, rng, body, out);
            return self.dead;
        }
        false
    }

    /// Implosion (§12.3): `pressure` at its max strength, then the kill
    /// with cause Pressure; the body part is a [`HealthEffect::Implode`].
    pub fn implode(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        out: &mut HealthOut,
    ) {
        if self.unkillable || self.god_mode || self.dead {
            return;
        }
        let pressure = self.known.pressure;
        let t = AttackAffliction::new(pressure, reg.prefabs[pressure].max_strength);
        self.apply_affliction(reg, rng, body, out, None, &t, true);
        self.kill(
            reg,
            CauseOfDeath {
                kind: CauseOfDeathType::Pressure,
                affliction: None,
                killer: None,
            },
            out,
        );
        if self.dead {
            out.effects.push(HealthEffect::Implode);
        }
    }

    /// Oxygen available (§9.1); call only when the character needs oxygen.
    /// `hull` is the character's current hull (its oxygen is used).
    pub fn update_oxygen_available(
        &mut self,
        hull: Option<&mut HullAir>,
        body: &BodyView,
        dt: f32,
        time: f64,
    ) {
        if self.needs_air && time - self.protection_time() > PROTECTION_LIFETIME {
            self.pressure_protection = 0.0;
        }
        let source = if self.needs_water {
            match hull {
                Some(h) if !body.in_water => h.water_percentage,
                _ => 100.0,
            }
        } else {
            match hull {
                None => 0.0,
                Some(_) if body.head_in_water => 0.0,
                Some(h) => {
                    if self.oxygen_available * 0.98 < h.oxygen_percentage() && self.use_hull_oxygen
                    {
                        h.oxygen = (h.oxygen - HULL_OXYGEN_USE * dt).min(h.volume).max(0.0);
                    }
                    h.oxygen_percentage()
                }
            }
        };
        let step = OXYGEN_EASING * dt;
        self.oxygen_available = (self.oxygen_available
            + (source - self.oxygen_available).clamp(-step, step))
        .clamp(0.0, 100.0);
        self.use_hull_oxygen = true;
    }

    /// Oxygen amount (§9.3).
    fn update_oxygen_amount(
        &mut self,
        reg: &AfflictionPrefabs,
        body: &BodyView,
        dt: f32,
        out: &mut HealthOut,
    ) {
        let slot = self.irremovable[3];
        if !self.needs_oxygen(body.in_water) {
            self.set_strength(reg, slot, 0.0, out);
            return;
        }
        let r = self.resistance(reg, &reg.prefabs[self.known.oxygenlow], None);
        let oxygen = self.oxygen(body.in_water);
        let new = if self.unconscious(reg) {
            oxygen - (1.0 - r).max(0.1) * dt
        } else {
            let hold = self.stat(reg, names::HOLD_BREATH_MULTIPLIER);
            if hold <= -1.0 {
                -100.0
            } else if self.oxygen_available < INSUFFICIENT_OXYGEN {
                oxygen - OXYGEN_LOSS * (1.0 - r) / (1.0 + hold) * dt
            } else {
                oxygen + OXYGEN_GAIN * (1.0 + r) * dt
            }
        };
        self.set_oxygen(reg, new.clamp(-100.0, 100.0), body.in_water);
    }

    /// The health update (§7.2).
    pub fn update(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        dt: f32,
        out: &mut HealthOut,
    ) {
        self.speed_multipliers.clear();
        self.speech_impediment = 0.0;
        // 1.
        self.max_vitality = self.compute_max_vitality(reg);
        self.was_in_full_health = self.vitality >= self.max_vitality;
        // 2.
        self.update_oxygen_amount(reg, body, dt, out);
        // 3.
        if self.stun() > 0.0 {
            self.stun_timer += dt;
        } else {
            self.stun_timer = 0.0;
        }
        // 4.
        if !self.god_mode {
            let mut remove = Vec::new();
            let mut update = Vec::new();
            for slot in self.slots() {
                let Some(e) = self.entry(slot) else { continue };
                let p = &reg.prefabs[e.aff.prefab];
                if e.aff.strength <= 0.0 {
                    self.gone(reg, slot, out);
                    if !self.is_irremovable(slot) {
                        remove.push(slot);
                    }
                    continue;
                }
                if p.duration > 0.0 {
                    let left = e.aff.duration - dt;
                    if let Some(aff) = self.aff_mut(slot) {
                        aff.duration = left;
                    }
                    if left <= 0.0 {
                        self.set_strength(reg, slot, 0.0, out);
                        if !self.is_irremovable(slot) {
                            remove.push(slot);
                        }
                        continue;
                    }
                }
                update.push(slot);
            }
            for slot in update {
                let Some(limb) = self.entry(slot).map(|e| e.limb) else {
                    continue;
                };
                let target = limb.and_then(|h| target_limb(body, h));
                self.update_affliction(reg, rng, body, slot, target, dt, out);
                let Some(e) = self.entry(slot) else { continue };
                let p = &reg.prefabs[e.aff.prefab];
                let speed = e.aff.speed_multiplier(p);
                let s = e.aff.strength;
                let mut weighs = None;
                if let Some(aff) = self.aff_mut(slot) {
                    if p.flat_karma_change != 0.0 {
                        if s <= 0.0 || s < p.flat_karma_change_threshold {
                            aff.karma_reached = false;
                        } else if !aff.karma_reached {
                            aff.karma_reached = true;
                            weighs = aff.source;
                        }
                    }
                    aff.dps_timer += dt;
                }
                if let Some(source) = weighs {
                    out.effects.push(HealthEffect::Weighs {
                        source,
                        change: p.flat_karma_change,
                    });
                }
                self.speed_multipliers.push(speed);
            }
            self.remove_queued(&remove);
        }
        // 5.
        let movement = 1.0 + self.stat(reg, names::MOVEMENT_SPEED);
        self.speed_multipliers.push(movement);
        let medium = if body.in_water {
            names::SWIMMING_SPEED
        } else {
            names::WALKING_SPEED
        };
        let medium = 1.0 + self.stat(reg, medium);
        self.speed_multipliers.push(medium);
        // 6.
        let p = self.params.clone();
        if p.constant_health_regeneration > 0.0 {
            self.reduce(
                reg,
                p.constant_health_regeneration * dt,
                Some("damage"),
                None,
                out,
            );
        }
        if p.burn_reduction > 0.0 {
            self.reduce(reg, p.burn_reduction * dt, Some("burn"), None, out);
        }
        if p.bleeding_reduction > 0.0 {
            self.reduce(reg, p.bleeding_reduction * dt, Some("bleeding"), None, out);
        }
        // 7.
        if !self.god_mode {
            self.recalculate_vitality(reg, rng, out);
        }
    }

    /// One affliction's update (`afflictions.md` §5.2) and its class part
    /// (§7).
    #[allow(clippy::too_many_arguments)]
    fn update_affliction(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        slot: usize,
        target: Option<usize>,
        dt: f32,
        out: &mut HealthOut,
    ) {
        let Some((prefab, id)) = self.entry(slot).map(|e| (e.aff.prefab, e.aff.id)) else {
            return;
        };
        if self.resting.contains(&id) {
            return;
        }
        let p = &reg.prefabs[prefab];
        let limb_type = target.and_then(|t| body.limbs.get(t)).map(|l| l.limb_type);
        // 1. Periodic effects.
        if let Some(aff) = self.aff_mut(slot) {
            let source = aff.source;
            for (i, pe) in p.periodic_effects.iter().enumerate() {
                if !pe.runs_at(aff.strength) {
                    continue;
                }
                let Some(timer) = aff.periodic_timers.get_mut(i) else {
                    continue;
                };
                *timer -= dt;
                if *timer <= 0.0 {
                    // Each status effect is applied (OnActive, delta time
                    // 1.0, by the status-effect system after this update)
                    // and the timer is re-rolled once per status effect.
                    for k in 0..pe.status_effects.len() {
                        out.effects
                            .push(HealthEffect::StatusEffects(AfflictionEffectRequest {
                                affliction: prefab,
                                effect: None,
                                periodic: Some(i),
                                status_effect: Some(k),
                                limb: target,
                                source,
                                dt: 1.0,
                            }));
                        *timer = range_f32(rng, pe.min_interval, pe.max_interval);
                    }
                }
            }
        }
        // 2. Active effect.
        let Some(entry) = self.entry(slot) else {
            return;
        };
        if let Some(e) = entry.aff.effect.and_then(|i| p.effects.get(i)) {
            let diminish = entry.aff.diminish.0;
            // 4. Strength change.
            let c = e.strength_change;
            let delta = if c < 0.0 {
                let stat = if p.is_buff {
                    names::BUFF_DURATION_MULTIPLIER
                } else {
                    names::DEBUFF_DURATION_MULTIPLIER
                };
                c * dt * diminish / (1.0 + self.stat(reg, stat))
            } else if c > 0.0 {
                c * dt * (1.0 - self.resistance(reg, p, limb_type))
            } else {
                0.0
            };
            if let Some(aff) = self.aff_mut(slot) {
                let new = (aff.strength + delta).min(p.max_strength).max(0.0);
                if !nearly_equal(new, aff.strength) {
                    aff.effect = p.effect_at(new);
                }
                aff.strength = new;
            }
            // 5. Status effects of the active effect (OnActive with dt),
            // applied by the status-effect system after this update.
            if let Some((Some(effect), source)) =
                self.entry(slot).map(|x| (x.aff.effect, x.aff.source))
                && p.effects
                    .get(effect)
                    .is_some_and(|x| !x.status_effects.is_empty())
            {
                out.effects
                    .push(HealthEffect::StatusEffects(AfflictionEffectRequest {
                        affliction: prefab,
                        effect: Some(effect),
                        periodic: None,
                        status_effect: None,
                        limb: target,
                        source,
                        dt,
                    }));
            }
            // 6. Convulsions.
            if e.convulse_amount > 0.0 {
                for (i, l) in body.limbs.iter().enumerate() {
                    if l.severed || l.hidden {
                        continue;
                    }
                    let f = value(rng) * l.mass * e.convulse_amount;
                    let impulse = vector(rng, f);
                    out.effects.push(HealthEffect::Impulse {
                        limb: i,
                        impulse,
                        cap: Some(CONVULSION_CAP),
                    });
                }
            }
        }
        match p.class {
            AfflictionClass::Bleeding => self.update_bleeding(reg, slot, limb_type, dt, out),
            AfflictionClass::Husk => self.update_husk(reg, rng, body, slot, dt, out),
            AfflictionClass::SpaceHerpes => self.update_herpes(reg, rng, body, slot, dt, out),
            AfflictionClass::BuffDurationIncrease => self.update_buff_duration(reg, slot),
            AfflictionClass::Generic | AfflictionClass::Psychosis => {}
        }
    }

    /// Bleeding feeds bloodloss (`afflictions.md` §7.1).
    fn update_bleeding(
        &mut self,
        reg: &AfflictionPrefabs,
        slot: usize,
        limb_type: Option<LimbType>,
        dt: f32,
        out: &mut HealthOut,
    ) {
        let Some(e) = self.entry(slot) else { return };
        let (s, source) = (e.aff.strength, e.aff.source);
        let r = self.resistance(reg, &reg.prefabs[self.known.bloodloss], limb_type);
        let bl = self.irremovable[0];
        let current = self.entry(bl).map_or(0.0, |e| e.aff.strength);
        // Matches original behaviour: 1/60 of the bleeding strength per
        // second.
        self.set_strength(reg, bl, current + s * (1.0 - r) / 60.0 * dt, out);
        if source.is_some()
            && let Some(aff) = self.aff_mut(bl)
        {
            aff.source = source;
        }
    }

    /// Buff duration increase (`afflictions.md` §7.5).
    fn update_buff_duration(&mut self, reg: &AfflictionPrefabs, slot: usize) {
        let Some(e) = self.entry(slot) else { return };
        let p = &reg.prefabs[e.aff.prefab];
        let (s, id) = (e.aff.strength, e.aff.id);
        let m = 1.0 / e.aff.buff_multiplier(p).max(0.001);
        for other in self.slots() {
            if other == slot {
                continue;
            }
            let Some(o) = self.entries[other].as_mut() else {
                continue;
            };
            if s <= 0.0 {
                if o.aff.diminish.1 == Some(id) {
                    o.aff.diminish = (1.0, None);
                }
                continue;
            }
            if !reg.prefabs[o.aff.prefab].is_buff {
                continue;
            }
            let keeps = o.aff.diminish.0 < m && o.aff.diminish.1 != Some(id);
            if !keeps {
                o.aff.diminish = (m, Some(id));
            }
        }
    }

    /// Space herpes (`afflictions.md` §7.4), single player / server.
    fn update_herpes(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        slot: usize,
        dt: f32,
        out: &mut HealthOut,
    ) {
        let Some(e) = self.entry(slot) else { return };
        let s = e.aff.strength;
        let Some(mut st) = e.aff.herpes.clone() else {
            return;
        };
        let mut toggle_reduce = None;
        st.invert_cooldown -= dt;
        if st.invert_cooldown <= 0.0 {
            st.invert_cooldown = (180.0 - s) * range_f32(rng, 0.7, 1.3);
            st.invert_duration = lerp(10.0, 60.0, s / 100.0) * range_f32(rng, 0.7, 1.3);
        } else if st.invert_duration > 0.0 {
            st.toggle -= dt;
            if st.toggle <= 0.0 {
                st.toggle = 5.0;
                toggle_reduce = Some(range_f32(rng, 0.0, 1.0) < 0.5);
            }
            st.invert_duration -= dt;
        }
        let mut stun = None;
        if s > 50.0 {
            st.stun_cooldown -= dt;
            if st.stun_cooldown <= 0.0 {
                st.stun_cooldown = (180.0 - s) * range_f32(rng, 0.7, 1.3);
                stun = Some(lerp(3.0, 10.0, s / 100.0) * range_f32(rng, 0.7, 1.3));
            }
        }
        if let Some(aff) = self.aff_mut(slot) {
            aff.herpes = Some(st);
        }
        if let (Some(reduce), Some(invert)) = (toggle_reduce, self.known.invertcontrols) {
            if reduce {
                let id = reg.prefabs[invert].identifier.clone();
                self.reduce(reg, 100.0, Some(&id), None, out);
            } else {
                let t = AttackAffliction::new(invert, 5.0);
                self.apply_affliction(reg, rng, body, out, None, &t, true);
            }
        }
        if let Some(stun) = stun {
            self.set_stun(reg, stun, false, body, out);
        }
    }

    /// Husk infection stages (`afflictions.md` §7.2).
    fn update_husk(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        slot: usize,
        dt: f32,
        out: &mut HealthOut,
    ) {
        let Some(e) = self.entry(slot) else { return };
        let p = &reg.prefabs[e.aff.prefab];
        let Some(h) = p.husk.clone() else { return };
        let s = e.aff.strength;
        let Some(aff) = self.aff_mut(slot) else {
            return;
        };
        let Some(state) = aff.husk.as_mut() else {
            return;
        };
        state.highest = state.highest.max(s);
        state.subscribed = true;
        // A growing infection tells of each new stage once.
        let early = state.stage == HuskStage::Dormant && s < h.dormant_threshold * 0.5;
        if h.send_messages && state.told != Some(state.stage) && state.highest <= s && !early {
            state.told = Some(state.stage);
            let mute = state.stage == HuskStage::Transition && !h.cause_speech_impediment;
            if !mute {
                out.effects.push(HealthEffect::HuskMessage(state.stage));
            }
        }
        let stage = state.stage;
        let stun_on_activation = state.stun_on_activation;
        if s < h.dormant_threshold {
            self.husk_deactivate(reg, slot, out);
            if s > h.dormant_threshold.min(1.0) {
                self.set_husk_stage(slot, HuskStage::Dormant);
            }
        } else if s < h.active_threshold {
            self.husk_deactivate(reg, slot, out);
            if h.cause_speech_impediment {
                self.speech_impediment = self.speech_impediment.max(30.0);
            }
            self.set_husk_stage(slot, HuskStage::Transition);
        } else if s < h.transition_threshold {
            if stage != HuskStage::Active && stun_on_activation {
                let stun = range_f32(rng, 2.0, 3.0);
                self.set_stun(reg, stun, false, body, out);
            }
            self.speech_impediment = self.speech_impediment.max(100.0);
            self.set_husk_stage(slot, HuskStage::Active);
            self.husk_activate(reg, slot, out);
        } else {
            self.set_husk_stage(slot, HuskStage::Final);
            self.husk_activate(reg, slot, out);
            self.husk_final_damage(reg, rng, body, slot, dt, out);
            self.set_stun(reg, 5.0, false, body, out);
        }
    }

    fn set_husk_stage(&mut self, slot: usize, stage: HuskStage) {
        if let Some(state) = self.aff_mut(slot).and_then(|a| a.husk.as_mut()) {
            state.stage = stage;
        }
    }

    fn husk_activate(&mut self, reg: &AfflictionPrefabs, slot: usize, out: &mut HealthOut) {
        let Some(prefab) = self.entry(slot).map(|e| e.aff.prefab) else {
            return;
        };
        let needs_air = reg.prefabs[prefab]
            .husk
            .as_ref()
            .is_some_and(|h| h.needs_air);
        let uses_appendage = self.uses_husk_appendage;
        let Some(state) = self.aff_mut(slot).and_then(|a| a.husk.as_mut()) else {
            return;
        };
        if !state.attached && uses_appendage {
            state.attached = true;
            out.effects.push(HealthEffect::HuskAppendage {
                affliction: prefab,
                attach: true,
            });
        }
        if !needs_air {
            state.removed_air = true;
            self.needs_air = false;
        }
        self.speech_impediment = self.speech_impediment.max(100.0);
    }

    /// Husk deactivation (§7.2 step 5): restores the need for air unless
    /// another husk affliction keeps it off, and removes the appendage.
    pub(crate) fn husk_deactivate(
        &mut self,
        reg: &AfflictionPrefabs,
        slot: usize,
        out: &mut HealthOut,
    ) {
        let Some(e) = self.entry(slot) else { return };
        let prefab = e.aff.prefab;
        let Some(state) = e.aff.husk.clone() else {
            return;
        };
        if state.removed_air {
            let other = self.slots().into_iter().any(|o| {
                o != slot
                    && self.entry(o).is_some_and(|oe| {
                        oe.aff.strength > 0.0
                            && reg.prefabs[oe.aff.prefab]
                                .husk
                                .as_ref()
                                .is_some_and(|h| !h.needs_air)
                    })
            });
            if !other {
                self.needs_air = self.needs_air_default;
            }
        }
        if let Some(st) = self.aff_mut(slot).and_then(|a| a.husk.as_mut()) {
            st.removed_air = false;
            if st.attached {
                st.attached = false;
                out.effects.push(HealthEffect::HuskAppendage {
                    affliction: prefab,
                    attach: false,
                });
            }
        }
    }

    /// Final-stage husk damage every 0.1 s (§7.2 step 6).
    fn husk_final_damage(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        slot: usize,
        dt: f32,
        out: &mut HealthOut,
    ) {
        let Some(state) = self.aff_mut(slot).and_then(|a| a.husk.as_mut()) else {
            return;
        };
        if !husk_final_due(&mut state.final_timer, dt) {
            return;
        }
        let Some(internal) = self.known.internaldamage else {
            return;
        };
        let limbs: Vec<usize> = body
            .limbs
            .iter()
            .enumerate()
            .filter(|(_, l)| !l.ignore_collisions && !l.severed && !l.hidden)
            .map(|(i, _)| i)
            .collect();
        let n = limbs.len() as f32;
        for i in limbs {
            let r = value(rng);
            if r == 0.0 {
                continue;
            }
            let dmg = r / n * 2.0;
            let impulse = vector(rng, dmg * body.limbs[i].mass * 5.0);
            out.effects.push(HealthEffect::Impulse {
                limb: i,
                impulse,
                cap: None,
            });
            let t = AttackAffliction::new(internal, dmg);
            self.damage_limb(reg, rng, body, out, i, &[t], 0.0, 1.0, None, false);
        }
        self.recalculate_vitality(reg, rng, out);
    }
}

/// The limb an affliction on limb health `health` acts through (§7.2 step
/// 4.2): the last limb of that health that is neither severed nor hidden,
/// else the main limb. (The original prefers amputable limbs first; the
/// body does not track amputation yet.)
pub(crate) fn target_limb(body: &BodyView, health: usize) -> Option<usize> {
    body.limbs
        .iter()
        .enumerate()
        .rev()
        .find(|(_, l)| l.health_index == Some(health) && !l.severed && !l.hidden)
        .map(|(i, _)| i)
        .or(body.main_limb)
}
