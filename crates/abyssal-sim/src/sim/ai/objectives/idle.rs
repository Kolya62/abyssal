// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Idle (`AIObjectiveIdle`): random target hulls, standing and wandering.
//!
//! Rules: docs/specs/ai-human.md §13.

use abyssal_content::jobs::IdleBehavior;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::Entity;

use super::{distance_factor, face, hull_world, stowing, to_host_m};
use crate::sim::ai::conduct;
use crate::sim::ai::nav::{SeekOptions, stop_climbing};
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::ai::pathfinder::Node;
use crate::sim::characters::Character;
use crate::sim::interaction::{Force, act};
use crate::sim::water::HullState;

// Matches original behaviour: idle constants (§13, §21).
const MIN_HULL_WIDTH: f32 = 200.0;
const WALK_MIN: f32 = 5.0;
const SMALL_ROOM: f32 = 400.0;
const WALK_MAX: f32 = 10.0;
/// Seconds between looks for a free chair.
const CHAIR_INTERVAL: f32 = 5.0;
/// Seconds before failed autonomous objectives are tried again.
const RETRY: f32 = 10.0;

/// Intervals of a behaviour (§13.1): new target, stand still.
pub fn intervals(b: IdleBehavior) -> ([f32; 2], [f32; 2]) {
    match b {
        IdleBehavior::Passive | IdleBehavior::StayInHull => ([60.0, 120.0], [30.0, 60.0]),
        IdleBehavior::Active => ([40.0, 60.0], [20.0, 40.0]),
        IdleBehavior::Patrol => ([15.0, 30.0], [5.0, 10.0]),
    }
}

/// The submarines the character may idle in (§13.2 step 8, §13.3): those
/// connected to the one it is in. An outpost's NPCs keep to outposts and to
/// subs of their team, so one that was washed into the player's submarine
/// goes back; everybody else keeps to subs of the team that owns the
/// current one, so the crew does not move between its sub and an outpost on
/// its own.
fn suitable_subs(cx: &Cx<'_>) -> Vec<usize> {
    use crate::sim::ai::conduct::sub_team;
    use abyssal_content::jobs::Team;
    let Some(sub) = cx.body.sub else {
        return Vec::new();
    };
    let connected = cx
        .world
        .get_resource::<crate::sim::docking::DockedSubs>()
        .map_or_else(|| vec![sub], |d| d.connected(sub));
    let team = crate::sim::info::team_of(cx.world, cx.me());
    let kind = |s: usize| {
        crate::sim::events::world::submarine_type(cx.world, s)
            .unwrap_or("")
            .to_lowercase()
    };
    let dweller = team == Team::FriendlyNpc && !conduct::is_escorted(cx.world, cx.me());
    connected
        .into_iter()
        .filter(|&s| {
            let k = kind(s);
            let outpost = k == "outpost" || k == "outpostmodule";
            let owner = sub_team(cx.world, s);
            k != "ruin"
                && k != "wreck"
                && crate::sim::ai::hulls::teams_friendly(team, owner)
                && if dweller {
                    outpost || owner == team
                } else {
                    owner == sub_team(cx.world, sub)
                }
        })
        .collect()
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
    /// The standing bot that is too close (§13.5 step 2).
    pub too_close: Option<Entity>,
    /// Time to the next look for a chair.
    chair: f32,
    /// Time to the next look for loose items.
    look: f32,
    /// Items it could not put away.
    ignored: Vec<Entity>,
    /// Time before failed objectives are tried again.
    retry: f32,
}

impl Idle {
    /// A new idle with the construction draws (§13.1).
    pub fn new(behavior: IdleBehavior, cx: &mut Cx<'_>) -> Self {
        let stand = cx.rand(-10.0, 10.0);
        let walk = cx.rand(0.0, 10.0);
        let chair = cx.rand(0.0, CHAIR_INTERVAL);
        Self {
            stand,
            walk,
            chair,
            ..Self::at_rest(behavior)
        }
    }

    /// An idle that has just begun, without draws.
    pub fn at_rest(behavior: IdleBehavior) -> Self {
        Self {
            behavior,
            target: None,
            timer: 0.0,
            stand: 0.0,
            walk: 0.0,
            margin: 0.0,
            searching: false,
            candidates: Vec::new(),
            stay_hull: None,
            too_close: None,
            chair: 0.0,
            look: 0.0,
            ignored: Vec::new(),
            retry: RETRY,
        }
    }

    /// Reset: a new room is looked for at once.
    pub fn reset(&mut self) {
        self.target = None;
        self.searching = false;
        self.too_close = None;
        self.candidates.clear();
        self.look = 0.0;
        self.ignored.clear();
        self.retry = RETRY;
        self.margin = 0.0;
        self.timer = 0.0;
    }

    /// No longer the current objective: an item in hand on its way to a
    /// container falls.
    pub fn deselected(o: &Objective, cx: &mut Cx<'_>) {
        for s in &o.subs {
            if let Kind::Stow(k) = &s.kind {
                k.drop_target(cx);
            }
        }
    }

    /// §13.4: the closest loose item of the room that belongs elsewhere.
    fn tidy(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if self.look > 0.0 {
            self.look -= cx.dt;
            return;
        }
        self.look = cx.rand(0.9, 1.1);
        let me = cx.me();
        let (Some(sub), Some(hull)) = (cx.body.sub, cx.body.hull) else {
            return;
        };
        if !conduct::may_use(cx.world, me, sub)
            || !crate::sim::ai::arms::has_both_hands(cx.world, me)
        {
            return;
        }
        let w = &*cx.world;
        let mut best: Option<(f32, Entity)> = None;
        for &i in &w.resource::<crate::sim::EntityOrder>().items {
            if self.ignored.contains(&i)
                || !stowing::has_a_place(w, i)
                || stowing::holder(w, i).is_some()
                || super::item_hull(w, i) != Some(hull)
                || !stowing::cleanable(w, me, i, stowing::Rules::IDLE)
            {
                continue;
            }
            let Some(p) = crate::sim::ai::items::world_pos(w, i) else {
                continue;
            };
            let d = (p[0] - cx.body.world[0]).abs();
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, i));
            }
        }
        if let Some((_, i)) = best {
            let uid = cx.uid();
            o.add_sub(stowing::StowItem::objective(uid, i, false), false);
        }
    }

    /// An item could not be put away: leave it.
    pub fn on_child_done(&mut self, child: &Objective, done: bool) -> bool {
        if let Kind::Stow(s) = &child.kind
            && !done
        {
            self.ignored.push(s.item);
        }
        true
    }

    /// §13.5 step 4: takes a seat now and then.
    fn sit(&mut self, cx: &mut Cx<'_>) {
        self.chair -= cx.dt;
        if self.chair > 0.0 || cx.body.secondary.is_some() {
            return;
        }
        self.chair = CHAIR_INTERVAL;
        let me = cx.me();
        for i in cx.world.resource::<crate::sim::EntityOrder>().items.clone() {
            let w = &*cx.world;
            let free = crate::sim::ai::items::has_tag(w, i, "chair")
                && super::item_hull(w, i) == cx.body.hull
                && stowing::holder(w, i).is_none()
                && w.get::<crate::sim::interaction::ItemInteract>(i)
                    .is_some_and(|x| {
                        !x.controllers.is_empty() && x.controllers.iter().all(|c| c.user.is_none())
                    });
            if free {
                act::try_interact(cx.world, me, i, Force::Select);
            }
        }
    }

    fn forbidden(cx: &Cx<'_>, h: Option<Entity>) -> bool {
        h.is_none_or(|h| {
            cx.world
                .get::<HullState>(h)
                .is_none_or(HullState::is_passage)
        })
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

    /// Stands still for a while and goes nowhere else soon.
    pub(crate) fn stand_and_watch(&mut self, seconds: f32) {
        self.stand = seconds;
        self.target = None;
        self.high();
    }

    /// Act (§13.2).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if !cx.brain.steering.indoor {
            return;
        }
        // Step 2.
        if cx.brain.objectives_failed {
            if self.retry > 0.0 {
                self.retry -= cx.dt;
            } else {
                cx.brain.recreate = true;
            }
        }
        // Steps 3 and 4.
        crate::sim::characters::drag::release(cx.world, cx.body.e);
        // It stays in what it may not leave (a boarding pod).
        let holds = cx
            .world
            .get::<crate::sim::interaction::Interactor>(cx.me())
            .and_then(|i| i.selected)
            .and_then(|i| cx.world.get::<crate::sim::interaction::ItemInteract>(i))
            .is_some_and(|i| !i.def.allow_deselect_when_idling);
        if holds {
            return;
        }
        super::deselect(cx.world, cx.me());
        if !cx.body.climbing {
            self.tidy(o, cx);
            if !o.subs.is_empty() {
                return;
            }
        }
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
            && cx
                .world
                .get::<HullState>(t)
                .is_none_or(|s| !suitable_subs(cx).contains(&s.sub))
        {
            valid = false;
        }
        // Step 9.
        let (target_iv, _) = intervals(self.behavior);
        if !valid || (Self::forbidden(cx, cx.body.hull) && Self::steering_finished(cx)) {
            self.apply_low();
        } else if cx.body.climbing && cx.brain.steering.acc.y.abs() > 0.9 {
            self.high();
        }
        // Abyssal (`AiTweaks::leave_forbidden_rooms`): stuck in a forbidden
        // room without a path → look for a new room soon.
        if !self.searching
            && cx.brain.steering.path.is_none()
            && Self::forbidden(cx, cx.body.hull)
            && cx.body.hull.is_some()
            && cx
                .world
                .get_resource::<super::safety::AiTweaks>()
                .is_some_and(|t| t.leave_forbidden_rooms)
        {
            self.timer = self.timer.min(1.0);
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
                // Matches original behaviour: without any weight the first.
                let mut pick = self.candidates.iter().rposition(|c| c.1 > 0.0).unwrap_or(0);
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

    /// The steering has finished (§13.2 steps 9 and 12): the current path
    /// is finished or unreachable. Unlike the general path query
    /// (`ai-core.md` §3.5) a dirty path still counts: a re-plan request
    /// must not keep an arrived bot seeking the hull's centre, where it
    /// would turn back and forth on the spot.
    fn steering_finished(cx: &Cx<'_>) -> bool {
        cx.brain.steering.indoor
            && cx
                .brain
                .steering
                .path
                .as_ref()
                .is_some_and(|p| p.finished() || p.unreachable)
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
        if cx.body.hull == Some(t) && Self::steering_finished(cx) {
            if cx.body.climbing {
                cx.brain.steering.reset();
                cx.brain.steering.reset_path();
                let height = (cx.body.bottom - cx.body.floor) / 100.0;
                if height < cx.body.impact_tolerance / 2.0 {
                    stop_climbing(cx.world, cx.me());
                }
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
        if cx.body.sub.is_none() {
            return;
        }
        let subs = suitable_subs(cx);
        let hulls = cx.world.resource::<crate::sim::EntityOrder>().hulls.clone();
        let me = cx.body.world;
        let head = cx.body.size[1] + cx.body.height_from_floor;
        for h in hulls {
            let Some(s) = cx.world.get::<HullState>(h) else {
                continue;
            };
            if !subs.contains(&s.sub) || s.is_passage() || cx.brain.is_unsafe(Some(h)) {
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
            // Also without weight (§13.3): the last resort.
            self.candidates.push((h, w));
        }
        // The NPC's preferred outpost modules draw it across the outpost,
        // also to other floors.
        let preferred = cx
            .world
            .get::<crate::sim::npcs::OutpostNpc>(cx.me())
            .map(|n| n.preferred_modules.clone())
            .filter(|p| !p.is_empty() && cx.body.hull.is_some());
        if let Some(p) = preferred {
            for i in 0..self.candidates.len() {
                if crate::sim::events::world::hull_in_module(cx.world, self.candidates[i].0, &p) {
                    // Matches original behaviour: the preference's weight.
                    self.candidates[i].1 *= cx.rand(10.0, 100.0);
                }
            }
        }
    }

    /// Spacing to other standing bots (§13.5 steps 2–3): face the bots
    /// close by and step away from one standing on top of this one.
    /// Returns true while stepping away (the steering is then kept).
    fn keep_apart(&mut self, cx: &mut Cx<'_>) -> bool {
        let Some(hull) = cx.body.hull else {
            return false;
        };
        let Some(rect) = cx.world.get::<HullState>(hull).map(|h| h.rect) else {
            return false;
        };
        let me = cx.body.pos;
        let width = rect.w as f32;
        let pos_of = |world: &bevy_ecs::world::World, e: Entity| {
            crate::sim::ai::body::Body::read(world, e).map(|b| (b.hull, b.pos))
        };
        if width > MIN_HULL_WIDTH && self.too_close.is_none() {
            let others: Vec<(Entity, bool)> = cx
                .others
                .iter()
                .filter(|s| s.e != cx.me() && !s.controlled)
                .map(|s| (s.e, s.standing_still))
                .collect();
            for (e, standing) in others {
                let Some((h, p)) = pos_of(cx.world, e) else {
                    continue;
                };
                if h != Some(hull) || (p[0] - me[0]).hypot(p[1] - me[1]) > 60.0 {
                    continue;
                }
                if standing {
                    let other_side = self
                        .too_close
                        .and_then(|t| pos_of(cx.world, t))
                        .is_some_and(|(_, tp)| (tp[0] - me[0]).signum() != (p[0] - me[0]).signum());
                    if other_side {
                        // Bots on both sides: stepping away from one would
                        // push into the other.
                        self.too_close = None;
                        break;
                    }
                    self.too_close = Some(e);
                }
                face(cx.world, cx.me(), me[0], p[0]);
            }
        }
        let close = self.too_close.and_then(|t| {
            let alive = cx.world.get::<Character>(t).is_some_and(|c| c.alive);
            let (_, p) = pos_of(cx.world, t)?;
            (alive && (p[0] - me[0]).hypot(p[1] - me[1]) < 50.0).then_some(p)
        });
        let Some(p) = close else {
            cx.brain.steering.reset();
            self.too_close = None;
            return false;
        };
        let mut diff = Vec2::new(me[0] - p[0], me[1] - p[1]);
        if diff.length_squared() < 0.0001 {
            let a = cx.rand(0.0, std::f32::consts::TAU);
            diff = Vec2::new(a.cos(), a.sin());
        }
        let left = rect.x as f32;
        let right = left + width;
        if diff.x.abs() > 0.0 && (me[0] > right - 50.0 || me[0] < left + 50.0) {
            // Between a wall and a bot: give up the spot and walk.
            self.too_close = None;
            cx.brain.steering.reset();
            self.stand = 0.0;
            self.walk = self.walk.min(WALK_MIN);
            let in_hull = cx
                .world
                .iter_entities()
                .filter(|e| e.get::<Character>().is_some_and(|c| c.hull == Some(hull)))
                .count() as f32;
            if self.behavior != IdleBehavior::StayInHull
                && (width < SMALL_ROOM || width < SMALL_ROOM / 2.0 * in_hull)
            {
                self.timer = self.timer.min(1.0);
            }
        } else {
            diff.normalize();
            cx.brain.steering.manual(diff);
        }
        true
    }

    /// Wander and stand still (§13.5).
    pub fn wander(&mut self, cx: &mut Cx<'_>) {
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
                if !self.keep_apart(cx) {
                    cx.brain.steering.reset();
                    self.sit(cx);
                }
                return;
            }
            if self.stand < -self.walk {
                self.stand = cx.rand(stand[0], stand[1]);
            }
        }
        cx.nav().wander_indoor(150.0, true);
    }
}
