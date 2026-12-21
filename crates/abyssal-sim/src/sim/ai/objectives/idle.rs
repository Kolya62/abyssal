// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Idle (`AIObjectiveIdle`): random target hulls, standing and wandering.
//!
//! Rules: docs/specs/ai-human.md §13.
//!
//! Not implemented (systems missing): the autonomous retry (§13.2 step 2,
//! the manager recreates on its own), dragging, cleanup while idling
//! (§13.4), spacing to other bots and chairs (§13.5 steps 2–4), outpost
//! module preferences.

use abyssal_content::jobs::IdleBehavior;
use bevy_ecs::prelude::Entity;

use super::{distance_factor, hull_world, to_host_m};
use crate::sim::ai::nav::{SeekOptions, stop_climbing};
use crate::sim::ai::objective::{Cx, Objective};
use crate::sim::ai::pathfinder::Node;
use crate::sim::water::HullState;

// Matches original behaviour: idle constants (§13, §21).
const MIN_HULL_WIDTH: f32 = 200.0;
const WALK_MIN: f32 = 5.0;
const WALK_MAX: f32 = 10.0;

/// Intervals of a behaviour (§13.1): new target, stand still.
pub fn intervals(b: IdleBehavior) -> ([f32; 2], [f32; 2]) {
    match b {
        IdleBehavior::Passive | IdleBehavior::StayInHull => ([60.0, 120.0], [30.0, 60.0]),
        IdleBehavior::Active => ([40.0, 60.0], [20.0, 40.0]),
        IdleBehavior::Patrol => ([15.0, 30.0], [5.0, 10.0]),
    }
}

/// Idle state.
#[derive(Debug, Clone, PartialEq)]
pub struct Idle {
    /// Behaviour.
    pub behavior: IdleBehavior,
    /// Target hull.
    pub target: Option<Entity>,
    /// Time to the next target.
    pub timer: f32,
    /// Stand-still timer.
    pub stand: f32,
    /// Walk duration.
    pub walk: f32,
    /// Margin of the "low" timer rule.
    pub margin: f32,
    /// Searching (candidates collected).
    pub searching: bool,
    /// Candidate hulls with weights.
    pub candidates: Vec<(Entity, f32)>,
    /// The stay-in-hull bot's hull.
    pub stay_hull: Option<Entity>,
}

impl Idle {
    /// A new idle with the construction draws (§13.1).
    pub fn new(behavior: IdleBehavior, cx: &mut Cx<'_>) -> Self {
        let stand = cx.rand(-10.0, 10.0);
        let walk = cx.rand(0.0, 10.0);
        let _chair = cx.rand(0.0, 5.0);
        Self {
            behavior,
            target: None,
            timer: 0.0,
            stand,
            walk,
            margin: 0.0,
            searching: false,
            candidates: Vec::new(),
            stay_hull: None,
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.searching = false;
        self.candidates.clear();
    }

    /// Deselection hook.
    pub fn deselected(&mut self) {}

    fn forbidden(cx: &Cx<'_>, h: Option<Entity>) -> bool {
        h.is_none_or(|h| cx.world.get::<HullState>(h).is_none_or(|s| s.is_wet_room))
    }

    /// The "low" rule (§13.2 step 9): applied only while the timer exceeds
    /// the margin; it builds a floor and never shortens a running timer.
    pub fn apply_low(&mut self) {
        let (target, _) = intervals(self.behavior);
        if self.timer <= self.margin {
            return;
        }
        self.margin = (self.margin + 0.5).min(target[0]);
        self.timer = self.timer.max(self.margin);
    }

    fn high(&mut self) {
        let (target, _) = intervals(self.behavior);
        self.timer = self.timer.max(target[0]);
        self.margin = 0.0;
    }

    /// Act (§13.2).
    pub fn act(&mut self, _o: &mut Objective, cx: &mut Cx<'_>) {
        if !cx.brain.steering.indoor {
            return;
        }
        super::deselect(cx.world, cx.me());
        // Step 5.
        if self.behavior == IdleBehavior::StayInHull
            && self.stay_hull.is_none()
            && !Self::forbidden(cx, cx.body.hull)
        {
            self.stay_hull = cx.body.hull;
        }
        // Step 6.
        let path_unsafe = cx.brain.steering.path.as_ref().is_some_and(|p| {
            p.nodes
                .iter()
                .any(|&n| cx.brain.is_unsafe(cx.graph.nodes[n].hull))
        });
        let mut valid = self.target.is_some() && !Self::forbidden(cx, self.target) && !path_unsafe;
        // Step 7.
        if self.behavior == IdleBehavior::StayInHull
            && let Some(h) = self.stay_hull
            && !Self::forbidden(cx, Some(h))
            && valid
        {
            if cx.brain.is_unsafe(Some(h)) {
                cx.brain.mark_dirty(h);
            } else {
                self.target = Some(h);
                self.navigate(cx);
                return;
            }
        }
        // Step 8.
        if valid
            && let Some(t) = self.target
            && cx.world.get::<HullState>(t).map(|s| s.sub) != cx.body.sub
        {
            valid = false;
        }
        // Step 9.
        let (target_iv, _) = intervals(self.behavior);
        if !valid || (Self::forbidden(cx, cx.body.hull) && cx.brain.steering.path_finished()) {
            self.apply_low();
        } else if cx.body.climbing && cx.brain.steering.acc.y.abs() > 0.9 {
            self.high();
        }
        // Step 10.
        if self.timer <= 0.0 {
            if !self.searching {
                self.collect(cx);
                self.searching = true;
            } else if self.candidates.is_empty() {
                self.high();
                self.searching = false;
            } else {
                let total: f32 = self.candidates.iter().map(|c| c.1).sum();
                let mut r = cx.rand(0.0, 1.0) * total;
                let mut pick = self.candidates.len() - 1;
                for (i, c) in self.candidates.iter().enumerate() {
                    if r < c.1 {
                        pick = i;
                        break;
                    }
                    r -= c.1;
                }
                let (hull, _) = self.candidates[pick];
                let Some(p) = hull_world(cx.world, hull) else {
                    self.candidates.remove(pick);
                    return;
                };
                let t = to_host_m(cx.world, p, cx.body.sub);
                let unsafe_hulls = cx.brain.unsafe_hulls.clone();
                let current = cx.body.hull;
                let node = move |n: &Node| {
                    n.hull.is_some()
                        && (n.hull == current || !n.hull.is_some_and(|h| unsafe_hulls.contains(&h)))
                };
                let end = move |n: &Node| {
                    n.hull == Some(hull) && n.stairs.is_none() && n.ladder.is_none()
                };
                let opts = SeekOptions {
                    node: Some(&node),
                    end: Some(&end),
                    ..SeekOptions::default()
                };
                let path = cx.nav().find(t, &opts);
                if path.unreachable {
                    self.candidates.remove(pick);
                    cx.brain.steering.reset();
                    self.target = None;
                    self.apply_low();
                    return;
                }
                self.target = Some(hull);
                cx.brain.steering.path = Some(path);
                cx.brain.steering.target = Some(t);
                cx.brain.steering.path_timer = cx.brain.steering.path_timer.min(1.0);
                cx.brain.steering.dirty = false;
                self.timer = cx.rand(target_iv[0], target_iv[1]);
                self.margin = 0.0;
                self.searching = false;
                return;
            }
        }
        // Step 11.
        self.timer -= cx.dt;
        // Step 12.
        self.navigate(cx);
    }

    fn navigate(&mut self, cx: &mut Cx<'_>) {
        let Some(t) = self.target else {
            self.wander(cx);
            return;
        };
        if cx.brain.steering.path.is_none() {
            self.wander(cx);
            return;
        }
        if cx.body.hull == Some(t) && cx.brain.steering.path_finished() {
            if cx.body.climbing {
                cx.brain.steering.reset();
                stop_climbing(cx.world, cx.me());
            } else {
                self.wander(cx);
            }
            return;
        }
        let Some(p) = hull_world(cx.world, t) else {
            self.target = None;
            return;
        };
        let host = to_host_m(cx.world, p, cx.body.sub);
        let node = |n: &Node| n.hull.is_some();
        let end = move |n: &Node| n.hull == Some(t) && n.stairs.is_none() && n.ladder.is_none();
        let opts = SeekOptions {
            node: Some(&node),
            end: Some(&end),
            ..SeekOptions::default()
        };
        cx.seek_path(host, &opts);
        if cx.brain.steering.path_unreachable() {
            cx.brain.steering.reset();
        }
    }

    /// Candidate hulls (§13.3).
    fn collect(&mut self, cx: &mut Cx<'_>) {
        self.candidates.clear();
        let Some(sub) = cx.body.sub else {
            return;
        };
        let hulls = cx.world.resource::<crate::sim::EntityOrder>().hulls.clone();
        let me = cx.body.world;
        let head = cx.body.size[1] + cx.body.height_from_floor;
        for h in hulls {
            let Some(s) = cx.world.get::<HullState>(h) else {
                continue;
            };
            if s.sub != sub || s.is_wet_room || cx.brain.is_unsafe(Some(h)) {
                continue;
            }
            let width = s.rect.w as f32;
            if width < MIN_HULL_WIDTH || (s.rect.h as f32) < head {
                continue;
            }
            let Some(p) = hull_world(cx.world, h) else {
                continue;
            };
            let mut df = distance_factor(me, p, 0.0, 5.0, 2500.0, 1.0);
            if self.behavior == IdleBehavior::Patrol {
                df = 1.0 - df;
            }
            let water = (2.0 * s.water_percentage()).clamp(0.0, 100.0) / 100.0;
            let w = width * df * (1.0 - water);
            if w > 0.0 {
                self.candidates.push((h, w));
            }
        }
    }

    /// Wander and stand still (§13.5).
    fn wander(&mut self, cx: &mut Cx<'_>) {
        if cx.body.climbing {
            cx.brain.steering.reset();
            stop_climbing(cx.world, cx.me());
            return;
        }
        let (_, stand) = intervals(self.behavior);
        if !cx.body.in_water && cx.body.hull.is_some() {
            self.stand -= cx.dt;
            if self.stand > 0.0 {
                self.walk = cx.rand(WALK_MIN, WALK_MAX);
                cx.brain.steering.reset();
                return;
            }
            if self.stand < -self.walk {
                self.stand = cx.rand(stand[0], stand[1]);
            }
        }
        cx.nav().wander_indoor(150.0, true);
    }
}
