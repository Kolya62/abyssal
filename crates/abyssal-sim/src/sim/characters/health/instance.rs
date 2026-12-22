// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! One affliction instance: strength and its setters, the cached active
//! effect and the per-instance state of the special classes.
//!
//! Rules: `docs/specs/afflictions.md` §5.1 (state, setters, creation), §5.3
//! (getters), §7.2 (husk setter cap), §7.4 (space herpes timers).

use abyssal_content::afflictions::{AfflictionClass, AfflictionEffect, AfflictionPrefab, lerp};
use abyssal_content::characters::LimbType;
use abyssal_core::random::{MtRandom, range_f32};

use crate::EntityId;

/// Husk infection stage (`afflictions.md` §7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HuskStage {
    /// Not yet dormant.
    Initial,
    /// Dormant.
    Dormant,
    /// Speech impediment, transition towards active.
    Transition,
    /// Active: appendage, no need for air.
    Active,
    /// Final: damage every 0.1 s.
    Final,
}

/// Per-instance husk state.
#[derive(Debug, Clone, PartialEq)]
pub struct HuskState {
    /// Current stage.
    pub stage: HuskStage,
    /// Highest strength reached.
    pub highest: f32,
    /// Stun when the active stage starts.
    pub stun_on_activation: bool,
    /// The appendage is attached (hook).
    pub attached: bool,
    /// This instance switched the need for air off.
    pub removed_air: bool,
    /// Listens to the character's death.
    pub subscribed: bool,
    /// Final damage cooldown.
    pub final_timer: f32,
    /// The stage of the last message.
    pub told: Option<HuskStage>,
}

impl Default for HuskState {
    fn default() -> Self {
        Self {
            stage: HuskStage::Initial,
            highest: 0.0,
            stun_on_activation: false,
            attached: false,
            removed_air: false,
            subscribed: false,
            final_timer: 0.0,
            told: None,
        }
    }
}

/// Per-instance space herpes timers (`afflictions.md` §7.4).
#[derive(Debug, Clone, PartialEq)]
pub struct HerpesState {
    /// Seconds until the next inverted-controls period.
    pub invert_cooldown: f32,
    /// Seconds left of the current period.
    pub invert_duration: f32,
    /// Seconds until the next toggle.
    pub toggle: f32,
    /// Seconds until the next stun.
    pub stun_cooldown: f32,
}

impl Default for HerpesState {
    fn default() -> Self {
        Self {
            invert_cooldown: 60.0,
            invert_duration: 0.0,
            toggle: 0.0,
            stun_cooldown: 60.0,
        }
    }
}

/// What a strength write did besides changing the strength.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SetResult {
    /// Nothing else.
    Done,
    /// A husk instance went from > 0 to ≤ 0 and must deactivate.
    HuskDeactivated,
}

/// An affliction attached to a character.
#[derive(Debug, Clone, PartialEq)]
pub struct Affliction {
    /// Index into the affliction registry.
    pub prefab: usize,
    /// Unique id within the character (buff diminish sources).
    pub id: u64,
    /// Strength.
    pub strength: f32,
    /// First positive strength written through the setter (or by
    /// [`Affliction::set_strength_raw`]).
    pub non_clamped: Option<f32>,
    /// Seconds left (prefab duration), reset when the strength rises.
    pub duration: f32,
    /// Periodic effect timers.
    pub periodic_timers: Vec<f32>,
    /// Character that caused it.
    pub source: Option<EntityId>,
    /// Damage-per-second estimate (`character-health.md` §6.3).
    pub dps: f32,
    pub(crate) dps_timer: f32,
    pub(crate) previous_decrease: f32,
    /// Strength-diminish multiplier and the buff-duration instance that set
    /// it (`afflictions.md` §7.5).
    pub diminish: (f32, Option<u64>),
    /// Flat karma threshold reached (`character-health.md` §7.4).
    pub karma_reached: bool,
    /// The active effect, reselected when the strength changes.
    pub effect: Option<usize>,
    /// Husk state (husk prefabs only).
    pub husk: Option<HuskState>,
    /// Space herpes state.
    pub herpes: Option<HerpesState>,
}

impl Affliction {
    /// A new instance (§5.1.1 creation): the strength is stored unclamped,
    /// the duration is the prefab's and one periodic timer per periodic
    /// effect is drawn from the unsynced stream, in order.
    pub fn new(
        prefab_index: usize,
        prefab: &AfflictionPrefab,
        strength: f32,
        source: Option<EntityId>,
        id: u64,
        rng: &mut MtRandom,
    ) -> Self {
        let periodic_timers = prefab
            .periodic_effects
            .iter()
            .map(|p| range_f32(rng, p.min_interval, p.max_interval))
            .collect();
        Self {
            prefab: prefab_index,
            id,
            strength,
            non_clamped: (strength > 0.0).then_some(strength),
            duration: prefab.duration,
            periodic_timers,
            source,
            dps: 0.0,
            dps_timer: 0.0,
            previous_decrease: 0.0,
            diminish: (1.0, None),
            karma_reached: false,
            effect: prefab.effect_at(strength),
            husk: prefab.husk.is_some().then(HuskState::default),
            herpes: (prefab.class == AfflictionClass::SpaceHerpes).then(HerpesState::default),
        }
    }

    /// The strength property setter (§5.1.1; husk prefabs use the §7.2
    /// override). `game_running`: a session exists and runs (husk stun on
    /// activation).
    pub(crate) fn set_strength(
        &mut self,
        prefab: &AfflictionPrefab,
        value: f32,
        game_running: bool,
    ) -> SetResult {
        if !value.is_finite() {
            return SetResult::Done;
        }
        if let (Some(h), Some(state)) = (&prefab.husk, self.husk.as_mut()) {
            let current = self.strength;
            // Matches original behaviour: outside sources can raise the
            // infection only to just below the dormant threshold, or just
            // above the active threshold once past it.
            let cap = current.max(if current > h.active_threshold {
                h.active_threshold + 1.0
            } else {
                h.dormant_threshold - 1.0
            });
            let new = value.min(cap).max(0.0);
            self.strength = new;
            state.stun_on_activation = game_running;
            self.effect = prefab.effect_at(new);
            if current > 0.0 && new <= 0.0 {
                state.highest = 0.0;
                return SetResult::HuskDeactivated;
            }
            return SetResult::Done;
        }
        if self.non_clamped.is_none() && value > 0.0 {
            self.non_clamped = Some(value);
        }
        let new = value.min(prefab.max_strength).max(0.0);
        if new > self.strength {
            self.duration = prefab.duration;
        }
        self.strength = new;
        self.effect = prefab.effect_at(new);
        SetResult::Done
    }

    /// `SetStrength` (§5.1.1): unclamped, no duration reset.
    pub fn set_strength_raw(&mut self, prefab: &AfflictionPrefab, value: f32) {
        if !value.is_finite() {
            return;
        }
        self.strength = value;
        self.non_clamped = Some(value);
        self.effect = prefab.effect_at(value);
    }

    /// The active effect when the strength is at or above the activation
    /// threshold (the getters' condition, §5.3).
    pub fn active<'p>(&self, prefab: &'p AfflictionPrefab) -> Option<&'p AfflictionEffect> {
        if self.strength < prefab.activation_threshold {
            return None;
        }
        self.effect.and_then(|i| prefab.effects.get(i))
    }

    /// Factor of the current strength in the active effect.
    pub fn factor(&self, effect: &AfflictionEffect) -> f32 {
        effect.factor(self.strength)
    }

    /// Vitality decrease for max vitality `m` without limb multipliers
    /// (§3.4).
    pub fn vitality_decrease(&self, prefab: &AfflictionPrefab, m: f32) -> f32 {
        prefab.vitality_decrease(self.effect, self.strength, m)
    }

    /// Movement speed multiplier (1 when inactive).
    pub fn speed_multiplier(&self, prefab: &AfflictionPrefab) -> f32 {
        self.active(prefab).map_or(1.0, |e| {
            lerp(
                e.min_speed_multiplier,
                e.max_speed_multiplier,
                self.factor(e),
            )
        })
    }

    /// Skill multiplier (1 when inactive).
    pub fn skill_multiplier(&self, prefab: &AfflictionPrefab) -> f32 {
        self.active(prefab).map_or(1.0, |e| {
            lerp(
                e.min_skill_multiplier,
                e.max_skill_multiplier,
                self.factor(e),
            )
        })
    }

    /// Resistance to `target` for limb type `limb` (0 when inactive or not
    /// listed, §5.3).
    pub fn resistance(
        &self,
        prefab: &AfflictionPrefab,
        target: &AfflictionPrefab,
        limb: Option<LimbType>,
    ) -> f32 {
        let Some(e) = self.active(prefab) else {
            return 0.0;
        };
        let listed = e.resistance_for.iter().any(|r| target.matches(r));
        let limb_ok = match limb {
            None => true,
            Some(l) => e.resistance_limbs.is_empty() || e.resistance_limbs.contains(&l),
        };
        if listed && limb_ok {
            lerp(e.min_resistance, e.max_resistance, self.factor(e))
        } else {
            0.0
        }
    }

    /// Stat value of `stat` (lower-cased name; 0 when inactive).
    pub fn stat_value(&self, prefab: &AfflictionPrefab, stat: &str) -> f32 {
        self.active(prefab)
            .and_then(|e| {
                let f = self.factor(e);
                e.stat_values
                    .iter()
                    .find(|s| s.stat == stat)
                    .map(|s| lerp(s.min, s.max, f))
            })
            .unwrap_or(0.0)
    }

    /// Whether the active effect sets ability flag `flag` (lower-cased).
    pub fn has_flag(&self, prefab: &AfflictionPrefab, flag: &str) -> bool {
        self.active(prefab)
            .is_some_and(|e| e.ability_flags.iter().any(|f| f == flag))
    }

    /// Buff multiplier of a buff-duration affliction (§7.5): 1 below the
    /// activation threshold or without an effect.
    pub fn buff_multiplier(&self, prefab: &AfflictionPrefab) -> f32 {
        self.active(prefab).map_or(1.0, |e| {
            lerp(e.min_buff_multiplier, e.max_buff_multiplier, self.factor(e))
        })
    }
}
