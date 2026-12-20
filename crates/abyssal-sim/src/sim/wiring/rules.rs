// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The wire item's rules: connecting an end (with node placement and
//! drop-on-connect), removing a wire from an item, clearing it, fixing the
//! node order.
//! Rules: `docs/specs/wiring.md` §7.2, §7.3, §7.6, §7.7, §8.

use bevy_ecs::prelude::World;

use super::{PanelState, ReleaseGuard, WireState, connection_item, entity, nodes};
use crate::EntityId;
use crate::sim::inventory::{Inventories, Owner, with_world_inventories};
use crate::sim::power::{ConnId, PowerNet};
use crate::sim::{EntityOrder, LocalRect, SubIndex};

/// Sub-local centre and submarine of an item.
pub(crate) fn item_position(world: &World, id: EntityId) -> Option<([f32; 2], Option<usize>)> {
    let e = entity(world, id)?;
    let rect = world.get::<LocalRect>(e)?.0;
    Some((rect.center(), world.get::<SubIndex>(e).map(|s| s.0)))
}

fn ends(world: &World, wire: EntityId) -> [Option<ConnId>; 2] {
    world
        .resource::<PowerNet>()
        .wire_ends(wire)
        .unwrap_or([None; 2])
}

fn end_item(world: &World, c: Option<ConnId>) -> Option<EntityId> {
    c.and_then(|c| connection_item(world, c)).map(|(i, _)| i)
}

/// Removes `wire` from the hanging list of `item`'s panel.
fn unhang(world: &mut World, item: EntityId, wire: EntityId) {
    if let Some(e) = entity(world, item)
        && let Some(mut p) = world.get_mut::<PanelState>(e)
    {
        p.hanging.retain(|&w| w != wire);
    }
}

/// Removes `wire` from every panel's hanging list.
pub(crate) fn unhang_everywhere(world: &mut World, wire: EntityId) {
    let items = world.resource::<EntityOrder>().items.clone();
    for e in items {
        if let Some(p) = world.get::<PanelState>(e)
            && p.hanging.contains(&wire)
            && let Some(mut p) = world.get_mut::<PanelState>(e)
        {
            p.hanging.retain(|&w| w != wire);
        }
    }
}

/// The inventory holding an item and its owner.
fn parent(world: &World, item: EntityId) -> Option<(crate::sim::inventory::InvId, Owner)> {
    let store = world.get_resource::<Inventories>()?;
    let inv = store.parent(item)?;
    Some((inv, store.get(inv)?.owner))
}

/// The wire is in a character's inventory.
pub(crate) fn in_character_inventory(world: &World, wire: EntityId) -> Option<EntityId> {
    let store = world.get_resource::<Inventories>()?;
    let inv = store.owning_character_inventory(wire)?;
    store.get(inv)?.owner_character()
}

/// *Try connect* (§7.2): the first free end. Returns whether an end took
/// the connection (the outside-hull undo quirk of §7.3 still reports
/// success).
pub fn try_connect(world: &mut World, wire: EntityId, conn: ConnId, place_node: bool) -> bool {
    let e = ends(world, wire);
    let end = if e[0].is_none() {
        0
    } else if e[1].is_none() {
        1
    } else {
        return false;
    };
    connect(world, wire, end, conn, place_node)
}

/// *Connect at end i* (§7.2).
pub fn connect(
    world: &mut World,
    wire: EntityId,
    end: usize,
    conn: ConnId,
    place_node: bool,
) -> bool {
    let current = ends(world, wire);
    if end > 1 || current.contains(&Some(conn)) || current[end].is_some() {
        return false;
    }
    let Some((item, index)) = connection_item(world, conn) else {
        return false;
    };
    let other = current[1 - end];
    let same_item = end_item(world, other) == Some(item);
    let place_node = place_node && !same_item;
    if world
        .resource_mut::<PowerNet>()
        .connect_wire(wire, end, item, index)
        .is_err()
    {
        return false;
    }
    unhang(world, item, wire);
    fix_ends(world, wire);
    if place_node {
        place_node_at(world, wire, item, other);
    }
    let now = ends(world, wire);
    let both = now[0].is_some() && now[1].is_some();
    let Some(we) = entity(world, wire) else {
        return true;
    };
    let drop = world
        .get::<WireState>(we)
        .is_some_and(|w| w.drop_on_connect);
    if drop && both {
        leave_inventory(world, wire);
        if let Some(mut w) = world.get_mut::<WireState>(we) {
            w.active = false;
            nodes::clean(&mut w.nodes);
        }
    }
    let held = in_character_inventory(world, wire).is_some();
    if let Some(mut w) = world.get_mut::<WireState>(we) {
        w.active = held && now.iter().filter(|e| e.is_some()).count() == 1;
    }
    true
}

/// The wire leaves its inventory without clearing itself; its body stays
/// disabled (§7.2 step 7).
fn leave_inventory(world: &mut World, wire: EntityId) {
    let Some((inv, _)) = parent(world, wire) else {
        return;
    };
    world.resource_mut::<ReleaseGuard>().0.push(wire);
    with_world_inventories(world, |s, f| s.remove(f, wire, inv));
    world
        .resource_mut::<ReleaseGuard>()
        .0
        .retain(|&w| w != wire);
}

/// Places the node at a connected item (§7.3). `other` is the other end.
fn place_node_at(world: &mut World, wire: EntityId, item: EntityId, other: Option<ConnId>) {
    let Some((pos, _)) = item_position(world, item) else {
        return;
    };
    // Items always belong to a submarine here, so the outside-hull branch
    // (attach to a wall or undo) does not arise; node = rounded position.
    let node = nodes::round_point(pos);
    let other_pos = end_item(world, other)
        .and_then(|o| item_position(world, o))
        .map(|(p, _)| p);
    let Some(we) = entity(world, wire) else {
        return;
    };
    let Some(mut w) = world.get_mut::<WireState>(we) else {
        return;
    };
    match nodes::node_side(&w.nodes, node, other_pos) {
        Some(true) => w.nodes.push(node),
        Some(false) => w.nodes.insert(0, node),
        None => {}
    }
}

/// *Fix ends* (§7.6): reverses the nodes when the first node is farther
/// from end 0's item than from end 1's.
pub fn fix_ends(world: &mut World, wire: EntityId) {
    let e = ends(world, wire);
    let mut a = end_item(world, e[0]);
    let mut b = end_item(world, e[1]);
    if a.is_some() != b.is_some() {
        // The other end: the first item listing the wire as hanging.
        let hanging = world
            .resource::<EntityOrder>()
            .items
            .iter()
            .find(|&&x| {
                world
                    .get::<PanelState>(x)
                    .is_some_and(|p| p.hanging.contains(&wire))
            })
            .and_then(|&x| world.get::<crate::sim::GameId>(x).map(|g| g.0));
        if a.is_none() {
            a = hanging;
        } else {
            b = hanging;
        }
    }
    let (Some(a), Some(b)) = (a, b) else {
        return;
    };
    let (Some((pa, _)), Some((pb, _))) = (item_position(world, a), item_position(world, b)) else {
        return;
    };
    let Some(we) = entity(world, wire) else {
        return;
    };
    if let Some(mut w) = world.get_mut::<WireState>(we)
        && let Some(&first) = w.nodes.first()
        && nodes::dist2(first, pa) > nodes::dist2(first, pb)
    {
        w.nodes.reverse();
    }
}

/// *Remove from item* (§7.6): every end on `item` becomes empty.
pub fn remove_from_item(world: &mut World, wire: EntityId, item: EntityId) {
    let e = ends(world, wire);
    for (end, c) in e.iter().enumerate() {
        if end_item(world, *c) == Some(item) {
            let _ = world.resource_mut::<PowerNet>().disconnect_wire(wire, end);
        }
    }
}

/// Clearing a wire (§7.7): nodes gone, off every hanging list, both ends
/// empty.
pub fn clear(world: &mut World, wire: EntityId) {
    if let Some(we) = entity(world, wire)
        && let Some(mut w) = world.get_mut::<WireState>(we)
    {
        w.nodes.clear();
        w.next_node = None;
    }
    unhang_everywhere(world, wire);
    for end in 0..2 {
        let _ = world.resource_mut::<PowerNet>().disconnect_wire(wire, end);
    }
}

/// Number of connected ends.
pub(crate) fn connected_ends(world: &World, wire: EntityId) -> usize {
    ends(world, wire).iter().filter(|e| e.is_some()).count()
}

/// The connected ends.
pub(crate) fn wire_ends(world: &World, wire: EntityId) -> [Option<ConnId>; 2] {
    ends(world, wire)
}

/// The item at an end.
pub(crate) fn end_item_of(world: &World, c: Option<ConnId>) -> Option<EntityId> {
    end_item(world, c)
}
