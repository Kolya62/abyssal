// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The per-tick part of wiring: panel users (§4), held wires (the next
//! node, the length limit, §7.4) and placing or removing nodes with the
//! use inputs (§7.5).
//! Rules: `docs/specs/wiring.md` §4, §7.4, §7.5.

use bevy_ecs::prelude::{Entity, World};

use super::rules::{self, connected_ends};
use super::{PanelState, WireState, WiringEvent, WiringEvents, entity, limits, nodes};
use crate::EntityId;
use crate::sim::characters::{Character, Ragdoll, SIM_TO_DISPLAY};
use crate::sim::having::having;
use crate::sim::inventory::Inventories;
use crate::sim::net::{NetAction, actions};
use crate::sim::{EntityOrder, GameId, Physics, SubFrames};

const DT: f32 = crate::sim::clock::STEP as f32;

/// Sub-local position of a character (its collider) and its submarine.
pub(crate) fn character_local(world: &World, e: Entity) -> Option<([f32; 2], usize)> {
    let rd = world.get::<Ragdoll>(e)?;
    let physics = world.get_resource::<Physics>()?;
    let p = rd.collider_pose(physics.0.solver())?;
    let sub = rd.sub?;
    // Bodies of a submarine live around its hidden position.
    let hidden = world
        .get_resource::<SubFrames>()
        .and_then(|f| f.hidden.get(sub).copied())
        .unwrap_or([0.0; 2]);
    Some((
        [
            p.position.x * SIM_TO_DISPLAY - hidden[0],
            p.position.y * SIM_TO_DISPLAY - hidden[1],
        ],
        sub,
    ))
}

fn sub_origin(world: &World, sub: usize) -> [f32; 2] {
    world
        .get_resource::<SubFrames>()
        .and_then(|f| f.world.get(sub).copied())
        .unwrap_or([0.0; 2])
}

/// The tick update.
pub(crate) fn update(world: &mut World) {
    update_panels(world);
    update_wires(world);
}

fn update_panels(world: &mut World) {
    let panels: Vec<Entity> = {
        let order = world.resource::<EntityOrder>();
        having::<PanelState>(world, &order.items).collect()
    };
    for e in panels {
        let Some((user, component)) = world
            .get::<PanelState>(e)
            .and_then(|p| p.user.map(|u| (u, p.component)))
        else {
            continue;
        };
        if !super::panel::user_valid(world, user, e, component)
            && let Some(mut p) = world.get_mut::<PanelState>(e)
        {
            p.user = None;
            tracing::debug!("connection panel closed: the user no longer qualifies");
        }
    }
}

fn update_wires(world: &mut World) {
    let wires: Vec<Entity> = {
        let order = world.resource::<EntityOrder>();
        having::<WireState>(world, &order.items).collect()
    };
    for e in wires {
        let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
            continue;
        };
        let Some(w) = world.get::<WireState>(e) else {
            continue;
        };
        if w.nodes.is_empty() && !w.active {
            continue;
        }
        let user = rules::in_character_inventory(world, id).and_then(|c| entity(world, c));
        // Nearly every wire: laid, in nobody's hands.
        let Some(user) = user else {
            if let Some(mut w) = world.get_mut::<WireState>(e) {
                w.edit_delay -= DT;
                w.next_node = None;
            }
            continue;
        };
        let has_selection = world
            .get::<crate::sim::interaction::Interactor>(user)
            .is_some_and(|s| s.selected.is_some());
        if let Some(mut w) = world.get_mut::<WireState>(e) {
            if has_selection {
                w.edit_delay = limits::SELECTED_EDIT_DELAY;
            } else {
                w.edit_delay -= DT;
            }
            w.no_auto_lock = true;
        }
        held_update(world, e, id, user);
    }
}

/// Next node and length limit of a held wire (§7.4).
fn held_update(world: &mut World, e: Entity, wire: EntityId, user: Entity) {
    let Some((pos, sub)) = character_local(world, user) else {
        return;
    };
    let in_hull = world
        .get::<Character>(user)
        .is_some_and(|c| c.hull.is_some());
    let cursor = world
        .get::<Character>(user)
        .and_then(|c| c.cursor)
        .map(|c| {
            let o = sub_origin(world, sub);
            [c[0] - o[0], c[1] - o[1]]
        });
    let attach = match cursor {
        Some(c) => {
            let d = [c[0] - pos[0], c[1] - pos[1]];
            let len = d[0].hypot(d[1]);
            let k = if len > limits::ATTACH_DISTANCE {
                limits::ATTACH_DISTANCE / len
            } else {
                1.0
            };
            nodes::round_point([pos[0] + d[0] * k, pos[1] + d[1] * k])
        }
        None => nodes::round_point(pos),
    };
    // Outside every hull a node needs a wall at the item (not modelled:
    // structures are not looked up here), so nothing can be placed.
    let next = in_hull.then_some(attach);
    let (length, last, max) = {
        let Some(mut w) = world.get_mut::<WireState>(e) else {
            return;
        };
        w.next_node = next;
        w.next_sub = Some(sub);
        let Some(&last) = w.nodes.last() else {
            return;
        };
        (w.length() + nodes::dist(last, pos), last, w.max_length)
    };
    if length <= max {
        return;
    }
    // Pull the user back towards the last node.
    let dir = {
        let d = [last[0] - pos[0], last[1] - pos[1]];
        let l = d[0].hypot(d[1]);
        if l > 0.0 {
            [d[0] / l, d[1] / l]
        } else {
            [0.0; 2]
        }
    };
    pull_back(world, user, dir);
    if length > max * limits::SNAP_FACTOR && !crate::sim::net::is_client(world) {
        rules::clear(world, wire);
        world
            .resource_mut::<WiringEvents>()
            .0
            .push(WiringEvent::Snapped { wire });
    }
}

/// The pull-back force of §7.4 on the user's collider: mass × 50 along
/// `dir` (vertical part removed out of water), capped at half the maximum
/// body velocity.
fn pull_back(world: &mut World, user: Entity, dir: [f32; 2]) {
    let Some(rd) = world.get::<Ragdoll>(user) else {
        return;
    };
    let in_water = rd.in_water;
    let mass: f32 = rd.limbs.iter().map(|l| l.mass).sum();
    let Some(body) = rd.collider().map(|c| c.body) else {
        return;
    };
    let dir = if in_water { dir } else { [dir[0], 0.0] };
    let mut f = [
        dir[0] * mass * limits::PULL_FORCE,
        dir[1] * mass * limits::PULL_FORCE,
    ];
    let cap = crate::sim::weapons::MAX_VELOCITY / 2.0;
    let len = f[0].hypot(f[1]);
    if len > cap {
        f = [f[0] / len * cap, f[1] / len * cap];
    }
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let _ = physics
            .0
            .solver_mut()
            .apply_force_at_origin(body, abyssal_physics::Vec2::new(f[0], f[1]));
    }
}

/// Use with a held wire (§7.5): places the next node. Returns whether the
/// guards passed.
pub(crate) fn use_wire(world: &mut World, character: Entity, item: Entity) -> bool {
    if world
        .get::<crate::sim::interaction::Interactor>(character)
        .is_some_and(|s| s.selected.is_some())
    {
        return false;
    }
    // Clients place the nodes and tell the server.
    if actions::tells(world) {
        return false;
    }
    let Some(mut w) = world.get_mut::<WireState>(item) else {
        return false;
    };
    let before = w.nodes.len();
    if let Some(next) = w.next_node
        && w.edit_delay <= 0.0
        && let Some(&last) = w.nodes.last()
        && nodes::dist(next, last) > limits::MIN_NODE_DISTANCE
    {
        if w.nodes.len() >= limits::MAX_NODES {
            w.nodes.pop();
        }
        w.nodes.push(next);
        nodes::clean(&mut w.nodes);
        w.next_node = None;
    }
    w.edit_delay = limits::EDIT_DELAY;
    let changed = w.nodes.len() != before;
    nodes_changed(world, item, changed);
    true
}

/// A client tells the server of the nodes its player placed or took off.
fn nodes_changed(world: &mut World, item: Entity, changed: bool) {
    let id = world.get::<GameId>(item).map(|g| g.0);
    if let Some(item) = id.filter(|_| changed && actions::asks(world)) {
        actions::note(world, NetAction::WireNodes { item });
    }
}

/// Secondary use with a held wire (§7.5): removes the last node.
pub(crate) fn secondary_use_wire(world: &mut World, item: Entity) -> bool {
    if actions::tells(world) {
        return false;
    }
    let Some(mut w) = world.get_mut::<WireState>(item) else {
        return false;
    };
    let changed = w.nodes.len() >= 2 && w.edit_delay <= 0.0;
    if changed {
        w.nodes.pop();
    }
    w.edit_delay = limits::EDIT_DELAY;
    nodes_changed(world, item, changed);
    true
}

/// Wires held by a character with exactly one end connected are active.
pub(crate) fn refresh_active(world: &mut World, wire: EntityId) {
    let held = rules::in_character_inventory(world, wire).is_some();
    let one = connected_ends(world, wire) == 1;
    if let Some(e) = entity(world, wire)
        && let Some(mut w) = world.get_mut::<WireState>(e)
    {
        w.active = held && one;
    }
}

/// The character holding the wire, if any.
pub(crate) fn wire_holder(world: &World, wire: EntityId) -> Option<EntityId> {
    world
        .get_resource::<Inventories>()?
        .owning_character_inventory(wire)
        .and_then(|i| world.resource::<Inventories>().get(i))
        .and_then(|i| i.owner_character())
}
