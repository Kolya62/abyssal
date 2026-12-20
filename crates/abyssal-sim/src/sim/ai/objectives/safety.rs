// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Find safety (`AIObjectiveFindSafety`).
//!
//! Rules: docs/specs/ai-human.md §14. The best-hull search rates every
//! hull 0 for crew bots inside a submarine (§14.4, quirk confirmed in the
//! shipped build), so a crew bot inside only uses the in-room escape
//! (§14.5 "simple escape"); that is what runs here. Diving-gear fetching
//! (§14.3 step 2) and the return objective are hooks: no suit lockers are
//! searched yet.

use abyssal_physics::Vec2;

use crate::sim::ai::hulls;
use crate::sim::ai::objective::{Cx, Objective};
use crate::sim::fire::HullFires;
use crate::sim::water::HullState;

// Matches original behaviour: find safety constants (§14, §21).
const DECAY: f32 = 10.0;
const OUTSIDE: f32 = 80.0;

/// Find safety state.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FindSafety {
    /// Accumulated priority.
    pub value: f32,
}

impl FindSafety {
    /// New.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reset (keeps the accumulated value).
    pub fn reset(&mut self) {}

    /// Priority at sorts (§14.2).
    pub fn priority(&mut self, _o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        if cx.body.sub.is_none() {
            let legit = cx
                .orders
                .current_order
                .as_deref()
                .is_some_and(|o| matches!(o, "follow" | "wait" | "return"));
            return if legit && cx.brain.protected {
                0.0
            } else {
                OUTSIDE
            };
        }
        if cx.orders.current_order.as_deref() == Some("follow") {
            return 0.0;
        }
        self.value.clamp(0.0, 100.0)
    }

    /// Accumulation (§14.2), every update unless waiting.
    pub fn update(&mut self, _o: &mut Objective, cx: &mut Cx<'_>, waiting: bool) {
        if waiting || cx.body.sub.is_none() {
            return;
        }
        let s = cx.brain.current_safety;
        if s > hulls::SAFE {
            self.value -= DECAY * cx.dt;
            if s >= 100.0 {
                self.value = 0.0;
            }
        } else {
            self.value += (100.0 - s) * cx.dt;
        }
        self.value = self.value.clamp(0.0, 100.0);
    }

    /// No children are added here.
    pub fn on_child_done(
        &mut self,
        _o: &mut Objective,
        _cx: &mut Cx<'_>,
        _child: &Objective,
        _done: bool,
    ) -> bool {
        true
    }

    /// Act (§14.3, §14.5).
    pub fn act(&mut self, _o: &mut Objective, cx: &mut Cx<'_>) {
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
