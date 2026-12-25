// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level bodies in the physics world: the wall batches, extra walls (ice
//! chunks, spires, the sea floor wall) and the two barriers that level
//! generation describes, and submarines added to a scene after it was built
//! (ruins and outposts are created during generation).
//!
//! Rules: `docs/specs/level-generation.md` §18.3 (batch bodies, fixtures),
//! §16.2 / §17 / §20 / §24.2 (extra wall bodies), §22 (barriers);
//! `docs/specs/physics.md` §3.6. Level generation (`abyssal-world`) builds
//! the [`LevelBodySpec`]s; this module only creates them.

use abyssal_content::prefabs::MapPrefabs;
use abyssal_physics::{
    BodyDef, BodyHandle, BodyType, EdgeShape, Filter, FixtureDef, MassData, PolygonShape, Shape,
    Vec2,
};

use crate::World;
use crate::physics::{PhysicsScene, category, hidden_positions};

/// Body user data of a level cell batch: `LEVEL_CELL_TAG | cell index`
/// (the last processed cell, §18.3 step 5).
pub const LEVEL_CELL_TAG: u64 = 1 << 40;
/// Body user data of an extra wall: `LEVEL_WALL_TAG | wall index`
/// (its index in the level's extra wall list, the network id §24.3).
pub const LEVEL_WALL_TAG: u64 = 2 << 40;
/// Body user data of the top barrier (§22 "topbarrier").
pub const TOP_BARRIER: u64 = 3 << 40;
/// Body user data of the bottom barrier (§22 "bottombarrier").
pub const BOTTOM_BARRIER: u64 = (3 << 40) | 1;
/// Mask of the tag bits.
pub const TAG_MASK: u64 = 0xFF << 40;
/// Body user data of a level object's trigger: `LEVEL_OBJECT_TAG | object
/// index`.
pub const LEVEL_OBJECT_TAG: u64 = 6 << 40;
/// Body user data of the body with which a held shield blocks others:
/// `PUSHER_TAG | item id` (`holdable.md` §6.5).
pub const PUSHER_TAG: u64 = 7 << 40;

/// A fixture shape in body-local sim units.
#[derive(Debug, Clone, PartialEq)]
pub enum LevelShape {
    /// A convex polygon (the fan triangles of a cell).
    Polygon(Vec<[f32; 2]>),
    /// A two-sided edge (barriers).
    Edge([f32; 2], [f32; 2]),
}

/// One fixture of a level body.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelFixtureSpec {
    /// Shape.
    pub shape: LevelShape,
    /// Density (5 for wall cells, §18.3 step 5).
    pub density: f32,
    /// Fixture user data (`LEVEL_CELL_TAG | cell`).
    pub user_data: u64,
}

/// A level body as generation describes it.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelBodySpec {
    /// Dynamic (else static).
    pub dynamic: bool,
    /// Position in sim units.
    pub position: [f32; 2],
    /// Fixtures in creation order.
    pub fixtures: Vec<LevelFixtureSpec>,
    /// Collision categories (Level).
    pub categories: u32,
    /// Collides with.
    pub mask: u32,
    /// Fixed rotation.
    pub fixed_rotation: bool,
    /// Linear damping.
    pub linear_damping: f32,
    /// Angular damping.
    pub angular_damping: f32,
    /// Gravity scale.
    pub gravity_scale: f32,
    /// Gravity ignored.
    pub ignore_gravity: bool,
    /// Mass multiplier applied after the fixtures (dynamic bodies only;
    /// on a static body it has no effect, §20 step 5).
    pub mass_scale: f32,
    /// May sleep (wall batches may not, §18.3).
    pub allow_sleep: bool,
    /// Body user data (one of the tags above).
    pub user_data: u64,
    /// In the world (destroyed walls leave it).
    pub enabled: bool,
}

impl LevelBodySpec {
    /// A static Level-category body at `position` with no fixtures yet.
    pub fn new_static(position: [f32; 2], user_data: u64) -> Self {
        Self {
            dynamic: false,
            position,
            fixtures: Vec::new(),
            categories: category::LEVEL,
            mask: category::ALL,
            fixed_rotation: false,
            linear_damping: 0.0,
            angular_damping: 0.0,
            gravity_scale: 1.0,
            ignore_gravity: false,
            mass_scale: 1.0,
            allow_sleep: true,
            user_data,
            enabled: true,
        }
    }

    /// The summed fixture mass (density × area of each polygon), as the
    /// solver reports it for a static body (`physics.md` D13): used for the
    /// health of destructible walls (§24.2).
    pub fn fixture_mass(&self) -> f32 {
        let mut mass = 0.0f32;
        for f in &self.fixtures {
            if let LevelShape::Polygon(points) = &f.shape {
                let pts: Vec<Vec2> = points.iter().map(|p| Vec2::new(p[0], p[1])).collect();
                if f.density != 0.0
                    && let Ok(shape) = PolygonShape::new(&pts)
                {
                    mass += Shape::from(shape).compute_mass(f.density).mass;
                }
            }
        }
        mass
    }
}

/// One step of the body creation order of a round with a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyStep {
    /// All bodies of submarine `index` (interior bodies, then the
    /// submarine body, `physics.md` §3.3).
    Submarine(usize),
    /// Level body `index` (in the level's body order).
    Level(usize),
}

/// The order the original creates bodies in a round with a level
/// (`level-generation.md` §3.1: the main sub is loaded before generation;
/// §3.2: stage 13 destructible cave walls, stage 14 ruins, stages 15–17
/// ice chunks, wall batches, spires, stage 18 outposts, stage 19 barriers
/// and the sea floor wall, stage 20 wrecks and beacon). `slots` gives, for
/// each submarine generation loaded, the number of level bodies created
/// before it; a submarine without a slot follows the one before it (the
/// first ones were loaded before the level). Submarines keep their index
/// order: a slot lower than an earlier submarine's is raised to it.
pub fn body_order(
    submarines: usize,
    level_bodies: usize,
    slots: &[(usize, usize)],
) -> Vec<BodyStep> {
    let mut sub_slot = Vec::with_capacity(submarines);
    let mut previous = 0usize;
    for i in 0..submarines {
        let slot = slots
            .iter()
            .find(|(s, _)| *s == i)
            .map_or(previous, |&(_, k)| k.max(previous))
            .min(level_bodies);
        sub_slot.push(slot);
        previous = slot;
    }
    let mut out = Vec::with_capacity(submarines + level_bodies);
    let mut next_sub = 0usize;
    for level in 0..=level_bodies {
        while next_sub < submarines && sub_slot[next_sub] == level {
            out.push(BodyStep::Submarine(next_sub));
            next_sub += 1;
        }
        if level < level_bodies {
            out.push(BodyStep::Level(level));
        }
    }
    out
}

impl PhysicsScene {
    /// Creates a level body (§18.3: added without searching contacts).
    pub fn add_level_body(&mut self, spec: &LevelBodySpec) -> Result<BodyHandle, String> {
        let solver = self.solver_mut();
        let body = solver
            .create_body(&BodyDef {
                body_type: BodyType::Static,
                position: Vec2::new(spec.position[0], spec.position[1]),
                allow_sleep: spec.allow_sleep,
                fixed_rotation: spec.fixed_rotation,
                linear_damping: spec.linear_damping,
                angular_damping: spec.angular_damping,
                gravity_scale: spec.gravity_scale,
                ignore_gravity: spec.ignore_gravity,
                user_data: spec.user_data,
                enabled: spec.enabled,
                find_new_contacts: false,
                ..BodyDef::default()
            })
            .map_err(|e| e.to_string())?;
        let filter = Filter {
            categories: spec.categories,
            mask: spec.mask,
            group: 0,
        };
        for f in &spec.fixtures {
            let def = match &f.shape {
                LevelShape::Polygon(points) => {
                    let pts: Vec<Vec2> = points.iter().map(|p| Vec2::new(p[0], p[1])).collect();
                    match PolygonShape::new(&pts) {
                        Ok(s) => FixtureDef::new(s),
                        Err(e) => {
                            tracing::warn!("level fixture skipped: {e}");
                            continue;
                        }
                    }
                }
                LevelShape::Edge(a, b) => {
                    match EdgeShape::new(Vec2::new(a[0], a[1]), Vec2::new(b[0], b[1])) {
                        Ok(s) => FixtureDef::new(s),
                        Err(e) => {
                            tracing::warn!("level edge skipped: {e}");
                            continue;
                        }
                    }
                }
            };
            let mut def = def.density(f.density).filter(filter);
            def.user_data = f.user_data;
            solver
                .create_fixture(body, def)
                .map_err(|e| e.to_string())?;
        }
        solver.reset_mass_data(body).map_err(|e| e.to_string())?;
        if spec.dynamic {
            solver
                .set_body_type(body, BodyType::Dynamic, &mut abyssal_physics::NoListener)
                .map_err(|e| e.to_string())?;
            if spec.mass_scale != 1.0
                && let Some(b) = solver.body(body)
            {
                let data = MassData {
                    mass: b.mass() * spec.mass_scale,
                    center: b.local_center(),
                    inertia: b.inertia(),
                };
                solver
                    .set_mass_data(body, &data)
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(body)
    }

    /// Builds the bodies of submarine `index` of `world`, which was added
    /// after this scene was made (ruins and outposts during level
    /// generation). Earlier submarines must already be in the scene.
    pub fn add_submarine(&mut self, world: &World, prefabs: &MapPrefabs, index: usize) {
        if index != self.submarine_count() {
            tracing::warn!(
                "submarine {index} added out of order ({} in the scene)",
                self.submarine_count()
            );
            return;
        }
        let Some(sub) = world.submarines.get(index) else {
            return;
        };
        let h = hidden_positions(world, prefabs, self.level_height())
            .get(index)
            .copied()
            .unwrap_or([0.0; 2]);
        self.build_submarine_at(index, sub, h, prefabs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::SceneOptions;

    #[test]
    fn body_order_interleaves_generated_submarines() {
        use BodyStep::{Level, Submarine};
        // Main sub 0 (before the level), two cave walls (stage 13), ruin 1
        // (stage 14), three more bodies, outpost 2 (stage 18), barriers.
        let order = body_order(3, 8, &[(1, 2), (2, 5)]);
        assert_eq!(
            order,
            vec![
                Submarine(0),
                Level(0),
                Level(1),
                Submarine(1),
                Level(2),
                Level(3),
                Level(4),
                Submarine(2),
                Level(5),
                Level(6),
                Level(7),
            ]
        );
        // Without slots every submarine comes first; a sub after the last
        // level body comes last; unlisted subs follow their predecessor.
        assert_eq!(
            body_order(2, 1, &[]),
            vec![Submarine(0), Submarine(1), Level(0)]
        );
        assert_eq!(
            body_order(3, 2, &[(1, 2)]),
            vec![Submarine(0), Level(0), Level(1), Submarine(1), Submarine(2)]
        );
        // Slots never reorder submarines.
        assert_eq!(
            body_order(3, 3, &[(1, 2), (2, 1)]),
            vec![
                Submarine(0),
                Level(0),
                Level(1),
                Submarine(1),
                Submarine(2),
                Level(2)
            ]
        );
    }

    #[test]
    fn static_polygon_body_keeps_its_mass_and_dynamic_mass_scales() {
        let world = World::default();
        let prefabs = MapPrefabs::default();
        let mut scene = PhysicsScene::with_options(&world, &prefabs, SceneOptions::default());
        let mut spec = LevelBodySpec::new_static([1.0, 2.0], LEVEL_WALL_TAG);
        spec.fixtures.push(LevelFixtureSpec {
            shape: LevelShape::Polygon(vec![[0.0, 0.0], [2.0, 0.0], [0.0, 2.0]]),
            density: 5.0,
            user_data: LEVEL_CELL_TAG,
        });
        assert!((spec.fixture_mass() - 10.0).abs() < 1e-4);
        let b = scene.add_level_body(&spec).unwrap();
        let body = scene.solver().body(b).unwrap();
        assert!((body.mass() - 10.0).abs() < 1e-4);
        spec.dynamic = true;
        spec.fixed_rotation = true;
        spec.mass_scale = 10.0;
        let b = scene.add_level_body(&spec).unwrap();
        let body = scene.solver().body(b).unwrap();
        assert!((body.mass() - 100.0).abs() < 1e-3);
        assert_eq!(body.user_data, LEVEL_WALL_TAG);
    }
}
