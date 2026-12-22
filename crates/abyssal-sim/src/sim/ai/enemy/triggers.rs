// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! AI triggers: a status effect forces a creature into another state
//! toward what it is after, for a while or for good.
//!
//! Rules: docs/specs/ai-enemy.md §11.5 (launch, running out), §11.6
//! (entry reset).

use abyssal_content::characters::ai::{AiState, TargetParams};
use abyssal_content::status_effects::AiTrigger;
use bevy_ecs::prelude::{Entity, World};

use super::{Enemy, EnemyAis};
use crate::sim::effects::StateKey;

/// Which trigger of which effect object.
pub type TriggerKey = (StateKey, usize);

/// A trigger that holds a creature.
#[derive(Debug, Clone, PartialEq)]
pub struct Active {
    key: TriggerKey,
    /// Seconds left; `None` = for good.
    timer: Option<f32>,
    can_be_overridden: bool,
    /// The target entry it changed.
    entry: Option<usize>,
}

/// Launches a trigger on a creature (§11.5).
pub(crate) fn launch(world: &mut World, e: Entity, key: TriggerKey, trigger: &AiTrigger) {
    let Some(state) = AiState::parse(&trigger.state) else {
        crate::sim::effects::report(
            world,
            format!("AI trigger: unknown state \"{}\"", trigger.state),
        );
        return;
    };
    let Some(mut ais) = world.get_resource_mut::<EnemyAis>() else {
        return;
    };
    // A trigger belongs to its effect object: it holds one creature at a
    // time.
    if ais
        .0
        .values()
        .any(|en| en.triggers.iter().any(|t| t.key == key) || en.spent_triggers.contains(&key))
    {
        return;
    }
    let Some(en) = ais.0.get_mut(&e) else {
        return;
    };
    let entry = en.entry;
    if en.triggers.iter().any(|t| t.entry == entry) {
        let weaker = en
            .triggers
            .iter()
            .position(|t| t.entry == entry && t.can_be_overridden);
        let Some(i) = weaker.filter(|_| trigger.allow_to_override) else {
            return;
        };
        let old = en.triggers.remove(i);
        en.spent_triggers.push(old.key);
    }
    en.triggers.push(Active {
        key,
        timer: (trigger.duration > 0.0).then_some(trigger.duration),
        can_be_overridden: trigger.allow_to_be_overridden,
        entry,
    });
    if let Some(p) = entry.and_then(|i| en.params.targets.get_mut(i)) {
        p.state = state;
    }
}

/// Triggers run out (§11.5).
pub(super) fn update(en: &mut Enemy, dt: f32) {
    if en.triggers.is_empty() {
        return;
    }
    let mut over = Vec::new();
    en.triggers.retain_mut(|t| {
        let Some(left) = &mut t.timer else {
            return true;
        };
        *left -= dt;
        if *left < 0.0 {
            over.push(t.entry);
            return false;
        }
        true
    });
    for entry in over.into_iter().flatten() {
        reset_entry(en, entry);
    }
}

/// Reads an entry anew from its XML and forgets a target it stood for
/// (§11.6).
pub(super) fn reset_entry(en: &mut Enemy, i: usize) {
    let Some(p) = en.params.targets.get_mut(i) else {
        return;
    };
    if let Some(el) = p.element.clone() {
        *p = TargetParams::read(&el, &mut Vec::new());
    }
    if en.entry == Some(i) || matches!(en.state, AiState::Idle | AiState::Patrol) {
        en.selected = None;
        en.state = AiState::Idle;
        en.prev_state = AiState::Idle;
    }
}

/// Takes target entries out; what points at the others keeps pointing at
/// them.
pub(crate) fn remove_entries(en: &mut Enemy, gone: impl Fn(usize, &TargetParams) -> bool) {
    let mut moved: Vec<Option<usize>> = Vec::with_capacity(en.params.targets.len());
    let mut kept = 0;
    for (i, p) in en.params.targets.iter().enumerate() {
        let stays = !gone(i, p);
        moved.push(stays.then_some(kept));
        kept += usize::from(stays);
    }
    let mut i = 0;
    en.params.targets.retain(|_| {
        i += 1;
        moved[i - 1].is_some()
    });
    let follow = |entry: Option<usize>| entry.and_then(|e| moved.get(e).copied().flatten());
    en.entry = follow(en.entry);
    for t in &mut en.triggers {
        t.entry = follow(t.entry);
    }
    if let Some(pet) = &mut en.pet_state {
        for entry in &mut pet.entries {
            *entry = follow(*entry);
        }
    }
}
