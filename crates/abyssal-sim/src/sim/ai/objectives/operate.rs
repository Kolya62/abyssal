// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Operate item (`AIObjectiveOperateItem`) and the crew operations of the
//! components bots can operate: reactor, navigation terminal, pump and
//! repair tool (welding a leak).
//!
//! Rules: docs/specs/ai-objectives.md §5.1 (objective), §5.3 (reactor),
//! §5.4 (steering), §5.6 (battery), §5.7 (pump), §5.8 (repair tool).
//!
//! Turrets (§5.5) are in [`super::gunnery`].
//!
//! Simplified: the reactor's control uses the automatic mode; no sonar
//! reports; the weld's facing test, door-stuck checks and the
//! friendly-in-line ray are not reproduced.

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Entity, World};

use super::get_item::GetItem;
use super::goto::{EndFilter, GoTo, GoToTarget};
use super::{aim_at, face, gap_world};
use crate::sim::ai::items;
use crate::sim::ai::manager::AUTONOMOUS_CEILING;
use crate::sim::ai::nav::can_reach;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::characters::Character;
use crate::sim::docking::DockedSubs;
use crate::sim::interaction::{Force, act};
use crate::sim::machines::devices;
use crate::sim::machines::reactor::ReactorJob;
use crate::sim::makers::stations::station_of;
use crate::sim::power::{PowerNet, Role};
use crate::sim::walls::{BreachGap, WallState};
use crate::sim::water::GapState;
use crate::sim::{
    Destination, EntityOrder, GameId, ItemCondition, PumpState, ReactorState, SteeringState,
};

// Matches original behaviour: the component AI update interval and the
// weld bands (§5.3, §5.8).
const AI_INTERVAL: f32 = 0.2;
const WELD_TIMEOUT: f32 = 5.0;
/// The recharge speed bots set, as a fraction of the fastest (§5.6).
pub const CHARGE_RATIO: f32 = 0.5;
/// The reactor refuel skill limit (§5.3).
const REFUEL_SKILL: f32 = 0.3;
/// A singularity reactor in a worse condition (%) is repaired first.
const SINGULAR_REPAIR: f32 = 10.0;
/// Repair first when the mean repairable degree of success exceeds this.
const REPAIR_FIRST: f32 = 0.4;
/// With fewer fuel rods aboard the bot says so (§5.3).
const LOW_ON_RODS: usize = 3;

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
    /// The periscope or other controller the item is operated from.
    pub controller: Option<Entity>,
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
    /// What loading a turret needs to remember.
    pub(super) loading: super::gunnery::Loading,
    /// It is a workstation (Home & Harbor), whose work may lead outside.
    pub workplace: Option<bool>,
    /// The clocks of that work.
    shift: crate::sim::makers::stations::Shift,
    timer: f32,
    weld_timer: f32,
    sweep: f32,
    /// The welded gap's wall and last position: a removed gap keeps its
    /// connected wall and position (§5.8 step 6).
    weld_memory: Option<WeldMemory>,
    goto: Option<u64>,
    get_item: Option<u64>,
}

/// Another captain of the crew is up and about, here or on a connected
/// submarine: nobody else takes the helm on their own.
fn captain_aboard(cx: &Cx<'_>) -> bool {
    use crate::sim::ai::{conduct, reactions};
    let (world, me) = (&*cx.world, cx.me());
    let team = crate::sim::info::team_of(world, me);
    let mine = cx.body.sub.map(|s| {
        world
            .get_resource::<DockedSubs>()
            .map_or_else(|| vec![s], |d| d.connected(s))
    });
    let near = |c: Entity| match (&mine, conduct::sub_of(world, c)) {
        (Some(mine), Some(s)) => mine.contains(&s),
        (mine, s) => mine.is_none() && s.is_none(),
    };
    for &c in &world.resource::<EntityOrder>().characters {
        let able = world
            .get::<Character>(c)
            .is_some_and(|c| c.alive && !c.removed && !c.incapacitated);
        if !able || crate::sim::info::team_of(world, c) != team {
            continue;
        }
        // Matches original behaviour: somebody of the crew elsewhere ends
        // the search.
        if !near(c) {
            return false;
        }
        if c != me && reactions::job_of(world, c).is_some_and(|j| j.eq_ignore_ascii_case("captain"))
        {
            return true;
        }
    }
    false
}

impl Operate {
    /// New.
    pub fn new(item: Entity, option: &str) -> Self {
        Self {
            item,
            component: None,
            controller: None,
            option: option.to_owned(),
            target: None,
            require_equip: false,
            override_control: false,
            repeat: false,
            require_ready: false,
            done: false,
            loading: super::gunnery::Loading::default(),
            workplace: None,
            shift: Default::default(),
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
        self.loading.child = None;
    }

    /// What the bot stands at: the controller, else the item itself.
    pub fn station(&self) -> Entity {
        self.controller.unwrap_or(self.item)
    }

    /// Goes first while it fetches fuel or ammunition (reactors, turrets).
    fn goes_first(&self, world: &World) -> bool {
        world.get::<ReactorState>(self.item).is_some() || is_turret(world, self.item)
    }

    fn selectable(&self, world: &World) -> bool {
        self.controller.is_some()
            || battery(world, self.item).is_some()
            || world.get::<ReactorState>(self.item).is_some()
            || world.get::<SteeringState>(self.item).is_some()
            || world.get::<PumpState>(self.item).is_some()
            || station_of(world, self.item).is_some()
    }

    fn operated_by_another(&self, cx: &Cx<'_>) -> bool {
        let my_order = cx
            .others
            .iter()
            .find(|s| s.e == cx.me())
            .and_then(|s| s.order_operate)
            == Some(self.item);
        let station = self.station();
        for s in cx.others {
            if s.e == cx.me() || !crate::sim::ai::conduct::fellow(cx.world, cx.me(), s.e) {
                continue;
            }
            if s.controlled {
                let sel = crate::sim::ai::body::Body::read(cx.world, s.e).and_then(|b| b.selected);
                if sel == Some(station) {
                    return true;
                }
                continue;
            }
            if !s.operate_items.contains(&station) {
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
            let level = |who| {
                if cx.world.get::<SteeringState>(self.item).is_some() {
                    crate::sim::info::skill_level(cx.world, who, "helm")
                } else {
                    component_success(cx.world, who, station)
                }
            };
            if level(cx.me()) <= level(s.e) {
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
        let station = self.station();
        if crate::sim::ballast_flora::claimed_by_flora(cx.world, station) {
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
        if self.option == "blowup" && o.is_order {
            return if items::condition_pct(cx.world, self.item) <= 0.0 {
                0.0
            } else {
                o.rank(self.goes_first(cx.world))
            };
        }
        let hull = super::item_hull(cx.world, station);
        if cx.brain.is_unsafe(hull) {
            if o.is_order
                && cx.orders.current_order.as_deref() == Some(&o.identifier)
                && cx.on_player_team()
            {
                let item = items::name_arg(cx.world, station);
                cx.say(
                    "dialogoperatetargetroomisunsafe",
                    &[("item", item)],
                    1.0,
                    5.0,
                );
            }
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
            && (s.autopilot() || captain_aboard(cx))
        {
            return 0.0;
        }
        if hull.is_none()
            || (!o.is_order && crate::sim::ai::conduct::sub_of(cx.world, station) != cx.body.sub)
            || items::ignored_by_ai(cx.world, self.item)
            || items::ignored_by_ai(cx.world, station)
            || self.operated_by_another(cx)
        {
            return 0.0;
        }
        if let Some(s) = station_of(cx.world, self.item) {
            return s.priority;
        }
        if o.is_order {
            let most = o.rank(self.goes_first(cx.world));
            (o.devotion + most * o.modifier).clamp(0.0, most)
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
        let station = self.station();
        crate::sim::characters::drag::release(cx.world, me);
        if self.selectable(cx.world) {
            if can_reach(cx.world, me, station) && !cx.body.climbing {
                if !controls_pose(cx.world, station)
                    && let Some(p) = items::world_pos(cx.world, station)
                {
                    face(cx.world, me, cx.body.world[0], p[0]);
                }
                cx.brain.steering.reset();
                if station_of(cx.world, station).is_some() {
                    crate::sim::makers::stations::work(&mut self.shift, o, cx, station);
                    return;
                }
                if cx.body.selected != Some(station) && cx.body.secondary != Some(station) {
                    act::try_interact(cx.world, me, station, Force::Select);
                }
                self.operate(o, cx);
            } else {
                let item = station;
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
            self.steering(o, cx)
        } else if cx.world.get::<PumpState>(self.item).is_some() {
            self.pump(cx)
        } else if let Some(p) = self.planter(cx.world) {
            self.tend(cx, p)
        } else if self.component.is_some() {
            self.weld(cx)
        } else if is_turret(cx.world, self.item) {
            self.gun(o, cx)
        } else if let Some(b) = battery(cx.world, self.item) {
            self.charge(cx, b)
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
        let s = devices::reactor_success(cx.world, self.item, cx.me());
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
        // Step 3: leave it to a player of the bot's team, unless ordered.
        let me = cx.me();
        if !self.override_control
            && cx
                .world
                .get::<ReactorState>(self.item)
                .is_none_or(|r| r.last_user_was_player)
        {
            return true;
        }
        let taken = cx.on_player_team()
            && cx
                .world
                .resource::<EntityOrder>()
                .characters
                .iter()
                .any(|&c| {
                    c != me
                        && cx
                            .world
                            .get::<crate::sim::interaction::Interactor>(c)
                            .is_some_and(|i| i.selected == Some(self.item))
                });
        if self.override_control && taken {
            cx.say("DialogReactorTaken", &[], 0.0, 10.0);
        }
        // Steps 4 and 5.
        let job = match self.option.as_str() {
            "shutdown" => ReactorJob::ShutDown,
            "blowup" => ReactorJob::BlowUp,
            _ => ReactorJob::PowerUp,
        };
        let done = devices::operate_reactor(cx.world, self.item, me, job, self.override_control);
        self.timer = AI_INTERVAL;
        done
    }

    /// §5.3 step 2: repair first, refuel, drop a rod when there is too much
    /// fuel, else drop spent rods. True when this tick's work ends here.
    fn reactor_upkeep(&mut self, o: &mut Objective, cx: &mut Cx<'_>, s: f32) -> bool {
        let me = cx.me();
        // Repair first: a singularity should not get away while they do.
        let singular = cx.world.get::<ReactorState>(self.item);
        let singular = singular.is_some_and(|r| r.singular.is_some());
        let worst = if singular { SINGULAR_REPAIR } else { 0.0 };
        if items::condition_pct(cx.world, self.item) <= worst {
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
            if items::condition_pct(cx.world, self.item) <= 0.0 {
                cx.say("DialogReactorIsBroken", &[], 0.0, 30.0);
            }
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

    /// Steering (§5.4): autopilot on; with override the ordered
    /// destination. Never done. (Step 5, the sonar report, is not
    /// implemented.)
    fn steering(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> bool {
        let (me, item) = (cx.me(), self.item);
        let player_team = matches!(
            crate::sim::info::team_of(cx.world, me),
            Team::Team1 | Team::Team2
        );
        let Some(user) = cx.world.get::<SteeringState>(item).map(|s| s.user) else {
            return false;
        };
        // Step 1.
        if self.override_control
            && player_team
            && let Some(u) = user.filter(|&u| u != me)
            && crate::sim::ai::body::Body::read(cx.world, u).and_then(|b| b.selected) == Some(item)
        {
            cx.say("DialogSteeringTaken", &[], 0.0, 10.0);
        }
        if let Some(mut s) = cx.world.get_mut::<SteeringState>(item) {
            s.user = Some(me);
        }
        // Step 2.
        if items::condition_pct(cx.world, item) <= 0.0 {
            if super::tasks::repair_success(cx.world, me, item) > REPAIR_FIRST {
                let uid = cx.uid();
                o.add_sub(
                    Objective::new(
                        uid,
                        "repairitem",
                        Kind::RepairItem(Box::new(super::tasks::RepairItem::new(item, true))),
                    ),
                    false,
                );
                return false;
            }
            cx.say("DialogNavTerminalIsBroken", &[], 0.0, 30.0);
        }
        // Step 3.
        if let Some(mut s) = cx.world.get_mut::<SteeringState>(item) {
            s.set_autopilot(true);
        }
        devices::refresh_steering(cx.world, item);
        devices::steering_skill_gain(cx.world, item);
        // Step 4.
        let in_connection = cx
            .world
            .get_resource::<crate::sim::level::LevelRoute>()
            .is_none_or(|r| r.connection);
        let option = self.option.to_ascii_lowercase();
        let departure = matches!(
            option.as_str(),
            "navigateback" | "navigatetodestination" | "navigatetactical"
        );
        if departure && in_connection {
            devices::undock_for_departure(cx.world, item);
        }
        if self.override_control
            && let Some(mut s) = cx.world.get_mut::<SteeringState>(item)
        {
            match option.as_str() {
                "maintainposition" => s.set_maintain_position(),
                "navigateback" if in_connection => s.set_level_destination(Destination::LevelStart),
                "navigatetodestination" if in_connection => {
                    s.set_level_destination(Destination::LevelEnd);
                }
                "navigatetactical" if in_connection => s.set_tactical_destination(None),
                _ => {}
            }
        }
        devices::refresh_steering(cx.world, item);
        // Step 6.
        let spire = cx
            .world
            .get::<SteeringState>(item)
            .is_some_and(|s| !s.maintain_pos() && s.nav.ice_spire_warning);
        if spire && player_team {
            cx.say("dialogicespirespottedsonar", &[], 0.0, 60.0);
        }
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

    /// The planter the tool in hand is used on.
    fn planter(&self, world: &World) -> Option<Entity> {
        self.component?;
        self.target
            .filter(|&t| world.get::<crate::sim::gardening::Planter>(t).is_some())
    }

    /// Moves the hand that swings a tool; returns the phase.
    pub(super) fn swing(&mut self, dt: f32) -> f32 {
        self.sweep += 5.0 * dt;
        self.sweep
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
            let ang = self.swing(cx.dt).sin() / 2.0;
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

    /// Battery (§5.6): sets the recharge speed the option asks for.
    fn charge(&mut self, cx: &mut Cx<'_>, device: usize) -> bool {
        let wanted = match self.option.as_str() {
            "" | "charge" => Some(CHARGE_RATIO),
            other => other.trim().parse::<f32>().ok(),
        };
        let mut net = cx.world.resource_mut::<PowerNet>();
        let Some(Role::Battery(b)) = net.devices_mut().get_mut(device).map(|d| &mut d.role) else {
            return true;
        };
        if self.override_control {
            b.tuned = false;
        }
        if b.tuned {
            return true;
        }
        let most = b.max_recharge_speed();
        let line = match wanted {
            Some(r) if (b.recharge_speed() - most * r).abs() > 0.05 => {
                b.set_recharge_speed(most * r);
                "DialogChargeBatteries"
            }
            None if b.recharge_speed() > 0.0 => {
                b.set_recharge_speed(0.0);
                "DialogStopChargingBatteries"
            }
            _ => return true,
        };
        let rate = (b.recharge_speed() / most * 100.0) as i32;
        if cx.on_player_team() {
            let name = items::name_arg(cx.world, self.item);
            cx.say(
                line,
                &[("itemname", name), ("rate", rate.to_string())],
                1.0,
                10.0,
            );
        }
        true
    }

    /// No longer the current objective.
    pub fn deselected(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        self.drop_ammunition(o, cx);
    }

    /// Child callbacks.
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        let uid = Some(child.uid);
        if uid == self.loading.child {
            self.loaded(cx, done);
            return true;
        }
        if uid == self.goto || uid == self.get_item {
            if uid == self.goto {
                self.goto = None;
            } else {
                self.get_item = None;
                if cx.on_player_team() {
                    match items::left_aboard(cx.world, cx.me(), "reactorfuel") {
                        Some(0) => cx.say("DialogOutOfFuelRods", &[], 0.0, 30.0),
                        Some(n) if n < LOW_ON_RODS => {
                            cx.say("DialogLowOnFuelRods", &[], 0.0, 30.0);
                        }
                        _ => {}
                    }
                }
            }
            if !done {
                o.abandon = true;
            }
            return true;
        }
        // What cannot be found for the work does not end it.
        self.workplace.is_some()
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

/// The item is a turret.
pub fn is_turret(world: &World, item: Entity) -> bool {
    world
        .get::<crate::sim::weapons::Weapon>(item)
        .is_some_and(|w| w.turret.is_some())
}

/// The device index of an item's battery.
pub fn battery(world: &World, item: Entity) -> Option<usize> {
    let net = world.get_resource::<PowerNet>()?;
    let i = net.item_index(world.get::<GameId>(item)?.0)?;
    net.items()[i]
        .devices
        .iter()
        .copied()
        .find(|&d| matches!(net.devices()[d].role, Role::Battery(_)))
}

/// How fast a battery recharges, as a fraction of the fastest.
pub fn recharge_ratio(world: &World, item: Entity) -> f32 {
    let Some((net, d)) = world.get_resource::<PowerNet>().zip(battery(world, item)) else {
        return 0.0;
    };
    match &net.devices()[d].role {
        Role::Battery(b) if b.max_recharge_speed() > 0.0 => {
            b.recharge_speed() / b.max_recharge_speed()
        }
        _ => 0.0,
    }
}

/// The controller an item is operated from (§5.1): a linked one, else a
/// wired one, with one of `tags` (any without); of several wired ones the
/// one that focuses on the item.
pub fn find_controller(world: &World, item: Entity, tags: &[String]) -> Option<Entity> {
    use crate::sim::interaction::ItemInteract;
    let fits = |e: Entity| tags.is_empty() || tags.iter().any(|t| items::has_tag(world, e, t));
    let ii = world.get::<ItemInteract>(item)?;
    let linked = ii.links.iter().copied().find(|&l| {
        fits(l)
            && world
                .get::<ItemInteract>(l)
                .is_some_and(|x| x.first_controller().is_some())
    });
    if linked.is_some() {
        return linked;
    }
    let wired: Vec<Entity> = act::connected_controllers(world, item)
        .into_iter()
        .map(|(e, _)| e)
        .filter(|&e| fits(e))
        .collect();
    let focus = |e: &&Entity| {
        wired.len() > 1
            && crate::sim::interaction::controller::focus_target(world, **e) == Some(item)
    };
    wired.iter().find(focus).or(wired.first()).copied()
}

/// The controller moves its user's limbs.
fn controls_pose(world: &World, item: Entity) -> bool {
    world
        .get::<crate::sim::interaction::ItemInteract>(item)
        .and_then(|i| i.def.first_controller())
        .is_some_and(|c| c.controls_pose())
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
            Role::Reactor(r) => r.load,
            _ => 0.0,
        })
}

/// "Need more fuel" (`reactor.md` §11).
pub fn need_more_fuel(r: &ReactorState, load: f32, conditions: f32, m: f32, c: f32) -> bool {
    if conditions <= c && load > 0.0 {
        return true;
    }
    if r.singular.is_some() {
        return false;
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
    r.singular.is_none()
        && items > 1
        && r.heat(r.ranges.optimal_fission.0) > (r.correct_turbine_output * 1.5).min(90.0)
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

/// The pump (§6) or battery (§7) is "ready" for the option.
pub fn pump_ready(world: &World, pump: Entity, option: &str) -> bool {
    let Some(p) = world.get::<PumpState>(pump) else {
        // A battery: whether it charges as fast as wanted.
        let ratio = recharge_ratio(world, pump);
        return match option {
            "charge" => ratio >= CHARGE_RATIO,
            "stopcharging" => ratio <= 0.0,
            _ => true,
        };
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
