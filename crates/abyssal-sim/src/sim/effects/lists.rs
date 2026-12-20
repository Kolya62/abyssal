// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The delay and duration lists, processed in `TickSet::StatusEffects`.
//! Rules: `docs/specs/status-effects.md` §8.2 (duration entries), §9.3
//! (delayed entries); `docs/specs/game-loop.md` §3.6.

use bevy_ecs::prelude::World;

use super::apply::{
    afflictions_duration, apply_property, conditions_pass, core_apply, position, reductions,
};
use super::target;
use super::{EffectHook, EffectLists, EffectStates, HookKind, push_hook};

/// One tick in seconds as the 32-bit step the original subtracts.
const STEP: f32 = crate::sim::clock::STEP as f32;

/// Delayed entries, then duration entries, each from the last to the first.
pub(crate) fn process_lists(world: &mut World) {
    if !world.contains_resource::<EffectLists>() {
        return;
    }
    process_delayed(world);
    process_duration(world);
}

fn process_delayed(world: &mut World) {
    let mut i = world.resource::<EffectLists>().delayed.len();
    while i > 0 {
        i -= 1;
        let Some(entry) = world.resource::<EffectLists>().delayed.get(i).cloned() else {
            continue;
        };
        let def = entry.effect.def.clone();
        if def.check_conditional_always && !conditions_pass(world, &def, &entry.targets) {
            world.resource_mut::<EffectLists>().delayed.remove(i);
            continue;
        }
        let left = entry.delay - STEP;
        if left > 0.0 {
            let mut pos = entry.position;
            if entry.follow && entry.entity.is_none_or(|e| world.get_entity(e).is_ok()) {
                // §9.3: the follow position reads the effect object's last
                // scratch list, not the entry's targets.
                let scratch = world
                    .get_resource::<EffectStates>()
                    .and_then(|s| s.0.get(&entry.effect.key))
                    .map(|s| s.scratch.clone())
                    .unwrap_or_default();
                pos = Some(position(world, &def, entry.entity, &scratch, None));
            }
            let mut lists = world.resource_mut::<EffectLists>();
            if let Some(e) = lists.delayed.get_mut(i) {
                e.delay = left;
                e.position = pos;
            }
            continue;
        }
        core_apply(
            world,
            &entry.effect,
            STEP,
            entry.entity,
            entry.targets.clone(),
            entry.position,
        );
        let mut lists = world.resource_mut::<EffectLists>();
        if i < lists.delayed.len() {
            lists.delayed.remove(i);
        }
    }
}

fn process_duration(world: &mut World) {
    let mut i = world.resource::<EffectLists>().duration.len();
    while i > 0 {
        i -= 1;
        let Some(entry) = world.resource::<EffectLists>().duration.get(i).cloned() else {
            continue;
        };
        let def = entry.effect.def.clone();
        if def.check_conditional_always && !conditions_pass(world, &def, &entry.targets) {
            world.resource_mut::<EffectLists>().duration.remove(i);
            continue;
        }
        let targets: Vec<_> = entry
            .targets
            .iter()
            .copied()
            .filter(|&t| !target::removed(world, t))
            .collect();
        if targets.is_empty() {
            world.resource_mut::<EffectLists>().duration.remove(i);
            continue;
        }
        for &t in &targets {
            for pe in &def.property_effects {
                apply_property(world, &def, t, &pe.name, &pe.value, STEP);
            }
            if !def.afflictions.is_empty() {
                afflictions_duration(world, &entry.effect, entry.entity, t, STEP, entry.user);
            }
            if !def.reduce_afflictions.is_empty() {
                reductions(world, &entry.effect, entry.entity, t, STEP, true);
            }
            if !def.trigger_animations.is_empty() && t.character().is_some() {
                let pos = target::target_position(world, t).unwrap_or([0.0; 2]);
                push_hook(
                    world,
                    EffectHook {
                        effect: def.clone(),
                        entity: entry.entity,
                        user: entry.user,
                        position: pos,
                        kind: HookKind::TriggerAnimations(t),
                    },
                );
            }
        }
        if !def.sounds.is_empty() || !def.particle_emitters.is_empty() {
            let pos = position(world, &def, entry.entity, &targets, None);
            push_hook(
                world,
                EffectHook {
                    effect: def.clone(),
                    entity: entry.entity,
                    user: entry.user,
                    position: pos,
                    kind: HookKind::Presentation {
                        play_sound: entry.timer == entry.duration,
                        dt: STEP,
                    },
                },
            );
        }
        let mut lists = world.resource_mut::<EffectLists>();
        let Some(e) = lists.duration.get_mut(i) else {
            continue;
        };
        e.targets = targets;
        e.timer -= STEP;
        if e.timer <= 0.0 {
            lists.duration.remove(i);
        }
    }
}
