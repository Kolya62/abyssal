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
//! submarine (§14.4, quirk confirmed in the shipped build), so it runs one
//! candidate per call and ends without a hull; a crew bot inside then uses
//! the in-room escape. The friendly-NPC path rules, the outside branch
//! (no level yet) and the return objective are not implemented.

use abyssal_physics::Vec2;
use bevy_ecs::prelude::Entity;

use crate::sim::ai::gear::{self, Check, GearKind, PriorityFacts};
use crate::sim::ai::hulls;
use crate::sim::ai::objective::{Cx, Objective};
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
            // Crew bots inside never find a hull (§14.4).
            self.cannot_find = true;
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

    /// One step of the best-hull search (§14.4); true when finished
    /// (always without a hull for crew bots inside).
    fn search_step(&mut self, cx: &mut Cx<'_>) -> bool {
        if self.search.is_none() {
            let Some(left) = self.start_search(cx) else {
                return true;
            };
            self.search = Some(HullSearch { left });
        }
        let Some(s) = self.search.as_mut() else {
            return true;
        };
        // Each call examines one candidate; crew bots inside rate it 0.
        s.left = s.left.saturating_sub(1);
        if s.left == 0 {
            self.search = None;
            return true;
        }
        false
    }

    /// A new search: `None` = finished at once (no candidates, or the
    /// shortcut of §14.4 step 2), else the candidate count.
    fn start_search(&mut self, cx: &mut Cx<'_>) -> Option<usize> {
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
        let n = own
            .iter()
            .filter(|&&h| {
                !cx.brain.unreachable.contains(&h)
                    && cx
                        .world
                        .get::<HullState>(h)
                        .is_some_and(|s| s.rect.h as f32 >= min_height)
            })
            .count();
        (n > 0).then_some(n)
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
