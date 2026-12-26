// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The level as mods see it: its rock, tunnels, caves and places, as plain data. Nothing of the simulation
//! reads it; it is put together only when a mod asks. Rules: `docs/specs/plugins.md` §7.1.

use bevy_ecs::prelude::World;

use super::components::Physics;
use super::level::LevelState;

/// A piece of rock.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapCell {
    /// How far it has moved from where its corners were written (display units).
    pub translation: [f32; 2],
    /// Its sides: from, to, and whether water is on the other side.
    pub sides: Vec<([f32; 2], [f32; 2], bool)>,
}

/// A tunnel through the rock.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapTunnel {
    /// 0: the main path, 1: a side path, 2: one of a cave.
    pub kind: u8,
    /// Its bends.
    pub nodes: Vec<[f32; 2]>,
    /// How wide it is at least.
    pub min_width: f32,
    /// The tunnel it leaves.
    pub parent: Option<usize>,
}

/// A cave.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapCave {
    /// Left, bottom, width, height.
    pub area: [f32; 4],
    /// Its entrance and its end.
    pub ends: [[f32; 2]; 2],
    /// It lies in the abyss.
    pub in_abyss: bool,
    /// Its tunnels, by their numbers.
    pub tunnels: Vec<usize>,
}

/// A place where something may be.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MapPlace {
    /// Where.
    pub position: [f32; 2],
    /// The bit of its kind, as content writes them (main path 1, side path 2, cave 4, …).
    pub kind: u32,
    /// Nothing has used it yet.
    pub valid: bool,
    /// The submarine it is in, by its number.
    pub submarine: Option<usize>,
    /// The cave it is in.
    pub cave: Option<usize>,
}

/// Something that grows or lies in the level.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapObject {
    /// Its prefab, by its place in the list.
    pub prefab: usize,
    /// Where it is, and how far behind.
    pub position: [f32; 3],
    /// How it is turned.
    pub rotation: f32,
    /// How large it is drawn.
    pub scale: f32,
}

/// Rock apart from the level's cells: floating ice, spires, the sea floor.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapWall {
    /// Where its body is (display units), and how it is turned.
    pub position: [f32; 2],
    /// Its angle.
    pub rotation: f32,
    /// Its pieces.
    pub cells: Vec<MapCell>,
    /// It is the floor of the sea.
    pub sea_floor: bool,
}

/// All that stays as it is for the whole round.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelMap {
    /// The text the level was made from.
    pub seed: String,
    /// 0…100.
    pub difficulty: f32,
    /// Width and height.
    pub size: [f32; 2],
    /// Where the way begins and ends.
    pub ends: [[f32; 2]; 2],
    /// Where the level is left, at its beginning and at its end.
    pub exits: [[f32; 2]; 2],
    /// Left, bottom, width, height of the abyss.
    pub abyss: [f32; 4],
    /// The rock.
    pub cells: Vec<MapCell>,
    /// Tunnels.
    pub tunnels: Vec<MapTunnel>,
    /// Caves.
    pub caves: Vec<MapCave>,
    /// Places.
    pub places: Vec<MapPlace>,
    /// Things of the level.
    pub objects: Vec<MapObject>,
}

/// The map of the level that is loaded.
#[must_use]
pub fn map(world: &World) -> Option<LevelMap> {
    world.get_resource::<LevelState>()?.runtime.as_ref()?.map()
}

/// Its walls where they are now.
#[must_use]
pub fn walls(world: &World) -> Vec<MapWall> {
    let level = world.get_resource::<LevelState>();
    let walls = level.and_then(|l| {
        let scene = &world.get_resource::<Physics>()?.0;
        Some(l.runtime.as_ref()?.map_walls(scene, &l.bodies))
    });
    walls.unwrap_or_default()
}

/// Whether a place (display units) lies in rock.
#[must_use]
pub fn in_rock(world: &World, at: [f32; 2]) -> bool {
    { world.get_resource::<LevelState>() }
        .and_then(|l| l.runtime.as_ref())
        .is_some_and(|r| r.inside_wall(at))
}
