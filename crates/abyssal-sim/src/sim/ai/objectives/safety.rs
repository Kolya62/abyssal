// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Find safety (`AIObjectiveFindSafety`).
//!
//! Rules: docs/specs/ai-human.md §14: the priority with the gear rules
//! (§14.2), the accumulation, the diving-gear step with its retries
//! (§14.3 step 2, §7.1–§7.2), the hull search and the in-room escape
//! (§14.3 step 3, §14.5).
//!
//! The best-hull search rates every hull 0 for crew bots inside a
//! submarine (§14.4, quirk confirmed in the shipped build), so a crew bot
//! inside only uses the in-room escape and can drown in a flooded room it
//! could walk out of. Abyssal deviation (user decision 2026-12-21, on by
//! default, [`AiTweaks::crew_seeks_safe_hull`]): crew bots inside rate the
//! candidates with the path rules the original applies to friendly NPCs and
//! walk to the best hull. The outside branch (no level yet) and the return
//! objective are not implemented.

use abyssal_physics::Vec2;
use bevy_ecs::prelude::Entity;

use super::goto::{GoTo, GoToTarget};
use crate::sim::ai::gear::{self, Check, GearKind, PriorityFacts};
use crate::sim::ai::hulls;
use crate::sim::ai::nav::SeekOptions;
use crate::sim::ai::objective::{self, Cx, Objective};
use crate::sim::ai::pathfinder::Node;
use crate::sim::fire::HullFires;
use crate::sim::water::HullState;

// Matches original behaviour: find safety constants (§14, §21).
const DECAY: f32 = 10.0;
const OUTSIDE: f32 = 80.0;
const GEAR_SEARCH_FLOOR: f32 = 89.0;
const RETRY_TIME: f32 = 5.0;
const MAX_RETRIES: u32 = 2;
const SEARCH_SOON: f32 = 1.0;
const SEARCH_INTERVAL: f32 = 3.0;

/// One best-hull search in progress (§14.4): candidates left to examine.
#[derive(Debug, Clone, PartialEq, Default)]
struct HullSearch {
    left: usize,
    /// Rated candidates (hull, suitability), best first; empty when every
    /// candidate rates 0 (the original's crew rule).
    candidates: Vec<(Entity, f32)>,
    next: usize,
    best: Option<(Entity, f32)>,
    all_unsafe: bool,
}

/// Abyssal's own AI settings (deviations from the original, each with a
/// reason).
#[derive(bevy_ecs::prelude::Resource, Debug, Clone, PartialEq)]
pub struct AiTweaks {
    /// Crew bots inside a submarine search for a safe hull and walk there
    /// (the original's friendly-NPC rule, `ai-human.md` §14.4) instead of
    /// only escaping inside their room (§23 item 1). On by default: the
    /// original's quirk leaves bots drowning in flooded ballast tanks.
    pub crew_seeks_safe_hull: bool,
    /// Bots put diving gear they take off back into the container they
    /// took it from (else the best container, §7.5), and keep wearing it
    /// instead of dropping it when busy or when no container is reachable;
    /// only a bot suffocating in its suit still drops it (§7.4). On by
    /// default: the original leaves suits lying on the floor.
    pub return_diving_gear: bool,
    /// An idle bot standing in a room idle avoids (a wet room such as a
    /// ballast tank, `ai-human.md` §13.2) with no path picks a new room
    /// within about a second instead of wandering there until its 40–60 s
    /// target timer runs out (§13.2 step 9 only shortens nothing). On by
    /// default.
    pub leave_forbidden_rooms: bool,
}

impl Default for AiTweaks {
    fn default() -> Self {
        Self {
            crew_seeks_safe_hull: true,
            return_diving_gear: true,
            leave_forbidden_rooms: true,
        }
    }
}

/// Find safety state.
#[derive(Debug, Clone, PartialEq)]
pub struct FindSafety {
    /// Accumulated priority.
    pub value: f32,
    gear: Option<u64>,
    gear_kind: GearKind,
    gear_failed: bool,
    retries: u32,
    retry_timer: f32,
    pending_reset: bool,
    search_timer: f32,
    search: Option<HullSearch>,
    cannot_find: bool,
    /// The safe hull found by the last finished search.
    safe_hull: Option<Entity>,
    /// The go-to toward the safe hull.
    goto: Option<u64>,
    /// The result of the last finished search.
    found: Option<Entity>,
}

impl Default for FindSafety {
    fn default() -> Self {
        Self {
            value: 0.0,
            gear: None,
            gear_kind: GearKind::Mask,
            gear_failed: false,
            retries: 0,
            retry_timer: 0.0,
            pending_reset: false,
            search_timer: 0.0,
            search: None,
            cannot_find: false,
            safe_hull: None,
            goto: None,
            found: None,
        }
    }
}

/// The retry rule of §14.3 step 2 after a failed gear search: up to two
/// retries while the 5 s timer runs, each flipping suit ↔ mask. Returns
/// the kind to retry with.
pub fn retry(retries: &mut u32, timer: &mut f32, kind: GearKind) -> Option<GearKind> {
    if *retries >= MAX_RETRIES {
        return None;
    }
    *retries += 1;
    *timer = RETRY_TIME;
    Some(kind.flip())
}

/// The retry timer: when it runs out the retry count resets.
pub fn retry_tick(retries: &mut u32, timer: &mut f32, dt: f32) {
    if *timer > 0.0 {
        *timer -= dt;
        if *timer <= 0.0 {
            *retries = 0;
        }
    }
}

/// The accumulation (§14.2) on plain values.
pub fn accumulate(value: f32, safety: f32, low_oxygen: bool, dt: f32) -> f32 {
    let v = if safety > hulls::SAFE {
        if safety >= 100.0 && !low_oxygen {
            0.0
        } else {
            value - DECAY * dt
        }
    } else {
        value + (100.0 - safety) * dt
    };
    v.clamp(0.0, 100.0)
}

impl FindSafety {
    /// New.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reset (keeps the accumulated value).
    pub fn reset(&mut self) {
        self.gear = None;
        self.search = None;
    }

    fn gear_running(&self, o: &Objective) -> bool {
        self.gear
            .is_some_and(|u| o.subs.iter().any(|s| s.uid == u && s.can_complete()))
    }

    /// Priority at sorts (§14.2).
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        let g = cx.brain.gear;
        let order = cx.orders.current_order.as_deref();
        if cx.body.hull.is_none() {
            let legit =
                matches!(order, Some("follow" | "wait" | "return")) || cx.brain.combat_active;
            let suit_ok = gear::has(cx.world, cx.me(), Some(GearKind::Suit), Check::DEFAULT);
            let protection = (!g.low_oxygen && g.immune) || suit_ok;
            return if legit && protection { 0.0 } else { OUTSIDE };
        }
        let need = gear::bot_need(cx, cx.body.hull);
        let check = g.check();
        let facts = PriorityFacts {
            low_oxygen: g.low_oxygen,
            head_in_water: cx.body.head_in_water,
            wears_suit: g.wears_suit,
            has_gear_with_oxygen: g.ignores_oxygen,
            gear_search: self.gear.is_some(),
            need,
            has_suit: gear::has(
                cx.world,
                cx.me(),
                Some(GearKind::Suit),
                Check {
                    suitable: !cx.brain.failed_suit_depth,
                    ..check
                },
            ),
            has_gear: gear::has(cx.world, cx.me(), None, check),
            failed_depth: cx.brain.failed_suit_depth,
        };
        let p = if let Some(p) = gear::safety_gear_priority(&facts) {
            p
        } else if order == Some("follow") || cx.brain.combat_active {
            0.0
        } else {
            self.value
        };
        let mut p = p.clamp(0.0, 100.0);
        if self.gear_running(o) {
            p = p.max(GEAR_SEARCH_FLOOR);
        }
        p
    }

    /// Accumulation (§14.2), every update unless waiting.
    pub fn update(&mut self, _o: &mut Objective, cx: &mut Cx<'_>, waiting: bool) {
        retry_tick(&mut self.retries, &mut self.retry_timer, cx.dt);
        if waiting {
            return;
        }
        if self.pending_reset {
            self.pending_reset = false;
            self.value = 0.0;
            return;
        }
        if cx.body.hull.is_none() {
            return;
        }
        self.value = accumulate(
            self.value,
            cx.brain.current_safety,
            cx.brain.gear.low_oxygen,
            cx.dt,
        );
    }

    /// Children: the gear search (§14.3 step 2).
    pub fn on_child_done(
        &mut self,
        _o: &mut Objective,
        _cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        if Some(child.uid) == self.goto {
            // §14.3 step 3: completion → re-check soon; abandonment → the
            // hull is unreachable.
            self.goto = None;
            if done {
                if _cx.brain.current_safety > hulls::SAFE {
                    self.pending_reset = true;
                }
            } else if let Some(h) = self.safe_hull.take()
                && !_cx.brain.unreachable.contains(&h)
            {
                _cx.brain.unreachable.push(h);
            }
            self.search_timer = self.search_timer.min(SEARCH_SOON);
            return true;
        }
        if Some(child.uid) != self.gear {
            return false;
        }
        self.gear = None;
        self.search_timer = self.search_timer.min(SEARCH_SOON);
        if done {
            self.pending_reset = true;
            self.gear_failed = false;
        } else {
            self.gear_failed = true;
        }
        true
    }

    /// Act (§14.3, §14.5).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if self.pending_reset {
            return;
        }
        // Subobjectives can be dropped while another objective is current
        // (a reset): forget handles that no longer exist, or the go-to is
        // never added again and the bot hangs where it is.
        if self
            .goto
            .is_some_and(|uid| !o.subs.iter().any(|s| s.uid == uid))
        {
            self.goto = None;
        }
        if self
            .gear
            .is_some_and(|uid| !o.subs.iter().any(|s| s.uid == uid))
        {
            self.gear = None;
        }
        self.gear_step(o, cx);
        if self.gear_running(o) {
            return;
        }
        // Step 3: the hull search.
        if cx.brain.current_safety < hulls::SAFE {
            self.search_timer = self.search_timer.min(SEARCH_SOON);
        }
        if self.search_timer > 0.0 {
            self.search_timer -= cx.dt;
        } else if !self.search_step(cx) {
            self.escape(cx);
            return;
        } else {
            self.search_timer = SEARCH_INTERVAL * cx.rand(0.9, 1.1);
            let found = self.found.take();
            self.cannot_find = found.is_none();
            if found.is_some() {
                self.safe_hull = found;
            }
            match self.safe_hull.filter(|&h| Some(h) != cx.body.hull) {
                Some(h) => {
                    let aimed_elsewhere = self.goto.is_some_and(|uid| {
                        o.subs.iter().any(|s| {
                            s.uid == uid
                                && !matches!(&s.kind, objective::Kind::GoTo(g)
                                    if g.target == GoToTarget::Entity(h))
                        })
                    });
                    if aimed_elsewhere {
                        o.remove_sub(self.goto.take());
                    }
                    if self.goto.is_none() {
                        let mut g = GoTo::new(GoToTarget::Entity(h), 50.0);
                        g.speak = false;
                        let uid = cx.uid();
                        self.goto = Some(o.add_sub(
                            Objective::new(uid, "goto", objective::Kind::GoTo(Box::new(g))),
                            false,
                        ));
                    }
                }
                None => o.remove_sub(self.goto.take()),
            }
        }
        if o.subs.iter().any(Objective::can_complete) {
            return;
        }
        self.escape(cx);
    }

    /// §14.3 step 2.
    fn gear_step(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if cx.body.hands_disabled {
            return;
        }
        let suffocating = crate::sim::ai::unequip::suffocating_in_suit(cx);
        let lethal = cx
            .body
            .hull
            .and_then(|h| cx.world.get::<HullState>(h))
            .is_none_or(|h| h.lethal > 0.0);
        if lethal && !cx.brain.gear.pressure_protected && !suffocating && !self.cannot_find {
            return;
        }
        let need = gear::bot_need(cx, cx.body.hull);
        if !(suffocating || gear::lacks(cx, need)) {
            return;
        }
        if self.gear_failed {
            let Some(kind) = retry(&mut self.retries, &mut self.retry_timer, self.gear_kind) else {
                return;
            };
            o.remove_sub(self.gear.take());
            self.gear_failed = false;
            self.add_gear(o, cx, kind);
        } else if self.gear.is_none() {
            self.add_gear(o, cx, need.kind());
        }
    }

    fn add_gear(&mut self, o: &mut Objective, cx: &mut Cx<'_>, kind: GearKind) {
        self.gear_kind = kind;
        let uid = cx.uid();
        self.gear = Some(o.add_sub(super::diving::FindDivingGear::objective(uid, kind), false));
    }

    /// One step of the best-hull search (§14.4); true when finished, with
    /// the result in `found`.
    fn search_step(&mut self, cx: &mut Cx<'_>) -> bool {
        if self.search.is_none() {
            let Some(search) = self.start_search(cx) else {
                self.found = None;
                return true;
            };
            self.search = Some(search);
        }
        let Some(mut s) = self.search.take() else {
            return true;
        };
        if s.candidates.is_empty() {
            // Each call examines one candidate; crew bots inside rate it 0
            // in the original.
            s.left = s.left.saturating_sub(1);
            if s.left == 0 {
                self.found = None;
                return true;
            }
            self.search = Some(s);
            return false;
        }
        if let Some(&(h, value)) = s.candidates.get(s.next)
            && s.best.is_none_or(|(_, b)| value > b)
        {
            let v = self.rate_path(cx, h, value, s.all_unsafe);
            if v > 0.0 && s.best.is_none_or(|(_, b)| v > b) {
                s.best = Some((h, v));
            }
        }
        s.next += 1;
        if s.next >= s.candidates.len() {
            self.found = s.best.map(|(h, _)| h);
            return true;
        }
        self.search = Some(s);
        false
    }

    /// The path rules of the search (§14.4, friendly-NPC branch): a hull
    /// the bot cannot reach rates 0 and is marked unreachable; unsafe hulls
    /// on the way lower the rating, a dangerous one zeroes it.
    fn rate_path(&mut self, cx: &mut Cx<'_>, h: Entity, value: f32, all_unsafe: bool) -> f32 {
        if Some(h) == cx.body.hull {
            return value;
        }
        let Some(p) = super::hull_world(cx.world, h) else {
            return 0.0;
        };
        let t = super::to_host_m(cx.world, p, cx.body.sub);
        let node = |n: &Node| n.hull.is_some();
        let end = move |n: &Node| n.hull == Some(h);
        let opts = SeekOptions {
            node: Some(&node),
            end: Some(&end),
            ..SeekOptions::default()
        };
        let path = cx.nav().find(t, &opts);
        if path.unreachable {
            if !cx.brain.unreachable.contains(&h) {
                cx.brain.unreachable.push(h);
            }
            return 0.0;
        }
        if all_unsafe {
            return value;
        }
        let me = cx.me();
        let pos = cx.body.pos;
        let cur_safety = cx.brain.current_safety;
        let mut seen: Vec<Entity> = Vec::new();
        let mut v = value;
        for &n in &path.nodes {
            let Some(nh) = cx.graph.nodes.get(n).and_then(|n| n.hull) else {
                continue;
            };
            if Some(nh) == cx.body.hull || seen.contains(&nh) {
                continue;
            }
            seen.push(nh);
            if !cx.brain.is_unsafe(Some(nh)) {
                continue;
            }
            let s = cx.brain.safety(cx.world, me, Some(nh), None, pos);
            if s < hulls::SAFE && s < cur_safety {
                return 0.0;
            }
            v -= (100.0 - s) / 4.0;
            if v <= 0.0 {
                return 0.0;
            }
        }
        v
    }

    /// A new search: `None` = finished at once (no candidates, or the
    /// shortcut of §14.4 step 2), else the candidate count.
    fn start_search(&mut self, cx: &mut Cx<'_>) -> Option<HullSearch> {
        let sub = cx.body.sub?;
        let current = cx.body.hull;
        let hulls_list = cx.world.resource::<crate::sim::EntityOrder>().hulls.clone();
        let own: Vec<Entity> = hulls_list
            .iter()
            .copied()
            .filter(|&h| cx.world.get::<HullState>(h).is_some_and(|s| s.sub == sub))
            .collect();
        let all_unsafe = own.iter().all(|&h| cx.brain.is_unsafe(Some(h)));
        if let Some(cur) = current
            && !all_unsafe
        {
            let me = cx.me();
            let pos = cx.body.pos;
            let cur_safety = cx.brain.current_safety;
            let neighbours: Vec<Entity> = hulls::connected(cx.world, cur, 1, false)
                .into_iter()
                .filter(|&h| h != cur)
                .collect();
            let trapped = neighbours.iter().all(|&h| {
                cx.brain.is_unsafe(Some(h)) && {
                    let s = cx.brain.safety(cx.world, me, Some(h), None, pos);
                    s < hulls::SAFE && s < cur_safety
                }
            });
            if trapped {
                return None;
            }
        }
        let min_height = 2.0 * cx.body.height_from_floor;
        let candidates: Vec<Entity> = own
            .iter()
            .copied()
            .filter(|&h| {
                !cx.brain.unreachable.contains(&h)
                    && cx
                        .world
                        .get::<HullState>(h)
                        .is_some_and(|s| s.rect.h as f32 >= min_height)
            })
            .collect();
        if candidates.is_empty() {
            return None;
        }
        let seek = current.is_some()
            && cx
                .world
                .get_resource::<AiTweaks>()
                .is_some_and(|t| t.crew_seeks_safe_hull);
        let mut rated = Vec::new();
        if seek {
            let me = cx.me();
            let pos = cx.body.pos;
            let from = cx.body.world;
            for &h in &candidates {
                let list = hulls::connected(cx.world, h, 1, false);
                let safety = cx.brain.safety(cx.world, me, Some(h), Some(&list), pos);
                let p = super::hull_world(cx.world, h).unwrap_or(from);
                let v = safety * super::distance_factor(from, p, 0.9, 3.0, 10_000.0, 1.0);
                rated.push((h, v));
            }
            // Best first; equal ratings keep the hull order.
            rated.sort_by(|a, b| b.1.total_cmp(&a.1));
        }
        Some(HullSearch {
            left: candidates.len(),
            candidates: rated,
            next: 0,
            best: None,
            all_unsafe,
        })
    }

    /// The simple escape (§14.5).
    fn escape(&mut self, cx: &mut Cx<'_>) {
        let Some(hull) = cx.body.hull else {
            return;
        };
        let mut push = 0.0f32;
        let me = cx.body.pos;
        for &h in &cx.brain.visible.clone() {
            if let Some(f) = cx.world.get::<HullFires>(h) {
                for fs in &f.real {
                    let fx = fs.position[0] + fs.size[0] / 2.0;
                    let d = (me[0] - fx).abs().max(1.0);
                    push += (me[0] - fx).signum() * (100.0 / d).clamp(0.1, 10.0);
                }
            }
            for e in hulls::enemies_in(cx.world, cx.me(), h) {
                let Some(x) = crate::sim::ai::items::world_pos(cx.world, e).map(|p| p[0]) else {
                    continue;
                };
                let d = (cx.body.world[0] - x).abs().max(1.0);
                push += (cx.body.world[0] - x).signum() * (100.0 / d).clamp(0.1, 10.0);
            }
        }
        if push == 0.0 {
            cx.nav().wander_indoor(150.0, true);
            return;
        }
        let Some(hs) = cx.world.get::<HullState>(hull) else {
            return;
        };
        let (left, right) = (hs.rect.x as f32, (hs.rect.x + hs.rect.w) as f32);
        let near_edge = if push > 0.0 {
            right - me[0] < 50.0
        } else {
            me[0] - left < 50.0
        };
        if near_edge {
            cx.brain.steering.reset();
            super::face(cx.world, cx.me(), 0.0, -push);
        } else {
            cx.brain.steering.manual(Vec2::new(push, 0.0));
        }
    }
}
