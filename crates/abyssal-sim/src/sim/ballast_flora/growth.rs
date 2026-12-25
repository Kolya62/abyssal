// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Growing one branch: collision, foliage, hull lookup, linking, tile
//! types, root growths, breakthrough and branch bodies.
//!
//! Rules: `docs/specs/ballast-flora.md` §4 (root), §7 (growth), §7.9
//! (bodies), §21 (draw order).

use abyssal_core::random::{self, GameRng};
use abyssal_physics::{BodyDef, BodyType, Filter, FixtureDef, PolygonShape};
use bevy_ecs::prelude::World;

use super::{
    BOTTOM, Branch, CROSS_JUNCTION, FLORA_TAG, Flora, FloraEvent, Foliage, IRect, LEFT, RIGHT,
    STEM, TAG_MASK, TOP, event, opposite, origin, rng, side_offset,
};
use crate::physics::{DISPLAY_TO_SIM, category, to_sim};
use crate::sim::Physics;
use crate::sim::repair_tool::pick::{self, PickFilter};
use crate::sim::walls::WallState;
use crate::sim::water::HullState;

// Matches original behaviour: branch body sizes and density (§7.9).
const BRANCH_BODY: f32 = 32.0;
const ROOT_BODY: f32 = 96.0;
const BODY_DENSITY: f32 = 1.5;

/// Creates the root (§4): position (0, 0), Stem, only the top side free,
/// growth step 1, root health, no foliage.
pub(super) fn create_root(world: &mut World, f: &mut Flora) {
    if f.root.is_some() {
        tracing::error!("ballast flora: a root was created twice");
    }
    let mut b = Branch::new(rng(world), [0.0, 0.0], STEM);
    b.blocked = BOTTOM | LEFT | RIGHT;
    b.growth_step = 1.0;
    b.vine_step = 1.0;
    b.max_health = f.props.root_health as f32;
    b.set_health(f.props.root_health as f32);
    b.is_root = true;
    b.hull = Some(f.hull);
    b.id = next_id(f);
    let i = f.arena.len();
    f.arena.push(b);
    f.list.push(i);
    f.root = Some(i);
    create_body(world, f, i);
}

/// New id: highest current id + 1 (§7.7).
pub(super) fn next_id(f: &Flora) -> i32 {
    f.branches().map(|b| b.id).max().unwrap_or(0) + 1
}

/// A random foliage configuration (`growables.md` §7.6): variant, scale in
/// [0.5, 1), rotation in [0, 360) degrees, all double draws.
fn random_foliage(rng: &mut impl GameRng, variants: i32) -> Foliage {
    let variant = random::range_i32(rng, 0, variants);
    let scale = (rng.next_double() * 0.5 + 0.5) as f32;
    let rotation = (rng.next_double() * 360.0) as f32;
    Foliage {
        variant,
        rotation,
        scale,
    }
}

/// §7.2: grows a branch from `parent` on `side` (or at `forced`, relative
/// to the origin). Returns the new branch's arena index.
pub(super) fn grow(
    world: &mut World,
    f: &mut Flora,
    parent: usize,
    side: u8,
    root_growth: bool,
    forced: Option<[f32; 2]>,
) -> Option<usize> {
    // 1.
    if !root_growth && f.arena[parent].occupied() & side != 0 {
        return None;
    }
    // 2.
    let position = forced.unwrap_or_else(|| {
        let p = f.arena[parent].position;
        let d = side_offset(side);
        [p[0] + d[0], p[1] + d[1]]
    });
    let rect = IRect::cell(position);
    // 3.
    if collides(world, f, &rect, root_growth) {
        if !root_growth {
            f.arena[parent].blocked |= side;
        }
        f.arena[parent].failed += 1;
        return None;
    }
    // 4. Foliage draws.
    let (flower_p, leaf_p) = (f.props.flower_probability, f.props.leaf_probability);
    let (flowers, leaves) = (f.prefab.flower_variants, f.prefab.leaf_variants);
    let r = rng(world);
    let mut flower = Foliage::default();
    if f64::from(flower_p) > r.next_double() {
        flower = random_foliage(r, flowers);
    }
    let mut leaf = Foliage::default();
    if f64::from(leaf_p) > r.next_double() {
        leaf = random_foliage(r, leaves);
    }
    // 5. Construction (pulse delay drawn first).
    let mut b = Branch::new(r, position, CROSS_JUNCTION);
    b.parent = Some(parent);
    b.depth = f.arena[parent].depth + 1;
    b.flower = flower;
    b.leaf = leaf;
    b.rect = rect;
    b.id = next_id(f);
    b.max_health = f.props.branch_health as f32;
    b.set_health(f.props.branch_health as f32);
    b.is_root_growth = root_growth;
    // 6. Hull lookup at the world position, the root hull tried first.
    let o = origin(world, f);
    let hull =
        crate::sim::repair_tool::ray::hull_at_world(world, o.world_of(position), Some(f.hull))
            .filter(|&h| world.get::<HullState>(h).is_some_and(|s| s.sub == f.sub));
    let Some(hull) = hull else {
        if !root_growth {
            f.arena[parent].blocked |= side;
        }
        f.arena[parent].failed += 1;
        return None;
    };
    b.hull = Some(hull);
    // 7–8.
    let i = f.arena.len();
    f.arena.push(b);
    link(f, i, Some(parent));
    f.list.push(i);
    // 9.
    success_hooks(world, f, i);
    // 10.
    if f.growth_warps > 0 {
        f.growth_warps -= 1;
    }
    // 11.
    top_up_root_growths(world, f);
    Some(i)
}

/// §7.6: one more root growth when there are fewer than desired; a
/// success recurses through its own step 11.
fn top_up_root_growths(world: &mut World, f: &mut Flora) {
    let Some(root) = f.root else { return };
    let count = f.root_growths();
    if count >= f.desired_root_growths() {
        return;
    }
    let r = rng(world);
    let radius = (count.max(1) as f32) * random::range_f32(r, 3.0, 5.0);
    let v = random::vector(r, radius);
    let p = f.arena[root].position;
    grow(world, f, root, 0, true, Some([p[0] + v[0], p[1] + v[1]]));
}

/// §7.3: the cell collides with an existing branch's cell (normal
/// branches only) or one of its edges hits a wall or submarine body.
fn collides(world: &World, f: &Flora, rect: &IRect, root_growth: bool) -> bool {
    if !root_growth && f.branches().any(|b| b.rect.contains(rect)) {
        return true;
    }
    let o = origin(world, f);
    let moved = rect.moved([o.hidden[0] as i32, o.hidden[1] as i32]);
    let (x0, y0) = (moved.x as f32, moved.y as f32);
    let (x1, y1) = ((moved.x + moved.w) as f32, (moved.y - moved.h) as f32);
    let edges = [
        ([x0, y0], [x1, y0]),
        ([x1, y0], [x1, y1]),
        ([x1, y1], [x0, y1]),
        ([x0, y1], [x0, y0]),
    ];
    edges.iter().any(|(a, b)| edge_hits(world, *a, *b))
}

/// One edge as a closest-hit ray in hidden space (`repair-tool.md` §5.1
/// without "inside", §5.3): bodies of walls and submarines whose fixture
/// collides with items.
fn edge_hits(world: &World, a: [f32; 2], b: [f32; 2]) -> bool {
    let Some(physics) = world.get_resource::<Physics>() else {
        return false;
    };
    let scene = &physics.0;
    let index = world.get_resource::<crate::sim::EntityIndex>();
    let custom = |solver: &abyssal_physics::World, fx: abyssal_physics::FixtureHandle| {
        let Some(fixture) = solver.fixture(fx) else {
            return false;
        };
        if fixture.filter().mask & category::ITEM == 0 {
            return false;
        }
        let body = fixture.body();
        if scene.submarine_of_body(body).is_some() {
            return true;
        }
        let Some(data) = solver.body(body).map(|b| b.user_data) else {
            return false;
        };
        if data & TAG_MASK != 0 {
            return false;
        }
        let Ok(id) = u16::try_from(data) else {
            return false;
        };
        index
            .and_then(|i| i.get(crate::EntityId(id)))
            .is_some_and(|e| world.get::<WallState>(e).is_some())
    };
    let filter = PickFilter {
        mask: Some(category::WALL | category::CHARACTER | category::ITEM | category::LEVEL),
        ignore_sensors: true,
        ignored: &[],
        custom: &custom,
        allow_inside: false,
    };
    let (start, end) = (to_sim(a), to_sim(b));
    let d = end - start;
    if d.x * d.x + d.y * d.y < 0.0001 {
        return false;
    }
    pick::closest(scene.solver(), start, end, &filter)
        .0
        .is_some()
}

/// §7.4: links branch `new` with every listed branch next to it.
pub(super) fn link(f: &mut Flora, new: usize, parent: Option<usize>) {
    let list = f.list.clone();
    for other in list {
        let (pn, po) = (f.arena[new].position, f.arena[other].position);
        let dx = (pn[0] - po[0]) as i32;
        let dy = (pn[1] - po[1]) as i32;
        let (ax, ay) = (dx.abs(), dy.abs());
        if ax > 32 || ay > 32 || (ax != 0 && ay != 0) {
            continue;
        }
        let c = if ax > ay {
            if dx > 0 { RIGHT } else { LEFT }
        } else if dy > 0 {
            TOP
        } else {
            BOTTOM
        };
        let o = opposite(c);
        if let Some(p) = parent {
            if f.arena[other].blocked & c != 0 {
                f.arena[new].blocked |= o;
                continue;
            } else if other != p {
                f.arena[other].blocked |= c;
                f.arena[new].blocked |= o;
            } else {
                f.arena[other].connected |= c;
                f.arena[new].connected |= o;
            }
        }
        if f.arena[new].connection(o).is_none() {
            f.arena[new].connections.push((o, other));
        }
        if f.arena[other].connection(c).is_none() {
            f.arena[other].connections.push((c, new));
        }
    }
}

/// §7.5: every non-Stem branch takes its connected set as type.
pub(super) fn recompute_types(f: &mut Flora) {
    for &i in &f.list {
        let b = &mut f.arena[i];
        if b.tile != STEM {
            b.tile = b.connected;
        }
    }
}

/// One branch's type after a neighbour change.
pub(super) fn recompute_type(b: &mut Branch) {
    if b.tile != STEM {
        b.tile = b.connected;
    }
}

/// §7.8: breakthrough, flower shrapnel, the body, tile types.
pub(super) fn success_hooks(world: &mut World, f: &mut Flora, new: usize) {
    if !f.props.has_broken_through {
        let o = origin(world, f);
        if f.list.len() as i64 > i64::from(f.props.breakthrough_point) {
            f.props.has_broken_through = true;
            let bodies: Vec<_> = f.branches().filter_map(|b| b.body).collect();
            if let Some(mut physics) = world.get_resource_mut::<Physics>() {
                for b in bodies {
                    physics.0.set_body_enabled(b, true);
                }
            }
            let positions: Vec<[f32; 2]> = f.branches().map(|b| o.world_of(b.position)).collect();
            for position in positions {
                event(world, FloraEvent::Shrapnel { position });
            }
            event(
                world,
                FloraEvent::Burst {
                    position: o.world,
                    sound: f.props.burst_sound.clone(),
                    damage: f.props.breakthrough_point as f32,
                },
            );
        }
        if f.arena[new].flower.variant >= 0 {
            let position = o.world_of(f.arena[new].position);
            event(world, FloraEvent::Shrapnel { position });
            let b = &mut f.arena[new];
            b.growth_step = 2.0;
            b.vine_step = 1.0;
            b.flower_step = 1.0;
            b.growth_offset = [0.0; 2];
            event(
                world,
                FloraEvent::Burst {
                    position,
                    sound: f.props.burst_sound.clone(),
                    damage: 1.0,
                },
            );
        }
    }
    create_body(world, f, new);
    recompute_types(f);
}

/// §7.9: the branch's static body (hit box for tools), enabled only after
/// breakthrough.
pub(super) fn create_body(world: &mut World, f: &mut Flora, i: usize) {
    let o = origin(world, f);
    let size = if f.arena[i].is_root {
        ROOT_BODY
    } else {
        BRANCH_BODY
    };
    let p = o.hidden_of(f.arena[i].position);
    let enabled = f.props.has_broken_through;
    let data = FLORA_TAG | (u64::from(f.hull_id.0) << 24) | (i as u64 & 0xFF_FFFF);
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let half = size / 2.0 * DISPLAY_TO_SIM;
    let Ok(shape) = PolygonShape::new_box(half, half) else {
        return;
    };
    let solver = physics.0.solver_mut();
    let Ok(body) = solver.create_body(&BodyDef {
        body_type: BodyType::Static,
        position: to_sim(p),
        enabled,
        user_data: data,
        ..BodyDef::default()
    }) else {
        return;
    };
    let filter = Filter {
        categories: category::REPAIRABLE_WALL,
        mask: category::REPAIRABLE_WALL,
        group: 0,
    };
    if let Err(e) = solver.create_fixture(
        body,
        FixtureDef::new(shape).density(BODY_DENSITY).filter(filter),
    ) {
        tracing::warn!("ballast flora branch body: {e}");
    }
    f.arena[i].body = Some(body);
}

/// Decodes a branch body's user data: (root hull id, arena index).
pub fn decode_body(data: u64) -> Option<(crate::EntityId, usize)> {
    if data & TAG_MASK != FLORA_TAG {
        return None;
    }
    let hull = ((data >> 24) & 0xFFFF) as u16;
    Some((crate::EntityId(hull), (data & 0xFF_FFFF) as usize))
}
