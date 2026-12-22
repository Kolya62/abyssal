// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Status effects of the buttons and tick boxes of custom interfaces: the
//! switch of a sonar beacon, the horn of the clown's exosuit.
//!
//! Rules: `docs/specs/signal-components.md` §25.3.

use std::sync::Arc;

use abyssal_content::prefabs::ItemPrefab;
use abyssal_content::status_effects::{ActionType, StatusEffectDef, parse_status_effect};
use bevy_ecs::prelude::{Entity, World};

use super::logic::{Logic, LogicParts};
use super::panels::is_element;
use crate::sim::ItemRef;
use crate::sim::ai::items::{entity_of, id_of};
use crate::sim::effects::{ApplyArgs, EffectRef, StateKey, apply_item_effect};
use crate::sim::inventory::Inventories;
use crate::sim::weapons::{LibraryContext, WeaponLibrary};

/// Marks the state keys of these effects.
const KEY: u64 = 0x4349_0000 << 32;

/// The effects of every interface element of a prefab, in element order;
/// empty when none has any.
pub(crate) fn parse(
    prefab: &ItemPrefab,
    ctx: &LibraryContext<'_>,
) -> Vec<Vec<Arc<StatusEffectDef>>> {
    let elements: Vec<Vec<Arc<StatusEffectDef>>> = prefab
        .components
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case("custominterface"))
        .map(|c| {
            c.element
                .children
                .iter()
                .filter(|e| is_element(e))
                .map(|e| {
                    e.children_named("statuseffect")
                        .map(|x| {
                            let (def, issues) = parse_status_effect(x, ctx, false);
                            for e in issues.errors {
                                tracing::debug!("interface of \"{}\": {e}", prefab.identifier);
                            }
                            Arc::new(def)
                        })
                        .collect()
                })
                .collect()
        })
        .unwrap_or_default();
    if elements.iter().all(Vec::is_empty) {
        Vec::new()
    } else {
        elements
    }
}

fn effects_of(world: &World, item: Entity) -> Option<Arc<Vec<Vec<Arc<StatusEffectDef>>>>> {
    let prefab = world.get::<ItemRef>(item)?.prefab;
    let facts = world.get_resource::<WeaponLibrary>()?.facts.get(prefab)?;
    (!facts.interface.is_empty()).then(|| Arc::clone(&facts.interface))
}

/// Who carries the item in the inventory of their own.
fn carrier(world: &World, item: Entity) -> Option<Entity> {
    let store = world.get_resource::<Inventories>()?;
    let inventory = store.parent(id_of(world, item)?)?;
    entity_of(world, store.get(inventory)?.owner_character()?)
}

fn run(
    world: &mut World,
    item: Entity,
    element: usize,
    list: &[Arc<StatusEffectDef>],
    action: ActionType,
    user: Option<Entity>,
) {
    for (i, def) in list.iter().enumerate().filter(|(_, d)| d.action == action) {
        let eff = EffectRef {
            def: Arc::clone(def),
            key: StateKey::External(
                KEY ^ (item.to_bits() << 12) ^ ((element as u64) << 4) ^ i as u64,
            ),
        };
        let args = ApplyArgs {
            character: user,
            ..ApplyArgs::new(1.0)
        };
        apply_item_effect(world, item, &eff, action, &args, false);
    }
}

/// A button was pressed.
pub(crate) fn pressed(world: &mut World, item: Entity, element: usize) {
    let Some(effects) = effects_of(world, item) else {
        return;
    };
    if let Some(list) = effects.get(element) {
        let user = carrier(world, item);
        run(world, item, element, list, ActionType::OnUse, user);
    }
}

/// The tick of the elements that work all the time: `OnUse` while they are
/// on, `OnSecondaryUse` while they are off.
pub(crate) fn update(world: &mut World, item: Entity, index: usize) {
    let Some(effects) = effects_of(world, item) else {
        return;
    };
    let states: Vec<(usize, bool)> = match world
        .get::<LogicParts>(item)
        .and_then(|p| p.0.get(index))
        .map(|s| &s.kind)
    {
        Some(Logic::CustomInterface(c)) => c
            .elements
            .iter()
            .enumerate()
            .filter(|(_, e)| e.runs_always())
            .map(|(k, e)| (k, e.state))
            .collect(),
        _ => return,
    };
    for (k, on) in states {
        let action = if on {
            ActionType::OnUse
        } else {
            ActionType::OnSecondaryUse
        };
        if let Some(list) = effects.get(k) {
            run(world, item, k, list, action, None);
        }
    }
}
