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
//! spawning, stealing rules or whole stacks.

use bevy_ecs::prelude::{Entity, World};

use super::distance_factor;
use abyssal_content::status_effects::conditional::CompareOp;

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
#[derive(Debug, Clone, PartialEq, Default)]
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
    /// A better weapon in a fight (`ai-objectives.md` §10.6 step 4).
    Weapon {
        /// The enemy.
        enemy: Entity,
        /// The combat mode.
        mode: super::combat::Mode,
        /// The weapon it has.
        than: Option<Entity>,
        /// Farther ones are out of the question (px).
        range: f32,
    },
    /// Supplies for a machine (`ai-objectives.md` §13): not out of another
    /// machine of the same kind, rather what is in it already.
    Fetch {
        /// The machine's container.
        container: Entity,
    },
    /// Medicines by what they are worth (`ai-objectives.md` §8.3).
    Medicine(std::sync::Arc<Vec<(String, f32)>>),
    /// The best weapon lying about (`ai-objectives.md` §14, find weapon).
    Arms,
    /// The best weapon that is better than any the bot has.
    BetterArms,
}

/// How good a loaded weapon is in a fight (0…1).
fn arms_value(world: &World, item: Entity) -> f32 {
    crate::sim::ai::arms::Arm::of(world, item)
        .iter()
        .filter(|a| !a.is_empty(world))
        .map(|a| a.def.priority / 100.0)
        .fold(0.0, f32::max)
}

impl ItemPriority {
    fn value(&self, cx: &Cx<'_>, item: Entity) -> f32 {
        let world = &*cx.world;
        match self {
            Self::None => 1.0,
            Self::Fetch { container } => fetch_value(world, item, *container),
            Self::Medicine(worth) => items::identifier(world, item)
                .and_then(|i| worth.iter().find(|(k, _)| k.eq_ignore_ascii_case(&i)))
                .map_or(0.0, |(_, v)| *v),
            Self::Arms => arms_value(world, item),
            Self::BetterArms => {
                let value = arms_value(world, item);
                let own = items::inventory_items(world, cx.me());
                let best = own.iter().map(|&i| arms_value(world, i));
                if value > best.fold(0.0, f32::max) {
                    value
                } else {
                    0.0
                }
            }
            Self::Weapon {
                enemy,
                mode,
                than,
                range,
            } => weapon_value(cx, item, *enemy, *mode, *than, *range),
            Self::Suit {
                more_protection,
                depth,
            } => {
                if crate::sim::ai::gear::suitable(
                    world,
                    item,
                    crate::sim::ai::gear::GearKind::Suit,
                    *depth,
                ) {
                    1000.0
                } else if *more_protection {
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
    /// Items in containers of these kinds stay there.
    pub ignored_containers: Vec<String>,
    /// The rest of the stack comes too.
    pub whole_stack: bool,
    /// This many are needed.
    pub count: usize,
    /// Worn when it can be, else anywhere in the inventory.
    pub wear_if_possible: bool,
    /// Says when it cannot be had (the current order's own search).
    pub speak: bool,
    /// Another line than the ordinary one, and how long until it is said
    /// again (s).
    pub missing_line: Option<(String, f32)>,
    /// The condition (percent) an item must have.
    pub condition: Option<(CompareOp, f32)>,
    /// Items the bot already carries do not count.
    pub new_items_only: bool,
    /// Gives up this close (px) to this character.
    pub give_up_near: Option<(Entity, f32)>,
    /// Nothing found: a new item appears in the inventory (outpost
    /// dwellers, `ai-objectives.md` §12).
    pub spawn_if_missing: bool,
    /// The chosen item.
    pub target: Option<Entity>,
    /// Ignored items (abandoned go-tos).
    pub ignored: Vec<Entity>,
    /// The item is in hand / contained.
    pub done: bool,
    not_found: f32,
    goto: Option<u64>,
    /// The go-to leads to the container.
    bringing: bool,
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
            ignored_containers: Vec::new(),
            whole_stack: false,
            count: 1,
            wear_if_possible: false,
            speak: false,
            missing_line: None,
            condition: None,
            new_items_only: false,
            give_up_near: None,
            spawn_if_missing: false,
            target: None,
            ignored: Vec::new(),
            done: false,
            not_found: NOT_FOUND_DELAY,
            goto: None,
            bringing: false,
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
            && !self
                .tags
                .iter()
                .filter_map(|t| t.strip_prefix('!'))
                .any(|t| items::matches(world, item, t))
            && world
                .get::<ItemCondition>(item)
                .is_none_or(|c| c.value >= self.min_condition)
            && items::condition_pct(world, item) >= self.min_pct
            && self
                .condition
                .is_none_or(|(op, n)| op.numbers(items::condition_pct(world, item), n))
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

    /// Abyssal (`AiTweaks::dwellers_leave_players_items`): an outpost
    /// dweller takes nothing from the player's submarine.
    fn hands_off(cx: &Cx<'_>, sub: usize) -> bool {
        let world = &*cx.world;
        let me = cx.me();
        world
            .get_resource::<super::safety::AiTweaks>()
            .is_none_or(|t| t.dwellers_leave_players_items)
            && crate::sim::info::team_of(world, me) == abyssal_content::jobs::Team::FriendlyNpc
            && !crate::sim::ai::conduct::is_escorted(world, me)
            && !crate::sim::ai::conduct::may_use(world, me, sub)
            && world
                .get_resource::<crate::sim::ai::enemy::SubInfo>()
                .and_then(|i| i.subs.get(sub))
                .is_some_and(|s| s.player)
    }

    /// The search (§11.2, all candidates at once).
    pub(crate) fn search(&self, cx: &Cx<'_>) -> Option<Entity> {
        let world = &*cx.world;
        let sub = cx.body.sub?;
        if Self::hands_off(cx, sub) {
            return None;
        }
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
                if items::identifier(world, c).is_some_and(|i| self.ignored_containers.contains(&i))
                {
                    continue;
                }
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
            let mut q = items::bot_priority(world, i) * self.item_priority.value(cx, i);
            if q <= 0.0 {
                continue;
            }
            if root != i
                && let Some(c) = direct.filter(|&c| c != root)
            {
                // Inside something that is itself in a container: rather
                // not out of a tool, unless it is one of the same kind.
                let same = self.contain_into.is_some_and(|t| {
                    let kind = items::identifier(world, t);
                    kind.is_some() && kind == items::identifier(world, c)
                });
                q = if same { 0.95 } else { q * 0.1 };
            }
            q *= distance_factor(cx.body.world, p, 0.0, 5.0, 10000.0, 1.0);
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

    /// A new item of the first kind with one of the wanted tags, in the
    /// bot's inventory (Abyssal: the original prefers the kind shops have
    /// most of; for oxygen that is the first one too).
    fn spawn(&self, cx: &mut Cx<'_>) -> Option<Entity> {
        let defs = &cx
            .world
            .get_resource::<crate::sim::inventory::InventoryDefs>()?
            .0;
        let wanted = |d: &abyssal_content::prefabs::inventory::InventoryDef| {
            self.tags.iter().any(|t| {
                d.identifier.eq_ignore_ascii_case(t)
                    || d.tags.iter().any(|x| x.eq_ignore_ascii_case(t))
            })
        };
        let prefab = defs.iter().position(wanted)?;
        let (sub, at, me) = (cx.body.sub, cx.body.world, cx.me());
        let item = crate::sim::weapons::spawn::create_item(cx.world, prefab, sub, at)?;
        if !put_any(cx.world, me, item) {
            tracing::debug!("a spawned item did not fit into the bot's inventory");
        }
        Some(item)
    }

    /// Act (§11.1).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let me = cx.me();
        // 1. Inventory first.
        if let Some((who, near)) = self.give_up_near
            && crate::sim::ai::conduct::distance(cx.world, me, who) < near
        {
            o.abandon = true;
            return;
        }
        if !self.new_items_only && (self.target.is_none() || self.specific.is_none()) {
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
            if self.target.is_none() && self.spawn_if_missing {
                match self.spawn(cx) {
                    Some(i) => self.finish(o, cx, i),
                    None => o.abandon = true,
                }
                return;
            }
            if self.target.is_none() {
                self.not_found -= cx.dt;
                if self.not_found <= 0.0 {
                    self.say_missing(cx);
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
            let rest = if self.whole_stack && self.contain_into.is_none() {
                stack_of(cx.world, target)
            } else {
                Vec::new()
            };
            let ok = if self.wear {
                self.wear_item(cx, target)
            } else if self.equip {
                items::take_and_equip(cx.world, me, target, false)
            } else {
                (self.wear_if_possible && wearable(cx.world, target) && self.wear_item(cx, target))
                    || put_any(cx.world, me, target)
            };
            if ok {
                for r in rest {
                    if !put_any(cx.world, me, r) {
                        break;
                    }
                }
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
            // The container is somewhere else: bring it there first (§13).
            let root = items::root_of(cx.world, c);
            if root != me && !can_reach(cx.world, me, root) && !can_reach(cx.world, me, c) {
                self.bring(o, cx, root);
                return;
            }
            let rest = if self.whole_stack {
                stack_of(cx.world, item)
            } else {
                Vec::new()
            };
            if contain(cx.world, me, c, item, self.remove_existing) {
                for r in rest {
                    if !items::contain(cx.world, me, c, r) {
                        break;
                    }
                }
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
        if self.wear_if_possible && wearable(cx.world, item) {
            self.wear_item(cx, item);
        }
        if self.count > 1 && self.carried(cx) < self.count {
            // One more.
            self.target = None;
            self.not_found = NOT_FOUND_DELAY;
            return;
        }
        self.done = true;
        o.completed = true;
    }

    /// How many fitting items the bot carries.
    fn carried(&self, cx: &Cx<'_>) -> usize {
        items::inventory_items(cx.world, cx.me())
            .into_iter()
            .filter(|&i| self.matches(cx.world, i))
            .count()
    }

    /// Nothing found: says so when this is the order's own search.
    fn say_missing(&self, cx: &mut Cx<'_>) {
        if !self.speak || !cx.speaks() || cx.orders.current_order.is_none() {
            return;
        }
        if let Some((line, again)) = &self.missing_line {
            cx.say(line, &[], 0.0, *again);
            return;
        }
        cx.say("dialogcannotfinditem", &[], 0.0, 20.0);
    }

    /// Walks to the container with the item.
    fn bring(&mut self, o: &mut Objective, cx: &mut Cx<'_>, to: Entity) {
        let uid = cx.uid();
        let allow_gear = self.allow_gear;
        self.bringing = true;
        o.try_add(&mut self.goto, || {
            let ce = GoTo::item_close_enough(cx.world, to, 0.0);
            let mut g = GoTo::new(GoToTarget::Entity(to), ce);
            g.end_filter = EndFilter::NearItem(to);
            g.cannot_reach = Some("DialogCannotReachTarget");
            g.priority = Some(0.0);
            if !allow_gear {
                g.gear = GearRule::Skip;
            }
            Some(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))))
        });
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
        let bringing = std::mem::take(&mut self.bringing);
        if !done {
            if self.specific.is_some() || bringing {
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

/// The item is worn on the body (a suit, a helmet), not held.
fn wearable(world: &World, item: Entity) -> bool {
    use abyssal_content::prefabs::inventory::slot;
    world
        .get::<crate::sim::ItemRef>(item)
        .and_then(|r| {
            world
                .get_resource::<crate::sim::inventory::InventoryDefs>()?
                .0
                .get(r.prefab)
        })
        .is_some_and(|d| {
            Inventories::equip_slots(d)
                .iter()
                .any(|&s| s != slot::ANY && s & (slot::RIGHT_HAND | slot::LEFT_HAND) == 0)
        })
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

/// The other items of an item's stack.
pub(crate) fn stack_of(world: &World, item: Entity) -> Vec<Entity> {
    let Some((id, store)) = items::id_of(world, item).zip(world.get_resource::<Inventories>())
    else {
        return Vec::new();
    };
    let Some(inv) = store.parent(id).and_then(|p| store.get(p)) else {
        return Vec::new();
    };
    inv.slots
        .iter()
        .find(|s| s.contains(&id))
        .into_iter()
        .flatten()
        .filter(|i| **i != id)
        .filter_map(|&i| items::entity_of(world, i))
        .collect()
}

/// A new item of the kind `identifier` in the bot's inventory.
pub(crate) fn spawn_in_inventory(cx: &mut Cx<'_>, identifier: &str) -> Option<Entity> {
    let prefab = *cx
        .world
        .get_resource::<crate::sim::weapons::WeaponLibrary>()?
        .by_identifier
        .get(identifier)?;
    let (sub, at, me) = (cx.body.sub, cx.body.world, cx.me());
    let item = crate::sim::weapons::spawn::create_item(cx.world, prefab, sub, at)?;
    put_any(cx.world, me, item);
    Some(item)
}

/// Supplies out of a machine of the same kind are worth nothing; those the
/// container holds already are preferred.
fn fetch_value(world: &World, item: Entity, container: Entity) -> f32 {
    let holder = world
        .get_resource::<Inventories>()
        .and_then(|s| s.container_of(items::id_of(world, item)?))
        .and_then(|c| items::entity_of(world, c));
    if holder.is_some_and(|h| {
        super::operate::is_turret(world, h) || world.get::<crate::sim::ReactorState>(h).is_some()
    }) {
        return 0.0;
    }
    let kind = items::identifier(world, item);
    let same = items::contained(world, container)
        .into_iter()
        .any(|i| items::identifier(world, i) == kind);
    if same { 1.0 } else { 0.5 }
}

/// How much a weapon lying around is worth in a fight: its own priority,
/// less toward the enemy and on the enemy's floor.
fn weapon_value(
    cx: &Cx<'_>,
    item: Entity,
    enemy: Entity,
    mode: super::combat::Mode,
    than: Option<Entity>,
    range: f32,
) -> f32 {
    use crate::sim::ai::arms;
    let world = &*cx.world;
    if than
        .is_some_and(|t| t == item || items::identifier(world, t) == items::identifier(world, item))
    {
        return 0.0;
    }
    let s = arms::Situation {
        me: cx.me(),
        enemy,
        mode,
        in_water: cx.body.in_water,
        prefer_melee: false,
        seek_ammo: true,
        armed: than.is_some_and(|t| items::in_hands(world, cx.me(), t)),
    };
    let mut v = arms::Arm::of(world, item)
        .first()
        .map_or(0.0, |a| arms::priority(world, &s, a) / 100.0);
    let (Some(at), Some(foe)) = (
        items::world_pos(world, item),
        items::world_pos(world, enemy),
    ) else {
        return 0.0;
    };
    let to = [at[0] - cx.body.world[0], at[1] - cx.body.world[1]];
    let foe = [foe[0] - cx.body.world[0], foe[1] - cx.body.world[1]];
    let floor = |y: f32| y.abs() > 100.0;
    if range > 0.0 && range.is_finite() {
        let dy = if floor(to[1]) { 2.0 * to[1] } else { 0.0 };
        if to[0].hypot(dy) > range {
            return 0.0;
        }
    }
    if to[0].signum() == foe[0].signum() {
        v *= 0.5;
    }
    let seen = super::item_hull(world, item).is_none_or(|h| cx.brain.visible.contains(&h));
    if !seen && floor(to[1]) && floor(foe[1]) && to[1].signum() == foe[1].signum() {
        v *= 0.75;
    }
    v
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
pub(crate) fn container_access(
    world: &World,
    character: Entity,
    item: Entity,
    required: bool,
) -> bool {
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
