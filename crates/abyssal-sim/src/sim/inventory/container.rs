// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item inventories: slot rules, the container's slot choice and put
//! wrappers, combining into a container, and the insertion and removal
//! handlers with their contained-item effects.
//! Rules: `docs/specs/item-containers.md` §3–§6.

use abyssal_content::prefabs::inventory::{
    ContainableDef, ContainerUpgrade, InventoryDef, ItemContainerDef, slot,
};

use super::{Facts, InvId, Inventories, InventoryEvent, Kind, PutOptions, nearly_equal};
use crate::EntityId;

/// Restrictions of one container slot (§3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotRule {
    /// Container limit per slot.
    pub max_stack: i32,
    /// Containable list: `None` = the main list, `Some(k)` = sub-container
    /// k.
    pub list: Option<usize>,
    /// Auto-inject slot.
    pub auto_inject: bool,
}

/// Status effect types run on contained items (§6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectKind {
    /// `OnInserted`.
    OnInserted,
    /// `OnRemoved`.
    OnRemoved,
    /// `OnActive`.
    OnActive,
    /// `OnContaining`.
    OnContaining,
    /// `OnWearing`.
    OnWearing,
}

/// An active contained effect (§1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveEffect {
    /// The contained item.
    pub item: EntityId,
    /// Containable list (`None` = main).
    pub list: Option<usize>,
    /// Entry in that list.
    pub entry: usize,
    /// Effect index in the entry.
    pub effect: usize,
    /// `excludebroken`.
    pub exclude_broken: bool,
    /// `excludefullcondition`.
    pub exclude_full_condition: bool,
    /// `blameequipperfordeath`.
    pub blame_equipper: bool,
}

/// A contained entry for positions and drawing (§6.1 step 2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContainedEntry {
    /// Item.
    pub item: EntityId,
    /// Not drawn.
    pub hide: bool,
    /// Own position (unscaled), if any.
    pub item_pos: Option<[f32; 2]>,
    /// Own rotation in degrees.
    pub rotation: f32,
}

/// The `contained_*` signal texts and their last values (§7.3).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SignalCache {
    /// Last sum of conditions, sum of percentages, count.
    pub values: [f32; 3],
    /// Texts sent (empty until a value changed once).
    pub texts: [String; 3],
}

/// An item container's rules and runtime state.
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerState {
    /// Index among the item's containers.
    pub index: usize,
    /// The prefab's container definition.
    pub def: ItemContainerDef,
    /// Main slot containables (after legacy upgrades).
    pub main: Vec<ContainableDef>,
    /// Sub-container containables.
    pub subs: Vec<Vec<ContainableDef>>,
    /// Per-slot restrictions.
    pub rules: Vec<SlotRule>,
    /// The slots from this one on have no icon (after legacy upgrades).
    pub plain_from: Option<usize>,
    /// Updated by the item loop.
    pub active: bool,
    /// Active contained effects.
    pub effects: Vec<ActiveEffect>,
    /// Contained entries in draw order.
    pub entries: Vec<ContainedEntry>,
    /// The item has a `contained_*` connection (§7.3).
    pub has_signal_connections: bool,
    /// Signal state.
    pub signal: SignalCache,
    /// Auto-injection cooldown (s).
    pub inject_cooldown: f32,
    /// *Always contained items spawned* (§9).
    pub spawned: bool,
    /// Position and rotation of the last position refresh (§8.3).
    pub last_refresh: Option<([f32; 2], f32)>,
    /// Positions must be refreshed.
    pub positions_dirty: bool,
    /// `autofill` of this instance (saved, editable; §2.1): the automatic
    /// item placer fills only these (`initial-supplies.md` §7.4).
    pub autofill: bool,
    /// `containablerestrictions` of this instance, lower-cased (saved,
    /// editable; `initial-supplies.md` §5.2 step 4.3).
    pub containable_restrictions: Vec<String>,
}

/// Would slot `slot` of a container of this kind take an item of the prefab
/// (its containable rules only, §3.3)?
pub fn prefab_fits_slot(def: &ItemContainerDef, slot: usize, item: &InventoryDef) -> bool {
    let state = ContainerState::new(def, 0, &[]);
    state.slot_matches(slot, item, &item.tags)
}

impl ContainerState {
    /// Builds the slot layout of a container (§3.1); `upgrades` are applied
    /// in order (new main limit, containables replaced in place).
    pub fn new(def: &ItemContainerDef, index: usize, upgrades: &[&ContainerUpgrade]) -> Self {
        let mut main = def.containables.clone();
        let mut max = def.max_stack_size;
        for up in upgrades {
            if let Some(m) = up.max_stack_size {
                max = m.max(1);
            }
            for (k, c) in up.containables.iter().enumerate() {
                if k < main.len() {
                    main[k] = c.clone();
                } else {
                    main.push(c.clone());
                }
            }
        }
        let mut rules = vec![
            SlotRule {
                max_stack: max,
                list: None,
                auto_inject: false,
            };
            def.main_capacity()
        ];
        for (k, s) in def.sub_containers.iter().enumerate() {
            rules.extend(std::iter::repeat_n(
                SlotRule {
                    max_stack: s.max_stack_size,
                    list: Some(k),
                    auto_inject: s.auto_inject,
                },
                s.capacity,
            ));
        }
        // Matches original behaviour: a replaced list holds for the slots of
        // sub-containers too, and the slots counted from the end are
        // cleared.
        if upgrades.iter().any(|u| !u.containables.is_empty()) {
            rules.iter_mut().for_each(|r| r.list = None);
        }
        let plain_from = upgrades
            .iter()
            .any(|u| u.clear_sub_containers)
            .then(|| rules.len() - def.main_capacity().min(rules.len()));
        if let Some(k) = plain_from {
            rules[k..].iter_mut().for_each(|r| r.max_stack = max);
        }
        Self {
            index,
            plain_from,
            def: def.clone(),
            main,
            subs: def
                .sub_containers
                .iter()
                .map(|s| s.containables.clone())
                .collect(),
            rules,
            active: false,
            effects: Vec::new(),
            entries: Vec::new(),
            has_signal_connections: false,
            signal: SignalCache::default(),
            inject_cooldown: 1.0,
            spawned: false,
            last_refresh: None,
            positions_dirty: true,
            autofill: def.autofill,
            containable_restrictions: def
                .containable_restrictions
                .iter()
                .map(|r| r.to_lowercase())
                .collect(),
        }
    }

    /// A containable list.
    pub fn list(&self, list: Option<usize>) -> &[ContainableDef] {
        match list {
            None => &self.main,
            Some(k) => self.subs.get(k).map_or(&[], Vec::as_slice),
        }
    }

    /// Does a slot's restriction accept an item (§3.3)?
    pub fn slot_matches(&self, slot: usize, def: &InventoryDef, tags: &[String]) -> bool {
        let Some(rule) = self.rules.get(slot) else {
            return false;
        };
        let list = self.list(rule.list);
        list.is_empty()
            || list
                .iter()
                .any(|c| c.matches(&def.identifier, tags, def.variant_of.as_deref()))
    }

    /// The first matching entry of a slot.
    fn first_match(
        &self,
        slot: usize,
        def: &InventoryDef,
        tags: &[String],
    ) -> Option<(Option<usize>, usize)> {
        let rule = self.rules.get(slot)?;
        self.list(rule.list)
            .iter()
            .position(|c| c.matches(&def.identifier, tags, def.variant_of.as_deref()))
            .map(|j| (rule.list, j))
    }

    fn any_set_active(&self) -> bool {
        self.main
            .iter()
            .chain(self.subs.iter().flatten())
            .any(|c| c.set_active)
    }

    /// Recomputes the activity after an insertion or removal (§6.1 step 4).
    fn recompute_active(&mut self, any_body: bool) {
        self.active = self.has_signal_connections || !self.effects.is_empty() || any_body;
    }
}

impl Inventories {
    fn container_state(&self, inv: InvId) -> Option<&ContainerState> {
        self.inv(inv).container()
    }

    /// The container item's body is enabled (lying loose in the world).
    fn body_enabled(&self, f: &dyn Facts, item: EntityId) -> bool {
        f.def(item).is_some_and(|d| d.has_body) && self.parent(item).is_none() && f.loose_body(item)
    }

    /// Can be contained in a slot (§4).
    pub fn can_be_contained(&self, f: &dyn Facts, item: EntityId, inv: InvId, slot: usize) -> bool {
        let (Some(c), Some(def)) = (self.container_state(inv), f.def(item)) else {
            return false;
        };
        if slot >= c.rules.len() {
            return false;
        }
        if !c.def.allow_access_when_dropped
            && let Some(owner) = self.inv(inv).owner_item()
            && self.body_enabled(f, owner)
        {
            return false;
        }
        c.slot_matches(slot, def, f.tags(item))
    }

    /// Can be contained in any slot (§4).
    pub fn can_be_contained_anywhere(&self, f: &dyn Facts, item: EntityId, inv: InvId) -> bool {
        let n = self.inv(inv).slots.len();
        (0..n).any(|s| self.can_be_contained(f, item, inv, s))
    }

    /// Can be put in slot (§5.1).
    pub(super) fn container_can_put(
        &self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        slot: usize,
        ignore_condition: bool,
    ) -> bool {
        if self.self_containing(item, inv) || slot >= self.inv(inv).slots.len() {
            return false;
        }
        let Some(rule) = self.container_state(inv).and_then(|c| c.rules.get(slot)) else {
            return false;
        };
        self.can_be_contained(f, item, inv, slot)
            && self.slot_accepts(f, inv, slot, item, ignore_condition)
            && (self.inv(inv).slots[slot].len() as i32) < rule.max_stack
    }

    /// Find an allowed slot (§5.1): existing stacks first, then the first
    /// slot that passes.
    pub fn container_find_slot(&self, f: &dyn Facts, item: EntityId, inv: InvId) -> Option<usize> {
        if self.self_containing(item, inv)
            || self.inv(inv).contains(item)
            || !self.can_be_contained_anywhere(f, item, inv)
        {
            return None;
        }
        let n = self.inv(inv).slots.len();
        (0..n)
            .find(|&s| {
                !self.inv(inv).slots[s].is_empty() && self.container_can_put(f, item, inv, s, false)
            })
            .or_else(|| (0..n).find(|&s| self.container_can_put(f, item, inv, s, false)))
    }

    /// Automatic put into a container (§5.2).
    pub(super) fn container_put(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        user: Option<EntityId>,
        opts: PutOptions,
    ) -> bool {
        if !opts.ignore_stuck && self.stuck_in_hand(f, item) {
            return false;
        }
        let Some(slot) = self.container_find_slot(f, item, inv) else {
            return false;
        };
        if !self.place(f, item, inv, slot, user, true) {
            return false;
        }
        self.after_container_put(f, item, inv, opts.trigger_effects);
        true
    }

    /// Put into a container slot (§5.2).
    pub(super) fn container_put_at(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        slot: usize,
        opts: PutOptions,
    ) -> bool {
        let ok = self.generic_put_at(f, item, inv, slot, opts);
        if ok && self.parent(item) == Some(inv) {
            self.after_container_put(f, item, inv, opts.trigger_effects);
        }
        ok
    }

    fn after_container_put(&mut self, f: &dyn Facts, item: EntityId, inv: InvId, trigger: bool) {
        // A character still holding it in a hand lets go.
        for ci in self.char_invs.clone() {
            let held = {
                let c = self.inv(ci);
                c.slots.iter().enumerate().any(|(k, s)| {
                    s.contains(&item) && c.slot_type(k).is_some_and(|t| t & slot::HANDS != 0)
                })
            };
            if held && let Some(ch) = self.inv(ci).owner_character() {
                for k in 0..self.inv(ci).slots.len() {
                    if self
                        .inv(ci)
                        .slot_type(k)
                        .is_some_and(|t| t & slot::HANDS != 0)
                    {
                        self.slot_remove(ci, k, item);
                    }
                }
                self.push(InventoryEvent::Unequipped {
                    item,
                    character: ch,
                });
            }
        }
        if let Some(c) = self.inv_mut(inv).container_mut() {
            c.active = true;
        }
        self.insertion_handler(f, item, inv, trigger);
    }

    /// Combining an item into the container (§5.3).
    pub(super) fn combine_into_container(
        &mut self,
        f: &dyn Facts,
        inv: InvId,
        item: EntityId,
        user: Option<EntityId>,
    ) -> bool {
        let Some(c) = self.container_state(inv) else {
            return false;
        };
        if user.is_some() && !c.def.allow_drag_and_drop {
            return false;
        }
        if self
            .inv(inv)
            .owner_item()
            .is_some_and(|o| f.refuses_combining(o))
        {
            return false;
        }
        let Some(def) = f.def(item) else {
            return false;
        };
        if !(0..c.rules.len()).any(|s| c.slot_matches(s, def, f.tags(item))) {
            return false;
        }
        if !self.container_put(f, item, inv, user, PutOptions::default()) {
            return false;
        }
        if let Some(c) = self.inv_mut(inv).container_mut() {
            c.active = true;
        }
        true
    }

    /// The effect check (§6.2).
    pub(super) fn effect_applies(f: &dyn Facts, e: &ActiveEffect) -> bool {
        let c = f.condition(e.item);
        let max = f.max_condition(e.item);
        !(e.exclude_broken && c <= 0.0) && !(e.exclude_full_condition && nearly_equal(c, max))
    }

    fn any_contained_body(&self, f: &dyn Facts, inv: InvId) -> bool {
        self.inv(inv)
            .slots
            .iter()
            .flatten()
            .any(|&i| f.def(i).is_some_and(|d| d.has_body))
    }

    /// The insertion handler (§6.1).
    pub(super) fn insertion_handler(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        trigger: bool,
    ) {
        let Some(owner) = self.inv(inv).owner_item() else {
            return;
        };
        let Some(def) = f.def(item) else {
            return;
        };
        let slot = self.inv(inv).find(item);
        let restoring = self.restoring;
        let mut events = Vec::new();
        let mut applied = self.link(item).inserted_effects_applied;
        let mut first: Option<ContainableDef> = None;
        let Some(c) = self.inv(inv).container() else {
            return;
        };
        let component = c.def.component;
        let mut new_effects = Vec::new();
        let mut replace_effects = false;
        if let Some(s) = slot
            && let Some(rule) = c.rules.get(s)
            && !c.list(rule.list).is_empty()
        {
            replace_effects = true;
            for (j, entry) in c.list(rule.list).iter().enumerate() {
                if !entry.matches(&def.identifier, f.tags(item), def.variant_of.as_deref()) {
                    continue;
                }
                if first.is_none() {
                    first = Some(entry.clone());
                }
                for (k, _) in entry.effects.iter().enumerate() {
                    let e = ActiveEffect {
                        item,
                        list: rule.list,
                        entry: j,
                        effect: k,
                        exclude_broken: entry.exclude_broken,
                        exclude_full_condition: entry.exclude_full_condition,
                        blame_equipper: entry.blame_equipper,
                    };
                    if trigger && !restoring && !applied && Self::effect_applies(f, &e) {
                        events.push(InventoryEvent::ContainedEffect {
                            container: owner,
                            component,
                            contained: item,
                            kind: EffectKind::OnInserted,
                            effect: (rule.list, j, k),
                            dt: 1.0,
                        });
                    }
                    new_effects.push(e);
                }
                if trigger {
                    applied = true;
                }
            }
        }
        let any_body = self.any_contained_body(f, inv);
        let slot_of =
            |inv_ref: &super::Inventory, i: EntityId| inv_ref.find(i).unwrap_or(usize::MAX);
        let order: Vec<usize> = {
            let i = self.inv(inv);
            c.entries.iter().map(|e| slot_of(i, e.item)).collect()
        };
        let this_slot = slot.unwrap_or(usize::MAX);
        self.link_mut(item).inserted_effects_applied = applied;
        let Some(c) = self.inv_mut(inv).container_mut() else {
            return;
        };
        if replace_effects {
            c.effects.retain(|e| e.item != item);
            c.effects.extend(new_effects);
        }
        let entry = ContainedEntry {
            item,
            hide: first.as_ref().is_some_and(|e| e.hide),
            item_pos: first.as_ref().and_then(|e| e.item_pos),
            rotation: first.as_ref().map_or(0.0, |e| e.rotation),
        };
        let mut order = order;
        if let Some(old) = c.entries.iter().position(|e| e.item == item) {
            c.entries.remove(old);
            order.remove(old);
        }
        if c.def.hide_items {
            c.entries.push(entry);
        } else {
            let at = order
                .iter()
                .position(|&s| s >= this_slot)
                .unwrap_or(c.entries.len());
            c.entries.insert(at, entry);
        }
        c.recompute_active(any_body);
        c.positions_dirty = true;
        let active = c.active;
        self.events.extend(events);
        // §5.5: a held container keeps `setactive` contents on.
        if active && self.held_by_character(owner) {
            self.set_contained_active(f, inv, true);
        }
    }

    /// The item is in a hand slot of the character owning its parent
    /// inventory.
    pub fn held_by_character(&self, item: EntityId) -> bool {
        let Some(p) = self.parent(item) else {
            return false;
        };
        let i = self.inv(p);
        i.owner_character().is_some()
            && i.slots.iter().enumerate().any(|(k, s)| {
                s.contains(&item) && i.slot_type(k).is_some_and(|t| t & slot::HANDS != 0)
            })
    }

    /// The removal handler (§5.4).
    pub(super) fn removal_handler(&mut self, f: &dyn Facts, item: EntityId, inv: InvId) {
        let Some(owner) = self.inv(inv).owner_item() else {
            return;
        };
        let Some(c) = self.inv(inv).container() else {
            return;
        };
        let component = c.def.component;
        let events: Vec<InventoryEvent> = c
            .effects
            .iter()
            .filter(|e| e.item == item && Self::effect_applies(f, e))
            .map(|e| InventoryEvent::ContainedEffect {
                container: owner,
                component,
                contained: item,
                kind: EffectKind::OnRemoved,
                effect: (e.list, e.entry, e.effect),
                dt: 1.0,
            })
            .collect();
        let any_body = self.any_contained_body(f, inv);
        self.events.extend(events);
        self.link_mut(item).inserted_effects_applied = false;
        if let Some(c) = self.inv_mut(inv).container_mut() {
            c.effects.retain(|e| e.item != item);
            c.entries.retain(|e| e.item != item);
            c.positions_dirty = true;
            c.recompute_active(any_body);
        }
    }

    /// Set contained active (§5.5): items whose first matching entry of
    /// their slot has `setactive` follow `on`.
    pub fn set_contained_active(&mut self, f: &dyn Facts, inv: InvId, on: bool) {
        let Some(c) = self.inv(inv).container() else {
            return;
        };
        if !c.any_set_active() {
            return;
        }
        let mut items = Vec::new();
        for (s, stack) in self.inv(inv).slots.iter().enumerate() {
            for &i in stack {
                let set = f
                    .def(i)
                    .and_then(|d| c.first_match(s, d, f.tags(i)))
                    .is_some_and(|(list, j)| c.list(list).get(j).is_some_and(|e| e.set_active));
                if set && !items.contains(&i) {
                    items.push(i);
                }
            }
        }
        for item in items {
            self.push(InventoryEvent::SetContainedActive { item, active: on });
        }
    }

    /// Is `kind` an item inventory?
    pub fn is_container(&self, inv: InvId) -> bool {
        matches!(self.inv(inv).kind, Kind::Item(_))
    }
}
