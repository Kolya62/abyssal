// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The map's background tiles and the fog of war over them.
//!
//! Rules: `docs/specs/campaign-ui/01-campaign-map.md` §4.

use super::model::MapModel;

/// The tile grid with its fog.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Tiles {
    /// Tile size in map units.
    pub size: [f32; 2],
    /// Columns and rows.
    pub count: [usize; 2],
    /// Discovered tiles, column by column.
    clear: Vec<bool>,
    /// Per location: it lies under fog.
    hidden: Vec<bool>,
}

impl Tiles {
    /// The grid over the model's map (§4.1), cleared around the start, the
    /// visited locations and `extra` ones (§4.2).
    pub fn new(size: [f32; 2], model: &MapModel, extra: &[usize]) -> Self {
        let n = |k: usize| {
            if size[k] > 0.0 {
                ((model.size[k] / size[k]).ceil() as usize).max(1)
            } else {
                1
            }
        };
        let count = [n(0), n(1)];
        let mut out = Self {
            size: size.map(|s| if s > 0.0 { s } else { f32::MAX }),
            count,
            clear: vec![false; count[0] * count[1]],
            hidden: Vec::new(),
        };
        let visited = model
            .locations
            .iter()
            .enumerate()
            .filter(|(_, l)| l.visited)
            .map(|(i, _)| i);
        for l in model
            .start
            .into_iter()
            .chain(visited)
            .chain(extra.iter().copied())
        {
            out.clear_around(model, l);
        }
        out.hidden = model
            .locations
            .iter()
            .map(|l| {
                let at = [0, 1].map(|k| {
                    let i = (l.position[k] / out.size[k]).floor().max(0.0) as usize;
                    i.min(count[k] - 1)
                });
                !out.is_clear(at)
            })
            .collect();
        out
    }

    fn is_clear(&self, [x, y]: [usize; 2]) -> bool {
        self.clear
            .get(x * self.count[1] + y)
            .copied()
            .unwrap_or(false)
    }

    fn clear_at(&mut self, p: [f32; 2]) {
        let range = |k: usize| {
            let at = p[k] / self.size[k];
            let first = (at - 0.25).floor().max(0.0) as usize;
            // One past the last tile; none left of the map.
            let end = ((at + 0.25).floor() + 1.0).max(0.0) as usize;
            first..end.min(self.count[k])
        };
        let (columns, rows) = (range(0), range(1));
        for x in columns {
            for y in rows.clone() {
                self.clear[x * self.count[1] + y] = true;
            }
        }
    }

    /// Clears the tiles of a location and of its neighbours.
    fn clear_around(&mut self, model: &MapModel, location: usize) {
        let neighbours = model
            .connections
            .iter()
            .filter(|c| c.ends.contains(&location))
            .flat_map(|c| c.ends);
        for l in std::iter::once(location).chain(neighbours) {
            if let Some(l) = model.locations.get(l) {
                self.clear_at(l.position);
            }
        }
    }

    /// A location lies under fog.
    pub fn in_fog(&self, location: usize) -> bool {
        self.hidden.get(location).copied().unwrap_or(false)
    }

    /// The cell drawn at grid position (x, y), which may lie outside the
    /// grid, and whether fog covers it (§5.1).
    pub fn cell(&self, x: i32, y: i32) -> ([usize; 2], bool) {
        let wrap = |v: i32, n: usize| v.unsigned_abs() as usize % n.max(1);
        let cell = [wrap(x, self.count[0]), wrap(y, self.count[1])];
        let inside =
            x >= 0 && y >= 0 && (x as usize) < self.count[0] && (y as usize) < self.count[1];
        (cell, !(inside && self.is_clear(cell)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::{ConnectionModel, LocationModel};
    use super::*;

    /// Locations in a line, each linked to the next.
    fn model(at: &[[f32; 2]]) -> MapModel {
        MapModel {
            size: [1000.0, 250.0],
            locations: at
                .iter()
                .map(|&position| LocationModel {
                    position,
                    ..LocationModel::default()
                })
                .collect(),
            connections: (1..at.len())
                .map(|i| ConnectionModel {
                    ends: [i - 1, i],
                    ..ConnectionModel::default()
                })
                .collect(),
            start: Some(0),
            ..MapModel::default()
        }
    }

    fn cleared(t: &Tiles) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for x in 0..t.count[0] {
            for y in 0..t.count[1] {
                if t.is_clear([x, y]) {
                    out.push((x, y));
                }
            }
        }
        out
    }

    #[test]
    fn the_start_and_its_neighbours_are_clear() {
        let m = model(&[[50.0, 50.0], [150.0, 180.0], [350.0, 50.0], [550.0, 50.0]]);
        let t = Tiles::new([100.0, 100.0], &m, &[]);
        assert_eq!(t.count, [10, 3]);
        // The second one is near its tile's lower edge; the neighbour's
        // neighbour stays hidden.
        assert_eq!(cleared(&t), [(0, 0), (1, 1), (1, 2)]);
        let fog: Vec<bool> = (0..4).map(|i| t.in_fog(i)).collect();
        assert_eq!(fog, [false, false, true, true]);
    }

    #[test]
    fn visited_and_reached_locations_clear_the_fog() {
        let mut m = model(&[[50.0, 50.0], [150.0, 50.0], [350.0, 50.0], [550.0, 50.0]]);
        m.locations[1].visited = true;
        let t = Tiles::new([100.0, 100.0], &m, &[]);
        assert!(!t.in_fog(2) && t.in_fog(3));
        // Being discovered alone does not.
        m.locations[3].discovered = true;
        assert!(Tiles::new([100.0, 100.0], &m, &[]).in_fog(3));
        assert!(!Tiles::new([100.0, 100.0], &m, &[3]).in_fog(3));
    }

    #[test]
    fn tiles_at_the_map_edge() {
        let m = model(&[[0.0, 249.0], [999.0, 0.0]]);
        let t = Tiles::new([100.0, 100.0], &m, &[]);
        // Just past the edge there is nothing to clear.
        assert_eq!(cleared(&t), [(0, 2), (9, 0)]);
    }

    #[test]
    fn beyond_the_map_the_tiles_repeat_under_fog() {
        let m = model(&[[50.0, 50.0]]);
        let t = Tiles::new([100.0, 100.0], &m, &[]);
        assert_eq!(t.cell(0, 0), ([0, 0], false));
        assert_eq!(t.cell(1, 0), ([1, 0], true));
        assert_eq!(t.cell(-1, 0), ([1, 0], true));
        assert_eq!(t.cell(10, -3), ([0, 0], true));
    }
}
