// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Voronoi cells and edges with the game's additions: float end points,
//! the area variant, cell and edge records, cells from graph edges with
//! the border edges, the cell grid and the cell geometry helpers.
//!
//! Rules: `docs/specs/level-generation.md` §1 (records), §10.1 (emission
//! rounding, area variant), §10.2, §10.3. The sweep-line solver itself is
//! `abyssal_core::voronoi`.

use abyssal_core::voronoi::{Bounds, Point, Voronoi, VoronoiError};

use super::math::{DVec2, Rect, Vec2, nearly_equal, segments_intersect};

/// Index of a site in [`Geometry::sites`].
pub type SiteId = usize;
/// Index of a cell in [`Geometry::cells`].
pub type CellId = usize;
/// Index of an edge in [`Geometry::edges`].
pub type EdgeId = usize;

/// Grid bucket size in display units.
pub const GRID_CELL_SIZE: i32 = 2000;

/// A Voronoi site: a point with double coordinates and its own identity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Site {
    /// Coordinates.
    pub pos: DVec2,
    /// Already mirrored (§15.2 mirrors each site once).
    pub mirrored: bool,
}

/// Cell type (§1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellType {
    /// A wall cell (new cells are solid).
    #[default]
    Solid,
    /// Empty (used by walls that need no body triangles).
    Empty,
    /// Open water along a tunnel.
    Path,
    /// Taken out of the level.
    Removed,
}

/// A graph edge with the game's flags (§1).
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// Point 1.
    pub p1: Vec2,
    /// Point 2.
    pub p2: Vec2,
    /// Site 1.
    pub site1: Option<SiteId>,
    /// Site 2.
    pub site2: Option<SiteId>,
    /// Cell 1.
    pub cell1: Option<CellId>,
    /// Cell 2.
    pub cell2: Option<CellId>,
    /// Solid (a wall surface).
    pub solid: bool,
    /// Outside the level.
    pub outside_level: bool,
    /// Next to a cave tunnel.
    pub next_to_cave: bool,
    /// Next to the main path.
    pub next_to_main_path: bool,
    /// Next to a side path.
    pub next_to_side_path: bool,
    /// Already mirrored (§15.2 mirrors each edge once).
    pub mirrored: bool,
}

impl Edge {
    /// An edge between two points with no cells, sites or flags.
    pub fn new(p1: Vec2, p2: Vec2) -> Self {
        Self {
            p1,
            p2,
            site1: None,
            site2: None,
            cell1: None,
            cell2: None,
            solid: false,
            outside_level: false,
            next_to_cave: false,
            next_to_main_path: false,
            next_to_side_path: false,
            mirrored: false,
        }
    }

    /// The midpoint `(p1 + p2) ÷ 2`.
    pub fn centre(&self) -> Vec2 {
        (self.p1 + self.p2) * 0.5
    }

    /// Squared length in float.
    pub fn length_squared(&self) -> f32 {
        self.p1.distance_squared(self.p2)
    }

    /// `Adjacent(edge, c)`: the other cell if `c` is one of the edge's
    /// cells, else none.
    pub fn adjacent(&self, c: CellId) -> Option<CellId> {
        if self.cell1 == Some(c) {
            self.cell2
        } else if self.cell2 == Some(c) {
            self.cell1
        } else {
            None
        }
    }
}

/// A Voronoi or wall cell (§1).
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// The cell's site.
    pub site: SiteId,
    /// Ordered edge list.
    pub edges: Vec<EdgeId>,
    /// Type.
    pub cell_type: CellType,
    /// Translation (zero for grid cells; walls with a body move it).
    pub translation: Vec2,
    /// An island (§12.4).
    pub island: bool,
    /// Part of a destructible wall.
    pub destructible: bool,
    /// Damages submarines that touch it.
    pub does_damage: bool,
    /// Body vertices in display units (filled by the body stage, §18.3).
    pub body_vertices: Vec<Vec2>,
    /// The body the cell's fixtures belong to (index into
    /// `Level::bodies`), set by §18.3.
    pub body: Option<usize>,
}

impl Cell {
    fn new(site: SiteId) -> Self {
        Self {
            site,
            edges: Vec::new(),
            cell_type: CellType::Solid,
            translation: Vec2::ZERO,
            island: false,
            destructible: false,
            does_damage: false,
            body_vertices: Vec::new(),
            body: None,
        }
    }
}

/// The cell grid (§10.2, §10.4): buckets of `GRID_CELL_SIZE` px.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Grid {
    /// Buckets along x.
    pub width: usize,
    /// Buckets along y.
    pub height: usize,
    buckets: Vec<Vec<CellId>>,
}

impl Grid {
    /// An empty grid of `ceil(w ÷ size) × ceil(h ÷ size)` buckets (float
    /// division).
    pub fn new(w: i32, h: i32) -> Self {
        let size = GRID_CELL_SIZE as f32;
        let width = ((w as f32) / size).ceil().max(0.0) as usize;
        let height = ((h as f32) / size).ceil().max(0.0) as usize;
        Self {
            width,
            height,
            buckets: vec![Vec::new(); width * height],
        }
    }

    /// The bucket of a double point relative to `origin`, clamped into the
    /// grid; `None` for a grid without buckets.
    pub fn bucket_of(&self, p: DVec2, origin: (i32, i32)) -> Option<(usize, usize)> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let size = f64::from(GRID_CELL_SIZE);
        let bx = ((p.x - f64::from(origin.0)) / size).floor();
        let by = ((p.y - f64::from(origin.1)) / size).floor();
        Some((clamp_index(bx, self.width), clamp_index(by, self.height)))
    }

    /// The cells of a bucket.
    pub fn bucket(&self, x: usize, y: usize) -> &[CellId] {
        &self.buckets[x * self.height + y]
    }

    /// Appends a cell to a bucket.
    pub fn push(&mut self, x: usize, y: usize, cell: CellId) {
        self.buckets[x * self.height + y].push(cell);
    }

    /// Removes a cell from every bucket.
    pub fn remove_everywhere(&mut self, cell: CellId) {
        for b in &mut self.buckets {
            b.retain(|c| *c != cell);
        }
    }

    /// Empties every bucket.
    pub fn clear(&mut self) {
        for b in &mut self.buckets {
            b.clear();
        }
    }

    /// Every bucket's cells, x outer, y inner (§10.4 "all cells").
    pub fn all_cells(&self) -> impl Iterator<Item = CellId> + '_ {
        self.buckets.iter().flatten().copied()
    }

    /// Number of cells in all buckets.
    pub fn cell_count(&self) -> usize {
        self.buckets.iter().map(Vec::len).sum()
    }
}

fn clamp_index(v: f64, len: usize) -> usize {
    if v.is_nan() || v < 0.0 {
        0
    } else if v >= (len - 1) as f64 {
        len - 1
    } else {
        v as usize
    }
}

/// A graph edge as the game stores it: float end points (each coordinate
/// rounded from double once, §10.1 Emission) and the two sites.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatGraphEdge {
    /// Point 1.
    pub p1: Vec2,
    /// Point 2.
    pub p2: Vec2,
    /// Site 1 (arena id).
    pub site1: SiteId,
    /// Site 2 (arena id).
    pub site2: SiteId,
}

/// All sites, cells and edges of a level (one arena, so that walls, island
/// cells and grid cells can refer to each other).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Geometry {
    /// Sites.
    pub sites: Vec<Site>,
    /// Cells.
    pub cells: Vec<Cell>,
    /// Edges.
    pub edges: Vec<Edge>,
}

impl Geometry {
    /// Adds a site.
    pub fn add_site(&mut self, pos: DVec2) -> SiteId {
        self.sites.push(Site {
            pos,
            mirrored: false,
        });
        self.sites.len() - 1
    }

    /// Adds an edge.
    pub fn add_edge(&mut self, edge: Edge) -> EdgeId {
        self.edges.push(edge);
        self.edges.len() - 1
    }

    /// Adds an empty solid cell for a site.
    pub fn add_cell(&mut self, site: SiteId) -> CellId {
        self.cells.push(Cell::new(site));
        self.cells.len() - 1
    }

    /// The site coordinates of a cell.
    pub fn site_pos(&self, cell: CellId) -> DVec2 {
        self.sites[self.cells[cell].site].pos
    }

    /// The untranslated centre: the site rounded to float.
    pub fn untranslated_centre(&self, cell: CellId) -> Vec2 {
        self.site_pos(cell).to_f32()
    }

    /// The centre: site rounded to float plus the translation (§1).
    pub fn centre(&self, cell: CellId) -> Vec2 {
        self.untranslated_centre(cell) + self.cells[cell].translation
    }

    /// `Adjacent(edge, cell)`.
    pub fn adjacent(&self, edge: EdgeId, cell: CellId) -> Option<CellId> {
        self.edges[edge].adjacent(cell)
    }

    /// Bounding test with margin (§10.3): true when the point is outside.
    pub fn outside_bounds(&self, cell: CellId, p: Vec2, margin: f32) -> bool {
        let c = &self.cells[cell];
        let p = p - c.translation;
        let edges = || c.edges.iter().map(|e| &self.edges[*e]);
        edges().all(|e| e.p1.x < p.x - margin && e.p2.x < p.x - margin)
            || edges().all(|e| e.p1.y < p.y - margin && e.p2.y < p.y - margin)
            || edges().all(|e| e.p1.x > p.x + margin && e.p2.x > p.x + margin)
            || edges().all(|e| e.p1.y > p.y + margin && e.p2.y > p.y + margin)
    }

    /// Point inside a cell (§10.3).
    pub fn contains(&self, cell: CellId, p: Vec2) -> bool {
        if self.outside_bounds(cell, p, 0.0) {
            return false;
        }
        let c = &self.cells[cell];
        let local = p - c.translation;
        let centre = self.untranslated_centre(cell);
        !c.edges.iter().any(|e| {
            let e = &self.edges[*e];
            segments_intersect(local, centre, e.p1, e.p2)
        })
    }

    /// A cell from a vertex list (§10.3): one edge per consecutive pair
    /// (last → first), site = the float mean of the vertices, no cells or
    /// sites on the edges.
    pub fn cell_from_vertices(&mut self, vertices: &[Vec2]) -> CellId {
        let mut sum = Vec2::ZERO;
        for v in vertices {
            sum = sum + *v;
        }
        let mean = sum.div_scalar(vertices.len() as f32);
        let site = self.add_site(DVec2::new(f64::from(mean.x), f64::from(mean.y)));
        let cell = self.add_cell(site);
        for (i, v) in vertices.iter().enumerate() {
            let next = vertices[(i + 1) % vertices.len()];
            let e = self.add_edge(Edge::new(*v, next));
            self.cells[cell].edges.push(e);
        }
        cell
    }

    /// Runs the solver over `sites` inside `bounds` (`min_distance` 1.0
    /// for levels) and converts the edges to float graph edges whose sites
    /// are arena ids `site_base + input index` (§10.1 Emission).
    pub fn solve(
        sites: &[DVec2],
        bounds: Rect,
        site_base: SiteId,
    ) -> Result<Vec<FloatGraphEdge>, VoronoiError> {
        let pts: Vec<Point> = sites.iter().map(|s| Point::new(s.x, s.y)).collect();
        let edges = Voronoi::new(1.0).generate(
            &pts,
            Bounds {
                min_x: f64::from(bounds.x0()),
                max_x: f64::from(bounds.x1()),
                min_y: f64::from(bounds.y0()),
                max_y: f64::from(bounds.y1()),
            },
        )?;
        Ok(edges
            .iter()
            .map(|e| FloatGraphEdge {
                p1: Vec2::new(e.p1.x as f32, e.p1.y as f32),
                p2: Vec2::new(e.p2.x as f32, e.p2.y as f32),
                site1: site_base + e.site1,
                site2: site_base + e.site2,
            })
            .collect())
    }

    /// The area variant (§10.1): adds `sites` to the arena, solves them
    /// shifted by −(area.x, area.y) in the box [0, w] × [0, h] and shifts
    /// the edges back (float addition) and every site that appears in an
    /// edge back once (double). The caller's list is not changed.
    pub fn solve_area(
        &mut self,
        sites: &[DVec2],
        area: Rect,
    ) -> Result<Vec<FloatGraphEdge>, VoronoiError> {
        let (ax, ay) = (f64::from(area.x), f64::from(area.y));
        let base = self.sites.len();
        let shifted: Vec<DVec2> = sites
            .iter()
            .map(|s| DVec2::new(s.x - ax, s.y - ay))
            .collect();
        for s in &shifted {
            self.add_site(*s);
        }
        let mut edges = Self::solve(&shifted, Rect::new(0, 0, area.w, area.h), base)?;
        let offset = Vec2::new(area.x as f32, area.y as f32);
        let mut restored = vec![false; sites.len()];
        for e in &mut edges {
            e.p1 = e.p1 + offset;
            e.p2 = e.p2 + offset;
            for s in [e.site1, e.site2] {
                let i = s - base;
                if !restored[i] {
                    restored[i] = true;
                    let p = self.sites[s].pos;
                    self.sites[s].pos = DVec2::new(p.x + ax, p.y + ay);
                }
            }
        }
        Ok(edges)
    }

    /// `GraphEdgesToCells` (§10.2): cells from graph edges with `borders`
    /// as the border rectangle. Returns the cell list (creation order) and
    /// the grid.
    pub fn graph_edges_to_cells(
        &mut self,
        graph_edges: &[FloatGraphEdge],
        borders: Rect,
    ) -> (Vec<CellId>, Grid) {
        let mut grid = Grid::new(borders.w, borders.h);
        let origin = (borders.x0(), borders.y0());
        let mut cells = Vec::new();
        for ge in graph_edges {
            if ge.p1.distance_squared(ge.p2) < 0.001 {
                continue;
            }
            let mut edge = Edge::new(ge.p1, ge.p2);
            edge.site1 = Some(ge.site1);
            edge.site2 = Some(ge.site2);
            let edge_id = self.add_edge(edge);
            for site in [ge.site1, ge.site2] {
                let pos = self.sites[site].pos;
                let Some((bx, by)) = grid.bucket_of(pos, origin) else {
                    continue;
                };
                let found = grid
                    .bucket(bx, by)
                    .iter()
                    .copied()
                    .find(|c| self.cells[*c].site == site);
                let cell = match found {
                    Some(c) => c,
                    None => {
                        let c = self.add_cell(site);
                        grid.push(bx, by, c);
                        cells.push(c);
                        c
                    }
                };
                let e = &mut self.edges[edge_id];
                if e.cell1.is_none() {
                    e.cell1 = Some(cell);
                } else {
                    e.cell2 = Some(cell);
                }
                self.cells[cell].edges.push(edge_id);
            }
        }
        for &cell in &cells {
            self.add_border_edges(cell, borders);
        }
        (cells, grid)
    }

    /// §10.2 step 3 for one cell.
    fn add_border_edges(&mut self, cell: CellId, b: Rect) {
        let (x0, x1, y0, y1) = (b.x0() as f32, b.x1() as f32, b.y0() as f32, b.y1() as f32);
        let on_border = |p: Vec2| {
            nearly_equal(p.x, x0)
                || nearly_equal(p.x, x1)
                || nearly_equal(p.y, y0)
                || nearly_equal(p.y, y1)
        };
        let on_vertical = |p: Vec2| nearly_equal(p.x, x0) || nearly_equal(p.x, x1);
        let mut p1: Option<Vec2> = None;
        let mut p2: Option<Vec2> = None;
        let edges = self.cells[cell].edges.clone();
        for e in edges {
            let (a, bpt) = (self.edges[e].p1, self.edges[e].p2);
            if on_border(a) {
                match (p1, p2) {
                    (None, _) => p1 = Some(a),
                    (Some(first), None) => {
                        if a.nearly_equals(first) {
                            continue;
                        }
                        p2 = Some(a);
                    }
                    _ => {}
                }
            }
            if on_border(bpt) {
                match p1 {
                    None => p1 = Some(bpt),
                    Some(first) => {
                        if bpt.nearly_equals(first) {
                            continue;
                        }
                        p2 = Some(bpt);
                    }
                }
            }
            if let (Some(a), Some(bb)) = (p1, p2) {
                let site = self.cells[cell].site;
                let add = |from: Vec2, to: Vec2, geo: &mut Self| {
                    let mut edge = Edge::new(from, to);
                    edge.cell1 = Some(cell);
                    edge.site1 = Some(site);
                    edge.solid = true;
                    edge.outside_level = true;
                    let id = geo.add_edge(edge);
                    geo.cells[cell].edges.push(id);
                };
                if on_vertical(a) != on_vertical(bb) {
                    let centre = b.centre();
                    let corner = Vec2::new(
                        if a.x < centre.x as f32 { x0 } else { x1 },
                        if a.y < centre.y as f32 { y0 } else { y1 },
                    );
                    add(a, corner, self);
                    add(bb, corner, self);
                } else {
                    add(a, bb, self);
                }
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fge(p1: (f32, f32), p2: (f32, f32), s1: usize, s2: usize) -> FloatGraphEdge {
        FloatGraphEdge {
            p1: Vec2::new(p1.0, p1.1),
            p2: Vec2::new(p2.0, p2.1),
            site1: s1,
            site2: s2,
        }
    }

    #[test]
    fn two_sites_make_two_cells_with_border_edges() {
        let mut g = Geometry::default();
        g.add_site(DVec2::new(1000.0, 2000.0));
        g.add_site(DVec2::new(3000.0, 2000.0));
        // The bisector x = 2000 from the bottom to the top border.
        let edges = [fge((2000.0, 0.0), (2000.0, 4000.0), 0, 1)];
        let (cells, grid) = g.graph_edges_to_cells(&edges, Rect::new(0, 0, 4000, 4000));
        assert_eq!(cells.len(), 2);
        assert_eq!(grid.width, 2);
        assert_eq!(grid.cell_count(), 2);
        // Both end points on horizontal sides: one added edge p1 → p2.
        let left = &g.cells[cells[0]];
        assert_eq!(left.edges.len(), 2);
        let added = &g.edges[left.edges[1]];
        assert!(added.solid && added.outside_level);
        assert_eq!(added.cell1, Some(cells[0]));
        assert_eq!(added.cell2, None);
        assert_eq!(
            (added.p1, added.p2),
            (Vec2::new(2000.0, 0.0), Vec2::new(2000.0, 4000.0))
        );
        assert_eq!(g.adjacent(left.edges[0], cells[0]), Some(cells[1]));
    }

    #[test]
    fn corner_cell_gets_two_edges_to_the_corner() {
        let mut g = Geometry::default();
        g.add_site(DVec2::new(500.0, 500.0));
        g.add_site(DVec2::new(3000.0, 3000.0));
        // One end on the left side, one on the bottom side.
        let edges = [fge((0.0, 3500.0), (3500.0, 0.0), 0, 1)];
        let (cells, _) = g.graph_edges_to_cells(&edges, Rect::new(0, 0, 4000, 4000));
        let c = &g.cells[cells[0]];
        assert_eq!(c.edges.len(), 3);
        // p1 = (0, 3500): x < centre → x0; y ≥ centre → y1.
        let corner = Vec2::new(0.0, 4000.0);
        assert_eq!(g.edges[c.edges[1]].p2, corner);
        assert_eq!(g.edges[c.edges[2]].p1, Vec2::new(3500.0, 0.0));
        assert_eq!(g.edges[c.edges[2]].p2, corner);
    }

    #[test]
    fn zero_length_edges_are_skipped_and_equal_points_skip_the_rest() {
        let mut g = Geometry::default();
        g.add_site(DVec2::new(500.0, 500.0));
        g.add_site(DVec2::new(1500.0, 500.0));
        g.add_site(DVec2::new(500.0, 1500.0));
        let edges = [
            fge((1000.0, 0.0), (1000.0, 0.0), 0, 1),
            fge((1000.0, 0.0), (1000.0, 1000.0), 0, 1),
            fge((1000.0, 1000.0), (0.0, 1000.0), 0, 2),
        ];
        let (cells, _) = g.graph_edges_to_cells(&edges, Rect::new(0, 0, 2000, 2000));
        // No cell for the skipped edge's sites is made first: cell order
        // follows the second edge.
        assert_eq!(g.cells[cells[0]].site, 0);
        assert_eq!(g.cells[cells[1]].site, 1);
        assert_eq!(g.edges.len(), 2 + 2);
        // Cell 0: p1 = (1000, 0) from edge 1, p2 = (0, 1000) from edge 2's
        // point 2; one is on a vertical side → two corner edges.
        assert_eq!(g.cells[cells[0]].edges.len(), 4);
    }

    #[test]
    fn point_inside_and_vertex_cells() {
        let mut g = Geometry::default();
        let sq = [
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(10.0, 10.0),
            Vec2::new(0.0, 10.0),
        ];
        let c = g.cell_from_vertices(&sq);
        assert_eq!(g.site_pos(c), DVec2::new(5.0, 5.0));
        assert!(g.contains(c, Vec2::new(2.0, 3.0)));
        assert!(!g.contains(c, Vec2::new(12.0, 3.0)));
        g.cells[c].translation = Vec2::new(100.0, 0.0);
        assert!(g.contains(c, Vec2::new(102.0, 3.0)));
        assert!(!g.contains(c, Vec2::new(2.0, 3.0)));
        assert!(g.edges[g.cells[c].edges[0]].cell1.is_none());
    }

    #[test]
    fn area_variant_shifts_back_and_keeps_input() {
        let mut g = Geometry::default();
        let sites = vec![
            DVec2::new(10_200.0, 5_100.0),
            DVec2::new(10_700.0, 5_150.0),
            DVec2::new(10_450.0, 5_600.0),
        ];
        let copy = sites.clone();
        let area = Rect::new(10_000, 5_000, 1000, 1000);
        let edges = g.solve_area(&sites, area).unwrap();
        assert_eq!(sites, copy);
        assert!(!edges.is_empty());
        for (i, s) in sites.iter().enumerate() {
            assert_eq!(g.sites[i].pos, *s);
        }
        for e in &edges {
            for p in [e.p1, e.p2] {
                assert!(p.x >= 10_000.0 && p.x <= 11_000.0, "{p:?}");
                assert!(p.y >= 5_000.0 && p.y <= 6_000.0, "{p:?}");
            }
        }
    }
}
