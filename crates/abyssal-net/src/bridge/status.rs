// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The health status block: a character's afflictions, death and severed limbs.
//!
//! Rules: `docs/specs/net-entity-events.md` §11, `docs/specs/net-client-simulation.md` §4.

use abyssal_content::afflictions::AfflictionPrefabs;
use abyssal_sim::sim::characters::health::container::{CauseOfDeath, CauseOfDeathType};
use abyssal_sim::sim::characters::health::told::NetAffliction;
use abyssal_sim::{EntityId, Simulation};

use crate::character_events::{AfflictionState, Death, HealthState, Life, Severed, StatusState};
use crate::codec::Quant;

fn told_affliction(reg: &AfflictionPrefabs, a: &NetAffliction) -> AfflictionState {
    let p = &reg.prefabs[a.prefab];
    let part = |v: f32, max: f32| {
        Quant(if max > 0.0 {
            (v / max).clamp(0.0, 1.0)
        } else {
            0.0
        })
    };
    AfflictionState {
        prefab: p.uint_id,
        strength: part(a.strength, p.max_strength),
        timers: a
            .timers
            .iter()
            .zip(&p.periodic_effects)
            .map(|(&t, e)| {
                // On a limb the range starts at the shortest interval, on the body at zero.
                let from = if a.limb.is_some() {
                    e.min_interval
                } else {
                    0.0
                };
                part(t - from, e.max_interval - from)
            })
            .collect(),
    }
}

fn known_affliction(
    reg: &AfflictionPrefabs,
    a: &AfflictionState,
    limb: Option<usize>,
) -> Option<NetAffliction> {
    let Some(prefab) = reg.index_by_uint(a.prefab) else {
        tracing::warn!("no affliction {:#x}", a.prefab);
        return None;
    };
    let p = &reg.prefabs[prefab];
    Some(NetAffliction {
        prefab,
        strength: a.strength.0 * p.max_strength,
        limb,
        timers: a
            .timers
            .iter()
            .zip(&p.periodic_effects)
            .map(|(t, e)| {
                let from = if limb.is_some() { e.min_interval } else { 0.0 };
                from + t.0 * (e.max_interval - from)
            })
            .collect(),
    })
}

fn health_state(sim: &Simulation, id: EntityId) -> Option<HealthState> {
    let reg = sim.affliction_prefabs()?;
    let mut state = HealthState::default();
    for a in sim.character_health(id)?.net_afflictions(reg) {
        let told = told_affliction(reg, &a);
        match a.limb {
            Some(limb) => state.limbs.push((i32::try_from(limb).unwrap_or(0), told)),
            None => state.body.push(told),
        }
    }
    Some(state)
}

fn cause_number(kind: CauseOfDeathType) -> i32 {
    match kind {
        CauseOfDeathType::Unknown => 0,
        CauseOfDeathType::Pressure => 1,
        CauseOfDeathType::Suffocation => 2,
        CauseOfDeathType::Drowning => 3,
        CauseOfDeathType::Affliction => 4,
        CauseOfDeathType::Disconnected => 5,
    }
}

fn cause_of_number(kind: i32) -> CauseOfDeathType {
    match kind {
        1 => CauseOfDeathType::Pressure,
        2 => CauseOfDeathType::Suffocation,
        3 => CauseOfDeathType::Drowning,
        4 => CauseOfDeathType::Affliction,
        5 => CauseOfDeathType::Disconnected,
        _ => CauseOfDeathType::Unknown,
    }
}

/// The status of a character as the clients hear of it.
#[must_use]
pub fn status_state(sim: &Simulation, id: u16) -> Option<StatusState> {
    let id = EntityId(id);
    let health = sim.character_health(id)?;
    let reg = sim.affliction_prefabs()?;
    let state = health_state(sim, id)?;
    let life = if health.dead {
        let cause = health.cause_of_death.as_ref();
        Life::Dead(Death {
            cause: cause.map_or(0, |c| cause_number(c.kind)),
            affliction: cause
                .and_then(|c| c.affliction)
                .and_then(|a| reg.prefabs.get(a))
                .map_or(0, |p| p.uint_id),
            killer: cause.and_then(|c| c.killer).map_or(0, |k| k.0),
            health: Some(state),
        })
    } else {
        Life::Alive(state)
    };
    let joints = sim.net_severed_joints(id);
    let byte = |i: usize| u8::try_from(i).ok();
    let severed = (!joints.is_empty()).then(|| Severed {
        no_effects: false,
        joints: joints.into_iter().filter_map(byte).collect(),
        limbs: sim
            .character(id)
            .map(|(_, rd)| {
                (0..rd.limbs.len())
                    .filter(|&l| rd.limbs[l].severed)
                    .filter_map(byte)
                    .collect()
            })
            .unwrap_or_default(),
    });
    Some(StatusState { life, severed })
}

fn apply_health(sim: &mut Simulation, id: EntityId, state: &HealthState) {
    let Some(reg) = sim.affliction_prefabs() else {
        return;
    };
    let body = state
        .body
        .iter()
        .filter_map(|a| known_affliction(reg, a, None));
    let limbs = state
        .limbs
        .iter()
        .filter_map(|(limb, a)| known_affliction(reg, a, usize::try_from(*limb).ok()));
    let told: Vec<NetAffliction> = body.chain(limbs).collect();
    sim.net_set_afflictions(id, &told);
}

/// Makes a character's status the told one.
pub fn apply_status(sim: &mut Simulation, id: u16, status: &StatusState) {
    let id = EntityId(id);
    let Some(dead) = sim.character_health(id).map(|h| h.dead) else {
        return;
    };
    match &status.life {
        Life::Alive(health) => {
            if dead {
                sim.revive_character(id, false);
            }
            apply_health(sim, id, health);
        }
        Life::Dead(death) => {
            if !dead {
                let affliction = sim
                    .affliction_prefabs()
                    .and_then(|r| r.index_by_uint(death.affliction));
                sim.net_kill(
                    id,
                    CauseOfDeath {
                        kind: cause_of_number(death.cause),
                        affliction,
                        killer: (death.killer != 0).then_some(EntityId(death.killer)),
                    },
                );
            }
            if let Some(health) = &death.health {
                apply_health(sim, id, health);
            }
        }
    }
    if let Some(severed) = &status.severed {
        let joints: Vec<usize> = severed.joints.iter().map(|&j| usize::from(j)).collect();
        sim.net_sever(id, &joints, severed.no_effects);
    }
}
