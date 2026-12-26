// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The round's level as the simulation sees it: the level bodies in the
//! physics world (wall batches, extra walls, barriers), the level's size,
//! bottom and real-world depth, and the per-tick hook of the level walls.
//!
//! The level itself (geometry, cells, runtime wall state) is generated and
//! owned by `abyssal-world`; this module only knows what the simulation
//! reads (`docs/specs/level-generation.md` §25) and runs the hook in the
//! level stage of the tick (`TickSet::Level`, §24).
//!
//! Rules: `docs/specs/level-generation.md` §22 (bodies), §24 (runtime
//! walls), §25 (size, bottom, depth); `docs/specs/sonar-level-content.md`
//! LV-1–LV-4.

use abyssal_core::random::MtRandom;
use abyssal_physics::BodyHandle;
use bevy_ecs::prelude::{ResMut, Resource, World};

use crate::EntityId;
use crate::level_bodies::LevelBodySpec;
use crate::physics::{PhysicsScene, SIM_TO_DISPLAY};
use crate::sim::{Physics, STEP, Simulation};

/// Default real-world depth of the level top outside a campaign, in
/// display units (`level-generation.md` §25).
pub const DEFAULT_INITIAL_DEPTH: i32 = 80_000;
/// Default real-world crush depth in metres (§25).
pub const DEFAULT_CRUSH_DEPTH: f32 = 3500.0;

/// What the simulation knows about the loaded level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelInfo {
    /// Level width W (display units).
    pub width: f32,
    /// Level height H (display units, the parameter height rounded to the
    /// grid).
    pub height: f32,
    /// The parameter set's `Height`, the reference of the real-world depth
    /// (§25: not H).
    pub params_height: f32,
    /// `BottomPos`: the y of the level floor.
    pub bottom: f32,
    /// The level data's initial depth in a campaign (`None` outside
    /// campaigns = [`DEFAULT_INITIAL_DEPTH`]).
    pub initial_depth: Option<i32>,
}

impl LevelInfo {
    /// Real-world depth of world `y` in metres (§25, LV-3).
    pub fn real_world_depth(&self, y: f32) -> f32 {
        let initial = self.initial_depth.unwrap_or(DEFAULT_INITIAL_DEPTH) as f32;
        // Matches original behaviour: (−(y − Height) + initial depth) × 0.01.
        (-(y - self.params_height) + initial) * 0.01
    }

    /// `IsPositionWithinBounds`: 0 ≤ x ≤ W and 0 ≤ y ≤ H (§25).
    pub fn within_bounds(&self, p: [f32; 2]) -> bool {
        (0.0..=self.width).contains(&p[0]) && (0.0..=self.height).contains(&p[1])
    }

    /// Above the level: y > H (§25).
    pub fn above(&self, y: f32) -> bool {
        y > self.height
    }

    /// The level's crush depth in metres (LV-4): max(H ÷ 100, 3500).
    pub fn crush_depth(&self) -> f32 {
        (self.height / 100.0).max(DEFAULT_CRUSH_DEPTH)
    }

    /// "At damage depth" (`hull-water.md` §8.5, `sonar-level-content.md`
    /// §9): the real-world depth of world `y` is deeper than both the
    /// level's crush depth and `sub_crush_depth`.
    pub fn at_damage_depth(&self, y: f32, sub_crush_depth: f32) -> bool {
        let depth = self.real_world_depth(y);
        depth > self.crush_depth() && depth > sub_crush_depth
    }

    /// "At cosmetic damage depth" (`world-audio.md` §9): deeper than both
    /// crush depths − 500 m.
    pub fn at_cosmetic_damage_depth(&self, y: f32, sub_crush_depth: f32) -> bool {
        let depth = self.real_world_depth(y);
        depth > self.crush_depth() - COSMETIC_DEPTH_MARGIN
            && depth > sub_crush_depth - COSMETIC_DEPTH_MARGIN
    }
}

/// The margin of the cosmetic damage depth and the pressure warning (m,
/// `world-audio.md` §9, `sonar-level-content.md` §9).
pub const COSMETIC_DEPTH_MARGIN: f32 = 500.0;
/// The level's maximum entity depth (world display y; entities below it
/// are disabled and characters killed, `level-generation.md` §25).
pub const MAX_ENTITY_DEPTH: f32 = -1_000_000.0;
/// Real-world depth used without a level (m, `character-health.md` §12.1).
pub const DEPTH_WITHOUT_LEVEL: f32 = 1.0;

/// The real-world depth (m) at world `y`: the level's depth, or
/// [`DEPTH_WITHOUT_LEVEL`] without a level (`character-health.md` §12.1).
pub fn depth_at(world: &World, y: f32) -> f32 {
    world
        .get_resource::<LevelState>()
        .map_or(DEPTH_WITHOUT_LEVEL, |l| l.info.real_world_depth(y))
}

/// A level cell near a point as the autopilot sees it
/// (`engine-steering.md` §9.4).
#[derive(Debug, Clone, PartialEq)]
pub struct NearCell {
    /// Cell centre (world display units, translation included).
    pub center: [f32; 2],
    /// Damages submarines that touch it (ice spires).
    pub damaging: bool,
    /// Its body is dynamic (floating ice, moving walls).
    pub dynamic: bool,
    /// Its edges, as a range of [`NearCells::edges`].
    pub edges: std::ops::Range<usize>,
}

/// The level cells near a point, with their edges in one flat list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NearCells {
    /// Cells in lookup order (a cell can appear more than once).
    pub cells: Vec<NearCell>,
    /// Edge end points (world display units, translation included).
    pub edges: Vec<[[f32; 2]; 2]>,
}

impl NearCells {
    /// Adds a cell.
    pub fn push(
        &mut self,
        center: [f32; 2],
        damaging: bool,
        dynamic: bool,
        edges: impl IntoIterator<Item = [[f32; 2]; 2]>,
    ) {
        let start = self.edges.len();
        self.edges.extend(edges);
        self.cells.push(NearCell {
            center,
            damaging,
            dynamic,
            edges: start..self.edges.len(),
        });
    }
}

/// Where the level's route starts and ends (`engine-steering.md` §9.6).
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct LevelRoute {
    /// The level start exit (world display units).
    pub start_exit: [f32; 2],
    /// The level end exit.
    pub end_exit: [f32; 2],
    /// The level connects two locations (else it is an outpost level).
    pub connection: bool,
}

/// What the client draws of an extra wall's runtime state
/// (`level-rendering.md` §7.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelWallState {
    /// Damage ÷ maximum health, 0–1 (0 when not destructible).
    pub damage: f32,
    /// Alpha of the fade-out (1 outside its last second).
    pub alpha: f32,
    /// Destroyed: not drawn.
    pub destroyed: bool,
}

/// Where an extra wall that can move is (`level-generation.md` §24.3).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MovingWall {
    /// Its body (m).
    pub position: [f32; 2],
    /// The phase of its movement, 0–2π.
    pub phase: f32,
}

/// A piece of a broken level wall (`level-generation.md` §24.2). It touches
/// nothing, so the client moves it.
#[derive(Debug, Clone, PartialEq)]
pub struct WallPiece {
    /// Corners around the centre (display units).
    pub vertices: Vec<[f32; 2]>,
    /// Centre (world display units).
    pub centre: [f32; 2],
    /// Velocity (m/s).
    pub velocity: [f32; 2],
    /// Angular velocity (rad/s).
    pub spin: f32,
    /// Linear and angular damping.
    pub damping: [f32; 2],
}

/// What happened to a destructible level wall, for the client (§24.2).
#[derive(Debug, Clone, PartialEq)]
pub enum LevelWallEvent {
    /// It was hit: the point, the direction of the splinters, the damage.
    Hit {
        /// World position (display units).
        position: [f32; 2],
        /// Direction.
        direction: [f32; 2],
        /// Damage.
        amount: f32,
    },
    /// It fell to pieces.
    Broken(Vec<WallPiece>),
}

/// Where an item should lie in the open level.
pub struct ItemPlace<'a> {
    /// Position type flags.
    pub types: u32,
    /// Minimum distance from the player's submarines (px).
    pub sub_distance: f32,
    /// Random spread around the position (px).
    pub spread: f32,
    /// Distance from the wall it lies on (px).
    pub wall_offset: f32,
    /// Which positions may be used.
    pub filter: &'a dyn Fn(&crate::sim::events::level::LevelPlace) -> bool,
}

/// The level's per-tick work that lives outside this crate (moving and
/// destructible extra walls, `level-generation.md` §24). Called once per
/// tick in the level stage with the physics scene and the level bodies
/// (index = the level's body list index; `None` = not created).
pub trait LevelRuntime: Send + Sync {
    /// One update of `dt` seconds.
    fn update(&mut self, scene: &mut PhysicsScene, bodies: &[Option<BodyHandle>], dt: f32);

    /// The "damage on touch" of extra wall `wall` when it is a
    /// **destructible** wall (§24.1; 0 = none or not destructible): the
    /// touch damage of `physics.md` §6.8.1 step 6 needs a destructible
    /// cell.
    fn damage_on_touch(&self, wall: usize) -> f32 {
        let _ = wall;
        0.0
    }

    /// The level cells near `position` (world display units), grid search
    /// depth `depth` (`level-generation.md` §10.4), with the extra walls at
    /// their current places.
    fn cells_near(&self, position: [f32; 2], depth: i32) -> NearCells {
        let _ = (position, depth);
        NearCells::default()
    }

    /// The state of every extra wall, by its index in the level's extra
    /// wall list (presentation only).
    fn wall_states(&self) -> Vec<LevelWallState> {
        Vec::new()
    }

    /// The centre of a level cell where it is now (world display units).
    fn cell_centre(&self, cell: usize) -> Option<[f32; 2]> {
        let _ = cell;
        None
    }

    /// A world point lies inside a level wall (`level-generation.md` §25).
    fn inside_wall(&self, position: [f32; 2]) -> bool {
        let _ = position;
        false
    }

    /// A world point lies inside a level cell near it, extra walls included
    /// (`hull-water.md` §5.4).
    fn inside_cell(&self, position: [f32; 2]) -> bool {
        self.inside_wall(position)
    }

    /// The level's floor at world `x`.
    fn bottom_at(&self, x: f32) -> f32 {
        let _ = x;
        f32::NEG_INFINITY
    }

    /// A place for an item (`missions.md` Appendix A.2), `None` without
    /// positions of interest.
    fn item_place(
        &self,
        world: &World,
        wanted: &ItemPlace<'_>,
        rng: &mut MtRandom,
    ) -> Option<[f32; 2]> {
        let _ = (world, wanted, rng);
        None
    }

    /// Level wall damage of ranged structure damage (`wall-damage.md`
    /// §4.4): every destructible extra wall that is not destroyed takes the
    /// full `amount` once when `position` (world display units) lies inside
    /// one of its cells or within `range` of any of its cell edges
    /// (§24.2 damage; fragment draws use `unsynced`). Returns the world
    /// position of every wall it destroyed (the `icebreak` sound).
    fn damage_walls_in_range(
        &mut self,
        scene: &mut PhysicsScene,
        bodies: &[Option<BodyHandle>],
        position: [f32; 2],
        range: f32,
        amount: f32,
        unsynced: &mut MtRandom,
    ) -> Vec<[f32; 2]> {
        let _ = (scene, bodies, position, range, amount, unsynced);
        Vec::new()
    }

    /// A shot or a tool damages the extra wall `wall` at `position` (world
    /// display units, §24.2). Returns where it broke, if it did.
    fn damage_wall(
        &mut self,
        scene: &mut PhysicsScene,
        bodies: &[Option<BodyHandle>],
        wall: usize,
        position: [f32; 2],
        amount: f32,
        unsynced: &mut MtRandom,
    ) -> Option<[f32; 2]> {
        let _ = wall;
        self.damage_walls_in_range(scene, bodies, position, 1.0, amount, unsynced)
            .pop()
    }

    /// A client hears from the server how damaged the extra wall `wall` is
    /// (a fraction in 255 parts, §24.3). Returns where it broke, if it did.
    fn tell_wall_damage(
        &mut self,
        scene: &mut PhysicsScene,
        bodies: &[Option<BodyHandle>],
        wall: usize,
        damage: u8,
        unsynced: &mut MtRandom,
    ) -> Option<[f32; 2]> {
        let _ = (scene, bodies, wall, damage, unsynced);
        None
    }

    /// Whether damage does anything to the walls, or only splinters fly: on a client the server
    /// says what breaks (§24.2).
    fn set_decides(&mut self, decides: bool) {
        let _ = decides;
    }

    /// Where the extra walls that can move are, in the order of the list (§24.3).
    fn moving_walls(&self, scene: &PhysicsScene, bodies: &[Option<BodyHandle>]) -> Vec<MovingWall> {
        let _ = (scene, bodies);
        Vec::new()
    }

    /// A client hears from the server where they are (§24.3).
    fn tell_moving_walls(
        &mut self,
        scene: &mut PhysicsScene,
        bodies: &[Option<BodyHandle>],
        told: &[MovingWall],
    ) {
        let _ = (scene, bodies, told);
    }

    /// The extra wall `wall` can be destroyed.
    fn is_destructible(&self, wall: usize) -> bool {
        let _ = wall;
        false
    }

    /// The whole level as mods see it; not kept, so not to be asked for each tick.
    fn map(&self) -> Option<super::level_map::LevelMap> {
        None
    }

    /// Its extra walls that have not broken, where they are now.
    fn map_walls(
        &self,
        scene: &PhysicsScene,
        bodies: &[Option<BodyHandle>],
    ) -> Vec<super::level_map::MapWall> {
        let _ = (scene, bodies);
        Vec::new()
    }

    /// The hits and breaks since the last call (presentation only).
    fn take_wall_events(&mut self) -> Vec<LevelWallEvent> {
        Vec::new()
    }
}

/// A waypoint level generation made (no submarine), for the AI path
/// finder (`ai-pathfinding.md` §2.7, §3.1).
#[derive(Debug, Clone, PartialEq)]
pub struct LevelWaypoint {
    /// Entity id.
    pub id: EntityId,
    /// World position (display units).
    pub position: [f32; 2],
    /// Linked waypoints (level waypoints and submarine entrance
    /// waypoints of ruins and outposts) in link order.
    pub links: Vec<EntityId>,
    /// Links that are obstructed (§2.8, `level-generation.md` §21.5).
    pub obstructed: Vec<EntityId>,
    /// The waypoint belongs to a cave tunnel (§3.3).
    pub cave: bool,
    /// The waypoint belongs to a tunnel that is not the main path (a side
    /// path or a cave; `engine-steering.md` §9.6).
    pub side_tunnel: bool,
    /// The waypoint is a path node (else a spawn point).
    pub path: bool,
    /// The submarine generation assigned it to (outpost rings), else
    /// `None`; the position stays in world coordinates.
    pub submarine: Option<usize>,
}

/// Everything the simulation gets from a generated level at
/// construction ([`Simulation::with_level`]).
#[derive(Debug, Clone, Copy)]
pub struct LevelSetup<'a> {
    /// Size, bottom and depth.
    pub info: LevelInfo,
    /// Level bodies in the level's creation order.
    pub bodies: &'a [LevelBodySpec],
    /// Submarines generation loaded, with the number of level bodies
    /// created before each (`crate::level_bodies::body_order`).
    pub submarine_slots: &'a [(usize, usize)],
    /// Level waypoints in creation order.
    pub waypoints: &'a [LevelWaypoint],
}

/// The level waypoints (a resource while a level is loaded).
#[derive(Resource, Debug, Clone, Default)]
pub struct LevelWaypoints(pub Vec<LevelWaypoint>);

/// Inserts the level resources of a level built with the simulation.
pub(crate) fn insert(world: &mut World, setup: LevelSetup<'_>, handles: Vec<Option<BodyHandle>>) {
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        physics.0.set_level_bounds(Some(setup.info));
    }
    world.insert_resource(LevelState {
        info: setup.info,
        bodies: handles,
        runtime: None,
    });
    world.insert_resource(LevelWaypoints(setup.waypoints.to_vec()));
}

/// Rules of the round the simulation runs (game mode and session facts
/// the level rules read).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub struct RoundRules {
    /// A game session exists (the round duration gates depth damage and
    /// level impacts, `physics.md` §6.7.8, `wall-damage.md` §4.5).
    pub session: bool,
    /// The sub editor's test mode (no depth damage).
    pub test_mode: bool,
}

/// The loaded level (a resource only while a level is loaded).
#[derive(Resource)]
pub struct LevelState {
    /// Size, bottom and depth.
    pub info: LevelInfo,
    /// The physics body of every level body description, in the level's
    /// order (`None`: disabled or failed).
    pub bodies: Vec<Option<BodyHandle>>,
    pub(crate) runtime: Option<Box<dyn LevelRuntime>>,
}

impl std::fmt::Debug for LevelState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LevelState")
            .field("info", &self.info)
            .field("bodies", &self.bodies.len())
            .field("runtime", &self.runtime.is_some())
            .finish()
    }
}

/// A level body's transform: position in display units, angle in radians
/// (counter-clockwise, Y up).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LevelBodyTransform {
    /// Body origin (display units).
    pub position: [f32; 2],
    /// Body angle.
    pub angle: f32,
    /// The body is in the world (destroyed walls leave it).
    pub enabled: bool,
}

/// Per submarine: at damage depth this tick (`hull-water.md` §8.5: a level
/// is loaded, the sub has a body and its real-world depth exceeds both the
/// level's and its own crush depth). Empty without a level.
#[derive(Resource, Debug, Clone, Default)]
pub struct DamageDepth(pub Vec<bool>);

/// Refreshes [`DamageDepth`] before the hulls and gaps update.
pub fn update_damage_depth(world: &mut World) {
    let Some(info) = world.get_resource::<LevelState>().map(|l| l.info) else {
        return;
    };
    let flags: Vec<bool> = {
        let Some(physics) = world.get_resource::<Physics>() else {
            return;
        };
        let crush = world.get_resource::<super::sub_level::SubDepths>();
        (0..physics.0.submarine_count())
            .map(|i| {
                let (Some(p), Some(c)) = (
                    physics.0.submarine_world_position(i),
                    crush.and_then(|d| d.crush.get(i).copied()),
                ) else {
                    return false;
                };
                info.at_damage_depth(p[1], c)
            })
            .collect()
    };
    if let Some(mut d) = world.get_resource_mut::<DamageDepth>() {
        d.0 = flags;
    }
}

/// The level stage of the tick (`game-loop.md` §2.2 level step): the
/// level walls' runtime hook.
pub fn update_level(level: Option<ResMut<LevelState>>, physics: Option<ResMut<Physics>>) {
    let (Some(mut level), Some(mut physics)) = (level, physics) else {
        return;
    };
    let level = &mut *level;
    if let Some(runtime) = &mut level.runtime {
        runtime.update(&mut physics.0, &level.bodies, STEP as f32);
    }
}

impl Simulation {
    /// Installs the round's level: creates every level body in `bodies`
    /// order (`level-generation.md` §18.3, §22; disabled ones stay out of
    /// the world) and remembers the level's size and depth. Returns the
    /// bodies that could not be created (also logged).
    ///
    /// The scene's hidden positions must already have been computed with
    /// the level height (`SceneOptions::level_height`), so the submarine
    /// interiors lie above the level.
    pub fn install_level(&mut self, info: LevelInfo, bodies: &[LevelBodySpec]) -> Vec<String> {
        let mut issues = Vec::new();
        let mut handles = Vec::with_capacity(bodies.len());
        {
            let mut physics = self.world.resource_mut::<Physics>();
            physics.0.set_level_bounds(Some(info));
            for (i, spec) in bodies.iter().enumerate() {
                if !spec.enabled {
                    handles.push(None);
                    continue;
                }
                match physics.0.add_level_body(spec) {
                    Ok(h) => handles.push(Some(h)),
                    Err(e) => {
                        let m = format!("level body {i}: {e}");
                        tracing::warn!("{m}");
                        issues.push(m);
                        handles.push(None);
                    }
                }
            }
        }
        self.world.insert_resource(LevelState {
            info,
            bodies: handles,
            runtime: None,
        });
        issues
    }

    /// Sets the round's rules (session, test mode).
    pub fn set_round_rules(&mut self, rules: RoundRules) {
        self.world.insert_resource(rules);
    }

    /// Sets the level walls' runtime hook (§24); ignored without a level.
    pub fn set_level_runtime(&mut self, runtime: Box<dyn LevelRuntime>) {
        if let Some(mut level) = self.world.get_resource_mut::<LevelState>() {
            level.runtime = Some(runtime);
        }
    }

    /// Sets the level's start and end exits and whether it connects two
    /// locations (the autopilot's destinations, `engine-steering.md` §9.6;
    /// the navigation options of `steer`, `ai-human.md` §12.2).
    pub fn set_level_route(&mut self, route: LevelRoute) {
        self.world.insert_resource(route);
    }

    /// The level's exits, if set.
    pub fn level_route(&self) -> Option<LevelRoute> {
        self.world.get_resource::<LevelRoute>().copied()
    }

    /// The loaded level's size and depth, if a level is loaded.
    pub fn level(&self) -> Option<&LevelInfo> {
        self.world.get_resource::<LevelState>().map(|l| &l.info)
    }

    /// The physics bodies of the level, in the level's body order.
    pub fn level_bodies(&self) -> &[Option<BodyHandle>] {
        self.world
            .get_resource::<LevelState>()
            .map_or(&[], |l| l.bodies.as_slice())
    }

    /// The transform of level body `index` now (display units).
    pub fn level_body_transform(&self, index: usize) -> Option<LevelBodyTransform> {
        let handle = (*self.level_bodies().get(index)?)?;
        let body = self.physics().solver().body(handle)?;
        let p = body.position();
        Some(LevelBodyTransform {
            position: [p.x * SIM_TO_DISPLAY, p.y * SIM_TO_DISPLAY],
            angle: body.angle(),
            enabled: body.is_enabled(),
        })
    }

    /// The state of every extra wall for drawing (empty without a level or
    /// its runtime hook).
    pub fn level_wall_states(&self) -> Vec<LevelWallState> {
        self.world
            .get_resource::<LevelState>()
            .and_then(|l| l.runtime.as_ref())
            .map_or_else(Vec::new, |r| r.wall_states())
    }

    /// What happened to the level's destructible walls since the last call.
    pub fn take_level_wall_events(&mut self) -> Vec<LevelWallEvent> {
        let Some(mut l) = self.world.get_resource_mut::<LevelState>() else {
            return Vec::new();
        };
        l.runtime
            .as_mut()
            .map_or_else(Vec::new, |r| r.take_wall_events())
    }

    /// Real-world depth (metres) of a world `y` in the loaded level; `None`
    /// without a level (§25).
    pub fn real_world_depth(&self, y: f32) -> Option<f32> {
        self.level().map(|l| l.real_world_depth(y))
    }

    /// Real-world depth (metres) of submarine `sub`'s world position;
    /// `None` without a level or body.
    pub fn submarine_depth(&self, sub: usize) -> Option<f32> {
        let p = self.physics().submarine_world_position(sub)?;
        self.real_world_depth(p[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> LevelInfo {
        LevelInfo {
            width: 200_000.0,
            height: 100_000.0,
            params_height: 99_500.0,
            bottom: 2_000.0,
            initial_depth: None,
        }
    }

    #[test]
    fn real_world_depth_uses_the_parameter_height() {
        let l = info();
        // y = Height → the initial depth: 800 m.
        assert!((l.real_world_depth(99_500.0) - 800.0).abs() < 1e-3);
        // 10 000 px lower → 100 m deeper.
        assert!((l.real_world_depth(89_500.0) - 900.0).abs() < 1e-3);
        let campaign = LevelInfo {
            initial_depth: Some(150_000),
            ..l
        };
        assert!((campaign.real_world_depth(99_500.0) - 1500.0).abs() < 1e-3);
    }

    #[test]
    fn bounds_and_crush_depth() {
        let l = info();
        assert!(l.within_bounds([0.0, 0.0]));
        assert!(l.within_bounds([200_000.0, 100_000.0]));
        assert!(!l.within_bounds([-1.0, 5.0]));
        assert!(l.above(100_001.0));
        assert_eq!(l.crush_depth(), 3500.0);
        let deep = LevelInfo {
            height: 400_000.0,
            ..l
        };
        assert_eq!(deep.crush_depth(), 4000.0);
    }
}
