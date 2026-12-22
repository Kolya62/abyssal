// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wall bodies and render triangles (stage 16, second half): the batches,
//! `GeneratePolygons` for batches and extra walls, the edge clean-up after
//! the bodies, the barriers and the sea floor wall.
//!
//! Rules: `docs/specs/level-generation.md` §18.3, §18.4, §18.6, §22 (and
//! §16.2, §17, §20 for the extra walls that use the same body builder).
//! The bodies are descriptions ([`LevelBodySpec`]); `abyssal-sim`'s
//! `PhysicsScene::add_level_body` creates them in a physics world.

use abyssal_sim::level_bodies::{
    BOTTOM_BARRIER, LEVEL_CELL_TAG, LEVEL_WALL_TAG, LevelBodySpec, LevelFixtureSpec, LevelShape,
    TOP_BARRIER,
};

use super::generate::Gen;
use super::graph::{CellId, CellType};
use super::math::{Vec2, compare_ccw, cross};
use super::{CaveId, ExtraWall, ExtraWallKind, Level, WallBody};

/// Index of a body in [`Level::bodies`].
pub type BodyId = usize;

/// Fixture density of wall cells (§18.3 step 5).
pub const WALL_DENSITY: f32 = 5.0;
/// Depth of the sea floor wall quads (§22).
pub const SEA_FLOOR_WALL_DEPTH: f32 = 2000.0;

/// One body batch of the level walls (§18.3).
#[derive(Debug, Clone, PartialEq)]
pub struct WallBatch {
    /// The cave whose wall cells this batch holds (`None` = the main
    /// batch).
    pub cave: Option<CaveId>,
    /// Cells that got vertices, in batch order.
    pub cells: Vec<CellId>,
    /// The batch body.
    pub body: BodyId,
    /// Render triangles in display units (cell processing order), for the
    /// solid fill mesh (§19.1 item 3).
    pub triangles: Vec<[Vec2; 3]>,
}

/// The output of `GeneratePolygons` for one list of cells.
pub(super) struct Polygons {
    /// The body description.
    pub body: LevelBodySpec,
    /// The cells that got at least three vertices, in list order.
    pub cells: Vec<CellId>,
    /// Render triangles (display units, cell-local for translated cells).
    pub triangles: Vec<[Vec2; 3]>,
}

/// Vertices of a cell for its body (§18.3 step 1): edges with squared
/// length ≥ 0.01, each end point unless a collected vertex lies within 1.
fn cell_vertices(level: &Level, cell: CellId) -> Vec<Vec2> {
    let geo = &level.geometry;
    let mut out: Vec<Vec2> = Vec::new();
    for &e in &geo.cells[cell].edges {
        let e = &geo.edges[e];
        if e.length_squared() < 0.01 {
            continue;
        }
        for p in [e.p1, e.p2] {
            if !out.iter().any(|v| v.distance_squared(p) < 1.0) {
                out.push(p);
            }
        }
    }
    out
}

/// Sorts points counter-clockwise around `c` (§18.6; a total order for
/// distinct points).
pub fn sort_ccw(points: &mut [Vec2], c: Vec2) {
    points.sort_by(|a, b| compare_ccw(*a, *b, c).cmp(&0));
}

/// A fan (centre, vᵢ, vᵢ₊₁) including the wrap-around.
pub(super) fn fan(points: &[Vec2], c: Vec2) -> Vec<[Vec2; 3]> {
    (0..points.len())
        .map(|i| [c, points[i], points[(i + 1) % points.len()]])
        .collect()
}

/// `GeneratePolygons` (§18.3) for `cells`: one static Level body at
/// `position` (sim units), cells processed from last to first. Sets each
/// kept non-empty cell's body to `body_id` and its body vertices.
pub(super) fn generate_polygons(
    level: &mut Level,
    cells: &[CellId],
    position: Vec2,
    user_data: u64,
    body_id: BodyId,
) -> Polygons {
    let mut body = LevelBodySpec::new_static([position.x, position.y], user_data);
    body.allow_sleep = false;
    let mut kept = vec![true; cells.len()];
    let mut triangles = Vec::new();
    for (k, &cell) in cells.iter().enumerate().rev() {
        let verts = cell_vertices(level, cell);
        if verts.len() < 3 {
            kept[k] = false;
            continue;
        }
        let centre = level.geometry.untranslated_centre(cell);
        let mut sorted = verts.clone();
        sort_ccw(&mut sorted, centre);
        triangles.extend(fan(&sorted, centre));
        let sim_centre = centre * 0.01;
        let mut sim: Vec<Vec2> = verts.iter().map(|v| *v * 0.01).collect();
        sort_ccw(&mut sim, sim_centre);
        level.geometry.cells[cell].body_vertices = verts;
        if level.geometry.cells[cell].cell_type == CellType::Empty {
            continue;
        }
        for [a, b, c] in fan(&sim, sim_centre) {
            let area = cross(b - a, c - a).abs() / 2.0;
            if area < 1.0 {
                continue;
            }
            body.fixtures.push(LevelFixtureSpec {
                shape: LevelShape::Polygon(vec![[a.x, a.y], [b.x, b.y], [c.x, c.y]]),
                density: WALL_DENSITY,
                user_data: LEVEL_CELL_TAG | cell as u64,
            });
        }
        if user_data & LEVEL_CELL_TAG != 0 {
            body.user_data = LEVEL_CELL_TAG | cell as u64;
        }
        level.geometry.cells[cell].body = Some(body_id);
    }
    let cells = cells
        .iter()
        .zip(kept)
        .filter(|(_, k)| *k)
        .map(|(c, _)| *c)
        .collect();
    Polygons {
        body,
        cells,
        triangles,
    }
}

impl Gen<'_, '_> {
    /// The batches of §18.3: the main batch, then one per cave (client
    /// form) or one batch only (server form); a cell claimed by a cave
    /// batch leaves every earlier batch; empty batches are dropped.
    fn batches(&self) -> Vec<(Option<CaveId>, Vec<CellId>)> {
        let lvl = &self.level;
        let mut batches: Vec<(Option<CaveId>, Vec<CellId>)> = vec![(None, lvl.solid_cells.clone())];
        if self.input.client {
            for (cave_id, cave) in lvl.caves.iter().enumerate() {
                let mut cells: Vec<CellId> = Vec::new();
                for &t in &cave.tunnels {
                    for &c in &lvl.tunnels[t].cells {
                        for &e in &lvl.geometry.cells[c].edges {
                            let e = &lvl.geometry.edges[e];
                            if !e.next_to_cave {
                                continue;
                            }
                            for side in [e.cell1, e.cell2].into_iter().flatten() {
                                if lvl.geometry.cells[side].cell_type == CellType::Solid
                                    && !cells.contains(&side)
                                {
                                    cells.push(side);
                                }
                            }
                        }
                    }
                }
                for (_, earlier) in &mut batches {
                    earlier.retain(|c| !cells.contains(c));
                }
                batches.push((Some(cave_id), cells));
            }
        }
        batches.retain(|(_, cells)| !cells.is_empty());
        batches
    }

    /// §18.3 and §18.4: the wall batch bodies and the edge clean-up.
    pub(super) fn wall_bodies(&mut self) {
        for (cave, cells) in self.batches() {
            let id = self.level.bodies.len();
            let polys = generate_polygons(&mut self.level, &cells, Vec2::ZERO, LEVEL_CELL_TAG, id);
            self.level.bodies.push(polys.body);
            self.level.batches.push(WallBatch {
                cave,
                cells: polys.cells,
                body: id,
                triangles: polys.triangles,
            });
        }
        // §18.4
        let lvl = &mut self.level;
        for &c in &lvl.solid_cells {
            let centre = lvl.geometry.untranslated_centre(c);
            for k in 0..lvl.geometry.cells[c].edges.len() {
                let e = lvl.geometry.cells[c].edges[k];
                for slot in 0..2 {
                    let other = if slot == 0 {
                        lvl.geometry.edges[e].cell1
                    } else {
                        lvl.geometry.edges[e].cell2
                    };
                    if let Some(o) = other {
                        let oc = &lvl.geometry.cells[o];
                        if oc.body.is_none() && oc.cell_type != CellType::Empty {
                            if slot == 0 {
                                lvl.geometry.edges[e].cell1 = None;
                            } else {
                                lvl.geometry.edges[e].cell2 = None;
                            }
                        }
                    }
                }
                let edge = &mut lvl.geometry.edges[e];
                if compare_ccw(edge.p1, edge.p2, centre) == -1 {
                    std::mem::swap(&mut edge.p1, &mut edge.p2);
                }
            }
        }
    }

    /// Builds the body of an extra wall (its cells in cell-local
    /// coordinates, the body at the wall position) and appends the wall.
    /// Returns the wall index.
    pub(super) fn add_extra_wall(&mut self, mut wall: ExtraWall) -> usize {
        let index = self.level.extra_walls.len();
        let id = self.level.bodies.len();
        let cells = wall.cells.clone();
        let polys = generate_polygons(
            &mut self.level,
            &cells,
            wall.body.position,
            LEVEL_WALL_TAG | index as u64,
            id,
        );
        let mut body = polys.body;
        apply_wall_body(&mut body, &wall.body);
        if let Some(d) = &mut wall.destructible
            && d.max_health <= 0.0
        {
            // §24.2: health from the static body's mass, clamped.
            d.max_health = (body.fixture_mass() * 0.5).clamp(50.0, 1000.0);
        }
        self.level.bodies.push(body);
        wall.body_id = Some(id);
        wall.triangles = polys.triangles;
        if wall.damage_on_touch > 0.0 {
            for &c in &wall.cells {
                self.level.geometry.cells[c].does_damage = true;
            }
        }
        self.level.extra_walls.push(wall);
        index
    }

    /// §22: the top barrier, the sea floor wall and the bottom barrier.
    pub(super) fn barriers(&mut self) {
        let (w, h) = (self.level.width as f32, self.level.height as f32);
        let mut top = LevelBodySpec::new_static([0.0, h * 0.01], TOP_BARRIER);
        top.fixtures.push(LevelFixtureSpec {
            shape: LevelShape::Edge([0.0, 0.0], [w * 0.01, 0.0]),
            density: 0.0,
            user_data: TOP_BARRIER,
        });
        self.level.top_barrier = Some(self.level.bodies.len());
        self.level.bodies.push(top);

        let floor = self.level.sea_floor.points.clone();
        let mut cells: Vec<CellId> = Vec::new();
        for (i, pair) in floor.windows(2).enumerate() {
            let (a, b) = (pair[0].to_vec2(), pair[1].to_vec2());
            let down = Vec2::new(0.0, -SEA_FLOOR_WALL_DEPTH);
            let cell = self
                .level
                .geometry
                .cell_from_vertices(&[a, b, b + down, a + down]);
            let edges = self.level.geometry.cells[cell].edges.clone();
            for (k, &e) in edges.iter().enumerate() {
                let edge = &mut self.level.geometry.edges[e];
                edge.cell1 = Some(cell);
                edge.solid = k == 0;
            }
            // Matches original behaviour: only from the third cell on (i > 1)
            // are the side edges linked to the previous cell.
            if i > 1
                && let Some(&prev) = cells.last()
            {
                let left = edges[3];
                let prev_right = self.level.geometry.cells[prev].edges[1];
                self.level.geometry.edges[left].cell2 = Some(prev);
                self.level.geometry.edges[prev_right].cell2 = Some(cell);
            }
            cells.push(cell);
        }
        if !cells.is_empty() {
            let wall = ExtraWall {
                kind: ExtraWallKind::SeaFloor,
                cells,
                vertices: Vec::new(),
                body: WallBody {
                    position: Vec2::ZERO,
                    is_static: true,
                    fixed_rotation: false,
                    linear_damping: 0.0,
                    ignore_gravity: false,
                    mass_scale: 1.0,
                },
                destructible: None,
                move_amount: Vec2::ZERO,
                move_speed: 0.0,
                damage_on_touch: 0.0,
                body_id: None,
                triangles: Vec::new(),
                mesh: None,
            };
            let index = self.add_extra_wall(wall);
            self.level.sea_floor_wall = Some(index);
        }

        let mut bottom = LevelBodySpec::new_static(
            [0.0, self.level.sea_floor.bottom_pos as f32 * 0.01],
            BOTTOM_BARRIER,
        );
        bottom.fixtures.push(LevelFixtureSpec {
            shape: LevelShape::Edge([0.0, 0.0], [w * 0.01, 0.0]),
            density: 0.0,
            user_data: BOTTOM_BARRIER,
        });
        self.level.bottom_barrier = Some(self.level.bodies.len());
        self.level.bodies.push(bottom);
    }
}

/// Applies an extra wall's body setup to its body description.
fn apply_wall_body(body: &mut LevelBodySpec, setup: &WallBody) {
    body.position = [setup.position.x, setup.position.y];
    body.dynamic = !setup.is_static;
    body.fixed_rotation = setup.fixed_rotation;
    body.linear_damping = setup.linear_damping;
    body.ignore_gravity = setup.ignore_gravity;
    body.mass_scale = setup.mass_scale;
    // Extra wall bodies may sleep (only the batch bodies may not, §18.3).
    body.allow_sleep = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ccw_sort_and_fan() {
        let c = Vec2::new(0.0, 0.0);
        let mut pts = vec![
            Vec2::new(1.0, 1.0),
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
            Vec2::new(-1.0, 1.0),
        ];
        sort_ccw(&mut pts, c);
        // Counter-clockwise order: the negated clockwise comparison.
        for w in pts.windows(2) {
            assert_eq!(compare_ccw(w[0], w[1], c), -1, "{pts:?}");
        }
        let f = fan(&pts, c);
        assert_eq!(f.len(), 4);
        assert_eq!(f[3][2], pts[0]);
    }
}
