// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What ails a character and which items help: for bots that treat others
//! and themselves.
//!
//! Rules: `docs/specs/character-health.md` §15.3 (suitable treatments),
//! `docs/specs/ai-objectives.md` §8.1 (vitality factor, treatable
//! afflictions), §8.3 (severity).

use std::collections::BTreeMap;

use abyssal_content::afflictions::AfflictionPrefabs;
use bevy_ecs::prelude::{Entity, World};

use super::{Affliction, AfflictionRegistry, CharacterHealth, Healths};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::{EffectLists, Target};

/// How much other limbs' wounds of the same kind count.
const OTHER_LIMBS: f32 = 0.3;
/// How far bots look ahead (s).
const AHEAD: f32 = 10.0;

/// What running effects will add to an affliction per second, and for how
/// long.
#[derive(Debug, Clone, Default)]
struct Running(Vec<(String, f32)>);

/// A patient's afflictions with what is being done about them.
pub struct Patient<'a> {
    health: &'a CharacterHealth,
    reg: &'a AfflictionPrefabs,
    ragdoll: &'a Ragdoll,
    running: Running,
}

/// One affliction of a patient.
#[derive(Debug, Clone, Copy)]
pub struct Ailment<'a> {
    affliction: &'a Affliction,
    /// Its limb health (`None` = the whole body).
    pub place: Option<usize>,
}

impl<'a> Patient<'a> {
    /// Reads a character.
    pub fn read(world: &'a World, e: Entity) -> Option<Self> {
        let id = world.get::<Character>(e)?.id;
        let health = world.get_resource::<Healths>()?.0.get(&id)?;
        let reg = &*world.get_resource::<AfflictionRegistry>()?.0;
        let mut running = Running::default();
        let on = |t: &Target| matches!(t, Target::Character(c) | Target::Limb(c, _) if *c == e);
        for d in world
            .get_resource::<EffectLists>()
            .map(|l| l.duration.as_slice())
            .unwrap_or_default()
        {
            if !d.targets.iter().any(on) {
                continue;
            }
            let time = d.timer.min(AHEAD);
            for a in &d.effect.def.afflictions {
                running
                    .0
                    .push((a.identifier.to_lowercase(), a.strength * time));
            }
            for r in &d.effect.def.reduce_afflictions {
                running.0.push((r.key.clone(), -r.amount * time));
            }
        }
        Some(Self {
            health,
            reg,
            ragdoll: world.get::<Ragdoll>(e)?,
            running,
        })
    }

    fn ailments(&self) -> impl Iterator<Item = Ailment<'a>> {
        self.health
            .afflictions()
            .map(|(affliction, place)| Ailment { affliction, place })
    }

    fn prefab(&self, a: &Ailment<'_>) -> &'a abyssal_content::afflictions::AfflictionPrefab {
        &self.reg.prefabs[a.affliction.prefab]
    }

    /// Another affliction makes treating this one pointless.
    fn overruled(&self, a: &Ailment<'_>) -> bool {
        let ignored = &self.prefab(a).ignore_treatment_if_afflicted_by;
        !ignored.is_empty()
            && self.ailments().any(|o| {
                let id = &self.prefab(&o).identifier;
                ignored.iter().any(|i| i.eq_ignore_ascii_case(id))
            })
    }

    /// The same wounds on other limbs, weighed.
    fn elsewhere(&self, a: &Ailment<'_>) -> f32 {
        if !self.prefab(a).limb_specific {
            return 0.0;
        }
        self.ailments()
            .filter(|o| o.affliction.prefab == a.affliction.prefab && o.place != a.place)
            .map(|o| o.affliction.strength * OTHER_LIMBS)
            .sum()
    }

    /// The strength in ten seconds, with what is running.
    fn predicted(&self, a: &Ailment<'_>) -> f32 {
        let p = self.prefab(a);
        let change: f32 = self
            .running
            .0
            .iter()
            .filter(|(k, _)| p.matches(k))
            .map(|(_, v)| v)
            .sum();
        (a.affliction.strength + change).clamp(0.0, p.max_strength)
    }

    /// Afflictions worth an item; `all` = also those too weak to bother.
    pub fn treatable(&self, all: bool) -> Vec<Ailment<'a>> {
        self.ailments()
            .filter(|a| {
                let p = self.prefab(a);
                !p.is_buff
                    && !p.treatments.is_empty()
                    && (all || a.affliction.strength + self.elsewhere(a) >= p.treatment_threshold)
                    && !self.overruled(a)
            })
            .collect()
    }

    /// Σ bleeding on all limbs.
    pub fn bleeding(&self) -> f32 {
        self.ailments()
            .filter(|a| self.prefab(a).is_type("bleeding"))
            .map(|a| a.affliction.strength)
            .sum()
    }

    /// Oxygen (−100…100).
    pub fn oxygen(&self) -> f32 {
        self.health.oxygen(self.ragdoll.in_water)
    }

    /// How well the patient is (0…100, §8.1).
    pub fn vitality_factor(&self) -> f32 {
        let mut v = 100.0 - 2.0 * self.bleeding() + self.oxygen().min(0.0);
        let most = self.health.max_vitality;
        for a in self.treatable(true) {
            let p = self.prefab(&a);
            v -= self
                .health
                .decrease_at(self.reg, a.affliction, a.place, self.predicted(&a))
                / most
                * 100.0;
            if a.affliction.strength > p.treatment_threshold
                && !p.vitality_loss_required_for_treatment
            {
                v -= a.affliction.strength;
            }
        }
        v.clamp(0.0, 100.0)
    }

    /// Item identifiers with what they are worth, for one limb health's
    /// afflictions (and the whole body's) or for everything.
    pub fn suitable(&self, place: Option<usize>) -> BTreeMap<String, f32> {
        let mut out = BTreeMap::new();
        for a in self.ailments() {
            let p = self.prefab(&a);
            if let Some(place) = place
                && p.limb_specific
                && a.place != Some(place)
            {
                continue;
            }
            if self.overruled(&a) {
                continue;
            }
            let strength = self.predicted(&a);
            let total = strength + self.elsewhere(&a);
            for (item, worth) in &p.treatments {
                let mut v = worth * strength;
                if v > 0.0 && total < p.treatment_threshold {
                    continue;
                }
                if *worth > strength {
                    // Too strong a medicine for so little.
                    v /= (worth / strength).clamp(1.0, 10.0);
                }
                *out.entry(item.to_lowercase()).or_insert(0.0) += v;
            }
        }
        out
    }

    /// Everything but buffs, what hurts most first.
    pub fn by_severity(&self) -> Vec<Ailment<'a>> {
        let mut list: Vec<Ailment<'a>> = self
            .ailments()
            .filter(|a| !self.prefab(a).is_buff)
            .collect();
        let part = |a: &Ailment<'_>| a.affliction.strength / self.prefab(a).max_strength;
        list.sort_by(|a, b| {
            b.affliction
                .dps
                .total_cmp(&a.affliction.dps)
                .then(part(b).total_cmp(&part(a)))
        });
        list
    }

    /// What an item is worth against one affliction.
    pub fn worth(&self, a: &Ailment<'_>, item: &str) -> f32 {
        self.prefab(a)
            .treatments
            .iter()
            .find(|(i, _)| i.eq_ignore_ascii_case(item))
            .map_or(0.0, |(_, v)| *v)
    }

    /// The limb an affliction is treated at (`None` = the whole body).
    pub fn limb_of(&self, a: &Ailment<'_>) -> Option<usize> {
        let place = i32::try_from(a.place?).ok()?;
        let params = &self.ragdoll.params.limbs;
        self.ragdoll.limbs.iter().position(|l| {
            params
                .iter()
                .any(|p| p.id >= 0 && p.id as usize == l.id && p.health_index == place)
        })
    }

    /// Bleeding strong enough to be treated.
    pub fn bleeds_badly(&self) -> bool {
        let limit = self
            .reg
            .index("bleeding")
            .map_or(0.0, |i| self.reg.prefabs[i].treatment_threshold);
        self.bleeding() > limit
    }
}
