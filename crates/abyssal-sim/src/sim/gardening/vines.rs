// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The vine grid of a plant: how it branches, what each tile looks like,
//! flowers and leaves, and how a tile grows into view.
//! Rules: `docs/specs/growables.md` §7, §14.3.

use std::sync::Arc;

use abyssal_content::prefabs::gardening::PlantProps;
use abyssal_core::random::{self, GameRng};
use abyssal_xml::Element;

use crate::sim::ballast_flora::{
    BOTTOM, CROSS_JUNCTION, Foliage, LEFT, RIGHT, SIDES, STEM, TOP, opposite,
};
use crate::sim::inventory::nearly_equal;

// Matches original behaviour: attempts after which a tile gives up (§7.3).
const MAX_FAILED: i32 = 8;
/// Visual growth of a tile with its flower and leaf (§14.3).
pub const GROWN: f32 = 2.0;
/// How fast dead flowers and leaves shrink (per second).
const WITHERING: f32 = 0.25;

/// One tile of a plant (§1).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Vine {
    /// Position relative to the plant's place (px, Y up).
    pub position: [f32; 2],
    /// Tile type (§7.5).
    pub tile: u8,
    /// Sides connected to a neighbour.
    pub sides: u8,
    /// Sides nothing can grow from.
    pub blocked: u8,
    /// Failed attempts to branch.
    pub failed: i32,
    /// Flower.
    pub flower: Foliage,
    /// Leaf.
    pub leaf: Foliage,
    /// Visual growth 0…2.
    pub step: f32,
    /// Scale of the vine.
    pub vine_scale: f32,
    /// Scale of flower and leaf.
    pub flower_scale: f32,
    /// Offset while it grows out of its parent (px, Y up).
    pub offset: [f32; 2],
    /// Seconds until it withers once dead.
    pub wither_delay: f32,
    /// The element it was loaded from.
    pub(super) source: Option<Arc<Element>>,
}

impl Vine {
    /// The first tile of a plant.
    pub fn stem() -> Self {
        Self {
            tile: STEM,
            blocked: BOTTOM | LEFT | RIGHT,
            ..Self::default()
        }
    }

    fn free(&self) -> u8 {
        !(self.sides | self.blocked) & (TOP | LEFT | BOTTOM | RIGHT)
    }

    /// Sets the visual growth and what follows from it (§14.3).
    pub fn set_step(&mut self, step: f32) {
        self.step = step;
        self.vine_scale = (step * step).min(1.0);
        if step > 1.0 {
            self.flower_scale = ((step - 1.0) * (step - 1.0)).min(1.0);
        }
    }

    /// One tick of visual growth or withering (§14.3).
    pub fn update_look(&mut self, dt: f32, decayed: bool, interval: f32, tile_size: i32) {
        if decayed && self.step > 1.0 {
            if self.wither_delay > 0.0 {
                self.wither_delay -= dt;
            } else {
                self.set_step(self.step - WITHERING * dt);
            }
        }
        if decayed || self.step >= GROWN {
            return;
        }
        self.set_step(self.step + dt / interval.max(1.0));
        self.offset = if self.step < 1.0 {
            let half = tile_size as f32 / 2.0;
            let e = half * self.vine_scale - half;
            // The rule is written for a screen with Y down.
            match self.tile {
                LEFT => [e, 0.0],
                RIGHT => [-e, 0.0],
                TOP => [0.0, -e],
                STEM | BOTTOM => [0.0, e],
                _ => [0.0; 2],
            }
        } else {
            [0.0; 2]
        };
    }
}

fn neighbour(p: [f32; 2], side: u8, size: f32) -> [f32; 2] {
    match side {
        TOP => [p[0], p[1] + size],
        BOTTOM => [p[0], p[1] - size],
        LEFT => [p[0] - size, p[1]],
        _ => [p[0] + size, p[1]],
    }
}

fn foliage(rng: &mut impl GameRng, variants: i32, scale: [f32; 2], rotation: [f32; 2]) -> Foliage {
    let between =
        |u: f64, r: [f32; 2]| (u * (f64::from(r[1]) - f64::from(r[0])) + f64::from(r[0])) as f32;
    // Order of the draws: §7.6.
    let variant = random::range_i32(rng, 0, variants);
    let scale = between(rng.next_double(), scale);
    let rotation = between(rng.next_double(), rotation);
    Foliage {
        variant,
        rotation,
        scale,
    }
}

/// The vine numbers that get a flower (§7.6).
pub fn flower_tiles(props: &PlantProps, rng: &mut impl GameRng) -> Vec<i32> {
    let mut pool: Vec<i32> = (0..(props.maximum_vines - 1).max(0)).collect();
    let mut out = Vec::new();
    for _ in 0..props.flower_quantity.max(0) {
        if pool.is_empty() {
            break;
        }
        let i = random::range_i32(rng, 0, pool.len() as i32);
        out.push(pool.remove(i as usize));
    }
    out
}

/// What a branching pass needs besides the vines.
pub struct Growth<'a> {
    /// The plant's properties.
    pub props: &'a PlantProps,
    /// Flower and leaf variants.
    pub variants: [i32; 2],
    /// Vine numbers with a flower.
    pub flower_tiles: &'a [i32],
    /// A new tile at this position (px, relative) meets the planter or
    /// something solid; `None` when the tiles are too small to care (§7.3
    /// step 7).
    pub collides: Option<&'a dyn Fn([f32; 2]) -> bool>,
}

/// One growth step (§7.2): the stem, or a branching pass. Returns whether
/// vines were added.
pub fn grow(vines: &mut Vec<Vine>, g: &Growth<'_>, rng: &mut impl GameRng) -> bool {
    let before = vines.len();
    if vines.len() >= limit(g.props) {
        return false;
    }
    if vines.is_empty() {
        vines.push(Vine::stem());
    } else {
        branch(vines, g, rng);
    }
    vines.len() != before
}

fn limit(props: &PlantProps) -> usize {
    usize::try_from(props.maximum_vines).unwrap_or(0)
}

/// §7.3.
fn branch(vines: &mut Vec<Vine>, g: &Growth<'_>, rng: &mut impl GameRng) {
    let p = g.props;
    let size = p.tile_size as f32;
    let weight = |side: u8| match side {
        TOP => p.growth_weights[0],
        LEFT => p.growth_weights[1],
        BOTTOM => p.growth_weights[2],
        _ => p.growth_weights[3],
    };
    for parent in 0..vines.len() {
        if vines.len() >= limit(p) {
            break;
        }
        let v = &vines[parent];
        if v.failed > MAX_FAILED || v.free() == 0 {
            continue;
        }
        let open = vines.iter().filter(|v| v.free() != 0).count();
        if random::range_i32(rng, 0, open as i32) != 0 {
            continue;
        }
        let free: Vec<u8> = SIDES
            .into_iter()
            .filter(|s| vines[parent].free() & s != 0)
            .collect();
        let weights: Vec<f32> = free.iter().map(|&s| weight(s)).collect();
        let Some(side) = random::weighted_index(rng, &weights).map(|i| free[i]) else {
            continue;
        };
        if p.growth_weights != [1.0; 4] && nearly_equal(weight(side), 0.0) {
            vines[parent].failed += 1;
            continue;
        }
        let position = neighbour(vines[parent].position, side, size);
        let cell = |q: [f32; 2]| [q[0] as i32, q[1] as i32];
        if let Some(collides) = g.collides
            && (vines.iter().any(|v| cell(v.position) == cell(position)) || collides(position))
        {
            vines[parent].blocked |= side;
            vines[parent].failed += 1;
            continue;
        }
        let mut new = Vine {
            position,
            tile: CROSS_JUNCTION,
            ..Vine::default()
        };
        if g.flower_tiles.contains(&(vines.len() as i32)) {
            new.flower = foliage(
                rng,
                g.variants[0],
                [p.min_flower_scale, p.max_flower_scale],
                [p.min_flower_rotation, p.max_flower_rotation],
            );
        }
        if f64::from(p.leaf_probability) >= rng.next_double() && g.variants[1] > 0 {
            new.leaf = foliage(
                rng,
                g.variants[1],
                [p.min_leaf_scale, p.max_leaf_scale],
                [p.min_leaf_rotation, p.max_leaf_rotation],
            );
        }
        link(vines, &mut new, parent, p.tile_size);
        vines.push(new);
        for v in vines.iter_mut().filter(|v| v.tile != STEM) {
            v.tile = v.sides;
        }
    }
}

/// Connects a new tile with its parent and blocks it off from its other
/// neighbours (§7.3 step 10).
fn link(vines: &mut [Vine], new: &mut Vine, parent: usize, size: i32) {
    for (i, other) in vines.iter_mut().enumerate() {
        let d = [
            new.position[0] - other.position[0],
            new.position[1] - other.position[1],
        ];
        let (x, y) = (d[0].abs() as i32, d[1].abs() as i32);
        if x > size || y > size || (x > 0 && y > 0) {
            continue;
        }
        let facing = match (x > y, d[0] > 0.0, d[1] > 0.0) {
            (true, true, _) => RIGHT,
            (true, false, _) => LEFT,
            (false, _, true) => TOP,
            (false, _, false) => BOTTOM,
        };
        if other.blocked & facing != 0 {
            new.blocked |= opposite(facing);
        } else if i == parent {
            other.sides |= facing;
            new.sides |= opposite(facing);
        } else {
            other.blocked |= facing;
            new.blocked |= opposite(facing);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_core::random::MtRandom;

    fn props() -> PlantProps {
        PlantProps {
            maximum_vines: 6,
            leaf_probability: 1.0,
            ..PlantProps::default()
        }
    }

    fn growth<'a>(p: &'a PlantProps, collides: Option<&'a dyn Fn([f32; 2]) -> bool>) -> Growth<'a> {
        Growth {
            props: p,
            variants: [3, 2],
            flower_tiles: &[1, 2],
            collides,
        }
    }

    /// Runs steps until the plant is full or nothing can grow.
    fn grown(g: &Growth<'_>, seed: u32) -> Vec<Vine> {
        let mut rng = MtRandom::from_u32(seed);
        let mut vines = Vec::new();
        for _ in 0..2000 {
            grow(&mut vines, g, &mut rng);
        }
        vines
    }

    #[test]
    fn a_plant_that_only_grows_up_is_a_pole() {
        let p = PlantProps {
            growth_weights: [1.0, 0.0, 0.0, 0.0],
            ..props()
        };
        let never = |_: [f32; 2]| false;
        let vines = grown(&growth(&p, Some(&never)), 1);
        assert_eq!(vines.len(), 6);
        let tiles: Vec<u8> = vines.iter().map(|v| v.tile).collect();
        assert_eq!(tiles, [STEM, 5, 5, 5, 5, BOTTOM]);
        for (i, v) in vines.iter().enumerate() {
            assert_eq!(v.position, [0.0, 32.0 * i as f32]);
            assert_eq!(v.flower.variant >= 0, i == 1 || i == 2);
            assert_eq!(v.leaf.variant >= 0, i > 0);
        }
        assert_eq!(vines[0].sides, TOP);
    }

    #[test]
    fn neighbours_that_are_not_family_are_blocked() {
        let p = PlantProps {
            maximum_vines: 24,
            ..props()
        };
        let below = |q: [f32; 2]| q[1] < 0.0;
        for seed in 0..20 {
            let vines = grown(&growth(&p, Some(&below)), seed);
            assert_eq!(vines.len(), 24, "seed {seed}");
            for (i, a) in vines.iter().enumerate() {
                assert!(a.position[1] >= 0.0);
                assert_eq!(a.sides & a.blocked, 0);
                if i > 0 {
                    assert_eq!(a.tile, a.sides);
                }
                for b in &vines[i + 1..] {
                    assert_ne!(a.position, b.position, "two tiles in one cell");
                    let d = [b.position[0] - a.position[0], b.position[1] - a.position[1]];
                    if d == [32.0, 0.0] {
                        // Either both are open to each other or neither is.
                        assert_eq!(a.sides & RIGHT != 0, b.sides & LEFT != 0);
                        assert_eq!(a.blocked & RIGHT != 0, b.blocked & LEFT != 0);
                    }
                }
            }
        }
    }

    #[test]
    fn a_walled_in_stem_gives_up() {
        let p = props();
        let always = |_: [f32; 2]| true;
        let vines = grown(&growth(&p, Some(&always)), 3);
        assert_eq!(vines.len(), 1);
        assert_eq!((vines[0].failed, vines[0].free()), (1, 0));
    }

    #[test]
    fn sides_without_weight_count_as_failures() {
        let p = PlantProps {
            growth_weights: [0.0; 4],
            ..props()
        };
        let never = |_: [f32; 2]| false;
        let vines = grown(&growth(&p, Some(&never)), 3);
        assert_eq!((vines.len(), vines[0].failed), (1, MAX_FAILED + 1));
    }

    #[test]
    fn flowers_sit_on_different_vines() {
        let p = PlantProps {
            maximum_vines: 9,
            flower_quantity: 8,
            ..props()
        };
        let mut tiles = flower_tiles(&p, &mut MtRandom::from_u32(5));
        tiles.sort_unstable();
        assert_eq!(tiles, (0..8).collect::<Vec<_>>());
        let p = PlantProps {
            flower_quantity: 20,
            ..p
        };
        assert_eq!(flower_tiles(&p, &mut MtRandom::from_u32(5)).len(), 8);
    }

    #[test]
    fn a_tile_grows_then_flowers_then_withers() {
        let mut v = Vine {
            tile: BOTTOM,
            ..Vine::default()
        };
        v.update_look(0.5, false, 1.0, 32);
        assert_eq!((v.vine_scale, v.flower_scale), (0.25, 0.0));
        // It comes out of the tile below.
        assert_eq!(v.offset, [0.0, -12.0]);
        v.update_look(1.0, false, 1.0, 32);
        assert_eq!((v.vine_scale, v.flower_scale), (1.0, 0.25));
        assert_eq!(v.offset, [0.0; 2]);
        v.update_look(5.0, false, 1.0, 32);
        assert_eq!(v.flower_scale, 1.0);
        v.set_step(GROWN);
        v.wither_delay = 1.0;
        v.update_look(1.0, true, 1.0, 32);
        assert_eq!(v.step, GROWN);
        v.update_look(1.0, true, 1.0, 32);
        assert_eq!(v.step, 1.75);
    }
}
