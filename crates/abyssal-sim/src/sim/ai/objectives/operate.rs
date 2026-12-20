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
                    let mut g = GoTo::new(GoToTarget::Entity(item), 50.0);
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
            self.reactor(cx)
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
    fn reactor(&mut self, cx: &mut Cx<'_>) -> bool {
        self.timer -= cx.dt;
        if self.timer > 0.0 {
            return false;
        }
        self.timer = AI_INTERVAL;
        let shutdown = self.option == "shutdown";
        let Some(mut r) = cx.world.get_mut::<ReactorState>(self.item) else {
            return false;
        };
        if !self.override_control && r.last_user_was_player {
            return true;
        }
        r.last_user_was_player = false;
        if shutdown {
            r.power_on = false;
            r.target_fission_rate = 0.0;
            r.target_turbine_output = 0.0;
            return true;
        }
        r.power_on = true;
        if self.override_control || !r.auto_temp {
            r.auto_temp = true;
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
        let Some(t) = gap_world(cx.world, gap) else {
            return self.fixed(cx, gap);
        };
        let Some((k, range, barrel, _)) = super::tasks::repair_tool(cx.world, self.item) else {
            return true;
        };
        let reach = super::tasks::reach(range, barrel, cx.body.arm);
        let v = [t[0] - cx.body.world[0], t[1] - cx.body.world[1]];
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
        let open = cx.world.get::<GapState>(gap).map(|g| g.open);
        if open.is_some_and(|o| o > 0.0) {
            return false;
        }
        if let Some(b) = cx.world.get::<BreachGap>(gap).copied()
            && cx
                .world
                .get::<WallState>(b.wall)
                .is_some_and(|w| w.sections.iter().any(|s| s.damage >= 0.1))
        {
            return false;
        }
        cx.say("DialogLeakFixed", &[], 0.0, 10.0);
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
