// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Loading a character's saved `<health>` element (campaign crew).
//! Rules: `docs/specs/character-health.md` §17 (load), `docs/specs/save-format.md`
//! §5.9.5.

use abyssal_core::random::MtRandom;

use super::container::{CharacterHealth, Entry, HealthOut};
use crate::EntityId;
use crate::sim::Simulation;
use abyssal_content::afflictions::AfflictionPrefabs;

/// One saved affliction: whole body (`limb` = `None`) or on a limb health
/// index.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedAffliction {
    /// The `LimbHealth` index it was saved under; `None` = whole body.
    pub limb: Option<i32>,
    /// Prefab identifier.
    pub identifier: String,
    /// Saved strength (used unclamped, §17).
    pub strength: f32,
}

impl CharacterHealth {
    /// Applies saved afflictions (§17): a limb index out of range or an
    /// unknown identifier is an error and skipped; an irremovable prefab sets
    /// the existing instance's strength through the setter; any other is
    /// inserted directly with its stored strength (no admission rules, its
    /// periodic timers drawn on `rng`). Returns the errors.
    pub fn load_saved(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        out: &mut HealthOut,
        saved: &[SavedAffliction],
    ) -> Vec<String> {
        let mut errors = Vec::new();
        for a in saved {
            let limb = match a.limb {
                None => None,
                Some(i) => match usize::try_from(i).ok().filter(|&i| i < self.limbs.len()) {
                    Some(i) => Some(i),
                    None => {
                        errors.push(format!(
                            "limb health index {i} out of range ({} limb healths)",
                            self.limbs.len()
                        ));
                        continue;
                    }
                },
            };
            let Some(prefab) = reg.index(&a.identifier) else {
                errors.push(format!("unknown affliction \"{}\"", a.identifier));
                continue;
            };
            let irremovable = self
                .irremovable
                .iter()
                .copied()
                .find(|&slot| self.entry(slot).is_some_and(|e| e.aff.prefab == prefab));
            match irremovable {
                Some(slot) => self.set_strength(reg, slot, a.strength, out),
                None => {
                    let aff = self.instance(reg, prefab, a.strength, None, rng);
                    self.insert(Entry { aff, limb });
                }
            }
        }
        errors
    }
}

impl Simulation {
    /// Restores a crew member's saved health (`character-health.md` §17):
    /// the afflictions, then the severed joints without effects. Returns
    /// the errors (also logged by the caller).
    pub fn load_saved_health(
        &mut self,
        id: EntityId,
        afflictions: &[SavedAffliction],
        severed_joints: &str,
    ) -> Vec<String> {
        let errors = self
            .health_call(id, |hc, _, _| {
                hc.health.load_saved(hc.reg, hc.rng, hc.out, afflictions)
            })
            .unwrap_or_else(|| vec![format!("character {} has no health", id.0)]);
        if !severed_joints.trim().is_empty()
            && let Some(e) = self.character_entity(id)
        {
            crate::sim::characters::prosthetics::load_severed_joints(
                self.world_mut(),
                e,
                severed_joints,
            );
        }
        errors
    }
}
