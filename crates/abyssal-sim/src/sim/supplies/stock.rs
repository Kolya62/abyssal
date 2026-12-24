// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The goods of an outpost as items in its cabinets: which there are, how
//! well each is put away, and moving them. The Home & Harbor DLC keeps them
//! in step with what the outpost has.
//!
//! Rules: `docs/specs/home-harbor/02-resources.md` §15.

use bevy_ecs::prelude::{Entity, World};

use super::transfer::{home, put};
use super::{SuitableSpawn, SupplyLibrary, gid};
use crate::EntityId;
use crate::sim::ai::items::{has_tag, root_of};
use crate::sim::characters::Character;
use crate::sim::components::ItemCondition;
use crate::sim::gardening::Planter;
use crate::sim::interaction::ItemInteract;
use crate::sim::inventory::Inventories;
use crate::sim::{EntityIndex, EntityOrder, ItemRef, Simulation, SubIndex};

/// An item that counts as goods.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StockItem {
    /// Game id.
    pub id: EntityId,
    /// Prefab index.
    pub prefab: usize,
    /// Its condition, 0–1.
    pub condition: f32,
    /// The prefab of the item it is in.
    pub container: Option<usize>,
    /// How soon it is taken away when there is too much: 5 lying loose, 4 in
    /// a container that is not meant for it, 3 and 2 in one of second and
    /// first choice, 0 where nobody should take things from.
    pub rank: u8,
}

/// How much a container is meant for an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    First,
    Second,
    Not,
}

fn percent(world: &World, item: Entity) -> f32 {
    world.get::<ItemCondition>(item).map_or(100.0, |c| {
        if c.max > 0.0 {
            c.value / c.max * 100.0
        } else {
            100.0
        }
    })
}

fn fit(world: &World, item: Entity, container: Entity) -> Fit {
    let library = world.resource::<SupplyLibrary>();
    let prefab = |e: Entity| library.prefabs.get(world.get::<ItemRef>(e)?.prefab);
    let (Some(own), Some(target)) = (prefab(item), prefab(container)) else {
        return Fit::Not;
    };
    if own.preferred.is_empty() {
        return Fit::First;
    }
    let percent = percent(world, item);
    let tags = crate::sim::info::idcard::tags(world, container);
    let mut suits = own
        .preferred
        .iter()
        .filter(|p| p.condition_in_range(percent));
    if suits
        .clone()
        .any(|p| p.primary_matches(&target.identifier, &tags))
    {
        Fit::First
    } else if suits.any(|p| p.secondary_matches(&target.identifier, &tags)) {
        Fit::Second
    } else {
        Fit::Not
    }
}

impl Simulation {
    /// The goods in the submarines `parts` of an outpost, in item list
    /// order: no fixed or wired things, nothing planted, nothing somebody
    /// carries.
    pub fn stock_items(&self, parts: &[usize]) -> Vec<StockItem> {
        let world = self.world();
        let store = world.resource::<Inventories>();
        let index = world.resource::<EntityIndex>();
        let mut out = Vec::new();
        for &e in &world.resource::<EntityOrder>().items {
            let here = world.get::<SubIndex>(e);
            let (Some(id), Some(prefab)) = (gid(world, e), world.get::<ItemRef>(e)) else {
                continue;
            };
            let fixed = world
                .get::<ItemInteract>(e)
                .is_some_and(|i| i.hidden || i.non_interactable || i.attached);
            if !here.is_some_and(|s| parts.contains(&s.0))
                || fixed
                || self.wire_end_items(id).iter().any(Option::is_some)
                || world.get::<Character>(root_of(world, e)).is_some()
            {
                continue;
            }
            let inventory = store.parent(id).and_then(|p| store.get(p));
            let container = inventory
                .and_then(|i| i.owner_item())
                .and_then(|c| index.get(c));
            if container.is_some_and(|c| world.get::<Planter>(c).is_some()) {
                continue;
            }
            let kept = |c| {
                has_tag(world, c, "donttakeitems")
                    || has_tag(world, c, "donttakeitemsunlessemergency")
            };
            let rank = match container {
                None => 5,
                Some(c) if kept(c) => 0,
                Some(c) => match fit(world, e, c) {
                    Fit::Not => 4,
                    Fit::Second => 3,
                    Fit::First => 2,
                },
            };
            out.push(StockItem {
                id,
                prefab: prefab.prefab,
                condition: percent(world, e) / 100.0,
                container: container.and_then(|c| Some(world.get::<ItemRef>(c)?.prefab)),
                rank,
            });
        }
        out
    }

    /// Takes goods away. What is in them goes where they were, else where it
    /// belongs, else it falls out.
    pub fn take_stock_item(&mut self, item: EntityId, parts: &[usize]) {
        let store = self.world().resource::<Inventories>();
        let place = store.parent(item);
        let inside: Vec<EntityId> = store
            .owned_by(item)
            .iter()
            .filter_map(|i| store.get(*i))
            .flat_map(|i| i.all_items())
            .collect();
        self.remove_item(item);
        let world = self.world_mut();
        for c in inside {
            if place.is_some_and(|p| put(world, c, p)) {
                continue;
            }
            if let Some(p) = home(world, c, parts) {
                put(world, c, p);
            }
        }
    }

    /// Puts new goods into the cabinets of the outpost `sub`: where they
    /// belong, else into lockers, else into crates in the cargo room.
    pub fn add_stock(&mut self, sub: usize, identifier: &str, amount: i32) -> Vec<EntityId> {
        let request = SuitableSpawn {
            identifier: identifier.to_owned(),
            amount,
            sub,
            priority_tag: None,
            fallback_tag: Some("locker".to_owned()),
            spawn_in_crates: true,
        };
        let (mut out, left) = self.spawn_in_suitable_containers(&request);
        if left > 0 {
            let delivered = self.deliver_cargo(sub, &[(identifier.to_owned(), left)]);
            for &id in &delivered.created {
                // Nobody waits for these.
                super::cargo::unmark(self.world_mut(), id);
            }
            out.extend(delivered.bought.iter().map(|(_, id)| *id));
        }
        out
    }

    /// The most condition an item can have.
    pub fn item_max_condition(&self, item: EntityId) -> Option<f32> {
        let e = self.world().resource::<EntityIndex>().get(item)?;
        self.world().get::<ItemCondition>(e).map(|c| c.max)
    }

    /// Whether an item is in no container and on nobody.
    pub fn is_loose(&self, item: EntityId) -> bool {
        self.world()
            .resource::<Inventories>()
            .parent(item)
            .is_none()
    }

    /// Puts goods into one of `others` that is meant for them (a tank into
    /// a suit).
    pub fn nest_stock_item(&mut self, item: EntityId, others: &[EntityId]) -> bool {
        others.iter().any(|&c| {
            if c == item {
                return false;
            }
            let world = self.world();
            let index = world.resource::<EntityIndex>();
            let first = index
                .get(item)
                .zip(index.get(c))
                .is_some_and(|(i, c)| fit(world, i, c) == Fit::First);
            first && self.put_into(c, item)
        })
    }

    /// Whether a container has nothing in it; false for other items.
    pub fn is_empty_container(&self, item: EntityId) -> bool {
        let store = self.world().resource::<Inventories>();
        let first = store.owned_by(item).first().and_then(|i| store.get(*i));
        first.is_some_and(|i| i.all_items().is_empty())
    }
}
