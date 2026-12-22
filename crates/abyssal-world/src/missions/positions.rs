// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where missions put things in a level: positions of interest and item
//! positions.
//!
//! Rules: `docs/specs/missions.md` Appendix A.

use abyssal_content::events::prefab::POSITION_TYPES;
use abyssal_core::random::{GameRng, random_index, range_f32, vector};
use abyssal_physics::{BodyHandle, Vec2 as PVec2};
use abyssal_sim::physics::category;
use abyssal_sim::sim::repair_tool::pick::{PickFilter, closest};

use crate::level::math::Vec2;
use crate::level::{Level, PositionOfInterest, PositionType};

// Matches original behaviour: tries of the item position query (A.2).
const ITEM_TRIES: usize = 10;

/// The flag of a position type.
pub fn flag(t: PositionType) -> u32 {
    match t {
        PositionType::MainPath => 1,
        PositionType::SidePath => 2,
        PositionType::Cave => 4,
        PositionType::Ruin => 8,
        PositionType::Wreck => 16,
        PositionType::BeaconStation => 32,
        PositionType::Abyss => 64,
        PositionType::AbyssCave => 128,
        PositionType::Outpost => 256,
    }
}

/// `MainPath` and `SidePath`.
pub const PATHS: u32 = 1 | 2;
/// Positions in the open level, which can lie in a wall.
const OPEN: u32 = 1 | 2 | 4 | 64 | 128;

/// A comma list of position types; `None` when a part is unknown (the
/// caller's default then applies).
pub fn parse_types(value: &str) -> Option<u32> {
    if value.trim().is_empty() {
        return None;
    }
    let mut out = 0;
    for part in value.split(',') {
        let p = part.trim();
        if p.eq_ignore_ascii_case("none") {
            continue;
        }
        out |= POSITION_TYPES
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(p))
            .map(|(_, f)| *f)
            .or_else(|| p.parse().ok())?;
    }
    Some(out)
}

/// Enclosed places have no open water below them.
fn enclosed(t: PositionType) -> bool {
    !matches!(
        t,
        PositionType::MainPath | PositionType::SidePath | PositionType::Abyss
    )
}

/// One search (A.1).
pub struct Query<'a> {
    /// Position type flags.
    pub types: u32,
    /// Minimum distance from every player submarine (0 = any).
    pub min_sub_distance: f32,
    /// World positions of the player submarines.
    pub player_subs: &'a [[f32; 2]],
    /// World positions of the main submarines.
    pub main_subs: &'a [[f32; 2]],
    /// Rejects positions.
    pub filter: Option<&'a dyn Fn(&PositionOfInterest) -> bool>,
}

fn distance_squared(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

/// Its position.
pub fn at(p: &PositionOfInterest) -> [f32; 2] {
    [p.position.x as f32, p.position.y as f32]
}

/// A position of interest (A.1): whether it meets the conditions, and the
/// position (a fallback when it does not). One draw unless there are no
/// positions, or the fallback is the farthest one.
pub fn interesting_position(
    level: &Level,
    q: &Query<'_>,
    rng: &mut impl GameRng,
) -> (bool, Option<PositionOfInterest>) {
    let all = &level.positions_of_interest;
    if all.is_empty() {
        return (false, None);
    }
    let suitable: Vec<&PositionOfInterest> = all
        .iter()
        .filter(|p| q.types & flag(p.position_type) != 0)
        .filter(|p| q.filter.is_none_or(|f| f(p)))
        .filter(|p| {
            q.types & OPEN == 0 || {
                let [x, y] = at(p);
                !level.is_inside_wall(Vec2::new(x, y))
            }
        })
        .collect();
    if suitable.is_empty() {
        return (false, random_index(rng, all.len()).map(|i| all[i]));
    }
    let min = q.min_sub_distance * q.min_sub_distance;
    let far: Vec<&PositionOfInterest> = suitable
        .iter()
        .copied()
        .filter(|p| {
            q.min_sub_distance <= 0.0
                || !q
                    .player_subs
                    .iter()
                    .any(|s| distance_squared(at(p), *s) < min)
        })
        .collect();
    if let Some(i) = random_index(rng, far.len()) {
        return (true, Some(*far[i]));
    }
    let mut best = suitable[0];
    let mut longest = 0.0;
    for p in suitable {
        let d: f32 = q
            .main_subs
            .iter()
            .map(|s| distance_squared(at(p), *s))
            .sum();
        if d > longest {
            longest = d;
            best = p;
        }
    }
    (false, Some(*best))
}

/// The surface below a point: the first level cell a ray straight down
/// hits, unless something else is hit first.
pub fn ground_below(
    world: &abyssal_sim::sim::EcsWorld,
    level: &Level,
    from: [f32; 2],
    player_subs: &[usize],
) -> Option<[f32; 2]> {
    let handles = world.get_resource::<abyssal_sim::sim::level::LevelState>();
    let mut ignored: Vec<BodyHandle> = level
        .extra_walls
        .iter()
        .filter(|w| !w.body.is_static || w.destructible.is_some())
        .filter_map(|w| handles?.bodies.get(w.body_id?).copied().flatten())
        .collect();
    let physics = &world.get_resource::<abyssal_sim::sim::Physics>()?.0;
    ignored.extend(
        player_subs
            .iter()
            .filter_map(|&s| physics.submarine_body(s)),
    );
    let filter = PickFilter {
        mask: Some(category::LEVEL | category::WALL),
        ignore_sensors: true,
        ignored: &ignored,
        custom: &|_, _| true,
        allow_inside: false,
    };
    let solver = physics.solver();
    let (hit, _) = closest(
        solver,
        PVec2::new(from[0] * 0.01, from[1] * 0.01),
        PVec2::new(from[0] * 0.01, (from[1] - level.height as f32) * 0.01),
        &filter,
    );
    let hit = hit?;
    let data = solver.body(hit.body)?.user_data;
    crate::level::rays::is_level_cell_body(data)
        .then_some([hit.point.x * 100.0, hit.point.y * 100.0])
}

/// An item position (A.2). `ground` finds the surface below a point,
/// `cargo_points` the cargo waypoints of the submarine at a position.
pub fn item_position(
    level: &Level,
    q: &Query<'_>,
    spread: f32,
    wall_offset: f32,
    ground: &dyn Fn([f32; 2]) -> Option<[f32; 2]>,
    cargo_points: &dyn Fn([f32; 2]) -> Vec<[f32; 2]>,
    rng: &mut impl GameRng,
) -> [f32; 2] {
    if level.positions_of_interest.is_empty() {
        return [level.width as f32 / 2.0, level.height as f32 / 2.0];
    }
    let mut last = [0.0; 2];
    for _ in 0..ITEM_TRIES {
        let Some(p) = interesting_position(level, q, rng).1 else {
            break;
        };
        let length = range_f32(rng, 0.0, spread);
        let offset = vector(rng, length);
        let mut start = at(&p);
        // Exactly one of the built places: at one of its cargo points.
        if [16, 32, 256].contains(&q.types) {
            let points = cargo_points(start);
            if let Some(i) = random_index(rng, points.len()) {
                start = points[i];
            }
        }
        let moved = [start[0] + offset[0], start[1] + offset[1]];
        if !level.is_inside_wall(Vec2::new(moved[0], moved[1])) {
            start = moved;
        }
        if !enclosed(p.position_type)
            && let Some(g) = ground(start)
        {
            return [g[0], g[1] + wall_offset];
        }
        last = start;
    }
    last
}
