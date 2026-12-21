// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Get item (`AIObjectiveGetItem`), with the contain-item form that puts
//! the found item into a container (`AIObjectiveContainItem`).
//!
//! Rules: docs/specs/ai-objectives.md §11.1–§11.3 (get item), §13
//! (contain item, the identifier form: fuel into the welder, an oxygen
//! tank into a diving suit), §12 (the options find diving gear passes:
//! wearing, the suit priority, dangerous pressure, no recursive gear
//! search); docs/specs/ai-core.md §3.9 (taking a wearable: occupants of
//! its slots are moved out and remembered for re-equipping).
//!
//! Simplified: the search examines every candidate in one tick (no
//! per-tick batches and no path-checked candidate list), there is no
//! spawning, stealing rules, whole stacks or prefab `BotPriority`.

use bevy_ecs::prelude::{Entity, World};

use super::distance_factor;
use super::goto::{EndFilter, GearRule, GoTo, GoToTarget};
use crate::sim::ai::items;
use crate::sim::ai::nav::{can_reach, interactable};
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::inventory::{Facts as _, Inventories, PutOptions, with_world_inventories};
use crate::sim::{EntityOrder, ItemCondition, SubIndex};

// Matches original behaviour: get-item constants (§11.1).
const NOT_FOUND_DELAY: f32 = 5.0;
const MIN_CLOSE_ENOUGH: f32 = 100.0;

/// Item priority functions of the callers.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ItemPriority {
    /// None (1).
    #[default]
    None,
    /// Find diving gear's suit priority (`ai-objectives.md` §12): 1000 for
    /// suitable protection, else 0 when more protection is needed, else 1.
    Suit {
        /// More protection is needed.
        more_protection: bool,
        /// The real-world depth at the bot (m).
        depth: f32,
    },
}

impl ItemPriority {
    fn value(self, world: &World, item: Entity) -> f32 {
        match self {
            Self::None => 1.0,
            Self::Suit {
                more_protection,
                depth,
            } => {
                if crate::sim::ai::gear::suitable(
                    world,
                    item,
                    crate::sim::ai::gear::GearKind::Suit,
                    depth,
                ) {
                    1000.0
                } else if more_protection {
                    0.0
                } else {
                    1.0
                }
            }
        }
    }
}

/// Get-item state.
#[derive(Debug, Clone, PartialEq)]
pub struct GetItem {
    /// Wanted tags or identifiers (identifier form).
    pub tags: Vec<String>,
    /// A specific item.
    pub specific: Option<Entity>,
    /// Equip into the hands.
    pub equip: bool,
    /// Wear it (worn slots instead of the hands: diving gear).
    pub wear: bool,
    /// Target condition (absolute, `ai-objectives.md` §11.1 default 1).
    pub min_condition: f32,
    /// Contain form: condition percentage level (§13 item check).
    pub min_pct: f32,
    /// Item priority function.
    pub item_priority: ItemPriority,
    /// The go-to child may fetch diving gear (§11.1 option); `false` for
    /// the searches of find diving gear, whose go-tos skip the gear step.
    pub allow_gear: bool,
    /// Keep searching under lethal pressure (§11.1 step 2).
    pub dangerous_pressure: bool,
    /// Contain form: remove the container's items when the new one does
    /// not fit (§13 "remove existing when necessary").
    pub remove_existing: bool,
    /// Stealing allowed (§11.2): illegitimate items and containers tagged
    /// `donttakeitemsunlessemergency` are candidates.
    pub allow_stealing: bool,
    /// Put the item into this container once held.
    pub contain_into: Option<Entity>,
    /// The chosen item.
    pub target: Option<Entity>,
    /// Ignored items (abandoned go-tos).
    pub ignored: Vec<Entity>,
    /// The item is in hand / contained.
    pub done: bool,
    not_found: f32,
    goto: Option<u64>,
}

impl GetItem {
    /// The identifier form.
    pub fn tags(tags: &[&str], equip: bool) -> Self {
        Self {
            tags: tags.iter().map(|t| t.to_ascii_lowercase()).collect(),
            specific: None,
            equip,
            wear: false,
            min_condition: 1.0,
            min_pct: 0.0,
            item_priority: ItemPriority::None,
            allow_gear: true,
            dangerous_pressure: false,
            remove_existing: false,
            allow_stealing: false,
            contain_into: None,
            target: None,
            ignored: Vec::new(),
            done: false,
            not_found: NOT_FOUND_DELAY,
            goto: None,
        }
    }

    /// The specific-item form.
    pub fn specific(item: Entity, equip: bool) -> Self {
        Self {
            specific: Some(item),
            target: Some(item),
            ..Self::tags(&[], equip)
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.goto = None;
        self.done = false;
        self.not_found = NOT_FOUND_DELAY;
        if self.specific.is_none() {
            self.target = None;
        }
    }

    /// Completed (§11.1).
    pub fn completed(&self, _cx: &Cx<'_>) -> bool {
        self.done
    }

    fn matches(&self, world: &World, item: Entity) -> bool {
        if let Some(s) = self.specific {
            return s == item;
        }
        self.tags.iter().any(|t| items::matches(world, item, t))
            && world
                .get::<ItemCondition>(item)
                .is_none_or(|c| c.value >= self.min_condition)
            && items::condition_pct(world, item) >= self.min_pct
            && !items::ignored_by_ai(world, item)
            && !self.ignored.contains(&item)
            && self
                .contain_into
                .is_none_or(|c| !items::contained(world, c).contains(&item))
    }

    /// The item is in another living character's inventory.
    fn held_by_other(world: &World, me: Entity, item: Entity) -> bool {
        let root = items::root_of(world, item);
        root != me
            && world
                .get::<crate::sim::characters::Character>(root)
                .is_some_and(|c| c.alive)
    }

    /// The search (§11.2, all candidates at once).
    pub(crate) fn search(&self, cx: &Cx<'_>) -> Option<Entity> {
        let world = &*cx.world;
        let sub = cx.body.sub?;
        let list = world.resource::<EntityOrder>().items.clone();
        let mut best: Option<(f32, Entity)> = None;
        for i in list {
            if !self.matches(world, i) {
                continue;
            }
            let root = items::root_of(world, i);
            if world.get::<SubIndex>(root).map(|s| s.0) != Some(sub)
                && world
                    .get::<crate::sim::characters::Ragdoll>(root)
                    .is_none_or(|r| r.sub != Some(sub))
            {
                continue;
            }
            if Self::held_by_other(world, cx.me(), i) || items::owns(world, cx.me(), i) {
                continue;
            }
            // Illegitimate (stolen-marked) items are not for player-team
            // bots unless stealing is allowed.
            if !self.allow_stealing
                && matches!(
                    crate::sim::info::team_of(world, cx.me()),
                    abyssal_content::jobs::Team::Team1 | abyssal_content::jobs::Team::Team2
                )
                && crate::sim::ai::theft::illegitimate(world, i)
            {
                continue;
            }
            // The bot has access (`Item.HasAccess`): the item's own
            // container component and its container's (ID cards).
            if !container_access(world, cx.me(), i, false) {
                continue;
            }
            let direct = world
                .get_resource::<Inventories>()
                .and_then(|s| items::id_of(world, i).and_then(|id| s.container_of(id)))
                .and_then(|c| items::entity_of(world, c));
            if let Some(c) = direct {
                if items::has_tag(world, c, "donttakeitems")
                    || (!self.allow_stealing
                        && items::has_tag(world, c, "donttakeitemsunlessemergency"))
                {
                    continue;
                }
                // Locked: the container's own requirements (§11.2).
                if !container_access(world, cx.me(), c, false)
                    || !container_access(world, cx.me(), c, true)
                {
                    continue;
                }
            }
            if root != i
                && (!interactable(world, cx.me(), root)
                    || (direct != Some(root) && !container_access(world, cx.me(), root, true)))
            {
                continue;
            }
            let Some(p) = items::world_pos(world, root) else {
                continue;
            };
            let mut q = self.item_priority.value(world, i);
            if q <= 0.0 {
                continue;
            }
            q *= distance_factor(cx.body.world, p, 0.0, 5.0, 10000.0, 1.0);
            if root != i {
                // Nested in a container.
                q *= 1.0;
            }
            q *= world
                .get::<ItemCondition>(i)
                .map_or(1.0, |c| if c.max > 0.0 { c.value / c.max } else { 0.0 });
            if q <= 0.0 {
                continue;
            }
            if best.is_none_or(|(b, _)| q >= b) {
                best = Some((q, i));
            }
        }
        best.map(|(_, i)| i)
    }

    /// Act (§11.1).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let me = cx.me();
        // 1. Inventory first.
        if self.target.is_none() || self.specific.is_none() {
            let own = items::inventory_items(cx.world, me)
                .into_iter()
                .find(|&i| self.matches(cx.world, i));
            if let Some(i) = own {
                self.finish(o, cx, i);
                return;
            }
        }
        if cx.body.sub.is_none() {
            o.abandon = true;
            return;
        }
        // Step 2: no search under unprotected lethal pressure.
        if self.target.is_none()
            && !self.dangerous_pressure
            && !cx.brain.gear.pressure_protected
            && cx
                .body
                .hull
                .and_then(|h| cx.world.get::<crate::sim::water::HullState>(h))
                .is_none_or(|h| h.lethal > 0.0)
        {
            o.abandon = true;
            return;
        }
        if self.target.is_none() {
            self.target = self.search(cx);
            if self.target.is_none() {
                self.not_found -= cx.dt;
                if self.not_found <= 0.0 {
                    o.abandon = true;
                }
                return;
            }
        }
        let Some(target) = self.target else {
            return;
        };
        if cx.world.get::<crate::sim::GameId>(target).is_none() {
            o.abandon = true;
            return;
        }
        if Self::held_by_other(cx.world, me, target) {
            if self.specific.is_some() {
                o.abandon = true;
            } else {
                self.ignored.push(target);
                self.target = None;
            }
            return;
        }
        if items::owns(cx.world, me, target) {
            self.finish(o, cx, target);
            return;
        }
        let root = items::root_of(cx.world, target);
        if can_reach(cx.world, me, root) || can_reach(cx.world, me, target) {
            cx.brain.steering.reset();
            items::remember_origin(cx.world, target);
            let ok = if self.wear {
                self.wear_item(cx, target)
            } else if self.equip {
                items::take_and_equip(cx.world, me, target, false)
            } else {
                put_any(cx.world, me, target)
            };
            if ok {
                self.finish(o, cx, target);
            } else if self.specific.is_some() {
                o.abandon = true;
            } else {
                self.ignored.push(target);
                self.target = None;
            }
            return;
        }
        let uid = cx.uid();
        let allow_gear = self.allow_gear;
        o.try_add(&mut self.goto, || {
            let ce = GoTo::item_close_enough(cx.world, root, MIN_CLOSE_ENOUGH);
            let mut g = GoTo::new(GoToTarget::Entity(root), ce);
            g.end_filter = EndFilter::NearItem(root);
            g.priority = Some(0.0);
            if !allow_gear {
                g.gear = GearRule::Skip;
            }
            Some(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))))
        });
    }

    fn finish(&mut self, o: &mut Objective, cx: &mut Cx<'_>, item: Entity) {
        let me = cx.me();
        self.target = Some(item);
        if let Some(c) = self.contain_into {
            if contain(cx.world, me, c, item, self.remove_existing) {
                self.done = true;
                o.completed = true;
            } else {
                o.abandon = true;
            }
            return;
        }
        if self.wear {
            if !self.wear_item(cx, item) {
                o.abandon = true;
                return;
            }
        } else if self.equip
            && !items::in_hands(cx.world, me, item)
            && !items::take_and_equip(cx.world, me, item, false)
        {
            o.abandon = true;
            return;
        }
        self.done = true;
        o.completed = true;
    }

    /// Child callbacks: an abandoned go-to ignores the item and restarts
    /// (identifier form) or abandons (specific).
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        _cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        if Some(child.uid) != self.goto {
            return false;
        }
        self.goto = None;
        if !done {
            if self.specific.is_some() {
                o.abandon = true;
            } else if let Some(t) = self.target.take() {
                self.ignored.push(t);
            }
        }
        true
    }
}

impl GetItem {
    /// Wears the item (`ai-core.md` §3.9), remembering what it pushed out
    /// of the slots for re-equipping.
    fn wear_item(&self, cx: &mut Cx<'_>, item: Entity) -> bool {
        let me = cx.me();
        let before = items::worn(cx.world, me);
        if before.contains(&item) {
            return true;
        }
        if !wear(cx.world, me, item) {
            return false;
        }
        let after = items::worn(cx.world, me);
        for w in before {
            if !after.contains(&w)
                && items::owns(cx.world, me, w)
                && !cx.brain.unequipped.contains(&w)
            {
                cx.brain.unequipped.push(w);
            }
        }
        after.contains(&item)
    }
}

/// Puts a wearable into its worn slots, moving occupants of those slots to
/// a free slot, the bag or the floor (`ai-core.md` §3.9 step 4).
pub(crate) fn wear(world: &mut World, character: Entity, item: Entity) -> bool {
    let (Some(cid), Some(iid)) = (items::id_of(world, character), items::id_of(world, item)) else {
        return false;
    };
    with_world_inventories(world, |s: &mut Inventories, f| {
        let Some(inv) = s.character_inventory(cid) else {
            return false;
        };
        let Some(def) = f.def(iid) else {
            return false;
        };
        let combos = Inventories::equip_slots(def);
        let opts = PutOptions {
            user: Some(cid),
            ..PutOptions::default()
        };
        if combos.is_empty() {
            return false;
        }
        if s.put_auto(f, iid, inv, Some(cid), Some(&combos), opts) {
            return true;
        }
        for &combo in &combos {
            let occupants: Vec<crate::EntityId> = match s.get(inv) {
                Some(i) => (0..i.slots.len())
                    .filter(|&k| i.slot_type(k).is_some_and(|t| t & combo != 0))
                    .filter_map(|k| i.slots[k].first().copied())
                    .filter(|&o| o != iid)
                    .collect(),
                None => Vec::new(),
            };
            for occupant in occupants {
                s.unequip(f, cid, occupant);
            }
            if s.put_auto(f, iid, inv, Some(cid), Some(&[combo]), opts) {
                return true;
            }
        }
        false
    })
    .unwrap_or(false)
}

/// Contain item (§13): removes empty items from the container first, puts
/// the item in; when it does not fit and `remove_existing`, the
/// container's items are taken out (dropped) and the put is retried.
pub(crate) fn contain(
    world: &mut World,
    character: Entity,
    container: Entity,
    item: Entity,
    remove_existing: bool,
) -> bool {
    let old = items::contained(world, container);
    for e in &old {
        if *e != item && items::condition_pct(world, *e) <= 0.0 {
            items::drop_item(world, character, *e);
        }
    }
    if items::contain(world, character, container, item) {
        return true;
    }
    if !remove_existing {
        return false;
    }
    for e in items::contained(world, container) {
        if e != item {
            items::drop_item(world, character, e);
        }
    }
    items::contain(world, character, container, item)
}

/// Puts an item anywhere in the character's inventory.
pub(crate) fn put_any(world: &mut World, character: Entity, item: Entity) -> bool {
    let (Some(cid), Some(iid)) = (items::id_of(world, character), items::id_of(world, item)) else {
        return false;
    };
    with_world_inventories(world, |s: &mut Inventories, f| {
        let Some(inv) = s.character_inventory(cid) else {
            return false;
        };
        s.put_auto(f, iid, inv, Some(cid), None, PutOptions::default())
    })
    .unwrap_or(false)
}

/// Access to an item's first container component: `HasAccess` (the
/// `Picked` rules, an ID card) or, with `required`, `HasRequiredItems`
/// (the locked-container check of §11.2). Items without a container
/// component are accessible.
fn container_access(world: &World, character: Entity, item: Entity, required: bool) -> bool {
    use abyssal_content::prefabs::interaction::ComponentRole;
    let Some(ii) = world.get::<crate::sim::interaction::ItemInteract>(item) else {
        return true;
    };
    let Some(k) = ii
        .components
        .iter()
        .position(|c| matches!(c.role, ComponentRole::ItemContainer(_)))
    else {
        return true;
    };
    if required {
        crate::sim::interaction::reach::has_required_items(world, character, item, k).0
    } else {
        crate::sim::interaction::reach::has_access(world, character, item, &ii.components[k])
    }
}
