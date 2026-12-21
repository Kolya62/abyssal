// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Operate item (`AIObjectiveOperateItem`) and the crew operations of the
//! components bots can operate: reactor, navigation terminal, pump and
//! repair tool (welding a leak).
//!
//! Rules: docs/specs/ai-objectives.md §5.1 (objective), §5.3 (reactor),
//! §5.4 (steering), §5.7 (pump), §5.8 (repair tool).
//!
//! Simplified: the reactor's fuel and repair-first steps are hooks (bots
//! do not refuel yet) and its control uses the automatic mode; sonar
//! reports, turrets and batteries are not operated yet (orders for them
//! answer "cannot do"); the weld's facing test, door-stuck checks and the
//! friendly-in-line ray are not reproduced.

use bevy_ecs::prelude::{Entity, World};

use super::get_item::GetItem;
use super::goto::{EndFilter, GoTo, GoToTarget};
use super::{aim_at, face, gap_world};
use crate::sim::ai::items;
use crate::sim::ai::manager::AUTONOMOUS_CEILING;
use crate::sim::ai::nav::can_reach;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::interaction::{Force, act};
use crate::sim::power::PowerNet;
use crate::sim::walls::{BreachGap, WallState};
use crate::sim::water::GapState;
use crate::sim::{GameId, ItemCondition, PumpState, ReactorState, SteeringState};

// Matches original behaviour: the component AI update interval and the
// weld bands (§5.3, §5.8).
const AI_INTERVAL: f32 = 0.2;
const WELD_TIMEOUT: f32 = 5.0;
/// The reactor refuel skill limit (§5.3).
const REFUEL_SKILL: f32 = 0.3;
/// Repair first when the mean repairable degree of success exceeds this.
const REPAIR_FIRST: f32 = 0.4;

/// What the weld remembers of its gap: (gap, connected wall, position,
/// flow hull).
type WeldMemory = (Entity, Option<Entity>, [f32; 2], Option<Entity>);

/// Operate state.
#[derive(Debug, Clone, PartialEq)]
pub struct Operate {
    /// The item.
    pub item: Entity,
    /// The component (repair tools).
    pub component: Option<usize>,
    /// Option.
    pub option: String,
    /// The operate target (a gap for welding).
    pub target: Option<Entity>,
    /// Equip the item first.
    pub require_equip: bool,
    /// Override (the giver commands).
    pub override_control: bool,
    /// Never completes.
    pub repeat: bool,
    /// Completion only when the pump is "ready" (pump water loop).
    pub require_ready: bool,
    /// The operation reported done.
    pub done: bool,
    timer: f32,
    weld_timer: f32,
    sweep: f32,
    /// The welded gap's wall and last position: a removed gap keeps its
    /// connected wall and position (§5.8 step 6).
    weld_memory: Option<WeldMemory>,
    goto: Option<u64>,
    get_item: Option<u64>,
}

impl Operate {
    /// New.
    pub fn new(item: Entity, option: &str) -> Self {
        Self {
            item,
            component: None,
            option: option.to_owned(),
            target: None,
            require_equip: false,
            override_control: false,
            repeat: false,
            require_ready: false,
            done: false,
            timer: 0.0,
            weld_timer: 0.0,
            sweep: 0.0,
            weld_memory: None,
            goto: None,
            get_item: None,
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.done = false;
        self.goto = None;
        self.get_item = None;
    }

    fn selectable(&self, world: &World) -> bool {
        world.get::<ReactorState>(self.item).is_some()
            || world.get::<SteeringState>(self.item).is_some()
            || world.get::<PumpState>(self.item).is_some()
    }

    fn operated_by_another(&self, cx: &Cx<'_>) -> bool {
        let my_order = cx
            .others
            .iter()
            .find(|s| s.e == cx.me())
            .and_then(|s| s.order_operate)
            == Some(self.item);
        for s in cx.others {
            if s.e == cx.me() {
                continue;
            }
            if s.controlled {
                let sel = crate::sim::ai::body::Body::read(cx.world, s.e).and_then(|b| b.selected);
                if sel == Some(self.item) {
                    return true;
                }
                continue;
            }
            if !s.operate_items.contains(&self.item) {
                continue;
            }
            let other_order = s.order_operate == Some(self.item);
            if !my_order && other_order {
                return true;
            }
            if my_order && !other_order {
                continue;
            }
            if s.current_operate != Some(self.item) {
                continue;
            }
            let skill = if cx.world.get::<SteeringState>(self.item).is_some() {
                "helm"
            } else {
                "electrical"
            };
            let mine = crate::sim::info::skill_level(cx.world, cx.me(), skill);
            let theirs = crate::sim::info::skill_level(cx.world, s.e, skill);
            if mine <= theirs {
                return true;
            }
        }
        false
    }

    /// Priority (§5.1).
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        if cx.world.get::<GameId>(self.item).is_none() {
            o.abandon = true;
            return 0.0;
        }
        if crate::sim::ballast_flora::claimed_by_flora(cx.world, self.item) {
            return 0.0;
        }
        if !o.is_order
            && self.component.is_none()
            && cx
                .world
                .get::<ItemCondition>(self.item)
                .is_some_and(|c| c.value <= 0.0)
        {
            return 0.0;
        }
        if self.component.is_some() {
            // A welding child: its parent decides.
            return o.priority.max(1.0);
        }
        if cx.brain.is_unsafe(super::item_hull(cx.world, self.item)) {
            return 0.0;
        }
        if let Some(r) = cx.world.get::<ReactorState>(self.item) {
            if !o.is_order && r.last_user_was_player {
                return 0.0;
            }
            if self.option == "shutdown" && !r.power_on {
                return 0.0;
            }
            if !o.is_order && self.option == "powerup" && r.power_on && r.fission_rate() > 1.0 {
                return 0.0;
            }
        }
        if let Some(s) = cx.world.get::<SteeringState>(self.item)
            && !o.is_order
            && s.autopilot()
        {
            return 0.0;
        }
        if super::item_hull(cx.world, self.item).is_none()
            || items::ignored_by_ai(cx.world, self.item)
            || self.operated_by_another(cx)
        {
            return 0.0;
        }
        if o.is_order {
            (o.devotion + o.order_priority * o.modifier).clamp(0.0, o.order_priority)
        } else {
            (o.devotion + 60.0 * o.modifier).clamp(0.0, AUTONOMOUS_CEILING)
        }
    }

    /// Act (§5.1).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let me = cx.me();
        if cx.body.hands_disabled {
            o.abandon = true;
            return;
        }
        if let Some(t) = self.target
            && cx
                .others
                .iter()
                .any(|s| s.e != me && s.active_operate_target == Some(t))
        {
            o.abandon = true;
            return;
        }
        if self.selectable(cx.world) {
            if can_reach(cx.world, me, self.item) && !cx.body.climbing {
                if let Some(p) = items::world_pos(cx.world, self.item) {
                    face(cx.world, me, cx.body.world[0], p[0]);
                }
                cx.brain.steering.reset();
                if cx.body.selected != Some(self.item) {
                    act::try_interact(cx.world, me, self.item, Force::Select);
                }
                self.operate(o, cx);
            } else {
                let item = self.item;
                let uid = cx.uid();
                o.try_add(&mut self.goto, || {
                    let ce = GoTo::item_close_enough(cx.world, item, 0.0);
                    let mut g = GoTo::new(GoToTarget::Entity(item), ce);
                    g.end_filter = EndFilter::NearItem(item);
                    g.cannot_reach = Some("DialogCannotReachTarget");
                    g.priority = Some(0.0);
                    Some(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))))
                });
            }
            return;
        }
        // Hand tools.
        if !items::owns(cx.world, me, self.item) {
            let item = self.item;
            let uid = cx.uid();
            o.try_add(&mut self.get_item, || {
                Some(Objective::new(
                    uid,
                    "getitem",
                    Kind::GetItem(Box::new(GetItem::specific(item, true))),
                ))
            });
            return;
        }
        if self.require_equip && !items::in_hands(cx.world, me, self.item) {
            items::take_and_equip(cx.world, me, self.item, false);
            return;
        }
        self.operate(o, cx);
    }

    fn operate(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let me = cx.me();
        let done = if cx.world.get::<ReactorState>(self.item).is_some() {
            self.reactor(o, cx)
        } else if cx.world.get::<SteeringState>(self.item).is_some() {
            self.steering(cx)
        } else if cx.world.get::<PumpState>(self.item).is_some() {
            self.pump(cx)
        } else if self.component.is_some() {
            self.weld(cx)
        } else {
            false
        };
        let _ = me;
        if done {
            let ok = !self.require_ready || pump_ready(cx.world, self.item, &self.option);
            if ok && !self.repeat {
                self.done = true;
                o.completed = true;
            }
        }
    }

    /// Reactor (§5.3): power on with automatic control, or shut down.
    fn reactor(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> bool {
        let shutdown = self.option == "shutdown" || self.option == "blowup";
        // Step 2: upkeep by a skilled enough operator, behind the 0.2 s
        // timer.
        let s = component_success(cx.world, cx.me(), self.item).min(1.0);
        if !shutdown && s > REFUEL_SKILL {
            self.timer -= cx.dt;
            if self.timer > 0.0 {
                return false;
            }
            self.timer = AI_INTERVAL;
            if self.reactor_upkeep(o, cx, s) {
                return false;
            }
        }
        let Some(mut r) = cx.world.get_mut::<ReactorState>(self.item) else {
            return false;
        };
        // Step 3: leave it to a player of the bot's team.
        if !self.override_control && r.last_user_was_player {
            return true;
        }
        r.last_user_was_player = false;
        if self.option == "shutdown" {
            r.power_on = false;
            r.target_fission_rate = 0.0;
            r.target_turbine_output = 0.0;
            return true;
        }
        r.power_on = true;
        if self.override_control || !r.auto_temp {
            r.auto_temp = true;
        }
        self.timer = AI_INTERVAL;
        false
    }

    /// §5.3 step 2: repair first, refuel, drop a rod when there is too much
    /// fuel, else drop spent rods. True when this tick's work ends here.
    fn reactor_upkeep(&mut self, o: &mut Objective, cx: &mut Cx<'_>, s: f32) -> bool {
        let me = cx.me();
        // Repair first (the vanilla reactor's AI repair threshold is 0).
        if items::condition_pct(cx.world, self.item) <= 0.0 {
            if super::tasks::repair_success(cx.world, me, self.item) > REPAIR_FIRST {
                let item = self.item;
                let uid = cx.uid();
                o.add_sub(
                    Objective::new(
                        uid,
                        "repairitem",
                        Kind::RepairItem(Box::new(super::tasks::RepairItem::new(item, true))),
                    ),
                    false,
                );
                return true;
            }
            cx.say("DialogReactorIsBroken", &[], 0.0, 30.0);
        }
        let Some(r) = cx.world.get::<ReactorState>(self.item).cloned() else {
            return false;
        };
        let load = reactor_load(cx.world, self.item, r.component);
        let contained = items::contained(cx.world, self.item);
        let sum: f32 = contained
            .iter()
            .filter_map(|&i| cx.world.get::<ItemCondition>(i).map(|c| c.value))
            .sum();
        let min_condition = r.fuel_consumption_rate() * ((s - REFUEL_SKILL) * 2.0).powi(2);
        if need_more_fuel(&r, load, sum, 0.5, min_condition) {
            if o.subs.is_empty() {
                // Remove empty items first (spent rods), then fetch one.
                for i in &contained {
                    if cx
                        .world
                        .get::<ItemCondition>(*i)
                        .is_some_and(|c| c.value <= 0.0)
                    {
                        items::drop_item(cx.world, me, *i);
                    }
                }
                let tags = containables(cx.world, self.item);
                if tags.is_empty() {
                    return false;
                }
                let reactor = self.item;
                let refs: Vec<&str> = tags.iter().map(String::as_str).collect();
                let mut g = GetItem::tags(&refs, true);
                g.contain_into = Some(reactor);
                let uid = cx.uid();
                self.get_item = Some(o.add_sub(
                    Objective::new(uid, "containitem", Kind::GetItem(Box::new(g))),
                    false,
                ));
                cx.say("DialogReactorFuel", &[], 0.0, 30.0);
            }
            return true;
        }
        if too_much_fuel(&r, contained.len()) {
            if let Some(&rod) = contained.iter().find(|&&i| {
                let p = items::condition_pct(cx.world, i);
                (0.1..=100.0).contains(&p)
            }) {
                items::drop_item(cx.world, me, rod);
            }
        } else if let Some(&spent) = contained
            .iter()
            .find(|&&i| items::condition_pct(cx.world, i) <= 0.0)
        {
            items::drop_item(cx.world, me, spent);
        }
        false
    }

    /// Steering (§5.4): autopilot on; maintain position with override.
    fn steering(&mut self, cx: &mut Cx<'_>) -> bool {
        let Some(id) = cx.world.get::<GameId>(self.item).map(|g| g.0) else {
            return false;
        };
        let _ = id;
        if let Some(mut s) = cx.world.get_mut::<SteeringState>(self.item) {
            s.user = Some(cx.body.e);
            if !s.autopilot() {
                s.set_autopilot(true);
            }
            if self.override_control && self.option == "maintainposition" {
                s.maintain_pos = true;
            }
        }
        crate::sim::machines::devices::refresh_steering(cx.world, self.item);
        false
    }

    /// Pump (§5.7).
    fn pump(&mut self, cx: &mut Cx<'_>) -> bool {
        let (active, flow) = match self.option.as_str() {
            "pumpin" => (true, 100.0),
            "stoppumping" => (false, 0.0),
            _ => (true, -100.0),
        };
        let Some(id) = cx.world.get::<GameId>(self.item).map(|g| g.0) else {
            return true;
        };
        let component = match cx.world.get_mut::<PumpState>(self.item) {
            Some(mut p) => {
                p.flow_percentage = flow;
                p.target_level = None;
                p.component
            }
            None => return true,
        };
        if let Some(mut net) = cx.world.get_resource_mut::<PowerNet>()
            && let Some(d) = net.device_of_mut(id, component)
        {
            d.set_active(active);
        }
        true
    }

    /// Repair tool on a leak (§5.8).
    fn weld(&mut self, cx: &mut Cx<'_>) -> bool {
        let me = cx.me();
        let Some(gap) = self.target else {
            cx.brain.steering.reset();
            return true;
        };
        // A new gap resets the tool's AI state (§5.8 step 1).
        if self.weld_memory.is_none_or(|(g, _, _, _)| g != gap) {
            self.weld_timer = 0.0;
            self.sweep = 0.0;
            self.weld_memory = None;
        }
        if let Some(p) = gap_world(cx.world, gap) {
            let wall = cx.world.get::<BreachGap>(gap).map(|b| b.wall);
            let wall = wall.or(self.weld_memory.and_then(|(_, w, _, _)| w));
            let hull = cx
                .world
                .get::<GapState>(gap)
                .and_then(|g| g.flow_target.or_else(|| g.links.first().copied()));
            self.weld_memory = Some((gap, wall, p, hull));
        }
        let Some((_, _, t, _)) = self.weld_memory else {
            return true;
        };
        let Some((k, range, barrel, _)) = super::tasks::repair_tool(cx.world, self.item) else {
            return true;
        };
        let reach = super::tasks::reach(range, barrel, cx.body.arm);
        // §5.8 step 2: measured from the aim source.
        let v = [t[0] - cx.body.aim[0], t[1] - cx.body.aim[1]];
        let dist = v[0].hypot(v[1]);
        if dist > 2.0 * reach {
            cx.brain.steering.reset();
            return true;
        }
        cx.brain.steering.reset();
        cx.brain.steering.reset_path();
        if !cx.body.climbing {
            let band = if cx.body.in_water { 0.5 } else { 0.75 };
            let dir = if dist > band * reach {
                1.0
            } else if dist < 0.25 * reach {
                -1.0
            } else {
                0.0
            };
            if dir != 0.0 && dist > 0.0 {
                let vy = if cx.body.in_water { v[1] / dist } else { 0.0 };
                cx.brain
                    .steering
                    .manual(abyssal_physics::Vec2::new(dir * v[0] / dist, dir * vy));
            }
        }
        if dist <= reach || cx.body.climbing {
            self.sweep += 5.0 * cx.dt;
            let ang = self.sweep.sin() / 2.0;
            let off = dist / 2.0;
            let target = [t[0] + off * ang.sin(), t[1] + off * ang.sin() * 0.5];
            aim_at(cx.world, me, target, true);
            face(cx.world, me, cx.body.world[0], t[0]);
            crate::sim::repair_tool::use_by_character(cx.world, me, self.item, k);
            self.weld_timer += cx.dt;
            if self.weld_timer > WELD_TIMEOUT {
                self.weld_timer = 0.0;
                return true;
            }
        } else {
            self.weld_timer = 0.0;
        }
        self.fixed(cx, gap)
    }

    fn fixed(&mut self, cx: &mut Cx<'_>, gap: Entity) -> bool {
        if !leak_fixed(cx.world, gap, self.weld_memory.and_then(|(_, w, _, _)| w)) {
            return false;
        }
        // `DialogLeaksFixed` when the flow hull has no other open outside
        // gap, else `DialogLeakFixed` (§5.8 step 6).
        let hull = self.weld_memory.and_then(|(_, _, _, h)| h);
        let others = hull
            .and_then(|h| cx.world.get::<crate::sim::HullState>(h))
            .is_some_and(|hs| {
                hs.gaps.iter().any(|&g| {
                    g != gap
                        && cx
                            .world
                            .get::<GapState>(g)
                            .is_some_and(|gs| gs.open > 0.0 && !gs.is_room_to_room())
                })
            });
        let line = if others {
            "DialogLeakFixed"
        } else {
            "DialogLeaksFixed"
        };
        cx.say_at(line, &[], hull, 0.0, 10.0);
        true
    }

    /// Child callbacks.
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        _cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        let uid = Some(child.uid);
        if uid == self.goto || uid == self.get_item {
            if uid == self.goto {
                self.goto = None;
            } else {
                self.get_item = None;
            }
            if !done {
                o.abandon = true;
            }
            return true;
        }
        false
    }
}

/// Degree of success of a character for an item's components'
/// required skills (`ai-objectives.md` §1.3): 1 without requirements, else
/// ((mean of level − required) + 100) / 200, unclamped.
pub fn component_success(world: &World, me: Entity, item: Entity) -> f32 {
    let Some(ii) = world.get::<crate::sim::interaction::ItemInteract>(item) else {
        return 1.0;
    };
    let skills: Vec<_> = ii.components.iter().flat_map(|c| c.skills.iter()).collect();
    if skills.is_empty() {
        return 1.0;
    }
    let mean = skills
        .iter()
        .map(|k| crate::sim::info::skill_level(world, me, &k.identifier) - k.level)
        .sum::<f32>()
        / skills.len() as f32;
    (mean + 100.0) / 200.0
}

/// The reactor's grid load (kW).
fn reactor_load(world: &World, item: Entity, component: usize) -> f32 {
    let Some(id) = world.get::<GameId>(item).map(|g| g.0) else {
        return 0.0;
    };
    world
        .get_resource::<PowerNet>()
        .and_then(|n| n.device_of(id, component))
        .map_or(0.0, |d| match &d.role {
            crate::sim::power::Role::Reactor(r) => r.load,
            _ => 0.0,
        })
}

/// "Need more fuel" (`reactor.md` §11).
pub fn need_more_fuel(r: &ReactorState, load: f32, conditions: f32, m: f32, c: f32) -> bool {
    if conditions <= c && load > 0.0 {
        return true;
    }
    let fmax = r.available_fuel.min(100.0);
    if fmax >= 100.0 {
        return false;
    }
    let max_out = (r.heat(fmax) / 50.0).min(1.0).min(1.0) * r.max_power_output();
    max_out < load * m
}

/// "Too much fuel" (`reactor.md` §11).
pub fn too_much_fuel(r: &ReactorState, items: usize) -> bool {
    items > 1 && r.heat(r.ranges.optimal_fission.0) > (r.correct_turbine_output * 1.5).min(90.0)
}

/// The identifiers the reactor's container accepts.
fn containables(world: &World, item: Entity) -> Vec<String> {
    let (Some(id), Some(store)) = (
        world.get::<GameId>(item).map(|g| g.0),
        world.get_resource::<crate::sim::inventory::Inventories>(),
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &inv in store.owned_by(id) {
        for c in store.slot_containables(inv, 0).unwrap_or_default() {
            for i in &c.identifiers {
                if !out.contains(i) {
                    out.push(i.clone());
                }
            }
        }
    }
    out
}

/// Leak fixed (§5.8 step 6): the gap is closed or removed, and every
/// section of its connected wall is below 0.1 damage. A removed gap keeps
/// its wall (`wall`, remembered by the caller).
pub fn leak_fixed(world: &World, gap: Entity, wall: Option<Entity>) -> bool {
    if world.get::<GapState>(gap).is_some_and(|g| g.open > 0.0) {
        return false;
    }
    let wall = world.get::<BreachGap>(gap).map(|b| b.wall).or(wall);
    wall.and_then(|w| world.get::<WallState>(w))
        .is_none_or(|w| w.sections.iter().all(|s| s.damage < 0.1))
}

/// The pump is "ready" for the option (`ai-objectives.md` §6).
pub fn pump_ready(world: &World, pump: Entity, option: &str) -> bool {
    let Some(p) = world.get::<PumpState>(pump) else {
        return true;
    };
    let active = world
        .get::<GameId>(pump)
        .and_then(|g| {
            world
                .get_resource::<PowerNet>()
                .and_then(|n| n.device_of(g.0, p.component).map(|d| d.is_active()))
        })
        .unwrap_or(false);
    if option == "stoppumping" {
        return !active || p.flow_percentage.abs() < 0.01;
    }
    let in_water = p
        .hull
        .and_then(|h| world.get::<crate::sim::HullState>(h))
        .is_some_and(|h| h.water > 0.0);
    !in_water || (active && p.flow_percentage <= -99.9)
}
