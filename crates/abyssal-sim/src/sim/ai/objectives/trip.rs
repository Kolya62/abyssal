// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A swim through the level near the submarine and back.
//!
//! Rules: docs/specs/ai-objectives.md §17.7.

use bevy_ecs::prelude::Resource;

use super::go_back::GoBack;
use super::goto::{GoTo, GoToTarget};
use super::rescue;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::characters::health::treatment::Patient;
use crate::sim::level::LevelWaypoints;

// Matches original behaviour: `ai-objectives.md` §17.7.
/// The priority while it is allowed.
pub const PRIORITY: f32 = 65.0;
const DISTANCE: [f32; 2] = [1000.0, 10_000.0];
const ATTEMPTS: u32 = 3;
/// Seconds outside before it turns round.
const LONGEST: f32 = 150.0;
const HEALTHY: f32 = 90.0;
/// Seconds between two looks at whether a mission forbids it.
const CHECK: f64 = 10.0;

/// A mission makes swimming around the outpost too dangerous.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TripsForbidden(pub bool);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Start,
    Out,
    Back,
}

/// Explore outside.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Trip {
    state: State,
    home: Option<usize>,
    attempts: u32,
    outside: f32,
    goto: Option<u64>,
    back: Option<u64>,
    /// When to look for a forbidding mission again.
    next_check: f64,
    forbidden: bool,
    /// Over.
    pub done: bool,
}

impl Trip {
    /// Reset.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// On its way, in or out.
    pub fn outside(&self) -> bool {
        self.state != State::Start
    }

    /// Counts the time outside.
    pub fn update(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if cx.body.hull.is_some() {
            return;
        }
        self.outside += cx.dt;
        if self.outside > LONGEST {
            cx.brain.peaceful_outside = true;
            if self.state == State::Out {
                o.remove_sub(self.goto.take());
                self.state = State::Back;
            }
        }
    }

    /// Act.
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let now = super::gunnery::now(cx.world);
        if now >= self.next_check {
            self.next_check = now + CHECK;
            self.forbidden = cx
                .world
                .get_resource::<TripsForbidden>()
                .is_some_and(|f| f.0);
            if self.forbidden {
                cx.say("DialogNotSafeToGoOutside", &[], 0.0, 120.0);
            }
        }
        if self.forbidden {
            return;
        }
        match self.state {
            State::Start => self.start(o, cx),
            State::Out if self.goto.is_none() => self.state = State::Back,
            State::Out => {}
            State::Back => self.return_home(o, cx),
        }
    }

    fn start(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if cx.body.hull.is_none() {
            self.state = State::Back;
            return;
        }
        let ill = Patient::read(cx.world, cx.me()).is_some_and(|p| !p.treatable(false).is_empty())
            || rescue::vitality_factor(cx.world, cx.me()) < HEALTHY;
        self.home = self.home.or(cx.body.sub);
        let at = cx.body.world;
        let points: Vec<[f32; 2]> = cx
            .world
            .get_resource::<LevelWaypoints>()
            .map(|l| l.0.iter().map(|w| w.position).collect())
            .unwrap_or_default();
        let points: Vec<[f32; 2]> = points
            .into_iter()
            .filter(|p| {
                let d = (p[0] - at[0]).hypot(p[1] - at[1]);
                d > DISTANCE[0]
                    && d < DISTANCE[1]
                    && crate::sim::effects::target::hull_at(cx.world, *p).is_none()
            })
            .collect();
        if ill || points.is_empty() {
            self.done = true;
            o.completed = true;
            return;
        }
        let k = (cx.rand(0.0, 1.0) * points.len() as f32) as usize;
        self.attempts += 1;
        self.state = State::Out;
        let uid = cx.uid();
        let mut g = GoTo::new(GoToTarget::World(points[k.min(points.len() - 1)]), 0.0);
        g.allow_outside = true;
        g.cannot_reach = Some("dialogcannotreachoutside");
        self.goto = Some(o.add_sub(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))), false));
    }

    fn return_home(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if cx.body.hull.is_some() {
            o.subs.clear();
            self.done = true;
            o.completed = true;
            return;
        }
        if self.back.is_some_and(|b| o.has_sub(b)) {
            return;
        }
        let uid = cx.uid();
        let r = GoBack::new(cx, cx.body.e, self.home, None);
        self.back = Some(o.add_sub(
            Objective::new(uid, "return", Kind::Return(Box::new(r))),
            false,
        ));
    }

    /// Child callbacks.
    pub fn on_child_done(&mut self, cx: &Cx<'_>, child: &Objective, done: bool) -> bool {
        let uid = Some(child.uid);
        if uid == self.goto {
            self.goto = None;
            self.state = if !done && cx.body.hull.is_some() && self.attempts < ATTEMPTS {
                State::Start
            } else {
                State::Back
            };
        } else if uid == self.back {
            // A failed return is tried again.
            self.back = None;
            self.done |= done;
        }
        true
    }
}
