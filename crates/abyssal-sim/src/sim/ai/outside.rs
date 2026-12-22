// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Bots outside a submarine: is the way to the target blocked, by rock or
//! by a hull, and which steering manager is in charge.
//!
//! Rules: docs/specs/ai-pathfinding.md §8.2, docs/specs/ai-core.md §3.6.

use abyssal_physics::Vec2;

use super::enemy::perception::sub_of;
use super::enemy::{SubInfo, sub_extent};
use super::manager::Manager;
use super::objective::{Cx, Kind, Objective};
use super::objectives::goto::GoTo;
use super::pathfinder::Node;
use super::rays::{self, Hulls};
use crate::physics::category;
use crate::sim::interaction::reach::Spaces;

// Matches original behaviour: outside check (§8.2) and steering buffer
// (ai-core.md §3.6).
const CHECK_LONG: f32 = 5.0;
const CHECK_SHORT: f32 = 1.0;
const NEAR_TARGET: f32 = 2000.0;
const BUFFER: [f32; 2] = [500.0, 5000.0];
const BUFFER_GROWTH: f32 = 100.0;
const NODE_LOOK: f32 = 5.0;

/// What a bot knows of its way outside.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outside {
    /// The straight way to the target is blocked.
    pub blocked: bool,
    /// Rock (or a ruin) blocks it: only the level's waypoints are used.
    pub level_nodes: bool,
    timer: f32,
    buffer: f32,
}

impl Default for Outside {
    fn default() -> Self {
        Self {
            blocked: false,
            level_nodes: false,
            timer: 0.0,
            buffer: BUFFER[0],
        }
    }
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The innermost active go-to.
fn last_goto(m: &Manager) -> Option<&GoTo> {
    let mut chain: Vec<&Objective> = Vec::new();
    m.current_objective()?.walk(&mut chain);
    chain.into_iter().rev().find_map(|o| match &o.kind {
        Kind::GoTo(g) => Some(&**g),
        _ => None,
    })
}

/// The target of the way: the selected AI target, else the last active
/// go-to's: world position and submarine.
fn target(m: &Manager, cx: &Cx<'_>) -> Option<([f32; 2], Option<usize>)> {
    let selected = cx.brain.ai_target.and_then(|e| {
        let p = super::enemy::perception::world_pos(cx.world, e)?;
        Some((p, sub_of(cx.world, e)))
    });
    selected.or_else(|| {
        let g = last_goto(m)?;
        Some((g.target_pos(cx)?, g.target_sub(cx)))
    })
}

/// Every node of the current path passes `f`.
fn path_only(cx: &Cx<'_>, f: impl Fn(&Node) -> bool) -> bool {
    cx.brain
        .steering
        .path
        .as_ref()
        .is_some_and(|p| p.nodes.iter().filter_map(|&n| cx.graph.nodes.get(n)).all(f))
}

/// One decision: the obstacle check outside, then the steering manager.
pub(crate) fn update(m: &Manager, cx: &mut Cx<'_>) {
    let outside = cx.body.sub.is_none();
    if outside {
        cx.brain.outside.timer -= cx.dt;
        if cx.brain.outside.timer <= 0.0 {
            check(m, cx);
        }
    } else {
        cx.brain.outside.blocked = false;
        cx.brain.outside.level_nodes = false;
    }
    // Close to the submarine of the selected AI target.
    let near = |cx: &Cx<'_>, margin: f32| {
        cx.brain
            .ai_target
            .and_then(|t| sub_of(cx.world, t))
            .is_some_and(|s| {
                let (centre, half) = sub_extent(cx.world, s);
                dist(cx.body.world, centre) < margin + half
            })
    };
    let indoor = !outside
        || cx.brain.outside.blocked
        || cx.brain.steering.has_valid_path(true, true)
        || near(cx, cx.brain.outside.buffer);
    let buffer = if !indoor {
        cx.brain.steering.use_outdoor();
        BUFFER[0]
    } else {
        cx.brain.steering.use_indoor();
        if near(cx, BUFFER[1]) {
            cx.brain.outside.buffer + BUFFER_GROWTH * cx.dt
        } else {
            BUFFER[0]
        }
    };
    cx.brain.outside.buffer = buffer.clamp(BUFFER[0], BUFFER[1]);
}

/// The obstacle check (§8.2).
fn check(m: &Manager, cx: &mut Cx<'_>) {
    let valid = cx.brain.steering.has_valid_path(true, true);
    cx.brain.outside = Outside {
        timer: CHECK_LONG,
        buffer: cx.brain.outside.buffer,
        ..Outside::default()
    };
    let me = cx.body.world;
    let target = target(m, cx).filter(|(p, sub)| sub.is_none() || dist(me, *p) >= NEAR_TARGET);
    let ruin = |cx: &Cx<'_>, s: usize| {
        cx.world
            .get_resource::<SubInfo>()
            .and_then(|i| i.subs.get(s))
            .is_some_and(|f| f.ruin)
    };
    let spaces = Spaces::capture(cx.world);
    if let Some((p, sub)) = target {
        let from = spaces.to_solver(me, None);
        let to = spaces.to_solver(p, None);
        let walls = category::LEVEL | category::WALL;
        let hulls = sub.map_or(Hulls::Solid, Hulls::Except);
        let hit = rays::cast(cx.world, from, to, walls, hulls, None);
        cx.brain.outside.blocked = hit.is_some();
        // A hull in the way: the nodes of that submarine lead round it.
        let level = hit.is_some_and(|h| h.sub.is_none_or(|s| ruin(cx, s)));
        cx.brain.outside.level_nodes = level;
        let wrong = if level {
            valid && path_only(cx, |n| n.sub.is_some())
        } else {
            valid && path_only(cx, |n| n.sub.is_none())
        };
        if wrong {
            cx.brain.steering.reset_path();
        }
    } else if valid {
        cx.brain.outside.timer = CHECK_SHORT;
        // The path finder knows nothing of the submarines docked to the
        // main one.
        let Some(main) = crate::sim::events::actions::main_sub(cx.world) else {
            return;
        };
        let docked = cx
            .world
            .get_resource::<crate::sim::docking::DockedSubs>()
            .map(|d| d.connected(main))
            .unwrap_or_default();
        let node = cx
            .brain
            .steering
            .path
            .as_ref()
            .and_then(|p| p.current())
            .map(|n| &cx.graph.nodes[n]);
        let Some(node) = node else {
            return;
        };
        let o = node.sub.map_or([0.0; 2], |s| spaces.origin(s));
        let mut d = Vec2::new(
            (node.pos[0] + o[0] - me[0]) * 0.01,
            (node.pos[1] + o[1] - me[1]) * 0.01,
        );
        let reach = NODE_LOOK * cx.body.front();
        if d.length() > reach {
            d.normalize();
            d = reach * d;
        }
        let blocked = docked.into_iter().filter(|&s| s != main).any(|s| {
            let from = spaces.to_solver(me, Some(s));
            rays::visibility(cx.world, from, from + d, false).is_some()
        });
        if blocked && let Some(p) = cx.brain.steering.path.as_mut() {
            p.unreachable = true;
        }
    }
}
