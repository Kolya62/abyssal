// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Looping objectives: fix leaks, extinguish fires, repair items, pump
//! water, charge batteries, rescue, clean up, load and take apart items,
//! fight intruders, find thieves.
//!
//! Rules: docs/specs/ai-human.md §10 (framework: timers, reports, ignore
//! list, sync, priority with the 59 cap); docs/specs/ai-objectives.md §2.1,
//! §3.1, §4.1, §6, §7, §8.1, §9, §17 (targets, validity, values, children).
//!
//! Gardening (§17.8): [`super::gardening`].

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Entity, World};

use super::combat::{Combat, Mode};
use super::lerp;
use super::loading::Task;
use super::operate::{CHARGE_RATIO, Operate, battery, recharge_ratio};
use super::stowing::{self, Rules};
use super::tasks::{ExtinguishFire, FixLeak, RepairItem};
use crate::sim::ai::manager::AUTONOMOUS_CEILING;
use crate::sim::ai::objective::{self, Cx, Kind, Objective};
use crate::sim::ai::{Reported, conduct, hulls, items};
use crate::sim::characters::Character;
use crate::sim::crew::CrewState;
use crate::sim::fire::HullFires;
use crate::sim::gardening::Planter;
use crate::sim::repair::ItemRepair;
use crate::sim::walls::{BreachGap, WallState};
use crate::sim::water::{GapState, HullState};
use crate::sim::{EntityOrder, ItemCondition, PumpState, SubIndex};

// Matches original behaviour: the loop values of ai-objectives.md §17.
const CARRYING_VALUE: f32 = 49.5;
const SEARCHING_VALUE: f32 = 50.0;

/// The loop types that exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoopTag {
    /// Fix leaks.
    FixLeaks,
    /// Extinguish fires.
    Extinguish,
    /// Repair items.
    Repair,
    /// Pump water.
    PumpWater,
    /// Fight intruders.
    FightIntruders,
    /// Charge batteries.
    ChargeBatteries,
    /// Treat the wounded.
    Rescue,
    /// Put loose items away.
    Cleanup,
    /// Take marked items apart.
    Deconstruct,
    /// Load machines.
    Load,
    /// Search visitors.
    FindThieves,
    /// Tend plants.
    Gardening,
}

/// A loop's kind and settings.
#[derive(Debug, Clone, PartialEq)]
pub enum LoopKind {
    /// Fix leaks with an optional prioritised hull.
    FixLeaks {
        /// Prioritised hull.
        prioritized: Option<Entity>,
    },
    /// Extinguish fires.
    Extinguish,
    /// Repair items.
    Repair {
        /// Relevant skill.
        skill: Option<String>,
        /// Prioritised item.
        prioritized: Option<Entity>,
    },
    /// Pump water.
    PumpWater {
        /// Option.
        option: String,
    },
    /// Fight intruders.
    FightIntruders {
        /// Also in submarines of others (the order to assault).
        anywhere: bool,
    },
    /// Charge batteries.
    ChargeBatteries {
        /// Stop charging them instead.
        stop: bool,
    },
    /// Treat the wounded.
    Rescue,
    /// Put loose items away.
    Cleanup {
        /// The items the player pointed at.
        first: Vec<Entity>,
    },
    /// Take marked items apart.
    Deconstruct {
        /// There is a deconstructor aboard.
        checked: bool,
    },
    /// Load machines.
    Load {
        /// What goes where.
        task: Task,
        /// Only this container.
        only: Option<Entity>,
    },
    /// Search visitors.
    FindThieves {
        /// Time to the next look at what people wear and hold.
        look: f32,
    },
    /// Tend plants.
    Gardening,
}

impl LoopKind {
    fn tag(&self) -> LoopTag {
        match self {
            Self::FixLeaks { .. } => LoopTag::FixLeaks,
            Self::Extinguish => LoopTag::Extinguish,
            Self::Repair { .. } => LoopTag::Repair,
            Self::PumpWater { .. } => LoopTag::PumpWater,
            Self::FightIntruders { .. } => LoopTag::FightIntruders,
            Self::ChargeBatteries { .. } => LoopTag::ChargeBatteries,
            Self::Rescue => LoopTag::Rescue,
            Self::Cleanup { .. } => LoopTag::Cleanup,
            Self::Deconstruct { .. } => LoopTag::Deconstruct,
            Self::Load { .. } => LoopTag::Load,
            Self::FindThieves { .. } => LoopTag::FindThieves,
            Self::Gardening => LoopTag::Gardening,
        }
    }
}

impl LoopTag {
    // Matches original behaviour: loop settings (ai-human.md §10.6).
    fn requires_reports(self) -> bool {
        matches!(
            self,
            Self::FixLeaks
                | Self::Extinguish
                | Self::Repair
                | Self::FightIntruders
                | Self::Rescue
                | Self::Deconstruct
        )
    }

    fn ignore_interval(self) -> f32 {
        match self {
            Self::Extinguish
            | Self::FightIntruders
            | Self::Deconstruct
            | Self::FindThieves
            | Self::Gardening => 30.0,
            Self::Load => 20.0,
            _ => 0.0,
        }
    }

    fn multiplier(self) -> f32 {
        if self == Self::FightIntruders {
            0.2
        } else {
            1.0
        }
    }

    fn max_targets(self) -> usize {
        match self {
            Self::Cleanup => 100,
            Self::Deconstruct => 10,
            _ => usize::MAX,
        }
    }
}

/// Loop state (§10.2).
#[derive(Debug, Clone, PartialEq)]
pub struct LoopObj {
    /// Kind.
    pub kind: LoopKind,
    /// Targets.
    pub targets: Vec<Entity>,
    /// Objective uid per target.
    pub map: Vec<(Entity, u64)>,
    /// Ignored targets.
    pub ignore: Vec<Entity>,
    /// Target update timer.
    pub target_timer: f32,
    /// Sync timer.
    pub sync_timer: f32,
    /// Ignore-list clear timer.
    pub ignore_timer: f32,
}

impl LoopObj {
    /// New loop.
    pub fn new(kind: LoopKind) -> Self {
        Self {
            kind,
            targets: Vec::new(),
            map: Vec::new(),
            ignore: Vec::new(),
            target_timer: 0.0,
            sync_timer: 0.0,
            ignore_timer: 0.0,
        }
    }

    /// Tag.
    pub fn tag(&self) -> LoopTag {
        self.kind.tag()
    }

    /// Forced run.
    pub fn force_run(&self) -> bool {
        matches!(
            self.tag(),
            LoopTag::FixLeaks | LoopTag::Extinguish | LoopTag::Rescue
        )
    }

    /// Reset: ignore list cleared; targets re-collected at once (§9.5).
    pub fn reset(&mut self) {
        self.ignore.clear();
        self.map.clear();
        self.target_timer = 0.0;
    }

    /// Update (§10.3).
    pub fn update(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let interval = self.tag().ignore_interval();
        if interval > 0.0 {
            if self.ignore_timer > interval {
                if self.tag() == LoopTag::Load {
                    self.ignore.clear();
                } else {
                    o.subs.clear();
                    self.reset();
                }
                self.ignore_timer = 0.0;
            } else {
                self.ignore_timer += cx.dt;
            }
        }
        if let LoopKind::FindThieves { look } = &mut self.kind
            && objective::allowed(o, cx)
        {
            super::watch::look_around(cx, look);
        }
        if self.target_timer <= 0.0 {
            self.collect(o, cx);
        } else {
            self.target_timer -= cx.dt;
        }
        if self.sync_timer <= 0.0 {
            let r = cx.rand(0.9, 1.1);
            self.sync_timer = r.min(self.target_timer);
            let gone: Vec<u64> = self
                .map
                .iter()
                .filter(|(t, _)| !self.targets.contains(t))
                .map(|(_, u)| *u)
                .collect();
            o.subs.retain(|s| !gone.contains(&s.uid));
            self.map.retain(|(_, u)| o.has_sub(*u));
        } else {
            self.sync_timer -= cx.dt;
        }
    }

    /// Collecting targets (§10.4).
    fn collect(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let r = cx.rand(0.75, 1.25);
        self.target_timer = target_interval(o.modifier, r, self.tag().multiplier());
        self.targets.clear();
        let reported = reported_of(cx.world, cx.me(), self.tag());
        for t in self.candidates(cx.world) {
            if !o.is_order && self.tag().requires_reports() && !reported.contains(&t) {
                continue;
            }
            if self.ignore.contains(&t) || !self.valid(cx, t) {
                continue;
            }
            self.targets.push(t);
            if self.targets.len() >= self.tag().max_targets() {
                break;
            }
        }
        for t in self.targets.clone() {
            if self.map.iter().any(|(x, _)| *x == t) {
                continue;
            }
            let Some(child) = self.child(o, cx, t) else {
                continue;
            };
            self.map.push((t, child.uid));
            o.subs.push(child);
        }
    }

    fn candidates(&self, world: &World) -> Vec<Entity> {
        let order = world.resource::<EntityOrder>();
        match &self.kind {
            LoopKind::FixLeaks { .. } => order.gaps.clone(),
            LoopKind::Extinguish => order.hulls.clone(),
            LoopKind::Repair { .. } => order
                .items
                .iter()
                .copied()
                .filter(|&i| world.get::<ItemRepair>(i).is_some())
                .collect(),
            LoopKind::PumpWater { .. } => order
                .items
                .iter()
                .copied()
                .filter(|&i| world.get::<PumpState>(i).is_some())
                .collect(),
            LoopKind::FightIntruders { .. } | LoopKind::Rescue | LoopKind::FindThieves { .. } => {
                order.characters.clone()
            }
            LoopKind::ChargeBatteries { .. } => order
                .items
                .iter()
                .copied()
                .filter(|&i| battery(world, i).is_some())
                .collect(),
            LoopKind::Cleanup { .. } => order
                .items
                .iter()
                .copied()
                .filter(|&i| stowing::has_a_place(world, i))
                .collect(),
            LoopKind::Deconstruct { .. } => world
                .get_resource::<CrewState>()
                .map(|c| {
                    c.deconstruct
                        .iter()
                        .filter_map(|&i| items::entity_of(world, i))
                        .collect()
                })
                .unwrap_or_default(),
            LoopKind::Load { only: Some(c), .. } => vec![*c],
            LoopKind::Load { task, only: None } => order
                .items
                .iter()
                .copied()
                .filter(|&i| task.is_container(world, i))
                .collect(),
            LoopKind::Gardening => order
                .items
                .iter()
                .copied()
                .filter(|&i| world.get::<Planter>(i).is_some())
                .collect(),
        }
    }

    /// Target validity of this loop for the bot.
    pub fn valid(&self, cx: &mut Cx<'_>, t: Entity) -> bool {
        let known = self.map.iter().any(|(x, _)| *x == t);
        match &self.kind {
            LoopKind::Gardening => return super::gardening::valid(cx.world, cx.me(), t),
            LoopKind::Rescue => return super::rescue::valid(cx, t),
            LoopKind::FindThieves { .. } => return known || super::watch::valid(cx, t),
            LoopKind::Cleanup { .. } => {
                return (stowing::cleanable(cx.world, cx.me(), t, Rules::CLEANUP)
                    && quiet_room(cx.world, cx.me(), t))
                    || (known && stowing::in_reachable_sub(cx.world, cx.me(), t));
            }
            LoopKind::Deconstruct { .. } => return self.scrap_valid(cx, t, known),
            _ => {}
        }
        // Repair items (§4.1): an item that already has an objective, or the
        // bot's selected item, needs only the base validity (no threshold,
        // skill or "repaired by another" test), so a started repair goes on
        // to full condition.
        if let LoopKind::Repair { .. } = &self.kind
            && let Some(sub) = cx.body.sub
            && (self.map.iter().any(|(x, _)| *x == t) || cx.body.selected == Some(t))
        {
            return super::tasks::repair_target_valid(cx.world, cx.me(), sub, t, None, false);
        }
        valid_target(
            cx.world,
            cx.me(),
            cx.body.sub,
            &self.kind,
            t,
            &cx.brain.visible,
        ) && !(matches!(self.kind, LoopKind::Repair { .. })
            && super::tasks::repaired_by_another(cx, t))
    }

    /// An item somebody may take apart (§17.5).
    fn scrap_valid(&self, cx: &Cx<'_>, t: Entity, known: bool) -> bool {
        let (w, me) = (&*cx.world, cx.me());
        if super::scrapping::needs_company(w, t)
            || cx.others.iter().any(|s| s.e != me && s.scraps == Some(t))
        {
            return false;
        }
        if items::owns(w, me, t) || stowing::cleanable(w, me, t, Rules::SCRAP) {
            return quiet_room(w, me, t);
        }
        known && stowing::in_reachable_sub(w, me, t)
    }

    fn child(&self, o: &Objective, cx: &mut Cx<'_>, t: Entity) -> Option<Objective> {
        let uid = cx.uid();
        let ready = match &self.kind {
            LoopKind::Rescue => Some(Objective::new(
                uid,
                "rescue",
                Kind::Rescue(Box::new(super::rescue::Rescue::new(t))),
            )),
            LoopKind::Cleanup { first } => Some(stowing::StowItem::objective(
                uid,
                t,
                first.contains(&t)
                    || stowing::holder(cx.world, t).is_some_and(|c| first.contains(&c)),
            )),
            LoopKind::Deconstruct { .. } => Some(super::scrapping::ScrapItem::objective(uid, t)),
            LoopKind::Load { task, .. } => {
                Some(super::loading::LoadItem::objective(cx.world, uid, t, task))
            }
            LoopKind::FindThieves { .. } => return super::watch::search_or_pass(cx, t, uid),
            LoopKind::Gardening => Some(super::gardening::Tend::objective(uid, t, false)),
            _ => None,
        };
        if let Some(mut c) = ready {
            c.modifier = o.modifier;
            return Some(c);
        }
        let (id, kind) = match &self.kind {
            LoopKind::ChargeBatteries { stop } => {
                let mut op = Operate::new(t, if *stop { "stopcharging" } else { "charge" });
                op.override_control = cx.orders.has_orders;
                op.require_ready = true;
                ("operateitem", Kind::Operate(Box::new(op)))
            }
            LoopKind::FixLeaks { prioritized } => {
                let is_priority = prioritized.is_some_and(|h| {
                    cx.world.get::<GapState>(t).and_then(|g| g.flow_target) == Some(h)
                });
                (
                    "fixleak",
                    Kind::FixLeak(Box::new(FixLeak::new(t, is_priority))),
                )
            }
            LoopKind::Extinguish => (
                "extinguishfire",
                Kind::ExtinguishFire(Box::new(ExtinguishFire::new(t))),
            ),
            LoopKind::Repair { prioritized, .. } => (
                "repairitem",
                Kind::RepairItem(Box::new(RepairItem::new(t, *prioritized == Some(t)))),
            ),
            LoopKind::PumpWater { option } => {
                let opt = if option.is_empty() {
                    "pumpout"
                } else {
                    option.as_str()
                };
                let mut op = Operate::new(t, opt);
                op.require_ready = true;
                ("operateitem", Kind::Operate(Box::new(op)))
            }
            LoopKind::FightIntruders { .. } => (
                "combat",
                Kind::Combat(Box::new(Combat::new(
                    t,
                    // The crew arrests escortees instead of killing them
                    // (`ai-objectives.md` §9).
                    if crate::sim::info::team_of(cx.world, cx.me()) == Team::Team1
                        && conduct::is_escorted(cx.world, t)
                    {
                        Mode::Arrest
                    } else {
                        Mode::Offensive
                    },
                ))),
            ),
            _ => return None,
        };
        let mut c = Objective::new(uid, id, kind);
        c.modifier = if matches!(self.kind, LoopKind::PumpWater { .. }) {
            1.0
        } else {
            o.modifier
        };
        Some(c)
    }

    /// The loop's target value.
    fn target_value(&self, o: &Objective, cx: &Cx<'_>) -> f32 {
        let n = self.targets.len();
        if n == 0 {
            return 0.0;
        }
        let world = &*cx.world;
        match &self.kind {
            LoopKind::FixLeaks { .. } => {
                let f = cx
                    .others
                    .iter()
                    .filter(|s| s.e != cx.me() && s.current_is(LoopTag::FixLeaks))
                    .count() as f32;
                let sum: f32 = self.targets.iter().map(|&g| leak_severity(world, g)).sum();
                if o.is_order {
                    let r = if f > 0.0 { n as f32 / f } else { 1.0 };
                    return sum * r;
                }
                let k = self
                    .targets
                    .iter()
                    .filter(|&&g| {
                        world
                            .get::<GapState>(g)
                            .is_some_and(|g| !g.is_room_to_room())
                    })
                    .count() as f32;
                let r = if k == 0.0 {
                    1.0
                } else if f > 0.0 {
                    k / f
                } else {
                    1.0
                };
                let all = cx.others.len().max(1) as f32;
                if f > 0.0 && (r <= 1.0 || f > 5.0 || f / all > 0.75) {
                    return 0.0;
                }
                sum * r
            }
            LoopKind::Extinguish => {
                if self
                    .targets
                    .iter()
                    .any(|h| Some(*h) == cx.body.hull || cx.brain.visible.contains(h))
                {
                    return 100.0;
                }
                self.targets
                    .iter()
                    .map(|&h| 100.0 * fire_severity(world, h))
                    .sum()
            }
            LoopKind::Repair { .. } => {
                let f = cx
                    .others
                    .iter()
                    .filter(|s| s.e != cx.me() && s.current_is(LoopTag::Repair))
                    .count() as f32;
                if o.is_order {
                    return self
                        .targets
                        .iter()
                        .map(|&i| 100.0 - items::condition_pct(world, i))
                        .sum();
                }
                let all = cx.others.len().max(1) as f32;
                let nf = n as f32;
                if f > 0.0 && (nf / f <= 1.0 || f > 5.0 || f / all > 0.75) {
                    return 0.0;
                }
                let r = if f > 0.0 { nf / f } else { 1.0 };
                self.targets
                    .iter()
                    .map(|&i| super::tasks::item_target_priority(cx, i, 0.4))
                    .sum::<f32>()
                    * r
            }
            LoopKind::PumpWater { option } => {
                let flow = |p: Entity| {
                    world
                        .get::<PumpState>(p)
                        .map_or(0.0, |s| s.flow_percentage.abs())
                };
                if option == "stoppumping" {
                    self.targets.iter().map(|&p| flow(p)).fold(0.0, f32::max)
                } else {
                    self.targets
                        .iter()
                        .map(|&p| 100.0 * (1.0 - flow(p) / 100.0))
                        .fold(0.0, f32::max)
                }
            }
            LoopKind::FightIntruders { .. } => 100.0,
            LoopKind::ChargeBatteries { stop } => self
                .targets
                .iter()
                .map(|&b| {
                    let r = recharge_ratio(world, b);
                    if *stop {
                        100.0 * r
                    } else {
                        lerp(100.0, 0.0, (CHARGE_RATIO - r).abs())
                    }
                })
                .fold(0.0, f32::max),
            LoopKind::Rescue => super::rescue::urgency(o, cx, &self.targets),
            LoopKind::Cleanup { .. } | LoopKind::Deconstruct { .. } | LoopKind::Load { .. } => {
                if o.is_order {
                    o.rank(false)
                } else {
                    CARRYING_VALUE
                }
            }
            LoopKind::FindThieves { .. } => {
                if o.subs.is_empty() || cx.body.climbing {
                    0.0
                } else {
                    SEARCHING_VALUE
                }
            }
            LoopKind::Gardening => 0.0, // summed in `priority`
        }
    }

    /// No longer the current objective: what is in hand falls.
    pub fn deselected(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        for s in &o.subs {
            match &s.kind {
                Kind::Stow(k) => k.drop_target(cx),
                Kind::Scrap(k) => k.drop_target(cx),
                _ => {}
            }
        }
        if self.tag() == LoopTag::FindThieves {
            crate::sim::characters::drag::release(cx.world, cx.body.e);
        }
    }

    /// Orders to carry things: no hurry while nothing is on its way, and
    /// none at all without a deconstructor.
    fn before_priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let still = |s: &Objective| match &s.kind {
            Kind::Load(l) => !l.busy() || s.priority <= 0.0,
            _ => s.subs.is_empty(),
        };
        if o.is_order
            && matches!(self.tag(), LoopTag::Cleanup | LoopTag::Load)
            && !self.targets.is_empty()
            && o.subs.iter().all(still)
        {
            o.force_walk = true;
        }
        if let LoopKind::Deconstruct { checked } = &mut self.kind
            && o.is_order
            && !*checked
        {
            *checked = true;
            if !super::scrapping::any_deconstructor(cx) {
                cx.say(
                    "orderdialogself.deconstructitem.nodeconstructor",
                    &[],
                    5.0,
                    30.0,
                );
                o.abandon = true;
            }
        }
    }

    /// Loop priority (§10.5).
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        self.before_priority(o, cx);
        let mut t = self.target_value(o, cx);
        if self.tag() == LoopTag::Gardening {
            o.force_walk = true;
            for planter in self.targets.clone() {
                t += super::gardening::urgency(cx, planter);
            }
        }
        if let Some(first) = o.subs.first_mut() {
            let p = objective::raw_priority(first, cx);
            first.priority = p;
            if p > t {
                t = p;
            }
        }
        if t < 1.0 {
            return 0.0;
        }
        if o.is_order {
            return if self.tag() == LoopTag::Cleanup {
                t
            } else {
                o.rank(false)
            };
        }
        let most = if self.tag() == LoopTag::Rescue && self.targets.contains(&cx.me()) {
            super::rescue::EMERGENCY
        } else {
            AUTONOMOUS_CEILING
        };
        lerp(
            0.0,
            most,
            ((o.devotion + t * o.modifier) / 100.0).clamp(0.0, 1.0),
        )
    }

    /// A child finished (§10.4 step 3).
    pub fn on_child_done(
        &mut self,
        _o: &mut Objective,
        cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        let Some(i) = self.map.iter().position(|(_, u)| *u == child.uid) else {
            return true;
        };
        let (target, _) = self.map.remove(i);
        if done {
            // Removed from every crew bot's reported set.
            if let Some(mut r) = cx.world.get_resource_mut::<Reported>() {
                for (k, v) in r.0.iter_mut() {
                    if k.1 == self.tag() {
                        v.retain(|t| *t != target);
                    }
                }
            }
        } else {
            self.ignore.push(target);
            self.target_timer = self.target_timer.min(0.1);
        }
        true
    }
}

/// The item's room neither burns nor holds an active enemy.
fn quiet_room(world: &World, me: Entity, item: Entity) -> bool {
    super::item_hull(world, item).is_some_and(|h| {
        world.get::<HullFires>(h).is_none_or(|f| f.real.is_empty())
            && hulls::enemies_in(world, me, h).is_empty()
    })
}

/// The target update interval (`ai-human.md` §10.4 step 1) for a
/// priority modifier, a U(0.75, 1.25) draw and the type's multiplier.
pub fn target_interval(modifier: f32, draw: f32, multiplier: f32) -> f32 {
    1.0 / (modifier * draw).clamp(0.1, 1.0) * multiplier
}

/// The reported targets of a bot for a loop type.
pub fn reported_of(world: &World, bot: Entity, tag: LoopTag) -> Vec<Entity> {
    world
        .get_resource::<Reported>()
        .and_then(|r| r.0.get(&(bot, tag)).cloned())
        .unwrap_or_default()
}

/// Leak severity `S(g)` (`ai-objectives.md` §2.1).
pub fn leak_severity(world: &World, g: Entity) -> f32 {
    let Some(gs) = world.get::<GapState>(g) else {
        return 0.0;
    };
    let size = gs.size();
    let factor = lerp(1.0, 10.0, (size / 200.0).clamp(0.0, 1.0));
    let s = factor * gs.open;
    if gs.is_room_to_room() {
        s.min(100.0)
    } else {
        (10.0 * s).clamp(10.0, 100.0)
    }
}

/// Fire severity `F(h)` (`ai-objectives.md` §3.1).
pub fn fire_severity(world: &World, h: Entity) -> f32 {
    world.get::<HullFires>(h).map_or(0.0, |f| {
        (f.real.iter().map(|s| s.size[0]).sum::<f32>() / 500.0).clamp(0.0, 1.0)
    })
}

/// Validity of a loop target for a bot (used by the loops and the report
/// hand-off).
pub fn valid_target(
    world: &World,
    me: Entity,
    sub: Option<usize>,
    kind: &LoopKind,
    t: Entity,
    _visible: &[Entity],
) -> bool {
    let Some(sub) = sub else {
        return false;
    };
    match kind {
        LoopKind::FixLeaks { .. } => {
            let Some(b) = world.get::<BreachGap>(t) else {
                return false;
            };
            let Some(wall) = world.get::<WallState>(b.wall) else {
                return false;
            };
            let Some(g) = world.get::<GapState>(t) else {
                return false;
            };
            wall.max_health > 0.0 && g.open > 0.0 && !g.links.is_empty() && g.sub == sub
        }
        LoopKind::Extinguish => {
            world.get::<HullState>(t).is_some_and(|h| h.sub == sub)
                && world
                    .get::<HullFires>(t)
                    .is_some_and(|f| !f.real.is_empty())
                && !crate::sim::ballast_flora::hull_has_flora(world, t, sub)
        }
        LoopKind::Repair { skill, .. } => {
            super::tasks::repair_target_valid(world, me, sub, t, skill.as_deref(), true)
        }
        LoopKind::PumpWater { option } => {
            if world.get::<SubIndex>(t).map(|s| s.0) != Some(sub) {
                return false;
            }
            if items::has_tag(world, t, "ballast") || items::ignored_by_ai(world, t) {
                return false;
            }
            if world
                .get::<ItemCondition>(t)
                .is_some_and(|c| c.value <= 0.0)
                || crate::sim::ballast_flora::claimed_by_flora(world, t)
            {
                return false;
            }
            // Not auto-controlled (`ai-objectives.md` §6): a pump driven by
            // signals (e.g. a water detector) is left to its circuit, or the
            // bot and the circuit keep switching it back and forth.
            if world
                .get::<PumpState>(t)
                .is_some_and(|p| p.is_auto_controlled())
            {
                return false;
            }
            let Some(hull) = super::item_hull(world, t) else {
                return false;
            };
            if world
                .get::<HullFires>(hull)
                .is_some_and(|f| !f.real.is_empty())
                || !hulls::enemies_in(world, me, hull).is_empty()
            {
                return false;
            }
            !super::operate::pump_ready(world, t, option)
        }
        LoopKind::FightIntruders { anywhere } => {
            let theirs = world
                .get::<crate::sim::characters::Ragdoll>(t)
                .and_then(|r| r.sub);
            let near = theirs == Some(sub)
                || *anywhere
                    && theirs.is_some_and(|s| {
                        world
                            .get_resource::<crate::sim::docking::DockedSubs>()
                            .is_some_and(|d| d.connected(sub).contains(&s))
                    });
            near && t != me
                && world
                    .get::<Character>(t)
                    .is_some_and(|c| c.alive && !c.removed && !c.incapacitated && c.hull.is_some())
                && !hulls::friendly(world, me, t)
                && !crate::sim::characters::drag::ability_flag(world, t, "ignoredbyenemyai")
                && !world
                    .get::<crate::sim::ai::targets::AiTarget>(t)
                    .is_some_and(crate::sim::ai::targets::AiTarget::is_indetectable)
        }
        LoopKind::ChargeBatteries { stop } => {
            let at = conduct::sub_of(world, t);
            let team = at.map(|s| conduct::sub_team(world, s));
            let mine = conduct::sub_team(world, sub);
            let ratio = recharge_ratio(world, t);
            let ready = if *stop {
                ratio <= 0.0
            } else {
                ratio >= CHARGE_RATIO
            };
            !ready
                && !battery_off(world, t)
                && !items::ignored_by_ai(world, t)
                && crate::sim::ai::nav::interactable(world, me, t)
                && conduct::subs_connected(world, Some(sub), at)
                && team == Some(mine)
                && items::condition_pct(world, t) > 0.0
                && !crate::sim::ballast_flora::claimed_by_flora(world, t)
                && super::item_hull(world, t)
                    .is_some_and(|h| hulls::enemies_in(world, me, h).is_empty())
        }
        LoopKind::Load { task, .. } => {
            super::loading::valid_container(world, me, t, task) && quiet_room(world, me, t)
        }
        // Judged with the bot's own knowledge (`LoopObj::valid`).
        _ => false,
    }
}

/// The battery's output is switched off.
fn battery_off(world: &World, item: Entity) -> bool {
    use crate::sim::power::{PowerNet, Role};
    world
        .get_resource::<PowerNet>()
        .zip(battery(world, item))
        .is_some_and(|(n, d)| matches!(&n.devices()[d].role, Role::Battery(b) if b.output_disabled))
}
