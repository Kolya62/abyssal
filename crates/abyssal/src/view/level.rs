// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The round's level in the game view: the wall meshes of the generated
//! level (`level-generation.md` §19) with the biome's or the cave's wall
//! textures as a [`LevelScene`], the moving walls' transforms from the
//! simulation each frame, and the level ambient light darkened with depth
//! (`world-rendering.md` §3.4).
//!
//! Drawing order (Abyssal's choice until a level-rendering spec exists,
//! `level-generation.md` §33): per batch the solid fill, the inner textured
//! wall over it, then the edge strips; then every extra wall's triangles,
//! then their edges.

use std::path::Path;
use std::sync::Arc;

use abyssal_content::levels::LevelParamsSet;
use abyssal_render::level::{LevelBody, LevelFrame, LevelMesh, LevelScene, LevelVertex};
use abyssal_sim::Simulation;
use abyssal_world::level::{Level, WallMesh, WallVertex};

/// The level as the view draws it.
#[derive(Debug, Clone)]
pub struct LevelView {
    scene: Arc<LevelScene>,
    /// The level body of each frame body slot (moving extra walls).
    moving: Vec<usize>,
    /// Level height H (ambient darkening).
    height: f32,
}

/// Registers texture paths in the scene's list.
struct Textures {
    list: Vec<Arc<Path>>,
}

impl Textures {
    fn index(&mut self, path: Option<&Arc<Path>>) -> Option<u32> {
        let path = path?;
        if let Some(i) = self.list.iter().position(|p| p == path) {
            return Some(i as u32);
        }
        self.list.push(Arc::clone(path));
        Some(self.list.len() as u32 - 1)
    }
}

fn vertex(v: &WallVertex, offset: [f32; 2]) -> LevelVertex {
    LevelVertex {
        position: [v.position[0] + offset[0], v.position[1] + offset[1]],
        uv: v.uv,
        color: v.color.map(|c| f32::from(c) / 255.0),
    }
}

/// A mesh part as a level mesh. A textured part whose texture is missing
/// is left out (`None`).
fn part(
    vertices: &[WallVertex],
    texture: Option<u32>,
    textured: bool,
    offset: [f32; 2],
    body: Option<u32>,
) -> Option<LevelMesh> {
    if vertices.is_empty() || (textured && texture.is_none()) {
        return None;
    }
    Some(LevelMesh {
        texture: if textured { texture } else { None },
        vertices: vertices.iter().map(|v| vertex(v, offset)).collect(),
        body,
    })
}

impl LevelView {
    /// Builds the scene of `level` with the wall sprites of `levels`.
    pub fn new(level: &Level, levels: &LevelParamsSet, generation: u64) -> Self {
        let mut textures = Textures { list: Vec::new() };
        let entry = levels.get(&level.params.identifier);
        if entry.is_none() {
            tracing::warn!(
                "level: no client entry for parameters {}: walls drawn untextured",
                level.params.identifier
            );
        }
        let level_wall = entry.and_then(|e| e.wall.as_ref()?.texture.clone());
        let level_edge = entry.and_then(|e| e.wall_edge.as_ref()?.texture.clone());
        let (wall_tex, edge_tex) = (
            textures.index(level_wall.as_ref()),
            textures.index(level_edge.as_ref()),
        );
        // §19.1: a cave batch uses the cave parameters' sprites when the
        // cave defines them.
        let mut cave_textures = |m: &WallMesh| -> (Option<u32>, Option<u32>) {
            let cave = m
                .cave
                .and_then(|c| level.caves.get(c))
                .and_then(|c| levels.cave(&c.params.identifier));
            match cave {
                Some(c) => {
                    let w = c.wall.as_ref().and_then(|s| s.texture.clone());
                    let e = c.wall_edge.as_ref().and_then(|s| s.texture.clone());
                    (
                        textures.index(w.as_ref()).or(wall_tex),
                        textures.index(e.as_ref()).or(edge_tex),
                    )
                }
                None => (wall_tex, edge_tex),
            }
        };
        let mut meshes = Vec::new();
        for m in &level.meshes {
            let (w, e) = cave_textures(m);
            meshes.extend(part(&m.fill, None, false, [0.0; 2], None));
            meshes.extend(part(&m.wall, w, true, [0.0; 2], None));
            meshes.extend(part(&m.edge, e, true, [0.0; 2], None));
        }
        // Extra walls (§19.3): meshes relative to their bodies. Static
        // walls are placed once; moving ones follow their bodies.
        let mut moving = Vec::new();
        let mut walls = Vec::new();
        let mut edges = Vec::new();
        for wall in &level.extra_walls {
            let (Some(mesh), Some(body)) = (&wall.mesh, wall.body_id) else {
                continue;
            };
            let (offset, slot) = if wall.body.is_static {
                let p = wall.body.position;
                ([p.x * 100.0, p.y * 100.0], None)
            } else {
                moving.push(body);
                ([0.0; 2], Some(moving.len() as u32 - 1))
            };
            walls.extend(part(&mesh.wall, wall_tex, true, offset, slot));
            edges.extend(part(&mesh.edge, edge_tex, true, offset, slot));
        }
        meshes.extend(walls);
        meshes.extend(edges);
        Self {
            scene: Arc::new(LevelScene {
                generation,
                textures: textures.list,
                meshes,
            }),
            moving,
            height: level.height as f32,
        }
    }

    /// This frame's level: moving walls where the simulation has them, the
    /// whole level shifted into the drawn frame (`drift`, `sub_frames.rs`).
    pub fn frame(
        &self,
        sim: &Simulation,
        drift: [f32; 2],
        ambient: Option<[f32; 4]>,
    ) -> LevelFrame {
        let bodies = self
            .moving
            .iter()
            .map(|&b| match sim.level_body_transform(b) {
                Some(t) => LevelBody {
                    position: t.position,
                    angle: t.angle,
                    visible: t.enabled,
                },
                None => LevelBody::default(),
            })
            .collect();
        LevelFrame {
            scene: Arc::clone(&self.scene),
            offset: [-drift[0], -drift[1]],
            bodies,
            ambient,
        }
    }

    /// The level ambient light at a camera height `camera_y` (simulation
    /// world): the biome ambient with its HLS lightness scaled by
    /// clamp(1.1 + (camY − H) ÷ 100 000, 0.1, 1) (`world-rendering.md` §3.4;
    /// the level flash colour is not modelled yet).
    pub fn ambient(&self, biome_ambient: [f32; 4], camera_y: f32) -> [f32; 4] {
        let factor = (1.1 + (camera_y - self.height) / 100_000.0).clamp(0.1, 1.0);
        scale_lightness(biome_ambient, factor)
    }
}

/// Scales the HLS lightness of an RGB colour (alpha kept).
pub fn scale_lightness(c: [f32; 4], factor: f32) -> [f32; 4] {
    let [r, g, b, a] = c;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if max == min {
        let v = (l * factor).clamp(0.0, 1.0);
        return [v, v, v, a];
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    let l = (l * factor).clamp(0.0, 1.0);
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue = |mut t: f32| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0), a]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lightness_scaling_keeps_hue_and_alpha() {
        let c = [0.2, 0.4, 0.6, 1.0];
        let same = scale_lightness(c, 1.0);
        for k in 0..4 {
            assert!((same[k] - c[k]).abs() < 1e-5, "{same:?}");
        }
        let half = scale_lightness(c, 0.5);
        // Lightness 0.4 → 0.2, saturation 0.5 kept: (0.1, 0.2, 0.3).
        assert!((half[0] - 0.1).abs() < 1e-5 && (half[1] - 0.2).abs() < 1e-5);
        assert!((half[2] - 0.3).abs() < 1e-5 && half[3] == 1.0);
        let grey = scale_lightness([0.5, 0.5, 0.5, 0.7], 0.2);
        assert_eq!(grey, [0.1, 0.1, 0.1, 0.7]);
    }

    #[test]
    fn missing_textures_leave_textured_parts_out() {
        let v = WallVertex {
            position: [1.0, 2.0, 0.9],
            color: [255, 0, 0, 255],
            uv: [0.5, 0.5],
        };
        assert!(part(&[v; 3], None, true, [0.0; 2], None).is_none());
        let fill = part(&[v; 3], None, false, [10.0, 0.0], None).unwrap();
        assert_eq!(fill.texture, None);
        assert_eq!(fill.vertices[0].position, [11.0, 2.0]);
        assert_eq!(fill.vertices[0].color, [1.0, 0.0, 0.0, 1.0]);
    }
}
