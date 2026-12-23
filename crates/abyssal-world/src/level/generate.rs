// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The generation entry point and the start state (stage 1).
//!
//! Rules: `docs/specs/level-generation.md` §3 (pipeline, stage order,
//! reseeds, check values) and §4 (main path width, path area, positions).

use std::sync::Arc;

use abyssal_core::voronoi::VoronoiError;

use super::data::LevelData;
use super::graph::{Geometry, Grid};
use super::math::{IPoint, Rect, lerp};
use super::params::{CaveGenerationParams, LevelType};
use super::rng::{CheckStage, CheckValues, LevelRng};
use super::{Abyss, Level, MAX_SUB_WIDTH, SeaFloor, SpecialTunnels};

/// What generation needs besides the level data.
#[derive(Debug, Clone)]
pub struct GenerationInput<'a> {
    /// The level data.
    pub data: &'a LevelData,
    /// All cave parameter sets (any order; the pick sorts them).
    pub caves: &'a [Arc<CaveGenerationParams>],
    /// Mirror the level (ignored for outpost levels, §3.1).
    pub mirror: bool,
    /// Docked borders of the main submarine (§4.1), if one is loaded.
    pub main_sub_borders: Option<Rect>,
    /// The start side has an outpost (§4.4, unmirrored).
    pub has_start_outpost: bool,
    /// The end side has an outpost (§4.4, unmirrored).
    pub has_end_outpost: bool,
    /// A current mission requires a cave (§8.1).
    pub mission_requires_cave: bool,
    /// A current mission requires a ruin (§14).
    pub mission_requires_ruin: bool,
    /// A client build (the game, single player): the client batch form,
    /// render meshes and the client-only rules of §18.3, §19 and §20; a
    /// dedicated server uses the server form.
    pub client: bool,
}

/// Why generation failed (the original throws or refuses).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LevelGenError {
    /// The level size is not positive.
    #[error("level size {0}×{1} is not positive")]
    BadSize(i32, i32),
    /// The path area is empty (§4.2).
    #[error("the path area {0:?} is empty")]
    BadPathArea(Rect),
    /// The seed hash cannot seed the generator.
    #[error("the level seed hash cannot seed the generator")]
    Seed,
    /// The Voronoi solver failed.
    #[error("Voronoi graph: {0}")]
    Voronoi(#[from] VoronoiError),
    /// No cave parameters could be picked.
    #[error("no cave generation parameters")]
    NoCaveParams,
    /// The build was cancelled (round flow).
    #[error("level generation was cancelled")]
    Cancelled,
    /// The data is inconsistent in a way the original would crash on.
    #[error("level generation failed: {0}")]
    Invalid(&'static str),
}

/// The generator state shared by the stage modules.
pub(super) struct Gen<'g, 'r> {
    pub input: &'g GenerationInput<'g>,
    pub rng: &'g mut LevelRng<'r>,
    pub level: Level,
}

/// Runs stages 1–13 (§3.2): from the start reset to the `VoronoiGen3`
/// check value. `rng` must wrap the session's synced streams; it is left
/// where the next stage (the ruins) continues.
pub fn generate_geometry(
    input: &GenerationInput<'_>,
    rng: &mut LevelRng<'_>,
) -> Result<Level, LevelGenError> {
    let level = new_level(input)?;
    rng.set_seed(&input.data.seed);
    let mut g = Gen { input, rng, level };
    // Stage 1.
    g.reset()?;
    g.check(CheckStage::GenStart);
    g.start_state()?;
    // Stage 2.
    g.check(CheckStage::TunnelGen1);
    g.tunnels()?;
    g.rebuild_distance_field(None);
    // Stage 3.
    g.sea_floor_positions()?;
    g.check(CheckStage::TunnelGen2);
    // Stage 4.
    g.abyss_area();
    g.check(CheckStage::AbyssGen);
    // Stage 5.
    g.caves()?;
    g.check(CheckStage::CaveGen);
    // Stage 6.
    g.voronoi_sites()?;
    g.check(CheckStage::VoronoiGen);
    // Stage 7.
    g.main_graph()?;
    // Stages 8–9.
    g.abyss_islands()?;
    g.abyss_positions();
    // Stage 10.
    g.carve()?;
    g.check(CheckStage::VoronoiGen2);
    // Stage 11.
    g.remove_cells();
    // Stage 12.
    g.ruin_slots()?;
    // Stage 13.
    g.final_cells();
    g.cave_connections();
    g.check(CheckStage::VoronoiGen3);
    Ok(g.level)
}

impl Gen<'_, '_> {
    /// `Reset`.
    pub fn reset(&mut self) -> Result<(), LevelGenError> {
        self.rng.reset().map_err(|_| LevelGenError::Seed)
    }

    /// `Check(stage)`.
    pub fn check(&mut self, stage: CheckStage) {
        // The times of the log lines tell how long each stage took.
        tracing::debug!(target: "abyssal::level_times", "{stage:?} done");
        self.rng.check(&mut self.level.checks, stage);
    }

    /// §4.1–§4.3.
    pub(super) fn start_state(&mut self) -> Result<(), LevelGenError> {
        let p = Arc::clone(&self.level.params);
        let (w_level, h_level) = (self.level.width, self.level.height);
        // §4.1
        let mut main_width = p.min_tunnel_radius.min(MAX_SUB_WIDTH);
        let mut min_width = 500;
        if let Some(b) = self.input.main_sub_borders {
            let inflated = b.inflate((b.w as f32 * 0.15) as i32, (b.h as f32 * 0.15) as i32);
            min_width = inflated.w.max(inflated.h);
            main_width = main_width.max(min_width).min(MAX_SUB_WIDTH);
        }
        main_width = main_width.min(w_level / 5);
        self.level.min_main_path_width = main_width;
        self.level.min_width = min_width;
        // §4.2
        let w = main_width;
        let path = self.level.borders.inflate(
            -((2 * w).min(MAX_SUB_WIDTH).min(w_level / 5)),
            -((2 * w).min(h_level / 5)),
        );
        if path.w <= 0 || path.h <= 0 {
            return Err(LevelGenError::BadPathArea(path));
        }
        self.level.path_borders = path;
        // §4.3
        let top_y = h_level as f32 - (w as f32).max(9000.0);
        let low_y = w as f32;
        let pos = |v: super::math::Vec2| {
            IPoint::new(
                lerp(w as f32, (w_level - w) as f32, v.x) as i32,
                lerp(top_y, low_y, v.y) as i32,
            )
        };
        self.level.start = pos(p.start_position);
        self.level.end = pos(p.end_position);
        self.level.start_exit = IPoint::new(self.level.start.x, h_level);
        self.level.end_exit = IPoint::new(self.level.end.x, h_level);
        Ok(())
    }
}

/// The empty level record of a generation run (sizes checked, the two
/// directly set check values filled in).
pub(super) fn new_level(input: &GenerationInput<'_>) -> Result<Level, LevelGenError> {
    let data = input.data;
    let (w, h) = data.size;
    if w <= 0 || h <= 0 {
        return Err(LevelGenError::BadSize(w, h));
    }
    let mirrored = input.mirror && data.level_type != LevelType::Outpost;
    let mut checks = CheckValues::default();
    checks.set(CheckStage::LevelGenParams, data.params.check_value());
    checks.set(CheckStage::Size, w ^ h.wrapping_shl(16));
    Ok(Level {
        seed: data.seed.clone(),
        params: Arc::clone(&data.params),
        biome: data.biome.identifier.clone(),
        difficulty: data.difficulty,
        level_type: data.level_type,
        width: w,
        height: h,
        mirrored,
        borders: Rect::new(0, 0, w, h),
        path_borders: Rect::default(),
        min_main_path_width: 0,
        min_width: 0,
        start: IPoint::default(),
        end: IPoint::default(),
        start_exit: IPoint::default(),
        end_exit: IPoint::default(),
        tunnels: Vec::new(),
        special: SpecialTunnels::default(),
        caves: Vec::new(),
        positions_of_interest: Vec::new(),
        distance_field: Vec::new(),
        sea_floor: SeaFloor::default(),
        abyss: Abyss::default(),
        voronoi_sites: Vec::new(),
        geometry: Geometry::default(),
        cells: Vec::new(),
        grid: Grid::default(),
        abyss_islands: Vec::new(),
        path_cells: Vec::new(),
        solid_cells: Vec::new(),
        waypoints: Vec::new(),
        obstructed: Vec::new(),
        external_links: Vec::new(),
        ruin_positions: Vec::new(),
        ruins: Vec::new(),
        entity_id: None,
        object_manager_id: None,
        warnings: Vec::new(),
        extra_walls: Vec::new(),
        sea_floor_wall: None,
        bodies: Vec::new(),
        batches: Vec::new(),
        meshes: Vec::new(),
        top_barrier: None,
        submarine_body_slots: Vec::new(),
        bottom_barrier: None,
        objects: Vec::new(),
        contents: super::LevelContents::default(),
        checks,
        has_start_outpost: input.has_start_outpost,
        has_end_outpost: input.has_end_outpost,
    })
}
