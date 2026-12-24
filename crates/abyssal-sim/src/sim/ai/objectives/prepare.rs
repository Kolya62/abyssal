// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Getting ready: the items of an order (a suit and tanks for a trip, a
//! weapon, what a boarding party needs).
//!
//! Rules: docs/specs/ai-objectives.md §14 (prepare), §11.4 (get items).

use bevy_ecs::prelude::Entity;

use super::get_item::{GetItem, ItemPriority};
use crate::sim::ai::gear;
use crate::sim::ai::objective::{Cx, Kind, Objective};

/// What to get.
#[derive(Debug, Clone, PartialEq)]
pub enum Wish {
    /// This item, in hand.
    Item(Entity),
    /// The best of these for a fight, in hand; `!` before a tag excludes.
    Weapon(Vec<String>),
    /// The best of these in reach if it is better than what the bot has.
    BetterWeapon(Vec<String>),
    /// All of `required`, and of `wanted` what there is; worn when it can be.
    Set {
        /// Without one of these the bot gives up.
        required: Vec<String>,
        /// Nice to have.
        wanted: Vec<String>,
        /// It stays ready afterwards (the order is not over).
        stay_ready: bool,
    },
}

/// Prepare (§14).
#[derive(Debug, Clone, PartialEq)]
pub struct Prepare {
    wish: Wish,
    started: bool,
    /// Running searches, the required one last.
    children: Vec<u64>,
    /// Everything there is to have is there.
    ready: bool,
    /// Completed.
    pub done: bool,
}

impl Prepare {
    /// New.
    pub fn new(wish: Wish) -> Self {
        Self {
            wish,
            started: false,
            children: Vec::new(),
            ready: false,
            done: false,
        }
    }

    /// A weapon only when it is better than what the bot has.
    pub fn only_better(&mut self) {
        if let Wish::Weapon(tags) = &mut self.wish {
            self.wish = Wish::BetterWeapon(std::mem::take(tags));
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.started = false;
        self.children.clear();
        self.ready = false;
    }

    /// Priority: the order's until the bot is ready.
    pub fn priority(&self, o: &Objective) -> f32 {
        if self.ready || self.done {
            return 0.0;
        }
        if o.is_order {
            o.rank(true)
        } else {
            crate::sim::ai::manager::HIGHEST_ORDER
        }
    }

    /// Act: starts the searches once.
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if self.started {
            return;
        }
        self.started = true;
        let uid = cx.uid();
        match self.wish.clone() {
            Wish::Item(i) => {
                let g = GetItem::specific(i, true);
                self.start(o, uid, "getitem", Kind::GetItem(Box::new(g)));
            }
            wish @ (Wish::Weapon(_) | Wish::BetterWeapon(_)) => {
                let (tags, how) = match wish {
                    Wish::BetterWeapon(tags) => (tags, ItemPriority::BetterArms),
                    Wish::Weapon(tags) => (tags, ItemPriority::Arms),
                    _ => return,
                };
                let refs: Vec<&str> = tags.iter().map(String::as_str).collect();
                let mut g = GetItem::tags(&refs, true);
                g.new_items_only = true;
                g.item_priority = how;
                self.start(o, uid, "getitem", Kind::GetItem(Box::new(g)));
            }
            Wish::Set {
                required, wanted, ..
            } => {
                if !wanted.is_empty() {
                    let k = Kind::GetItems(Box::new(GetItems::new(wanted, false)));
                    self.start(o, uid, "get items", k);
                }
                if !required.is_empty() {
                    let uid = cx.uid();
                    let k = Kind::GetItems(Box::new(GetItems::new(required, true)));
                    self.start(o, uid, "get items", k);
                }
            }
        }
        if self.children.is_empty() {
            o.abandon = true;
        }
    }

    fn start(&mut self, o: &mut Objective, uid: u64, name: &str, kind: Kind) {
        self.children
            .push(o.add_sub(Objective::new(uid, name, kind), false));
    }

    /// A search ended.
    pub fn on_child_done(&mut self, o: &mut Objective, child: &Objective, done: bool) -> bool {
        if !self.children.contains(&child.uid) {
            return false;
        }
        self.children.retain(|c| *c != child.uid);
        if !done {
            o.abandon = true;
            return true;
        }
        if self.children.is_empty() {
            self.ready = true;
            let stays = matches!(
                self.wish,
                Wish::Set {
                    stay_ready: true,
                    ..
                }
            );
            if !stays {
                self.done = true;
                o.completed = true;
            }
        }
        true
    }
}

/// Get items (§11.4): one search per different tag.
#[derive(Debug, Clone, PartialEq)]
pub struct GetItems {
    tags: Vec<String>,
    all: bool,
    started: bool,
}

impl GetItems {
    /// Items with each of these tags; `all` = every one of them is needed.
    pub fn new(tags: Vec<String>, all: bool) -> Self {
        Self {
            tags,
            all,
            started: false,
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.started = false;
    }

    /// Completed: every search ended.
    pub fn completed(&self, o: &Objective) -> bool {
        self.started && o.subs.is_empty()
    }

    /// Act: starts the searches once.
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if self.started {
            return;
        }
        self.started = true;
        let depth = gear::depth(cx.world, cx.me());
        let mut seen: Vec<&String> = Vec::new();
        for tag in self.tags.iter().filter(|t| !t.starts_with('!')) {
            if seen.contains(&tag) {
                continue;
            }
            seen.push(tag);
            let count = self.tags.iter().filter(|t| *t == tag).count();
            let mut g = GetItem::tags(&[tag], false);
            g.count = count;
            g.new_items_only = count > 1;
            g.wear_if_possible = true;
            g.speak = self.all;
            if tag.eq_ignore_ascii_case(gear::SUIT_TAG) {
                g.item_priority = ItemPriority::Suit {
                    more_protection: true,
                    depth,
                };
            }
            let uid = cx.uid();
            o.add_sub(
                Objective::new(uid, "getitem", Kind::GetItem(Box::new(g))),
                false,
            );
        }
    }

    /// A search ended.
    pub fn on_child_done(&mut self, o: &mut Objective, done: bool) -> bool {
        if !done && self.all {
            o.abandon = true;
        }
        true
    }
}
