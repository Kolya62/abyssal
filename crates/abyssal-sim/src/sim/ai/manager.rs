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

use abyssal_content::jobs::Team;
use abyssal_content::orders::OrderPrefab;
use bevy_ecs::prelude::Entity;

use super::objective::{self, Cx, Kind, Objective, Tag};
use super::objectives::escape::Escape;
use super::objectives::get_item::GetItem;
use super::objectives::go_back::GoBack;
use super::objectives::goto::{GoTo, GoToTarget};
use super::objectives::idle::Idle;
use super::objectives::loading::Task;
use super::objectives::loops::{LoopKind, LoopObj};
use super::objectives::operate::Operate;
use super::objectives::prepare::{Prepare, Wish};
use super::objectives::safety::FindSafety;
use super::objectives::watch::InspectNoises;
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
        cx.brain.objectives_failed = false;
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
        let (at_outpost, off_duty) = outpost_duty(cx);
        if let (Some(job), Some(prefabs)) = (job, prefabs) {
            for a in &job.autonomous_objectives {
                // Outpost-only work (refuelling, hunting thieves).
                if a.ignore_at_non_outpost && !at_outpost {
                    continue;
                }
                let Some(prefab) = prefabs.get(&a.identifier) else {
                    tracing::error!("autonomous objective: unknown order \"{}\"", a.identifier);
                    continue;
                };
                if off_duty && (a.ignore_at_outpost || prefab.ignore_at_outpost) {
                    continue;
                }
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
            // Orders, flight and fights end the pause at once.
            self.set_wait(self.wait - dt, cx);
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
        cx.brain.objectives_failed = self.failed;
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
    pub fn select(&mut self, cx: &mut Cx<'_>) {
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
            objective::deselect(old, cx);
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
        // Searching for something: stroll meanwhile.
        if std::mem::take(&mut cx.brain.wander)
            && let Some(o) = self
                .objectives
                .iter_mut()
                .find(|o| matches!(o.kind, Kind::Idle(_)))
        {
            objective::take_kind(o, |k, _| {
                if let Kind::Idle(i) = k {
                    i.wander(cx);
                }
            });
        }
        if std::mem::take(&mut cx.brain.recreate) {
            self.create_autonomous(cx);
            self.sort(cx);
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
                .is_some_and(crate::sim::water::HullState::is_passage);
        self.wait = if allowed { value } else { 0.0 };
    }

    /// An idle bot stands still for a while (`ai-objectives.md` §13.6);
    /// false when it has something to do.
    pub fn stand_and_watch(&mut self, seconds: f32) -> bool {
        let Some(c) = self.current_mut() else {
            return false;
        };
        let Kind::Idle(i) = &mut c.kind else {
            return false;
        };
        i.stand_and_watch(seconds);
        true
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
                }
            }
        }
        if self.orders.is_empty() {
            self.create_autonomous(cx);
        }
        self.sort(cx);
        reply.filter(|_| cx.on_player_team())
    }

    /// Orders whose objective was abandoned, or is over for good, dismiss
    /// themselves (§11.9 self-dismissal); returns them.
    pub fn take_abandoned_orders(&mut self) -> Vec<Order> {
        let mut out = Vec::new();
        self.orders.retain(|(o, obj)| {
            let gone = obj.abandon || (obj.completed && obj.dismiss_when_done);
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
    let team = crate::sim::info::team_of(world, cx.me());
    items
        .into_iter()
        .filter(|&i| {
            let sub = world.get::<crate::sim::SubIndex>(i).map(|s| s.0);
            if !super::conduct::subs_connected(world, cx.body.sub, sub)
                || sub.is_none_or(|s| super::conduct::sub_team(world, s) != team)
            {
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
                Some("turret") => {
                    super::objectives::operate::is_turret(world, i)
                        && super::objectives::operate::find_controller(
                            world,
                            i,
                            &prefab.controller_tags,
                        )
                        .is_some_and(|c| super::nav::interactable(world, cx.me(), c))
                }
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
            // Followers spread out (`ai-human.md` §15.1).
            let team = crate::sim::info::team_of(cx.world, cx.me());
            let followers = cx
                .others
                .iter()
                .filter(|s| {
                    s.follows == Some(giver)
                        && !s.controlled
                        && crate::sim::info::team_of(cx.world, s.e) == team
                })
                .count();
            g.close_mult = (1.0 + followers as f32 * cx.rand(0.8, 1.0)).min(4.0);
            g.extra_swimming = 100.0;
            g.extra_outside = 100.0;
            g.ignore_if_dead = true;
            g.mimic = matches!(team, Team::Team1 | Team::Team2);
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
        "rescue" => Kind::Loop(Box::new(LoopObj::new(LoopKind::Rescue))),
        "chargebatteries" => Kind::Loop(Box::new(LoopObj::new(LoopKind::ChargeBatteries {
            stop: !order.option.eq_ignore_ascii_case("charge"),
        }))),
        "setchargepct" => {
            let battery =
                target.filter(|&t| super::objectives::operate::battery(cx.world, t).is_some())?;
            let mut op = Operate::new(battery, &order.option);
            op.override_control = true;
            Kind::Operate(Box::new(op))
        }
        "cleanupitems" => {
            // A container's contents, else the item itself.
            let first = target
                .map(|t| {
                    if super::items::has_tag(cx.world, t, "allowcleanup")
                        && !super::items::in_container(cx.world, t)
                    {
                        super::items::contained(cx.world, t)
                    } else {
                        vec![t]
                    }
                })
                .unwrap_or_default();
            Kind::Loop(Box::new(LoopObj::new(LoopKind::Cleanup { first })))
        }
        "loaditems" | "refuelitems" => {
            let task = Task::new(targets_for(&order.prefab, &order.option), &order.option);
            let only = target.filter(|&t| cx.world.get::<crate::sim::ItemRef>(t).is_some());
            if task.containers.is_empty() && only.is_none() {
                return None;
            }
            Kind::Loop(Box::new(LoopObj::new(LoopKind::Load { task, only })))
        }
        "deconstructitems" => Kind::Loop(Box::new(LoopObj::new(LoopKind::Deconstruct {
            checked: false,
        }))),
        "gardening" => {
            match target.filter(|&t| cx.world.get::<crate::sim::gardening::Planter>(t).is_some()) {
                Some(p) if super::nav::interactable(cx.world, cx.me(), p) => {
                    super::objectives::gardening::Tend::kind(p, true)
                }
                Some(_) => return None,
                None => Kind::Loop(Box::new(LoopObj::new(LoopKind::Gardening))),
            }
        }
        "ranching" => super::objectives::ranching::Ranch::kind(cx)?,
        "findthieves" => Kind::Loop(Box::new(LoopObj::new(LoopKind::FindThieves { look: 0.0 }))),
        "inspectnoises" => {
            let delay = cx.rand(0.0, 1.0);
            Kind::Noises(Box::new(InspectNoises::new(delay)))
        }
        "exploreoutside" => Kind::Trip(Box::default()),
        id @ ("prepareforexpedition" | "prepareforboarding") => {
            Kind::Prepare(Box::new(Prepare::new(Wish::Set {
                required: order.prefab.require_items.clone(),
                wanted: targets_for(&order.prefab, &order.option),
                stay_ready: id == "prepareforexpedition",
            })))
        }
        "findweapon" => {
            let pointed =
                target.filter(|&t| super::objectives::stowing::can_be_picked(cx.world, t));
            let wish = match pointed {
                Some(i) => Wish::Item(i),
                None if order.prefab.require_items.is_empty() => {
                    Wish::Weapon(targets_for(&order.prefab, &order.option))
                }
                None => Wish::Weapon(order.prefab.require_items.clone()),
            };
            Kind::Prepare(Box::new(Prepare::new(wish)))
        }
        "fightintruders" | "assaultenemy" => {
            Kind::Loop(Box::new(LoopObj::new(LoopKind::FightIntruders {
                anywhere: order.identifier() == "assaultenemy",
            })))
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
            if order.identifier() == "steer" {
                // `engine-steering.md` §12: whatever the option.
                crate::sim::machines::devices::hold_own_sub(cx.world, item);
            }
            if !super::nav::interactable(cx.world, cx.me(), item) {
                return None;
            }
            let mut op = Operate::new(item, &order.option);
            op.repeat = true;
            op.override_control = order.giver.is_some_and(|g| Some(g) != Some(cx.id()));
            Kind::Operate(Box::new(op))
        }
        "operateweapons" => {
            let turret = target.filter(|&t| super::objectives::operate::is_turret(cx.world, t))?;
            if !super::nav::interactable(cx.world, cx.me(), turret) {
                return None;
            }
            let mut op =
                super::objectives::gunnery::man(cx, turret, &order.prefab.controller_tags)?;
            op.option.clone_from(&order.option);
            op.override_control = order.giver.is_some_and(|g| Some(g) != Some(cx.id()));
            Kind::Operate(Box::new(op))
        }
        crate::sim::makers::stations::ORDER => {
            let item = target?;
            let outside = crate::sim::makers::stations::station_of(cx.world, item)?.outside;
            let mut op = Operate::new(item, "");
            op.workplace = Some(outside);
            op.repeat = true;
            Kind::Operate(Box::new(op))
        }
        "escapehandcuffs" => Kind::Escape(Box::new(Escape::new(true, false))),
        "return" => {
            let giver = order
                .giver
                .and_then(|g| super::items::entity_of(cx.world, g))
                .unwrap_or(cx.me());
            Kind::Return(Box::new(GoBack::new(cx, giver, None, None)))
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
    o.dismiss_when_done = match order.identifier() {
        "return" | "findweapon" | "getitem" => true,
        "pumpwater" => matches!(o.kind, Kind::Operate(_)),
        _ => false,
    };
    Some(o)
}

/// The tags an order's option points at: its own list, else the order's.
fn targets_for(prefab: &OrderPrefab, option: &str) -> Vec<String> {
    let k = prefab
        .options
        .iter()
        .position(|o| o.eq_ignore_ascii_case(option));
    match k.and_then(|k| prefab.option_target_items.get(k)) {
        Some(list) => list.clone(),
        None if prefab.option_target_items.is_empty() => prefab.target_items.clone(),
        None => prefab.option_target_items.concat(),
    }
}

/// Prefab helper for tests.
pub fn prefab_named(
    prefabs: &abyssal_content::orders::OrderPrefabs,
    id: &str,
) -> Option<Arc<OrderPrefab>> {
    prefabs.get(id).cloned()
}

/// Whether the level is a friendly outpost, and whether the crew leaves its
/// sub's work alone there: it is not of the outpost, and nothing but
/// outposts is docked to the main sub (`ai-human.md` §11.4).
fn outpost_duty(cx: &Cx<'_>) -> (bool, bool) {
    let at_outpost = cx
        .world
        .get_resource::<crate::sim::repair::RepairConfig>()
        .is_some_and(|r| r.friendly_outpost);
    if !at_outpost || crate::sim::info::team_of(cx.world, cx.me()) == Team::FriendlyNpc {
        return (at_outpost, false);
    }
    let outpost = |s: usize| {
        cx.world
            .get_resource::<crate::sim::info::SubAccess>()
            .and_then(|a| a.0.get(s))
            .is_some_and(|i| i.outpost)
    };
    let docked = crate::sim::events::actions::main_sub(cx.world).map(|m| {
        cx.world
            .get_resource::<crate::sim::docking::DockedSubs>()
            .map(|d| d.docked_to(m))
            .unwrap_or_default()
    });
    (true, docked.is_some_and(|d| d.into_iter().all(outpost)))
}
