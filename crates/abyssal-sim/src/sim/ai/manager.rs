// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The objective manager: autonomous objectives, adding (immediate and
//! delayed), updating, sorting with the runtime's sort, selecting the
//! current objective, the wait timer, orders and the order → objective
//! mapping.
//!
//! Rules: docs/specs/ai-human.md §11 (manager), §12.4 (order → objective),
//! §12.5 (job autonomous objectives).

use std::sync::Arc;

use abyssal_content::orders::OrderPrefab;
use bevy_ecs::prelude::Entity;

use super::objective::{self, Cx, Kind, Objective, Tag};
use super::objectives::get_item::GetItem;
use super::objectives::goto::{GoTo, GoToTarget};
use super::objectives::idle::Idle;
use super::objectives::loops::{LoopKind, LoopObj};
use super::objectives::operate::Operate;
use super::objectives::safety::FindSafety;
use crate::sim::crew::{Order, OrderTarget};

// Matches original behaviour: the priority scale (ai-human.md §11.2).
/// Highest order priority.
pub const HIGHEST_ORDER: f32 = 70.0;
/// Lowest order priority.
pub const LOWEST_ORDER: f32 = 60.0;
/// The autonomous ceiling.
pub const AUTONOMOUS_CEILING: f32 = 59.0;
/// Run threshold.
pub const RUN_PRIORITY: f32 = 50.0;

/// The objective manager (§11.1).
#[derive(Debug, Clone, Default)]
pub struct Manager {
    /// Autonomous and ad-hoc objectives.
    pub objectives: Vec<Objective>,
    /// Current orders with their objectives, in the order they were set.
    pub orders: Vec<(Order, Objective)>,
    /// uid of the current order's objective.
    pub current_order: Option<u64>,
    /// uid of the current objective.
    pub current: Option<u64>,
    /// Delayed additions (time left, objective).
    pub delayed: Vec<(f32, Objective)>,
    /// Wait timer (§11.8).
    pub wait: f32,
    /// An autonomous objective failed.
    pub failed: bool,
    /// The forced order imposed by events, missions or campaign NPC
    /// interactions (§11.1): outranks the current orders.
    pub forced: Option<(Order, Objective)>,
}

/// The order priority of a manual priority (§11.9).
pub fn order_priority(manual: i32) -> f32 {
    let t = ((manual as f32 - 1.0) / 2.0).clamp(0.0, 1.0);
    LOWEST_ORDER + (69.0 - LOWEST_ORDER) * t
}

/// The runtime's sort, descending by `key` (§11.6): 2 elements kept unless
/// strictly ordered, 3 elements compare-swap (0,1), (0,2), (1,2), 4–16
/// insertion sort, a stable sort above.
pub fn runtime_sort<T>(v: &mut [T], key: impl Fn(&T) -> f32) {
    let n = v.len();
    // "a should come after b" = a's key is smaller.
    let gt = |a: &T, b: &T| key(a) < key(b);
    match n {
        0 | 1 => {}
        2 => {
            if gt(&v[0], &v[1]) {
                v.swap(0, 1);
            }
        }
        3 => {
            for (i, j) in [(0, 1), (0, 2), (1, 2)] {
                if gt(&v[i], &v[j]) {
                    v.swap(i, j);
                }
            }
        }
        4..=16 => {
            for i in 0..n - 1 {
                let mut j = i + 1;
                while j > 0 && key(&v[j]) > key(&v[j - 1]) {
                    v.swap(j, j - 1);
                    j -= 1;
                }
            }
        }
        _ => v.sort_by(|a, b| key(b).total_cmp(&key(a))),
    }
}

impl Manager {
    /// The current objective.
    pub fn current_objective(&self) -> Option<&Objective> {
        let uid = self.current?;
        self.objectives
            .iter()
            .chain(self.orders.iter().map(|(_, o)| o))
            .chain(self.forced.iter().map(|(_, o)| o))
            .find(|o| o.uid == uid)
    }

    /// The current objective, mutable.
    pub(crate) fn current_mut(&mut self) -> Option<&mut Objective> {
        let uid = self.current?;
        self.objectives
            .iter_mut()
            .chain(self.orders.iter_mut().map(|(_, o)| o))
            .chain(self.forced.iter_mut().map(|(_, o)| o))
            .find(|o| o.uid == uid)
    }

    /// The current order's objective (the forced order first, §11.1).
    pub fn current_order_objective(&self) -> Option<&Objective> {
        let uid = self.current_order?;
        self.forced
            .iter()
            .chain(self.orders.iter())
            .map(|(_, o)| o)
            .find(|o| o.uid == uid)
    }

    /// The order of the current objective (when it is an order).
    pub fn current_order(&self) -> Option<&Order> {
        let uid = self.current?;
        self.forced
            .iter()
            .chain(self.orders.iter())
            .find(|(_, o)| o.uid == uid)
            .map(|(o, _)| o)
    }

    /// The forced order's identifier (§11.10 "forced order").
    pub fn forced_order(&self) -> Option<&Order> {
        self.forced.as_ref().map(|(o, _)| o)
    }

    /// Sets the forced order (§11.9 "Forced order"): creates its objective
    /// at the highest order priority and sorts at once. `adjust` may tune
    /// the objective (campaign NPC go-tos). Returns false when the order
    /// yields no objective.
    pub fn set_forced(
        &mut self,
        cx: &mut Cx<'_>,
        order: &Order,
        adjust: impl FnOnce(&mut Objective),
    ) -> bool {
        let Some(mut o) = order_objective(cx, order, 1.0) else {
            tracing::warn!("forced order {}: no objective", order.identifier());
            return false;
        };
        o.is_order = true;
        o.order_priority = HIGHEST_ORDER;
        adjust(&mut o);
        self.forced = Some((order.clone(), o));
        self.sort(cx);
        true
    }

    /// Clears the forced order and sorts (§11.9).
    pub fn clear_forced(&mut self, cx: &mut Cx<'_>) {
        if self.forced.take().is_some() {
            self.sort(cx);
        }
    }

    /// Current priority (§11.10).
    pub fn current_priority(&self) -> f32 {
        self.current_objective()
            .map_or(0.0, Objective::current_priority)
    }

    /// Has an objective or order of this tag.
    pub fn has_tag(&self, tag: Tag) -> bool {
        self.objectives
            .iter()
            .chain(self.orders.iter().map(|(_, o)| o))
            .any(|o| o.tag() == tag)
    }

    /// Immediate add (§11.4).
    pub fn add(&mut self, o: Objective) {
        let tag = o.tag();
        if o.multiple() {
            if let Some(i) = self.objectives.iter().position(|x| {
                x.tag() == tag && x.option == o.option && x.identifier == o.identifier
            }) {
                self.objectives.remove(i);
            }
        } else {
            self.objectives.retain(|x| x.tag() != tag);
        }
        self.objectives.push(o);
    }

    /// Delayed add (§11.4).
    pub fn add_delayed(&mut self, o: Objective, delay: f32) {
        self.delayed.retain(|(_, d)| d.uid != o.uid);
        self.delayed.push((delay, o));
    }

    /// Creates the autonomous objectives (§11.3).
    pub fn create_autonomous(&mut self, cx: &mut Cx<'_>) {
        self.delayed.clear();
        let old_idle = self.objectives.iter().find_map(|o| match &o.kind {
            Kind::Idle(i) => Some((**i).clone()),
            _ => None,
        });
        self.objectives.clear();
        self.failed = false;
        let uid = cx.uid();
        self.add(Objective::new(
            uid,
            "find safety",
            Kind::FindSafety(Box::new(FindSafety::new())),
        ));
        let idle = match old_idle {
            Some(mut i) => {
                i.reset();
                i
            }
            None => {
                let mut idle = Idle::new(cx.brain.idle, cx);
                // An outpost NPC stays in its spawn point's hull
                // (`outpost-generation.md` §18.4 step 5).
                idle.stay_hull = cx
                    .world
                    .get::<crate::sim::npcs::OutpostNpc>(cx.me())
                    .and_then(|n| n.stay_hull);
                idle
            }
        };
        let uid = cx.uid();
        let mut idle = Objective::new(uid, "idle", Kind::Idle(Box::new(idle)));
        idle.priority = 1.0;
        self.add(idle);
        let job = crate::sim::info::info_of(cx.world, cx.me())
            .and_then(|i| i.job.as_ref().map(|j| j.prefab.clone()));
        let prefabs = cx
            .world
            .get_resource::<crate::sim::crew::CrewState>()
            .map(|c| c.prefabs.clone());
        let mut count = 2;
        if let (Some(job), Some(prefabs)) = (job, prefabs) {
            for a in &job.autonomous_objectives {
                // Not an outpost level: "ignore at non-outpost" entries
                // (refuelitems) are skipped.
                if a.ignore_at_non_outpost {
                    continue;
                }
                let Some(prefab) = prefabs.get(&a.identifier) else {
                    tracing::error!("autonomous objective: unknown order \"{}\"", a.identifier);
                    continue;
                };
                let mut order = Order::new(prefab.clone());
                order.option = a.option.clone();
                order.giver = Some(cx.id());
                order.target = match autonomous_target(cx, prefab)
                    .and_then(|t| super::items::id_of(cx.world, t))
                {
                    Some(t) => OrderTarget::Entity(t),
                    None => cx
                        .body
                        .hull
                        .and_then(|h| super::items::id_of(cx.world, h))
                        .map_or(OrderTarget::None, OrderTarget::Entity),
                };
                let Some(mut o) = order_objective(cx, &order, a.priority_modifier.max(0.0)) else {
                    continue;
                };
                if !o.can_complete() {
                    continue;
                }
                o.modifier = a.priority_modifier.max(0.0);
                let delay = cx.rand(0.0, 1.0) / 2.0;
                self.add_delayed(o, delay);
                count += 1;
            }
        }
        let w = cx.rand(0.5, 1.0) * count as f32;
        self.wait = self.wait.max(w);
    }

    /// Update (§11.5).
    pub fn update(&mut self, cx: &mut Cx<'_>) {
        let current = self.current;
        if let Some((_, o)) = &mut self.forced {
            let c = Some(o.uid) == current;
            objective::update(o, cx, c, false);
        }
        for (_, o) in &mut self.orders {
            let c = Some(o.uid) == current;
            objective::update(o, cx, c, false);
        }
        // Delayed additions count game time.
        let dt = cx.dt;
        let mut due = Vec::new();
        self.delayed.retain_mut(|(t, o)| {
            *t -= dt;
            if *t <= 0.0 {
                due.push(o.clone());
                false
            } else {
                true
            }
        });
        for o in due {
            self.add(o);
        }
        if self.wait > 0.0 {
            self.wait -= dt;
            return;
        }
        let mut i = 0;
        while i < self.objectives.len() {
            let o = &mut self.objectives[i];
            if !o.checked {
                objective::check_state(o, cx);
            }
            if o.completed {
                self.objectives.remove(i);
                // Quirk: the next element is skipped this tick.
                i += 1;
                continue;
            }
            if !o.can_complete() {
                self.objectives.remove(i);
                self.failed = true;
                i += 1;
                continue;
            }
            let c = Some(o.uid) == current;
            objective::update(o, cx, c, false);
            i += 1;
        }
        self.select(cx);
    }

    /// Sort (§11.6).
    pub fn sort(&mut self, cx: &mut Cx<'_>) {
        let forced = self
            .forced
            .as_mut()
            .map(|(_, o)| (objective::recalculate(o, cx), o.uid));
        let mut best: Option<(f32, u64)> = None;
        for i in (0..self.orders.len()).rev() {
            let p = objective::recalculate(&mut self.orders[i].1, cx);
            if best.is_none_or(|(b, _)| p > b) {
                best = Some((p, self.orders[i].1.uid));
            }
        }
        self.current_order = forced.or(best).map(|(_, u)| u);
        for i in (0..self.objectives.len()).rev() {
            objective::recalculate(&mut self.objectives[i], cx);
        }
        runtime_sort(&mut self.objectives, |o| o.priority);
        self.select(cx);
        if let Some(c) = self.current_mut() {
            objective::sort_subs(c, cx);
        }
    }

    /// Selects the current objective (§11.7).
    pub fn select(&mut self, _cx: &mut Cx<'_>) {
        let first = self.objectives.first().map(|o| (o.uid, o.priority));
        let order = self.current_order_objective().map(|o| (o.uid, o.priority));
        let new = match (order, first) {
            (Some((u, p)), Some((_, fp))) if p > fp => Some(u),
            (_, Some((u, _))) => Some(u),
            (Some((u, _)), None) => Some(u),
            (None, None) => None,
        };
        if new == self.current {
            return;
        }
        if let Some(old) = self.current_mut() {
            old.devotion = 0.0;
            if let Kind::Idle(i) = &mut old.kind {
                i.deselected();
            }
        }
        self.current = new;
        if let Some(c) = self.current_mut() {
            c.reset();
        }
        for o in &mut self.objectives {
            if let Kind::Idle(_) = o.kind {
                o.priority = 1.0;
            }
        }
    }

    /// Does the current objective (§11.8).
    pub fn do_current(&mut self, cx: &mut Cx<'_>) {
        if self.wait > 0.0 {
            cx.brain.steering.reset();
            return;
        }
        if let Some(c) = self.current_mut() {
            objective::try_complete(c, cx);
        }
    }

    /// The wait timer setter (§11.8): kept only when waiting is allowed.
    pub fn set_wait(&mut self, value: f32, cx: &Cx<'_>) {
        let allowed = self.orders.is_empty()
            && !self
                .current_objective()
                .is_some_and(|c| matches!(c.kind, Kind::Combat(_) | Kind::FindSafety(_)))
            && !cx.body.in_water
            && !cx.body.climbing
            && cx
                .body
                .hull
                .is_some_and(|h| !cx.brain.unsafe_hulls.contains(&h))
            && !cx
                .body
                .hull
                .and_then(|h| cx.world.get::<crate::sim::water::HullState>(h))
                .is_some_and(|h| h.is_wet_room);
        self.wait = if allowed { value } else { 0.0 };
    }

    /// Controller reset (single player: the player leaves the character):
    /// sort, wait 5 s (10 s if idle is current).
    pub fn controller_reset(&mut self, cx: &mut Cx<'_>) {
        self.sort(cx);
        cx.brain.sort_timer = 1.0;
        let idle = self
            .current_objective()
            .is_some_and(|c| matches!(c.kind, Kind::Idle(_)));
        self.set_wait(if idle { 10.0 } else { 5.0 }, cx);
    }

    /// Set order (§11.9). Returns the reply line identifier.
    pub fn set_order(
        &mut self,
        cx: &mut Cx<'_>,
        order: &Order,
        list: &[Order],
    ) -> Option<&'static str> {
        cx.brain.unreachable.clear();
        cx.brain.ignored_items.clear();
        if order.is_dismissal() {
            if order.option.is_empty() {
                self.orders.clear();
            } else if let Some(i) = self.orders.iter().position(|(o, _)| order.dismisses(o)) {
                self.orders.remove(i);
            }
        }
        // Step 3.
        let mut i = self.orders.len();
        while i > 0 {
            i -= 1;
            let (o, _) = &self.orders[i];
            if !order.is_dismissal() && o.matches(order) {
                self.orders.remove(i);
                continue;
            }
            match list.iter().find(|l| l.matches(o)) {
                Some(l) => {
                    let p = l.manual_priority;
                    self.orders[i].0.manual_priority = p;
                    self.orders[i].1.order_priority = order_priority(p);
                }
                None => {
                    self.orders.remove(i);
                }
            }
        }
        let mut reply = None;
        if !order.is_dismissal() {
            let manual = list
                .iter()
                .find(|l| l.matches(order))
                .map_or(order.manual_priority, |l| l.manual_priority);
            match order_objective(cx, order, 1.0) {
                Some(mut o) => {
                    o.is_order = true;
                    o.order_priority = order_priority(manual);
                    let ok = objective::allowed(&o, cx);
                    let mut stored = order.clone();
                    stored.manual_priority = manual;
                    self.orders.push((stored, o));
                    reply = Some(if ok {
                        "DialogAffirmative"
                    } else {
                        "DialogNegative"
                    });
                }
                None => {
                    tracing::warn!("order {}: no objective", order.identifier());
                    reply = Some("DialogNegative");
                }
            }
        }
        if self.orders.is_empty() {
            self.create_autonomous(cx);
        }
        self.sort(cx);
        reply
    }

    /// Orders whose objective was abandoned dismiss themselves (§11.9
    /// self-dismissal); returns them.
    pub fn take_abandoned_orders(&mut self) -> Vec<Order> {
        let mut out = Vec::new();
        self.orders.retain(|(o, obj)| {
            let gone = obj.abandon || (obj.completed && !matches!(obj.kind, Kind::GoTo(_)));
            if gone {
                out.push(o.clone());
            }
            !gone
        });
        out
    }

    /// Every objective entity the manager holds is gone.
    pub fn forget(&mut self, e: Entity) {
        let _ = e;
    }
}

/// The random matching item on the bot's submarine for an autonomous
/// order that must set a target (§11.3 step 3).
fn autonomous_target(cx: &mut Cx<'_>, prefab: &OrderPrefab) -> Option<Entity> {
    if !prefab.must_set_target {
        return None;
    }
    let items = matching_items(cx, prefab);
    if items.is_empty() {
        return None;
    }
    let i = (cx.rand(0.0, 1.0) * items.len() as f32) as usize;
    items.get(i.min(items.len() - 1)).copied()
}

/// Items on the bot's submarine matching an order's target rules
/// (§12.2 "target matching"), interactable for the bot.
pub fn matching_items(cx: &Cx<'_>, prefab: &OrderPrefab) -> Vec<Entity> {
    let items = cx.world.resource::<crate::sim::EntityOrder>().items.clone();
    let world = &*cx.world;
    items
        .into_iter()
        .filter(|&i| {
            if world.get::<crate::sim::SubIndex>(i).map(|s| s.0) != cx.body.sub {
                return false;
            }
            let ty = prefab
                .target_item_type
                .as_deref()
                .map(str::to_ascii_lowercase);
            let type_ok = match ty.as_deref() {
                None => true,
                Some("reactor" | "reactorbase") => {
                    world.get::<crate::sim::ReactorState>(i).is_some()
                }
                Some("steering") => world.get::<crate::sim::SteeringState>(i).is_some(),
                Some("pump") => world.get::<crate::sim::PumpState>(i).is_some(),
                Some(_) => false,
            };
            let tags_ok = prefab.target_items.is_empty()
                || prefab
                    .target_items
                    .iter()
                    .any(|t| super::items::matches(world, i, t));
            type_ok && tags_ok && super::nav::interactable(world, cx.me(), i)
        })
        .collect()
}

/// The objective an order creates (§12.4); `None` when it creates none.
pub fn order_objective(cx: &mut Cx<'_>, order: &Order, modifier: f32) -> Option<Objective> {
    let target = order
        .target_entity()
        .and_then(|t| super::items::entity_of(cx.world, t));
    let kind = match order.identifier() {
        "dismissed" => return None,
        "follow" => {
            let giver = order
                .giver
                .and_then(|g| super::items::entity_of(cx.world, g))?;
            let ce = cx.rand(80.0, 100.0);
            let mut g = GoTo::new(GoToTarget::Entity(giver), ce);
            g.repeat = true;
            g.follow = true;
            g.allow_outside = true;
            Kind::GoTo(Box::new(g))
        }
        "wait" => {
            let t = match &order.target {
                OrderTarget::Position { pos, .. } => GoToTarget::World(*pos),
                _ => GoToTarget::Entity(target.unwrap_or(cx.me())),
            };
            let mut g = GoTo::new(t, 100.0);
            g.repeat = true;
            g.wait = true;
            g.allow_outside = true;
            Kind::GoTo(Box::new(g))
        }
        "fixleaks" => {
            let hull = target.filter(|&t| cx.world.get::<crate::sim::HullState>(t).is_some());
            Kind::Loop(Box::new(LoopObj::new(LoopKind::FixLeaks {
                prioritized: hull,
            })))
        }
        "repairsystems" | "repairmechanical" | "repairelectrical" => {
            let item = target.filter(|&t| cx.world.get::<crate::sim::ItemRef>(t).is_some());
            Kind::Loop(Box::new(LoopObj::new(LoopKind::Repair {
                skill: order.prefab.appropriate_skill.clone(),
                prioritized: item,
            })))
        }
        "extinguishfires" => Kind::Loop(Box::new(LoopObj::new(LoopKind::Extinguish))),
        "fightintruders" | "assaultenemy" => {
            Kind::Loop(Box::new(LoopObj::new(LoopKind::FightIntruders)))
        }
        "pumpwater" => match target.filter(|&t| cx.world.get::<crate::sim::PumpState>(t).is_some())
        {
            Some(pump) => {
                if !super::nav::interactable(cx.world, cx.me(), pump) {
                    return None;
                }
                let mut op = Operate::new(pump, &order.option);
                op.repeat = false;
                Kind::Operate(Box::new(op))
            }
            None => Kind::Loop(Box::new(LoopObj::new(LoopKind::PumpWater {
                option: order.option.clone(),
            }))),
        },
        "steer" | "operatereactor" => {
            let item = target?;
            if !super::nav::interactable(cx.world, cx.me(), item) {
                return None;
            }
            let mut op = Operate::new(item, &order.option);
            op.repeat = true;
            op.override_control = order.giver.is_some_and(|g| Some(g) != Some(cx.id()));
            if order.identifier() == "steer"
                && op.override_control
                && let Some(mut s) = cx.world.get_mut::<crate::sim::SteeringState>(item)
            {
                s.maintain_pos = true;
            }
            Kind::Operate(Box::new(op))
        }
        "getitem" => {
            let item = target?;
            Kind::GetItem(Box::new(GetItem::specific(item, false)))
        }
        _ => Kind::Unsupported,
    };
    let uid = cx.uid();
    let mut o = Objective::new(uid, order.identifier(), kind);
    o.option = order.option.clone();
    o.modifier = modifier;
    Some(o)
}

/// Prefab helper for tests.
pub fn prefab_named(
    prefabs: &abyssal_content::orders::OrderPrefabs,
    id: &str,
) -> Option<Arc<OrderPrefab>> {
    prefabs.get(id).cloned()
}
