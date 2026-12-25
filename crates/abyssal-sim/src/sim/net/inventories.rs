// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Inventories as the network tells them: which items are in which slots.
//!
//! Rules: `docs/specs/net-client-simulation.md` §3.

use super::spawns::{container_component, container_number};
use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::interaction::reach::{self, Spaces};
use crate::sim::inventory::{InvId, PutOptions};

impl Simulation {
    /// The inventory of a character, or of an item's container component.
    #[must_use]
    pub fn net_inventory(&self, owner: EntityId, component: usize) -> Option<InvId> {
        let store = self.inventories()?;
        if let Some(inv) = store.character_inventory(owner) {
            return Some(inv);
        }
        let number = container_number(self.world(), owner, component)?;
        store.owned_by(owner).get(number).copied()
    }

    /// The component an inventory belongs to, with its owner (0 for a character).
    #[must_use]
    pub fn net_inventory_owner(&self, inv: InvId) -> Option<(EntityId, usize)> {
        let inventory = self.inventories()?.get(inv)?;
        if let Some(c) = inventory.owner_character() {
            return Some((c, 0));
        }
        let owner = inventory.owner_item()?;
        let number = inventory.container()?.index;
        Some((owner, container_component(self.world(), owner, number)?))
    }

    /// The components of an item that hold something.
    #[must_use]
    pub fn net_containers(&self, item: EntityId) -> Vec<usize> {
        let Some(store) = self.inventories() else {
            return Vec::new();
        };
        let owned = store.owned_by(item).iter();
        owned
            .filter_map(|&i| self.net_inventory_owner(i))
            .map(|(_, component)| component)
            .collect()
    }

    /// The items of every slot; empty for an unknown inventory.
    #[must_use]
    pub fn net_slots(&self, inv: InvId) -> Vec<Vec<EntityId>> {
        self.inventories()
            .and_then(|s| s.get(inv))
            .map(|i| i.slots.clone())
            .unwrap_or_default()
    }

    /// Puts an item into a slot whatever the rules say.
    pub(super) fn net_force_slot(&mut self, inv: InvId, slot: usize, item: EntityId) -> bool {
        self.with_inventories(|s, f| {
            if let Some(old) = s.parent(item)
                && old != inv
            {
                s.remove(f, item, old);
            }
            s.force_to_slot(f, item, inv, slot)
        })
        .unwrap_or(false)
    }

    /// Makes the slots from `start` on hold exactly what the server says. Items that are not named
    /// fall out; unknown items are left out (their spawn has not come yet).
    pub fn net_set_slots(&mut self, inv: InvId, start: usize, wanted: &[Vec<EntityId>]) {
        self.as_told(|sim| {
            let now = sim.net_slots(inv);
            let end = (start + wanted.len()).min(now.len());
            for slot in start..end {
                for &item in &now[slot] {
                    if !wanted[slot - start].contains(&item) {
                        sim.net_leave_slot(inv, slot, item, start, wanted);
                    }
                }
            }
            // From the back: a character's general slots come after its worn ones, and an item in
            // both must be in the general one first.
            for slot in (start..end).rev() {
                for &item in &wanted[slot - start] {
                    let here = sim
                        .inventories()
                        .and_then(|s| s.get(inv))
                        .is_some_and(|i| i.slots[slot].contains(&item));
                    if here || !sim.has_entity(item) {
                        continue;
                    }
                    let options = PutOptions {
                        ignore_condition: true,
                        ignore_stuck: true,
                        allow_replace_limb: true,
                        ..PutOptions::plain(None)
                    };
                    if !sim.put_item_at(inv, slot, item, options) {
                        sim.net_force_slot(inv, slot, item);
                    }
                }
            }
            // A put may have filled more slots than the server names.
            let now = sim.net_slots(inv);
            for slot in start..end.min(now.len()) {
                for &item in &now[slot] {
                    if !wanted[slot - start].contains(&item) {
                        sim.net_leave_slot(inv, slot, item, start, wanted);
                    }
                }
            }
        });
    }

    /// Whether a character can reach into an inventory now: its own, one it carries, one it has
    /// open, or that of somebody it holds.
    #[must_use]
    pub fn net_can_access(&self, character: EntityId, inv: InvId) -> bool {
        let world = self.world();
        let Some(e) = world.resource::<crate::sim::EntityIndex>().get(character) else {
            return false;
        };
        let spaces = Spaces::capture(world);
        reach::who(world, e, &spaces)
            .is_some_and(|who| reach::can_access_inventory(world, &who, inv, &spaces, 0))
    }

    /// Does what a client asks of an inventory: its slots from `start` on shall hold `wanted`.
    /// Items that are no longer named are dropped, new ones must be within reach. Returns the
    /// other inventories the items came from; all of them have to be told again.
    pub fn net_request_slots(
        &mut self,
        who: EntityId,
        inv: InvId,
        start: usize,
        wanted: &[Vec<EntityId>],
    ) -> Vec<InvId> {
        if !self.net_can_access(who, inv) {
            return Vec::new();
        }
        let now = self.net_slots(inv);
        let end = (start + wanted.len()).min(now.len());
        let mut touched = Vec::new();
        let mut leaving = Vec::new();
        for &item in now.iter().take(end).skip(start).flatten() {
            let named = wanted.iter().any(|w| w.contains(&item));
            if !named && !leaving.contains(&item) {
                leaving.push(item);
            }
        }
        for item in leaving {
            let from = self.carrier_of(item);
            self.drop_item(item, Some(who));
            self.note_taken(who, from, item);
        }
        for slot in (start..end).rev() {
            for &item in &wanted[slot - start] {
                let slots = self.net_slots(inv);
                if slots.get(slot).is_none_or(|s| s.contains(&item)) || !self.has_entity(item) {
                    continue;
                }
                let from = self.inventories().and_then(|s| s.parent(item));
                let allowed = match from {
                    Some(from) => from == inv || self.net_can_access(who, from),
                    None => self.can_interact_with(who, item).is_some(),
                };
                if !allowed {
                    tracing::debug!("{} cannot reach the item {}", who.0, item.0);
                    continue;
                }
                touched.extend(from.filter(|f| *f != inv && !touched.contains(f)));
                let carrier = self.carrier_of(item);
                let own = self.net_inventory_owner(inv).is_some_and(|o| o.0 == who);
                if self.put_item_at(inv, slot, item, PutOptions::plain(Some(who))) {
                    if own {
                        self.note_taken(who, carrier, item);
                    }
                    if let Some(into) =
                        { self.inventories() }.and_then(|s| s.get(inv)?.owner_item())
                    {
                        self.note_contained(who, item, into);
                    }
                }
            }
        }
        touched
    }

    /// Takes an item out of a slot: out of the inventory if the server names it in no other slot.
    fn net_leave_slot(
        &mut self,
        inv: InvId,
        slot: usize,
        item: EntityId,
        start: usize,
        wanted: &[Vec<EntityId>],
    ) {
        let elsewhere = self
            .inventories()
            .and_then(|s| s.get(inv))
            .is_some_and(|i| {
                i.find_all(item).iter().any(|&other| {
                    other != slot
                        && other
                            .checked_sub(start)
                            .and_then(|k| wanted.get(k))
                            .is_none_or(|w| w.contains(&item))
                })
            });
        if elsewhere {
            self.with_inventories(|s, _| s.force_remove(item, inv, slot));
        } else {
            self.drop_item(item, None);
        }
    }
}
