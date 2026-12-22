// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The player's inventory actions that the inventory interface runs on the
//! client: the contained-state indicator value, the quick action (double
//! click, equip button, number keys), dropping a drag onto a slot or into
//! the world, and sorting and merging a container.
//! Rules: `docs/specs/inventory.md` §12; `docs/specs/inventory-hud.md`
//! §4.4, §5.3, §8.5, §8.6, §14.

use abyssal_content::prefabs::inventory::{InventoryDef, slot};

use super::{Facts, InvId, Inventories, Kind, PutOptions, nearly_equal};
use crate::EntityId;

/// The quick action chosen for an item (`inventory.md` §12.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickAction {
    /// Nothing happens.
    None,
    /// Handed to the open health window (hook).
    UseTreatment,
    /// Equip into the item's limb or hand slots.
    Equip,
    /// Move back to a general slot.
    Unequip,
    /// Does nothing in 1.15.40.0 (`inventory-hud.md` §14 quirk 1).
    Drop,
    /// Into the selected container.
    PutToContainer,
    /// Into the selected character's inventory.
    PutToCharacter,
    /// From another character into the acting character's inventory.
    TakeFromCharacter,
    /// From a container into the acting character's inventory.
    TakeFromContainer,
    /// Into a held container.
    PutToEquippedItem,
    /// Opens the prosthesis interface of the health window (hook).
    OpenProstheticInterface,
}

impl QuickAction {
    /// The suffix of the `QuickUseAction.<name>` text tag.
    pub fn text_tag(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::UseTreatment => "UseTreatment",
            Self::Equip => "Equip",
            Self::Unequip => "Unequip",
            Self::Drop => "Drop",
            Self::PutToContainer => "PutToContainer",
            Self::PutToCharacter => "PutToCharacter",
            Self::TakeFromCharacter => "TakeFromCharacter",
            Self::TakeFromContainer => "TakeFromContainer",
            Self::PutToEquippedItem => "PutToEquippedItem",
            Self::OpenProstheticInterface => "OpenProstheticInterface",
        }
    }
}

/// Which quick action kinds a caller allows (`inventory-hud.md` §8.6:
/// double click allows all, the equip button neither swap nor treatment,
/// number keys no swap).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickFlags {
    /// Equip / unequip may be chosen.
    pub allow_equip: bool,
    /// Moves between inventories may be chosen.
    pub allow_swap: bool,
    /// *Use treatment* may be chosen.
    pub allow_treatment: bool,
}

impl QuickFlags {
    /// Double click.
    pub const DOUBLE_CLICK: Self = Self {
        allow_equip: true,
        allow_swap: true,
        allow_treatment: true,
    };
    /// The equip button.
    pub const EQUIP_BUTTON: Self = Self {
        allow_equip: true,
        allow_swap: false,
        allow_treatment: false,
    };
    /// A number key.
    pub const HOTKEY: Self = Self {
        allow_equip: true,
        allow_swap: false,
        allow_treatment: true,
    };
}

/// The client state a quick action reads besides the inventories.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuickContext {
    /// The acting character (the owner of the inventory whose update
    /// consumed the click).
    pub character: EntityId,
    /// The first container of the character's selected item, when it draws
    /// its inventory.
    pub selected_container: Option<InvId>,
    /// The inventory of the character's selected character.
    pub selected_character: Option<InvId>,
    /// The inventory of the controlled character that selected the acting
    /// one (the grabbed character's items go to it).
    pub selector: Option<InvId>,
    /// A health window is open (hook: always false until it exists).
    pub health_window_open: bool,
    /// Open equipped sub-inventories, by slot index (UI state).
    pub open_equipped: Vec<InvId>,
}

/// What a quick action did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuickOutcome {
    /// The chosen action (`None` when there were no items).
    pub action: Option<QuickAction>,
    /// Items that moved, in order.
    pub moved: Vec<EntityId>,
    /// For *put to equipped item*: the containers that received items.
    pub receivers: Vec<EntityId>,
}

/// What dropping a drag onto a slot did (`inventory-hud.md` §8.5 step 5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlotDropOutcome {
    /// Items that moved.
    pub moved: Vec<EntityId>,
    /// The drop was redirected to the automatic put (empty own slot of a
    /// type the item cannot use).
    pub redirected: bool,
}

fn partially_used(f: &dyn Facts, item: EntityId) -> bool {
    let c = f.condition(item);
    c > 0.0 && c < f.max_condition(item)
}

impl Inventories {
    // ---- contained-state indicator (inventory-hud.md §5.3) ----

    /// The contained-state indicator value of a container inventory
    /// (0…1).
    pub fn indicator_value(&self, f: &dyn Facts, inv: InvId) -> f32 {
        self.indicator_value_depth(f, inv, 0)
    }

    fn indicator_value_depth(&self, f: &dyn Facts, inv: InvId, depth: usize) -> f32 {
        let Some(i) = self.get(inv) else { return 0.0 };
        let Some(c) = i.container() else { return 0.0 };
        let ui = &c.def.ui;
        let capacity = i.slots.len();
        let owner = i.owner_item();
        if ui.show_condition_in_indicator {
            return owner.map_or(0.0, |o| condition_fraction(f, o));
        }
        let t = usize::try_from(ui.indicator_slot.max(0)).unwrap_or(0);
        if t >= capacity {
            return 0.0;
        }
        let limit = c.rules.get(t).map_or(1, |r| r.max_stack);
        if ui.show_total_stack_capacity {
            let reference = i.slots[t].first().copied().or_else(|| {
                i.all_items()
                    .into_iter()
                    .find(|&x| self.can_be_contained(f, x, inv, t))
            });
            let Some(r) = reference else { return 0.0 };
            let Some(rdef) = f.def(r) else { return 0.0 };
            let per = rdef.max_stack_size.min(limit);
            let main = c.def.main_capacity();
            let subs: Vec<&abyssal_content::prefabs::inventory::ContainableDef> =
                c.subs.iter().flatten().collect();
            let matches = |x: EntityId, s: &abyssal_content::prefabs::inventory::ContainableDef| {
                f.def(x)
                    .is_some_and(|d| s.matches(&d.identifier, f.tags(x), d.variant_of.as_deref()))
            };
            let contained = i.all_items();
            let (cap, ignored) = if subs.iter().any(|s| matches(r, s)) {
                let ignored = contained
                    .iter()
                    .filter(|&&x| subs.iter().any(|s| !matches(x, s)))
                    .count();
                (per * (capacity.saturating_sub(main)) as i32, ignored)
            } else {
                let ignored = contained
                    .iter()
                    .map(|&x| subs.iter().filter(|s| matches(x, s)).count())
                    .sum::<usize>();
                (per * main as i32, ignored)
            };
            let n = contained.len() as f32 - ignored as f32;
            return (n / cap.max(1) as f32).min(1.0);
        }
        if capacity == 1 || ui.indicator_slot >= 0 {
            let Some(&x) = i.slots[t].first() else {
                return 0.0;
            };
            if depth < 8
                && let Some(own) = self.own(x)
                && self
                    .get(own)
                    .and_then(|o| o.container())
                    .is_some_and(|oc| oc.def.ui.show_indicator && !self.inv(own).slots.is_empty())
            {
                return self.indicator_value_depth(f, own, depth + 1);
            }
            let Some(def) = f.def(x) else { return 0.0 };
            let max = self.max_stack(f, def, inv).min(limit);
            if max == 1 {
                return condition_fraction(f, x);
            }
            return i.slots[t].len() as f32 / max.max(1) as f32;
        }
        // Matches original behaviour: a multi-slot container shows the share
        // of empty slots (inventory-hud.md §14 quirk 8).
        let empty = i.slots.iter().filter(|s| s.is_empty()).count();
        empty as f32 / capacity as f32
    }

    // ---- quick action (inventory.md §12.3) ----

    fn container_draws(&self, inv: InvId) -> bool {
        self.get(inv)
            .and_then(|i| i.container())
            .is_some_and(|c| c.def.draw_inventory)
    }

    /// Can the container `inv` take `item` by the quick action's rule: the
    /// automatic slot choice, or a 1-slot / sub-container container that
    /// allows swapping and whose rules accept the item.
    fn quick_container_takes(&self, f: &dyn Facts, inv: InvId, item: EntityId) -> bool {
        if self.container_find_slot(f, item, inv).is_some() {
            return true;
        }
        let Some(i) = self.get(inv) else { return false };
        let Some(c) = i.container() else { return false };
        (c.def.main_capacity() == 1 || !c.def.sub_containers.is_empty())
            && i.allow_swapping
            && !self.self_containing(item, inv)
            && self.can_be_contained_anywhere(f, item, inv)
    }

    /// Does the item fit a free hand (a hand-only combination whose hand
    /// slots are all empty)?
    fn fits_free_hand(&self, f: &dyn Facts, item: EntityId, inv: InvId) -> bool {
        let Some(def) = f.def(item) else { return false };
        let i = self.inv(inv);
        def.allowed_slots().into_iter().any(|c| {
            c != 0
                && c & !slot::HANDS == 0
                && (0..i.slots.len()).all(|k| {
                    let t = i.slot_type(k).unwrap_or(0);
                    !(t != 0 && c & t == t) || i.slots[k].is_empty()
                })
                && (0..i.slots.len()).any(|k| {
                    let t = i.slot_type(k).unwrap_or(0);
                    t != 0 && c & t == t
                })
        })
    }

    /// Chooses the quick action for `item` (`inventory.md` §12.3).
    pub fn quick_action_choice(
        &self,
        f: &dyn Facts,
        item: EntityId,
        flags: QuickFlags,
        ctx: &QuickContext,
    ) -> QuickAction {
        let Some(def) = f.def(item) else {
            return QuickAction::None;
        };
        let allowed = def.allowed_slots();
        if flags.allow_treatment
            && ctx.health_window_open
            && !allowed.contains(&slot::HEALTH_INTERFACE)
        {
            return QuickAction::UseTreatment;
        }
        if self.stuck_in_hand(f, item) {
            return QuickAction::None;
        }
        let Some(own) = self.character_inventory(ctx.character) else {
            return QuickAction::None;
        };
        let Some(parent) = self.parent(item) else {
            return QuickAction::None;
        };
        let held = self.held_items(ctx.character);
        if parent != own {
            if self.inv(parent).locked {
                return QuickAction::None;
            }
            if !flags.allow_swap {
                return QuickAction::None;
            }
            let in_own_sub = self.owning_character_inventory(item) == Some(own);
            if !in_own_sub {
                let to_held = held.iter().any(|&h| {
                    self.own(h).is_some_and(|hi| {
                        !self.inv(hi).locked && self.quick_container_takes(f, hi, item)
                    })
                });
                if to_held {
                    return QuickAction::PutToEquippedItem;
                }
                return if self.inv(parent).owner_character().is_some() {
                    QuickAction::TakeFromCharacter
                } else {
                    QuickAction::TakeFromContainer
                };
            }
            if ctx.selected_container.is_some_and(|c| !self.inv(c).locked) {
                return QuickAction::PutToContainer;
            }
            if !self.inv(own).locked {
                return QuickAction::TakeFromContainer;
            }
            return QuickAction::None;
        }
        if let Some(c) = ctx.selected_container
            && !self.inv(c).locked
            && self.container_draws(c)
        {
            return QuickAction::PutToContainer;
        }
        if let Some(c) = ctx.selected_character
            && !self.inv(c).locked
        {
            return QuickAction::PutToCharacter;
        }
        if let Some(c) = ctx.selector
            && !self.inv(c).locked
        {
            return QuickAction::TakeFromCharacter;
        }
        let equipped = self.has_equipped(ctx.character, item, None);
        for &h in &held {
            if h == item {
                continue;
            }
            let Some(hi) = self.own(h) else { continue };
            if !self.container_draws(hi)
                || self.inv(hi).locked
                || !self.quick_container_takes(f, hi, item)
            {
                continue;
            }
            if flags.allow_equip {
                let moves_inside = self
                    .inv(hi)
                    .container()
                    .is_none_or(|c| c.def.quick_use_moves_items_inside);
                if !equipped && !moves_inside && self.fits_free_hand(f, item, own) {
                    return QuickAction::Equip;
                }
                if equipped && allowed.contains(&slot::ANY) {
                    return QuickAction::Unequip;
                }
            }
            return QuickAction::PutToEquippedItem;
        }
        if flags.allow_equip
            && allowed
                .iter()
                .any(|&c| c != slot::ANY && c & !slot::HEALTH_INTERFACE_SLOTS != 0)
        {
            let pickables = def.pickables.iter().filter(|p| p.error.is_none()).count();
            if !equipped || pickables > 1 {
                return QuickAction::Equip;
            }
            if allowed.contains(&slot::ANY) {
                return QuickAction::Unequip;
            }
            return QuickAction::Drop;
        }
        if allowed
            .iter()
            .any(|&c| c & slot::HEALTH_INTERFACE_SLOTS != 0)
        {
            return QuickAction::OpenProstheticInterface;
        }
        QuickAction::None
    }

    /// Equip execution (§12.3 *Equip*).
    pub(crate) fn quick_equip(&mut self, f: &dyn Facts, item: EntityId, inv: InvId) -> bool {
        let Some(def) = f.def(item) else { return false };
        let allowed = def.allowed_slots();
        let user = self.inv(inv).owner_character();
        let types: Vec<u32> = (0..self.inv(inv).slots.len())
            .map(|k| self.inv(inv).slot_type(k).unwrap_or(0))
            .collect();
        let allows = |t: u32| allowed.iter().any(|&c| c & t == t);
        let swap = PutOptions {
            allow_swap: true,
            allow_combine: false,
            user,
            ..PutOptions::default()
        };
        for k in (0..types.len()).rev() {
            let t = types[k];
            if t == slot::ANY || !allows(t) || !self.inv(inv).slots[k].is_empty() {
                continue;
            }
            if self.character_put_at(f, item, inv, k, swap) {
                return true;
            }
        }
        // Freeing hands kept by prostheses is a hook (§6.11).
        for k in (0..types.len()).rev() {
            let t = types[k];
            if t == slot::ANY || !allows(t) {
                continue;
            }
            if t & slot::HANDS != 0
                && let Some(&occupant) = self.inv(inv).slots[k].first()
                && occupant != item
                && !self.in_health_slot(inv, occupant)
                && f.def(occupant)
                    .is_some_and(|d| d.allowed_slots().contains(&slot::ANY))
            {
                self.character_put(f, occupant, inv, user, &[slot::ANY], PutOptions::default());
            }
            if self.character_put_at(f, item, inv, k, swap) {
                return true;
            }
        }
        false
    }

    /// Runs the quick action on `items` (the action is chosen from the
    /// first item, `inventory.md` §12.3).
    pub fn quick_action(
        &mut self,
        f: &dyn Facts,
        items: &[EntityId],
        flags: QuickFlags,
        ctx: &QuickContext,
    ) -> QuickOutcome {
        let mut out = QuickOutcome::default();
        let Some(&first) = items.first() else {
            return out;
        };
        let action = self.quick_action_choice(f, first, flags, ctx);
        out.action = Some(action);
        let Some(own) = self.character_inventory(ctx.character) else {
            return out;
        };
        let user = Some(ctx.character);
        let mut count = 0_i32;
        for &item in items {
            let Some(def) = f.def(item).cloned() else {
                continue;
            };
            let allowed = def.allowed_slots();
            let parent_max = self
                .parent(item)
                .map_or(def.max_stack_size, |p| self.max_stack(f, &def, p));
            let ok = match action {
                QuickAction::None
                | QuickAction::Drop
                | QuickAction::UseTreatment
                | QuickAction::OpenProstheticInterface => break,
                QuickAction::Equip => self.quick_equip(f, item, own),
                QuickAction::Unequip => {
                    allowed.contains(&slot::ANY)
                        && self.character_put(
                            f,
                            item,
                            own,
                            user,
                            &[slot::ANY],
                            PutOptions::default(),
                        )
                }
                QuickAction::PutToCharacter => ctx.selected_character.is_some_and(|c| {
                    self.character_put(f, item, c, user, &allowed, PutOptions::default())
                }),
                QuickAction::PutToContainer => ctx
                    .selected_container
                    .is_some_and(|c| self.container_put(f, item, c, user, PutOptions::default())),
                QuickAction::TakeFromCharacter => {
                    let target = ctx.selector.unwrap_or(own);
                    let taker = self.inv(target).owner_character();
                    self.put_with_auto_equip(f, item, target, taker, &allowed)
                }
                QuickAction::TakeFromContainer => match ctx.open_equipped.first() {
                    Some(&sub) => self.container_put(f, item, sub, user, PutOptions::default()),
                    None => self.put_with_auto_equip(f, item, own, user, &allowed),
                },
                QuickAction::PutToEquippedItem => {
                    match self.put_to_equipped(f, item, ctx.character) {
                        Some(container) => {
                            if !out.receivers.contains(&container) {
                                out.receivers.push(container);
                            }
                            true
                        }
                        None => false,
                    }
                }
            };
            if !ok {
                continue;
            }
            out.moved.push(item);
            count += 1;
            let in_limb_slot = self.parent(item) == Some(own)
                && self
                    .inv(own)
                    .find_all(item)
                    .iter()
                    .any(|&k| self.inv(own).slot_type(k) != Some(slot::ANY));
            let stop = match action {
                QuickAction::Equip => true,
                QuickAction::PutToContainer => {
                    in_limb_slot
                        || ctx.selected_container.is_some_and(|c| {
                            self.inv(c)
                                .container()
                                .is_some_and(|s| s.def.max_stack_size <= 1)
                        })
                }
                QuickAction::TakeFromContainer | QuickAction::PutToEquippedItem => {
                    in_limb_slot || count >= parent_max
                }
                _ => in_limb_slot,
            };
            if stop {
                break;
            }
        }
        out
    }

    /// *Put to equipped item*: the held containers by priority; the first
    /// that takes the item wins. Returns the receiving container item.
    fn put_to_equipped(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        character: EntityId,
    ) -> Option<EntityId> {
        let def = f.def(item)?.clone();
        let mut candidates: Vec<(f32, EntityId, InvId)> = Vec::new();
        for h in self.held_items(character) {
            if h == item {
                continue;
            }
            let Some(hi) = self.own(h) else { continue };
            if !self.container_draws(hi) {
                continue;
            }
            let stack_fits = self
                .inv(hi)
                .slots
                .iter()
                .enumerate()
                .any(|(k, s)| !s.is_empty() && self.container_can_put(f, item, hi, k, false));
            let priority = if stack_fits {
                10.0
            } else {
                -self.indicator_value(f, hi)
            };
            candidates.push((priority, h, hi));
        }
        // Highest first; the sort is stable for equal priorities.
        candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, h, hi) in candidates {
            let (single, subs) = self.inv(hi).container().map_or((false, false), |c| {
                (c.def.main_capacity() == 1, !c.def.sub_containers.is_empty())
            });
            let ok = if single || subs {
                let swap = !self.inv(hi).slots.first().is_some_and(|s| {
                    s.len() > 1
                        && s.first()
                            .and_then(|&o| f.def(o))
                            .is_some_and(|d| d.identifier.eq_ignore_ascii_case(&def.identifier))
                });
                self.container_put_at(
                    f,
                    item,
                    hi,
                    0,
                    PutOptions {
                        allow_swap: swap,
                        allow_combine: false,
                        user: Some(character),
                        ..PutOptions::default()
                    },
                ) || self.container_put(f, item, hi, Some(character), PutOptions::default())
            } else {
                self.container_put(f, item, hi, Some(character), PutOptions::default())
            };
            if ok {
                return Some(h);
            }
        }
        None
    }

    // ---- dropping a drag (inventory.md §12.2, inventory-hud.md §8.5) ----

    /// Drops dragged `items` onto slot `index` of `inv` for the controlled
    /// character `user` (`inventory-hud.md` §8.5 step 5).
    pub fn drop_on_slot(
        &mut self,
        f: &dyn Facts,
        items: &[EntityId],
        inv: InvId,
        index: usize,
        user: EntityId,
    ) -> SlotDropOutcome {
        let mut out = SlotDropOutcome::default();
        let Some(&first) = items.first() else {
            return out;
        };
        if self.get(inv).is_none_or(|i| index >= i.slots.len()) {
            return out;
        }
        let empty = self.inv(inv).slots[index].is_empty();
        let own = self.character_inventory(user) == Some(inv);
        if empty
            && own
            && let Some(t) = self.inv(inv).slot_type(index)
            && !f
                .def(first)
                .is_some_and(|d| d.allowed_slots().iter().any(|&c| c & t == t))
        {
            out.redirected = true;
            for &item in items {
                let allowed = f
                    .def(item)
                    .map(InventoryDef::allowed_slots)
                    .unwrap_or_default();
                if self.character_put(f, item, inv, Some(user), &allowed, PutOptions::default()) {
                    out.moved.push(item);
                    break;
                }
            }
            return out;
        }
        let in_slot = self.inv(inv).slots[index].clone();
        let mut allow_combine = items.iter().filter(|&&i| partially_used(f, i)).count() <= 1
            && in_slot.iter().filter(|&&i| partially_used(f, i)).count() <= 1;
        let Some(first_def) = f.def(first).cloned() else {
            return out;
        };
        let max = self.max_stack(f, &first_def, inv);
        for &item in items {
            if let Some(&occupant) = in_slot.first()
                && let Some(oi) = self.own(occupant)
                && self.container_find_slot(f, item, oi).is_some()
                && self
                    .inv(oi)
                    .container()
                    .is_some_and(|c| !c.def.allow_drag_and_drop || self.inv(oi).locked)
            {
                allow_combine = false;
            }
            // Freeing a hand kept by a prosthesis is a hook (§6.11).
            let opts = PutOptions {
                allow_swap: out.moved.is_empty(),
                allow_combine,
                user: Some(user),
                ..PutOptions::default()
            };
            if !self.put_at(f, item, inv, index, opts) {
                break;
            }
            out.moved.push(item);
            if out.moved.len() as i32 >= max {
                break;
            }
        }
        out
    }

    /// Puts dragged items into a container in the world or gives them to a
    /// character (`inventory-hud.md` §8.5 step 3): each item in turn, stop
    /// at the first failure.
    pub fn put_into_target(
        &mut self,
        f: &dyn Facts,
        items: &[EntityId],
        target: InvId,
        user: EntityId,
    ) -> Vec<EntityId> {
        let mut moved = Vec::new();
        for &item in items {
            let ok = match self.inv(target).kind {
                Kind::Item(_) => {
                    self.inv(target)
                        .owner_item()
                        .is_none_or(|o| !f.refuses_combining(o))
                        && self.container_put(f, item, target, Some(user), PutOptions::default())
                }
                Kind::Character(_) => self.character_put(
                    f,
                    item,
                    target,
                    Some(user),
                    &[slot::ANY],
                    PutOptions::default(),
                ),
            };
            if !ok {
                break;
            }
            moved.push(item);
        }
        moved
    }

    // ---- sort and merge (inventory-hud.md §4.4) ----

    /// Sorts a container: stacks ordered by the first item's name
    /// (`name_of`), then larger stacks, then more contained items; each
    /// stack goes into the first empty slot that takes it, else the
    /// automatic put, else it is dropped.
    pub fn sort_container(
        &mut self,
        f: &dyn Facts,
        inv: InvId,
        name_of: &dyn Fn(EntityId) -> String,
    ) {
        let Some(i) = self.get(inv) else { return };
        if i.container().is_none() {
            return;
        }
        let mut stacks: Vec<Vec<EntityId>> =
            i.slots.iter().filter(|s| !s.is_empty()).cloned().collect();
        let contained = |s: &Self, x: EntityId| {
            s.owned_by(x)
                .iter()
                .map(|&o| s.inv(o).all_items().len())
                .sum::<usize>()
        };
        stacks.sort_by(|a, b| {
            name_of(a[0])
                .cmp(&name_of(b[0]))
                .then(b.len().cmp(&a.len()))
                .then(contained(self, b[0]).cmp(&contained(self, a[0])))
        });
        let n = self.inv(inv).slots.len();
        for k in 0..n {
            for item in self.inv(inv).slots[k].clone() {
                self.force_remove(item, inv, k);
            }
        }
        for stack in stacks {
            let first = stack[0];
            let slot = (0..n).find(|&k| {
                self.inv(inv).slots[k].is_empty() && self.container_can_put(f, first, inv, k, false)
            });
            for item in stack {
                let placed = match slot {
                    Some(k) => self.force_to_slot(f, item, inv, k),
                    None => false,
                };
                if placed {
                    continue;
                }
                let opts = PutOptions {
                    trigger_effects: false,
                    ..PutOptions::plain(None)
                };
                if !self.container_put(f, item, inv, None, opts) {
                    self.drop_item(f, item, None, true, false);
                }
            }
        }
        self.revision += 1;
    }

    /// Merges stacks: from the last slot down, each stack moves into the
    /// first earlier non-empty slot that takes its first item.
    pub fn merge_container(&mut self, f: &dyn Facts, inv: InvId) {
        let Some(i) = self.get(inv) else { return };
        if i.container().is_none() {
            return;
        }
        let n = i.slots.len();
        for k in (0..n).rev() {
            let stack = self.inv(inv).slots[k].clone();
            let Some(&first) = stack.first() else {
                continue;
            };
            let Some(target) = (0..k).find(|&j| {
                !self.inv(inv).slots[j].is_empty()
                    && self.container_can_put(f, first, inv, j, false)
            }) else {
                continue;
            };
            for item in stack {
                if !self.container_can_put(f, item, inv, target, false) {
                    break;
                }
                self.force_remove(item, inv, k);
                self.force_to_slot(f, item, inv, target);
            }
        }
        self.revision += 1;
    }
}

fn condition_fraction(f: &dyn Facts, item: EntityId) -> f32 {
    let max = f.max_condition(item);
    if max <= 0.0 || nearly_equal(max, 0.0) {
        0.0
    } else {
        (f.condition(item) / max).clamp(0.0, 1.0)
    }
}

// ---- the API the inventory interface calls ----

impl crate::sim::Simulation {
    /// Read-only access to the inventories with the world's facts.
    fn read_inventories<R>(&self, op: impl FnOnce(&Inventories, &dyn Facts) -> R) -> Option<R> {
        let world = self.world();
        let store = world.get_resource::<Inventories>()?;
        let f = super::ecs::EcsFacts::new(world)?;
        Some(op(store, &f))
    }

    /// The quick-action context of `character` from its interaction state
    /// (`inventory.md` §12.3): its selected item's first container (when
    /// it draws its inventory), its selected character's inventory, and the
    /// UI state the caller passes (`selector`: the controlled character
    /// that selected `character`; `open_equipped`: container items of open
    /// equipped sub-inventories by slot index).
    pub fn quick_context(
        &self,
        character: EntityId,
        selector: Option<EntityId>,
        open_equipped: &[EntityId],
        health_window_open: bool,
    ) -> QuickContext {
        let view = self.interaction(character);
        let store = self.inventories();
        let first_container = |item: EntityId| {
            store.and_then(|s| {
                s.owned_by(item)
                    .iter()
                    .copied()
                    .find(|&i| s.get(i).and_then(|x| x.container()).is_some())
            })
        };
        QuickContext {
            character,
            selected_container: view
                .as_ref()
                .and_then(|v| v.selected)
                .and_then(first_container)
                .filter(|&i| {
                    store
                        .and_then(|s| s.get(i))
                        .and_then(|x| x.container())
                        .is_some_and(|c| c.def.draw_inventory)
                }),
            selected_character: view
                .as_ref()
                .and_then(|v| v.selected_character)
                .and_then(|c| store.and_then(|s| s.character_inventory(c))),
            selector: selector.and_then(|c| store.and_then(|s| s.character_inventory(c))),
            health_window_open,
            open_equipped: open_equipped
                .iter()
                .filter_map(|&c| first_container(c))
                .collect(),
        }
    }

    /// The quick action `item` would run (`inventory.md` §12.3).
    pub fn quick_action_choice(
        &self,
        item: EntityId,
        flags: QuickFlags,
        ctx: &QuickContext,
    ) -> QuickAction {
        self.read_inventories(|s, f| s.quick_action_choice(f, item, flags, ctx))
            .unwrap_or(QuickAction::None)
    }

    /// Runs the quick action on `items` (`inventory.md` §12.3).
    pub fn quick_action(
        &mut self,
        items: &[EntityId],
        flags: QuickFlags,
        ctx: &QuickContext,
    ) -> QuickOutcome {
        self.with_inventories(|s, f| s.quick_action(f, items, flags, ctx))
            .unwrap_or_default()
    }

    /// The contained-state indicator value of an item's first container
    /// (`inventory-hud.md` §5.3).
    pub fn indicator_value(&self, container: EntityId) -> Option<f32> {
        self.read_inventories(|s, f| {
            let inv = s
                .owned_by(container)
                .iter()
                .copied()
                .find(|&i| s.get(i).and_then(|x| x.container()).is_some())?;
            Some(s.indicator_value(f, inv))
        })
        .flatten()
    }

    /// Drops a drag onto a slot (`inventory-hud.md` §8.5 step 5).
    pub fn drop_on_slot(
        &mut self,
        items: &[EntityId],
        inv: InvId,
        slot: usize,
        user: EntityId,
    ) -> SlotDropOutcome {
        self.with_inventories(|s, f| s.drop_on_slot(f, items, inv, slot, user))
            .unwrap_or_default()
    }

    /// Puts dragged items into a container item's first inventory or gives
    /// them to a character (`inventory-hud.md` §8.5 step 3).
    pub fn put_into_target(
        &mut self,
        items: &[EntityId],
        target: EntityId,
        user: EntityId,
    ) -> Vec<EntityId> {
        self.with_inventories(|s, f| {
            let inv = s.character_inventory(target).or_else(|| {
                s.owned_by(target)
                    .iter()
                    .copied()
                    .find(|&i| s.get(i).and_then(|x| x.container()).is_some())
            });
            match inv {
                Some(inv) => s.put_into_target(f, items, inv, user),
                None => Vec::new(),
            }
        })
        .unwrap_or_default()
    }

    /// Drops items to the floor (`inventory.md` §8.1, dropper = `dropper`);
    /// returns how many left their inventory.
    pub fn drop_items(&mut self, items: &[EntityId], dropper: Option<EntityId>) -> usize {
        items
            .iter()
            .filter(|&&i| self.drop_item(i, dropper))
            .count()
    }

    /// The inventory's own *can be put in slot* check (drop glow,
    /// `inventory-hud.md` §5.1 step 5).
    pub fn can_put_in_slot(&self, inv: InvId, slot: usize, item: EntityId) -> bool {
        self.read_inventories(|s, f| {
            s.get(inv).is_some_and(|i| slot < i.slots.len())
                && s.can_put_in_slot(f, item, inv, slot, false, false)
        })
        .unwrap_or(false)
    }

    /// Can an item's first container take `item` with the automatic put?
    pub fn container_can_take(&self, container: EntityId, item: EntityId) -> bool {
        self.read_inventories(|s, f| {
            s.owned_by(container)
                .iter()
                .copied()
                .find(|&i| s.get(i).and_then(|x| x.container()).is_some())
                .is_some_and(|inv| {
                    !f.refuses_combining(container) && s.container_find_slot(f, item, inv).is_some()
                })
        })
        .unwrap_or(false)
    }

    /// Can a character take `item` into a general slot (drag-and-drop
    /// give, `inventory-hud.md` §8.5 step 3)?
    pub fn character_can_take_any(&self, character: EntityId, item: EntityId) -> bool {
        self.read_inventories(|s, f| {
            s.character_inventory(character)
                .is_some_and(|inv| s.free_general_slot(f, item, inv, false).is_some())
        })
        .unwrap_or(false)
    }

    /// The max stack size of an item in an inventory (`inventory.md` §3.2),
    /// limited by the slot's limit when `slot` is given.
    pub fn stack_limit(&self, item: EntityId, inv: InvId, slot: Option<usize>) -> i32 {
        self.read_inventories(|s, f| {
            let def = f.def(item)?;
            s.get(inv)?;
            Some(match slot {
                Some(k) => s.slot_limit(f, def, inv, k),
                None => s.max_stack(f, def, inv),
            })
        })
        .flatten()
        .unwrap_or(1)
    }

    /// Is the item stuck in a hand (`inventory.md` §2.3)?
    pub fn stuck_in_hand(&self, item: EntityId) -> bool {
        self.read_inventories(|s, f| s.stuck_in_hand(f, item))
            .unwrap_or(false)
    }

    /// Sorts a container item's first inventory (`inventory-hud.md` §4.4).
    pub fn sort_container(&mut self, container: EntityId, name_of: &dyn Fn(EntityId) -> String) {
        self.with_inventories(|s, f| {
            if let Some(inv) = s.own(container) {
                s.sort_container(f, inv, name_of);
            }
        });
    }

    /// Merges the stacks of a container item's first inventory
    /// (`inventory-hud.md` §4.4).
    pub fn merge_container(&mut self, container: EntityId) {
        self.with_inventories(|s, f| {
            if let Some(inv) = s.own(container) {
                s.merge_container(f, inv);
            }
        });
    }
}
