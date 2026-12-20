// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Get item (`AIObjectiveGetItem`), with the contain-item form that puts
//! the found item into a container (`AIObjectiveContainItem`).
//!
//! Rules: docs/specs/ai-objectives.md §11.1–§11.3 (get item), §13
//! (contain item, the part fix leak needs: fuel into the welder).
//!
//! Simplified: the search examines every candidate in one tick (no
//! per-tick batches and no path-checked candidate list), there is no
//! spawning, stealing rules or whole stacks.

use bevy_ecs::prelude::{Entity, World};

use super::distance_factor;
use super::goto::{EndFilter, GoTo, GoToTarget};
use crate::sim::ai::items;
use crate::sim::ai::nav::{can_reach, interactable};
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::inventory::{Inventories, PutOptions, with_world_inventories};
use crate::sim::{EntityOrder, ItemCondition, SubIndex};

// Matches original behaviour: get-item constants (§11.1).
const NOT_FOUND_DELAY: f32 = 5.0;
const MIN_CLOSE_ENOUGH: f32 = 100.0;

/// Get-item state.
#[derive(Debug, Clone, PartialEq)]
pub struct GetItem {
    /// Wanted tags or identifiers (identifier form).
    pub tags: Vec<String>,
    /// A specific item.
    pub specific: Option<Entity>,
    /// Equip into the hands.
    pub equip: bool,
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
                .is_none_or(|c| c.value >= 1.0)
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
    fn search(&self, cx: &Cx<'_>) -> Option<Entity> {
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
            if root != i
                && (items::has_tag(world, root, "donttakeitems")
                    || items::has_tag(world, root, "donttakeitemsunlessemergency")
                    || !interactable(world, cx.me(), root))
            {
                continue;
            }
            let Some(p) = items::world_pos(world, root) else {
                continue;
            };
            let mut q = distance_factor(cx.body.world, p, 0.0, 5.0, 10000.0, 1.0);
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
            let ok = if self.equip {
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
        o.try_add(&mut self.goto, || {
            let mut g = GoTo::new(GoToTarget::Entity(root), MIN_CLOSE_ENOUGH);
            g.end_filter = EndFilter::NearItem(root);
            g.priority = Some(0.0);
            Some(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))))
        });
    }

    fn finish(&mut self, o: &mut Objective, cx: &mut Cx<'_>, item: Entity) {
        let me = cx.me();
        self.target = Some(item);
        if let Some(c) = self.contain_into {
            if items::contain(cx.world, me, c, item) {
                self.done = true;
                o.completed = true;
            } else {
                o.abandon = true;
            }
            return;
        }
        if self.equip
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

/// Puts an item anywhere in the character's inventory.
fn put_any(world: &mut World, character: Entity, item: Entity) -> bool {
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
