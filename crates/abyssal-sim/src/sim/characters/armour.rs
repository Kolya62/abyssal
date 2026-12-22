// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The damage-modifier list of every limb: the limb's own modifiers, then
//! those of the worn items whose wearable sprites name the limb type.
//!
//! Rules: `docs/specs/character-health.md` §5.5.1 "Where a limb's modifier
//! list comes from" (own first; worn sprites without the `OuterClothes`
//! slot first, then outer clothes, deeper sprites first, equal keys in
//! equip order; the first limb of the sprite's type, severed limbs too;
//! held items never count).
//!
//! The lists are rebuilt every tick before the characters update
//! (`TickSet::Level`) and kept in [`Character::armour`].

use std::sync::Arc;

use abyssal_content::characters::LimbType;
use abyssal_content::damage_modifier::DamageModifier;
use abyssal_content::prefabs::inventory::slot;
use bevy_ecs::prelude::{Component, Entity, World};

use super::{Character, Ragdoll};
use crate::sim::weapons::WeaponLibrary;
use crate::sim::{EntityOrder, ItemRef};

/// The worn modifiers of an item prefab: per wearable sprite, its limb
/// type, its depth and the wearable's full modifier list.
#[derive(Debug, Clone, PartialEq)]
pub struct WornModifiers {
    /// The wearable component they belong to.
    pub component: usize,
    /// The sprite's limb type.
    pub limb: LimbType,
    /// The sprite's depth.
    pub depth: f32,
    /// The wearable's modifiers.
    pub modifiers: Arc<Vec<Arc<DamageModifier>>>,
}

/// The limb's own modifiers, parsed once from the ragdoll.
#[derive(Component, Debug, Clone, Default)]
pub struct OwnModifiers(pub Vec<Vec<Arc<DamageModifier>>>);

/// The own modifiers of each limb of a ragdoll (limb order).
pub fn own_modifiers(rd: &Ragdoll) -> Vec<Vec<Arc<DamageModifier>>> {
    rd.limbs
        .iter()
        .map(|l| {
            rd.params
                .limbs
                .iter()
                .find(|p| p.id >= 0 && p.id as usize == l.id)
                .map(|p| {
                    let mut errors = Vec::new();
                    DamageModifier::children(&p.element, &mut errors)
                        .into_iter()
                        .map(Arc::new)
                        .collect()
                })
                .unwrap_or_default()
        })
        .collect()
}

/// Combines own and worn modifiers (§5.5.1). `worn` holds, in equip order,
/// whether the item is in an outer clothes slot and its prefab's worn
/// modifiers.
pub fn combine(
    rd: &Ragdoll,
    own: &[Vec<Arc<DamageModifier>>],
    worn: &[(bool, &[WornModifiers])],
) -> Vec<Vec<Arc<DamageModifier>>> {
    let mut out: Vec<Vec<Arc<DamageModifier>>> = (0..rd.limbs.len())
        .map(|i| own.get(i).cloned().unwrap_or_default())
        .collect();
    // (outer, depth, order) sort key; stable.
    let mut entries: Vec<(bool, f32, &WornModifiers)> = worn
        .iter()
        .flat_map(|(outer, list)| list.iter().map(move |w| (*outer, w.depth, w)))
        .collect();
    entries.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    for (_, _, w) in entries {
        // The first limb of the type (lowest id), severed ones too.
        let Some(i) = rd
            .limbs
            .iter()
            .enumerate()
            .filter(|(_, l)| l.limb_type == w.limb)
            .min_by_key(|(_, l)| l.id)
            .map(|(i, _)| i)
        else {
            continue;
        };
        out[i].extend(w.modifiers.iter().cloned());
    }
    out
}

/// `TickSet::Level`: rebuilds [`Character::armour`] of every character.
pub(crate) fn refresh(world: &mut World) {
    let order = world.resource::<EntityOrder>().characters.clone();
    let rules = crate::sim::difficulty::rules(world);
    for e in order {
        refresh_one(world, e);
        // The worn items' stat values go the same way
        // (`character-info.md` §4.7).
        let stats = crate::sim::info::skills::worn_stats(world, e);
        let id = world.get::<Character>(e).map(|c| c.id);
        let vitality =
            crate::sim::difficulty::vitality(&rules, crate::sim::info::team_of(world, e));
        if let Some(mut healths) = world.get_resource_mut::<super::health::Healths>()
            && let Some(h) = id.and_then(|id| healths.0.get_mut(&id))
        {
            h.worn_stats = stats;
            h.campaign_multiplier = vitality;
        }
    }
}

/// What the armour of a character was last made from.
#[derive(bevy_ecs::prelude::Component, Debug, Clone)]
struct WornBefore {
    limbs: usize,
    /// The worn items' modifiers in equip order (outer slot, modifiers).
    worn: Vec<(bool, Arc<Vec<WornModifiers>>)>,
}

fn refresh_one(world: &mut World, e: Entity) {
    let Some(rd) = world.get::<Ragdoll>(e) else {
        return;
    };
    if world.get::<OwnModifiers>(e).is_none() {
        // New limbs (`limbs.rs` drops the old ones' modifiers).
        let own = own_modifiers(rd);
        world
            .entity_mut(e)
            .insert(OwnModifiers(own))
            .remove::<WornBefore>();
    }
    let (Some(rd), Some(own), Some(ch)) = (
        world.get::<Ragdoll>(e),
        world.get::<OwnModifiers>(e),
        world.get::<Character>(e),
    ) else {
        return;
    };
    let worn: Vec<(bool, Arc<Vec<WornModifiers>>)> = worn_items(world, ch.id);
    // The same things worn as in the last tick give the same armour.
    let same = world.get::<WornBefore>(e).is_some_and(|b| {
        b.limbs == rd.limbs.len()
            && b.worn.len() == worn.len()
            && std::iter::zip(&b.worn, &worn).all(|(a, b)| a.0 == b.0 && Arc::ptr_eq(&a.1, &b.1))
    });
    if same {
        return;
    }
    let limbs = rd.limbs.len();
    let refs: Vec<(bool, &[WornModifiers])> =
        worn.iter().map(|(o, w)| (*o, w.as_slice())).collect();
    let all = combine(rd, &own.0, &refs);
    if let Some(mut ch) = world.get_mut::<Character>(e)
        && ch.armour.as_slice() != all.as_slice()
    {
        ch.armour = Arc::new(all);
    }
    world.entity_mut(e).insert(WornBefore { limbs, worn });
}

/// The worn items with modifiers of a character, in equip order.
fn worn_items(world: &World, id: crate::EntityId) -> Vec<(bool, Arc<Vec<WornModifiers>>)> {
    let (Some(store), Some(f), Some(lib)) = (
        world.get_resource::<crate::sim::inventory::Inventories>(),
        crate::sim::inventory::EcsFacts::new(world),
        world.get_resource::<WeaponLibrary>(),
    ) else {
        return Vec::new();
    };
    let index = world.resource::<crate::sim::EntityIndex>();
    store
        .worn_items(&f, id)
        .into_iter()
        .filter_map(|(item, slots)| {
            let e = index.get(item)?;
            let prefab = world.get::<ItemRef>(e)?.prefab;
            let mut worn = lib.facts.get(prefab)?.worn.clone();
            // Of a prosthesis only the wearable of the side it is on.
            let first = worn.first()?.component;
            if worn.iter().any(|w| w.component != first) {
                let on = |w: &&WornModifiers| store.is_worn(&f, item, Some(w.component));
                worn = Arc::new(worn.iter().filter(on).cloned().collect());
            }
            (!worn.is_empty()).then_some((slots & slot::OUTER_CLOTHES != 0, worn))
        })
        .collect()
}
