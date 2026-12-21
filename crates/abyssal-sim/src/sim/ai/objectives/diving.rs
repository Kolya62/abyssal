// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Find diving gear (`AIObjectiveFindDivingGear`) and the move-item
//! objective that stows taken-off gear in a container.
//!
//! Rules: docs/specs/ai-objectives.md §12 (find diving gear: target, gear
//! search, oxygen tank step, lines), §13 (contain item, the specific-item
//! form used to move an item into a container); docs/specs/ai-human.md
//! §7.4 (the move-item subobjective of unequipping).

use bevy_ecs::prelude::Entity;

use super::get_item::{GetItem, ItemPriority};
use super::goto::{EndFilter, GoTo, GoToTarget};
use crate::sim::ai::gear::{self, GearKind};
use crate::sim::ai::items;
use crate::sim::ai::nav::can_reach;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::inventory::Inventories;
use crate::sim::{EntityOrder, SubIndex};
use abyssal_content::prefabs::inventory::slot;

// Matches original behaviour: line intervals and the tank counts
// (`ai-objectives.md` §12).
const GEAR_LINE_INTERVAL: f32 = 30.0;
const TANK_LINE_INTERVAL: f32 = 30.0;
const LOW_TANK_COUNT: usize = 10;
const MOVE_CLOSE_ENOUGH: f32 = 100.0;

/// Find diving gear state.
#[derive(Debug, Clone, PartialEq)]
pub struct FindDivingGear {
    /// Suit (`deepdiving`) or mask (`lightdiving`).
    pub kind: GearKind,
    /// The gear item.
    pub target: Option<Entity>,
    search: Option<u64>,
    oxygen: Option<u64>,
    /// The second tank attempt (any condition, remove existing) ran.
    oxygen_retry: bool,
    /// More protection was needed when the search started.
    more_protection: bool,
    tank_line: bool,
}

impl FindDivingGear {
    /// A new search for a kind of gear.
    pub fn new(kind: GearKind) -> Self {
        Self {
            kind,
            target: None,
            search: None,
            oxygen: None,
            oxygen_retry: false,
            more_protection: false,
            tank_line: false,
        }
    }

    /// An objective node.
    pub fn objective(uid: u64, kind: GearKind) -> Objective {
        Objective::new(
            uid,
            "find diving gear",
            Kind::FindDivingGear(Box::new(Self::new(kind))),
        )
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.search = None;
        self.oxygen = None;
        self.oxygen_retry = false;
        self.tank_line = false;
    }

    /// Completed: the target is equipped in an outer-clothes,
    /// inner-clothes or head slot.
    pub fn completed(&self, cx: &Cx<'_>) -> bool {
        let Some(t) = self.target else {
            return false;
        };
        let (Some(cid), Some(iid), Some(store)) = (
            items::id_of(cx.world, cx.me()),
            items::id_of(cx.world, t),
            cx.world.get_resource::<Inventories>(),
        ) else {
            return false;
        };
        store.has_equipped(
            cid,
            iid,
            Some(slot::OUTER_CLOTHES | slot::INNER_CLOTHES | slot::HEAD),
        )
    }

    /// The gear in the inventory: the kind's tag with suitable protection;
    /// a suitable suit counts for a mask request.
    fn inventory_target(&self, cx: &Cx<'_>) -> Option<Entity> {
        let depth = gear::depth(cx.world, cx.me());
        items::inventory_items(cx.world, cx.me())
            .into_iter()
            .find(|&i| {
                let w = &*cx.world;
                (items::matches(w, i, self.kind.tag()) && gear::suitable(w, i, self.kind, depth))
                    || (self.kind == GearKind::Mask
                        && items::matches(w, i, gear::SUIT_TAG)
                        && gear::suitable(w, i, GearKind::Suit, depth))
            })
    }

    fn worn(cx: &Cx<'_>, item: Entity) -> bool {
        items::worn(cx.world, cx.me()).contains(&item)
    }

    fn has_usable_tank(cx: &Cx<'_>, item: Entity) -> bool {
        gear::tanks(cx.world, item).iter().any(|&t| t > 0.0)
    }

    fn player_crew(cx: &Cx<'_>) -> bool {
        crate::sim::info::team_of(cx.world, cx.me()) == abyssal_content::jobs::Team::Team1
    }

    /// Act (§12).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        // 1. The target.
        let found = self.inventory_target(cx);
        if found.is_some() {
            self.target = found;
        } else if self
            .target
            .is_some_and(|t| !items::owns(cx.world, cx.me(), t))
        {
            self.target = None;
        }
        // A mask request is satisfied by a worn suit without usable oxygen.
        if self.target.is_none()
            && self.kind == GearKind::Mask
            && let Some(s) = gear::worn_of(cx.world, cx.me(), GearKind::Suit)
            && !Self::has_usable_tank(cx, s)
        {
            self.target = Some(s);
        }
        // 2. Find gear.
        let need_search = match self.target {
            None => true,
            Some(t) => !Self::worn(cx, t) && Self::has_usable_tank(cx, t),
        };
        if need_search {
            self.add_search(o, cx);
            return;
        }
        if self.search.is_some_and(|u| o.has_sub(u)) {
            return;
        }
        // 3. Oxygen.
        let Some(target) = self.target else {
            return;
        };
        if !Self::has_usable_tank(cx, target) {
            self.add_oxygen(o, cx, target);
        }
    }

    fn add_search(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if self.search.is_some_and(|u| o.has_sub(u)) {
            return;
        }
        let depth = gear::depth(cx.world, cx.me());
        self.more_protection = self.kind == GearKind::Suit
            && !cx.brain.failed_suit_depth
            && items::inventory_items(cx.world, cx.me())
                .into_iter()
                .any(|i| {
                    items::matches(cx.world, i, gear::SUIT_TAG)
                        && !gear::suitable(cx.world, i, GearKind::Suit, depth)
                });
        if self.target.is_none() && Self::player_crew(cx) {
            cx.say("DialogGetDivingGear", &[], 0.0, GEAR_LINE_INTERVAL);
        }
        let mut g = GetItem::tags(&[self.kind.tag()], true);
        g.wear = true;
        g.allow_gear = false;
        g.dangerous_pressure = true;
        if self.kind == GearKind::Suit {
            g.item_priority = ItemPriority::Suit {
                more_protection: self.more_protection,
                depth,
            };
        }
        let uid = cx.uid();
        self.search = Some(o.add_sub(
            Objective::new(uid, "get item", Kind::GetItem(Box::new(g))),
            false,
        ));
    }

    fn add_oxygen(&mut self, o: &mut Objective, cx: &mut Cx<'_>, target: Entity) {
        if self.oxygen.is_some_and(|u| o.has_sub(u)) {
            return;
        }
        if !self.tank_line && Self::player_crew(cx) {
            self.tank_line = true;
            let min = cx.brain.gear.min_oxygen;
            let spare: Vec<Entity> = items::inventory_items(cx.world, cx.me())
                .into_iter()
                .filter(|&i| {
                    items::has_tag(cx.world, i, gear::OXYGEN_TAG)
                        && items::condition_pct(cx.world, i) > min
                        && !items::contained(cx.world, target).contains(&i)
                })
                .collect();
            match spare.len() {
                0 => cx.say("DialogGetOxygenTank", &[], 0.0, TANK_LINE_INTERVAL),
                1 => cx.say("dialoglastoxygentank", &[], 0.0, 0.0),
                _ => cx.say("dialogswappingoxygentank", &[], 0.0, 0.0),
            }
        }
        let mut g = GetItem::tags(&[gear::OXYGEN_TAG], false);
        g.contain_into = Some(target);
        g.allow_gear = false;
        g.dangerous_pressure = true;
        g.remove_existing = true;
        // Condition level 10 % (absolute for get item, quirk §13); the
        // retry takes any condition.
        let level = if self.oxygen_retry {
            0.0
        } else {
            gear::MIN_OXYGEN
        };
        g.min_condition = level;
        g.min_pct = level;
        let uid = cx.uid();
        self.oxygen = Some(o.add_sub(
            Objective::new(uid, "contain item", Kind::GetItem(Box::new(g))),
            false,
        ));
    }

    /// Children (§12).
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        if Some(child.uid) == self.search {
            self.search = None;
            if done {
                if self.kind == GearKind::Suit {
                    stow_masks(cx, self.target);
                }
            } else {
                if self.more_protection {
                    cx.brain.failed_suit_depth = true;
                }
                o.abandon = true;
            }
            return true;
        }
        if Some(child.uid) == self.oxygen {
            self.oxygen = None;
            self.tank_lines(cx);
            if !done {
                if self.oxygen_retry {
                    let has_any = carries_tank_above(cx, 0.01);
                    if count_tanks(cx) > 0 && !has_any && Self::player_crew(cx) {
                        cx.say("dialogcantfindtoxygen", &[], 0.0, 0.0);
                    }
                    o.abandon = true;
                } else {
                    self.oxygen_retry = true;
                }
            }
            return true;
        }
        false
    }

    /// The tank count lines (§12): none left, or fewer than 10 in the
    /// main sub.
    fn tank_lines(&self, cx: &mut Cx<'_>) {
        if !Self::player_crew(cx) {
            return;
        }
        let n = count_tanks(cx);
        if n == 0 {
            cx.say("DialogOutOfOxygenTanks", &[], 0.0, 0.0);
        } else if n < LOW_TANK_COUNT && cx.body.sub == Some(0) {
            cx.say("DialogLowOnOxygenTanks", &[], 0.0, 0.0);
        }
    }
}

/// Usable oxygen tanks (above the search minimum) in the bot's sub.
fn count_tanks(cx: &Cx<'_>) -> usize {
    let Some(sub) = cx.body.sub else {
        return 0;
    };
    let min = cx.brain.gear.min_oxygen;
    let w = &*cx.world;
    w.resource::<EntityOrder>()
        .items
        .iter()
        .filter(|&&i| {
            let root = items::root_of(w, i);
            let in_sub = w.get::<SubIndex>(root).map(|s| s.0) == Some(sub)
                || w.get::<crate::sim::characters::Ragdoll>(root)
                    .is_some_and(|r| r.sub == Some(sub));
            in_sub && items::has_tag(w, i, gear::OXYGEN_TAG) && items::condition_pct(w, i) > min
        })
        .count()
}

fn carries_tank_above(cx: &Cx<'_>, min: f32) -> bool {
    items::inventory_items(cx.world, cx.me())
        .into_iter()
        .any(|i| {
            items::has_tag(cx.world, i, gear::OXYGEN_TAG) && items::condition_pct(cx.world, i) > min
        })
}

/// After getting a suit, worn masks other than the target go to a free
/// slot (§12).
fn stow_masks(cx: &mut Cx<'_>, target: Option<Entity>) {
    let me = cx.me();
    let Some(cid) = items::id_of(cx.world, me) else {
        return;
    };
    let masks: Vec<Entity> = items::worn(cx.world, me)
        .into_iter()
        .filter(|&i| Some(i) != target && items::matches(cx.world, i, gear::MASK_TAG))
        .collect();
    for m in masks {
        let Some(mid) = items::id_of(cx.world, m) else {
            continue;
        };
        crate::sim::inventory::with_world_inventories(cx.world, |s: &mut Inventories, f| {
            let Some(inv) = s.character_inventory(cid) else {
                return;
            };
            let any = [slot::ANY];
            s.put_auto(
                f,
                mid,
                inv,
                Some(cid),
                Some(&any),
                crate::sim::inventory::PutOptions::default(),
            );
        });
    }
}

/// Move item (§13, specific item into a container): walk to the container
/// and put the item in.
#[derive(Debug, Clone, PartialEq)]
pub struct MoveItem {
    /// The item.
    pub item: Entity,
    /// The container item.
    pub container: Entity,
    /// Re-equip the unequipped items on completion (§7.4 suit stowing).
    pub reequip: bool,
    done: bool,
    goto: Option<u64>,
}

impl MoveItem {
    /// A move of `item` into `container`.
    pub fn new(item: Entity, container: Entity, reequip: bool) -> Self {
        Self {
            item,
            container,
            reequip,
            done: false,
            goto: None,
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.goto = None;
    }

    /// Completed: the item is in the container.
    pub fn completed(&self, cx: &Cx<'_>) -> bool {
        self.done || items::contained(cx.world, self.container).contains(&self.item)
    }

    /// Act.
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let me = cx.me();
        if !items::owns(cx.world, me, self.item) {
            o.abandon = true;
            return;
        }
        if cx.world.get::<crate::sim::GameId>(self.container).is_none() {
            o.abandon = true;
            return;
        }
        if can_reach(cx.world, me, self.container) {
            cx.brain.steering.reset();
            if items::contain(cx.world, me, self.container, self.item) {
                self.done = true;
                o.completed = true;
            } else {
                if cx.body.sub.is_some() {
                    items::drop_item(cx.world, me, self.item);
                }
                o.abandon = true;
            }
            return;
        }
        let uid = cx.uid();
        let container = self.container;
        o.try_add(&mut self.goto, || {
            let mut g = GoTo::new(GoToTarget::Entity(container), MOVE_CLOSE_ENOUGH);
            g.end_filter = EndFilter::NearItem(container);
            g.priority = Some(0.0);
            Some(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))))
        });
    }

    /// An abandoned go-to abandons the move.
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
            o.abandon = true;
        }
        true
    }
}
