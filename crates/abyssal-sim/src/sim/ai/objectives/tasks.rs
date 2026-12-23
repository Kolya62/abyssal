// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! One-target task objectives: fix one leak, extinguish the fires of one
//! hull, repair one item.
//!
//! Rules: docs/specs/ai-objectives.md §2.2 (fix leak), §3.2–§3.3
//! (extinguish fire), §4.1–§4.2 (repair items validity, priorities, act).
//!
//! Simplified: the extinguisher's sweep is not reproduced; "can see the hull" is the visible-hull test; required
//! repair items are fetched one requirement at a time with get-item.

use bevy_ecs::prelude::{Entity, World};

use super::get_item::GetItem;
use super::goto::{EndFilter, GoTo, GoToTarget};
use super::operate::Operate;
use super::{aim_at, distance_factor, face, gap_world, hull_world, lerp};
use crate::sim::ai::items::{self, condition_pct, ignored_by_ai};
use crate::sim::ai::nav::{can_reach, interactable};
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::ai::{hulls, objectives::loops::LoopTag};
use crate::sim::fire::HullFires;
use crate::sim::interaction::{Force, ItemInteract, act};
use crate::sim::repair::{ItemRepair, percent_of_default_max};
use crate::sim::repair_tool::RepairToolLibrary;
use crate::sim::water::{GapState, HullState};
use crate::sim::{ItemCondition, ItemRef, SubIndex};

/// The first repair-tool component of an item: (component, range,
/// barrel x).
pub fn repair_tool(world: &World, item: Entity) -> Option<(usize, f32, f32, f32)> {
    let prefab = world.get::<ItemRef>(item)?.prefab;
    let lib = world.get_resource::<RepairToolLibrary>()?;
    let t = lib.tools(prefab)?.tools.first()?;
    Some((t.component, t.range, t.barrel_pos[0], t.extinguish_amount))
}

/// The welder reach (§5.8): range + barrel x + 2 × arm length (m; the
/// unit mix-up adds about 1 px).
pub fn reach(range: f32, barrel_x: f32, arm_m: f32) -> f32 {
    range + barrel_x + 2.0 * arm_m
}

/// How much farther (px) a leak may be for a bot that hangs at the lower end
/// of its way on a ladder.
///
/// Deviation (`ai-objectives.md` §2.2): with its feet at the floor the
/// climber's shoulder is about 192 px above a leak right under the ladder, the
/// reach is 186, so whether it ever began to weld was left to chance. Once it
/// welds, a climber counts as in range anyway (§5.8 step 5).
const LADDER_SLACK: f32 = 10.0;

/// The extra reach of a climber whose way ends where it is (a new way being
/// planned changes nothing about that).
pub(super) fn ladder_slack(cx: &Cx<'_>) -> f32 {
    let path = cx.brain.steering.path.as_ref();
    if cx.body.climbing && path.is_some_and(|p| p.finished()) {
        LADDER_SLACK
    } else {
        0.0
    }
}

// ---------------------------------------------------------------------------
// Fix leak.

/// With fewer welding fuel tanks aboard the bot says so (§2.2).
const LOW_ON_FUEL: usize = 4;

/// Fix one leak (§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct FixLeak {
    /// The gap.
    pub gap: Entity,
    /// The gap's flow hull is the prioritised hull.
    pub is_priority: bool,
    get_tool: Option<u64>,
    refuel: Option<u64>,
    operate: Option<u64>,
    goto: Option<u64>,
}

impl FixLeak {
    /// New.
    pub fn new(gap: Entity, is_priority: bool) -> Self {
        Self {
            gap,
            is_priority,
            get_tool: None,
            refuel: None,
            operate: None,
            goto: None,
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.get_tool = None;
        self.refuel = None;
        self.operate = None;
        self.goto = None;
    }

    fn fixed(world: &World, gap: Entity) -> bool {
        world.get::<GapState>(gap).is_none_or(|g| g.open <= 0.0)
    }

    /// Completed when the gap is gone or closed.
    pub fn completed(&self, cx: &Cx<'_>) -> bool {
        Self::fixed(cx.world, self.gap)
    }

    /// Priority (§2.2).
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        let mut c = 1.0;
        let my_flow = cx
            .world
            .get::<GapState>(self.gap)
            .and_then(|g| g.flow_target);
        for s in cx.others {
            if s.e == cx.me() || s.controlled {
                continue;
            }
            match s.fix_leak_gap {
                Some(g) if g == self.gap => return 0.0,
                Some(g) if cx.world.get::<GapState>(g).and_then(|g| g.flow_target) == my_flow => {
                    c = 0.1;
                    break;
                }
                _ => {}
            }
        }
        let max = 60.0 - if self.is_priority { 1.0 } else { 2.0 };
        if self.operate.is_some_and(|u| o.has_sub(u)) {
            return max;
        }
        let Some(p) = gap_world(cx.world, self.gap) else {
            return 0.0;
        };
        let dx = (p[0] - cx.body.world[0]).abs();
        let dy = (p[1] - cx.body.world[1]).abs();
        let mut d = if self.is_priority || (dx < 200.0 && dy < 100.0) {
            1.0
        } else {
            lerp(1.0, 0.1, ((dx + 3.0 * dy) / 3000.0).clamp(0.0, 1.0))
        };
        if cx
            .world
            .get::<GapState>(self.gap)
            .is_some_and(|g| cx.body.hull.is_some_and(|h| g.links.contains(&h)))
        {
            d *= 2.0;
        }
        let sev = if self.is_priority {
            1.0
        } else {
            super::loops::leak_severity(cx.world, self.gap) / 100.0
        };
        lerp(
            0.0,
            max,
            (o.devotion / 100.0 + sev * d * o.modifier * c).clamp(0.0, 1.0),
        )
    }

    /// Act (§2.2).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let me = cx.me();
        // 1. Tool.
        let tool = items::find_in_inventory(cx.world, me, &["weldingequipment"]);
        let Some(tool) = tool else {
            let uid = cx.uid();
            o.try_add(&mut self.get_tool, || {
                Some(Objective::new(
                    uid,
                    "getitem",
                    Kind::GetItem(Box::new(GetItem::tags(&["weldingequipment"], true))),
                ))
            });
            return;
        };
        // 2. Repair tool component.
        let Some((k, range, barrel, _)) = repair_tool(cx.world, tool) else {
            o.abandon = true;
            return;
        };
        // 3. Fuel.
        let has_inventory = !items::contained(cx.world, tool).is_empty()
            || cx
                .world
                .get::<crate::sim::GameId>(tool)
                .and_then(|g| {
                    cx.world
                        .get_resource::<crate::sim::inventory::Inventories>()
                        .map(|s| !s.owned_by(g.0).is_empty())
                })
                .unwrap_or(false);
        if has_inventory {
            let fuelled = items::contained(cx.world, tool).into_iter().any(|i| {
                items::matches(cx.world, i, "weldingfuel")
                    && cx
                        .world
                        .get::<ItemCondition>(i)
                        .is_some_and(|c| c.value > 0.0)
            });
            if !fuelled {
                let uid = cx.uid();
                o.try_add(&mut self.refuel, || {
                    let mut g = GetItem::tags(&["weldingfuel"], false);
                    g.contain_into = Some(tool);
                    // Whatever else is in the welder comes out (§2.2 step 3).
                    g.remove_existing = true;
                    Some(Objective::new(
                        uid,
                        "containitem",
                        Kind::GetItem(Box::new(g)),
                    ))
                });
                return;
            }
        }
        // 4.
        if !o.subs.is_empty() {
            return;
        }
        let Some(p) = gap_world(cx.world, self.gap) else {
            return;
        };
        let r = reach(range, barrel, cx.body.arm);
        // §2.2 step 5: `toLeak` is measured from the aim source.
        let to = [p[0] - cx.body.aim[0], p[1] - cx.body.aim[1]];
        // A leak near the feet is welded crouching.
        // Matches original behaviour: the box beside and below the hands.
        if !cx.body.in_water && to[0].abs() < 100.0 && to[1] < 0.0 && to[1] > -150.0 {
            cx.brain.crouch = true;
        }
        let d = to[0].hypot(to[1]);
        if d < r + ladder_slack(cx) {
            // 6. Operate the tool.
            let gap = self.gap;
            let uid = cx.uid();
            o.try_add(&mut self.operate, || {
                let mut op = Operate::new(tool, "");
                op.component = Some(k);
                op.target = Some(gap);
                op.require_equip = true;
                Some(Objective::new(
                    uid,
                    "operateitem",
                    Kind::Operate(Box::new(op)),
                ))
            });
        } else {
            // 7. Go to the leak.
            let gap = self.gap;
            let speak = self.is_priority;
            let uid = cx.uid();
            o.try_add(&mut self.goto, || {
                let mut g = GoTo::new(GoToTarget::Entity(gap), r);
                g.from_aim = true;
                g.end_filter = EndFilter::LeakHull(gap);
                g.cannot_reach = Some("DialogCannotReachLeak");
                g.speak = speak;
                g.priority = Some(0.0);
                Some(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))))
            });
        }
    }

    /// Child callbacks (§2.2).
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        let uid = Some(child.uid);
        if uid == self.get_tool || uid == self.refuel {
            if uid == self.refuel {
                self.refuel = None;
                match items::left_aboard(cx.world, cx.me(), "weldingfuel") {
                    Some(0) => cx.say("DialogOutOfWeldingFuel", &[], 0.0, 30.0),
                    Some(n) if n < LOW_ON_FUEL => {
                        cx.say("DialogLowOnWeldingFuel", &[], 0.0, 30.0);
                    }
                    _ => {}
                }
            }
            if !done {
                if uid == self.get_tool && cx.orders.current_order.as_deref() == Some("fixleaks") {
                    cx.say("dialogcannotfindweldingequipment", &[], 0.0, 10.0);
                }
                o.abandon = true;
            }
            return true;
        }
        if uid == self.operate {
            if done && Self::fixed(cx.world, self.gap) {
                o.completed = true;
            } else {
                o.abandon = true;
            }
            return true;
        }
        if uid == self.goto {
            self.goto = None;
            if !done {
                if Self::fixed(cx.world, self.gap) {
                    o.completed = true;
                } else if let Some(p) = gap_world(cx.world, self.gap) {
                    let d = (p[0] - cx.body.aim[0]).hypot(p[1] - cx.body.aim[1]);
                    if d > 2.0 * 186.0 {
                        o.abandon = true;
                    }
                }
            }
            return true;
        }
        false
    }
}

// ---------------------------------------------------------------------------
// Extinguish fire.

/// Extinguish the fires of one hull (§3.2–§3.3).
#[derive(Debug, Clone, PartialEq)]
pub struct ExtinguishFire {
    /// The hull.
    pub hull: Entity,
    get_item: Option<u64>,
    goto: Option<u64>,
    sweep: f32,
}

impl ExtinguishFire {
    /// New.
    pub fn new(hull: Entity) -> Self {
        Self {
            hull,
            get_item: None,
            goto: None,
            sweep: 0.0,
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.get_item = None;
        self.goto = None;
    }

    /// Completed when the hull has no fires.
    pub fn completed(&self, cx: &Cx<'_>) -> bool {
        cx.world
            .get::<HullFires>(self.hull)
            .is_none_or(|f| f.real.is_empty())
    }

    fn in_range(&self, cx: &Cx<'_>) -> bool {
        cx.world.get::<HullFires>(self.hull).is_some_and(|f| {
            f.real
                .iter()
                .any(|s| hulls::in_damage_box(s.position, s.size, cx.body.pos))
        })
    }

    /// Priority (§3.2).
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        let ordered = cx.orders.has("extinguishfires");
        if !ordered && !hulls::enemies_in(cx.world, cx.me(), self.hull).is_empty() {
            o.abandon = true;
            return 0.0;
        }
        let in_range = self.in_range(cx);
        let sev = if in_range {
            1.0
        } else {
            super::loops::fire_severity(cx.world, self.hull)
        };
        let d = if Some(self.hull) == cx.body.hull {
            1.0
        } else if cx.brain.visible.contains(&self.hull) {
            0.75
        } else {
            // Quirk: the bot's Y is used as the x coordinate.
            let hy = cx
                .body
                .hull
                .and_then(|h| hull_world(cx.world, h))
                .map_or(cx.body.world[1], |p| p[1]);
            let me = [cx.body.world[1], hy];
            let t = hull_world(cx.world, self.hull).unwrap_or(me);
            distance_factor(me, t, 0.1, 3.0, 5000.0, 1.0)
        };
        lerp(
            0.0,
            100.0,
            (o.devotion / 100.0 + sev * d * o.modifier).clamp(0.0, 1.0),
        )
    }

    /// Act (§3.3).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let me = cx.me();
        let ext = items::find_in_inventory(cx.world, me, &["fireextinguisher"])
            .filter(|&e| items::in_hands(cx.world, me, e));
        let Some(ext) = ext else {
            let uid = cx.uid();
            let added = o.try_add(&mut self.get_item, || {
                Some(Objective::new(
                    uid,
                    "getitem",
                    Kind::GetItem(Box::new(GetItem::tags(&["fireextinguisher"], true))),
                ))
            });
            if added {
                cx.say("DialogFindExtinguisher", &[], 2.0, 30.0);
            }
            return;
        };
        let Some((k, range, _, _)) = repair_tool(cx.world, ext) else {
            o.abandon = true;
            return;
        };
        let Some(fire) = cx
            .world
            .get::<HullFires>(self.hull)
            .and_then(|f| f.real.first().cloned())
        else {
            return;
        };
        let Some(cur) = cx.body.hull else {
            o.abandon = true;
            return;
        };
        let sub_origin = crate::sim::ai::body::origin(
            cx.world,
            cx.world.get::<HullState>(self.hull).map(|h| h.sub),
        );
        let fire_world = [
            fire.position[0] + sub_origin[0],
            fire.position[1] + sub_origin[1],
        ];
        let x_dist = (cx.body.world[0] - fire_world[0]).abs();
        let cur_y = hull_world(cx.world, cur).map_or(0.0, |p| p[1]);
        let tgt_y = hull_world(cx.world, self.hull).map_or(0.0, |p| p[1]);
        let y_dist = if !cx.body.climbing && (cur_y - tgt_y).abs() < 1.0 {
            0.0
        } else {
            (cur_y - fire_world[1]).abs()
        };
        let dist = x_dist + y_dist;
        let can_see = Some(self.hull) == cx.body.hull || cx.brain.visible.contains(&self.hull);
        let in_range = dist < range;
        let in_damage = hulls::in_damage_box(fire.position, fire.size, cx.body.pos) && can_see;
        let move_closer = !in_damage && (!in_range || !can_see);
        let operate = !move_closer || (dist < 1.2 * range && can_see);
        if operate {
            self.sweep += 10.0 * cx.dt;
            let target = [fire_world[0], fire_world[1] + self.sweep.sin() * 20.0];
            aim_at(cx.world, me, target, true);
            face(cx.world, me, cx.body.world[0], target[0]);
            crate::sim::repair_tool::use_by_character(cx.world, me, ext, k);
            if self.completed(cx) {
                cx.say_at("DialogPutOutFire", &[], Some(self.hull), 0.0, 10.0);
            }
            o.force_walk = true;
        }
        if move_closer {
            let hull = self.hull;
            let uid = cx.uid();
            o.try_add(&mut self.goto, || {
                let mut g = GoTo::new(GoToTarget::World(fire_world), 0.8 * range);
                g.cannot_reach = Some("DialogCannotReachFire");
                g.priority = Some(0.0);
                let _ = hull;
                Some(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))))
            });
        } else if !operate || in_damage {
            o.remove_sub(self.goto.take());
            cx.brain.steering.reset();
        }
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
        if uid == self.get_item {
            if !done {
                if cx.orders.has("extinguishfires") {
                    cx.say("dialogcannotfindfireextinguisher", &[], 0.0, 10.0);
                }
                o.abandon = true;
            }
            return true;
        }
        if uid == self.goto {
            self.goto = None;
            if !done {
                o.abandon = true;
            }
            return true;
        }
        false
    }
}

// ---------------------------------------------------------------------------
// Repair items.

/// Mean degree of success of the bot over an item's repairables.
pub fn repair_success(world: &World, me: Entity, item: Entity) -> f32 {
    let Some(r) = world.get::<ItemRepair>(item) else {
        return 0.0;
    };
    if r.units.is_empty() {
        return 0.0;
    }
    let level = |id: &str| crate::sim::info::skill_level(world, me, id);
    r.units
        .iter()
        .map(|u| {
            crate::sim::repair::math::degree_of_success(
                &u.def.skills,
                u.def.skill_requirement_multiplier,
                Some(&level),
            )
        })
        .sum::<f32>()
        / r.units.len() as f32
}

/// Item target priority `P(i, b, req)` (§4.1).
pub fn item_target_priority(cx: &Cx<'_>, item: Entity, req: f32) -> f32 {
    let Some(c) = cx.world.get::<ItemCondition>(item) else {
        return 0.0;
    };
    let damage = lerp(1.0, 0.0, if c.max > 0.0 { c.value / c.max } else { 1.0 });
    let succ = repair_success(cx.world, cx.me(), item);
    if succ < req {
        return 0.0;
    }
    100.0 * (damage * succ).clamp(0.0, 1.0)
}

/// "Repaired by another" (`ai-objectives.md` §4.1): a player of the team is
/// a current fixer, or another bot whose current repair-items objective's
/// first child repairs the item does it at least as well.
pub fn repaired_by_another(cx: &Cx<'_>, item: Entity) -> bool {
    if let Some(r) = cx.world.get::<ItemRepair>(item) {
        for u in &r.units {
            if let Some(f) = u.fixer
                && f != cx.me()
                && cx.others.iter().any(|s| s.e == f && s.controlled)
            {
                return true;
            }
        }
    }
    let mine = repair_success(cx.world, cx.me(), item);
    cx.others.iter().any(|s| {
        s.e != cx.me()
            && !s.controlled
            && s.repair_item == Some(item)
            && s.current_is(LoopTag::Repair)
            && mine <= repair_success(cx.world, s.e, item)
    })
}

/// Validity of a repair target (§4.1, without "repaired by another", which
/// needs the other bots' summaries: [`repaired_by_another`]); `threshold` =
/// also the repair threshold and relevant skill tests.
pub fn repair_target_valid(
    world: &World,
    me: Entity,
    sub: usize,
    item: Entity,
    skill: Option<&str>,
    threshold: bool,
) -> bool {
    if ignored_by_ai(world, item) || !interactable(world, me, item) {
        return false;
    }
    if crate::sim::ballast_flora::claimed_by_flora(world, item) {
        return false;
    }
    let Some(c) = world.get::<ItemCondition>(item) else {
        return false;
    };
    if c.value >= c.max {
        return false;
    }
    if world.get::<SubIndex>(item).map(|s| s.0) != Some(sub) {
        return false;
    }
    let Some(r) = world.get::<ItemRepair>(item) else {
        return false;
    };
    if let Some(h) = super::item_hull(world, item)
        && (world
            .get::<HullFires>(h)
            .is_some_and(|f| !f.real.is_empty())
            || !hulls::enemies_in(world, me, h).is_empty())
    {
        return false;
    }
    if !threshold {
        return true;
    }
    let pct = percent_of_default_max(world, item).unwrap_or(100.0);
    if !r.units.iter().any(|u| pct < u.def.repair_threshold) {
        return false;
    }
    if let Some(s) = skill
        && !r.units.iter().any(|u| {
            u.def
                .skills
                .iter()
                .any(|k| k.identifier.eq_ignore_ascii_case(s))
        })
    {
        return false;
    }
    true
}

/// Repair one item (§4.2).
#[derive(Debug, Clone, PartialEq)]
pub struct RepairItem {
    /// The item.
    pub item: Entity,
    /// Prioritised.
    pub is_priority: bool,
    wait: f32,
    check_timer: f32,
    last_condition: f32,
    get_item: Option<u64>,
    goto: Option<u64>,
}

impl RepairItem {
    /// New.
    pub fn new(item: Entity, is_priority: bool) -> Self {
        Self {
            item,
            is_priority,
            wait: 0.0,
            check_timer: 0.0,
            last_condition: 0.0,
            get_item: None,
            goto: None,
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.wait = 0.0;
        self.get_item = None;
        self.goto = None;
    }

    /// Completed at full condition.
    pub fn completed(&self, cx: &Cx<'_>) -> bool {
        cx.world
            .get::<ItemCondition>(self.item)
            .is_none_or(|c| c.value >= c.max)
    }

    fn repairing(&self, cx: &Cx<'_>) -> bool {
        cx.body.selected == Some(self.item)
            && cx
                .world
                .get::<ItemRepair>(self.item)
                .is_some_and(|r| r.units.iter().any(|u| u.fixer == Some(cx.me())))
    }

    fn by_another(&self, cx: &Cx<'_>) -> bool {
        repaired_by_another(cx, self.item)
    }

    /// Priority (§4.2).
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        if o.abandon {
            if self.repairing(cx)
                && let Some(r) = cx.world.get::<ItemRepair>(self.item).cloned()
            {
                for u in &r.units {
                    crate::sim::repair::ai_stop_repair(
                        cx.world,
                        self.item,
                        u.def.component,
                        cx.me(),
                    );
                }
            }
            return o.priority;
        }
        if ignored_by_ai(cx.world, self.item) {
            o.abandon = true;
            return 0.0;
        }
        if self.by_another(cx) {
            o.completed = true;
            return 0.0;
        }
        if crate::sim::ballast_flora::claimed_by_flora(cx.world, self.item) {
            return 0.0;
        }
        let pos = items::world_pos(cx.world, self.item).unwrap_or(cx.body.world);
        let same_hull = super::item_hull(cx.world, self.item) == cx.body.hull;
        let d = if self.is_priority || same_hull {
            1.0
        } else {
            distance_factor(cx.body.world, pos, 0.25, 5.0, 4000.0, 1.0)
        };
        let req = if cx
            .orders
            .orders
            .iter()
            .any(|(i, _)| i.starts_with("repair"))
        {
            0.0
        } else {
            0.4
        };
        let sev = if self.is_priority {
            1.0
        } else {
            item_target_priority(cx, self.item, req) / 100.0
        };
        let selected = self.repairing(cx);
        let bonus = if selected { 90.0 } else { 0.0 };
        let dv = (o.devotion + bonus) / 100.0;
        let max = 60.0
            - if self.is_priority {
                1.0
            } else if selected {
                2.0
            } else {
                3.0
            };
        let w = repair_weight(cx.world, self.item);
        lerp(0.0, max, (dv + sev * d * w * o.modifier).clamp(0.0, 1.0))
    }

    /// Act (§4.2).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let me = cx.me();
        let Some(r) = cx.world.get::<ItemRepair>(self.item).cloned() else {
            o.abandon = true;
            return;
        };
        let Some(unit) = r.units.first() else {
            o.abandon = true;
            return;
        };
        let k = unit.def.component;
        // 1. Required items (the repairable's requirements; equipped).
        let required: Vec<Vec<String>> = cx
            .world
            .get::<ItemInteract>(self.item)
            .and_then(|i| i.components.get(k))
            .map(|c| {
                c.required
                    .iter()
                    .filter(|q| !q.optional && !q.identifiers.is_empty())
                    .map(|q| q.identifiers.clone())
                    .collect()
            })
            .unwrap_or_default();
        for ids in &required {
            let tags: Vec<&str> = ids.iter().map(String::as_str).collect();
            let held = items::held(cx.world, me)
                .into_iter()
                .any(|h| tags.iter().any(|t| items::matches(cx.world, h, t)));
            if !held {
                let uid = cx.uid();
                o.try_add(&mut self.get_item, || {
                    Some(Objective::new(
                        uid,
                        "getitem",
                        Kind::GetItem(Box::new(GetItem::tags(&tags, true))),
                    ))
                });
                return;
            }
        }
        if !o.subs.is_empty() {
            return;
        }
        // Condition check every 1 s.
        self.check_timer -= cx.dt;
        if self.check_timer <= 0.0 && self.repairing(cx) {
            self.check_timer = 1.0;
            let c = cx
                .world
                .get::<ItemCondition>(self.item)
                .map_or(0.0, |c| c.value);
            if c < self.last_condition {
                o.abandon = true;
                return;
            }
            self.last_condition = c;
        }
        if can_reach(cx.world, me, self.item) {
            self.wait += cx.dt;
            if self.wait < 0.5 {
                return;
            }
            let pos = items::world_pos(cx.world, self.item).unwrap_or(cx.body.world);
            face(cx.world, me, cx.body.world[0], pos[0]);
            cx.brain.steering.reset();
            if let Some(f) = unit.fixer
                && f != me
            {
                let better = cx.others.iter().any(|s| s.e == f && s.controlled)
                    || repair_success(cx.world, f, self.item)
                        > repair_success(cx.world, me, self.item);
                if better {
                    o.abandon = true;
                    return;
                }
            }
            let selected = crate::sim::ai::body::Body::read(cx.world, me).and_then(|b| b.selected);
            if selected != Some(self.item)
                && !act::try_interact(cx.world, me, self.item, Force::Use)
                && !act::try_interact(cx.world, me, self.item, Force::Select)
            {
                act::set_selected(cx.world, me, Some(self.item));
            }
            if unit.fixer != Some(me) {
                crate::sim::repair::ai_start_repair(cx.world, self.item, k, me);
            }
        } else {
            self.wait = 0.0;
            let item = self.item;
            let ce = cx
                .world
                .get::<ItemInteract>(item)
                .map_or(120.0, |i| i.def.interact_distance)
                + crate::sim::interaction::reach::local_rect(cx.world, item)
                    .map_or(0.0, |r| r.w.max(r.h) as f32 / 2.0);
            let speak = self.is_priority;
            let uid = cx.uid();
            o.try_add(&mut self.goto, || {
                let mut g = GoTo::new(GoToTarget::Entity(item), ce);
                g.end_filter = EndFilter::NearItem(item);
                g.cannot_reach = Some("DialogCannotReachTarget");
                g.speak = speak;
                g.priority = Some(0.0);
                Some(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))))
            });
        }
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
        if uid == self.goto || uid == self.get_item {
            if uid == self.goto {
                self.goto = None;
            } else {
                self.get_item = None;
            }
            if !done {
                if uid == Some(child.uid) && cx.orders.current_order.is_some() {
                    cx.say("dialogcannotfindrequireditemtorepair", &[], 0.0, 10.0);
                }
                o.abandon = true;
            }
            return true;
        }
        false
    }
}

/// The highest `ItemRepairPriorities` weight among the item's tags (1 if
/// none).
pub fn repair_weight(world: &World, item: Entity) -> f32 {
    let Some(crew) = world.get_resource::<crate::sim::info::Crew>() else {
        return 1.0;
    };
    let tags = items::item_tags(world, item);
    let mut best: Option<f32> = None;
    for p in &crew.content.jobs.repair_priorities {
        if tags.iter().any(|t| t.eq_ignore_ascii_case(&p.tag)) {
            best = Some(best.map_or(p.priority, |b: f32| b.max(p.priority)));
        }
    }
    best.unwrap_or(1.0)
}

/// Condition percentage helper re-export for reports.
pub fn pct(world: &World, item: Entity) -> f32 {
    condition_pct(world, item)
}
