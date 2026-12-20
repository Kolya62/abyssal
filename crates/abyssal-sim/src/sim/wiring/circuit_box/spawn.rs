// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Creating and removing the items a circuit box places at runtime
//! (components and internal wires): besides the generic item creation they
//! join the power net (connections), get their item parts (signal
//! components) and their wiring state.
//! Rules: `docs/specs/circuit-box.md` §5.1, §5.2, §6.1 step 7, §6.3.

use bevy_ecs::prelude::{Entity, World};

use crate::sim::inventory::{InvId, PutOptions, with_world_inventories};
use crate::sim::power::PowerNet;
use crate::sim::signals::SignalBus;
use crate::sim::weapons::spawn::{create_item, remove_item};
use crate::sim::wiring::{WiringLibrary, panel_state, rules, wire_state};
use crate::sim::{GameId, LocalRect, SubIndex};
use crate::{EntityId, MapEntity};

/// Creates an item of a wiring prefab (wire or component) in submarine
/// `sub` at `position` (world), with everything a loaded one has, and puts
/// it into `inv` when given. `None` when the prefab is unknown, no id is
/// free or the inventory refuses it (the item is removed again).
pub(crate) fn spawn_wired(
    world: &mut World,
    prefab_index: usize,
    sub: Option<usize>,
    position: [f32; 2],
    inv: Option<InvId>,
) -> Option<(Entity, EntityId)> {
    let e = create_item(world, prefab_index, sub, position)?;
    let id = world.get::<GameId>(e)?.0;
    if let Some(inv) = inv {
        let placed = with_world_inventories(world, |s, f| {
            s.put_auto(f, id, inv, None, None, PutOptions::default())
        })
        .unwrap_or(false);
        if !placed {
            despawn_wired(world, id);
            return None;
        }
    }
    Some((e, id))
}

/// Gives an item created after loading what a loaded one has for wiring
/// and signals (`create_item` hook): its connections join the power net,
/// its item parts and signal components are built, and it gets its wire
/// and panel state. Items of prefabs without a wire or panel are left
/// alone.
pub(crate) fn register_created(world: &mut World, e: Entity, prefab_index: usize) {
    let Some(prefab) = world
        .get_resource::<WiringLibrary>()
        .and_then(|l| l.prefabs.get(&prefab_index).cloned())
    else {
        return;
    };
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    let record = crate::submarine::default_item_record(prefab_index, &prefab);
    let rect = world.get::<LocalRect>(e).map(|r| r.0).unwrap_or_default();
    let map_entity = MapEntity {
        id,
        rect,
        layer: String::new(),
        hidden_in_game: false,
        disabled: false,
        sprite_depth: None,
        scale: prefab.scale,
        links: Vec::new(),
        kind: crate::EntityKind::Item(Box::new(record.clone())),
    };
    let sub_index = world.get::<SubIndex>(e).map_or(0, |s| s.0);
    let mut links = Vec::new();
    let added = world.resource_mut::<PowerNet>().push_item(
        sub_index,
        &map_entity,
        &record,
        &prefab,
        e,
        &mut links,
    );
    if added.is_some() {
        let hull_rects = crate::sim::signals::logic::hull_rects(world);
        let mut wifi = Vec::new();
        crate::sim::items::build_item(
            world,
            &hull_rects,
            sub_index,
            &map_entity,
            &record,
            &prefab,
            e,
            &mut wifi,
        );
        if let Some(mut bus) = world.get_resource_mut::<SignalBus>() {
            bus.wifi.extend(wifi);
        }
    }
    if let Some(w) = wire_state(prefab_index, &prefab, &[], Vec::new(), prefab.sprite_color) {
        world.resource_mut::<PowerNet>().register_wire(id);
        world.entity_mut(e).insert(w);
    }
    if let Some(p) = panel_state(&prefab, &[], Vec::new(), record.connections.len()) {
        world.entity_mut(e).insert(p);
    }
}

/// Removes an item created by [`spawn_wired`] (or any wired item): its
/// wires leave it first, then the item is removed from the game.
pub(crate) fn despawn_wired(world: &mut World, id: EntityId) {
    if world.resource::<PowerNet>().is_wire(id) {
        rules::clear(world, id);
    }
    world.resource_mut::<PowerNet>().detach_item(id);
    if let Some(e) = crate::sim::wiring::entity(world, id) {
        remove_item(world, e);
    }
}
