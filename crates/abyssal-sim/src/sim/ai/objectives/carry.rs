// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Moving one item into a container: fetch it, carry it there, make room if
//! need be, put it in.
//!
//! Rules: docs/specs/ai-objectives.md §17.1 (move item), §13 (contain item).

use bevy_ecs::prelude::{Entity, World};

use super::get_item::{GetItem, stack_of};
use super::goto::{EndFilter, GearRule, GoTo, GoToTarget};
use crate::sim::ItemCondition;
use crate::sim::ai::items;
use crate::sim::ai::nav::can_reach;
use crate::sim::ai::objective::{Cx, Kind, Objective};

/// The closest an item go-to stops (px).
const CLOSE_ENOUGH: f32 = 50.0;

/// What may leave a full container for the new item.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Room {
    /// Kinds that belong there (empty = everything may leave).
    pub wanted: Vec<String>,
    /// Which of these are used up: the empty ones (`true`) or the full
    /// ones.
    pub empty: Option<bool>,
    /// What left is put away afterwards.
    pub store: bool,
}

impl Room {
    fn may_leave(&self, world: &World, item: Entity) -> bool {
        let kind = items::identifier(world, item).unwrap_or_default();
        !self.wanted.contains(&kind) || self.empty.is_some_and(|e| used_up(world, item, e))
    }
}

/// An item is used up: empty (`empty`) or full (§17.4).
pub fn used_up(world: &World, item: Entity, empty: bool) -> bool {
    world.get::<ItemCondition>(item).is_some_and(|c| {
        if empty {
            c.value <= 0.1
        } else {
            c.value >= c.max
        }
    })
}

/// Move item (§17.1).
#[derive(Debug, Clone, PartialEq)]
pub struct MoveItem {
    /// The item.
    pub item: Entity,
    /// The container item.
    pub container: Entity,
    /// Re-equip the unequipped items on completion (`ai-human.md` §7.4).
    pub reequip: bool,
    /// Fetch the item when the bot does not carry it (else give up).
    pub fetch: bool,
    /// Carry it in the hands.
    pub equip: bool,
    /// The whole stack goes.
    pub whole_stack: bool,
    /// Make room in a full container.
    pub room: Option<Room>,
    /// Diving gear may be fetched for the way.
    pub allow_gear: bool,
    /// Said when the item cannot be had.
    pub missing: Option<String>,
    done: bool,
    get: Option<u64>,
    goto: Option<u64>,
}

impl MoveItem {
    /// A move of a carried `item` into `container`.
    pub fn new(item: Entity, container: Entity, reequip: bool) -> Self {
        Self {
            item,
            container,
            reequip,
            fetch: false,
            equip: false,
            whole_stack: false,
            room: None,
            allow_gear: true,
            missing: None,
            done: false,
            get: None,
            goto: None,
        }
    }

    /// A move that begins with fetching the item.
    pub fn fetching(item: Entity, container: Entity, equip: bool) -> Self {
        Self {
            fetch: true,
            equip,
            allow_gear: false,
            ..Self::new(item, container, false)
        }
    }

    /// An objective node.
    pub fn objective(self, uid: u64) -> Objective {
        Objective::new(uid, "move item", Kind::MoveItem(Box::new(self)))
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.goto = None;
        self.get = None;
    }

    /// Completed: the item is in the container.
    pub fn completed(&self, cx: &Cx<'_>) -> bool {
        self.done || items::contained(cx.world, self.container).contains(&self.item)
    }

    /// Act.
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let me = cx.me();
        let exists = |world: &World, e| world.get::<crate::sim::GameId>(e).is_some();
        if !exists(cx.world, self.container)
            || !exists(cx.world, self.item)
            || (self.fetch && items::ignored_by_ai(cx.world, self.item))
        {
            self.give_up(o, cx);
            return;
        }
        if !items::owns(cx.world, me, self.item) {
            if self.fetch && self.get.is_none() {
                let uid = cx.uid();
                let mut g = GetItem::specific(self.item, self.equip);
                g.whole_stack = self.whole_stack;
                g.allow_gear = self.allow_gear;
                self.get = Some(o.add_sub(
                    Objective::new(uid, "getitem", Kind::GetItem(Box::new(g))),
                    false,
                ));
            } else {
                self.give_up(o, cx);
            }
            return;
        }
        if can_reach(cx.world, me, self.container) {
            cx.brain.steering.reset();
            if self.put(cx) {
                self.done = true;
                o.completed = true;
            } else {
                self.give_up(o, cx);
            }
            return;
        }
        let uid = cx.uid();
        let (container, gear) = (self.container, self.allow_gear);
        o.try_add(&mut self.goto, || {
            let ce = GoTo::item_close_enough(cx.world, container, CLOSE_ENOUGH);
            let mut g = GoTo::new(GoToTarget::Entity(container), ce);
            g.end_filter = EndFilter::NearItem(container);
            g.priority = Some(0.0);
            if !gear {
                g.gear = GearRule::Skip;
            }
            Some(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))))
        });
    }

    /// Puts the item in, making room when asked.
    fn put(&self, cx: &mut Cx<'_>) -> bool {
        let me = cx.me();
        let rest = if self.whole_stack {
            stack_of(cx.world, self.item)
        } else {
            Vec::new()
        };
        if !items::contain(cx.world, me, self.container, self.item) {
            let Some(room) = &self.room else {
                return false;
            };
            let old = items::contained(cx.world, self.container)
                .into_iter()
                .find(|&i| room.may_leave(cx.world, i));
            let Some(old) = old else {
                return false;
            };
            items::drop_item(cx.world, me, old);
            if room.store {
                super::stowing::store(cx, old);
            }
            if !items::contain(cx.world, me, self.container, self.item) {
                return false;
            }
        }
        for r in rest {
            if !items::contain(cx.world, me, self.container, r) {
                break;
            }
        }
        true
    }

    /// Abandons; the item in hand falls.
    fn give_up(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        o.abandon = true;
        if items::owns(cx.world, cx.me(), self.item) && cx.body.sub.is_some() {
            items::drop_item(cx.world, cx.me(), self.item);
        }
    }

    /// The item was fetched, or something on the way failed.
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        let uid = Some(child.uid);
        if uid != self.goto && uid != self.get {
            return false;
        }
        if !done {
            if uid == self.get
                && let Some(line) = &self.missing
                && cx.on_player_team()
                && cx.orders.current_order.is_some()
            {
                let name = items::name_arg(cx.world, self.item);
                let line = line.clone();
                cx.say(&line, &[("itemname", name)], 0.0, 20.0);
            }
            self.give_up(o, cx);
        }
        if uid == self.goto {
            self.goto = None;
        } else if !done {
            self.get = None;
        }
        true
    }
}
