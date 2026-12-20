// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The interaction update, `TryInteract` with the components' pick and
//! select, the selected items over time and forced deselection.
//! Rules: `docs/specs/interaction.md` §2.2, §5, §6, §7;
//! `docs/specs/doors.md` §5.3; `docs/specs/item-containers.md` §11.2.

use std::collections::HashSet;

use abyssal_content::prefabs::interaction::{ComponentRole, InputKey};
use bevy_ecs::prelude::{Entity, World};

use super::data::ItemInteract;
use super::reach::{self, Spaces, Who};
use super::{InteractionEvent, Interactor, KeyState, controller, emit, focus, ladders, picking};
use crate::sim::characters::{Character, Ragdoll, anim};
use crate::sim::doors::DoorState;
use crate::sim::inventory::{Inventories, Owner};
use crate::sim::power::PowerNet;
use crate::sim::signals::{self, Signal};
use crate::sim::{GameId, Physics};

/// A forced key of `TryInteract` (network correction and AI pretend that
/// `Select` or `Use` was hit, §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Force {
    /// The user's real inputs.
    None,
    /// Pretend `Select` was hit.
    Select,
    /// Pretend `Use` was hit.
    Use,
}

/// §2.2 steps 2 and 6: releasing the fire button must not also select.
pub(crate) fn sample_input(world: &mut World, e: Entity) {
    let Some(mut st) = world.get_mut::<Interactor>(e) else {
        return;
    };
    if st.was_firing && !st.input.shoot.held {
        if st.input.select_like_shoot {
            st.input.select = KeyState::default();
        }
        if st.input.use_like_shoot {
            st.input.use_key = KeyState::default();
        }
        st.was_firing = false;
    }
    if st.input.aim.held && st.input.shoot.held {
        st.was_firing = true;
    }
}

fn attached_to_controller(world: &World, e: Entity) -> bool {
    let Some(sel) = world.get::<Interactor>(e).and_then(|s| s.selected) else {
        return false;
    };
    let Some(ii) = world.get::<ItemInteract>(sel) else {
        return false;
    };
    ii.components.iter().enumerate().any(|(k, c)| {
        c.controller
            .as_ref()
            .is_some_and(|d| d.force_user_to_stay_attached)
            && ii.controller(k).is_some_and(|u| u.user == Some(e))
    })
}

/// The interaction update of a controlled character (§5).
pub(crate) fn interaction_update(world: &mut World, e: Entity) {
    // 1.
    {
        let Some(mut st) = world.get_mut::<Interactor>(e) else {
            return;
        };
        if st.disable_interact {
            st.disable_interact = false;
            return;
        }
    }
    let spaces = Spaces::capture(world);
    let Some(who) = reach::who(world, e, &spaces) else {
        return;
    };
    // 2.
    if !who.can_interact {
        let attached = attached_to_controller(world, e);
        if !attached {
            set_selected(world, e, None);
        }
        set_secondary(world, e, None);
        let allow = who.allow_input;
        if let Some(mut st) = world.get_mut::<Interactor>(e) {
            st.focused_item = None;
            if !allow {
                st.focused_character = None;
                st.selected_character = None;
            }
        }
        if !allow {
            return;
        }
    }
    // 3. Focus (the local player).
    focus::refresh(world, e, &who, &spaces);
    // 4. Ladder auto-grab.
    ladders::auto_grab(world, e, &who, &spaces);
    // 5. The decision chain: the first matching rule runs.
    let Some(st) = world.get::<Interactor>(e).cloned() else {
        return;
    };
    let i = st.input;
    let same = i.select_deselect_same;
    if st.selected_character.is_some() && (i.grab.hit || i.health.hit) {
        // 5.1 Stop dragging / treating.
        if let Some(mut s) = world.get_mut::<Interactor>(e) {
            s.selected_character = None;
        }
        return;
    }
    if let Some(fc) = st.focused_character {
        if i.grab.hit && can_drag(world, fc) && (who.can_interact || can_eat_dead(world, e, fc)) {
            // 5.2 Drag (the dragging animation is a hook).
            if let Some(mut s) = world.get_mut::<Interactor>(e) {
                s.selected_character = Some(fc);
            }
            return;
        }
        // 5.3 Pets and 5.5 custom interactions are AI/event hooks.
        if i.health.hit && who.can_interact && within(world, &who, fc, &spaces, 160.0) {
            // 5.4 Treat (the health window is a UI hook).
            if let Some(mut s) = world.get_mut::<Interactor>(e) {
                s.selected_character = if s.selected_character == Some(fc) {
                    None
                } else {
                    Some(fc)
                };
            }
            return;
        }
    }
    let focus_ok =
        |item: Option<Entity>| st.focused_item.is_none() || st.focused_item == item || !same;
    if i.deselect.hit && st.selected.is_some() && focus_ok(st.selected) {
        // 5.6
        set_selected(world, e, None);
        return;
    }
    if i.deselect.hit
        && let Some(sec) = st.secondary
        && !world
            .get::<ItemInteract>(sec)
            .is_some_and(ItemInteract::is_ladder)
        && focus_ok(Some(sec))
    {
        // 5.7: Deselect never releases a ladder.
        set_secondary(world, e, None);
        return;
    }
    if i.health.hit && st.selected.is_some() {
        // 5.8
        set_selected(world, e, None);
        return;
    }
    if let Some(item) = st.focused_item {
        // 5.9
        if same && let Some(mut s) = world.get_mut::<Interactor>(e) {
            s.input.deselect.hit = false;
        }
        try_interact(world, e, item, Force::None);
    }
}

/// Draggable by the character (§12: knocked down, ragdolled or hands
/// locked; pets and bots need AI).
pub(crate) fn can_drag(world: &World, other: Entity) -> bool {
    let (Some(ch), Some(rd)) = (world.get::<Character>(other), world.get::<Ragdoll>(other)) else {
        return false;
    };
    !ch.removed
        && (ch.ragdolled
            || ch.stun_value() > 0.0
            || ch.incapacitated
            || !ch.alive
            || reach::hands_disabled(rd))
}

fn can_eat_dead(world: &World, e: Entity, other: Entity) -> bool {
    let dead = world.get::<Character>(other).is_some_and(|c| !c.alive);
    let eater = world.get::<Interactor>(e).is_some_and(|s| s.can_eat_param)
        && world.get::<Character>(e).is_some_and(|c| !c.humanoid);
    dead && eater
}

pub(crate) fn within(world: &World, who: &Who, other: Entity, spaces: &Spaces, px: f32) -> bool {
    let Some(physics) = world.get_resource::<Physics>() else {
        return false;
    };
    let Some(rd) = world.get::<Ragdoll>(other) else {
        return false;
    };
    rd.collider_pose(physics.0.solver()).is_some_and(|p| {
        let w = spaces.to_world(p.position, rd.sub);
        (w[0] - who.pos[0]).hypot(w[1] - who.pos[1]) <= px
    })
}

fn key_hit(st: &Interactor, key: InputKey, force: Force) -> bool {
    match force {
        Force::Select => key == InputKey::Select,
        Force::Use => key == InputKey::Use,
        Force::None => {
            let i = &st.input;
            match key {
                // A key bound to the primary mouse does not count over UI
                // (§6.1 step 3.1); only Select is assumed to be.
                InputKey::Select => i.select.hit && !(i.cursor_over_ui && i.select_like_shoot),
                InputKey::Use => i.use_key.hit,
                InputKey::Aim => i.aim.hit,
                InputKey::Other => false,
            }
        }
    }
}

/// `TryInteract` (§6.1): returns true when the character interacted.
pub fn try_interact(world: &mut World, e: Entity, item: Entity, force: Force) -> bool {
    let spaces = Spaces::capture(world);
    let Some(who) = reach::who(world, e, &spaces) else {
        return false;
    };
    // 1. Campaign interaction types: hook. 2.
    if !reach::interactable(world, &who, item) {
        return false;
    }
    let Some(count) = world.get::<ItemInteract>(item).map(|i| i.components.len()) else {
        return false;
    };
    let mut interacted = false;
    let mut selected = false;
    for k in 0..count {
        let Some(c) = world
            .get::<ItemInteract>(item)
            .and_then(|i| i.components.get(k).cloned())
        else {
            break;
        };
        let Some(st) = world.get::<Interactor>(e) else {
            return false;
        };
        // 3.1 Aim blocks everything but ladders.
        let aim_blocked =
            c.role != ComponentRole::Ladder && st.input.aim.held && force == Force::None;
        let (pick_hit, select_hit) = if aim_blocked {
            (false, false)
        } else {
            (
                key_hit(st, c.pick_key, force),
                key_hit(st, c.select_key, force),
            )
        };
        // 3.2
        if !pick_hit && !select_hit {
            continue;
        }
        // 3.3 Skills: characters have no skills yet (message hook).
        // 3.4
        let (has, msg) = reach::has_required_items(world, e, item, k);
        if !has {
            if let Some(msg) = msg {
                emit(
                    world,
                    InteractionEvent::MissingItems {
                        character: e,
                        item,
                        msg,
                    },
                );
            }
            continue;
        }
        // 3.5 Pick, else select (short-circuit: select only when the pick
        // was not tried or failed).
        let ok = (c.can_be_picked && pick_hit && pick(world, e, item, k))
            || (c.can_be_selected && select_hit && select(world, e, item, k));
        if ok {
            interacted = true;
            emit(
                world,
                InteractionEvent::Picked {
                    character: e,
                    item,
                    component: k,
                },
            );
            if c.can_be_selected && c.role != ComponentRole::Door {
                selected = true;
            }
            if c.role == ComponentRole::Repairable && select_hit {
                emit(
                    world,
                    InteractionEvent::RepairStarted {
                        character: e,
                        item,
                        component: k,
                    },
                );
            }
        }
    }
    // 4. A container in the user's own inventory is never selected.
    if in_own_inventory(world, e, item) {
        selected = false;
    }
    // 5.
    if !interacted {
        return false;
    }
    // 6.
    emit(world, InteractionEvent::Interacted { character: e, item });
    // 7.
    let Some(st) = world.get::<Interactor>(e).cloned() else {
        return true;
    };
    let select_hit = st.input.select.hit || force == Force::Select;
    let secondary_item = world
        .get::<ItemInteract>(item)
        .is_some_and(ItemInteract::is_secondary);
    if st.selected == Some(item) {
        if select_hit {
            set_selected(world, e, None);
        }
    } else if st.secondary == Some(item) {
        if select_hit {
            set_secondary(world, e, None);
        }
    } else if selected {
        if secondary_item {
            set_secondary(world, e, Some(item));
        } else {
            set_selected(world, e, Some(item));
        }
    }
    // 8. Skill message: hook. 9. A contained item leaves its container.
    if let Some(id) = world.get::<GameId>(item).map(|g| g.0) {
        let in_item = world.get_resource::<Inventories>().is_some_and(|s| {
            s.parent(id)
                .and_then(|p| s.get(p))
                .is_some_and(|i| matches!(i.owner, Owner::Item { .. }))
        });
        if in_item {
            crate::sim::inventory::with_world_inventories(world, |s, f| {
                if let Some(p) = s.parent(id) {
                    s.remove(f, id, p);
                }
            });
        }
    }
    true
}

fn in_own_inventory(world: &World, e: Entity, item: Entity) -> bool {
    let (Some(cid), Some(iid)) = (
        world.get::<GameId>(e).map(|g| g.0),
        world.get::<GameId>(item).map(|g| g.0),
    ) else {
        return false;
    };
    let Some(store) = world.get_resource::<Inventories>() else {
        return false;
    };
    let has_container = !store.owned_by(iid).is_empty();
    has_container
        && store
            .owning_character_inventory(iid)
            .and_then(|i| store.get(i))
            .is_some_and(|i| i.owner == Owner::Character(cid))
}

/// A component's pick (§6.3).
fn pick(world: &mut World, e: Entity, item: Entity, k: usize) -> bool {
    let Some(role) = role(world, item, k) else {
        return false;
    };
    match role {
        ComponentRole::Pickable(kind) => picking::pick(world, e, item, k, kind),
        ComponentRole::ItemContainer(index) => container_pick(world, e, item, index),
        ComponentRole::Door => door_pick(world, e, item, k),
        ComponentRole::Controller => controller::pick(world, e, item, k),
        ComponentRole::PickWithPicker => true,
        ComponentRole::Generic
        | ComponentRole::Ladder
        | ComponentRole::ConnectionPanel
        | ComponentRole::Repairable => false,
    }
}

/// A component's select (§6.3).
fn select(world: &mut World, e: Entity, item: Entity, k: usize) -> bool {
    let Some(role) = role(world, item, k) else {
        return false;
    };
    match role {
        ComponentRole::Ladder => ladders::select(world, e, item),
        ComponentRole::Controller => controller::select(world, e, item, k),
        ComponentRole::Door => door_select(world, e, item, k),
        ComponentRole::ItemContainer(index) => container_select(world, e, item, k, index),
        ComponentRole::ConnectionPanel => {
            // Refused when rewiring is impossible: a dynamic body outside a
            // circuit box (circuit boxes do not exist yet).
            let id = world.get::<GameId>(item).map(|g| g.0);
            let dynamic = id.is_some_and(|id| {
                world
                    .get_resource::<Physics>()
                    .is_some_and(|p| p.0.dynamic_items().any(|d| d == id))
            });
            !dynamic
        }
        ComponentRole::Generic
        | ComponentRole::Pickable(_)
        | ComponentRole::Repairable
        | ComponentRole::PickWithPicker => world
            .get::<ItemInteract>(item)
            .and_then(|i| i.components.get(k))
            .is_some_and(|c| c.can_be_selected),
    }
}

fn role(world: &World, item: Entity, k: usize) -> Option<ComponentRole> {
    world
        .get::<ItemInteract>(item)
        .and_then(|i| i.components.get(k))
        .map(|c| c.role)
}

// ---------------------------------------------------------------------------
// Containers (`item-containers.md` §11.2).

/// The auto-interaction of a container: tries each eligible contained
/// item; the first success becomes the focused item.
fn auto_interact(world: &mut World, e: Entity, item: Entity, index: usize) -> bool {
    let Some(id) = world.get::<GameId>(item).map(|g| g.0) else {
        return false;
    };
    let (contents, tags) = {
        let Some(store) = world.get_resource::<Inventories>() else {
            return false;
        };
        let Some(inv) = store.owned_by(id).get(index).and_then(|&i| store.get(i)) else {
            return false;
        };
        let Some(c) = inv.container() else {
            return false;
        };
        if !c.def.auto_interact_with_contained {
            return false;
        }
        (inv.all_items(), c.def.auto_interact_tags.clone())
    };
    for x in contents {
        let eligible = tags.is_empty()
            || world
                .get_resource::<crate::sim::inventory::Placements>()
                .and_then(|p| p.0.get(&x))
                .is_some_and(|p| {
                    p.tags
                        .iter()
                        .any(|t| tags.iter().any(|w| w.eq_ignore_ascii_case(t)))
                });
        if !eligible {
            continue;
        }
        let Some(xe) = world.resource::<crate::sim::EntityIndex>().get(x) else {
            continue;
        };
        if try_interact(world, e, xe, Force::None) {
            if let Some(mut st) = world.get_mut::<Interactor>(e) {
                st.focused_item = Some(xe);
            }
            return true;
        }
    }
    false
}

fn container_select(world: &mut World, e: Entity, item: Entity, k: usize, index: usize) -> bool {
    if reach::parent_inventory(world, item).is_some_and(|p| {
        world
            .get_resource::<Inventories>()
            .and_then(|s| s.get(p))
            .is_some_and(|i| matches!(i.owner, Owner::Item { .. }))
    }) {
        return false;
    }
    if !reach::container_accessible(world, item, index) {
        return false;
    }
    let nothing_selected = world
        .get::<Interactor>(e)
        .is_some_and(|s| s.selected.is_none());
    if nothing_selected && auto_interact(world, e, item, index) {
        return false;
    }
    // Talent hook "open item container".
    if in_own_inventory(world, e, item) {
        return false;
    }
    world
        .get::<ItemInteract>(item)
        .and_then(|i| i.components.get(k))
        .is_some_and(|c| c.can_be_selected)
}

fn container_pick(world: &mut World, e: Entity, item: Entity, index: usize) -> bool {
    if !reach::container_accessible(world, item, index) {
        return false;
    }
    if auto_interact(world, e, item, index) {
        return true;
    }
    // The component becomes active; the pick succeeds with a picker.
    true
}

// ---------------------------------------------------------------------------
// Doors (`doors.md` §5.3).

/// The controllers wired (recursively through signal connections) to
/// item `item`.
fn connected_controllers(world: &World, item: Entity) -> Vec<(Entity, usize)> {
    let Some(net) = world.get_resource::<PowerNet>() else {
        return Vec::new();
    };
    let Some(id) = world.get::<GameId>(item).map(|g| g.0) else {
        return Vec::new();
    };
    let Some(start) = net.item_index(id) else {
        return Vec::new();
    };
    let mut seen = HashSet::from([start]);
    let mut queue = vec![start];
    let mut out = Vec::new();
    while let Some(p) = queue.pop() {
        if seen.len() > 256 {
            break;
        }
        let conns: Vec<usize> = net
            .connections()
            .iter()
            .enumerate()
            .filter(|(_, c)| c.item == p && !c.is_power)
            .map(|(i, _)| i)
            .collect();
        for c in conns {
            let conn = crate::sim::power::ConnId(c as u32);
            for (_, other) in net.far_ends(conn) {
                if !seen.insert(other) {
                    continue;
                }
                let Some(oe) = net.items().get(other).map(|i| i.entity) else {
                    continue;
                };
                match world
                    .get::<ItemInteract>(oe)
                    .and_then(ItemInteract::first_controller)
                {
                    Some(k) => out.push((oe, k)),
                    None => queue.push(other),
                }
            }
        }
    }
    out
}

/// Door access (`doors.md` §5.3).
fn door_access(world: &World, e: Entity, item: Entity, k: usize) -> bool {
    let Some(c) = world
        .get::<ItemInteract>(item)
        .and_then(|i| i.components.get(k))
    else {
        return false;
    };
    if !reach::generic_required_items(world, e, item, c).0 {
        return false;
    }
    if c.integrated_buttons {
        return true;
    }
    let controllers = connected_controllers(world, item);
    controllers.is_empty()
        || controllers
            .iter()
            .any(|&(ce, ck)| reach::has_required_items(world, e, ce, ck).0)
}

/// `ToggleState` (`doors.md` §5.3): returns false on failure.
pub(crate) fn door_toggle(
    world: &mut World,
    item: Entity,
    user: Option<Entity>,
    forced: bool,
) -> bool {
    let toggle_when_clicked = world
        .get::<ItemInteract>(item)
        .and_then(|i| i.components.iter().find(|c| c.role == ComponentRole::Door))
        .is_none_or(|c| c.toggle_when_clicked);
    let Some(mut d) = world.get_mut::<DoorState>(item) else {
        return false;
    };
    if d.cooldown_timer > 0.0 && user != d.last_user {
        emit(world, InteractionEvent::DoorFailed { item });
        return false;
    }
    if toggle_when_clicked {
        d.cooldown_timer = d.toggle_cooldown;
    }
    // Jamming does not exist yet.
    if d.is_stuck {
        d.cooldown_timer = 1.0;
        emit(world, InteractionEvent::DoorFailed { item });
        return false;
    }
    d.last_user = user;
    let target = !d.open;
    let changed = toggle_when_clicked && d.set_state(target);
    let power = world
        .get::<GameId>(item)
        .and_then(|g| world.resource::<PowerNet>().item_index(g.0));
    if let Some(p) = power {
        signals::send_named(world, p, "activate_out", Signal::from_sender("1", user));
    }
    if changed {
        // §5.1 step 3: every character's picking of this door stops.
        picking::cancel_item(world, item);
        emit(
            world,
            InteractionEvent::DoorToggled {
                item,
                open: target,
                forced,
            },
        );
    }
    true
}

/// `Door.Select` (`doors.md` §5.3): toggles with access; succeeds only
/// when broken (the door never becomes the selection).
fn door_select(world: &mut World, e: Entity, item: Entity, k: usize) -> bool {
    if world.get::<DoorState>(item).is_some_and(|d| d.broken) {
        return true;
    }
    if door_access(world, e, item, k) {
        picking::cancel(world, e);
        door_toggle(world, item, Some(e), false);
    }
    false
}

/// `Door.Pick` (`doors.md` §5.3): forcing with the required tool when the
/// character has no access; a timed pick. Repair diversion is a hook.
fn door_pick(world: &mut World, e: Entity, item: Entity, k: usize) -> bool {
    let Some(c) = world
        .get::<ItemInteract>(item)
        .and_then(|i| i.components.get(k).cloned())
    else {
        return false;
    };
    if c.required.is_empty() || door_access(world, e, item, k) {
        return false;
    }
    if !reach::holds_equipped_requirement(world, e, item, &c) {
        return false;
    }
    picking::start(world, e, item, k, c.picking_time);
    false
}

// ---------------------------------------------------------------------------
// Selection (§7).

/// Sets the selected item (§7.1) and reports the change.
pub(crate) fn set_selected(world: &mut World, e: Entity, item: Option<Entity>) {
    let Some(mut st) = world.get_mut::<Interactor>(e) else {
        return;
    };
    let previous = st.selected;
    st.selected = item;
    if previous != item {
        emit(
            world,
            InteractionEvent::Selected {
                character: e,
                item,
                previous,
            },
        );
    }
}

/// Sets the secondary item; letting go of a ladder stops the climbing that
/// the selection started (§8.5).
pub(crate) fn set_secondary(world: &mut World, e: Entity, item: Option<Entity>) {
    let Some(mut st) = world.get_mut::<Interactor>(e) else {
        return;
    };
    let previous = st.secondary;
    st.secondary = item;
    let was_climbing = st.climbing_selected;
    let still_ladder = item.is_some_and(|i| {
        world
            .get::<ItemInteract>(i)
            .is_some_and(ItemInteract::is_ladder)
    });
    if was_climbing && !still_ladder {
        if let Some(mut st) = world.get_mut::<Interactor>(e) {
            st.climbing_selected = false;
        }
        if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
            anim::stop_climbing(&mut rd.anim);
            rd.ignore_platforms = false;
        }
    }
    if previous != item {
        emit(
            world,
            InteractionEvent::SecondarySelected { character: e, item },
        );
    }
}

/// Forced deselection after the body update (§7.2): incapacitated, dead,
/// ragdolled or unable to move, stunned.
pub(crate) fn forced_deselection(world: &mut World, e: Entity) {
    let (Some(ch), Some(rd)) = (world.get::<Character>(e), world.get::<Ragdoll>(e)) else {
        return;
    };
    let dead = !ch.alive || ch.removed;
    let incapacitated = ch.incapacitated;
    let ragdolled = ch.ragdolled || !ch.can_move(rd);
    let ragdoll_input = ch.input.is_some_and(|i| i.ragdoll) || ch.ragdoll_input;
    let stunned = ch.stun > 0.0;
    if dead || incapacitated {
        set_selected(world, e, None);
        set_secondary(world, e, None);
        if let Some(mut st) = world.get_mut::<Interactor>(e) {
            st.selected_character = None;
        }
        return;
    }
    if ragdolled || stunned {
        let attached = attached_to_controller(world, e);
        if !attached || (ragdolled && ragdoll_input) {
            set_selected(world, e, None);
        }
        set_secondary(world, e, None);
        if let Some(mut st) = world.get_mut::<Interactor>(e) {
            st.selected_character = None;
        }
    }
}

/// Must deselect (§7.2): the selection fails §3.4, or none of its
/// components can be selected with its required items.
pub(crate) fn must_deselect(world: &mut World, e: Entity) {
    let Some(st) = world.get::<Interactor>(e).cloned() else {
        return;
    };
    if !st.has_selected_any() {
        return;
    }
    let spaces = Spaces::capture(world);
    let Some(who) = reach::who(world, e, &spaces) else {
        return;
    };
    let ai = world.get::<Character>(e).is_some_and(|c| c.input.is_none());
    let keep = |world: &World, item: Entity| -> bool {
        if ai && !who.can_interact && attached_to_controller(world, e) {
            return true;
        }
        if reach::can_interact_with(world, &who, item, &spaces, true).is_none() {
            return false;
        }
        let Some(ii) = world.get::<ItemInteract>(item) else {
            return false;
        };
        (0..ii.components.len()).any(|k| {
            ii.components[k].can_be_selected && reach::has_required_items(world, e, item, k).0
        })
    };
    if let Some(sel) = st.selected
        && !keep(world, sel)
    {
        set_selected(world, e, None);
    }
    if let Some(sec) = st.secondary
        && !keep(world, sec)
    {
        set_secondary(world, e, None);
    }
}
