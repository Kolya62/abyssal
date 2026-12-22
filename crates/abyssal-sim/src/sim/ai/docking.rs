// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What docking does to the waypoint graph: the link through the two
//! doors, and the outdoor links the other submarine blocks.
//!
//! Rules: docs/specs/ai-pathfinding.md §2.8, §3.2.

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use bevy_ecs::prelude::{Entity, Resource, World};

use super::graph::WaypointGraph;
use super::pathfinder::{Graph, Node};
use super::rays::{self, Hulls};
use crate::physics::category;
use crate::sim::EntityOrder;
use crate::sim::interaction::reach::Spaces;
use crate::sim::water::HullState;

/// Nodes whose links were obstructed for a docked submarine: (submarine,
/// the other submarine) → node indices.
#[derive(Resource, Debug, Default)]
pub(crate) struct Obstructions(HashMap<(usize, usize), Vec<usize>>);

fn node_world(spaces: &Spaces, n: &Node) -> [f32; 2] {
    let o = n.sub.map_or([0.0; 2], |s| spaces.origin(s));
    [n.pos[0] + o[0], n.pos[1] + o[1]]
}

/// The hull of any submarine that contains the node now.
fn hull_of(world: &World, spaces: &Spaces, n: &Node) -> Option<Entity> {
    let p = node_world(spaces, n);
    world
        .resource::<EntityOrder>()
        .hulls
        .iter()
        .copied()
        .find(|&h| {
            world.get::<HullState>(h).is_some_and(|s| {
                let o = spaces.origin(s.sub);
                s.rect.contains([p[0] - o[0], p[1] - o[1]])
            })
        })
}

fn edit(world: &mut World, f: impl FnOnce(&World, &mut Graph)) {
    let Some(mut graph) = world.remove_resource::<WaypointGraph>() else {
        return;
    };
    f(world, Arc::make_mut(&mut graph.0));
    world.insert_resource(graph);
}

fn door_node(g: &Graph, door: Entity) -> Option<usize> {
    g.nodes.iter().position(|n| n.door == Some(door))
}

/// Links or unlinks the waypoints of the two doors of a docking (§2.8).
pub(crate) fn link_doors(world: &mut World, a: Option<Entity>, b: Option<Entity>, link: bool) {
    let (Some(a), Some(b)) = (a, b) else {
        return;
    };
    edit(world, |world, g| {
        let (Some(i), Some(j)) = (door_node(g, a), door_node(g, b)) else {
            return;
        };
        let spaces = Spaces::capture(world);
        for (k, other) in [(i, j), (j, i)] {
            g.nodes[k].hull = hull_of(world, &spaces, &g.nodes[k]);
            let list = &mut g.nodes[k].connections;
            if !link {
                list.retain(|&c| c != other);
            } else if !list.contains(&other) {
                list.push(other);
            }
        }
    });
}

/// Refreshes the hulls of a submarine's outdoor nodes: the ones that were
/// outside when the graph was built.
fn refresh_outdoor(world: &World, g: &mut Graph, sub: usize) {
    let spaces = Spaces::capture(world);
    for n in &mut g.nodes {
        if n.sub == Some(sub) && n.outer {
            n.hull = hull_of(world, &spaces, n);
        }
    }
}

/// Marks the outdoor links of `sub` that the submarines docked to it block
/// (§2.8 temporary obstruction).
pub(crate) fn obstruct(world: &mut World, sub: usize, others: &[usize]) {
    let mut marked: Vec<((usize, usize), Vec<usize>)> = Vec::new();
    edit(world, |world, g| {
        refresh_outdoor(world, g, sub);
        let spaces = Spaces::capture(world);
        for &other in others.iter().filter(|&&o| o != sub) {
            let mut nodes = Vec::new();
            for i in 0..g.nodes.len() {
                if g.nodes[i].sub != Some(sub) || !g.nodes[i].outer {
                    continue;
                }
                for j in g.nodes[i].connections.clone() {
                    let (a, b) = (&g.nodes[i], &g.nodes[j]);
                    if b.sub != Some(sub)
                        || !b.outer
                        || a.obstructed.contains(&j)
                        || b.ladder.is_some()
                    {
                        continue;
                    }
                    let inside_other = a
                        .hull
                        .and_then(|h| world.get::<HullState>(h))
                        .is_some_and(|h| h.sub != sub);
                    if !inside_other && !blocked_by(world, &spaces, a, b, other) {
                        continue;
                    }
                    g.nodes[i].obstructed.push(j);
                    if !g.nodes[j].obstructed.contains(&i) {
                        g.nodes[j].obstructed.push(i);
                    }
                    nodes.extend([i, j]);
                }
            }
            if !nodes.is_empty() {
                marked.push(((sub, other), nodes));
            }
        }
    });
    let mut memory = world.get_resource_or_insert_with(Obstructions::default);
    for (key, nodes) in marked {
        memory.0.entry(key).or_default().extend(nodes);
    }
    crate::sim::machines::autopilot::refresh_obstructed(world);
}

/// A wall or door of `other` stands between the two nodes (starting inside
/// one counts).
fn blocked_by(world: &World, spaces: &Spaces, a: &Node, b: &Node, other: usize) -> bool {
    let from = spaces.to_solver(node_world(spaces, a), Some(other));
    let to = spaces.to_solver(node_world(spaces, b), Some(other));
    if rays::cast(world, from, to, category::WALL, Hulls::Ignored, None).is_some() {
        return true;
    }
    rays::inside(world, from, category::WALL)
}

/// Undocking frees the links that were blocked for the other submarine:
/// every obstruction of the remembered nodes goes (quirk: also the ones
/// the level set).
pub(crate) fn clear(world: &mut World, sub: usize, other: usize) {
    let nodes = world
        .get_resource_mut::<Obstructions>()
        .and_then(|mut m| m.0.remove(&(sub, other)))
        .unwrap_or_default();
    edit(world, |world, g| {
        refresh_outdoor(world, g, sub);
        for n in nodes {
            g.nodes[n].obstructed.clear();
        }
    });
    crate::sim::machines::autopilot::refresh_obstructed(world);
}

/// A hull goes away (docking hulls, hulls linked to a port): its nodes look
/// up their hull again.
pub(crate) fn hull_removed(world: &mut World, hull: Entity) {
    let used = world
        .get_resource::<WaypointGraph>()
        .is_some_and(|g| g.0.nodes.iter().any(|n| n.hull == Some(hull)));
    if !used {
        return;
    }
    edit(world, |world, g| {
        let spaces = Spaces::capture(world);
        for n in g.nodes.iter_mut().filter(|n| n.hull == Some(hull)) {
            n.hull = hull_of(world, &spaces, n);
        }
    });
}
