// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Go to, follow and wait (`AIObjectiveGoTo`).
//!
//! Rules: docs/specs/ai-human.md §15; navigation contract
//! docs/specs/ai-pathfinding.md §9.
//!
//! Not implemented (systems missing): the powered-suit check (§15.2 step
//! 2), diving gear fetching (step 9), hole seeking and scooters while
//! swimming (step 11), mimicking a followed character's gear.

use bevy_ecs::prelude::Entity;

use super::{face, hull_world, item_hull, to_host_m};
use crate::sim::ai::manager::RUN_PRIORITY;
use crate::sim::ai::nav::{SeekOptions, can_reach};
use crate::sim::ai::objective::{Cx, Objective};
use crate::sim::ai::pathfinder::Node;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::water::{GapState, HullState};

// Matches original behaviour: go-to constants (§21).
const MIN_CLOSE_ENOUGH: f32 = 50.0;
const PATH_WAIT: f32 = 3.0;
/// The non-order go-to priority.
pub const DEFAULT_PRIORITY: f32 = 10.0;

/// Where a go-to goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GoToTarget {
    /// An entity (item, character, hull, gap).
    Entity(Entity),
    /// A world point.
    World([f32; 2]),
}

/// End-node filters the task objectives pass.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum EndFilter {
    /// Any node.
    #[default]
    Any,
    /// Not on a ladder (unless in water) and within 150 px of the item
    /// (`ai-objectives.md` §11.1).
    NearItem(Entity),
    /// The node's hull has the gap or is linked to one of its hulls
    /// (`ai-objectives.md` §2.2 step 7).
    LeakHull(Entity),
}

/// Go-to state (§15).
#[derive(Debug, Clone, PartialEq)]
pub struct GoTo {
    /// Target.
    pub target: GoToTarget,
    /// Close-enough distance (px).
    pub close_enough: f32,
    /// Never completes (follow, wait).
    pub repeat: bool,
    /// A follow order.
    pub follow: bool,
    /// A wait order.
    pub wait: bool,
    /// Allowed to go outside.
    pub allow_outside: bool,
    /// End-node filter.
    pub end_filter: EndFilter,
    /// The cannot-reach line.
    pub cannot_reach: Option<&'static str>,
    /// Speak the cannot-reach line.
    pub speak: bool,
    /// Walk.
    pub force_walk: bool,
    /// Override priority (task children use the parent's).
    pub priority: Option<f32>,
    /// Path wait timer.
    pub path_wait: f32,
    /// Done following this tick.
    pub done_following: bool,
}

impl GoTo {
    /// A go-to with a close-enough distance (≥ 50).
    pub fn new(target: GoToTarget, close_enough: f32) -> Self {
        Self {
            target,
            close_enough: close_enough.max(MIN_CLOSE_ENOUGH),
            repeat: false,
            follow: false,
            wait: false,
            allow_outside: false,
            end_filter: EndFilter::Any,
            cannot_reach: None,
            speak: false,
            force_walk: false,
            priority: None,
            path_wait: PATH_WAIT,
            done_following: false,
        }
    }

    /// Reset (§9.5).
    pub fn reset(&mut self) {
        self.path_wait = PATH_WAIT;
        self.done_following = false;
    }

    /// The target's world position, `None` when gone.
    pub fn target_pos(&self, cx: &Cx<'_>) -> Option<[f32; 2]> {
        match self.target {
            GoToTarget::World(p) => Some(p),
            GoToTarget::Entity(e) => {
                let w = &*cx.world;
                if let Some(c) = w.get::<Character>(e) {
                    if c.removed {
                        return None;
                    }
                    let rd = w.get::<Ragdoll>(e)?;
                    let physics = w.get_resource::<crate::sim::Physics>()?;
                    let pose = rd.collider_pose(physics.0.solver())?;
                    let spaces = crate::sim::interaction::reach::Spaces::capture(w);
                    return Some(spaces.to_world(pose.position, rd.sub));
                }
                if w.get::<HullState>(e).is_some() {
                    return hull_world(w, e);
                }
                if w.get::<GapState>(e).is_some() {
                    return super::gap_world(w, e);
                }
                crate::sim::ai::items::world_pos(w, e)
            }
        }
    }

    /// The target hull.
    pub fn target_hull(&self, cx: &Cx<'_>) -> Option<Entity> {
        match self.target {
            GoToTarget::World(p) => {
                let sub = cx.body.sub?;
                let o = crate::sim::ai::body::origin(cx.world, Some(sub));
                let hulls = cx.world.resource::<crate::sim::EntityOrder>().hulls.clone();
                crate::sim::ai::graph::hull_at(cx.world, &hulls, sub, [p[0] - o[0], p[1] - o[1]])
            }
            GoToTarget::Entity(e) => {
                let w = &*cx.world;
                if let Some(c) = w.get::<Character>(e) {
                    return c.hull;
                }
                if w.get::<HullState>(e).is_some() {
                    return Some(e);
                }
                if let Some(g) = w.get::<GapState>(e) {
                    return g.flow_target.or_else(|| g.links.first().copied());
                }
                item_hull(w, e)
            }
        }
    }

    fn target_is_self(&self, cx: &Cx<'_>) -> bool {
        self.target == GoToTarget::Entity(cx.me())
    }

    /// Close enough (§15.3).
    pub fn close_enough(&self, cx: &Cx<'_>) -> bool {
        let Some(p) = self.target_pos(cx) else {
            return false;
        };
        let hull = self.target_hull(cx);
        if hull.is_some() && hull == cx.body.hull && cx.brain.steering.path_finished() {
            return true;
        }
        if cx.body.climbing
            && let Some(path) = &cx.brain.steering.path
            && !path.finished()
            && !path.at_end()
            && p[1] > cx.body.world[1]
        {
            return false;
        }
        let d = (p[0] - cx.body.world[0]).hypot(p[1] - cx.body.world[1]);
        d < self.close_enough
    }

    /// Priority (§15.1).
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        if self.target_pos(cx).is_none() && !o.is_order {
            o.abandon = true;
        }
        if let GoToTarget::Entity(e) = self.target
            && self.follow
            && cx
                .world
                .get::<Character>(e)
                .is_some_and(|c| !c.alive && !o.is_order)
        {
            o.abandon = true;
            return 0.0;
        }
        if let Some(p) = self.priority {
            return p;
        }
        if o.is_order {
            o.order_priority
        } else {
            DEFAULT_PRIORITY
        }
    }

    /// The run decision when the go-to is the current objective (§15.6).
    pub fn run(&self, cx: &Cx<'_>) -> bool {
        if self.force_walk {
            return false;
        }
        let Some(p) = self.target_pos(cx) else {
            return false;
        };
        let dx = (p[0] - cx.body.world[0]).abs();
        let dy = (p[1] - cx.body.world[1]).abs();
        if cx.body.sub.is_none() {
            dx.hypot(dy) > 300.0
        } else {
            dy > 100.0 || dx > 500.0
        }
    }

    /// Act (§15.2).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let Some(target) = self.target_pos(cx) else {
            self.abandon(o, cx);
            return;
        };
        if self.target_is_self(cx) {
            cx.brain.steering.reset();
            return;
        }
        super::deselect(cx.world, cx.me());
        let hull = self.target_hull(cx);
        // Step 6: unreachable and unsafe targets.
        if !self.follow {
            let mut unreachable = hull.is_some_and(|h| cx.brain.unreachable.contains(&h));
            if !cx.orders.current_ignores_unsafe
                && (self.wait || !cx.orders.has_orders)
                && let Some(h) = hull
                && cx.brain.is_unsafe(Some(h))
            {
                cx.brain.mark_dirty(h);
                unreachable = true;
            }
            if unreachable {
                cx.brain.steering.reset();
                self.path_wait -= cx.dt;
                if self.path_wait <= 0.0 {
                    if self.repeat {
                        self.path_wait = PATH_WAIT;
                        self.say_cannot_reach(cx);
                    } else {
                        self.abandon(o, cx);
                    }
                }
                return;
            }
        }
        // Step 7: path wait.
        if cx.brain.steering.indoor {
            if cx.brain.steering.path_null_or_unreachable() {
                cx.brain.steering.reset();
                self.path_wait -= cx.dt;
                if self.path_wait <= 0.0 {
                    self.path_wait = PATH_WAIT;
                    if self.repeat {
                        if !self.done_following {
                            self.say_cannot_reach(cx);
                        }
                    } else {
                        self.abandon(o, cx);
                        return;
                    }
                }
            } else if cx.brain.steering.has_valid_path(true, false) {
                self.path_wait = PATH_WAIT;
            }
        }
        // Step 10: done following.
        if self.repeat {
            if self.close_enough(cx) && !(cx.body.climbing && !self.follow) {
                cx.brain.steering.reset();
                face(cx.world, cx.me(), cx.body.world[0], target[0]);
                self.done_following = true;
                return;
            }
            self.done_following = false;
        }
        // Step 12: steering.
        if cx.brain.steering.indoor {
            if hull.is_some() && hull == cx.body.hull && cx.brain.steering.path_finished() {
                // Arrived (§15.2 step 12). An item still out of reach is
                // approached directly (Abyssal: the original's end node
                // filter normally ends the path within reach; with the
                // simplified filters the bot could stop short).
                if let GoToTarget::Entity(e) = self.target
                    && cx.world.get::<crate::sim::ItemRef>(e).is_some()
                    && !can_reach(
                        cx.world,
                        cx.me(),
                        crate::sim::ai::items::root_of(cx.world, e),
                    )
                {
                    let t = to_host_m(cx.world, target, cx.body.sub);
                    let host = cx.nav().host();
                    let mut d = t - host;
                    d.y = 0.0;
                    if d.length() > 0.05 {
                        d.normalize();
                        cx.brain.steering.manual(d);
                        return;
                    }
                }
                cx.brain.steering.reset();
                return;
            }
            let inside = cx.body.sub.is_some();
            let allow_outside = self.allow_outside;
            let node_filter = move |n: &Node| !inside || allow_outside || n.hull.is_some();
            let char_hull = cx.body.hull;
            let start_filter = move |n: &Node| {
                if inside && char_hull.is_none() {
                    true
                } else {
                    n.hull.is_some() == char_hull.is_some()
                }
            };
            let world = &*cx.world;
            // Filter data computed up front (the filters run while the
            // navigation borrows the world).
            let origins: Vec<[f32; 2]> =
                crate::sim::interaction::reach::Spaces::capture(world).world;
            let near_pos = match self.end_filter {
                EndFilter::NearItem(i) => crate::sim::ai::items::world_pos(world, i),
                _ => None,
            };
            let leak_hulls: Vec<Entity> = match self.end_filter {
                EndFilter::LeakHull(gap) => {
                    let links = world
                        .get::<GapState>(gap)
                        .map(|g| g.links.clone())
                        .unwrap_or_default();
                    world
                        .resource::<crate::sim::EntityOrder>()
                        .hulls
                        .iter()
                        .copied()
                        .filter(|&h| {
                            world.get::<HullState>(h).is_some_and(|hs| {
                                hs.gaps.contains(&gap)
                                    || links.iter().any(|l| *l == h || hs.linked.contains(l))
                            })
                        })
                        .collect()
                }
                _ => Vec::new(),
            };
            let filter = self.end_filter;
            let end_filter = move |n: &Node| match filter {
                EndFilter::Any => true,
                EndFilter::NearItem(_) => near_pos.is_some_and(|p| {
                    let o = n
                        .sub
                        .and_then(|s| origins.get(s).copied())
                        .unwrap_or([0.0; 2]);
                    let d = (n.pos[0] + o[0] - p[0]).hypot(n.pos[1] + o[1] - p[1]);
                    d < 150.0 && n.ladder.is_none()
                }),
                EndFilter::LeakHull(_) => n.hull.is_some_and(|h| leak_hulls.contains(&h)),
            };
            let check_visibility = match self.target {
                GoToTarget::Entity(e) => {
                    world.get::<Character>(e).is_some()
                        || world.get::<crate::sim::ItemRef>(e).is_some()
                }
                GoToTarget::World(_) => false,
            };
            let t = to_host_m(world, target, cx.body.sub);
            let opts = SeekOptions {
                start: Some(&start_filter),
                end: Some(&end_filter),
                node: Some(&node_filter),
                check_visibility,
                outside_penalty: 0.0,
            };
            let body = cx.body.clone();
            let mut nav = crate::sim::ai::nav::Nav {
                world: cx.world,
                body: &body,
                steering: &mut cx.brain.steering,
                graph: cx.graph,
                visible: &cx.brain.visible,
                priority: 1.0,
            };
            nav.seek(t, 1.0, &opts);
        } else {
            let t = to_host_m(cx.world, target, cx.body.sub);
            let host = cx.nav().host();
            cx.brain.steering.seek_simple(host, t, 10.0);
        }
        if self.force_walk {
            o.force_walk = true;
        }
    }

    /// Completion test (§15.3).
    pub fn completed(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> bool {
        if self.target_pos(cx).is_none() {
            o.abandon = true;
            return false;
        }
        if self.repeat || !self.close_enough(cx) {
            return false;
        }
        match self.target {
            GoToTarget::Entity(e) if cx.world.get::<crate::sim::ItemRef>(e).is_some() => {
                let root = crate::sim::ai::items::root_of(cx.world, e);
                can_reach(cx.world, cx.me(), root) || can_reach(cx.world, cx.me(), e)
            }
            _ => true,
        }
    }

    /// Completion: stop and face (§15.3).
    pub fn on_completed(&mut self, _o: &mut Objective, cx: &mut Cx<'_>) {
        cx.brain.steering.reset();
        if let Some(p) = self.target_pos(cx) {
            face(cx.world, cx.me(), cx.body.world[0], p[0]);
        }
    }

    fn abandon(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        o.abandon = true;
        cx.brain.steering.reset();
        cx.brain.steering.reset_path();
        self.say_cannot_reach(cx);
    }

    fn say_cannot_reach(&self, cx: &mut Cx<'_>) {
        if !self.speak || cx.orders.current_order.is_none() {
            return;
        }
        let line = self.cannot_reach.unwrap_or("dialogcannotreachplace");
        cx.say(line, &[], 0.0, 20.0);
    }
}

/// The run threshold helper for other objectives.
pub fn wants_run(priority: f32) -> bool {
    priority > RUN_PRIORITY
}
