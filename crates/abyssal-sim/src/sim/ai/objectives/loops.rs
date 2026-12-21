// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Looping objectives: fix leaks, extinguish fires, repair items, pump
//! water, fight intruders.
//!
//! Rules: docs/specs/ai-human.md §10 (framework: timers, reports, ignore
//! list, sync, priority with the 59 cap); docs/specs/ai-objectives.md §2.1,
//! §3.1, §4.1, §6, §9 (targets, validity, values, children).

use bevy_ecs::prelude::{Entity, World};

use super::combat::{Combat, Mode};
use super::lerp;
use super::operate::Operate;
use super::tasks::{ExtinguishFire, FixLeak, RepairItem};
use crate::sim::ai::Reported;
use crate::sim::ai::hulls;
use crate::sim::ai::manager::AUTONOMOUS_CEILING;
use crate::sim::ai::objective::{self, Cx, Kind, Objective};
use crate::sim::characters::Character;
use crate::sim::fire::HullFires;
use crate::sim::repair::ItemRepair;
use crate::sim::walls::{BreachGap, WallState};
use crate::sim::water::{GapState, HullState};
use crate::sim::{EntityOrder, ItemCondition, PumpState, SubIndex};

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
    FightIntruders,
}

impl LoopKind {
    fn tag(&self) -> LoopTag {
        match self {
            Self::FixLeaks { .. } => LoopTag::FixLeaks,
            Self::Extinguish => LoopTag::Extinguish,
            Self::Repair { .. } => LoopTag::Repair,
            Self::PumpWater { .. } => LoopTag::PumpWater,
            Self::FightIntruders => LoopTag::FightIntruders,
        }
    }
}

impl LoopTag {
    // Matches original behaviour: loop settings (ai-human.md §10.6).
    fn requires_reports(self) -> bool {
        !matches!(self, Self::PumpWater)
    }

    fn ignore_interval(self) -> f32 {
        match self {
            Self::Extinguish | Self::FightIntruders => 30.0,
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
        matches!(self.tag(), LoopTag::FixLeaks | LoopTag::Extinguish)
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
                o.subs.clear();
                self.reset();
                self.ignore_timer = 0.0;
            } else {
                self.ignore_timer += cx.dt;
            }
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
        match self.kind {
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
            LoopKind::FightIntruders => order.characters.clone(),
        }
    }

    /// Target validity of this loop for the bot.
    pub fn valid(&self, cx: &Cx<'_>, t: Entity) -> bool {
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

    fn child(&self, o: &Objective, cx: &mut Cx<'_>, t: Entity) -> Option<Objective> {
        let uid = cx.uid();
        let (id, kind) = match &self.kind {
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
            LoopKind::FightIntruders => (
                "combat",
                Kind::Combat(Box::new(Combat::new(t, Mode::Offensive))),
            ),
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
                        .map(|&i| 100.0 - super::super::items::condition_pct(world, i))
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
            LoopKind::FightIntruders => 100.0,
        }
    }

    /// Loop priority (§10.5).
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        let mut t = self.target_value(o, cx);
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
            return o.order_priority;
        }
        lerp(
            0.0,
            AUTONOMOUS_CEILING,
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
            if crate::sim::ai::items::has_tag(world, t, "ballast")
                || crate::sim::ai::items::ignored_by_ai(world, t)
            {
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
        LoopKind::FightIntruders => {
            t != me
                && world
                    .get::<Character>(t)
                    .is_some_and(|c| c.alive && !c.removed && !c.incapacitated && c.hull.is_some())
                && world
                    .get::<crate::sim::characters::Ragdoll>(t)
                    .is_some_and(|r| r.sub == Some(sub))
                && !hulls::friendly(world, me, t)
        }
    }
}
