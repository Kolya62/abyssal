// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character inventories: the slot check, the automatic put with slot
//! combinations, putting into a given slot, picking up, equipping and
//! unequipping.
//! Rules: `docs/specs/inventory.md` §6, §7.3, §10.4.

use abyssal_content::prefabs::inventory::{InventoryDef, PickableKind, slot};

use super::{Facts, InvId, Inventories, InventoryEvent, PutOptions};
use crate::EntityId;

/// Does combination `combo` contain slot type `t` (a flag test; type `None`
/// is in every combination, §6.3 note)?
fn contains(combo: u32, t: u32) -> bool {
    combo & t == t
}

/// The §6.9 `Wearable` equip rule for an item occupying slots of the types
/// in `held`: some wearable (or only `component`) has a non-`Any`
/// combination, and the item is in a slot of each type of every non-`Any`
/// combination of it.
fn wearable_rule(f: &dyn Facts, item: EntityId, held: u32, component: Option<usize>) -> bool {
    if held & !slot::ANY == 0 {
        return false;
    }
    f.def(item).is_some_and(|def| {
        def.pickables.iter().any(|p| {
            p.kind == PickableKind::Wearable
                && p.error.is_none()
                && component.is_none_or(|k| p.component == k)
                && p.combinations.iter().any(|&c| c != slot::ANY)
                && p.combinations
                    .iter()
                    .filter(|&&c| c != slot::ANY)
                    .all(|&c| held & c == c)
        })
    })
}

impl Inventories {
    fn slot_types(&self, inv: InvId) -> Vec<u32> {
        let i = self.inv(inv);
        (0..i.slots.len())
            .map(|k| i.slot_type(k).unwrap_or(slot::NONE))
            .collect()
    }

    /// The character slot check (§6.3).
    pub(super) fn character_can_put(
        &self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        index: usize,
        ignore_condition: bool,
        allow_replace_limb: bool,
    ) -> bool {
        let i = self.inv(inv);
        let Some(t) = i.slot_type(index) else {
            return false;
        };
        let Some(def) = f.def(item) else {
            return false;
        };
        if self.self_containing(item, inv)
            || !self.slot_accepts(f, inv, index, item, ignore_condition)
        {
            return false;
        }
        if !def.allowed_slots().iter().any(|&c| contains(c, t)) {
            return false;
        }
        if t != slot::ANY && !i.slots[index].is_empty() {
            return false;
        }
        if !allow_replace_limb
            && t & slot::PROSTHETICS != 0
            && let Some(ch) = i.owner_character()
            && def.pickables.iter().any(|p| {
                p.kind == PickableKind::Wearable
                    && p.error.is_none()
                    && p.combinations.iter().any(|&c| contains(c, t))
                    && p.prosthetic_limb_types
                        .iter()
                        .any(|l| f.has_intact_limb(ch, l))
            })
        {
            return false;
        }
        true
    }

    /// Free general slot (§6.5).
    pub fn free_general_slot(
        &self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        wrong_slot: bool,
    ) -> Option<usize> {
        let types = self.slot_types(inv);
        let slots = &self.inv(inv).slots;
        let any: Vec<usize> = (0..types.len())
            .filter(|&k| types[k] == slot::ANY)
            .collect();
        let fits = |k: usize| self.character_can_put(f, item, inv, k, false, false);
        any.iter()
            .copied()
            .find(|&k| !slots[k].is_empty() && fits(k))
            .or_else(|| any.iter().copied().find(|&k| slots[k].contains(&item)))
            .or_else(|| any.iter().copied().find(|&k| fits(k)))
            .or_else(|| {
                if wrong_slot {
                    any.iter()
                        .copied()
                        .find(|&k| slots[k].iter().all(|&i| i == item))
                } else {
                    None
                }
            })
    }

    fn equip(&mut self, f: &dyn Facts, item: EntityId, character: EntityId, disable: bool) {
        self.link_mut(item).picker = Some(character);
        let order = self.equip_order.entry(character).or_default();
        order.retain(|&i| i != item);
        order.push(item);
        self.push(InventoryEvent::Equipped {
            item,
            character,
            disable_effects: disable,
        });
        // §5.5 equip rule of the item's containers.
        let held = self.held_by_character(item);
        for own in self.owned_by(item).to_vec() {
            if let Some(c) = self.inv_mut(own).container_mut() {
                c.active = true;
                c.positions_dirty = true;
            }
            self.set_contained_active(f, own, held);
        }
    }

    /// Automatic put with a list of slot combinations (§6.4).
    pub(super) fn character_put(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        user: Option<EntityId>,
        combinations: &[u32],
        opts: PutOptions,
    ) -> bool {
        let Some(character) = self.inv(inv).owner_character() else {
            return false;
        };
        if combinations.is_empty() {
            return false;
        }
        let Some(def) = f.def(item) else {
            return false;
        };
        let allowed = def.allowed_slots();
        if !def.is_pickable() || allowed.is_empty() {
            return false;
        }
        let types = self.slot_types(inv);
        // 2. Current placement.
        let mut wrong = false;
        let mut suitable = false;
        let mut current = None;
        for k in 0..types.len() {
            if !self.inv(inv).slots[k].contains(&item) {
                continue;
            }
            current = Some(k);
            let Some(&combo) = combinations.iter().find(|&&c| contains(c, types[k])) else {
                wrong = true;
                break;
            };
            suitable = (0..32)
                .map(|b| 1u32 << b)
                .filter(|b| combo & b != 0)
                .all(|b| {
                    (0..types.len())
                        .any(|j| types[j] == b && self.inv(inv).slots[j].contains(&item))
                });
        }
        if suitable && !wrong {
            return true;
        }
        if !opts.ignore_stuck && self.stuck_in_hand(f, item) {
            return false;
        }
        // 5. General slot: the list has the plain `Any` combination
        // (inventory.md §16.1 picks a revolver into slot 8 this way).
        if combinations.contains(&slot::ANY)
            && allowed.contains(&slot::ANY)
            && let Some(k) = self.free_general_slot(f, item, inv, wrong)
        {
            if !self.place(f, item, inv, k, user, true) {
                return false;
            }
            if self.link(item).picker == Some(character) {
                self.push(InventoryEvent::Unequipped { item, character });
            }
            return true;
        }
        // 6. Combinations with an empty slot of exactly that type first.
        let empty_of = |s: &Self, c: u32| {
            (0..types.len()).any(|k| types[k] == c && s.inv(inv).slots[k].is_empty())
        };
        let mut order: Vec<u32> = combinations
            .iter()
            .copied()
            .filter(|&c| empty_of(self, c))
            .collect();
        order.extend(combinations.iter().copied().filter(|&c| !empty_of(self, c)));
        let current_type = current.map(|k| types[k]);
        for combo in order {
            // a. Hands that are missing.
            if combo & slot::RIGHT_HAND != 0
                && combo & slot::RIGHT_HAND_PROSTHETIC == 0
                && !f.has_hand(character, true)
            {
                continue;
            }
            if combo & slot::LEFT_HAND != 0
                && combo & slot::LEFT_HAND_PROSTHETIC == 0
                && !f.has_hand(character, false)
            {
                continue;
            }
            // b. Free the slots.
            let mut free = true;
            for (k, &t) in types.iter().enumerate() {
                if !contains(combo, t) || !allowed.iter().any(|&c| contains(c, t)) {
                    continue;
                }
                let Some(occupant) = self.inv(inv).slots[k].iter().copied().find(|&o| o != item)
                else {
                    continue;
                };
                let moved = !self.in_health_slot(inv, occupant)
                    && f.def(occupant)
                        .is_some_and(|d| d.allowed_slots().contains(&slot::ANY))
                    && self.character_put(
                        f,
                        occupant,
                        inv,
                        Some(character),
                        &[slot::ANY],
                        PutOptions::default(),
                    );
                if !moved {
                    free = false;
                }
            }
            if !free {
                continue;
            }
            // d. Place into every empty slot of the combination.
            let mut placed = false;
            for (k, &t) in types.iter().enumerate() {
                if !contains(combo, t)
                    || !allowed.iter().any(|&c| contains(c, t))
                    || !self.inv(inv).slots[k].is_empty()
                    || !self.character_can_put(
                        f,
                        item,
                        inv,
                        k,
                        opts.ignore_condition,
                        opts.allow_replace_limb,
                    )
                {
                    continue;
                }
                let mut remove = !self.inv(inv).contains(item);
                if !placed && wrong && !(t & slot::HANDS != 0 && current_type == Some(slot::ANY)) {
                    remove = true;
                }
                if !self.place(f, item, inv, k, user, remove) {
                    continue;
                }
                self.equip(f, item, character, user.is_none());
                placed = true;
            }
            if placed {
                return true;
            }
        }
        false
    }

    /// Put into a given character slot (§6.6).
    pub(super) fn character_put_at(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        index: usize,
        opts: PutOptions,
    ) -> bool {
        let types = self.slot_types(inv);
        let Some(&t) = types.get(index) else {
            tracing::error!("put: slot {index} out of range in inventory {}", inv.0);
            return false;
        };
        if !opts.ignore_stuck && self.stuck_in_hand(f, item) {
            return false;
        }
        if !self.inv(inv).slots[index].is_empty() {
            if self.inv(inv).slots[index].contains(&item) {
                return false;
            }
            return self.generic_put_at(f, item, inv, index, opts);
        }
        let Some(def) = f.def(item) else {
            return false;
        };
        let pickables: Vec<Vec<u32>> = def
            .pickables
            .iter()
            .filter(|p| p.error.is_none())
            .map(|p| p.combinations.clone())
            .collect();
        if t == slot::ANY {
            if !pickables.iter().any(|c| c.contains(&slot::ANY)) {
                return false;
            }
            return self.place(f, item, inv, index, opts.user, true);
        }
        let mut target = None;
        for combos in &pickables {
            for &combo in combos.iter().filter(|&&c| contains(c, t)) {
                let blocked = (0..types.len()).any(|k| {
                    contains(combo, types[k]) && self.inv(inv).slots[k].iter().any(|&o| o != item)
                });
                if blocked {
                    return false;
                }
                target = Some(combo);
            }
        }
        let Some(combo) = target else {
            return false;
        };
        self.character_put(f, item, inv, opts.user, &[combo], opts)
    }

    /// Put with the auto-equip check (§6.7), used by picking up.
    pub fn put_with_auto_equip(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        user: Option<EntityId>,
        combinations: &[u32],
    ) -> bool {
        let list: Vec<u32> = combinations
            .iter()
            .copied()
            .filter(|&c| c & !slot::HEALTH_INTERFACE_SLOTS != 0)
            .collect();
        let Some(def) = f.def(item) else {
            return false;
        };
        let no_auto_equip = def
            .pickables
            .iter()
            .any(|p| p.kind == PickableKind::Wearable && !p.auto_equip_when_full);
        if def.allowed_slots().contains(&slot::ANY)
            && no_auto_equip
            && self.free_general_slot(f, item, inv, false).is_none()
        {
            return false;
        }
        if !list.is_empty() && !list.contains(&slot::ANY) {
            let types = self.slot_types(inv);
            let first_of = |c: u32| (0..types.len()).find(|&k| types[k] == c);
            let free = list.iter().any(|&c| {
                if c == slot::HANDS {
                    match (first_of(slot::RIGHT_HAND), first_of(slot::LEFT_HAND)) {
                        (Some(r), Some(l)) => {
                            self.slot_accepts(f, inv, r, item, false)
                                && self.slot_accepts(f, inv, l, item, false)
                        }
                        _ => false,
                    }
                } else {
                    first_of(c).is_some_and(|k| self.slot_accepts(f, inv, k, item, false))
                }
            });
            if !free
                && let Some(k) = first_of(list[0])
                && let Some(&occupant) = self.inv(inv).slots[k].first()
                && occupant != item
                && f.def(occupant)
                    .is_some_and(|d| d.allows_dropping_on_swap_with(&def.identifier, f.tags(item)))
            {
                self.drop_item(f, occupant, user, true, false);
                for other in self.inv(inv).slots[k].clone() {
                    self.remove(f, other, inv);
                }
            }
        }
        self.character_put(f, item, inv, user, &list, PutOptions::default())
    }

    /// On picked (§7.3) with the pickable component `component` (index
    /// among the item's components); the timed pick is the caller's.
    pub fn pick(
        &mut self,
        f: &dyn Facts,
        character: EntityId,
        item: EntityId,
        component: usize,
    ) -> bool {
        let Some(inv) = self.character_inventory(character) else {
            return false;
        };
        let Some(def) = f.def(item) else {
            return false;
        };
        let Some(p) = def
            .pickables
            .iter()
            .find(|p| p.component == component && p.error.is_none())
        else {
            return false;
        };
        let combos = p.combinations.clone();
        let i = self.inv(inv);
        let worn_elsewhere = i.slots.iter().enumerate().any(|(k, s)| {
            s.contains(&item)
                && i.slot_type(k)
                    .is_some_and(|t| t != slot::ANY && !combos.iter().any(|&c| contains(c, t)))
        });
        if worn_elsewhere {
            return false;
        }
        if !self.put_with_auto_equip(f, item, inv, Some(character), &combos) {
            return false;
        }
        self.link_mut(item).picker = Some(character);
        self.push(InventoryEvent::Picked { item, character });
        true
    }

    /// The item in the first slot of exactly this type.
    pub fn item_in_slot(&self, character: EntityId, wanted: u32) -> Option<EntityId> {
        let inv = self.character_inventory(character)?;
        let k = self.slot_types(inv).iter().position(|&t| t == wanted)?;
        self.inv(inv).slots[k].first().copied()
    }

    /// Held items (§6.9): the first `RightHand` slot's item, then the first
    /// `LeftHand` slot's item if different.
    pub fn held_items(&self, character: EntityId) -> Vec<EntityId> {
        let Some(inv) = self.character_inventory(character) else {
            return Vec::new();
        };
        let types = self.slot_types(inv);
        let first = |t: u32| {
            (0..types.len())
                .find(|&k| types[k] == t)
                .and_then(|k| self.inv(inv).slots[k].first().copied())
        };
        let mut out = Vec::new();
        if let Some(r) = first(slot::RIGHT_HAND) {
            out.push(r);
        }
        if let Some(l) = first(slot::LEFT_HAND)
            && !out.contains(&l)
        {
            out.push(l);
        }
        out
    }

    /// Items worn as wearables (§6.9 `Wearable` equip rule: for every
    /// non-`Any` slot combination of one of the item's wearables, the item
    /// is in a slot of each type in it), in equip order, with the type of
    /// the first non-`Any` slot holding each (`character-rendering.md`
    /// §5.6 depth rules for outer clothes and bags).
    pub fn worn_items(&self, f: &dyn Facts, character: EntityId) -> Vec<(EntityId, u32)> {
        let Some(inv) = self.character_inventory(character) else {
            return Vec::new();
        };
        let i = self.inv(inv);
        let types = self.slot_types(inv);
        let slot_types_of = |item: EntityId| -> u32 {
            i.slots
                .iter()
                .enumerate()
                .filter(|(_, s)| s.contains(&item))
                .fold(0, |acc, (k, _)| acc | types.get(k).copied().unwrap_or(0))
        };
        let Some(order) = self.equip_order.get(&character) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for &item in order {
            if out.iter().any(|&(o, _)| o == item) {
                continue;
            }
            if !wearable_rule(f, item, slot_types_of(item), None) {
                continue;
            }
            let first = i
                .slots
                .iter()
                .enumerate()
                .find(|(k, s)| s.contains(&item) && types.get(*k).is_some_and(|&t| t != slot::ANY))
                .and_then(|(k, _)| types.get(k).copied())
                .unwrap_or(0);
            out.push((item, first));
        }
        out
    }

    /// Type flags of every slot of a character that holds the item.
    pub fn slots_holding(&self, character: EntityId, item: EntityId) -> u32 {
        let Some(inv) = self.character_inventory(character) else {
            return 0;
        };
        let types = self.slot_types(inv);
        self.inv(inv)
            .slots
            .iter()
            .zip(types)
            .filter(|(s, _)| s.contains(&item))
            .fold(0, |all, (_, t)| all | t)
    }

    /// Is `item` worn by the character whose inventory holds it: the §6.9
    /// `Wearable` equip rule holds for one of its wearables (`component`:
    /// only that component). A diving suit held in both hands is equipped
    /// but not worn (its `Holdable` equip unequips the wearable), so its
    /// `OnWearing` effects do not run (`status-effects.md` §3.2,
    /// `item-containers.md` §7.1 step 4).
    pub fn is_worn(&self, f: &dyn Facts, item: EntityId, component: Option<usize>) -> bool {
        let Some(inv) = self.parent(item) else {
            return false;
        };
        let i = self.inv(inv);
        if i.owner_character().is_none() {
            return false;
        }
        let types = i
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.contains(&item))
            .fold(0, |acc, (k, _)| acc | i.slot_type(k).unwrap_or(0));
        wearable_rule(f, item, types, component)
    }

    /// Has equipped (§6.9): the item is the first item of a slot whose type
    /// is in `types` (`None` = any non-`Any` slot).
    pub fn has_equipped(&self, character: EntityId, item: EntityId, types: Option<u32>) -> bool {
        let Some(inv) = self.character_inventory(character) else {
            return false;
        };
        let i = self.inv(inv);
        i.slots.iter().enumerate().any(|(k, s)| {
            s.first() == Some(&item)
                && i.slot_type(k).is_some_and(|t| match types {
                    Some(flags) => t & flags != 0,
                    None => t != slot::ANY,
                })
        })
    }

    /// The character unequip action (§6.9): to a general slot, else the
    /// bag, else dropped.
    pub fn unequip(&mut self, f: &dyn Facts, character: EntityId, item: EntityId) -> bool {
        let Some(inv) = self.character_inventory(character) else {
            return false;
        };
        if !self.has_equipped(character, item, None) || self.stuck_in_hand(f, item) {
            return false;
        }
        let allowed = f
            .def(item)
            .map(InventoryDef::allowed_slots)
            .unwrap_or_default();
        let opts = PutOptions::default();
        if allowed.contains(&slot::ANY)
            && self.character_put(f, item, inv, Some(character), &[slot::ANY], opts)
        {
            return true;
        }
        if allowed.contains(&slot::BAG)
            && self.character_put(f, item, inv, Some(character), &[slot::BAG], opts)
        {
            return true;
        }
        self.drop_item(f, item, Some(character), true, false);
        true
    }

    /// Slots used to spawn an item equipped (§6.10).
    pub fn equip_slots(def: &InventoryDef) -> Vec<u32> {
        let wearables: Vec<u32> = def
            .pickables
            .iter()
            .filter(|p| p.kind == PickableKind::Wearable && p.error.is_none())
            .flat_map(|p| p.combinations.iter().copied())
            .collect();
        let source = if wearables.is_empty() {
            def.allowed_slots()
        } else {
            wearables
        };
        let mut out = Vec::new();
        for c in source {
            if c != slot::ANY && !out.contains(&c) {
                out.push(c);
            }
        }
        out
    }

    /// Removes an item from the world's inventories (§10.4): from a
    /// character inventory with re-equip from the same stack (§6.8),
    /// otherwise from its inventory; its own contents are dropped.
    pub fn remove_from_world(&mut self, f: &dyn Facts, item: EntityId) {
        if let Some(p) = self.parent(item) {
            if let Some(character) = self.inv(p).owner_character() {
                let types = self.slot_types(p);
                let former: Vec<usize> = self.inv(p).find_all(item);
                let equipped = former.iter().any(|&k| types[k] != slot::ANY);
                self.remove(f, item, p);
                if equipped && let Some(&limb) = former.iter().find(|&&k| types[k] != slot::ANY) {
                    let next = former
                        .iter()
                        .find_map(|&k| self.inv(p).slots[k].first().copied());
                    if let Some(next) = next {
                        self.character_put_at(f, next, p, limb, PutOptions::plain(Some(character)));
                    }
                }
            } else {
                self.remove(f, item, p);
            }
        }
        self.link_mut(item).parent = None;
        for own in self.owned_by(item).to_vec() {
            for contained in self.inv(own).all_items() {
                self.drop_item(f, contained, None, true, false);
            }
        }
        // The removed item's own inventories are retired: its id may be
        // reused by a new item, which must get fresh containers.
        self.retire_owned(item);
    }
}
