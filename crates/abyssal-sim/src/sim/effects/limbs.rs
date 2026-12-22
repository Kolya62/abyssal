// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Status effects of limbs (`<StatusEffect>` in a `<limb>` of a ragdoll
//! file): who runs them, when, and on what.
//!
//! Rules: `docs/specs/status-effects.md` §3.2 (limbs), §4.5 (limb owner),
//! §4.12 (required afflictions).

use std::sync::Arc;

use abyssal_content::status_effects::{ActionType, StatusEffectDef, TargetFlags as F};
use bevy_ecs::prelude::{Component, Entity, World};

use super::apply::{apply_effect_list, apply_effect_single, gate, with_state};
use super::target::{self, Target};
use super::{AfflictionContext, EffectRef, StateKey, compile_all};
use crate::sim::characters::health::{AfflictionRegistry, Healths};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::{EntityOrder, STEP};

/// The effects of each limb of a character.
#[derive(Component, Debug, Clone)]
pub(crate) struct LimbFx {
    limbs: Vec<Vec<Arc<StatusEffectDef>>>,
    /// Some limb has an effect of every tick.
    every_tick: bool,
}

/// Reads the effects of a character's limbs (again after limbs came or
/// went).
pub(crate) fn compile(world: &mut World, e: Entity) {
    let Some(reg) = world
        .get_resource::<AfflictionRegistry>()
        .map(|r| r.0.clone())
    else {
        return;
    };
    let ctx = AfflictionContext(&reg);
    let Some(rd) = world.get::<Ragdoll>(e) else {
        return;
    };
    let limbs: Vec<Vec<Arc<StatusEffectDef>>> = rd
        .limbs
        .iter()
        .map(|l| {
            let own: Vec<abyssal_xml::Element> = rd
                .params
                .limbs
                .iter()
                .find(|p| p.id >= 0 && p.id as usize == l.id)
                .map(|p| {
                    let list = p.element.children.iter();
                    list.filter(|c| c.is("statuseffect")).cloned().collect()
                })
                .unwrap_or_default();
            compile_all(&own, &ctx)
        })
        .collect();
    if limbs.iter().all(Vec::is_empty) {
        world.entity_mut(e).remove::<LimbFx>();
        return;
    }
    let every_tick = limbs
        .iter()
        .flatten()
        .any(|d| matches!(d.action, ActionType::Always | ActionType::OnActive));
    world.entity_mut(e).insert(LimbFx { limbs, every_tick });
}

/// Limb `limb` applies its effects of `action` (§4.5).
pub(crate) fn limb_action(world: &mut World, e: Entity, limb: usize, action: ActionType, dt: f32) {
    let Some(list) = world
        .get::<LimbFx>(e)
        .and_then(|f| f.limbs.get(limb))
        .filter(|l| l.iter().any(|d| d.action == action))
        .cloned()
    else {
        return;
    };
    for (i, def) in list.into_iter().enumerate() {
        if def.action != action {
            continue;
        }
        let eff = EffectRef {
            def,
            key: StateKey::Limb(e, limb as u16, i as u16),
        };
        if !gate(world, &eff, Some(e), dt) {
            continue;
        }
        if action == ActionType::OnDamaged && !damage_passes(world, e, &eff.def) {
            continue;
        }
        apply(world, e, limb, &eff, action, dt);
    }
}

/// Every limb of a character applies its effects of `action`.
pub(crate) fn all_limbs(world: &mut World, e: Entity, action: ActionType, dt: f32) {
    let n = world.get::<LimbFx>(e).map_or(0, |f| f.limbs.len());
    for limb in 0..n {
        limb_action(world, e, limb, action, dt);
    }
}

fn apply(world: &mut World, e: Entity, limb: usize, eff: &EffectRef, action: ActionType, dt: f32) {
    let targets = eff.def.targets;
    let on_limb = |world: &mut World, k: usize| {
        let t = Target::Limb(e, k as u16);
        with_state(world, eff.key, |s| s.source_limb = Some(t));
        apply_effect_single(world, eff, action, dt, Some(e), t, None);
    };
    with_state(world, eff.key, |s| {
        s.source_limb = Some(Target::Limb(e, limb as u16));
    });
    let at = target::limb_world_position(world, e, limb as u16);
    if targets.nearby() {
        let mut list = Vec::new();
        if let Some(at) = at {
            target::nearby(world, &eff.def, at, &mut list);
        }
        apply_effect_list(world, eff, action, dt, Some(e), list, None);
    } else if !eff.def.target_limbs.is_empty() {
        let limbs: Vec<_> = world
            .get::<Ragdoll>(e)
            .map(|rd| {
                let list = rd.limbs.iter();
                list.map(|l| (l.limb_type, l.severed, l.hidden)).collect()
            })
            .unwrap_or_default();
        for wanted in &eff.def.target_limbs {
            let mut of_type = (0..limbs.len()).filter(|&k| limbs[k].0 == *wanted);
            let picked: Vec<usize> = if targets.any(F::ALL_LIMBS) {
                of_type.filter(|&k| !limbs[k].1).collect()
            } else if targets.any(F::LIMB.with(F::CHARACTER).with(F::THIS)) {
                of_type.next().into_iter().collect()
            } else if targets.any(F::LAST_LIMB) {
                of_type
                    .rfind(|&k| !limbs[k].1 && !limbs[k].2)
                    .into_iter()
                    .collect()
            } else {
                Vec::new()
            };
            for k in picked {
                on_limb(world, k);
            }
        }
    } else if targets.any(F::ALL_LIMBS) {
        let whole: Vec<usize> = world
            .get::<Ragdoll>(e)
            .map(|rd| {
                (0..rd.limbs.len())
                    .filter(|&k| !rd.limbs[k].severed)
                    .collect()
            })
            .unwrap_or_default();
        for k in whole {
            on_limb(world, k);
        }
    } else if targets.any(F::CHARACTER) {
        apply_effect_single(world, eff, action, dt, Some(e), Target::Character(e), at);
    } else if targets.any(F::THIS.with(F::LIMB)) {
        on_limb(world, limb);
    }
}

/// The `Always` and `OnActive` effects of every limb, once per tick.
pub(crate) fn tick(world: &mut World) {
    let characters: Vec<Entity> = world
        .get_resource::<EntityOrder>()
        .map(|o| o.characters.clone())
        .unwrap_or_default();
    for e in characters {
        if world.get::<LimbFx>(e).is_none_or(|f| !f.every_tick) {
            continue;
        }
        let active = world
            .get::<Character>(e)
            .is_some_and(|c| c.enabled && !c.removed)
            && world.get::<Ragdoll>(e).is_some_and(|r| !r.frozen);
        if active {
            for action in [ActionType::Always, ActionType::OnActive] {
                all_limbs(world, e, action, STEP as f32);
            }
        }
    }
}

/// The last hit passes the filters of an `OnDamaged` effect (§4.4 step 1,
/// §4.12): one of the afflictions it asks for, and a player behind it.
pub(crate) fn damage_passes(world: &World, e: Entity, def: &StatusEffectDef) -> bool {
    if def.required_afflictions.is_empty() && !def.only_player_triggered {
        return true;
    }
    let last = world.get::<Character>(e).and_then(|c| {
        let healths = world.get_resource::<Healths>()?;
        healths.0.get(&c.id)?.last_damage.as_ref()
    });
    let (Some(last), Some(reg)) = (last, world.get_resource::<AfflictionRegistry>()) else {
        return false;
    };
    let afflicted = def.required_afflictions.is_empty()
        || last.result.afflictions.iter().any(|&(i, strength)| {
            let Some(p) = reg.0.prefabs.get(i) else {
                return false;
            };
            def.required_afflictions.iter().any(|r| {
                strength >= r.min_strength
                    && (p.identifier.eq_ignore_ascii_case(&r.key)
                        || p.affliction_type.eq_ignore_ascii_case(&r.key))
            })
        });
    let by_player = || {
        last.attacker
            .and_then(|a| world.get_resource::<crate::sim::EntityIndex>()?.get(a))
            .is_some_and(|a| crate::sim::events::world::is_player(world, a))
    };
    afflicted && (!def.only_player_triggered || by_player())
}
