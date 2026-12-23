// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Picking items up through interaction: the `Pickable`/`Holdable` pick,
//! timed picks (also crowbar forcing of doors) and their cancellation.
//! Rules: `docs/specs/interaction.md` §11; `docs/specs/inventory.md` §7.2–
//! §7.4; `docs/specs/doors.md` §5.3 (forcing).

use abyssal_content::prefabs::interaction::ComponentRole;
use abyssal_content::prefabs::inventory::PickableKind;
use abyssal_content::talents::program::Trigger;
use bevy_ecs::prelude::{Entity, World};

use super::data::ItemInteract;
use super::reach::{self, Spaces};
use super::{InteractionEvent, Interactor, TimedPick, act, emit};
use crate::sim::characters::Character;
use crate::sim::inventory::{Inventories, InventoryDefs, Kind, with_world_inventories};
use crate::sim::talents::AbilityObject;
use crate::sim::{GameId, ItemRef};

/// One tick (s).
const DT: f32 = crate::sim::clock::STEP as f32;

/// A pickable component's pick (`inventory.md` §7.2, §7.4): immediate, or
/// a timed pick that reports "not picked yet".
pub(crate) fn pick(
    world: &mut World,
    e: Entity,
    item: Entity,
    k: usize,
    kind: PickableKind,
) -> bool {
    let Some(cid) = world.get::<GameId>(e).map(|g| g.0) else {
        return false;
    };
    // 1. Another timed pick of this item is running.
    if any_picking(world, item) {
        return false;
    }
    let Some(store) = world.get_resource::<Inventories>() else {
        return false;
    };
    let Some(inv) = store.character_inventory(cid).and_then(|i| store.get(i)) else {
        return false;
    };
    if let Kind::Character(slots) = &inv.kind
        && !slots.accessible_when_alive
        && !slots.accessible_by_owner
    {
        return false;
    }
    let Some(ii) = world.get::<ItemInteract>(item) else {
        return false;
    };
    let time = ii.components.get(k).map_or(0.0, |c| c.picking_time);
    let attachable = world
        .get::<ItemRef>(item)
        .and_then(|r| world.resource::<InventoryDefs>().0.get(r.prefab))
        .and_then(|d| d.pickables.iter().find(|p| p.component == k))
        .is_some_and(|p| p.attachable);
    // §7.4: an attachable holdable that is not attached picks at once.
    if kind == PickableKind::Holdable && attachable && !ii.attached {
        return on_picked(world, e, item, k);
    }
    // §7.4: a planter stays where it is while something grows in it.
    if kind == PickableKind::Holdable
        && attachable
        && crate::sim::gardening::planter::occupied(world, item)
    {
        return false;
    }
    // The devices of an outpost and those with a locked panel stay.
    if kind == PickableKind::Holdable
        && attachable
        && !crate::sim::outpost_rules::detachable(world, item)
    {
        return false;
    }
    // Cannot be picked by hand (`level-resources.md` §9.4).
    if time >= f32::MAX {
        return false;
    }
    // `addedpickingspeedmultiplier` is a hook.
    if time > 0.0 {
        let mut about = AbilityObject {
            item_prefab: world.get::<ItemRef>(item).map(|r| r.prefab),
            ..AbilityObject::value(time)
        };
        crate::sim::talents::raise(world, e, Trigger::OnItemPicked, &mut about);
        start(world, e, item, k, about.value.unwrap_or(time));
        return false;
    }
    on_picked(world, e, item, k)
}

/// On picked (`inventory.md` §7.3) through the inventories; detaches an
/// attached holdable.
pub(crate) fn on_picked(world: &mut World, e: Entity, item: Entity, k: usize) -> bool {
    let (Some(cid), Some(iid)) = (
        world.get::<GameId>(e).map(|g| g.0),
        world.get::<GameId>(item).map(|g| g.0),
    ) else {
        return false;
    };
    if world
        .get::<crate::sim::gardening::Planter>(item)
        .is_some_and(|p| p.def.component == k)
    {
        return crate::sim::gardening::planter::finish_work(world, e, item);
    }
    let ok = with_world_inventories(world, |s, f| s.pick(f, cid, iid, k)).unwrap_or(false);
    if ok && let Some(mut ii) = world.get_mut::<ItemInteract>(item) {
        ii.attached = false;
        crate::sim::level_items::detached(world, item);
    }
    if ok {
        emit(world, InteractionEvent::Taken { character: e, item });
    }
    ok
}

fn any_picking(world: &mut World, item: Entity) -> bool {
    let mut q = world.query::<&Interactor>();
    q.iter(world)
        .any(|s| s.picking.is_some_and(|p| p.item == item))
}

/// Starts a timed pick unless the character picks something else.
pub(crate) fn start(world: &mut World, e: Entity, item: Entity, k: usize, time: f32) {
    let Some(mut st) = world.get_mut::<Interactor>(e) else {
        return;
    };
    if st.picking.is_some_and(|p| p.item != item) {
        return;
    }
    if st.picking.is_none() {
        st.picking = Some(TimedPick {
            item,
            component: k,
            elapsed: 0.0,
            required: time,
        });
    }
}

/// Stops the character's timed pick.
pub(crate) fn cancel(world: &mut World, e: Entity) {
    if let Some(mut st) = world.get_mut::<Interactor>(e) {
        st.picking = None;
    }
}

/// Stops every character's timed pick of `item`.
pub(crate) fn cancel_item(world: &mut World, item: Entity) {
    let mut q = world.query::<&mut Interactor>();
    for mut st in q.iter_mut(world) {
        if st.picking.is_some_and(|p| p.item == item) {
            st.picking = None;
        }
    }
}

/// Advances every timed pick (`inventory.md` §7.2): cancelled by aiming,
/// losing reach, the item entering an inventory; completed picks run
/// their action.
pub(crate) fn advance(world: &mut World, chars: &[Entity]) {
    let spaces = Spaces::capture(world);
    for &e in chars {
        let Some(p) = world.get::<Interactor>(e).and_then(|s| s.picking) else {
            continue;
        };
        let aim = world.get::<Interactor>(e).is_some_and(|s| s.input.aim.held);
        let reachable = reach::who(world, e, &spaces).is_some_and(|who| {
            reach::can_interact_with(world, &who, p.item, &spaces, true).is_some()
        });
        let contained = reach::parent_inventory(world, p.item).is_some();
        let alive = world
            .get::<Character>(e)
            .is_some_and(|c| c.alive && !c.removed);
        if aim || !reachable || contained || !alive || world.get_entity(p.item).is_err() {
            cancel(world, e);
            continue;
        }
        let elapsed = p.elapsed + DT;
        if elapsed < p.required {
            if let Some(mut st) = world.get_mut::<Interactor>(e) {
                st.picking = Some(TimedPick { elapsed, ..p });
            }
            continue;
        }
        cancel(world, e);
        complete(world, e, p.item, p.component);
    }
}

fn complete(world: &mut World, e: Entity, item: Entity, k: usize) {
    let role = world
        .get::<ItemInteract>(item)
        .and_then(|i| i.components.get(k))
        .map(|c| c.role);
    let done = match role {
        Some(ComponentRole::Door) => {
            // Forcing: toggle with action OnPicked, then OnPicked effects.
            act::door_toggle(world, item, Some(e), true);
            true
        }
        Some(ComponentRole::Pickable(_)) => on_picked(world, e, item, k),
        _ => false,
    };
    if done {
        emit(
            world,
            InteractionEvent::TimedPickDone {
                character: e,
                item,
                component: k,
            },
        );
    }
}
