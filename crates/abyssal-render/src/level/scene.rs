// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The level's walls as an ordered draw list: which triangles are drawn
//! with which texture and material, in which order.
//!
//! Rules: `docs/specs/level-rendering.md` §7.2 (static groups by texture
//! pair), §7.3 (order of all walls, early-out), §7.4 (destructible
//! textures, destroyed overlay).

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

/// Whether extra walls are drawn on a level without static wall geometry.
/// The original draws no wall at all then (`level-rendering.md` §7.3
/// early-out, "Decisions for the user" 1).
pub const DRAW_EXTRA_WALLS_WITHOUT_STATIC: bool = false;

/// One mesh vertex: position (world, or body-local for extra walls),
/// texture coordinates, straight-alpha colour 0–1.
#[derive(Debug, Clone, Copy, PartialEq, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct LevelVertex {
    /// Position (display units, Y up).
    pub position: [f32; 2],
    /// Texture coordinates (repeating).
    pub uv: [f32; 2],
    /// Colour, straight alpha.
    pub color: [f32; 4],
}

/// How a draw is shaded (`level-rendering.md` §7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelMaterial {
    /// The vertex colour alone (solid fill).
    Fill,
    /// Texture × vertex colour.
    Wall,
    /// As [`Self::Wall`], darker: the edge strips.
    Edge,
    /// The damage overlay of a destructible wall; not drawn while the wall
    /// is undamaged.
    Destroyed,
}

impl LevelMaterial {
    /// Factor of the RGB channels (§7.1).
    pub fn brightness(self) -> f32 {
        match self {
            // Matches original behaviour: edge strips at 80 %.
            Self::Edge => 0.8,
            _ => 1.0,
        }
    }
}

/// One draw: a vertex range with one texture and material.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelDraw {
    /// Index into [`LevelScene::textures`]; `None` = solid white.
    pub texture: Option<u32>,
    /// Shading.
    pub material: LevelMaterial,
    /// The extra wall it belongs to (index into `LevelFrame::walls`);
    /// `None` = static, vertices in world space.
    pub wall: Option<u32>,
    /// Vertices, three per triangle.
    pub range: Range<u32>,
}

/// The barrier strips above and below the level (§8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelBarriers {
    /// The set's `WallEdge` texture.
    pub texture: u32,
    /// Level height H.
    pub height: f32,
    /// The sea floor's top.
    pub sea_floor_top: f32,
    /// The level's bottom.
    pub bottom: f32,
    /// `WallEdgeExpandOutwardsAmount`.
    pub outward: f32,
    /// `WallColor`: the strips' colour with lighting off.
    pub color: [f32; 4],
}

/// Everything static about the drawn level.
#[derive(Debug, Clone, Default)]
pub struct LevelScene {
    /// Changes when the level changes (re-upload).
    pub generation: u64,
    /// Texture files referenced by index.
    pub textures: Vec<Arc<Path>>,
    /// All vertices, indexed by [`LevelDraw::range`].
    pub vertices: Vec<LevelVertex>,
    /// Draws in drawing order.
    pub draws: Vec<LevelDraw>,
    /// How many of them come before the static walls: the destructible
    /// ones (§7.3 step 1).
    pub destructible: usize,
    /// The barrier strips; `None` = none (no edge texture).
    pub barriers: Option<LevelBarriers>,
}

/// The meshes of one static wall batch with its textures (`None` = the
/// texture is missing: the part is left out).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StaticBatch {
    /// Texture of the wall band.
    pub wall_texture: Option<u32>,
    /// Texture of the edge strips.
    pub edge_texture: Option<u32>,
    /// Solid fill triangles.
    pub fill: Vec<LevelVertex>,
    /// Wall band triangles.
    pub wall: Vec<LevelVertex>,
    /// Edge strip triangles.
    pub edge: Vec<LevelVertex>,
}

/// The meshes of one extra wall, body-local.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExtraWallMesh {
    /// Its index in `LevelFrame::walls`.
    pub wall: u32,
    /// Destructible (chunks, spires), else an ordinary extra wall (the sea
    /// floor).
    pub destructible: bool,
    /// Wall triangles.
    pub triangles: Vec<LevelVertex>,
    /// Edge strip triangles.
    pub edge: Vec<LevelVertex>,
}

/// The parameter set's wall textures as indices into the scene's list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WallTextures {
    /// `Wall`.
    pub wall: Option<u32>,
    /// `WallEdge`.
    pub edge: Option<u32>,
    /// `DestructibleWall`.
    pub destructible_wall: Option<u32>,
    /// `DestructibleWallEdge`.
    pub destructible_edge: Option<u32>,
    /// `WallDestroyed`.
    pub destroyed: Option<u32>,
}

/// Vertices and draws being collected.
#[derive(Debug, Default)]
struct Builder {
    vertices: Vec<LevelVertex>,
    draws: Vec<LevelDraw>,
}

impl Builder {
    /// Appends a part; parts that continue the previous draw join it.
    fn push(
        &mut self,
        vertices: &[LevelVertex],
        texture: Option<u32>,
        material: LevelMaterial,
        wall: Option<u32>,
    ) -> Option<Range<u32>> {
        // A textured part without its texture is left out.
        if vertices.is_empty() || (texture.is_none() && material != LevelMaterial::Fill) {
            return None;
        }
        let start = self.vertices.len() as u32;
        self.vertices.extend_from_slice(vertices);
        let range = start..self.vertices.len() as u32;
        match self.draws.last_mut() {
            Some(d)
                if d.texture == texture
                    && d.material == material
                    && d.wall == wall
                    && d.range.end == start =>
            {
                d.range.end = range.end;
            }
            _ => self.draws.push(LevelDraw {
                texture,
                material,
                wall,
                range: range.clone(),
            }),
        }
        Some(range)
    }

    /// One extra wall (§7.4): its triangles, the damage overlay over the
    /// same triangles, its edge strips.
    fn extra_wall(&mut self, w: &ExtraWallMesh, textures: &WallTextures) {
        let (wall_texture, edge_texture) = if w.destructible {
            (
                textures.destructible_wall.or(textures.wall),
                textures.destructible_edge.or(textures.edge),
            )
        } else {
            (textures.wall, textures.edge)
        };
        let id = Some(w.wall);
        let body = self.push(&w.triangles, wall_texture, LevelMaterial::Wall, id);
        if w.destructible
            && let (Some(body), Some(destroyed)) = (body, textures.destroyed)
        {
            // Matches original behaviour: the overlay has the edge mesh's
            // triangle count, limited here to the triangles that exist.
            let count = (w.edge.len() / 3).min(w.triangles.len() / 3) as u32 * 3;
            if count > 0 {
                self.draws.push(LevelDraw {
                    texture: Some(destroyed),
                    material: LevelMaterial::Destroyed,
                    wall: id,
                    range: body.start..body.start + count,
                });
            }
        }
        self.push(&w.edge, edge_texture, LevelMaterial::Edge, id);
    }
}

/// Groups of static batches with the same texture pair, in order of first
/// appearance (§7.2).
fn texture_groups(batches: &[StaticBatch]) -> Vec<Vec<&StaticBatch>> {
    let mut groups: Vec<Vec<&StaticBatch>> = Vec::new();
    for b in batches {
        if b.fill.is_empty() && b.wall.is_empty() && b.edge.is_empty() {
            continue;
        }
        let pair = (b.wall_texture, b.edge_texture);
        match groups.iter_mut().find(|g| {
            g.first()
                .is_some_and(|f| (f.wall_texture, f.edge_texture) == pair)
        }) {
            Some(g) => g.push(b),
            None => groups.push(vec![b]),
        }
    }
    groups
}

impl LevelScene {
    /// Orders the level's walls for drawing (§7.3): destructible extra
    /// walls, the static groups, the other extra walls.
    pub fn build(
        generation: u64,
        textures: Vec<Arc<Path>>,
        batches: &[StaticBatch],
        extra: &[ExtraWallMesh],
        wall_textures: &WallTextures,
        barriers: Option<LevelBarriers>,
    ) -> Self {
        let groups = texture_groups(batches);
        let mut b = Builder::default();
        let mut destructible = 0;
        if !groups.is_empty() || DRAW_EXTRA_WALLS_WITHOUT_STATIC {
            for w in extra.iter().filter(|w| w.destructible) {
                b.extra_wall(w, wall_textures);
            }
            destructible = b.draws.len();
            for group in &groups {
                for batch in group {
                    b.push(&batch.fill, None, LevelMaterial::Fill, None);
                }
                for batch in group {
                    b.push(&batch.wall, batch.wall_texture, LevelMaterial::Wall, None);
                }
                for batch in group {
                    b.push(&batch.edge, batch.edge_texture, LevelMaterial::Edge, None);
                }
            }
            for w in extra.iter().filter(|w| !w.destructible) {
                b.extra_wall(w, wall_textures);
            }
        }
        Self {
            generation,
            textures,
            vertices: b.vertices,
            draws: b.draws,
            destructible,
            barriers,
        }
    }

    /// The pieces of broken walls: drawn after the other destructible walls
    /// and before the static ones (§7.3 step 1).
    pub fn pieces(
        generation: u64,
        textures: Vec<Arc<Path>>,
        pieces: &[ExtraWallMesh],
        wall_textures: &WallTextures,
    ) -> Self {
        let mut b = Builder::default();
        for w in pieces {
            b.extra_wall(w, wall_textures);
        }
        Self {
            generation,
            textures,
            destructible: b.draws.len(),
            vertices: b.vertices,
            draws: b.draws,
            barriers: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tris(n: usize, mark: f32) -> Vec<LevelVertex> {
        vec![
            LevelVertex {
                position: [mark, 0.0],
                ..LevelVertex::default()
            };
            n * 3
        ]
    }

    fn batch(wall: u32, edge: u32, mark: f32) -> StaticBatch {
        StaticBatch {
            wall_texture: Some(wall),
            edge_texture: Some(edge),
            fill: tris(1, mark),
            wall: tris(2, mark + 0.1),
            edge: tris(2, mark + 0.2),
        }
    }

    fn extra(wall: u32, destructible: bool, edges: usize) -> ExtraWallMesh {
        ExtraWallMesh {
            wall,
            destructible,
            triangles: tris(3, 50.0),
            edge: tris(edges, 60.0),
        }
    }

    const TEXTURES: WallTextures = WallTextures {
        wall: Some(0),
        edge: Some(1),
        destructible_wall: Some(4),
        destructible_edge: Some(5),
        destroyed: Some(6),
    };

    fn kinds(s: &LevelScene) -> Vec<(LevelMaterial, Option<u32>, Option<u32>)> {
        s.draws
            .iter()
            .map(|d| (d.material, d.texture, d.wall))
            .collect()
    }

    /// `level-rendering.md` §18.1 "Wall drawing order": the main batch and
    /// one cave share a texture pair, a second cave has its own; a spire, a
    /// chunk and the sea floor.
    #[test]
    fn walls_are_grouped_and_ordered() {
        use LevelMaterial::{Destroyed, Edge, Fill, Wall};
        let s = LevelScene::build(
            1,
            Vec::new(),
            &[batch(0, 1, 1.0), batch(2, 3, 2.0), batch(0, 1, 3.0)],
            &[extra(0, true, 4), extra(1, false, 4), extra(2, true, 4)],
            &TEXTURES,
            None,
        );
        assert_eq!(
            kinds(&s),
            vec![
                // Destructible walls first, each complete.
                (Wall, Some(4), Some(0)),
                (Destroyed, Some(6), Some(0)),
                (Edge, Some(5), Some(0)),
                (Wall, Some(4), Some(2)),
                (Destroyed, Some(6), Some(2)),
                (Edge, Some(5), Some(2)),
                // The first group holds batches 1 and 3.
                (Fill, None, None),
                (Wall, Some(0), None),
                (Edge, Some(1), None),
                (Fill, None, None),
                (Wall, Some(2), None),
                (Edge, Some(3), None),
                // The sea floor last, with the set's own textures.
                (Wall, Some(0), Some(1)),
                (Edge, Some(1), Some(1)),
            ]
        );
        // The group's fill covers both batches.
        let fill = &s.draws[6];
        let marks: Vec<f32> = s.vertices[fill.range.start as usize..fill.range.end as usize]
            .iter()
            .map(|v| v.position[0])
            .collect();
        assert_eq!(marks, vec![1.0, 1.0, 1.0, 3.0, 3.0, 3.0]);
    }

    #[test]
    fn destructible_textures_fall_back_and_the_overlay_does_not() {
        let textures = WallTextures {
            destructible_wall: None,
            destructible_edge: None,
            destroyed: None,
            ..TEXTURES
        };
        let s = LevelScene::build(
            1,
            Vec::new(),
            &[batch(0, 1, 1.0)],
            &[extra(0, true, 4)],
            &textures,
            None,
        );
        assert_eq!(
            kinds(&s)[..2],
            [
                (LevelMaterial::Wall, Some(0), Some(0)),
                (LevelMaterial::Edge, Some(1), Some(0)),
            ]
        );
    }

    #[test]
    fn overlay_has_the_edge_triangle_count_at_most() {
        for (edges, want) in [(1, 3), (3, 9), (8, 9)] {
            let s = LevelScene::build(
                1,
                Vec::new(),
                &[batch(0, 1, 1.0)],
                &[extra(0, true, edges)],
                &TEXTURES,
                None,
            );
            let d = &s.draws[1];
            assert_eq!(d.material, LevelMaterial::Destroyed);
            assert_eq!(d.range, 0..want, "{edges} edge triangles");
        }
    }

    #[test]
    fn nothing_is_drawn_without_static_walls() {
        let s = LevelScene::build(
            1,
            Vec::new(),
            &[StaticBatch::default()],
            &[extra(0, true, 4), extra(1, false, 4)],
            &TEXTURES,
            None,
        );
        assert!(s.draws.is_empty() && s.vertices.is_empty());
    }

    #[test]
    fn a_missing_texture_leaves_only_the_fill() {
        let mut b = batch(0, 1, 1.0);
        b.wall_texture = None;
        b.edge_texture = None;
        let s = LevelScene::build(1, Vec::new(), &[b], &[], &WallTextures::default(), None);
        assert_eq!(kinds(&s), vec![(LevelMaterial::Fill, None, None)]);
    }

    #[test]
    fn only_edges_are_darker() {
        assert_eq!(LevelMaterial::Edge.brightness(), 0.8);
        assert_eq!(LevelMaterial::Wall.brightness(), 1.0);
        assert_eq!(LevelMaterial::Destroyed.brightness(), 1.0);
    }
}
