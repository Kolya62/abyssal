// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Return to the own submarine (`AIObjectiveReturn`): swim to its closest
//! airlock, walk over from a docked submarine, leave a foreign one.
//!
//! Rules: docs/specs/ai-human.md §16.

use bevy_ecs::prelude::Entity;

use super::goto::{GoTo, GoToTarget};
use super::hull_world;
use crate::sim::ai::enemy::SubInfo;
use crate::sim::ai::exit::{self, EscapeState};
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::ai::{conduct, hulls};
use crate::sim::docking::{DockedSubs, DockingPort};
use crate::sim::water::HullState;
use abyssal_content::jobs::Team;

// Matches original behaviour: return constants (§16).
const PRIORITY: f32 = 59.0;
const UNSTUCK_TIME: f32 = 5.0;
const STUCK_DISTANCE: f32 = 200.0;
const TRIES_WITH_ONE_SUB: u32 = 3;
const LOOK_AHEAD: f32 = 5.0;
/// Other friendly submarines count as this much farther when find safety
/// sends the bot home (§14.3 step 3).
pub const OTHER_SUBS: f32 = 5.0;

/// Return state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GoBack {
    /// The submarine to reach; follows the airlock the bot heads to.
    pub target: Option<usize>,
    original: Option<usize>,
    /// Distance multiplier of other friendly submarines' airlocks; without
    /// one they count only when the target has none.
    others: Option<f32>,
    goto: Option<u64>,
    escaping: bool,
    through_gap: bool,
    escape: EscapeState,
    failures: u32,
    failed_at: Option<[f32; 2]>,
    unstuck: f32,
    unstuck_dir: [f32; 2],
}

fn sub_count(cx: &Cx<'_>) -> usize {
    cx.world
        .get_resource::<SubInfo>()
        .map_or(0, |s| s.subs.len())
}

fn sub_facts(cx: &Cx<'_>, s: usize) -> crate::sim::ai::enemy::SubFacts {
    cx.world
        .get_resource::<SubInfo>()
        .and_then(|i| i.subs.get(s).copied())
        .unwrap_or_default()
}

/// A home submarine of `team`: its own, or for outpost dwellers a friendly
/// outpost.
pub fn is_home(cx: &Cx<'_>, team: Team, s: usize) -> bool {
    let t = conduct::sub_team(cx.world, s);
    t == team
        || (team == Team::FriendlyNpc && sub_facts(cx, s).outpost && hulls::teams_friendly(team, t))
}

/// The bot is at home: in a home submarine, or escorted in a player's.
pub fn at_home(cx: &Cx<'_>) -> bool {
    let team = crate::sim::info::team_of(cx.world, cx.me());
    cx.body.sub.is_some_and(|s| {
        is_home(cx, team, s) || (conduct::is_escorted(cx.world, cx.me()) && sub_facts(cx, s).player)
    })
}

/// Some loaded submarine belongs to a friendly team.
pub fn friendly_sub_exists(cx: &Cx<'_>) -> bool {
    let team = crate::sim::info::team_of(cx.world, cx.me());
    (0..sub_count(cx)).any(|s| hulls::teams_friendly(team, conduct::sub_team(cx.world, s)))
}

/// The submarine to return to (§16): home of `giver`, main submarine
/// first, else any friendly one.
fn choose(cx: &Cx<'_>, giver: Entity) -> Option<usize> {
    let me = cx.me();
    let team = crate::sim::info::team_of(cx.world, me);
    let home_team = crate::sim::info::team_of(cx.world, giver);
    let crew = cx
        .world
        .get_resource::<crate::sim::crew::CrewState>()
        .is_some_and(|c| c.members.contains(&cx.id()));
    let main: Vec<usize> = crate::sim::events::actions::main_sub(cx.world)
        .into_iter()
        .collect();
    let mut all: Vec<usize> = (0..sub_count(cx)).collect();
    let d2 = |s: usize| {
        let (c, _) = crate::sim::ai::enemy::sub_extent(cx.world, s);
        (c[0] - cx.body.world[0]).powi(2) + (c[1] - cx.body.world[1]).powi(2)
    };
    all.sort_by(|a, b| d2(*a).total_cmp(&d2(*b)));
    let home = |list: &[usize]| {
        list.iter()
            .copied()
            .find(|&s| is_home(cx, home_team, s) && sub_facts(cx, s).player == crew)
    };
    let friendly = |list: &[usize]| {
        list.iter()
            .copied()
            .find(|&s| hulls::teams_friendly(team, conduct::sub_team(cx.world, s)))
    };
    home(&main)
        .or_else(|| home(&all))
        .or_else(|| friendly(&main))
        .or_else(|| friendly(&all))
}

impl GoBack {
    /// A return for `giver`'s sake (the bot itself when it goes by
    /// itself); `preferred` wins when it exists.
    pub fn new(cx: &Cx<'_>, giver: Entity, preferred: Option<usize>, others: Option<f32>) -> Self {
        let target = preferred.or_else(|| choose(cx, giver));
        Self {
            target,
            original: target,
            others,
            ..Self::default()
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        *self = Self {
            target: self.target,
            original: self.original,
            others: self.others,
            ..Self::default()
        };
    }

    /// Priority: the order's, else just below every order.
    pub fn priority(&self, o: &Objective) -> f32 {
        if o.is_order && !o.abandon && !o.completed {
            o.rank(false)
        } else {
            PRIORITY
        }
    }

    /// Completed in the target submarine.
    pub fn completed(&self, cx: &Cx<'_>) -> bool {
        self.target.is_some() && cx.body.sub == self.target
    }

    /// The closest airlock of the target, then of other friendly
    /// submarines; until one is found any hull with a door outside does.
    fn airlock(&self, cx: &Cx<'_>) -> Option<(Entity, usize)> {
        let me = cx.me();
        let team = crate::sim::info::team_of(cx.world, me);
        let others = (0..sub_count(cx)).filter(|&s| {
            Some(s) != self.target && hulls::teams_friendly(team, conduct::sub_team(cx.world, s))
        });
        let list = &cx.world.resource::<crate::sim::EntityOrder>().hulls;
        let mut best: Option<(Entity, usize, f32, bool)> = None;
        for sub in self.target.into_iter().chain(others) {
            let mult = match self.others {
                Some(m) if Some(sub) != self.original => m,
                _ => 1.0,
            };
            for &h in list {
                if cx.world.get::<HullState>(h).is_none_or(|s| s.sub != sub) {
                    continue;
                }
                let airlock = hulls::is_airlock(cx.world, h);
                let have = best.is_some_and(|b| b.3);
                if !airlock && (have || !hulls::leads_outside(cx.world, h, me)) {
                    continue;
                }
                let Some(p) = hull_world(cx.world, h) else {
                    continue;
                };
                let d = (p[0] - cx.body.world[0]).hypot(p[1] - cx.body.world[1]) * mult;
                if best.is_none_or(|b| (airlock && !b.3) || d < b.2) {
                    best = Some((h, sub, d, airlock));
                }
            }
            if self.others.is_none() && best.is_some_and(|b| b.3 && b.1 == sub) {
                break;
            }
        }
        best.map(|b| (b.0, b.1))
    }

    /// The hull at the docking port that leads to the target submarine, or
    /// the airlock closest to it (§16).
    fn docked_hull(&self, cx: &Cx<'_>, target: usize) -> Option<Entity> {
        let docked = cx.world.get_resource::<DockedSubs>()?;
        let near = docked.connected(target);
        let port = docked.0.get(target)?.iter().find_map(|&(_, p)| {
            let q = world_port(cx, p)?.partner?;
            let other = conduct::sub_of(cx.world, q)
                .or_else(|| crate::sim::ai::enemy::perception::sub_of(cx.world, q))?;
            (Some(other) == cx.body.sub || near.contains(&other)).then_some(p)
        })?;
        let at = super::item_hull(cx.world, port)?;
        if hulls::is_airlock(cx.world, at) {
            return Some(at);
        }
        let from = hull_world(cx.world, at)?;
        let d = |h: Entity| {
            hull_world(cx.world, h)
                .map_or(f32::INFINITY, |p| (p[0] - from[0]).hypot(p[1] - from[1]))
        };
        cx.world
            .resource::<crate::sim::EntityOrder>()
            .hulls
            .iter()
            .copied()
            .filter(|&h| {
                cx.world
                    .get::<HullState>(h)
                    .is_some_and(|s| s.sub == target)
                    && hulls::is_airlock(cx.world, h)
            })
            .min_by(|a, b| d(*a).total_cmp(&d(*b)))
            .or(Some(at))
    }

    fn go(&mut self, o: &mut Objective, cx: &mut Cx<'_>, hull: Entity, only: Option<usize>) {
        let mut g = GoTo::new(GoToTarget::Entity(hull), 50.0);
        g.allow_outside = true;
        g.only_sub = only;
        let uid = cx.uid();
        self.goto = Some(o.add_sub(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))), false));
    }

    /// Act (§16).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let Some(target) = self.target else {
            o.abandon = true;
            return;
        };
        if self.goto.is_some_and(|u| !o.has_sub(u)) {
            self.goto = None;
        }
        let connected = cx.body.sub.is_some_and(|s| {
            s == target
                || cx
                    .world
                    .get_resource::<DockedSubs>()
                    .is_some_and(|d| d.connected(target).contains(&s))
        });
        let mut escaping = false;
        if cx.body.hull.is_some() || self.through_gap {
            if !connected {
                // In a foreign submarine: out through the closest gap.
                escaping = true;
                if !self.escaping {
                    self.escape = EscapeState::default();
                }
                let body = cx.body.clone();
                let visible = cx.brain.visible.clone();
                self.through_gap = exit::step(
                    cx.world,
                    &body,
                    &mut cx.brain.steering,
                    &mut self.escape,
                    &visible,
                );
                if !self.through_gap
                    && (self.escape.gap.is_none() || cx.brain.steering.path_unreachable())
                {
                    self.give_up(o, cx);
                }
            } else if cx.body.sub != Some(target) {
                if self.goto.is_none()
                    && let Some(hull) = self.docked_hull(cx, target)
                {
                    self.go(o, cx, hull, None);
                }
            } else {
                o.completed = true;
            }
        } else if self.goto.is_none() {
            if self.unstuck > 0.0 {
                self.unstuck -= cx.dt;
                let [x, y] = self.unstuck_dir;
                cx.brain.steering.manual(abyssal_physics::Vec2::new(x, y));
                cx.avoid(LOOK_AHEAD, 1.0);
                return;
            }
            match self.airlock(cx) {
                Some((hull, sub)) => {
                    self.target = Some(sub);
                    let only = (self.failures < TRIES_WITH_ONE_SUB).then_some(sub);
                    self.go(o, cx, hull, only);
                }
                None => self.give_up(o, cx),
            }
        }
        self.escaping = escaping;
    }

    fn give_up(&self, o: &mut Objective, cx: &mut Cx<'_>) {
        o.abandon = true;
        cx.brain.steering.reset();
        if o.is_order {
            cx.say("dialogcannotreturn", &[], 0.0, 5.0);
        }
    }

    /// Children: a failed swim counts; the second failure at one place
    /// makes the bot swim off in a random direction.
    pub fn on_child_done(&mut self, cx: &mut Cx<'_>, child: &Objective, done: bool) -> bool {
        if Some(child.uid) != self.goto {
            return false;
        }
        self.goto = None;
        if done || cx.body.hull.is_some() {
            return true;
        }
        self.failures += 1;
        let me = cx.body.world;
        let stuck = self
            .failed_at
            .is_some_and(|p| (p[0] - me[0]).hypot(p[1] - me[1]) < STUCK_DISTANCE);
        if stuck {
            let a = cx.rand(0.0, std::f32::consts::TAU);
            self.unstuck = UNSTUCK_TIME;
            self.unstuck_dir = [a.cos(), a.sin()];
            cx.brain.steering.reset();
            self.failed_at = None;
        } else {
            self.failed_at = Some(me);
        }
        true
    }
}

fn world_port<'a>(cx: &'a Cx<'_>, p: Entity) -> Option<&'a DockingPort> {
    cx.world.get::<DockingPort>(p)
}
