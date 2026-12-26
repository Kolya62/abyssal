// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The interaction update, `TryInteract` with the components' pick and
//! select, the selected items over time and forced deselection.
//! Rules: `docs/specs/interaction.md` §2.2, §5, §6, §7;
//! `docs/specs/doors.md` §5.3; `docs/specs/item-containers.md` §11.2.

use abyssal_core::collections::HashSet;

use abyssal_content::prefabs::interaction::{ComponentRole, InputKey};
use abyssal_content::talents::program::Trigger;
use bevy_ecs::prelude::{Entity, World};

use super::data::ItemInteract;
use super::reach::{self, Spaces, Who};
use super::{
    InteractionEvent, Interactor, KeyState, Notice, Tone, controller, emit, focus, ladders, picking,
};
use crate::sim::characters::{Character, Ragdoll, anim, drag};
use crate::sim::doors::DoorState;
use crate::sim::inventory::{Inventories, Owner};
use crate::sim::mod_components;
use crate::sim::power::PowerNet;
use crate::sim::scripting::Moment;
use crate::sim::signals::{self, Signal};
use crate::sim::talents::AbilityObject;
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

pub(crate) fn attached_to_controller(world: &World, e: Entity) -> bool {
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
            }
        }
        if !allow {
            // The "cannot act" path: no joint reset (`cpr-and-dragging.md`
            // §2.4).
            drag::clear(world, e);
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
        // 5.1 Stop dragging / treating (`cpr-and-dragging.md` §2.1 step 1).
        drag::release(world, e);
        return;
    }
    if let Some(fc) = st.focused_character {
        if i.grab.hit
            && drag::can_be_dragged_by(world, fc, e)
            && (who.can_interact || can_eat_dead(world, e, fc))
        {
            // 5.2 Drag (§2.1 step 2; the pull is the drag step, §3).
            drag::select(world, e, fc);
            return;
        }
        // 5.3 Playing with a pet (`pets.md` §5); 5.5 custom interactions
        // are event hooks.
        if i.use_key.hit && who.can_interact && crate::sim::talents::is_pet(world, fc) {
            let able = world.get::<Character>(fc).is_some_and(|c| !c.incapacitated);
            if able {
                crate::sim::pets::play(world, fc, e);
                return;
            }
        }
        if i.health.hit && drag::can_be_healed_by(world, fc, e) {
            // 5.4 Treat (§2.1 step 4; the health window is the client's).
            if st.selected_character == Some(fc) {
                drag::release(world, e);
            } else {
                drag::select(world, e, fc);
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
    // 1. The campaign interaction takes the key press (the event reads it).
    if crate::sim::events::item_examinable(world, item) {
        return false;
    }
    // 2.
    if !reach::interactable(world, &who, item) {
        return false;
    }
    let Some(count) = world.get::<ItemInteract>(item).map(|i| i.components.len()) else {
        return false;
    };
    let mut interacted = false;
    let mut selected = false;
    let mut unskilled = false;
    let mut required_skill = None;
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
        // 3.3 Skills never stop anybody; step 8 tells what is missing.
        let missing_skill = c.skills.iter().find_map(|s| {
            let need = s.level * skill_multiplier(world, item, k, c.role);
            let has = crate::sim::info::skills::skill_level(world, e, &s.identifier);
            (has < need).then(|| (s.identifier.clone(), need as i32))
        });
        unskilled |= missing_skill.is_some();
        // 3.4 Only the component the character means to use complains.
        let meant = pick_hit && c.can_be_picked || select_hit && c.can_be_selected;
        let complain = |world: &mut World, notice: Notice| {
            if meant {
                let refused = InteractionEvent::Refused {
                    character: e,
                    item,
                    notice,
                };
                emit(world, refused);
            }
        };
        if reach::drags_somebody_too_big(world, e, item, k) {
            complain(world, Notice::plain("ItemMsgPutCharacterFail"));
        }
        let (has, notice) = reach::has_required_items(world, e, item, k);
        if !has {
            if let Some(n) = notice {
                complain(world, n);
            }
            continue;
        }
        // 3.5 Pick, else select (short-circuit: select only when the pick
        // was not tried or failed).
        let ok = (c.can_be_picked && pick_hit && pick(world, e, item, k))
            || (c.can_be_selected && select_hit && select(world, e, item, k));
        if ok {
            interacted = true;
            required_skill = missing_skill.or(required_skill);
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
    // 8. What the character does not know well enough.
    if let Some((skill, level)) = required_skill.filter(|_| unskilled) {
        emit(
            world,
            InteractionEvent::InsufficientSkills {
                character: e,
                skill,
                level,
            },
        );
    }
    // 9. A contained item leaves its container.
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

/// What the skill levels of a component are multiplied by
/// (`repair.md` §6, `fabricators.md` §3.8).
fn skill_multiplier(world: &World, item: Entity, k: usize, role: ComponentRole) -> f32 {
    use crate::sim::fabricators::FabricatorState;
    if role == ComponentRole::Repairable {
        let units = world.get::<crate::sim::repair::ItemRepair>(item);
        return units
            .and_then(|r| r.units.iter().find(|u| u.def.component == k))
            .map_or(1.0, |u| u.def.skill_requirement_multiplier);
    }
    world
        .get::<FabricatorState>(item)
        .filter(|f| f.component == k)
        .map_or(1.0, |f| f.skill_multiplier)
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
        ComponentRole::Generic => {
            mod_components::asked(world, item, k, Moment::Pick(e)).unwrap_or(false)
        }
        ComponentRole::Ladder | ComponentRole::ConnectionPanel | ComponentRole::Repairable => false,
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
        // `wiring.md` §3.6, §4: refused for a loose dynamic body outside a
        // circuit box; the character becomes the panel's user.
        ComponentRole::ConnectionPanel => crate::sim::wiring::select_panel(world, e, item),
        ComponentRole::Generic if mod_components::stand(world, item, k).is_some() => {
            mod_components::asked(world, item, k, Moment::Select(e)) == Some(true)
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
    crate::sim::talents::raise(
        world,
        e,
        Trigger::OnOpenItemContainer,
        &mut AbilityObject::item(item),
    );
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
pub(crate) fn connected_controllers(world: &World, item: Entity) -> Vec<(Entity, usize)> {
    let Some(net) = world.get_resource::<PowerNet>() else {
        return Vec::new();
    };
    let Some(id) = world.get::<GameId>(item).map(|g| g.0) else {
        return Vec::new();
    };
    let Some(start) = net.item_index(id) else {
        return Vec::new();
    };
    let mut seen = HashSet::from_iter([start]);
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
    // A tool in the hand is no permission.
    if !reach::has_access(world, e, item, c) {
        return false;
    }
    if c.integrated_buttons {
        return true;
    }
    let controllers = connected_controllers(world, item);
    controllers.is_empty()
        || controllers.iter().any(|&(ce, ck)| {
            let part = world
                .get::<ItemInteract>(ce)
                .and_then(|i| i.components.get(ck));
            part.is_some_and(|part| reach::has_access(world, e, ce, part))
        })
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
        let character = user;
        emit(world, InteractionEvent::DoorFailed { item, character });
        return false;
    }
    if toggle_when_clicked {
        d.cooldown_timer = d.toggle_cooldown;
    }
    // Welded or jammed (`doors.md` §6.3).
    if d.is_stuck || d.jammed {
        d.cooldown_timer = 1.0;
        let character = user;
        emit(world, InteractionEvent::DoorFailed { item, character });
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
        if forced
            && crate::sim::net::actions::tells(world)
            && let Some(door) = world.get::<GameId>(item).map(|g| g.0)
        {
            let news = crate::sim::net::NetAction::DoorForced { item: door };
            crate::sim::net::actions::note(world, news);
        }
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
    } else {
        // Holding a crowbar is no permission to use the buttons.
        let refused = InteractionEvent::Refused {
            character: e,
            item,
            notice: Notice {
                text: "AccessDenied".to_owned(),
                tone: Tone::Styled,
            },
        };
        emit(world, refused);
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
        if let Some(item) = item {
            let mut about = AbilityObject::item(item);
            crate::sim::talents::raise(world, e, Trigger::OnItemSelected, &mut about);
        }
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
        drag::clear(world, e);
        return;
    }
    if ragdolled || stunned {
        let attached = attached_to_controller(world, e);
        if !attached || (ragdolled && ragdoll_input) {
            set_selected(world, e, None);
        }
        set_secondary(world, e, None);
        drag::clear(world, e);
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
