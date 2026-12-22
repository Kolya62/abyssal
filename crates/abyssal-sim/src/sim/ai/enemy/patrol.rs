// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Patrolling: guardians go from room to room of their ruin, those that
//! swim through flooded rooms, others through dry ones.
//!
//! Rules: docs/specs/ai-enemy.md §13.2.

use std::sync::Arc;

use abyssal_content::characters::ai::AiParams;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::Enemy;
use crate::sim::ai::body::{Body, origin};
use crate::sim::ai::conduct;
use crate::sim::ai::nav::{Nav, SeekOptions};
use crate::sim::ai::pathfinder::{Graph, Node, SteeringPath};
use crate::sim::water::HullState;
use crate::sim::{EntityOrder, STEP, Unsynced};

// Matches original behaviour: constants of ai-enemy.md §13.2.
const SOON: f32 = 5.0;
const INTERVAL: f32 = 30.0;
const RETRY_STEP: f32 = 0.5;
/// How much wider than the creature a passage has to be.
const GAP_FACTOR: f32 = 1.5;
/// Rooms have to be this many times the creature's longer side.
const ROOM_FACTOR: f32 = 2.0;
/// A flooded room holds at least this much water (%), a dry one at most.
const FLOODED: f32 = 80.0;
const DRY: f32 = 50.0;
/// The distance it likes best, and where it loses interest (px).
const BEST: f32 = 1000.0;
const FAR: f32 = 3000.0;

/// The state of a patrol.
#[derive(Debug, Clone, Default)]
pub struct Patrol {
    /// The room it goes to.
    pub target: Option<Entity>,
    timer: f32,
    /// Grows while rooms turn out to be out of reach.
    wait: f32,
    /// Rooms still to be tried, with their weights.
    rooms: Option<Vec<(Entity, f32)>>,
}

/// The creature patrols at all.
pub(super) fn patrols(p: &AiParams) -> bool {
    p.patrol_flooded || p.patrol_dry
}

/// Water (%) of the hulls the path knows, read once per decision.
fn water(world: &World, hull: Option<Entity>) -> Option<f32> {
    hull.and_then(|h| world.get::<HullState>(h))
        .map(HullState::water_percentage)
}

/// The rooms a path may lead through.
fn allowed(p: &AiParams, inside: bool, water: Option<f32>) -> bool {
    let flooded = p.patrol_flooded && (!inside || water.is_none_or(|w| w >= FLOODED));
    flooded || (p.patrol_dry && inside && water.is_some_and(|w| w <= DRY))
}

/// How much a room draws it (§13.2).
fn weight(p: &AiParams, size: f32, distance: f32, water: f32) -> f32 {
    let near = if distance > BEST {
        1.0 - ((distance - BEST) / (FAR - BEST)).clamp(0.0, 1.0)
    } else {
        (distance / BEST).clamp(0.0, 1.0)
    };
    let wet = (water / 100.0).clamp(0.0, 1.0);
    let factor = match (p.patrol_dry, p.patrol_flooded) {
        (true, true) | (false, false) => 1.0,
        (true, false) => 1.0 - wet,
        (false, true) => wet,
    };
    size * near * factor
}

fn centre(world: &World, h: &HullState) -> [f32; 2] {
    let o = origin(world, Some(h.sub));
    [
        h.rect.x as f32 + h.rect.w as f32 / 2.0 + o[0],
        h.rect.y as f32 - h.rect.h as f32 / 2.0 + o[1],
    ]
}

fn find_rooms(world: &World, body: &Body, en: &Enemy) -> Vec<(Entity, f32)> {
    let (Some(sub), Some(own)) = (body.sub, body.hull.and_then(|h| world.get::<HullState>(h)))
    else {
        return Vec::new();
    };
    let p = &en.params;
    let least = en.sizes.length.max(en.sizes.width) * ROOM_FACTOR;
    let own_y = centre(world, own)[1];
    let mut out = Vec::new();
    for &e in &world.resource::<EntityOrder>().hulls {
        let Some(h) = world.get::<HullState>(e) else {
            continue;
        };
        if conduct::sub_team(world, h.sub) != conduct::sub_team(world, sub)
            || !conduct::subs_connected(world, Some(sub), Some(h.sub))
            || (h.rect.w as f32) < least
            || (h.rect.h as f32) < least
        {
            continue;
        }
        let water = h.water_percentage();
        if p.patrol_dry != p.patrol_flooded
            && ((p.patrol_dry && water > DRY) || (p.patrol_flooded && water < FLOODED))
        {
            continue;
        }
        let at = centre(world, h);
        // Not to another floor on foot.
        if p.patrol_dry && water < FLOODED && (own_y - at[1]).abs() > own.rect.h as f32 / 2.0 {
            continue;
        }
        let d = super::dist(body.world, at);
        out.push((e, weight(p, (h.rect.w + h.rect.h) as f32, d, water)));
    }
    out
}

/// One tick; false = it idles instead.
pub(super) fn update(world: &mut World, body: &Body, en: &mut Enemy) -> bool {
    if !en.steering.indoor {
        return false;
    }
    let Some(graph) = world
        .get_resource::<crate::sim::ai::WaypointGraph>()
        .map(|g| g.0.clone())
    else {
        return false;
    };
    if en.patrol.target.is_none() || en.steering.path_unreachable() || en.steering.path_finished() {
        en.patrol.timer = en.patrol.timer.min(SOON);
    }
    if en.patrol.timer > 0.0 {
        en.patrol.timer -= STEP as f32;
    } else {
        search(world, body, en, &graph);
    }
    let Some(target) = en.patrol.target else {
        return false;
    };
    let on_the_way = en
        .steering
        .path
        .as_ref()
        .is_some_and(|p| !p.unreachable && !p.finished());
    if !on_the_way {
        return false;
    }
    let Some(to) = world
        .get::<HullState>(target)
        .map(|h| super::host_m(world, body, centre(world, h)))
    else {
        en.patrol.target = None;
        return false;
    };
    let nodes = node_filter(world, body, en, &graph);
    with_nav(world, body, en, &graph, |nav| {
        let filter = |n: &Node| nodes.get(&n.id).copied().unwrap_or(false);
        nav.seek(
            to,
            1.0,
            &SeekOptions {
                node: Some(&filter),
                ..SeekOptions::default()
            },
        );
    });
    true
}

type NodeFilter = abyssal_core::collections::HashMap<crate::EntityId, bool>;

/// Which nodes the patrol may use now.
fn node_filter(world: &World, body: &Body, en: &Enemy, graph: &Graph) -> NodeFilter {
    // Only a new path asks; most ticks follow the old one.
    if en.steering.path_timer >= 0.0 {
        return NodeFilter::default();
    }
    let inside = body.hull.is_some();
    graph
        .nodes
        .iter()
        .map(|n| (n.id, allowed(&en.params, inside, water(world, n.hull))))
        .collect()
}

fn with_nav<R>(
    world: &mut World,
    body: &Body,
    en: &mut Enemy,
    graph: &Arc<Graph>,
    f: impl FnOnce(&mut Nav<'_>) -> R,
) -> R {
    let b = super::attack::nav_body(body, en);
    let visible = en.visible.clone();
    f(&mut Nav {
        world,
        body: &b,
        steering: &mut en.steering,
        graph,
        visible: &visible,
        priority: en.path_priority,
    })
}

/// First the rooms are looked up, then one is tried per tick.
fn search(world: &mut World, body: &Body, en: &mut Enemy, graph: &Arc<Graph>) {
    let Some(mut rooms) = en.patrol.rooms.take() else {
        en.patrol.rooms = Some(find_rooms(world, body, en));
        return;
    };
    let weights: Vec<f32> = rooms.iter().map(|r| r.1).collect();
    let picked = {
        let mut rng = world.resource_mut::<Unsynced>();
        abyssal_core::random::weighted_index(&mut rng.0, &weights)
    };
    let Some(i) = picked else {
        en.patrol.timer = INTERVAL;
        return;
    };
    let room = rooms[i].0;
    let to = world
        .get::<HullState>(room)
        .map(|h| super::host_m(world, body, centre(world, h)));
    let mut wide = body.clone();
    wide.size = wide.size.map(|s| s * GAP_FACTOR);
    let inside = body.hull.is_some();
    let nodes: NodeFilter = graph
        .nodes
        .iter()
        .map(|n| (n.id, allowed(&en.params, inside, water(world, n.hull))))
        .collect();
    let path = to.map_or_else(SteeringPath::unreachable, |to: Vec2| {
        with_nav(world, &wide, en, graph, |nav| {
            let filter = |n: &Node| nodes.get(&n.id).copied().unwrap_or(false);
            nav.find(
                to,
                &SeekOptions {
                    node: Some(&filter),
                    ..SeekOptions::default()
                },
            )
        })
    });
    if path.unreachable {
        rooms.remove(i);
        en.patrol.rooms = Some(rooms);
        en.steering.reset();
        en.steering.reset_path();
        en.patrol.target = None;
        en.patrol.wait = (en.patrol.wait + RETRY_STEP).min(SOON);
        en.patrol.timer = en.patrol.wait;
    } else {
        en.steering.path = Some(path);
        en.steering.target = to;
        en.steering.dirty = false;
        en.steering.path_timer = en.steering.path_timer.min(1.0);
        en.patrol.target = Some(room);
        en.patrol.wait = 0.0;
        en.patrol.timer = INTERVAL * super::rand(world, 0.5, 1.5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(text: &str) -> AiParams {
        let doc = abyssal_xml::Document::parse(text).unwrap();
        AiParams::read(&doc.root, &mut Vec::new())
    }

    #[test]
    fn swimmers_patrol_flooded_rooms() {
        let wet = params(r#"<ai patrolflooded="true"/>"#);
        assert!(allowed(&wet, true, Some(90.0)) && !allowed(&wet, true, Some(60.0)));
        assert!(allowed(&wet, true, None));
        let dry = params(r#"<ai patroldry="true"/>"#);
        assert!(allowed(&dry, true, Some(10.0)) && !allowed(&dry, true, Some(60.0)));
        assert!(!allowed(&dry, true, None) && !allowed(&dry, false, Some(0.0)));
        // Far but not too far, and wet for a swimmer.
        assert_eq!(weight(&wet, 1000.0, 1000.0, 100.0), 1000.0);
        assert_eq!(weight(&wet, 1000.0, 2000.0, 100.0), 500.0);
        assert_eq!(weight(&wet, 1000.0, 500.0, 50.0), 250.0);
        assert_eq!(weight(&dry, 1000.0, 1000.0, 100.0), 0.0);
        let both = params(r#"<ai patroldry="true" patrolflooded="true"/>"#);
        assert_eq!(weight(&both, 1000.0, 1000.0, 70.0), 1000.0);
    }
}
