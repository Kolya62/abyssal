// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item use as weapons need it: the component use of weapon components
//! (called from the character's use, `interaction.md` §10.2), required
//! contained items, and the use of an item without a character (status
//! effect `<Use>`, loaders using ammo boxes, turrets using loaders).
//!
//! Rules: `docs/specs/handheld-weapons.md` §1 (generic item use: aim
//! requirement, broken items, required contained items, OnUse on success),
//! §5.2 (throwables), §5.5 (the `<Use/>` child of the grenade fuse);
//! `docs/specs/status-effects.md` §11.3 (`<Use>`); `docs/specs/turrets.md`
//! §7.2, §9.3 (loaders and ammo boxes are used with no user).
//!
//! A component's use without a character succeeds by default (that is how
//! the generic component, item containers and throwables behave); ranged
//! and melee weapons need a character; turrets fire.

use std::sync::Arc;

use abyssal_content::prefabs::interaction::{ComponentInteraction, RequirementKind};
use abyssal_content::status_effects::{ActionType, StatusEffectDef};
use bevy_ecs::prelude::{Entity, World};

use super::{Weapon, gid};
use crate::sim::ItemCondition;
use crate::sim::effects::{ApplyArgs, ItemFx, Target, apply_component_effects};
use crate::sim::interaction::ItemInteract;
use crate::sim::inventory::Inventories;

/// The use of a weapon component by a character: `Some(result)` when the
/// component is a weapon (ranged, melee, throwable), `None` to let the
/// caller apply its default.
pub(crate) fn use_component(
    world: &mut World,
    user: Entity,
    item: Entity,
    k: usize,
    c: &ComponentInteraction,
) -> Option<bool> {
    let w = world.get::<Weapon>(item)?;
    let defs = w.defs.clone();
    if defs.defs.ranged.as_ref().is_some_and(|r| r.component == k) {
        return Some(super::ranged::use_weapon(world, user, item));
    }
    if defs.defs.melee.as_ref().is_some_and(|m| m.component == k) {
        return Some(super::melee::use_weapon(world, user, item));
    }
    if let Some(t) = defs.defs.throwable.as_ref().filter(|t| t.component == k) {
        let _ = t;
        // §5.2: usable by a character unless disabled by a held ranged
        // weapon; the throw itself happens in the update.
        return Some(c.character_usable && !disabled_by_ranged(world, user, item));
    }
    if defs
        .defs
        .projectile
        .as_ref()
        .is_some_and(|p| p.component == k)
    {
        // Rounds are launched by weapons, not used by hand.
        return Some(false);
    }
    if let Some(h) = defs
        .defs
        .holdables
        .iter()
        .find(|h| h.component == k && h.name == "holdable")
    {
        // `holdable.md` §7.1.
        if h.disable_when_ranged_weapon_equipped && disabled_by_ranged(world, user, item) {
            return Some(false);
        }
        if h.attach.attachable {
            let attached = world.get::<ItemInteract>(item).is_some_and(|i| i.attached);
            if !attached {
                return Some(super::hold::attach::use_attachable(world, user, item));
            }
        }
        let aim = world
            .get::<crate::sim::interaction::Interactor>(user)
            .is_some_and(|i| i.input.aim.held);
        return Some(aim && c.character_usable);
    }
    None
}

/// `DisableWhenRangedWeaponEquipped` (§2): any held item has a ranged
/// weapon.
pub(crate) fn disabled_by_ranged(world: &World, user: Entity, item: Entity) -> bool {
    let disabled = world.get::<Weapon>(item).is_some_and(|w| {
        w.defs
            .defs
            .holdables
            .iter()
            .any(|h| h.disable_when_ranged_weapon_equipped)
    });
    if !disabled {
        return false;
    }
    let Some(id) = gid(world, user) else {
        return false;
    };
    world.get_resource::<Inventories>().is_some_and(|s| {
        s.held_items(id).into_iter().any(|h| {
            super::entity_of(world, h)
                .and_then(|e| world.get::<Weapon>(e))
                .is_some_and(|w| w.ranged.is_some())
        })
    })
}

/// Does the item contain what component `k` requires (`Contained`
/// requirements, §1)? Identifiers or tags; broken items do not count
/// unless the rule allows them.
pub(crate) fn has_contained(world: &World, item: Entity, k: usize) -> bool {
    let Some(ii) = world.get::<ItemInteract>(item) else {
        return true;
    };
    let Some(c) = ii.components.get(k) else {
        return true;
    };
    let rules: Vec<_> = c
        .required
        .iter()
        .filter(|r| r.kind == RequirementKind::Contained && !r.optional)
        .collect();
    if rules.is_empty() {
        return true;
    }
    let Some(id) = gid(world, item) else {
        return false;
    };
    let Some(store) = world.get_resource::<Inventories>() else {
        return false;
    };
    let contained: Vec<Entity> = store
        .owned_by(id)
        .iter()
        .filter_map(|&inv| store.get(inv))
        .flat_map(|inv| inv.all_items())
        .filter_map(|i| super::entity_of(world, i))
        .collect();
    let lib = world.get_resource::<super::WeaponLibrary>();
    rules.iter().all(|r| {
        contained.iter().any(|&e| {
            if r.exclude_broken
                && world
                    .get::<ItemCondition>(e)
                    .is_some_and(|c| c.value <= 0.0)
            {
                return false;
            }
            let Some(prefab) = world.get::<crate::sim::ItemRef>(e).map(|p| p.prefab) else {
                return false;
            };
            let Some(f) = lib.and_then(|l| l.facts.get(prefab)) else {
                return false;
            };
            let tags = world
                .get_resource::<crate::sim::inventory::Placements>()
                .and_then(|p| {
                    gid(world, e)
                        .and_then(|g| p.0.get(&g))
                        .map(|p| p.tags.clone())
                })
                .unwrap_or_else(|| f.tags.clone());
            let matches = |s: &String| {
                f.identifier.eq_ignore_ascii_case(s)
                    || tags.iter().any(|t| t.eq_ignore_ascii_case(s))
            };
            r.identifiers.iter().any(matches) && !r.excluded.iter().any(matches)
        })
    })
}

/// Uses an item without a character (`<Use>` of a status effect, §11.3;
/// loaders and ammo boxes): every component that activates on use, has
/// its contained requirements and accepts the use runs its OnUse effects
/// with `dt`. Returns true when any component was used.
pub(crate) fn use_without_character(
    world: &mut World,
    item: Entity,
    use_target: Option<Target>,
    dt: f32,
    user: Option<Entity>,
) -> bool {
    let Some(ii) = world.get::<ItemInteract>(item).cloned() else {
        return false;
    };
    if world
        .get::<ItemCondition>(item)
        .is_some_and(|c| c.value <= 0.0)
    {
        return false;
    }
    let all = ii.components.iter().enumerate();
    let all: Vec<usize> = all
        .filter(|(_, c)| c.auto_activate_on_use)
        .map(|(k, _)| k)
        .collect();
    use_components(world, item, &all, use_target, dt, user)
}

/// Uses these components of an item, one after another.
fn use_components(
    world: &mut World,
    item: Entity,
    which: &[usize],
    use_target: Option<Target>,
    dt: f32,
    user: Option<Entity>,
) -> bool {
    let mut any = false;
    for &k in which {
        if !has_contained(world, item, k) {
            continue;
        }
        let ok = match world.get::<Weapon>(item).map(|w| w.defs.clone()) {
            Some(d) if d.defs.ranged.as_ref().is_some_and(|r| r.component == k) => false,
            Some(d) if d.defs.melee.as_ref().is_some_and(|m| m.component == k) => false,
            Some(d) if d.defs.turret.as_ref().is_some_and(|t| t.component == k) => {
                super::turret::try_launch(world, item, user, false)
            }
            // `misc-item-components.md` §2.4, §5.2: the discharger arms
            // itself (and reports failure); propulsion needs a user.
            _ if crate::sim::misc_items::component_use(world, item, k, user)
                .is_some_and(|ok| !ok) =>
            {
                false
            }
            // `repair-tool.md` §4.1 item 3: the tool runs its own use.
            _ if crate::sim::repair_tool::is_tool(world, item, k) => {
                crate::sim::repair_tool::use_without_character(world, item, k, dt)
            }
            _ => true,
        };
        if !ok || world.get_entity(item).is_err() {
            continue;
        }
        any = true;
        let name = { world.get::<ItemInteract>(item) }
            .and_then(|i| i.components.get(k))
            .map(|c| c.name.clone());
        if let Some(name) = name {
            crate::sim::events::effect_events::item_used(world, item, &name, user);
        }
        let args = ApplyArgs {
            use_target,
            user: user.and_then(|u| gid(world, u)),
            ..ApplyArgs::new(dt)
        };
        apply_component_effects(world, item, k, ActionType::OnUse, &args);
        if world.get_entity(item).is_err() {
            break;
        }
    }
    any
}

/// `<Use>` of an effect on an item target (§11.3): no user (unless the
/// effect gets it from the parent inventory, not modelled), the core dt.
pub(crate) fn use_by_effect(
    world: &mut World,
    item: Entity,
    use_target: Option<Target>,
    dt: f32,
    effect: &Arc<StatusEffectDef>,
) {
    if world.get_entity(item).is_err() {
        return;
    }
    let names = effect.use_item.as_ref();
    let part = names.map_or("", |u| u.item_component.trim());
    let first = names.map_or("", |u| u.depended_item_component.trim());
    if part.is_empty() && first.is_empty() {
        use_without_character(world, item, use_target, dt, None);
        return;
    }
    let Some(fx) = world.get::<ItemFx>(item).map(|f| f.effects.clone()) else {
        return;
    };
    // The other component has to be in use: it is when the effect is one of
    // its own, which is the only way content asks for it.
    let used = first.is_empty()
        || fx.components.iter().any(|c| {
            let own = |i: &u32| Arc::ptr_eq(&fx.effects[*i as usize], effect);
            c.name.eq_ignore_ascii_case(first) && c.effects.iter().any(own)
        });
    if used {
        let all = fx.components.iter().enumerate();
        let named = all.filter(|(_, c)| c.name.eq_ignore_ascii_case(part));
        let named: Vec<usize> = named.map(|(k, _)| k).collect();
        use_components(world, item, &named, use_target, dt, None);
    }
}
