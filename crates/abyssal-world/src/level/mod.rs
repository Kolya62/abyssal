// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level generation by seed.
//!
//! Rules: `docs/specs/level-generation.md`. Implemented so far: level data
//! and parameters (§2), and the pipeline from the start reset through the
//! geometry stages 1–13 of the stage table (§3.2): positions, tunnels,
//! distance field, sea floor, abyss area, caves, Voronoi sites, graph and
//! cells, abyss islands and positions, carving with waypoints and islands,
//! border cells and holes, ruin slots, mirroring, the grid, cave passages
//! and destructible cave walls (§4–§16). [`generate_geometry`] stops after
//! the `VoronoiGen3` check value; the stages from the ruins on (§17–§23:
//! ruins, floating ice, wall rounding, bodies and meshes, ice spires,
//! outposts, barriers, wrecks, level objects, resources) take the returned
//! [`Level`] and the same [`LevelRng`] and continue from there.

pub mod bodies;
pub mod data;
pub mod debug;
pub mod graph;
pub mod math;
pub mod params;
pub mod rng;

mod abyss;
mod carve;
mod caves;
mod finish_cells;
mod generate;
mod ice;
pub mod mesh;
pub mod objects;
mod outposts;
mod queries;
pub mod rays;
pub mod resources;
pub mod round;
mod ruins;
pub mod runtime;
mod sites;
pub mod sonar;
mod sub_on_path;
mod thalamus;
mod tunnels;
pub mod walls;
mod wrecks;
#[cfg(test)]
mod wrecks_tests;

#[cfg(test)]
mod resources_tests;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use abyssal_sim::level_bodies::LevelBodySpec;

pub use bodies::{BodyId, WallBatch};
pub use mesh::{WallMesh, WallVertex};

pub use data::LevelData;
pub use generate::{GenerationInput, LevelGenError, generate_geometry};
pub use graph::{Cell, CellId, CellType, Edge, EdgeId, Geometry, Grid, Site, SiteId};
pub use math::{DVec2, IPoint, Rect, Vec2};
pub use params::{Biome, CaveGenerationParams, LevelGenContent, LevelGenerationParams, LevelType};
pub use resources::{ClusterLocation, LevelItem, MissionResources, PathPoint, ResourceCluster};
pub use rng::{CheckStage, CheckValues, LevelRng};
pub use round::{
    BuiltLevel, LevelLocation, MainSubPlacement, Rival, RoundContent, RoundRequest, build_level,
    flip_group,
};
pub use thalamus::Thalamus;
pub use wrecks::{BeaconRequest, WreckRequest};

/// Largest submarine width that widens the main path (§4.1).
pub const MAX_SUB_WIDTH: i32 = 16_000;
/// Distance from the start/end position to the exit (§25).
pub const EXIT_DISTANCE: i32 = 6000;
/// Width of cave tunnels (§8.2).
pub const CAVE_TUNNEL_WIDTH: i32 = 150;

/// Index of a tunnel in [`Level::tunnels`].
pub type TunnelId = usize;
/// Index of a cave in [`Level::caves`].
pub type CaveId = usize;
/// Index of a waypoint in [`Level::waypoints`] (creation order).
pub type WaypointId = usize;

/// Tunnel type (§5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelType {
    /// The main path from start to end.
    MainPath,
    /// A side path (also the start path, end path, end hole and abyss
    /// tunnel).
    SidePath,
    /// A cave tunnel.
    Cave,
}

/// A tunnel (§5).
#[derive(Debug, Clone, PartialEq)]
pub struct Tunnel {
    /// Type.
    pub tunnel_type: TunnelType,
    /// Nodes in order.
    pub nodes: Vec<IPoint>,
    /// Minimum width.
    pub min_width: i32,
    /// Parent tunnel.
    pub parent: Option<TunnelId>,
    /// Cells (carving, §12; with repeats, then the enlarged cells).
    pub cells: Vec<CellId>,
    /// The cell waypoints (§12.3).
    pub waypoints: Vec<WaypointId>,
}

/// The special side tunnels of §5.2.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpecialTunnels {
    /// Start path.
    pub start_path: Option<TunnelId>,
    /// End path.
    pub end_path: Option<TunnelId>,
    /// End hole.
    pub end_hole: Option<TunnelId>,
    /// Abyss tunnel.
    pub abyss: Option<TunnelId>,
}

impl SpecialTunnels {
    /// True for any of the four.
    pub fn contains(&self, t: TunnelId) -> bool {
        [self.start_path, self.end_path, self.end_hole, self.abyss].contains(&Some(t))
    }
}

/// A cave (§8.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Cave {
    /// Parameters.
    pub params: Arc<CaveGenerationParams>,
    /// Area.
    pub area: Rect,
    /// Entrance.
    pub start: IPoint,
    /// Exit.
    pub end: IPoint,
    /// An abyss island cave.
    pub is_abyss: bool,
    /// The cave's tunnels (main tunnel first, then branches).
    pub tunnels: Vec<TunnelId>,
}

/// Position-of-interest types (§25).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionType {
    /// Main path.
    MainPath,
    /// Side path.
    SidePath,
    /// Cave.
    Cave,
    /// Ruin.
    Ruin,
    /// Wreck.
    Wreck,
    /// Beacon station.
    BeaconStation,
    /// Abyss.
    Abyss,
    /// Abyss cave.
    AbyssCave,
    /// Outpost.
    Outpost,
}

/// A position of interest (§25).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PositionOfInterest {
    /// Position.
    pub position: IPoint,
    /// Type.
    pub position_type: PositionType,
    /// Linked cave.
    pub cave: Option<CaveId>,
    /// Linked ruin (index into the ruin list).
    pub ruin: Option<usize>,
    /// The wreck, beacon station or outpost it is in (index into the
    /// round's `World::submarines`).
    pub submarine: Option<usize>,
    /// Still usable.
    pub is_valid: bool,
}

/// Waypoint spawn types created by generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnType {
    /// A path node.
    Path,
    /// An enemy spawn point.
    Enemy,
}

/// A level waypoint (no submarine; `ai-pathfinding.md` §2.7). Becomes an
/// entity when the level is installed; ids follow creation order (§26).
#[derive(Debug, Clone, PartialEq)]
pub struct Waypoint {
    /// Rectangle with `y` the **top** (map entity form).
    pub rect: Rect,
    /// Spawn type.
    pub spawn_type: SpawnType,
    /// Tunnel.
    pub tunnel: Option<TunnelId>,
    /// Cave.
    pub cave: Option<CaveId>,
    /// Ruin.
    pub ruin: Option<usize>,
    /// Links (symmetric, no duplicates).
    pub links: Vec<WaypointId>,
    /// Entity id (assigned in creation order, `level-generation.md` §26).
    pub entity_id: Option<abyssal_sim::EntityId>,
    /// Removed during generation (its id was freed, ruin ring §2.3).
    pub removed: bool,
    /// The submarine the waypoint was assigned to (outpost rings,
    /// `outpost-generation.md` §16.6 step 5); its position stays in world
    /// coordinates here.
    pub submarine: Option<usize>,
}

impl Waypoint {
    /// The centre of the rectangle (`x + w/2`, `y − h/2`).
    pub fn position(&self) -> Vec2 {
        Vec2::new(
            self.rect.x as f32 + self.rect.w as f32 / 2.0,
            self.rect.y as f32 - self.rect.h as f32 / 2.0,
        )
    }
}

/// A generated alien ruin (`level-ruins-wrecks.md` §2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Ruin {
    /// Its slot (§14).
    pub slot: IPoint,
    /// The ruin submarine (index into the round's `World::submarines`).
    pub submarine: Option<usize>,
    /// Area (world, Y up, `y` = lower edge).
    pub area: Rect,
    /// The passage cells to the closest tunnel (§2.1 step 13).
    pub path_cells: Vec<CellId>,
    /// The ruin parameter set identifier.
    pub params: String,
    /// The location type the ruin was generated for.
    pub location_type: Option<String>,
}

/// A wreck in the level (`level-ruins-wrecks.md` §4).
#[derive(Debug, Clone, PartialEq)]
pub struct Wreck {
    /// The wreck submarine (index into the round's `World::submarines`).
    pub submarine: usize,
    /// Its file (name without extension).
    pub file: String,
    /// The Thalamus that lives in it.
    pub thalamus: Option<Thalamus>,
}

/// The level's beacon station (`level-ruins-wrecks.md` §7).
#[derive(Debug, Clone, PartialEq)]
pub struct Beacon {
    /// The station submarine.
    pub submarine: usize,
    /// Its file (name without extension).
    pub file: String,
    /// Its walls may be damaged.
    pub allow_damaged_walls: bool,
    /// Its devices may be damaged.
    pub allow_damaged_devices: bool,
    /// Its wires may be disconnected.
    pub allow_disconnected_wires: bool,
}

/// What stages 20 and 22 put into the level.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelContents {
    /// Wrecks in placement order (stage 20).
    pub wrecks: Vec<Wreck>,
    /// Wrecks that found no place.
    pub wrecks_without_place: usize,
    /// The beacon station (stage 20).
    pub beacon: Option<Beacon>,
    /// A beacon station was wanted and found no place: the level data has
    /// none any more (`level-ruins-wrecks.md` §7.1 step 7).
    pub beacon_failed: bool,
    /// Items outside every submarine in creation order (stage 22,
    /// `level-resources.md`).
    pub items: Vec<LevelItem>,
    /// Resource points along the tunnels (`level-resources.md` §5.4).
    pub path_points: Vec<PathPoint>,
    /// Resource clusters of the abyss (`level-resources.md` §5.3).
    pub abyss_resources: Vec<ResourceCluster>,
}

/// An abyss island (§11.1).
#[derive(Debug, Clone, PartialEq)]
pub struct AbyssIsland {
    /// Rectangle.
    pub area: Rect,
    /// Cells.
    pub cells: Vec<CellId>,
}

/// The sea floor (§6).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SeaFloor {
    /// Floor points left to right (mirrored and reversed in mirrored
    /// levels).
    pub points: Vec<IPoint>,
    /// `BottomPos`.
    pub bottom_pos: i32,
    /// `SeaFloorTopPos`.
    pub top_pos: i32,
}

/// The abyss area (§7).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Abyss {
    /// Area.
    pub area: Rect,
    /// Upper edge.
    pub start: i32,
    /// Lower edge.
    pub end: i32,
}

/// How a wall body is set up (the body itself is made by the body stage,
/// §18.3, from the wall's cells).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallBody {
    /// Position in sim units.
    pub position: Vec2,
    /// Static (else dynamic).
    pub is_static: bool,
    /// Fixed rotation.
    pub fixed_rotation: bool,
    /// Linear damping.
    pub linear_damping: f32,
    /// Gravity ignored.
    pub ignore_gravity: bool,
    /// Mass multiplier applied after the fixtures are made.
    pub mass_scale: f32,
}

/// Destructible wall state (§24.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Destructible {
    /// Maximum health.
    pub max_health: f32,
    /// Damage taken.
    pub damage: f32,
    /// Destroyed.
    pub destroyed: bool,
}

/// What an extra wall is (§25 list order: cave walls, floating ice,
/// spires, the sea floor wall).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtraWallKind {
    /// A destructible cave wall (§16).
    CaveWall,
    /// A floating ice chunk (§17).
    FloatingIce,
    /// An ice spire (§20).
    IceSpire,
    /// The sea floor wall (§22).
    SeaFloor,
}

/// An extra wall (§24.1): its index in [`Level::extra_walls`] is its
/// network id.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtraWall {
    /// Kind.
    pub kind: ExtraWallKind,
    /// Cells (in cell-local coordinates with the wall position as their
    /// translation, except the sea floor wall's world-space cells).
    pub cells: Vec<CellId>,
    /// Vertices relative to the body position (gift-wrapped).
    pub vertices: Vec<Vec2>,
    /// Body setup.
    pub body: WallBody,
    /// Destructible state.
    pub destructible: Option<Destructible>,
    /// Move amount (moving walls).
    pub move_amount: Vec2,
    /// Move speed.
    pub move_speed: f32,
    /// Damage on touch (§24.1; marks the cells damaging).
    pub damage_on_touch: f32,
    /// Its body in [`Level::bodies`].
    pub body_id: Option<BodyId>,
    /// Render triangles (cell-local display units, §18.3).
    pub triangles: Vec<[Vec2; 3]>,
    /// Render mesh relative to the body ([client], §19.3).
    pub mesh: Option<WallMesh>,
}

/// A level as far as generation has gone.
#[derive(Debug, Clone)]
pub struct Level {
    /// Seed text.
    pub seed: String,
    /// Parameters.
    pub params: Arc<LevelGenerationParams>,
    /// Biome identifier.
    pub biome: String,
    /// Difficulty.
    pub difficulty: f32,
    /// Level type.
    pub level_type: LevelType,
    /// W.
    pub width: i32,
    /// H.
    pub height: i32,
    /// Mirrored.
    pub mirrored: bool,
    /// The main area (0, 0, W, H).
    pub borders: Rect,
    /// The path area (§4.2).
    pub path_borders: Rect,
    /// `minMainPathWidth` (§4.1).
    pub min_main_path_width: i32,
    /// `minWidth` (§4.1): width of the special tunnels.
    pub min_width: i32,
    /// Start position.
    pub start: IPoint,
    /// End position.
    pub end: IPoint,
    /// Start exit.
    pub start_exit: IPoint,
    /// End exit.
    pub end_exit: IPoint,
    /// Tunnels in creation order (the main path is tunnel 0).
    pub tunnels: Vec<Tunnel>,
    /// The special tunnels.
    pub special: SpecialTunnels,
    /// Caves in creation order (abyss caves last).
    pub caves: Vec<Cave>,
    /// Positions of interest.
    pub positions_of_interest: Vec<PositionOfInterest>,
    /// Distance field samples (§5.5).
    pub distance_field: Vec<(IPoint, f64)>,
    /// Sea floor.
    pub sea_floor: SeaFloor,
    /// Abyss.
    pub abyss: Abyss,
    /// The main Voronoi sites (§9).
    pub voronoi_sites: Vec<DVec2>,
    /// Sites, cells and edges.
    pub geometry: Geometry,
    /// The cell list of §10.2 (creation order).
    pub cells: Vec<CellId>,
    /// The main grid.
    pub grid: Grid,
    /// Abyss islands.
    pub abyss_islands: Vec<AbyssIsland>,
    /// Path cells.
    pub path_cells: Vec<CellId>,
    /// Solid cells.
    pub solid_cells: Vec<CellId>,
    /// Waypoints in creation order (removed ones stay, flagged).
    pub waypoints: Vec<Waypoint>,
    /// Obstructed waypoint connections (§21.5; both directions).
    pub obstructed: Vec<(WaypointId, WaypointId)>,
    /// Links from level waypoints to submarine waypoints (entrances,
    /// `level-ruins-wrecks.md` §2.4 step 3): (level waypoint, the sub
    /// waypoint's entity id, its world position).
    pub external_links: Vec<(WaypointId, abyssal_sim::EntityId, Vec2)>,
    /// Ruin slots (§14).
    pub ruin_positions: Vec<IPoint>,
    /// Generated ruins (stage 14, `level-ruins-wrecks.md` §2).
    pub ruins: Vec<Ruin>,
    /// Entity id of the level (§26 item 1).
    pub entity_id: Option<abyssal_sim::EntityId>,
    /// Entity id of the level object manager (§26 item 2).
    pub object_manager_id: Option<abyssal_sim::EntityId>,
    /// Problems reported during generation (the original logs them).
    pub warnings: Vec<String>,
    /// Extra walls (§25 order).
    pub extra_walls: Vec<ExtraWall>,
    /// The sea floor wall's index in `extra_walls` (§22).
    pub sea_floor_wall: Option<usize>,
    /// Physics bodies in creation order (§18.3, §22; the extra walls'
    /// bodies are created with the walls).
    pub bodies: Vec<LevelBodySpec>,
    /// The wall body batches (§18.3).
    pub batches: Vec<WallBatch>,
    /// Render meshes of the batches ([client], §19.1; same order).
    pub meshes: Vec<WallMesh>,
    /// The top barrier body (§22).
    pub top_barrier: Option<BodyId>,
    /// The bottom barrier body (§22).
    pub bottom_barrier: Option<BodyId>,
    /// Level objects (stage 21, `level-objects.md` §4; not entities).
    pub objects: Vec<objects::LevelObject>,
    /// What there is to find: wrecks, the beacon station, resources (stages
    /// 20 and 22).
    pub contents: LevelContents,
    /// Equality check values.
    pub checks: CheckValues,
    /// Whether the start / end side has an outpost (§4.4, unmirrored
    /// sides).
    pub has_start_outpost: bool,
    /// See `has_start_outpost`.
    pub has_end_outpost: bool,
    /// Submarines generation loaded (ruins, outposts), each with the number
    /// of level bodies that existed when it was loaded: its bodies are
    /// created after those level bodies and before the next one (§26,
    /// `physics.md` §3.6 contact order). Submarines not listed were loaded
    /// before the level.
    pub submarine_body_slots: Vec<(usize, usize)>,
}

impl Level {
    /// The main path.
    pub fn main_path(&self) -> &Tunnel {
        &self.tunnels[0]
    }

    /// The start side has an outpost, as generation asks it (§4.4: swapped
    /// in mirrored levels).
    pub fn start_side_outpost(&self) -> bool {
        if self.mirrored {
            self.has_end_outpost
        } else {
            self.has_start_outpost
        }
    }

    /// Real-world depth of `y` in metres (§25): the parameter set's
    /// `Height` (not the rounded H) and the initial depth in a campaign
    /// (`None` outside campaigns = 80 000).
    pub fn real_world_depth(&self, y: f32, campaign_initial_depth: Option<i32>) -> f32 {
        let initial = campaign_initial_depth.unwrap_or(80_000) as f32;
        (-(y - self.params.height as f32) + initial) * 0.01
    }

    /// The end side has an outpost, as generation asks it.
    pub fn end_side_outpost(&self) -> bool {
        if self.mirrored {
            self.has_start_outpost
        } else {
            self.has_end_outpost
        }
    }

    /// Adds a waypoint and returns its id.
    pub fn add_waypoint(&mut self, wp: Waypoint) -> WaypointId {
        self.waypoints.push(wp);
        self.waypoints.len() - 1
    }

    /// Links two waypoints both ways, without duplicates.
    pub fn link(&mut self, a: WaypointId, b: WaypointId) {
        if a == b {
            return;
        }
        if !self.waypoints[a].links.contains(&b) {
            self.waypoints[a].links.push(b);
        }
        if !self.waypoints[b].links.contains(&a) {
            self.waypoints[b].links.push(a);
        }
    }
}

/// Whether the start / end side has an outpost (§4.4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutpostQuery {
    /// A start outpost was preselected (§3.1).
    pub preselected_start: bool,
    /// An end outpost was preselected.
    pub preselected_end: bool,
    /// The game mode allows a start outpost on connection levels (client:
    /// campaign, tutorial, test mode, level editor; server: campaign).
    pub mode_start_outpost_compatible: bool,
    /// The start location's type has an outpost (`None` = no location).
    pub start_location_has_outpost: Option<bool>,
    /// The end location's type has an outpost (`None` = no location).
    pub end_location_has_outpost: Option<bool>,
}

impl OutpostQuery {
    /// Has a start outpost (§4.4).
    pub fn has_start_outpost(&self, level_type: LevelType) -> bool {
        if self.preselected_start {
            return true;
        }
        if level_type == LevelType::LocationConnection && !self.mode_start_outpost_compatible {
            return false;
        }
        self.start_location_has_outpost != Some(false)
    }

    /// Has an end outpost (§4.4).
    pub fn has_end_outpost(&self, level_type: LevelType) -> bool {
        if self.preselected_end {
            return true;
        }
        if level_type == LevelType::Outpost {
            return false;
        }
        self.end_location_has_outpost != Some(false)
    }
}
