// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The physics world level generation casts its rays in (stages 16–20):
//! the submarines loaded so far (main sub in hidden space, ruins, outposts,
//! wrecks at their level positions) and the level bodies, with the game's
//! `PickBody` ray rules.
//!
//! Rules: `docs/specs/level-generation.md` §21.2, §21.5 (rays during
//! generation), `docs/specs/repair-tool.md` §5.1 (`PickBody`),
//! `docs/specs/outpost-generation.md` §16.5 (the spawn search's level).

use abyssal_content::prefabs::MapPrefabs;
use abyssal_physics::{BodyHandle, Vec2 as PVec2};
use abyssal_sim::level_bodies::{BOTTOM_BARRIER, LEVEL_CELL_TAG, TAG_MASK, TOP_BARRIER};
use abyssal_sim::outpost::dock::{LevelCell, SpawnLevel};
use abyssal_sim::physics::{SceneOptions, category};
use abyssal_sim::sim::repair_tool::pick::{PickFilter, closest};
use abyssal_sim::{PhysicsScene, World};

use super::Level;
use super::graph::CellType;
use super::math::Vec2;

/// One ray hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    /// Hit point in display units.
    pub point: Vec2,
    /// The body's user data (level tags or an entity id).
    pub user_data: u64,
    /// The body.
    pub body: BodyHandle,
}

/// The generation-time physics world.
pub struct GenPhysics {
    scene: PhysicsScene,
    /// Handles of `Level::bodies` added so far (same indices).
    level_bodies: Vec<Option<BodyHandle>>,
}

impl std::fmt::Debug for GenPhysics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GenPhysics")
            .field("level_bodies", &self.level_bodies.len())
            .finish_non_exhaustive()
    }
}

impl GenPhysics {
    /// A world with every submarine of `world` (in hidden space; level
    /// generation moves the ones it places with [`GenPhysics::place_sub`]).
    pub fn new(world: &World, prefabs: &MapPrefabs, level_height: f32) -> Self {
        let scene = PhysicsScene::with_options(
            world,
            prefabs,
            SceneOptions {
                submarine_forces: false,
                level_height,
            },
        );
        Self {
            scene,
            level_bodies: Vec::new(),
        }
    }

    /// Moves submarine `index`'s body to its record position.
    pub fn place_sub(&mut self, world: &World, index: usize) {
        let Some(sub) = world.submarines.get(index) else {
            return;
        };
        if let Some(cur) = self.scene.submarine_world_position(index) {
            let delta = [sub.position[0] - cur[0], sub.position[1] - cur[1]];
            if delta != [0.0, 0.0] {
                self.scene.move_submarine(index, delta);
            }
        }
    }

    /// Adds the submarines `world` gained since the last call (in hidden
    /// space).
    pub fn sync_subs(&mut self, world: &World, prefabs: &MapPrefabs) {
        while self.scene.submarine_count() < world.submarines.len() {
            let i = self.scene.submarine_count();
            self.scene.add_submarine(world, prefabs, i);
        }
    }

    /// Adds the level bodies that are not in the world yet.
    pub fn sync_level(&mut self, level: &Level) {
        while self.level_bodies.len() < level.bodies.len() {
            let spec = &level.bodies[self.level_bodies.len()];
            let handle = if spec.enabled {
                match self.scene.add_level_body(spec) {
                    Ok(h) => Some(h),
                    Err(e) => {
                        tracing::warn!("level body: {e}");
                        None
                    }
                }
            } else {
                None
            };
            self.level_bodies.push(handle);
        }
    }

    /// The scene (for the round's simulation hand-over or tests).
    pub fn scene(&self) -> &PhysicsScene {
        &self.scene
    }

    /// The handle of level body `index`.
    pub fn level_body(&self, index: usize) -> Option<BodyHandle> {
        self.level_bodies.get(index).copied().flatten()
    }

    /// `PickBody` (closest hit) between two display points against
    /// `mask`; `allow_inside` lets a ray that starts inside a fixture hit
    /// it; `accept` filters by body user data.
    pub fn pick(
        &self,
        from: Vec2,
        to: Vec2,
        mask: u32,
        allow_inside: bool,
        accept: &dyn Fn(u64) -> bool,
    ) -> Option<RayHit> {
        pick_in(&self.scene, from, to, mask, allow_inside, accept)
    }

    /// True if a ray between two display points hits no Level or Wall
    /// body (the "clear ray" of `level-ruins-wrecks.md` §2.4).
    pub fn clear(&self, from: Vec2, to: Vec2) -> bool {
        self.pick(from, to, category::LEVEL | category::WALL, false, &|_| true)
            .is_none()
    }
}

/// See [`GenPhysics::pick`], in any scene.
fn pick_in(
    scene: &PhysicsScene,
    from: Vec2,
    to: Vec2,
    mask: u32,
    allow_inside: bool,
    accept: &dyn Fn(u64) -> bool,
) -> Option<RayHit> {
    let solver = scene.solver();
    let custom = |s: &abyssal_physics::World, fx: abyssal_physics::FixtureHandle| -> bool {
        s.fixture(fx)
            .and_then(|f| s.body(f.body()))
            .is_some_and(|b| accept(b.user_data))
    };
    let filter = PickFilter {
        mask: Some(mask),
        ignore_sensors: true,
        ignored: &[],
        custom: &custom,
        allow_inside,
    };
    let (hit, _) = closest(
        solver,
        PVec2::new(from.x * 0.01, from.y * 0.01),
        PVec2::new(to.x * 0.01, to.y * 0.01),
        &filter,
    );
    let hit = hit?;
    let user_data = solver.body(hit.body).map_or(0, |b| b.user_data);
    Some(RayHit {
        point: Vec2::new(hit.point.x * 100.0, hit.point.y * 100.0),
        user_data,
        body: hit.body,
    })
}

/// True for the user data of a level cell batch or barrier body.
pub fn is_level_cell_body(user_data: u64) -> bool {
    user_data & TAG_MASK == LEVEL_CELL_TAG
        || user_data == TOP_BARRIER
        || user_data == BOTTOM_BARRIER
}

/// Not a level wall that can break (§16.5.2 step 3.3).
fn lasting(level: &Level, user_data: u64) -> bool {
    if user_data & TAG_MASK != abyssal_sim::level_bodies::LEVEL_WALL_TAG {
        return true;
    }
    level
        .extra_walls
        .get((user_data & !TAG_MASK) as usize)
        .is_none_or(|w| w.destructible.is_none())
}

/// The spawn position search's rays while the round runs: against the
/// level only, or also against submarines and without breakable walls.
pub fn ray_in_round(
    sim: &abyssal_sim::Simulation,
    level: &Level,
    from: [f32; 2],
    to: [f32; 2],
    walls: bool,
) -> Option<[f32; 2]> {
    let mask = if walls {
        category::LEVEL | category::WALL
    } else {
        category::LEVEL
    };
    pick_in(
        sim.physics(),
        Vec2::new(from[0], from[1]),
        Vec2::new(to[0], to[1]),
        mask,
        walls,
        &|ud| !walls || lasting(level, ud),
    )
    .map(|h| [h.point.x, h.point.y])
}

impl Level {
    /// The cells as the spawn position search sees them.
    pub fn spawn_cells(&self) -> Vec<LevelCell> {
        let geo = &self.geometry;
        self.grid
            .all_cells()
            .filter(|c| geo.cells[*c].cell_type != CellType::Removed)
            .map(|c| {
                let t = geo.cells[c].translation;
                let edges = geo.cells[c]
                    .edges
                    .iter()
                    .map(|e| {
                        let e = &geo.edges[*e];
                        ([e.p1.x + t.x, e.p1.y + t.y], [e.p2.x + t.x, e.p2.y + t.y])
                    })
                    .collect();
                (geo.site_pos(c).x as f32 + t.x, edges)
            })
            .collect()
    }

    /// The areas of the ruins (left, bottom, width, height).
    pub fn ruin_areas(&self) -> Vec<[i32; 4]> {
        self.ruins
            .iter()
            .map(|r| [r.area.x, r.area.y, r.area.w, r.area.h])
            .collect()
    }
}

/// The spawn position search's view of the level (§16.5).
pub struct SpawnView<'a> {
    /// The level.
    pub level: &'a Level,
    /// Its physics.
    pub physics: &'a GenPhysics,
}

impl SpawnLevel for SpawnView<'_> {
    fn size(&self) -> [f32; 2] {
        [self.level.width as f32, self.level.height as f32]
    }

    fn ray_level(&self, from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
        self.physics
            .pick(
                Vec2::new(from[0], from[1]),
                Vec2::new(to[0], to[1]),
                category::LEVEL,
                false,
                &|_| true,
            )
            .map(|h| [h.point.x, h.point.y])
    }

    fn ray_level_wall(&self, from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
        self.physics
            .pick(
                Vec2::new(from[0], from[1]),
                Vec2::new(to[0], to[1]),
                category::LEVEL | category::WALL,
                true,
                &|ud| lasting(self.level, ud),
            )
            .map(|h| [h.point.x, h.point.y])
    }

    fn cells(&self) -> Vec<LevelCell> {
        self.level.spawn_cells()
    }

    fn ruins(&self) -> Vec<[i32; 4]> {
        self.level.ruin_areas()
    }
}
