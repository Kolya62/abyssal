// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Paint and dirt on the back walls of hulls: a colour and a strength for
//! every 16 px cell.
//!
//! Rules: `docs/specs/decals.md` §12.

use abyssal_core::perlin::noise_map;
use abyssal_xml::color::{from_unit, parse_color_or_white};
use abyssal_xml::format::{float_s, parse_float_any};
use bevy_ecs::prelude::{Component, World};

use super::decals::{HullDecals, MAX_DECALS_PER_HULL, SECTION_SIZE};
use super::net::stains::NetPaint;
use super::{EntityIndex, EntityOrder, HullState, Simulation};
use crate::{EntityId, EntityKind};

// Matches original behaviour (§12.1–§12.4).
const MAX_STRENGTH: f32 = 0.7;
const DIRT: [[f32; 4]; 2] = [[10.0, 10.0, 10.0, 100.0], [54.0, 57.0, 28.0, 200.0]];
/// Strength from which a cell is drawn and (above it) saved.
const VISIBLE: f32 = 0.01;
/// Spread of the drawn sprites around the cell centres (px).
const SCATTER: f32 = 15.0;

/// One cell.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cell {
    /// Not clamped: a strong stroke overshoots, as in the original.
    mix: [f32; 4],
    color: [u8; 4],
    strength: f32,
}

impl Cell {
    fn new(color: [u8; 4]) -> Self {
        Self {
            mix: color.map(|c| f32::from(c) / 255.0),
            color,
            strength: 0.0,
        }
    }

    fn add(&mut self, amount: f32) {
        self.strength = (self.strength + amount).clamp(0.0, MAX_STRENGTH);
    }
}

/// The painted cells of a hull; empty while nothing was ever painted.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct HullPaint {
    columns: usize,
    cells: Vec<Cell>,
}

/// The two noise values of a cell (§12.1).
fn noise(column: usize, row: usize) -> [f32; 2] {
    let x = (column as i32 * SECTION_SIZE) as f32 / 1000.0;
    let y = -(row as i32 * SECTION_SIZE) as f32 / 1000.0;
    let map = noise_map();
    [map.sample(x, y), map.sample(y + 0.5, x + 0.5)]
}

/// The colour of dirt in a cell.
fn dirt(column: usize, row: usize) -> [u8; 4] {
    let t = noise(column, row)[0];
    std::array::from_fn(|i| (DIRT[0][i] + (DIRT[1][i] - DIRT[0][i]) * t) as u8)
}

impl HullPaint {
    fn fill(&mut self, width: i32, height: i32) {
        if !self.cells.is_empty() {
            return;
        }
        let columns = (width / SECTION_SIZE).max(0) as usize;
        let rows = (height / SECTION_SIZE).max(0) as usize;
        self.columns = columns;
        self.cells = (0..rows)
            .flat_map(|r| (0..columns).map(move |c| Cell::new(dirt(c, r))))
            .collect();
    }

    /// Paints a cell (§12.2).
    fn paint(&mut self, section: usize, color: [u8; 4], strength: f32) {
        let Some(c) = self.cells.get_mut(section) else {
            return;
        };
        if c.color != color {
            let k = strength / (c.strength * c.strength).max(0.001) * 0.1;
            for (m, to) in c.mix.iter_mut().zip(color) {
                *m += (f32::from(to) / 255.0 - *m) * k;
            }
            c.color = from_unit(c.mix);
        }
        c.add(strength);
    }

    /// The paint of a cell; `None` if there is no such cell.
    pub(crate) fn cell(&self, section: usize) -> Option<NetPaint> {
        self.cells.get(section).map(|c| NetPaint {
            color: c.color,
            strength: c.strength,
        })
    }

    /// Takes paint or dirt off a cell (`v` < 0, §8.1 step 2).
    pub(crate) fn clean(&mut self, section: usize, v: f32) {
        if let Some(c) = self.cells.get_mut(section) {
            c.add(v);
        }
    }

    /// Dirt settles everywhere, more of it further down.
    fn soil(&mut self, amount: f32) {
        let last = self.cells.len().saturating_sub(1) / self.columns.max(1);
        for i in 0..self.cells.len() {
            let (column, row) = (i % self.columns, i / self.columns);
            let part = row as f32 / last.max(1) as f32;
            self.paint(i, dirt(column, row), amount * part);
        }
    }

    /// Reads the saved attribute (§12.4); false when a cell does not exist.
    fn load(&mut self, text: &str) -> bool {
        let mut fits = true;
        for part in text.split(';') {
            let fields: Vec<&str> = part.split(':').collect();
            let [index, color, strength] = fields[..] else {
                continue;
            };
            let (Ok(i), Some(s)) = (index.trim().parse::<usize>(), parse_float_any(strength))
            else {
                continue;
            };
            match self.cells.get_mut(i) {
                Some(c) if s.is_finite() => {
                    *c = Cell::new(parse_color_or_white(color));
                    c.add(s);
                }
                Some(_) => {}
                None => fits = false,
            }
        }
        fits
    }

    /// The attribute as saved (§12.4).
    fn save(&self) -> String {
        let cells: Vec<String> = self
            .cells
            .iter()
            .enumerate()
            .filter(|(_, c)| c.strength > VISIBLE)
            .map(|(i, c)| {
                let [r, g, b, a] = c.color;
                format!("{i}:{r},{g},{b},{a}:{}", float_s(c.strength))
            })
            .collect();
        cells.join(";")
    }
}

/// Makes a cell of a hull what another machine has.
pub(crate) fn set(
    world: &mut World,
    hull: bevy_ecs::prelude::Entity,
    section: usize,
    told: NetPaint,
) {
    // Creates the cells.
    paint(world, hull, &[], [0; 4], 0.0);
    if let Some(mut p) = world.get_mut::<HullPaint>(hull)
        && let Some(c) = p.cells.get_mut(section)
    {
        *c = Cell::new(told.color);
        if told.strength.is_finite() {
            c.add(told.strength);
        }
    }
}

/// Paints cells of a hull, or cleans them with a negative `strength` and no
/// colour.
pub(crate) fn paint(
    world: &mut World,
    hull: bevy_ecs::prelude::Entity,
    sections: &[usize],
    color: [u8; 4],
    strength: f32,
) {
    let Some(rect) = world.get::<HullState>(hull).map(|h| h.rect) else {
        return;
    };
    if world.get::<HullPaint>(hull).is_none() {
        world.entity_mut(hull).insert(HullPaint::default());
    }
    if let Some(mut p) = world.get_mut::<HullPaint>(hull) {
        p.fill(rect.w, rect.h);
        for &s in sections {
            p.paint(s, color, strength);
        }
    }
}

/// Reads the paint of saved hulls.
pub(crate) fn build(world: &mut World, records: &crate::World) {
    let entities = records.submarines.iter().flat_map(|s| &s.entities);
    for e in entities {
        let EntityKind::Hull(h) = &e.kind else {
            continue;
        };
        if h.paint.is_empty() {
            continue;
        }
        let Some(hull) = world.resource::<EntityIndex>().get(e.id) else {
            continue;
        };
        let mut p = HullPaint::default();
        p.fill(e.rect.w, e.rect.h);
        if !p.load(&h.paint) {
            tracing::warn!("hull {}: painted cells outside the hull", e.id.0);
        }
        world.entity_mut(hull).insert(p);
    }
}

/// One painted cell to draw (§12.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaintedCell {
    /// Submarine index.
    pub sub: usize,
    /// Centre of the cell (sub-local px, Y up).
    pub center: [f32; 2],
    /// Offset of the grime sprite from it.
    pub scatter: [f32; 2],
    /// Number of the cell: picks the grime sprite.
    pub index: usize,
    /// Colour with the strength applied.
    pub color: [u8; 4],
}

impl Simulation {
    /// Makes a room dirtier by this much (1: as dirty as can be) at the
    /// floor, less above it.
    pub fn soil_hull(&mut self, hull: EntityId, amount: f32) {
        let world = self.world_mut();
        let Some(e) = world.resource::<EntityIndex>().get(hull) else {
            return;
        };
        let Some(rect) = world.get::<HullState>(e).map(|h| h.rect) else {
            return;
        };
        let mut paint = world.entity_mut(e).take::<HullPaint>().unwrap_or_default();
        paint.fill(rect.w, rect.h);
        paint.soil(amount);
        world.entity_mut(e).insert(paint);
    }

    /// How dirty a room is: its walls on average (0-1) and its stains
    /// (0-0.5).
    pub fn hull_dirt(&self, hull: EntityId) -> f32 {
        let world = self.world();
        let Some(e) = world.resource::<EntityIndex>().get(hull) else {
            return 0.0;
        };
        let average = world.get::<HullPaint>(e).map_or(0.0, |p| {
            // Painted walls do not count, however dirty the paint is.
            let cells = p.cells.iter().enumerate();
            let dirty = cells.filter(|(i, c)| c.color == dirt(i % p.columns, i / p.columns));
            let sum: f32 = dirty.map(|(_, c)| c.strength / MAX_STRENGTH).sum();
            sum / p.cells.len().max(1) as f32
        });
        let stains = world.get::<HullDecals>(e).map_or(0, |d| d.list.len());
        average + stains as f32 / (MAX_DECALS_PER_HULL * 2) as f32
    }

    /// The painted cells of all hulls.
    pub fn painted_cells(&self) -> Vec<PaintedCell> {
        let world = self.world();
        let Some(order) = world.get_resource::<EntityOrder>() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for &e in &order.hulls {
            let (Some(p), Some(h)) = (world.get::<HullPaint>(e), world.get::<HullState>(e)) else {
                continue;
            };
            for (index, c) in p.cells.iter().enumerate() {
                if c.strength < VISIBLE || c.color[3] == 0 {
                    continue;
                }
                let (column, row) = (index % p.columns.max(1), index / p.columns.max(1));
                let half = SECTION_SIZE as f32 / 2.0;
                let [nx, ny] = noise(column, row);
                out.push(PaintedCell {
                    sub: h.sub,
                    center: [
                        h.rect.x as f32 + (column as i32 * SECTION_SIZE) as f32 + half,
                        h.rect.y as f32 - (row as i32 * SECTION_SIZE) as f32 - half,
                    ],
                    // The original adds it in a frame with Y down.
                    scatter: [(nx - 0.5) * SCATTER, (0.5 - ny) * SCATTER],
                    index,
                    color: c.color.map(|v| (f32::from(v) * c.strength) as u8),
                });
            }
        }
        out
    }

    /// The paint of a hull as its saved attribute.
    pub(crate) fn save_hull_paint(&self, hull: EntityId) -> String {
        let world = self.world();
        world
            .resource::<EntityIndex>()
            .get(hull)
            .and_then(|e| world.get::<HullPaint>(e))
            .map(HullPaint::save)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hull() -> HullPaint {
        let mut p = HullPaint::default();
        p.fill(50, 40);
        p
    }

    #[test]
    fn a_hull_has_a_cell_for_every_whole_16_px() {
        let p = hull();
        assert_eq!((p.columns, p.cells.len()), (3, 6));
        assert!(p.cells.iter().all(|c| c.strength == 0.0));
        for c in &p.cells {
            assert!((10..=54).contains(&c.color[0]) && (100..=200).contains(&c.color[3]));
        }
    }

    #[test]
    fn paint_covers_a_clean_cell_at_once_and_a_painted_one_slowly() {
        let (red, blue) = ([128, 0, 0, 180], [0, 0, 128, 180]);
        let mut p = hull();
        // At the lowest strength the colour changes by 0.01 / 0.001 × 0.1.
        p.paint(1, red, 0.01);
        assert_eq!(p.cells[1].color, red);
        assert!((p.cells[1].strength - 0.01).abs() < 1e-6);
        for _ in 0..200 {
            p.paint(1, red, 0.01);
        }
        assert_eq!(p.cells[1].strength, MAX_STRENGTH);
        p.paint(1, blue, 0.01);
        let c = p.cells[1].color;
        assert!(c[0] > 120 && c[2] < 5, "{c:?}");
        // Cleaning keeps the colour and stops at zero.
        p.clean(1, -0.5);
        assert!((p.cells[1].strength - 0.2).abs() < 1e-6);
        p.clean(1, -100.0);
        assert_eq!(p.cells[1].strength, 0.0);
    }

    #[test]
    fn paint_survives_saving() {
        let mut p = hull();
        assert!(p.load("1:128,0,0,180:0.5;4:1,2,3,4:0.25;x;2:1,1,1,1:0.005"));
        assert_eq!(p.save(), "1:128,0,0,180:0.5;4:1,2,3,4:0.25");
        assert!(!p.load("6:1,2,3,4:0.5"), "there is no cell 6");
    }
}
