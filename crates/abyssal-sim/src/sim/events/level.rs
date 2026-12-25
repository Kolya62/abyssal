// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the event manager reads of the level and of where the crew is:
//! places, ruins, caves and wrecks, the reference entity, the distance
//! travelled, "the crew is away".
//!
//! Rules: `docs/specs/events.md` §4.5 step 2 (areas), §5.5 step 1, §7,
//! §10.3 (positions).

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Resource, World};

use super::world as w;
use crate::physics::DISPLAY_TO_SIM;
use crate::sim::Physics;
use crate::sim::ai::conduct;
use crate::sim::level::LevelState;

// Matches original behaviour: the crew is away within this distance of a
// ruin, cave, wreck or beacon station (§7.2).
const AWAY: f32 = 1000.0;
// ... and sets that may not start at once wait for this distance (m) from
// the ends of the level (§5.5 step 1).
const FROM_ENDS: f64 = 50.0;

/// `PositionType` flags (§10.1).
pub mod place {
    /// Main path.
    pub const MAIN_PATH: u32 = 1;
    /// Side path.
    pub const SIDE_PATH: u32 = 2;
    /// Cave.
    pub const CAVE: u32 = 4;
    /// Ruin.
    pub const RUIN: u32 = 8;
    /// Wreck.
    pub const WRECK: u32 = 16;
    /// Beacon station.
    pub const BEACON: u32 = 32;
    /// Abyss.
    pub const ABYSS: u32 = 64;
    /// Cave in the abyss.
    pub const ABYSS_CAVE: u32 = 128;
    /// Outpost.
    pub const OUTPOST: u32 = 256;
}

/// A place in the level where something can be (a position of interest).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelPlace {
    /// World position.
    pub position: [f32; 2],
    /// One flag of [`place`].
    pub kind: u32,
    /// The wreck, beacon station or outpost it is in.
    pub sub: Option<usize>,
    /// Index of its ruin.
    pub ruin: Option<usize>,
    /// Index of its cave.
    pub cave: Option<usize>,
}

/// A rectangle in the world, Y up, `min` = its left lower corner.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Area {
    /// Left lower corner.
    pub min: [f32; 2],
    /// Right upper corner.
    pub max: [f32; 2],
}

impl Area {
    /// The point is inside the area grown by `margin`.
    pub fn contains(&self, p: [f32; 2], margin: f32) -> bool {
        (0..2).all(|k| p[k] >= self.min[k] - margin && p[k] < self.max[k] + margin)
    }
}

/// The level as events see it (a resource while a level is loaded).
#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct EventLevel {
    /// The level is an outpost level.
    pub outpost: bool,
    /// Its seed text.
    pub seed: String,
    /// Start position and start exit.
    pub start: [[f32; 2]; 2],
    /// End position and end exit.
    pub end: [[f32; 2]; 2],
    /// Positions of interest in the level's order.
    pub places: Vec<LevelPlace>,
    /// Ruins: their submarine and area.
    pub ruins: Vec<(Option<usize>, Area)>,
    /// Caves.
    pub caves: Vec<Area>,
    /// Wrecks; true = a Thalamus was put into it.
    pub wrecks: Vec<(usize, bool)>,
    /// The tunnels' waypoints: position and [`place`] flag of the tunnel.
    pub path_nodes: Vec<([f32; 2], u32)>,
}

/// Which places an event of a per-area set may use (§4.5 step 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AreaFilter {
    Ruin(usize),
    Cave(usize),
    Wreck(usize),
}

impl AreaFilter {
    pub fn accepts(self, p: &LevelPlace) -> bool {
        match self {
            Self::Ruin(i) => p.ruin == Some(i),
            Self::Cave(i) => p.cave == Some(i),
            Self::Wreck(s) => p.sub == Some(s),
        }
    }
}

/// A Thalamus lives in the submarine.
pub(crate) fn thalamus_lives(world: &World, sub: usize) -> bool {
    crate::sim::thalamus::alive_in(world, sub).unwrap_or_else(|| {
        // Before the round's Thalami wake up: as generated.
        world
            .get_resource::<EventLevel>()
            .is_some_and(|l| l.wrecks.contains(&(sub, true)))
    })
}

/// The wrecks without a living defence.
pub(crate) fn open_wrecks(world: &World) -> Vec<usize> {
    world
        .get_resource::<EventLevel>()
        .map(|l| {
            l.wrecks
                .iter()
                .map(|(s, _)| *s)
                .filter(|&s| !thalamus_lives(world, s))
                .collect()
        })
        .unwrap_or_default()
}

/// The point lies inside a level wall.
pub(crate) fn inside_wall(world: &World, p: [f32; 2]) -> bool {
    world
        .get_resource::<LevelState>()
        .and_then(|l| l.runtime.as_ref())
        .is_some_and(|r| r.inside_wall(p))
}

/// The level's floor at `x`.
pub(crate) fn bottom_at(world: &World, x: f32) -> f32 {
    world
        .get_resource::<LevelState>()
        .and_then(|l| l.runtime.as_ref())
        .map_or(f32::NEG_INFINITY, |r| r.bottom_at(x))
}

/// The entity whose place counts (§7.1): a submarine, or the controlled
/// character outside the player's submarines. A server asks for all players and
/// knows no controlled character: there it is always a submarine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Reference {
    pub sub: Option<usize>,
    pub position: [f32; 2],
}

pub(crate) fn is_type(world: &World, sub: usize, wanted: &str) -> bool {
    w::submarine_type(world, sub).is_some_and(|t| t.eq_ignore_ascii_case(wanted))
}

pub(crate) fn sub_position(world: &World, sub: usize) -> Option<[f32; 2]> {
    world
        .get_resource::<Physics>()?
        .0
        .submarine_world_position(sub)
}

/// The reference entity (§7.1). `remote`: also the submarine the player
/// looks at or steers from a distance.
pub(crate) fn reference(world: &World, remote: bool) -> Option<Reference> {
    let of = |sub: usize| {
        Some(Reference {
            sub: Some(sub),
            position: sub_position(world, sub)?,
        })
    };
    let mut best = super::actions::main_sub(world).and_then(of);
    let own_sub = |me| conduct::sub_of(world, me).filter(|&s| is_type(world, s, "player"));
    if let Some(me) = w::controlled(world)
        && own_sub(me).is_none()
    {
        return conduct::position(world, me)
            .map(|position| Reference {
                sub: None,
                position,
            })
            .or(best);
    }
    let mut candidates = Vec::new();
    for me in w::players(world) {
        candidates.push(own_sub(me));
        let Some(i) = world
            .get::<crate::sim::interaction::Interactor>(me)
            .filter(|_| remote)
        else {
            continue;
        };
        candidates.push(i.view_target.and_then(|t| {
            world
                .get::<crate::sim::SubIndex>(t)
                .map(|s| s.0)
                .or_else(|| conduct::sub_of(world, t))
        }));
        candidates.push(i.selected.and_then(|t| {
            world
                .get::<crate::sim::machines::steering::SteeringState>(t)?
                .controlled_sub
        }));
    }
    for r in candidates
        .into_iter()
        .flatten()
        .filter(|&s| is_type(world, s, "player"))
        .filter_map(of)
    {
        if best.is_none_or(|b| r.position[0] > b.position[0]) {
            best = Some(r);
        }
    }
    best
}

/// The distance travelled, 0…1 (§7.1 "Distance travelled"); `total` = the
/// length of the whole path.
pub(crate) fn distance_travelled(world: &mut World, total: Option<f32>) -> f32 {
    let Some((start, end)) = world
        .get_resource::<EventLevel>()
        .map(|l| (l.start[0], l.end[0]))
    else {
        return 0.0;
    };
    let Some(at) = reference(world, false).map(|r| r.position) else {
        return 0.0;
    };
    let left = crate::sim::machines::autopilot::path_length(world, at, end);
    match (left, total) {
        (Some(left), Some(total)) => {
            let share = 1.0 - left / total;
            if share.is_nan() {
                0.0
            } else {
                share.clamp(0.0, 1.0)
            }
        }
        _ => {
            let share = (at[0] - start[0]) / (end[0] - start[0]);
            if share.is_nan() {
                0.0
            } else {
                share.clamp(0.0, 1.0)
            }
        }
    }
}

/// The length of the way through the level (§4.1 step 2).
pub(crate) fn whole_path(world: &mut World) -> Option<f32> {
    let (start, end) = world
        .get_resource::<EventLevel>()
        .map(|l| (l.start[0], l.end[0]))?;
    crate::sim::machines::autopilot::path_length(world, start, end)
}

fn segment_distance(p: [f32; 2], [a, b]: [[f32; 2]; 2]) -> f64 {
    // Whole pixels, as the original compares them.
    let t = |v: [f32; 2]| [f64::from(v[0].trunc()), f64::from(v[1].trunc())];
    let (p, a, b) = (t(p), t(a), t(b));
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len = ab[0] * ab[0] + ab[1] * ab[1];
    let k = if len > 0.0 {
        (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - ab[0] * k).hypot(p[1] - a[1] - ab[1] * k)
}

/// The reference entity has left both ends of the level (§5.5 step 1).
pub(crate) fn left_the_ends(world: &World) -> bool {
    let (Some(level), Some(at)) = (world.get_resource::<EventLevel>(), reference(world, false))
    else {
        return false;
    };
    [level.start, level.end]
        .into_iter()
        .all(|s| segment_distance(at.position, s) * 0.01 >= FROM_ENDS)
}

/// The crew is away from the submarine (§7.2): the controlled character, on a
/// server more than half of the players who can do something.
pub(crate) fn crew_away(world: &World) -> bool {
    if let Some(me) = w::controlled(world) {
        return is_away(world, me);
    }
    let able: Vec<_> = w::players(world)
        .into_iter()
        .filter(|&c| !w::dead(world, c) && !w::incapacitated(world, c))
        .collect();
    let away = able.iter().filter(|&&c| is_away(world, c)).count();
    away * 2 > able.len()
}

fn is_away(world: &World, me: bevy_ecs::prelude::Entity) -> bool {
    if let Some(sub) = conduct::sub_of(world, me) {
        let is = |t: &str| is_type(world, sub, t);
        if is("wreck") || is("beaconstation") || is("ruin") {
            return true;
        }
        if is("player") || is("outpost") || is("outpostmodule") {
            return false;
        }
    }
    let Some(at) = conduct::position(world, me) else {
        return false;
    };
    if let Some(l) = world.get_resource::<EventLevel>()
        && l.ruins
            .iter()
            .map(|(_, a)| a)
            .chain(&l.caves)
            .any(|a| a.contains(at, AWAY))
    {
        return true;
    }
    let Some(physics) = world.get_resource::<Physics>() else {
        return false;
    };
    (0..w::submarine_count(world))
        .filter(|&s| is_type(world, s, "wreck") || is_type(world, s, "beaconstation"))
        .any(|s| {
            let (Some(o), Some(b)) = (
                physics.0.submarine_world_position(s),
                physics.0.submarine_borders(s),
            ) else {
                return false;
            };
            Area {
                min: [o[0] + b.x as f32, o[1] + (b.y - b.h) as f32],
                max: [o[0] + (b.x + b.w) as f32, o[1] + b.y as f32],
            }
            .contains(at, AWAY)
        })
}

/// Nothing solid between two world points of the open level (submarines do
/// not count).
pub(crate) fn sight_in_level(world: &World, a: [f32; 2], b: [f32; 2]) -> bool {
    let s = |p: [f32; 2]| Vec2::new(p[0] * DISPLAY_TO_SIM, p[1] * DISPLAY_TO_SIM);
    crate::sim::ai::rays::visibility(world, s(a), s(b), false).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_grow_by_a_margin() {
        let a = Area {
            min: [0.0, 0.0],
            max: [100.0, 50.0],
        };
        assert!(a.contains([99.0, 49.0], 0.0) && !a.contains([100.0, 10.0], 0.0));
        assert!(a.contains([1099.0, -1000.0], 1000.0));
        assert!(!a.contains([50.0, 1050.0], 1000.0));
    }

    #[test]
    fn distance_to_the_way_out() {
        let s = [[0.0, 0.0], [0.0, 1000.0]];
        assert_eq!(segment_distance([300.9, 500.0], s), 300.0);
        assert_eq!(segment_distance([0.0, 1400.0], s), 400.0);
        assert_eq!(segment_distance([3.0, 4.0], [[0.0; 2]; 2]), 5.0);
    }
}
