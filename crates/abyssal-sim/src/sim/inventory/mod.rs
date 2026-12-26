// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Inventories: the slots of item containers and characters, the stacking
//! rules and the operations that move items between them.
//! Rules: `docs/specs/inventory.md` (§2–§9), `docs/specs/item-containers.md`
//! (§3–§8, §10).
//!
//! All inventories live in one [`Inventories`] resource, addressed by
//! [`InvId`], with one [`ItemLink`] per item that is or was inside one. The
//! operations read item facts (prefab data, condition, bodies, limbs)
//! through the [`Facts`] trait, so the same rules run on loaded records
//! (map load, before the ECS exists) and on the ECS world. What an operation
//! changes outside the inventories (bodies, equip state, status effects)
//! is reported as [`InventoryEvent`]s in order; the ECS layer applies the
//! body changes and keeps the rest as hooks for later systems.

mod character;
mod container;
mod ecs;
pub mod load;
mod player;
mod probes;
#[cfg(test)]
mod tests;

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::inventory::{
    ContainableDef, InventoryDef, ItemContainerDef, MAX_POSSIBLE_STACK_SIZE, PickableKind, slot,
};
use bevy_ecs::prelude::Resource;

use crate::EntityId;

pub use container::{
    ActiveEffect, ContainedEntry, ContainerState, EffectKind, SlotRule, prefab_fits_slot,
};
pub use ecs::{
    CharacterInventorySnapshot, ContainedPose, ContainedPoses, ContainerSnapshot, EcsFacts,
    InventoryDefs, InventoryHooks, InventorySnapshot, Placement, Placements, SlotSnapshot,
    TakeAmount, build, flush_events, refresh_positions, update_container,
};
pub(crate) use ecs::{
    contents_came, create_character_inventory, item_loaded_spawns, with_world_inventories,
};
pub use player::{QuickAction, QuickContext, QuickFlags, QuickOutcome, SlotDropOutcome};

/// The inventory snapshot of a world (empty without inventories).
pub fn ecs_snapshot(world: &bevy_ecs::world::World) -> std::sync::Arc<InventorySnapshot> {
    ecs::snapshot(world)
}

/// Tells mods what has happened to an item (`lua-mods.md` §4). The original asks
/// them before it equips something; here it has happened already, so their
/// answer changes nothing.
fn tell_mods(world: &mut bevy_ecs::world::World, event: &InventoryEvent) {
    use crate::sim::effects::Target;
    use crate::sim::scripting::{self, Arg, Moment};
    if world.contains_resource::<crate::sim::mod_components::ModComponents>() {
        let index = world.resource::<crate::sim::EntityIndex>();
        let of = match *event {
            InventoryEvent::Equipped {
                item, character, ..
            } => index.get(character).map(|c| (item, Moment::Equip(c))),
            InventoryEvent::Unequipped { item, character } => {
                index.get(character).map(|c| (item, Moment::Unequip(c)))
            }
            InventoryEvent::Dropped { item, dropper, .. } => {
                Some((item, Moment::Drop(dropper.and_then(|c| index.get(c)))))
            }
            _ => None,
        };
        if let Some((item, moment)) = of.and_then(|(i, m)| Some((index.get(i)?, m))) {
            crate::sim::mod_components::tell_all(world, item, moment);
        }
    }
    let (name, item, character) = match *event {
        InventoryEvent::Equipped {
            item, character, ..
        } => ("item.equip", item, Some(character)),
        InventoryEvent::Unequipped { item, character } => ("item.unequip", item, Some(character)),
        InventoryEvent::Dropped { item, dropper, .. } => ("item.drop", item, dropper),
        _ => return,
    };
    scripting::event(world, name, |world| {
        let index = world.resource::<crate::sim::EntityIndex>();
        let character = character.and_then(|c| index.get(c)).map(Target::Character);
        vec![
            Arg::from(index.get(item).map(Target::Item)),
            Arg::from(character),
        ]
    });
}

/// Registers the inventory systems: the items' own contained-state hooks
/// in the item stage and the snapshot cache at the end of the tick.
pub fn add_systems(schedule: &mut bevy_ecs::schedule::Schedule) {
    use bevy_ecs::prelude::IntoScheduleConfigs;
    schedule.add_systems((
        ecs::own_effect_hooks.in_set(crate::sim::TickSet::Items),
        ecs::update_snapshot_cache.in_set(crate::sim::TickSet::Deferred),
    ));
}

/// Index of an inventory in [`Inventories`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InvId(pub u32);

/// Who owns an inventory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// The `index`-th `ItemContainer` of an item.
    Item {
        /// The container item.
        item: EntityId,
        /// Index among the item's containers.
        index: usize,
    },
    /// A character.
    Character(EntityId),
}

/// The slot types and access flags of a character inventory (§6.1).
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterSlots {
    /// Slot type flags in slot order.
    pub types: Vec<u32>,
    /// `accessiblewhenalive`.
    pub accessible_when_alive: bool,
    /// `accessiblebyowner`.
    pub accessible_by_owner: bool,
}

/// What kind of inventory it is.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// An item container with its rules and runtime state.
    Item(Box<ContainerState>),
    /// A character inventory.
    Character(CharacterSlots),
}

/// One inventory (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Inventory {
    /// Owner.
    pub owner: Owner,
    /// Slots, each a stack in ascending condition order (§2.2).
    pub slots: Vec<Vec<EntityId>>,
    /// `locked` (§11).
    pub locked: bool,
    /// Extra stack size (≥ 0).
    pub extra_stack_size: i32,
    /// Allow swapping contained items (§4.7).
    pub allow_swapping: bool,
    /// Container or character data.
    pub kind: Kind,
}

impl Inventory {
    /// First slot containing `item`.
    pub fn find(&self, item: EntityId) -> Option<usize> {
        self.slots.iter().position(|s| s.contains(&item))
    }

    /// Every slot containing `item`.
    pub fn find_all(&self, item: EntityId) -> Vec<usize> {
        (0..self.slots.len())
            .filter(|&i| self.slots[i].contains(&item))
            .collect()
    }

    /// Contains `item` in any slot.
    pub fn contains(&self, item: EntityId) -> bool {
        self.slots.iter().any(|s| s.contains(&item))
    }

    /// All items (§2.4): slot order, stack order; character inventories
    /// list an item in several slots once.
    pub fn all_items(&self) -> Vec<EntityId> {
        let mut out = Vec::new();
        let dedup = matches!(self.kind, Kind::Character(_));
        for s in &self.slots {
            for &i in s {
                if !dedup || !out.contains(&i) {
                    out.push(i);
                }
            }
        }
        out
    }

    /// The container data of an item inventory.
    pub fn container(&self) -> Option<&ContainerState> {
        match &self.kind {
            Kind::Item(c) => Some(c),
            Kind::Character(_) => None,
        }
    }

    fn container_mut(&mut self) -> Option<&mut ContainerState> {
        match &mut self.kind {
            Kind::Item(c) => Some(c),
            Kind::Character(_) => None,
        }
    }

    /// Slot type of a character slot (`None` for item inventories).
    pub fn slot_type(&self, index: usize) -> Option<u32> {
        match &self.kind {
            Kind::Character(c) => c.types.get(index).copied(),
            Kind::Item(_) => None,
        }
    }

    /// Owner item of an item inventory.
    pub fn owner_item(&self) -> Option<EntityId> {
        match self.owner {
            Owner::Item { item, .. } => Some(item),
            Owner::Character(_) => None,
        }
    }

    /// Owner character of a character inventory.
    pub fn owner_character(&self) -> Option<EntityId> {
        match self.owner {
            Owner::Character(c) => Some(c),
            Owner::Item { .. } => None,
        }
    }
}

/// An item's inventory links (§2.3).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ItemLink {
    /// The inventory it is in.
    pub parent: Option<InvId>,
    /// The item owning the inventory it was last put into (cleared by
    /// dropping).
    pub container: Option<EntityId>,
    /// The last inventory it was put into.
    pub previous_parent: Option<InvId>,
    /// The character that picked it up / equips it.
    pub picker: Option<EntityId>,
    /// *On-inserted effects applied* (`item-containers.md` §6.1).
    pub inserted_effects_applied: bool,
}

/// Facts about items and characters the rules read.
pub trait Facts {
    /// Inventory data of the item's prefab.
    fn def(&self, item: EntityId) -> Option<&InventoryDef>;
    /// The item's tags: the instance's `Tags`, else the prefab's.
    fn tags(&self, item: EntityId) -> &[String] {
        self.def(item).map_or(&[], |d| d.tags.as_slice())
    }
    /// Current condition.
    fn condition(&self, item: EntityId) -> f32;
    /// Maximum condition (the prefab's unless the instance changes it).
    fn max_condition(&self, item: EntityId) -> f32 {
        self.def(item).map_or(100.0, |d| d.max_condition)
    }
    /// `Quality` level (0 without the component).
    fn quality(&self, _item: EntityId) -> i32 {
        0
    }
    /// The item has a free physics body when it is in no inventory (not
    /// attached to a wall, not a connected wire).
    fn loose_body(&self, item: EntityId) -> bool;
    /// The character still has that hand limb (§6.4 a).
    fn has_hand(&self, _character: EntityId, _right: bool) -> bool {
        true
    }
    /// The character still has an intact limb of this type (§6.3).
    fn has_intact_limb(&self, _character: EntityId, _limb: &str) -> bool {
        false
    }
    /// What talents add to the stacks of a character's inventory for an
    /// item, or make of the extra size inside an item (`base`, §3.2).
    fn extra_stack(&self, _owner: Owner, _def: &InventoryDef, base: i32) -> i32 {
        base
    }
    /// Nothing is put into the item by combining (`item-containers.md` §5.3
    /// step 4): genes, planters that do not stand anywhere.
    fn refuses_combining(&self, _item: EntityId) -> bool {
        false
    }
    /// The character has character info (§3.2).
    fn has_character_info(&self, _character: EntityId) -> bool {
        false
    }
}

/// What an operation changed outside the inventories, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum InventoryEvent {
    /// Placed into a slot: its body is disabled (§4.5 step 7).
    Placed {
        /// Item.
        item: EntityId,
        /// Inventory.
        inv: InvId,
        /// Slot.
        slot: usize,
    },
    /// Removed from an inventory (§4.6).
    Removed {
        /// Item.
        item: EntityId,
        /// Inventory.
        inv: InvId,
    },
    /// Dropped (§8.1): body enabled, moved to the dropper when asked.
    Dropped {
        /// Item.
        item: EntityId,
        /// Dropper.
        dropper: Option<EntityId>,
        /// Move the body to the dropper.
        set_transform: bool,
        /// It was held in the left hand only (dropped at the left hand,
        /// `inventory.md` §8.3).
        left_hand: bool,
    },
    /// Equipped by a character (§6.9).
    Equipped {
        /// Item.
        item: EntityId,
        /// Character.
        character: EntityId,
        /// Equip effects disabled (no user).
        disable_effects: bool,
    },
    /// Unequipped (§6.9).
    Unequipped {
        /// Item.
        item: EntityId,
        /// Character.
        character: EntityId,
    },
    /// A contained-item status effect of a container (hook,
    /// `item-containers.md` §6).
    ContainedEffect {
        /// Container item.
        container: EntityId,
        /// Its component index.
        component: usize,
        /// The contained item.
        contained: EntityId,
        /// Effect type.
        kind: EffectKind,
        /// Which containable list (`None` = main, `Some(k)` = sub-container
        /// k), entry and effect.
        effect: (Option<usize>, usize, usize),
        /// Time step.
        dt: f32,
    },
    /// An item's own `OnContained` / `OnNotContained` effects ran (hook,
    /// §6.3).
    OwnEffect {
        /// Item.
        item: EntityId,
        /// `OnContained` (else `OnNotContained`).
        contained: bool,
        /// Owner of the character parent inventory.
        character: Option<EntityId>,
    },
    /// `setactive` containables switched (hook, §5.5).
    SetContainedActive {
        /// The contained item.
        item: EntityId,
        /// New state.
        active: bool,
    },
    /// Condition changed by combining (§9.2).
    SetCondition {
        /// Item.
        item: EntityId,
        /// New condition.
        value: f32,
    },
    /// The item is consumed and queued for removal (§9.2).
    RemoveItem {
        /// Item.
        item: EntityId,
    },
    /// An item entered a character inventory from another inventory or the
    /// floor, or reached one inside a container (`ItemTaken`,
    /// `ai-human.md` §6.7): the user of the put is the taker.
    Taken {
        /// Item.
        item: EntityId,
        /// The character that put it there.
        user: EntityId,
    },
    /// `OnPicked` effects (hook, §7.3).
    Picked {
        /// Item.
        item: EntityId,
        /// Picker.
        character: EntityId,
    },
    /// A `spawnwithid` item to create (hook for the entity spawner,
    /// `item-containers.md` §9.2).
    SpawnRequest {
        /// Container item.
        container: EntityId,
        /// Container index.
        index: usize,
        /// Prefab identifier.
        identifier: String,
    },
    /// Auto-injection of contained items into a character (hook, §7.2).
    AutoInject {
        /// Injected item.
        item: EntityId,
        /// Character.
        character: EntityId,
    },
    /// A rule-protected state was violated (internal error reported, the
    /// insertion refused, §2.2).
    InternalError {
        /// What happened.
        message: String,
    },
}

/// Options of a put into a given slot (§4.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PutOptions {
    /// Allow swapping with the occupant.
    pub allow_swap: bool,
    /// Allow combining with the occupant.
    pub allow_combine: bool,
    /// The character doing it.
    pub user: Option<EntityId>,
    /// Skip the condition class rule.
    pub ignore_condition: bool,
    /// Trigger `OnInserted` effects.
    pub trigger_effects: bool,
    /// Move items stuck in a hand.
    pub ignore_stuck: bool,
    /// Allow replacing an intact limb with a prosthetic.
    pub allow_replace_limb: bool,
}

impl Default for PutOptions {
    fn default() -> Self {
        Self {
            allow_swap: true,
            allow_combine: true,
            user: None,
            ignore_condition: false,
            trigger_effects: true,
            ignore_stuck: false,
            allow_replace_limb: false,
        }
    }
}

impl PutOptions {
    /// No swapping, no combining (state application, swap internals).
    pub fn plain(user: Option<EntityId>) -> Self {
        Self {
            allow_swap: false,
            allow_combine: false,
            user,
            ..Self::default()
        }
    }
}

/// "Nearly equal" float comparison (`inventory.md` §3.3).
// Matches original behaviour: relative epsilon 1e-4 with the zero cases.
pub fn nearly_equal(a: f32, b: f32) -> bool {
    const EPS: f32 = 1e-4;
    if a == b {
        return true;
    }
    let diff = (a - b).abs();
    if a == 0.0 || b == 0.0 {
        return diff < EPS;
    }
    let sum = a.abs() + b.abs();
    if sum < EPS {
        return true;
    }
    diff / sum < EPS
}

/// All inventories and item links.
#[derive(Resource, Debug, Default, Clone)]
pub struct Inventories {
    invs: Vec<Inventory>,
    by_owner: HashMap<EntityId, Vec<InvId>>,
    links: HashMap<EntityId, ItemLink>,
    char_invs: Vec<InvId>,
    /// Events of the operations run since the last drain.
    pub events: Vec<InventoryEvent>,
    /// Map-load restoring state (suppresses `OnInserted`,
    /// `item-containers.md` §10.2).
    pub restoring: bool,
    /// Bumped by every change of slot contents.
    pub revision: u64,
    /// Per character, the items in the order they were last equipped
    /// (§6.9): worn sprites attach to limbs in this order
    /// (`character-rendering.md` §5.5 step 4). May hold items no longer
    /// in the inventory; readers filter.
    equip_order: HashMap<EntityId, Vec<EntityId>>,
}

impl Inventories {
    /// Number of inventories.
    pub fn len(&self) -> usize {
        self.invs.len()
    }

    /// No inventories.
    pub fn is_empty(&self) -> bool {
        self.invs.is_empty()
    }

    /// Every inventory with its id, in creation order.
    pub fn iter(&self) -> impl Iterator<Item = (InvId, &Inventory)> {
        self.invs
            .iter()
            .enumerate()
            .map(|(i, inv)| (InvId(i as u32), inv))
    }

    /// An inventory.
    pub fn get(&self, id: InvId) -> Option<&Inventory> {
        self.invs.get(id.0 as usize)
    }

    fn inv(&self, id: InvId) -> &Inventory {
        &self.invs[id.0 as usize]
    }

    /// Locks or unlocks an inventory (§11; fabricators lock theirs while
    /// working). Unknown inventories are ignored.
    pub fn set_locked(&mut self, id: InvId, locked: bool) {
        if let Some(i) = self.invs.get_mut(id.0 as usize) {
            i.locked = locked;
            self.revision += 1;
        }
    }

    fn inv_mut(&mut self, id: InvId) -> &mut Inventory {
        &mut self.invs[id.0 as usize]
    }

    /// The item's own inventories (one per container) or the character's.
    pub fn owned_by(&self, owner: EntityId) -> &[InvId] {
        self.by_owner.get(&owner).map_or(&[], Vec::as_slice)
    }

    /// Detaches the inventories an item owns (the item left the game): they
    /// stay in the store, emptied and owned by the null entity, so a later
    /// item with the same id starts without them.
    pub fn retire_owned(&mut self, item: EntityId) {
        let Some(list) = self.by_owner.remove(&item) else {
            return;
        };
        self.char_invs.retain(|i| !list.contains(i));
        for inv in list {
            if let Some(i) = self.invs.get_mut(inv.0 as usize) {
                for s in &mut i.slots {
                    s.clear();
                }
                match &mut i.owner {
                    Owner::Item { item: owner, .. } | Owner::Character(owner) => {
                        *owner = EntityId::NULL;
                    }
                }
            }
        }
        self.links.remove(&item);
        self.revision += 1;
    }

    /// The item's first own inventory.
    pub fn own(&self, item: EntityId) -> Option<InvId> {
        self.owned_by(item)
            .first()
            .copied()
            .filter(|&i| self.inv(i).owner_item() == Some(item))
    }

    /// A character's inventory.
    pub fn character_inventory(&self, character: EntityId) -> Option<InvId> {
        self.owned_by(character)
            .iter()
            .copied()
            .find(|&i| self.inv(i).owner_character() == Some(character))
    }

    /// An item's links.
    pub fn link(&self, item: EntityId) -> ItemLink {
        self.links.get(&item).copied().unwrap_or_default()
    }

    fn link_mut(&mut self, item: EntityId) -> &mut ItemLink {
        self.links.entry(item).or_default()
    }

    /// The inventory the item is in.
    pub fn parent(&self, item: EntityId) -> Option<InvId> {
        self.link(item).parent
    }

    /// The item owning the item's parent inventory (container link, §2.3).
    pub fn container_of(&self, item: EntityId) -> Option<EntityId> {
        self.link(item).container
    }

    /// The outermost container item (§1). A chain that loops gives `None`.
    pub fn root_container(&self, item: EntityId) -> Option<EntityId> {
        let mut current = self.link(item).container?;
        let mut steps = 0;
        while let Some(next) = self.link(current).container {
            if next == item || steps > 64 {
                return None;
            }
            current = next;
            steps += 1;
        }
        Some(current)
    }

    /// The nearest character inventory among the item's ancestors.
    pub fn owning_character_inventory(&self, item: EntityId) -> Option<InvId> {
        let mut current = item;
        for _ in 0..64 {
            let parent = self.parent(current)?;
            match self.inv(parent).owner {
                Owner::Character(_) => return Some(parent),
                Owner::Item { item, .. } => current = item,
            }
        }
        None
    }

    fn push(&mut self, event: InventoryEvent) {
        self.events.push(event);
    }

    /// Creates a character inventory.
    pub fn create_character(&mut self, character: EntityId, slots: CharacterSlots) -> InvId {
        let id = InvId(self.invs.len() as u32);
        self.invs.push(Inventory {
            owner: Owner::Character(character),
            slots: vec![Vec::new(); slots.types.len()],
            locked: false,
            extra_stack_size: 0,
            allow_swapping: true,
            kind: Kind::Character(slots),
        });
        self.by_owner.entry(character).or_default().push(id);
        self.char_invs.push(id);
        id
    }

    /// Creates the inventory of an item container. `upgrades` are the
    /// legacy upgrades that apply to the instance (`submarine-format.md`
    /// §8.3); `extra_stack_size` is the saved `ExtraStackSize`.
    pub fn create_container(
        &mut self,
        item: EntityId,
        index: usize,
        def: &ItemContainerDef,
        upgrades: &[&abyssal_content::prefabs::inventory::ContainerUpgrade],
        extra_stack_size: i32,
    ) -> InvId {
        let state = ContainerState::new(def, index, upgrades);
        let id = InvId(self.invs.len() as u32);
        self.invs.push(Inventory {
            owner: Owner::Item { item, index },
            slots: vec![Vec::new(); state.rules.len()],
            locked: false,
            extra_stack_size: extra_stack_size.max(0),
            allow_swapping: def.allow_swapping_contained_items,
            kind: Kind::Item(Box::new(state)),
        });
        self.by_owner.entry(item).or_default().push(id);
        id
    }

    // ---- stack sizes and slot checks (§3) ----

    /// Max stack size of a prefab in an inventory (§3.2).
    pub fn max_stack(&self, f: &dyn Facts, def: &InventoryDef, inv: InvId) -> i32 {
        let i = self.inv(inv);
        let extra = f.extra_stack(i.owner, def, i.extra_stack_size);
        let base = match i.owner {
            Owner::Character(_) if def.max_stack_size_character > 0 => def.max_stack_size_character,
            Owner::Item { item, .. } if f.def(item).is_some_and(InventoryDef::is_carried) => {
                if def.max_stack_size_holdable > 0 {
                    def.max_stack_size_holdable
                } else if def.max_stack_size_character > 0 {
                    def.max_stack_size_character
                } else {
                    def.max_stack_size
                }
            }
            _ => def.max_stack_size,
        };
        if base == 1 {
            1
        } else {
            (base + extra.max(0)).min(MAX_POSSIBLE_STACK_SIZE)
        }
    }

    /// The effective limit of a slot: §3.2, and in item inventories the
    /// container's slot limit too.
    pub fn slot_limit(&self, f: &dyn Facts, def: &InventoryDef, inv: InvId, slot: usize) -> i32 {
        let base = self.max_stack(f, def, inv);
        match self.inv(inv).container() {
            Some(c) => c.rules.get(slot).map_or(base, |r| base.min(r.max_stack)),
            None => base,
        }
    }

    /// The self-containment guard (§4.1): putting `item` into `inv` would
    /// make it contain itself.
    pub fn self_containing(&self, item: EntityId, inv: InvId) -> bool {
        let mut owner = self.inv(inv).owner_item();
        for _ in 0..64 {
            let Some(o) = owner else {
                return false;
            };
            if o == item {
                return true;
            }
            owner = self
                .parent(o)
                .and_then(|p| self.get(p))
                .and_then(Inventory::owner_item);
        }
        true
    }

    fn full_condition(f: &dyn Facts, item: EntityId) -> bool {
        nearly_equal(f.condition(item), f.max_condition(item))
    }

    /// The slot-level check (§3.4).
    pub fn slot_accepts(
        &self,
        f: &dyn Facts,
        inv: InvId,
        slot: usize,
        item: EntityId,
        ignore_condition: bool,
    ) -> bool {
        let Some(stack) = self.inv(inv).slots.get(slot) else {
            return false;
        };
        let Some(&first) = stack.first() else {
            return true;
        };
        if !ignore_condition {
            let ok = if Self::full_condition(f, item) {
                stack.iter().all(|&s| Self::full_condition(f, s))
            } else if nearly_equal(f.condition(item), 0.0) {
                stack.iter().all(|&s| nearly_equal(f.condition(s), 0.0))
            } else {
                false
            };
            if !ok {
                return false;
            }
        }
        if f.quality(item) != f.quality(first) {
            return false;
        }
        let (Some(def), Some(first_def)) = (f.def(item), f.def(first)) else {
            return false;
        };
        def.identifier.eq_ignore_ascii_case(&first_def.identifier)
            && (stack.len() as i32) < self.max_stack(f, def, inv)
    }

    /// The inventory's own *can be put in slot*: IC §5.1 for item
    /// inventories, §6.3 for characters.
    pub fn can_put_in_slot(
        &self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        slot: usize,
        ignore_condition: bool,
        allow_replace_limb: bool,
    ) -> bool {
        match self.inv(inv).kind {
            Kind::Item(_) => self.container_can_put(f, item, inv, slot, ignore_condition),
            Kind::Character(_) => {
                self.character_can_put(f, item, inv, slot, ignore_condition, allow_replace_limb)
            }
        }
    }

    /// The item sits in a hand slot of a character inventory (held).
    pub fn in_hand_slot(&self, item: EntityId) -> bool {
        let Some(parent) = self.parent(item) else {
            return false;
        };
        let inv = self.inv(parent);
        inv.owner_character().is_some()
            && inv.slots.iter().enumerate().any(|(i, s)| {
                s.contains(&item) && inv.slot_type(i).is_some_and(|t| t & slot::HANDS != 0)
            })
    }

    /// The item is held by the character owning its parent inventory and
    /// a holdable of it cannot be unheld (§2.3).
    pub fn stuck_in_hand(&self, f: &dyn Facts, item: EntityId) -> bool {
        let Some(def) = f.def(item) else {
            return false;
        };
        if !def
            .pickables
            .iter()
            .any(|p| p.kind == PickableKind::Holdable && !p.can_be_unheld)
        {
            return false;
        }
        let Some(parent) = self.parent(item) else {
            return false;
        };
        let inv = self.inv(parent);
        inv.owner_character().is_some()
            && inv.slots.iter().enumerate().any(|(i, s)| {
                s.contains(&item) && inv.slot_type(i).is_some_and(|t| t & slot::HANDS != 0)
            })
    }

    // ---- core moves (§2.2, §4.5, §4.6, §4.8) ----

    /// Inserts into a slot keeping ascending condition (§2.2). A different
    /// prefab or an overfull stack is an internal error: refused.
    fn slot_insert(&mut self, f: &dyn Facts, inv: InvId, slot: usize, item: EntityId) -> bool {
        let Some(stack) = self.inv(inv).slots.get(slot) else {
            return false;
        };
        if stack.contains(&item) {
            return true;
        }
        if let Some(&first) = stack.first() {
            let same = match (f.def(item), f.def(first)) {
                (Some(a), Some(b)) => a.identifier.eq_ignore_ascii_case(&b.identifier),
                _ => false,
            };
            let max = f.def(item).map_or(1, |d| self.max_stack(f, d, inv));
            if !same || stack.len() as i32 + 1 > max {
                let message = format!(
                    "refused to stack item {} into slot {slot} of inventory {} ({} items)",
                    item.0,
                    inv.0,
                    stack.len()
                );
                tracing::error!("{message}");
                self.push(InventoryEvent::InternalError { message });
                return false;
            }
        }
        let c = f.condition(item);
        let index = stack
            .iter()
            .position(|&s| f.condition(s) > c)
            .unwrap_or(stack.len());
        self.inv_mut(inv).slots[slot].insert(index, item);
        self.revision += 1;
        true
    }

    fn set_parent(&mut self, item: EntityId, inv: Option<InvId>) {
        let container = inv.and_then(|i| self.inv(i).owner_item());
        let link = self.link_mut(item);
        link.parent = inv;
        if let Some(i) = inv {
            link.container = container;
            link.previous_parent = Some(i);
        }
    }

    /// Place (§4.5): optionally removes the item from where it was (drop
    /// without moving the body), appends it to the slot and links it.
    fn place(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        slot: usize,
        user: Option<EntityId>,
        remove_previous: bool,
    ) -> bool {
        if slot >= self.inv(inv).slots.len() {
            tracing::error!("place: slot {slot} out of range in inventory {}", inv.0);
            return false;
        }
        let prev_parent = self.parent(item);
        let prev_owner = self.owning_character_inventory(item);
        if remove_previous {
            self.drop_item(f, item, user, false, true);
            if let Some(p) = self.parent(item) {
                self.remove(f, item, p);
            }
        }
        if !self.slot_insert(f, inv, slot, item) {
            return false;
        }
        self.set_parent(item, Some(inv));
        self.push(InventoryEvent::Placed { item, inv, slot });
        // `ItemTaken` (`ai-human.md` §6.7): into a character inventory from
        // elsewhere; or into a container whose character inventory differs
        // from the item's previous direct parent (the original compares
        // with the direct parent, a quirk kept here).
        if let Some(user) = user {
            let taken = match self.inv(inv).owner {
                Owner::Character(_) => prev_parent != Some(inv) && prev_owner != Some(inv),
                Owner::Item { .. } => self
                    .owning_character_inventory(item)
                    .is_some_and(|c| Some(c) != prev_parent),
            };
            if taken {
                self.push(InventoryEvent::Taken { item, user });
            }
        }
        true
    }

    /// Remove (§4.6): from every slot of `inv`; parent cleared (container
    /// link kept); item inventories run the removal handler.
    pub fn remove(&mut self, f: &dyn Facts, item: EntityId, inv: InvId) {
        let mut changed = false;
        for s in &mut self.inv_mut(inv).slots {
            let before = s.len();
            s.retain(|&i| i != item);
            changed |= s.len() != before;
        }
        if changed {
            self.revision += 1;
        }
        if self.parent(item) == Some(inv) {
            self.link_mut(item).parent = None;
        }
        if matches!(self.inv(inv).kind, Kind::Item(_)) {
            self.removal_handler(f, item, inv);
        }
        self.push(InventoryEvent::Removed { item, inv });
    }

    /// Force to slot (§4.8): appends (stack checks of §2.2 apply) and links,
    /// nothing else.
    pub fn force_to_slot(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        slot: usize,
    ) -> bool {
        if !self.slot_insert(f, inv, slot, item) {
            return false;
        }
        self.set_parent(item, Some(inv));
        true
    }

    /// Force remove from one slot (§4.8).
    pub fn force_remove(&mut self, item: EntityId, inv: InvId, slot: usize) {
        if let Some(s) = self.inv_mut(inv).slots.get_mut(slot) {
            s.retain(|&i| i != item);
            self.revision += 1;
        }
    }

    fn slot_remove(&mut self, inv: InvId, slot: usize, item: EntityId) {
        self.force_remove(item, inv, slot);
    }

    // ---- put into a slot (§4.4) and swap (§4.7) ----

    /// Put into a given slot with the inventory's own rules: IC §5.2 for
    /// item inventories, §6.6 for characters.
    pub fn put_at(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        slot: usize,
        opts: PutOptions,
    ) -> bool {
        match self.inv(inv).kind {
            Kind::Item(_) => self.container_put_at(f, item, inv, slot, opts),
            Kind::Character(_) => self.character_put_at(f, item, inv, slot, opts),
        }
    }

    /// The generic put into a slot (§4.4).
    fn generic_put_at(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        slot: usize,
        opts: PutOptions,
    ) -> bool {
        for _ in 0..8 {
            if slot >= self.inv(inv).slots.len() {
                tracing::error!("put: slot {slot} out of range in inventory {}", inv.0);
                return false;
            }
            if !opts.ignore_stuck && self.stuck_in_hand(f, item) {
                return false;
            }
            let occupant = self.inv(inv).slots[slot].first().copied();
            if let Some(target) = occupant
                && opts.allow_combine
                && self.combine(f, target, item, opts.user)
            {
                if self.inv(inv).slots[slot].is_empty() {
                    continue;
                }
                return true;
            }
            if self.can_put_in_slot(
                f,
                item,
                inv,
                slot,
                opts.ignore_condition,
                opts.allow_replace_limb,
            ) {
                return self.place(f, item, inv, slot, opts.user, true);
            }
            let Some(target) = occupant else {
                return false;
            };
            if self.parent(item).is_none() || !opts.allow_swap {
                return false;
            }
            // (a) Swap into the occupant's own single-item slot.
            if let Some(own) = self.own(target)
                && !self.inv(own).contains(item)
                && self
                    .inv(own)
                    .container()
                    .and_then(|c| c.rules.first())
                    .is_some_and(|r| r.max_stack == 1)
                && self.swap(f, own, 0, item, opts.user, false, opts.trigger_effects)
            {
                return true;
            }
            // (b) Swap here, whole stack, then one item.
            return self.swap(f, inv, slot, item, opts.user, true, opts.trigger_effects)
                || self.swap(f, inv, slot, item, opts.user, false, opts.trigger_effects);
        }
        false
    }

    /// Is any of `slots` of `inv` a health-interface slot holding `item`?
    fn in_health_slot(&self, inv: InvId, item: EntityId) -> bool {
        let i = self.inv(inv);
        i.slots.iter().enumerate().any(|(k, s)| {
            s.contains(&item)
                && i.slot_type(k)
                    .is_some_and(|t| t & slot::HEALTH_INTERFACE_SLOTS != 0)
        })
    }

    /// Swap (§4.7) of the moved item (or its whole stack) with the stack in
    /// `target` of `inv`. Leftovers of a whole-stack drop-on-swap go back to
    /// their source slot (decision D1, §19.1).
    #[allow(clippy::too_many_arguments)]
    fn swap(
        &mut self,
        f: &dyn Facts,
        inv: InvId,
        target: usize,
        moved: EntityId,
        user: Option<EntityId>,
        whole_stack: bool,
        trigger: bool,
    ) -> bool {
        let Some(other) = self.parent(moved) else {
            return false;
        };
        let Some(stack) = self.inv(inv).slots.get(target).cloned() else {
            return false;
        };
        if stack.is_empty()
            || stack.iter().any(|&i| self.stuck_in_hand(f, i))
            || !self.inv(inv).allow_swapping
        {
            return false;
        }
        // 1. Source slot.
        let other_is_char = self.inv(other).owner_character().is_some();
        let mut equipped = false;
        let mut source = None;
        if other_is_char {
            if self.in_health_slot(other, moved) {
                return false;
            }
            let o = self.inv(other);
            for k in 0..o.slots.len() {
                if !o.slots[k].contains(&moved) {
                    continue;
                }
                if o.slot_type(k) == Some(slot::ANY) {
                    source = Some(k);
                    break;
                }
                equipped = true;
            }
            if source.is_none() {
                source = o.find(moved);
            }
        } else {
            source = self.inv(other).find(moved);
        }
        let Some(source) = source else {
            tracing::error!("swap: item {} is not in its parent inventory", moved.0);
            return false;
        };
        // 2–3. Displaced items.
        let displaced: Vec<EntityId> = if whole_stack {
            stack.clone()
        } else {
            vec![stack[0]]
        };
        if other_is_char && displaced.iter().any(|&d| self.in_health_slot(other, d)) {
            return false;
        }
        // 4. Displaced out of this inventory (slot level).
        let n = self.inv(inv).slots.len();
        if whole_stack {
            for k in 0..n {
                if displaced.iter().any(|d| self.inv(inv).slots[k].contains(d)) {
                    self.inv_mut(inv).slots[k].clear();
                }
            }
        } else {
            for k in 0..n {
                self.slot_remove(inv, k, displaced[0]);
            }
        }
        // 5. Moved items out of the other inventory (slot level).
        let moved_items: Vec<EntityId> = if whole_stack {
            match self.inv(other).find(moved) {
                Some(k) => std::mem::take(&mut self.inv_mut(other).slots[k]),
                None => vec![moved],
            }
        } else {
            self.slot_remove(other, source, moved);
            vec![moved]
        };
        self.revision += 1;
        let mut distinct: Vec<EntityId> = Vec::new();
        for &m in &moved_items {
            if !distinct.contains(&m) {
                distinct.push(m);
            }
        }
        let plain = PutOptions {
            trigger_effects: trigger,
            ..PutOptions::plain(user)
        };
        // 6. Attempt.
        let put_moved = |s: &mut Self| distinct.iter().all(|&m| s.put_at(f, m, inv, target, plain));
        let put_displaced = |s: &mut Self| {
            let mut ok = displaced
                .iter()
                .all(|&d| s.put_at(f, d, other, source, plain));
            if !ok && displaced.len() == 1 {
                ok = s.put_auto(f, displaced[0], other, user, Some(&[slot::ANY]), plain);
            }
            ok
        };
        // Equipped sources put the moved items first, others the displaced.
        let steps = if equipped {
            [true, false]
        } else {
            [false, true]
        };
        let mut success = steps.iter().all(|&moved_step| {
            if moved_step {
                put_moved(self)
            } else {
                put_displaced(self)
            }
        });
        if !success
            && !equipped
            && displaced.len() == 1
            && let (Some(dd), Some(md)) = (f.def(displaced[0]), f.def(moved))
            && dd.allows_dropping_on_swap_with(&md.identifier, f.tags(moved))
        {
            let d = displaced[0];
            let holder = self
                .inv(inv)
                .owner_item()
                .and_then(|o| self.parent(o))
                .filter(|&p| self.inv(p).owner_character().is_some());
            let kept = holder.is_some_and(|h| {
                self.put_auto(f, d, h, user, Some(&[slot::ANY]), PutOptions::plain(user))
            });
            if !kept {
                self.drop_item(f, d, user, true, false);
            }
            let mut placed = None;
            for &m in &distinct {
                if self.put_at(f, m, inv, target, plain) {
                    placed = Some(m);
                    break;
                }
            }
            if let Some(first) = placed {
                success = true;
                // D1: the rest of a whole stack goes back to its source slot.
                for &m in moved_items.iter().filter(|&&m| m != first) {
                    if self.parent(m) == Some(other) && !self.inv(other).contains(m) {
                        tracing::info!(
                            "swap: item {} returned to slot {source} of inventory {} (drop on swap)",
                            m.0,
                            other.0
                        );
                        self.force_to_slot(f, m, other, source);
                    }
                }
            }
        }
        if success {
            return true;
        }
        // 8. Restore.
        let n_this = self.inv(inv).slots.len();
        let n_other = self.inv(other).slots.len();
        if whole_stack {
            for &m in &moved_items {
                for k in 0..n_this {
                    self.slot_remove(inv, k, m);
                }
            }
            for &d in &displaced {
                for k in 0..n_other {
                    self.slot_remove(other, k, d);
                }
            }
        } else {
            for k in 0..n_this {
                if self.inv(inv).slots[k].contains(&moved) {
                    self.slot_remove(inv, k, displaced[0]);
                    self.slot_remove(inv, k, moved);
                }
            }
            for k in 0..n_other {
                if self.inv(other).slots[k].contains(&displaced[0]) {
                    self.slot_remove(other, k, displaced[0]);
                    self.slot_remove(other, k, moved);
                }
            }
        }
        let back = PutOptions {
            ignore_condition: true,
            trigger_effects: false,
            ..PutOptions::plain(user)
        };
        let put_back = |s: &mut Self, items: &[EntityId], to: InvId, at: usize| {
            for &i in items {
                if !s.put_at(f, i, to, at, back) && !s.inv(to).slots[at].contains(&i) {
                    s.force_to_slot(f, i, to, at);
                }
            }
        };
        if equipped {
            put_back(self, &displaced, inv, target);
            put_back(self, &moved_items, other, source);
        } else {
            put_back(self, &moved_items, other, source);
            put_back(self, &displaced, inv, target);
        }
        false
    }

    // ---- automatic put, drop, combine ----

    /// Put automatically: IC §5.2 for item inventories (the combination
    /// list is ignored), §6.4 for characters (`None` = the item's allowed
    /// slots).
    pub fn put_auto(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        inv: InvId,
        user: Option<EntityId>,
        combinations: Option<&[u32]>,
        opts: PutOptions,
    ) -> bool {
        match self.inv(inv).kind {
            Kind::Item(_) => self.container_put(f, item, inv, user, opts),
            Kind::Character(_) => {
                let list = match combinations {
                    Some(c) => c.to_vec(),
                    None => f
                        .def(item)
                        .map(InventoryDef::allowed_slots)
                        .unwrap_or_default(),
                };
                self.character_put(f, item, inv, user, &list, opts)
            }
        }
    }

    /// Drop (§8.1). `set_transform` moves the body to the dropper.
    pub fn drop_item(
        &mut self,
        f: &dyn Facts,
        item: EntityId,
        dropper: Option<EntityId>,
        set_transform: bool,
        ignore_stuck: bool,
    ) {
        if !ignore_stuck && self.stuck_in_hand(f, item) {
            return;
        }
        // `holdable.md` §10: decided while the item is still in the slots;
        // any left-hand slot → the left hand (two-handed items too).
        let left_hand = self.link(item).picker.or(dropper).is_some_and(|ch| {
            self.character_inventory(ch)
                .and_then(|inv| self.get(inv))
                .is_some_and(|i| {
                    i.slots
                        .iter()
                        .enumerate()
                        .any(|(k, s)| s.contains(&item) && i.slot_type(k) == Some(slot::LEFT_HAND))
                })
        });
        self.push(InventoryEvent::Dropped {
            item,
            dropper,
            set_transform,
            left_hand,
        });
        // Component drop hooks: the picker unequips and loses the item.
        let link = self.link(item);
        let picker = link.picker.or(dropper);
        if let Some(p) = link.picker {
            self.push(InventoryEvent::Unequipped { item, character: p });
        }
        if let Some(ch) = picker
            && let Some(ci) = self.character_inventory(ch)
            && self.parent(item) == Some(ci)
        {
            self.remove(f, item, ci);
        }
        self.link_mut(item).picker = None;
        // The container hooks of the dropped item (§5.5 drop rule).
        for own in self.owned_by(item).to_vec() {
            self.set_contained_active(f, own, false);
            if let Some(c) = self.inv_mut(own).container_mut() {
                c.active = true;
                c.positions_dirty = true;
            }
        }
        if let Some(c) = self.link(item).container {
            if let Some(first) = self.own(c)
                && self.inv(first).contains(item)
            {
                self.remove(f, item, first);
            }
            self.link_mut(item).container = None;
        }
        if let Some(p) = self.parent(item) {
            self.remove(f, item, p);
        }
    }

    /// Combine `moved` into `target` (§9): every component of the target
    /// is asked in component order.
    pub fn combine(
        &mut self,
        f: &dyn Facts,
        target: EntityId,
        moved: EntityId,
        user: Option<EntityId>,
    ) -> bool {
        if target == moved {
            return false;
        }
        let Some(def) = f.def(target) else {
            return false;
        };
        let mut parts: Vec<(usize, Option<usize>, bool)> = def
            .combinable
            .iter()
            .map(|&(c, remove)| (c, None, remove))
            .collect();
        let owned = self.owned_by(target).to_vec();
        for (k, c) in def.containers.iter().enumerate() {
            parts.push((c.component, Some(k), false));
        }
        parts.sort_by_key(|p| p.0);
        let mut accepted = false;
        for (_, container, remove) in parts {
            accepted |= match container {
                Some(k) => owned
                    .get(k)
                    .is_some_and(|&inv| self.combine_into_container(f, inv, moved, user)),
                None => self.generic_combine(f, target, moved, remove),
            };
        }
        accepted
    }

    /// Generic condition combining (§9.2).
    fn generic_combine(
        &mut self,
        f: &dyn Facts,
        a: EntityId,
        b: EntityId,
        remove_on_combined: bool,
    ) -> bool {
        let (Some(da), Some(db)) = (f.def(a), f.def(b)) else {
            return false;
        };
        if !da.identifier.eq_ignore_ascii_case(&db.identifier) {
            return false;
        }
        let (ca, cb) = (f.condition(a), f.condition(b));
        if ca <= 0.0 || cb <= 0.0 || Self::full_condition(f, a) || Self::full_condition(f, b) {
            return false;
        }
        let transfer = cb.min(f.max_condition(a) - ca);
        if nearly_equal(transfer, 0.0) {
            return false;
        }
        if remove_on_combined && cb - transfer <= 0.0 {
            if let Some(p) = self.link(b).picker {
                self.push(InventoryEvent::Unequipped {
                    item: b,
                    character: p,
                });
            }
            if let Some(p) = self.parent(b) {
                self.remove(f, b, p);
            }
            self.push(InventoryEvent::RemoveItem { item: b });
        } else {
            self.push(InventoryEvent::SetCondition {
                item: b,
                value: cb - transfer,
            });
        }
        self.push(InventoryEvent::SetCondition {
            item: a,
            value: ca + transfer,
        });
        true
    }

    /// Takes the events of the operations run so far.
    pub fn take_events(&mut self) -> Vec<InventoryEvent> {
        std::mem::take(&mut self.events)
    }

    /// Containable entries of a container slot.
    pub fn slot_containables(&self, inv: InvId, slot: usize) -> Option<&[ContainableDef]> {
        let c = self.inv(inv).container()?;
        Some(c.list(c.rules.get(slot)?.list))
    }
}
