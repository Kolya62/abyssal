// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What there is in the simulation, for a server that looks for changes to tell its clients.
//!
//! Rules: `docs/specs/net-client-simulation.md` §1.

use bevy_ecs::prelude::Entity;

use crate::EntityId;
use crate::sim::inventory::Inventories;
use crate::sim::walls::WallState;
use crate::sim::{EntityOrder, GameId, ItemCondition, ItemRef, Simulation};

/// An item at a glance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetItemGlance {
    /// The item.
    pub id: EntityId,
    /// What it is in the world: an id goes to the next new item as soon as it is free.
    pub entity: Entity,
    /// Its index among the item prefabs.
    pub prefab: usize,
    /// Its condition.
    pub condition: f32,
    /// The most it can have.
    pub max_condition: f32,
}

impl Simulation {
    /// All items, in the order they were made.
    pub fn net_items(&self) -> impl Iterator<Item = NetItemGlance> + '_ {
        let world = self.world();
        let order = &world.resource::<EntityOrder>().items;
        order.iter().filter_map(move |&e| {
            let condition = world.get::<ItemCondition>(e);
            Some(NetItemGlance {
                id: world.get::<GameId>(e)?.0,
                entity: e,
                prefab: world.get::<ItemRef>(e)?.prefab,
                condition: condition.map_or(0.0, |c| c.value),
                max_condition: condition.map_or(0.0, |c| c.max),
            })
        })
    }

    /// The condition of an item.
    #[must_use]
    pub fn net_item_condition(&self, id: EntityId) -> Option<f32> {
        let world = self.world();
        let e = world.resource::<crate::sim::EntityIndex>().get(id)?;
        world.get::<ItemCondition>(e).map(|c| c.value)
    }

    /// All walls that can be damaged.
    pub fn net_walls(&self) -> impl Iterator<Item = &WallState> + '_ {
        let world = self.world();
        let order = &world.resource::<EntityOrder>().structures;
        order.iter().filter_map(move |&e| world.get::<WallState>(e))
    }

    /// The contents of every inventory that belongs to somebody or something: the owner, the
    /// component (0 for a character) and the slots.
    pub fn net_contents(&self) -> Vec<(EntityId, usize, &[Vec<EntityId>])> {
        let Some(store) = self.world().get_resource::<Inventories>() else {
            return Vec::new();
        };
        store
            .iter()
            .filter_map(|(id, inventory)| {
                let (owner, component) = self.net_inventory_owner(id)?;
                (owner.0 != 0).then_some((owner, component, inventory.slots.as_slice()))
            })
            .collect()
    }
}
