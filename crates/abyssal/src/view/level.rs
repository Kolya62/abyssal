// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The round's level in the game view: the wall meshes of the generated
//! level with the biome's or the cave's textures as a [`LevelScene`], the
//! extra walls' transforms, damage and fading from the simulation each
//! frame, and the ambient light.
//!
//! Rules: `docs/specs/level-rendering.md` §4.1 (ambient), §7 (walls; their
//! order is `abyssal_render::level`'s), §8 (barriers); meshes:
//! `docs/specs/level-generation.md` §19.

use std::path::Path;
use std::sync::Arc;

use abyssal_content::levels::LevelParamsSet;
use abyssal_content::prefabs::sprite::SpriteDef;
use abyssal_render::level::{
    ExtraWallMesh, LevelBarriers, LevelFrame, LevelScene, LevelVertex, LevelWall, StaticBatch,
    WallTextures,
};
use abyssal_sim::Simulation;
use abyssal_world::level::mesh::piece_mesh;
use abyssal_world::level::{Level, LevelGenerationParams, WallMesh, WallVertex};

use super::ice_fragments::Fragments;
use super::level_effects::{LevelEffects, ambient, depth_factor};

/// The level as the view draws it.
#[derive(Debug)]
pub struct LevelView {
    scene: Arc<LevelScene>,
    /// Per extra wall with a mesh: its index in the level's extra wall list
    /// and its level body.
    walls: Vec<(usize, usize)>,
    /// Level height H (ambient darkening).
    height: f32,
    /// `AmbientLightColor`.
    ambient: [u8; 4],
    /// Last frame's ambient light: the light map starts from it.
    last_ambient: Option<[f32; 4]>,
    /// Water scroll, flash and aberration.
    pub effects: LevelEffects,
    /// The pieces of broken walls.
    pub fragments: Fragments,
    /// What their meshes are made with.
    params: Arc<LevelGenerationParams>,
    textures: Vec<Arc<Path>>,
    wall_textures: WallTextures,
}

/// Registers texture paths in the scene's list.
#[derive(Default)]
struct Textures {
    list: Vec<Arc<Path>>,
}

impl Textures {
    fn index(&mut self, sprite: Option<&SpriteDef>) -> Option<u32> {
        let path = sprite?.texture.as_ref()?;
        if let Some(i) = self.list.iter().position(|p| p == path) {
            return Some(i as u32);
        }
        self.list.push(Arc::clone(path));
        Some(self.list.len() as u32 - 1)
    }
}

/// Colour bytes as 0–1.
fn unit(c: [u8; 4]) -> [f32; 4] {
    c.map(|v| f32::from(v) / 255.0)
}

fn vertices(list: &[WallVertex]) -> Vec<LevelVertex> {
    list.iter()
        .map(|v| LevelVertex {
            position: [v.position[0], v.position[1]],
            uv: v.uv,
            color: unit(v.color),
        })
        .collect()
}

impl LevelView {
    /// Builds the scene of `level` with the wall sprites of `levels`.
    pub fn new(level: &Level, levels: &LevelParamsSet, generation: u64) -> Self {
        let mut textures = Textures::default();
        let entry = levels.get(&level.params.identifier);
        if entry.is_none() {
            tracing::warn!(
                "level: no client entry for parameters {}: walls drawn untextured",
                level.params.identifier
            );
        }
        let mut set =
            |sprite: Option<&Option<SpriteDef>>| textures.index(sprite.and_then(Option::as_ref));
        let wall_textures = WallTextures {
            wall: set(entry.map(|e| &e.wall)),
            edge: set(entry.map(|e| &e.wall_edge)),
            destructible_wall: set(entry.map(|e| &e.destructible_wall)),
            destructible_edge: set(entry.map(|e| &e.destructible_wall_edge)),
            destroyed: set(entry.map(|e| &e.wall_destroyed)),
        };
        // A cave batch uses the cave parameters' sprites when the cave
        // defines them (`level-rendering.md` §7.2).
        let mut batch = |m: &WallMesh| {
            let cave = m
                .cave
                .and_then(|c| level.caves.get(c))
                .and_then(|c| levels.cave(&c.params.identifier));
            StaticBatch {
                wall_texture: textures
                    .index(cave.and_then(|c| c.wall.as_ref()))
                    .or(wall_textures.wall),
                edge_texture: textures
                    .index(cave.and_then(|c| c.wall_edge.as_ref()))
                    .or(wall_textures.edge),
                fill: vertices(&m.fill),
                wall: vertices(&m.wall),
                edge: vertices(&m.edge),
            }
        };
        let batches: Vec<StaticBatch> = level.meshes.iter().map(&mut batch).collect();
        let mut walls = Vec::new();
        let mut extra = Vec::new();
        for (i, wall) in level.extra_walls.iter().enumerate() {
            let (Some(mesh), Some(body)) = (&wall.mesh, wall.body_id) else {
                continue;
            };
            extra.push(ExtraWallMesh {
                wall: walls.len() as u32,
                destructible: wall.destructible.is_some(),
                triangles: vertices(&mesh.wall),
                edge: vertices(&mesh.edge),
            });
            walls.push((i, body));
        }
        let barriers = wall_textures.edge.map(|texture| LevelBarriers {
            texture,
            height: level.height as f32,
            sea_floor_top: level.sea_floor.top_pos as f32,
            bottom: level.sea_floor.bottom_pos as f32,
            outward: level.params.wall_edge_expand_outwards_amount,
            color: unit(level.params.wall_color),
        });
        Self {
            fragments: Fragments::default(),
            params: Arc::clone(&level.params),
            textures: textures.list.clone(),
            wall_textures,
            scene: Arc::new(LevelScene::build(
                generation,
                textures.list,
                &batches,
                &extra,
                &wall_textures,
                barriers,
            )),
            walls,
            height: level.height as f32,
            ambient: entry.map_or(abyssal_content::levels::DEFAULT_AMBIENT, |e| e.ambient),
            last_ambient: None,
            effects: LevelEffects::new(entry),
        }
    }

    /// The ambient light at a camera height (simulation world), with the
    /// flash (`level-rendering.md` §4.1).
    pub fn ambient_at(&self, camera_y: f32) -> [f32; 4] {
        let k = depth_factor(camera_y, self.height);
        unit(ambient(self.ambient, k, self.effects.flash()))
    }

    /// This frame's level: the extra walls where the simulation has them,
    /// the whole level shifted into the drawn frame (`drift`,
    /// `sub_frames.rs`). `now` is this frame's ambient light.
    pub fn frame(&mut self, sim: &Simulation, drift: [f32; 2], now: [f32; 4]) -> LevelFrame {
        let params = &self.params;
        let (textures, wall_textures) = (&self.textures, &self.wall_textures);
        let pieces = self.fragments.frame(
            &|corners| {
                let m = piece_mesh(params, corners);
                ExtraWallMesh {
                    wall: 0,
                    destructible: true,
                    triangles: vertices(&m.wall),
                    edge: vertices(&m.edge),
                }
            },
            &|generation, meshes| {
                LevelScene::pieces(generation, textures.clone(), meshes, wall_textures)
            },
        );
        let states = sim.level_wall_states();
        let walls = self
            .walls
            .iter()
            .map(|&(index, body)| {
                let Some(t) = sim.level_body_transform(body) else {
                    return LevelWall::default();
                };
                let state = states.get(index);
                LevelWall {
                    position: t.position,
                    angle: t.angle,
                    visible: t.enabled && !state.is_some_and(|s| s.destroyed),
                    alpha: state.map_or(1.0, |s| s.alpha),
                    damage: state.map_or(0.0, |s| s.damage),
                }
            })
            .collect();
        LevelFrame {
            scene: Arc::clone(&self.scene),
            offset: [-drift[0], -drift[1]],
            walls,
            pieces,
            ambient: now,
            // Matches original behaviour: the light map is drawn before
            // the ambient light is set, so it lags one frame.
            light_ambient: self.last_ambient.replace(now).unwrap_or(now),
            aberration: self.effects.aberration(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_vertices_become_level_vertices() {
        let v = WallVertex {
            position: [1.0, 2.0, 0.9],
            color: [255, 0, 51, 255],
            uv: [0.5, 0.25],
        };
        assert_eq!(
            vertices(&[v]),
            vec![LevelVertex {
                position: [1.0, 2.0],
                uv: [0.5, 0.25],
                color: [1.0, 0.0, 0.2, 1.0],
            }]
        );
    }

    #[test]
    fn textures_are_listed_once_and_missing_ones_skipped() {
        use abyssal_content::prefabs::sprite::{TextureContext, parse_sprite};
        let sprite = |xml: &str| {
            let doc = abyssal_xml::Document::parse(xml).unwrap();
            let ctx = TextureContext {
                folder: "",
                resolve: &|p| (p != "gone.png").then(|| p.into()),
            };
            parse_sprite(&doc.root, ctx, false).unwrap()
        };
        let mut t = Textures::default();
        let a = sprite(r#"<Wall texture="a.png"/>"#);
        assert_eq!(t.index(Some(&a)), Some(0));
        assert_eq!(
            t.index(Some(&sprite(r#"<Wall texture="b.png"/>"#))),
            Some(1)
        );
        assert_eq!(t.index(Some(&a)), Some(0));
        assert_eq!(
            t.index(Some(&sprite(r#"<Wall texture="gone.png"/>"#))),
            None
        );
        assert_eq!(t.index(None), None);
        assert_eq!(t.list.len(), 2);
    }
}
