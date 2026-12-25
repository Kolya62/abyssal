// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The health of a character as the network tells it: which afflictions it has and how strong they
//! are.
//!
//! Rules: `docs/specs/net-entity-events.md` §11, `docs/specs/net-client-simulation.md` §4.

use abyssal_content::afflictions::AfflictionPrefabs;
use abyssal_core::random::MtRandom;

use super::CauseOfDeath;
use super::container::{BodyView, CharacterHealth, Entry, HealthOut};
use crate::EntityId;
use crate::sim::Simulation;

/// One affliction.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NetAffliction {
    /// The prefab's index.
    pub prefab: usize,
    /// How strong.
    pub strength: f32,
    /// The limb health it is on; `None`: the whole body.
    pub limb: Option<usize>,
    /// The timers of its periodic effects (s).
    pub timers: Vec<f32>,
}

impl CharacterHealth {
    /// The afflictions the clients hear of: those strong enough to do anything.
    #[must_use]
    pub fn net_afflictions(&self, reg: &AfflictionPrefabs) -> Vec<NetAffliction> {
        self.afflictions()
            .filter(|(a, _)| {
                a.strength > 0.0 && a.strength >= reg.prefabs[a.prefab].activation_threshold
            })
            .map(|(a, limb)| NetAffliction {
                prefab: a.prefab,
                strength: a.strength,
                limb,
                timers: a.periodic_timers.clone(),
            })
            .collect()
    }

    /// Makes the afflictions those the server has told.
    pub(crate) fn tell(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        out: &mut HealthOut,
        told: &[NetAffliction],
    ) {
        let is = |e: &Entry, a: &NetAffliction| e.aff.prefab == a.prefab && e.limb == a.limb;
        for slot in self.slots() {
            let known = self
                .entry(slot)
                .is_some_and(|e| told.iter().any(|a| is(e, a)));
            if !known {
                self.set_strength(reg, slot, 0.0, out);
            }
        }
        for a in told {
            if a.prefab >= reg.prefabs.len() || a.limb.is_some_and(|l| l >= self.limbs.len()) {
                continue;
            }
            let slot = self
                .slots()
                .into_iter()
                .find(|&s| self.entry(s).is_some_and(|e| is(e, a)));
            match slot {
                Some(slot) => {
                    self.set_strength(reg, slot, a.strength, out);
                    if slot == self.irremovable[1] {
                        self.set_stun(reg, a.strength, true, body, out);
                    }
                    if let Some(aff) = self.aff_mut(slot) {
                        for (own, told) in aff.periodic_timers.iter_mut().zip(&a.timers) {
                            *own = *told;
                        }
                    }
                }
                None => {
                    let mut aff = self.instance(reg, a.prefab, a.strength, None, rng);
                    for (own, told) in aff.periodic_timers.iter_mut().zip(&a.timers) {
                        *own = *told;
                    }
                    self.insert(Entry { aff, limb: a.limb });
                }
            }
        }
        self.calculate_vitality(reg);
    }
}

impl Simulation {
    /// Makes a character's afflictions those the server has told.
    pub fn net_set_afflictions(&mut self, id: EntityId, told: &[NetAffliction]) -> bool {
        self.health_call(id, |hc, _, _| {
            hc.health.tell(hc.reg, hc.rng, hc.body, hc.out, told);
        })
        .is_some()
    }

    /// Kills a character because the server says so.
    pub fn net_kill(&mut self, id: EntityId, cause: CauseOfDeath) -> bool {
        self.as_told(|sim| {
            let Some(health) = sim.character_health_mut(id) else {
                return false;
            };
            let waits = std::mem::replace(&mut health.told_when_dead, false);
            sim.kill_with_cause(id, cause);
            if let Some(health) = sim.character_health_mut(id) {
                health.told_when_dead = waits;
            }
            true
        })
    }

    /// The joints of a character that are severed.
    #[must_use]
    pub fn net_severed_joints(&self, id: EntityId) -> Vec<usize> {
        self.character(id)
            .map(|(_, rd)| {
                rd.joints
                    .iter()
                    .enumerate()
                    .filter(|(_, j)| j.as_ref().is_some_and(|j| j.severed))
                    .map(|(i, _)| i)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Severs the joints the server names, if they are not yet.
    pub fn net_sever(&mut self, id: EntityId, joints: &[usize], silent: bool) {
        let done = self.net_severed_joints(id);
        let new: Vec<usize> = joints
            .iter()
            .copied()
            .filter(|j| !done.contains(j))
            .collect();
        if new.is_empty() {
            return;
        }
        if silent {
            let list: Vec<String> = new.iter().map(usize::to_string).collect();
            self.load_saved_health(id, &[], &list.join(","));
        } else {
            for joint in new {
                self.sever_joint(id, joint);
            }
        }
    }
}
