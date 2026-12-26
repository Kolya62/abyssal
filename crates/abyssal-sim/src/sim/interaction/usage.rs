// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Using held and selected items in `Control`: the drop key, the try-use
//! matrix, item use and secondary use.
//! Rules: `docs/specs/interaction.md` §10.

use abyssal_content::prefabs::interaction::ComponentRole;
use bevy_ecs::prelude::{Entity, World};

use super::data::ItemInteract;
use super::reach::{self, Spaces};
use super::{InteractionEvent, Interactor, controller, emit};
use crate::sim::characters::Character;
use crate::sim::inventory::{Inventories, PutOptions, with_world_inventories};
use crate::sim::mod_components;
use crate::sim::scripting::Moment;
use crate::sim::{EntityIndex, GameId, ItemCondition};

/// One tick (s).
const DT: f32 = crate::sim::clock::STEP as f32;

/// The item use of `Control` (§10.1) for one character.
pub(crate) fn control_use(world: &mut World, e: Entity) {
    // The view target is cleared at the start of every `Control` (§1.1);
    // a controller's secondary use sets it again.
    if let Some(mut st) = world.get_mut::<Interactor>(e) {
        st.view_target = None;
        st.camera = None;
    }
    let Some(ch) = world.get::<Character>(e) else {
        return;
    };
    if !ch.input_allowed() {
        return;
    }
    let Some(cid) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    let Some(st) = world.get::<Interactor>(e).cloned() else {
        return;
    };
    let held: Vec<Entity> = world
        .get_resource::<Inventories>()
        .filter(|s| s.character_inventory(cid).is_some())
        .map(|s| {
            let index = world.resource::<EntityIndex>();
            s.held_items(cid)
                .into_iter()
                .filter_map(|id| index.get(id))
                .collect()
        })
        .unwrap_or_default();
    // 1. The drop key: the first held item in reach.
    if st.input.drop_item.hit {
        drop_one(world, e, &held, st.selected);
    }
    // 2. Held items, unless a selection disables their usage.
    let disabled = [st.selected, st.secondary].iter().flatten().any(|&s| {
        world
            .get::<ItemInteract>(s)
            .is_some_and(|i| i.def.disable_item_usage_when_selected)
    });
    if !disabled {
        let worn = crate::sim::info::skills::usable_when_worn(world, e);
        for h in held.into_iter().chain(worn) {
            try_use(world, e, h);
        }
    }
    // 3. The selected item.
    if let Some(sel) = st.selected {
        try_use(world, e, sel);
    }
}

fn drop_one(world: &mut World, e: Entity, held: &[Entity], selected: Option<Entity>) {
    let spaces = Spaces::capture(world);
    let Some(who) = reach::who(world, e, &spaces) else {
        return;
    };
    let Some(&item) = held
        .iter()
        .find(|&&h| reach::can_interact_with(world, &who, h, &spaces, true).is_some())
    else {
        return;
    };
    let Some(iid) = world.get::<GameId>(item).map(|g| g.0) else {
        return;
    };
    let target = selected.and_then(|s| world.get::<GameId>(s).map(|g| g.0));
    let cid = who.id;
    with_world_inventories(world, |s, f| {
        if let Some(t) = target
            && let Some(&inv) = s.owned_by(t).first()
            && s.get(inv)
                .is_some_and(|i| !i.locked && i.container().is_some())
            && s.put_auto(f, iid, inv, Some(cid), None, PutOptions::default())
        {
            return;
        }
        s.drop_item(f, iid, Some(cid), true, false);
    });
}

/// *Try use* (§10.1).
fn try_use(world: &mut World, e: Entity, item: Entity) {
    let Some(st) = world.get::<Interactor>(e) else {
        return;
    };
    let i = st.input;
    let Some(def) = world.get::<ItemInteract>(item).map(|ii| ii.def.clone()) else {
        return;
    };
    if i.aim.held || !def.require_aim_to_secondary_use {
        secondary_use(world, e, item);
    }
    let aim_ok = !def.require_aim_to_use || i.aim.held;
    // Use for ordinary items, Shoot for shootable ones.
    let pressed = if def.is_shootable {
        i.shoot.held
    } else {
        i.use_key.held
    };
    if pressed && aim_ok {
        use_item(world, e, item);
    }
    // Shooting without aiming shows a hint (UI hook).
}

/// Item use (§10.2).
pub(crate) fn use_item(world: &mut World, e: Entity, item: Entity) {
    let Some(ii) = world.get::<ItemInteract>(item).cloned() else {
        return;
    };
    let aim = world.get::<Interactor>(e).is_some_and(|s| s.input.aim.held);
    if ii.def.require_aim_to_use && !aim {
        return;
    }
    // `allowusewhenbroken` is not parsed yet: broken items are not used.
    if world
        .get::<ItemCondition>(item)
        .is_some_and(|c| c.value <= 0.0)
    {
        return;
    }
    if crate::sim::scripting::use_stopped(world, item, Some(e)) {
        return;
    }
    // A held wire places its next node (`wiring.md` §7.5).
    crate::sim::wiring::use_wire(world, e, item);
    for (k, c) in ii.components.iter().enumerate() {
        if !c.auto_activate_on_use {
            continue;
        }
        // `Contained` requirements gate the component
        // (`handheld-weapons.md` §1: guns need their rounds).
        if !crate::sim::weapons::item_use::has_contained(world, item, k) {
            continue;
        }
        let of_a_mod = mod_components::asked(world, item, k, Moment::Use(Some(e)));
        let ok = match c.role {
            _ if of_a_mod.is_some() => of_a_mod == Some(true),
            ComponentRole::Controller => controller::use_controller(world, e, item, k),
            _ if c.name == "lightcomponent" => true,
            // `repair-tool.md` §4.3.
            _ if c.name == "repairtool" => {
                crate::sim::repair_tool::use_by_character(world, e, item, k)
            }
            // Weapon components decide themselves (ranged, melee,
            // throwable), so do the discharger and propulsion
            // (`misc-item-components.md` §2.4, §5.2); others by
            // `characterusable`.
            // `decals.md` §8.3.
            _ if c.name == "sprayer" => {
                crate::sim::sprayer::use_by_character(world, e, item, k).unwrap_or(false)
            }
            _ => match crate::sim::misc_items::component_use(world, item, k, Some(e)) {
                Some(ok) => ok,
                None => crate::sim::weapons::item_use::use_component(world, e, item, k, c)
                    .unwrap_or(c.character_usable),
            },
        };
        if ok {
            crate::sim::events::effect_events::item_used(world, item, &c.name, Some(e));
            emit(
                world,
                InteractionEvent::Used {
                    character: Some(e),
                    item,
                    component: k,
                    secondary: false,
                    dt: DT,
                    delete: c.delete_on_use,
                },
            );
        }
    }
}

/// Secondary use (§10.2).
pub(crate) fn secondary_use(world: &mut World, e: Entity, item: Entity) {
    let Some(ii) = world.get::<ItemInteract>(item).cloned() else {
        return;
    };
    if world
        .get::<ItemCondition>(item)
        .is_some_and(|c| c.value <= 0.0)
    {
        return;
    }
    crate::sim::wiring::secondary_use_wire(world, item);
    for (k, c) in ii.components.iter().enumerate() {
        // §10.2: the component's contained requirements first.
        if !crate::sim::weapons::item_use::has_contained(world, item, k) {
            continue;
        }
        let of_a_mod = mod_components::asked(world, item, k, Moment::SecondaryUse(Some(e)));
        let ok = match c.role {
            _ if of_a_mod.is_some() => of_a_mod == Some(true),
            ComponentRole::Controller => controller::secondary_use(world, e, item, k),
            // `holdable.md` §7.2: a holdable's secondary use always succeeds
            // with a user (its OnSecondaryUse effects run every tick while
            // aiming: the captain's pipe smokes this way).
            _ if c.name == "holdable" => true,
            _ => false,
        };
        if ok {
            emit(
                world,
                InteractionEvent::Used {
                    character: Some(e),
                    item,
                    component: k,
                    secondary: true,
                    dt: DT,
                    delete: c.delete_on_use,
                },
            );
        }
    }
}
