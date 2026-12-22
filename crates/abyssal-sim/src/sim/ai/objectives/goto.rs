// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Go to, follow and wait (`AIObjectiveGoTo`).
//!
//! Rules: docs/specs/ai-human.md §15; navigation contract
//! docs/specs/ai-pathfinding.md §9.
//!
//! The swimming steps (holes, scooters, powered suits) are in
//! [`super::swim`]. Diving gear (step 9) follows §15.2 and `ai-human.md` §7.1–§7.2; the
//! go-tos of a gear search skip it.

use bevy_ecs::prelude::Entity;

use super::{face, hull_world, item_hull, to_host_m};
use crate::sim::ai::gear::GearKind;
use crate::sim::ai::manager::RUN_PRIORITY;
use crate::sim::ai::nav::{SeekOptions, can_reach};
use crate::sim::ai::objective::{Cx, Objective};
use crate::sim::ai::pathfinder::Node;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::water::{GapState, HullState};

// Matches original behaviour: go-to constants (§21).
const MIN_CLOSE_ENOUGH: f32 = 50.0;
const PATH_WAIT: f32 = 3.0;
const SEEK_WEIGHT: f32 = 10.0;
const AVOID_WEIGHT: f32 = 15.0;
const LOST_AVOID_WEIGHT: f32 = 2.0;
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

/// How a go-to treats diving gear (§15.2 step 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GearRule {
    /// Fetch the gear the path or target needs.
    #[default]
    Fetch,
    /// Not allowed to fetch: abandon when gear is needed.
    Forbid,
    /// A gear search's own go-to: no gear step.
    Skip,
}

/// Go-to state (§15).
#[derive(Debug, Clone, PartialEq)]
pub struct GoTo {
    /// Target.
    pub target: GoToTarget,
    /// Close-enough distance (px).
    pub close_enough: f32,
    /// Multiplier of the close-enough distance: several followers keep
    /// farther from the leader (§15.1).
    pub close_mult: f32,
    /// Added to the distance while swimming (px).
    pub extra_swimming: f32,
    /// Added to the distance outside every hull (px).
    pub extra_outside: f32,
    /// Wears the diving gear and uses the scooter the leader uses (§15.4).
    pub mimic: bool,
    /// Drops to priority 0 when the target is a dead character.
    pub ignore_if_dead: bool,
    /// Plans paths outside; otherwise it swims straight at the target.
    pub path_outside: bool,
    /// Close enough by the straight distance; else, out of water, by each
    /// axis alone (§15.3).
    pub euclidean: bool,
    /// Only nodes of this submarine and of the level.
    pub only_sub: Option<usize>,
    /// Holes, scooters and powered suits.
    pub swim: super::swim::Swim,
    /// Distances are measured from the bot's aim source instead of its
    /// collider centre (§15.3).
    pub from_aim: bool,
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
    /// Diving gear handling.
    pub gear: GearRule,
    gear_search: Option<u64>,
    /// The search is for a suit the way is lethal without.
    gear_suit: bool,
    gear_kind: GearKind,
    gear_retried: bool,
    cant_find_gear: bool,
    /// This go-to has planned (path-seeked) since its creation or last
    /// reset: only then does a finished path count as "arrived" in the
    /// target hull (deviation, see [`GoTo::arrived`]).
    planned: bool,
}

impl GoTo {
    /// A go-to with a close-enough distance (≥ 50).
    pub fn new(target: GoToTarget, close_enough: f32) -> Self {
        Self {
            target,
            close_enough: close_enough.max(MIN_CLOSE_ENOUGH),
            close_mult: 1.0,
            extra_swimming: 0.0,
            extra_outside: 0.0,
            mimic: false,
            ignore_if_dead: false,
            path_outside: true,
            euclidean: true,
            only_sub: None,
            swim: super::swim::Swim::default(),
            from_aim: false,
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
            gear: GearRule::Fetch,
            gear_search: None,
            gear_suit: false,
            gear_kind: GearKind::Mask,
            gear_retried: false,
            cant_find_gear: false,
            planned: false,
        }
    }

    /// Close enough for an item target on creation (§15.1): the item's
    /// interact distance + half its larger side, at least `minimum` (and
    /// never below the base 50).
    pub fn item_close_enough(world: &bevy_ecs::world::World, item: Entity, minimum: f32) -> f32 {
        let interact = world
            .get::<crate::sim::interaction::ItemInteract>(item)
            .map_or(0.0, |i| i.def.interact_distance);
        let half = crate::sim::interaction::reach::local_rect(world, item)
            .map_or(0.0, |r| r.w.max(r.h) as f32 / 2.0);
        (interact + half).max(minimum).max(MIN_CLOSE_ENOUGH)
    }

    /// In the target hull with a finished path (§15.2 step 12, §15.3).
    /// Deviation: the path must be this go-to's own. The steering path
    /// outlives objectives, so a new go-to would otherwise "arrive" on the
    /// previous objective's finished path without ever planning, and an
    /// item go-to whose item is out of reach from there would stand still
    /// forever (neither completing nor abandoning).
    ///
    /// Only a hull target arrives this way; other targets are approached
    /// straight once the path is done. A dirty path still counts (only the
    /// path itself must be finished), or a pending re-plan would keep the
    /// bot shuffling around the hull's centre.
    fn arrived(&self, cx: &Cx<'_>, hull: Option<Entity>) -> bool {
        let GoToTarget::Entity(target) = self.target else {
            return false;
        };
        self.planned
            && cx.world.get::<HullState>(target).is_some()
            && hull == Some(target)
            && cx.body.hull == Some(target)
            && cx.brain.steering.indoor
            && cx
                .brain
                .steering
                .path
                .as_ref()
                .is_some_and(|p| p.finished())
    }

    /// Reset (§9.5).
    pub fn reset(&mut self) {
        self.planned = false;
        self.path_wait = PATH_WAIT;
        self.done_following = false;
        self.gear_search = None;
        self.swim.gap = None;
        self.swim.gap_timer = 0.0;
    }

    /// The close-enough distance now (§15.1): kept small while the followed
    /// character is on the other side of the hull.
    pub fn distance(&self, cx: &Cx<'_>) -> f32 {
        if self.crosses_hull(cx) {
            return MIN_CLOSE_ENOUGH;
        }
        let mult = self.close_mult.max(1.0);
        let extra = (mult * 0.6).clamp(1.0, 3.0);
        let mut d = self.close_enough * mult;
        if cx.body.in_water {
            d += self.extra_swimming * extra;
        }
        if cx.body.hull.is_none() {
            d += self.extra_outside * extra;
        }
        d
    }

    /// The target's submarine.
    pub fn target_sub(&self, cx: &Cx<'_>) -> Option<usize> {
        match self.target {
            GoToTarget::Entity(e) => {
                let w = &*cx.world;
                if let Some(h) = w.get::<HullState>(e) {
                    return Some(h.sub);
                }
                if let Some(g) = w.get::<GapState>(e) {
                    return Some(g.sub);
                }
                crate::sim::ai::enemy::perception::sub_of(w, e)
            }
            GoToTarget::World(_) => self
                .target_hull(cx)
                .and_then(|h| cx.world.get::<HullState>(h))
                .map(|h| h.sub),
        }
    }

    /// The bot sees the target (§15.2 step 10).
    fn sees_target(&self, cx: &Cx<'_>) -> bool {
        match self.target {
            GoToTarget::Entity(e) if e == cx.me() => true,
            GoToTarget::Entity(e)
                if cx.world.get::<HullState>(e).is_none()
                    && cx.world.get::<GapState>(e).is_none() =>
            {
                crate::sim::ai::conduct::sees(cx.world, cx.me(), e)
            }
            _ => {
                let (Some(eye), Some(p)) = (
                    crate::sim::ai::rays::eye(cx.world, cx.me()),
                    self.target_pos(cx),
                ) else {
                    return false;
                };
                crate::sim::ai::rays::clear(cx.world, eye, (p, self.target_sub(cx)), None)
            }
        }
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
        if self.arrived(cx, hull) {
            return true;
        }
        // On a ladder node of an unfinished path: not there yet while the
        // target is above, while passing a hatch, or for a static item
        // (it is reached once off the ladder).
        if cx.body.climbing
            && cx.brain.steering.indoor
            && let Some(path) = &cx.brain.steering.path
            && !path.finished()
            && !path.at_end()
            && path
                .current()
                .and_then(|n| cx.graph.nodes.get(n))
                .is_some_and(|n| n.ladder.is_some())
        {
            if p[1] > cx.body.world[1] {
                return false;
            }
            if (cx.body.bottom - cx.body.floor) / 100.0 <= -0.1 {
                return false;
            }
            if let GoToTarget::Entity(e) = self.target
                && cx.world.get::<crate::sim::ItemRef>(e).is_some()
                && !cx
                    .world
                    .get::<crate::sim::interaction::ItemInteract>(e)
                    .is_some_and(|i| {
                        i.components.iter().any(|c| {
                            matches!(
                                c.role,
                                abyssal_content::prefabs::interaction::ComponentRole::Pickable(_)
                            )
                        })
                    })
            {
                return false;
            }
        }
        let from = if self.from_aim {
            cx.body.aim
        } else {
            cx.body.world
        };
        let d = (p[0] - from[0]).hypot(p[1] - from[1]);
        let mut limit = self.distance(cx);
        if self.from_aim {
            limit += super::tasks::ladder_slack(cx);
        }
        if !self.euclidean && !cx.body.in_water {
            return (p[0] - cx.body.world[0]).abs() <= limit
                && (p[1] - cx.body.world[1]).abs() <= limit;
        }
        d < limit
    }

    /// Priority (§15.1).
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        if self.target_pos(cx).is_none() && !o.is_order {
            o.abandon = true;
        }
        if let GoToTarget::Entity(e) = self.target
            && self.ignore_if_dead
            && cx.world.get::<Character>(e).is_some_and(|c| !c.alive)
        {
            o.abandon |= !o.is_order;
            return 0.0;
        }
        if let Some(p) = self.priority {
            return p;
        }
        if o.is_order {
            o.rank(false)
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
        if self.powered_suit(o, cx) {
            return;
        }
        super::deselect(cx.world, cx.me());
        cx.brain.ai_target = match self.target {
            GoToTarget::Entity(e) => cx
                .world
                .get::<crate::sim::ai::targets::AiTarget>(e)
                .is_some()
                .then_some(e),
            GoToTarget::World(_) => cx.brain.ai_target,
        };
        let hull = self.target_hull(cx);
        // Step 6: unreachable and unsafe targets.
        if !self.follow {
            let mut unreachable = hull.is_some_and(|h| cx.brain.unreachable.contains(&h));
            if !cx.orders.current_ignores_unsafe && (self.wait || !cx.orders.has_orders) {
                // The target's hull, else every hull on the path.
                let on_way: Vec<Entity> = if cx.brain.is_unsafe(hull) {
                    hull.into_iter().collect()
                } else {
                    let nodes = cx.brain.steering.path.as_ref().map(|p| p.nodes.as_slice());
                    nodes
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|&n| cx.graph.nodes.get(n)?.hull)
                        .filter(|&h| cx.brain.is_unsafe(Some(h)))
                        .collect()
                };
                unreachable |= !on_way.is_empty();
                for h in on_way {
                    cx.brain.mark_dirty(h);
                }
            }
            if unreachable {
                cx.brain.steering.reset();
                if let Some(p) = cx.brain.steering.path.as_mut() {
                    p.unreachable = true;
                }
                if self.repeat {
                    self.say_cannot_reach(cx);
                } else {
                    self.path_wait -= cx.dt;
                    if self.path_wait < 0.0 {
                        self.path_wait = PATH_WAIT;
                        self.abandon(o, cx);
                    }
                }
                return;
            }
        }
        // Step 7: a way through the outside that is not allowed, path wait.
        let outdoors = cx.brain.steering.indoor
            && !cx.brain.steering.dirty
            && cx
                .brain
                .steering
                .path
                .as_ref()
                .is_some_and(|p| p.has_outdoor);
        if cx.body.hull.is_some() && outdoors && !self.allow_outside {
            self.abandon(o, cx);
            return;
        }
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
        if o.abandon {
            return;
        }
        // Step 9: diving gear.
        if self.diving_gear(o, cx, hull) {
            return;
        }
        // Step 10: done following.
        if self.repeat {
            if self.close_enough(cx) && !(cx.body.climbing && !self.follow) && self.sees_target(cx)
            {
                cx.brain.steering.reset();
                face(cx.world, cx.me(), cx.body.world[0], target[0]);
                self.done_following = true;
                return;
            }
            self.done_following = false;
        }
        // Step 11: swimming.
        if cx.body.in_water {
            if self.through_hole(cx, target) {
                return;
            }
            self.check_scooter(cx, target);
        } else {
            self.dry();
        }
        if self.force_walk {
            o.force_walk = true;
        }
        // Step 12: steering.
        if cx.brain.steering.indoor && cx.body.hull.is_none() && !self.path_outside {
            super::swim::release_secondary(cx.world, cx.me());
            self.swim_straight(cx, target);
        } else if cx.brain.steering.indoor {
            if self.arrived(cx, hull) {
                // Arrived (§15.2 step 12): stop.
                cx.brain.steering.reset();
                return;
            }
            let inside = cx.body.sub.is_some();
            let char_hull = cx.body.hull;
            // Not allowed outside: only nodes in hulls; already outside: the
            // level's nodes round rock, else the submarines' (§8.2).
            let allow_outside = self.allow_outside;
            let level_nodes = cx.brain.outside.level_nodes;
            let only_sub = self.only_sub;
            let node_filter = move |n: &Node| {
                let side = allow_outside
                    || if char_hull.is_some() {
                        n.hull.is_some()
                    } else {
                        n.sub.is_none() == level_nodes
                    };
                side && (only_sub.is_none() || n.sub.is_none() || n.sub == only_sub)
            };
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
            self.planned = true;
            // Outside without a usable path: straight on.
            let steering = &cx.brain.steering;
            let lost = steering.dirty || steering.path.as_ref().is_none_or(|p| p.unreachable);
            if cx.body.hull.is_none() && lost {
                if self.swim.scooter {
                    self.ride(cx, target);
                } else {
                    super::swim::release_secondary(cx.world, cx.me());
                    let d = [target[0] - cx.body.world[0], target[1] - cx.body.world[1]];
                    let l = d[0].hypot(d[1]);
                    if l > 0.0 {
                        let dir = abyssal_physics::Vec2::new(d[0] / l, d[1] / l);
                        cx.brain.steering.manual(dir);
                    }
                    if cx.body.in_water {
                        cx.avoid(super::swim::LOOK_AHEAD, LOST_AVOID_WEIGHT);
                    }
                }
            } else if self.swim.scooter
                && let Some(n) = steering.path.as_ref().and_then(|p| p.current())
            {
                let node = &cx.graph.nodes[n];
                let o = crate::sim::ai::body::origin(cx.world, node.sub);
                self.ride(cx, [node.pos[0] + o[0], node.pos[1] + o[1]]);
            }
        } else if self.swim.scooter {
            self.ride(cx, target);
        } else {
            super::swim::release_secondary(cx.world, cx.me());
            self.swim_straight(cx, target);
        }
    }

    /// Straight at the target, round obstacles in water.
    fn swim_straight(&self, cx: &mut Cx<'_>, target: [f32; 2]) {
        let t = to_host_m(cx.world, target, cx.body.sub);
        let host = cx.nav().host();
        cx.brain.steering.seek_simple(host, t, SEEK_WEIGHT);
        if cx.body.in_water {
            cx.avoid(super::swim::LOOK_AHEAD, AVOID_WEIGHT);
        }
    }

    /// The current path has outdoor nodes.
    fn path_outdoor(cx: &Cx<'_>) -> bool {
        cx.brain.steering.path.as_ref().is_some_and(|p| {
            p.nodes
                .iter()
                .skip(p.index)
                .any(|&n| cx.graph.nodes.get(n).is_some_and(|n| n.hull.is_none()))
        })
    }

    /// The followed character (mimic, §15.4).
    fn followed(&self, cx: &Cx<'_>) -> Option<Entity> {
        match self.target {
            GoToTarget::Entity(e) if self.mimic && cx.world.get::<Character>(e).is_some() => {
                Some(e)
            }
            _ => None,
        }
    }

    /// Step 9: returns true when the go-to stops this tick for gear.
    fn diving_gear(&mut self, o: &mut Objective, cx: &mut Cx<'_>, hull: Option<Entity>) -> bool {
        use crate::sim::ai::gear::{self, Need};
        if self.gear == GearRule::Skip || (cx.body.hull.is_none() && hull.is_some()) {
            return false;
        }
        if self.gear_search.is_some_and(|u| o.has_sub(u)) {
            cx.brain.steering.reset();
            return true;
        }
        let immune = cx.brain.gear.immune;
        let mut needs_suit = (cx.body.hull.is_none() || Self::path_outdoor(cx)) && !immune;
        let mut try_gear = needs_suit;
        let target_need = gear::bot_need(cx, hull);
        if target_need.gear {
            try_gear = true;
            needs_suit |= target_need.suit;
        }
        // The suit that keeps the bot alive, and the one it only wants
        // because the leader wears one.
        let mut try_suit = needs_suit;
        if let Some(f) = self.followed(cx)
            && !immune
        {
            let w = &*cx.world;
            if gear::worn_of(w, f, GearKind::Suit).is_some() {
                try_gear = true;
                try_suit = true;
            } else if gear::worn_of(w, f, GearKind::Mask).is_some() && cx.brain.gear.needs_air {
                try_gear = true;
            }
        }
        if !try_gear {
            return false;
        }
        let needs_equipment = gear::lacks(
            cx,
            Need {
                gear: true,
                suit: try_suit,
            },
        );
        if self.gear == GearRule::Forbid {
            if needs_equipment {
                self.abandon(o, cx);
            }
            return needs_equipment;
        }
        if cx.body.hands_disabled {
            self.cant_find_gear = true;
        }
        if self.cant_find_gear {
            if needs_suit {
                self.abandon(o, cx);
            }
            return needs_suit;
        }
        if !needs_equipment {
            return false;
        }
        cx.brain.steering.reset();
        self.gear_suit = needs_suit;
        self.gear_kind = kind_of(try_suit);
        self.gear_retried = false;
        let kind = self.gear_kind;
        let uid = cx.uid();
        self.gear_search =
            Some(o.add_sub(super::diving::FindDivingGear::objective(uid, kind), false));
        true
    }

    /// Children: the gear search (§15.2 step 9).
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        if Some(child.uid) != self.gear_search {
            return false;
        }
        self.gear_search = None;
        if done {
            return true;
        }
        if !self.gear_retried {
            self.cant_find_gear = true;
            if self.gear_suit {
                self.abandon(o, cx);
                return true;
            }
            // Retry once with the other kind.
            self.gear_retried = true;
            let uid = cx.uid();
            self.gear_search = Some(o.add_sub(
                super::diving::FindDivingGear::objective(uid, self.gear_kind.flip()),
                false,
            ));
            return true;
        }
        let target_outside = self.target_sub(cx).is_none();
        if cx.body.hull.is_some() && (!o.is_order || target_outside) {
            self.abandon(o, cx);
        }
        true
    }

    /// Gear is needed on this go-to's way (`ai-human.md` §7.4): a target
    /// outside, a target hull needing gear, or the current valid path
    /// going outside or through a hull that needs gear.
    pub fn needs_gear_on_path(&self, cx: &Cx<'_>) -> bool {
        use crate::sim::ai::gear;
        let immune = cx.brain.gear.immune;
        let hull = self.target_hull(cx);
        if hull.is_none() && !immune {
            return true;
        }
        if gear::bot_need(cx, hull).gear {
            return true;
        }
        if !cx.brain.steering.has_valid_path(true, true) {
            return false;
        }
        let Some(p) = cx.brain.steering.path.as_ref() else {
            return false;
        };
        p.nodes.iter().any(|&n| {
            cx.graph.nodes.get(n).is_some_and(|node| match node.hull {
                None => !immune,
                Some(h) => gear::bot_need(cx, Some(h)).gear,
            })
        })
    }

    /// Keeps diving gear on: the target has no hull (§15.1).
    pub fn keeps_gear(&self, cx: &Cx<'_>) -> bool {
        self.target_hull(cx).is_none()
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
        // `[name]`: the target's name (an item's display name, else the
        // room of the target's hull); a line without a name falls back to
        // `dialogcannotreachplace` (§15.3).
        let line = self.cannot_reach.unwrap_or("dialogcannotreachplace");
        let hull = self.target_hull(cx);
        let name = match self.target {
            GoToTarget::Entity(e) if cx.world.get::<crate::sim::ItemRef>(e).is_some() => {
                crate::sim::ai::items::identifier(cx.world, e).map(|i| format!("@entityname.{i}"))
            }
            _ => hull.map(|_| "#room".to_owned()),
        };
        match name {
            Some(n) => cx.say_at(line, &[("name", n)], hull, 0.0, 20.0),
            None => cx.say("dialogcannotreachplace", &[], 0.0, 20.0),
        }
    }
}

fn kind_of(suit: bool) -> GearKind {
    if suit { GearKind::Suit } else { GearKind::Mask }
}

/// The run threshold helper for other objectives.
pub fn wants_run(priority: f32) -> bool {
    priority > RUN_PRIORITY
}
