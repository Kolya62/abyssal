// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Orders that come from a save: what each crew member was told to do, and
//! what the whole crew was told to leave alone or take apart. The orders
//! wait until the order prefabs are known.
//!
//! Rules: `docs/specs/crew-and-orders.md` §10.1; `docs/specs/save-format.md`
//! §5.9.6.

use bevy_ecs::prelude::{Resource, World};

use super::orders::add_active;
use super::{CrewState, Order, OrderTarget};
use crate::sim::Simulation;
use crate::sim::{EntityIndex, LocalRect, SubFrames, SubIndex};
use crate::{EntityId, EntityKind};

/// What a saved order points at in this round.
#[derive(Debug, Clone, PartialEq)]
pub enum SavedTarget {
    /// This, or nothing at all.
    Known(OrderTarget),
    /// Something in a submarine that is not here: an order that can do
    /// without a target is given without one.
    Elsewhere,
    /// Something that no longer exists: the order is forgotten.
    Gone,
}

/// An order read from a save.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedOrder {
    /// Order prefab identifier.
    pub identifier: String,
    /// Option (empty = none).
    pub option: String,
    /// Manual priority.
    pub priority: i32,
    /// Who gave it.
    pub giver: Option<EntityId>,
    /// Target.
    pub target: SavedTarget,
    /// It needs a place or a wall section; without one it is forgotten.
    pub needs_place: bool,
}

/// Saved orders the crew does not have yet.
#[derive(Resource, Debug, Default)]
struct Waiting(Vec<(EntityId, Vec<SavedOrder>)>);

/// The marks of the loaded items and walls.
pub(crate) fn load_marks(world: &mut World, records: &crate::World) {
    world.insert_resource(Waiting::default());
    let mut crew = world.resource_mut::<CrewState>();
    for e in records.submarines.iter().flat_map(|s| &s.entities) {
        match &e.kind {
            EntityKind::Item(i) => {
                if i.ignored {
                    crew.ignored.push(OrderTarget::Entity(e.id));
                }
                if i.to_deconstruct {
                    crew.deconstruct.push(e.id);
                }
            }
            EntityKind::Structure(s) => {
                let sections = s.ignored_sections.iter();
                let targets = sections.map(|&section| OrderTarget::WallSection {
                    wall: e.id,
                    section,
                });
                crew.ignored.extend(targets);
            }
            _ => {}
        }
    }
}

impl Simulation {
    /// Marks an item that comes from a save.
    pub(crate) fn mark_item(&mut self, id: EntityId, ignored: bool, deconstruct: bool) {
        let mut crew = self.world_mut().resource_mut::<CrewState>();
        if ignored {
            crew.ignored.push(OrderTarget::Entity(id));
        }
        if deconstruct {
            crew.deconstruct.push(id);
        }
    }

    /// The crew was ordered to leave this item alone, to take it apart.
    pub fn item_marks(&self, id: EntityId) -> (bool, bool) {
        let crew = self.world().resource::<CrewState>();
        (
            crew.ignored.contains(&OrderTarget::Entity(id)),
            crew.deconstruct.contains(&id),
        )
    }

    /// Gives a character the orders it had when the game was saved, as soon
    /// as the order prefabs are known.
    pub fn restore_orders(&mut self, character: EntityId, orders: Vec<SavedOrder>) {
        if orders.is_empty() {
            return;
        }
        self.world_mut()
            .resource_mut::<Waiting>()
            .0
            .push((character, orders));
        self.give_saved_orders();
    }

    /// The orders of a character still wait for the order prefabs.
    pub fn orders_waiting(&self, character: EntityId) -> bool {
        self.world()
            .get_resource::<Waiting>()
            .is_some_and(|w| w.0.iter().any(|(c, _)| *c == character))
    }

    /// Gives the waiting orders and shows the marks that can be taken back.
    pub(super) fn give_saved_orders(&mut self) {
        let prefabs = self.order_prefabs();
        if prefabs.orders.is_empty() {
            return;
        }
        if let Some(ignore) = prefabs.get("ignorethis") {
            let mut crew = self.world_mut().resource_mut::<CrewState>();
            let crew = &mut *crew;
            for target in &crew.ignored {
                let mut order = Order::new(ignore.clone());
                order.target = target.clone();
                add_active(&mut crew.active, order, None, &|_, _| false);
            }
        }
        let waiting = std::mem::take(&mut self.world_mut().resource_mut::<Waiting>().0);
        for (character, orders) in waiting {
            // Those after a forgotten order move up.
            let mut raised = 0;
            for o in orders {
                let Some(prefab) = prefabs.get(&o.identifier) else {
                    tracing::error!("saved order \"{}\": unknown order", o.identifier);
                    raised += 1;
                    continue;
                };
                let target = match o.target {
                    SavedTarget::Known(t) => t,
                    SavedTarget::Elsewhere if prefab.can_be_generalized && !o.needs_place => {
                        OrderTarget::None
                    }
                    SavedTarget::Elsewhere => {
                        tracing::warn!("saved order \"{}\": its target is gone", o.identifier);
                        raised += 1;
                        continue;
                    }
                    SavedTarget::Gone => continue,
                };
                let order = Order {
                    prefab: prefab.clone(),
                    option: o.option,
                    manual_priority: o.priority + raised,
                    giver: o.giver,
                    target,
                };
                self.set_character_order(character, order, true);
            }
        }
    }

    /// The submarine the target of an order is in.
    pub fn order_target_sub(&self, target: &OrderTarget) -> Option<usize> {
        let id = match target {
            OrderTarget::None => return None,
            OrderTarget::Entity(e) => *e,
            OrderTarget::Position { hull, .. } => (*hull)?,
            OrderTarget::WallSection { wall, .. } => *wall,
        };
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(id)?;
        if let Some(c) = world.get::<crate::sim::characters::Ragdoll>(e) {
            return c.sub;
        }
        world.get::<SubIndex>(e).map(|s| s.0)
    }

    /// The world position of the middle of a hull.
    pub fn hull_center(&self, hull: EntityId) -> Option<[f32; 2]> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(hull)?;
        let c = world.get::<LocalRect>(e)?.0.center();
        let sub = world.get::<SubIndex>(e)?.0;
        let at = world.resource::<SubFrames>().world.get(sub)?;
        Some([at[0] + c[0], at[1] + c[1]])
    }
}
