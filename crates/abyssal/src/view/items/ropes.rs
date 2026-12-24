// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ropes drawn each frame from the simulation's rope views: the stretched
//! or tiled line, the snap animation, and the start and end sprites.
//!
//! Rules: `docs/specs/ropes.md` §11. Not done (hooks): the turret source's
//! barrel length and recoil offset on the start point (§11.2; the line
//! starts at the barrel pivot), the end offset's mirror for a target
//! facing left (the body angle is used as is).

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::prefabs::sprite::parse_sprite;
use abyssal_content::prefabs::{MapPrefabs, SpriteDef, TextureContext};
use abyssal_render::world::WHITE_TEXTURE;
use abyssal_render::world::WorldSprite;
use abyssal_render::world::characters::CharacterSprite;
use abyssal_sim::Simulation;
use abyssal_sim::sim::ropes::RopeView;
use abyssal_sim::sim::ropes::rules::{snap_pieces, tile_segments};

use super::ItemFrame;

/// Resolves an install-relative content path.
pub type Resolve = dyn Fn(&str) -> Option<PathBuf> + Send;

/// The sprites of one rope prefab (§2.3).
#[derive(Debug, Clone, Default)]
struct RopeSprites {
    line: Option<SpriteDef>,
    start: Option<SpriteDef>,
    end: Option<SpriteDef>,
}

/// Rope drawing state: the parsed sprites per prefab.
pub struct RopeViews {
    resolve: Box<Resolve>,
    sprites: HashMap<usize, RopeSprites>,
}

/// One quad from `a` to `b` (world, Y up), `t` thick, centred on the line.
pub(in crate::view) fn quad(
    a: [f32; 2],
    b: [f32; 2],
    t: f32,
    src: [f32; 4],
    color: [f32; 4],
) -> Option<WorldSprite> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dy).trunc();
    if length < 1.0 || t <= 0.0 {
        return None;
    }
    Some(WorldSprite {
        pivot: [a[0].trunc(), a[1].trunc()],
        offset: [0.0, -t / 2.0],
        size: [length, t],
        rotation: (-dy).atan2(dx),
        light: 0.0,
        body: 0.0,
        pad: [0.0; 3],
        src,
        color,
    })
}

fn rgba(c: [u8; 4]) -> [f32; 4] {
    c.map(|v| f32::from(v) / 255.0)
}

impl RopeViews {
    /// A view with the content path resolver.
    pub fn new(resolve: Box<Resolve>) -> Self {
        Self {
            resolve,
            sprites: HashMap::default(),
        }
    }

    fn sprites(&mut self, prefabs: &MapPrefabs, prefab: usize, component: usize) -> RopeSprites {
        if let Some(s) = self.sprites.get(&prefab) {
            return s.clone();
        }
        let resolve = &self.resolve;
        let ctx = TextureContext {
            folder: "",
            resolve: &|raw: &str| resolve(raw),
        };
        let el = prefabs
            .items
            .get(prefab)
            .and_then(|p| p.components.get(component))
            .map(|c| &c.element);
        let pick = |name: &str| {
            el.and_then(|e| e.children.iter().find(|c| c.is(name)))
                .and_then(|c| parse_sprite(c, ctx, false).ok())
        };
        let s = RopeSprites {
            line: pick("sprite"),
            start: pick("startsprite"),
            end: pick("endsprite"),
        };
        self.sprites.insert(prefab, s.clone());
        s
    }

    /// Adds every rope's parts to the item frame (`drift` shifts simulation
    /// world positions into the drawn frame).
    pub fn add_to(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        drift: [f32; 2],
        frame: &mut ItemFrame,
        register: &mut dyn FnMut(&Path) -> u32,
    ) {
        for r in sim.ropes() {
            let sprites = self.sprites(prefabs, r.prefab, r.component);
            for (texture, sprite, depth) in parts(&r, &sprites, prefabs, drift) {
                let texture = texture.map_or(WHITE_TEXTURE, |p| register(&p));
                let s = CharacterSprite {
                    texture,
                    mask: None,
                    depth,
                    sprite,
                };
                if depth > 0.5 {
                    frame.back.push(s);
                } else {
                    frame.front.push(s);
                }
            }
        }
        frame.back.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        frame.front.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    }
}

type Drawn = (Option<Arc<Path>>, WorldSprite, f32);

/// The parts of one rope (§11.2–§11.5).
fn parts(r: &RopeView, sprites: &RopeSprites, prefabs: &MapPrefabs, drift: [f32; 2]) -> Vec<Drawn> {
    let shift = |p: [f32; 2]| [p[0] - drift[0], p[1] - drift[1]];
    let item_sprite = prefabs.items.get(r.prefab).and_then(|p| p.sprite.clone());
    let item_depth = item_sprite.as_ref().map_or(0.5, |s| s.depth);
    let start = shift(r.start);
    let target = shift(r.target);
    // End point: the target position plus the rotated origin offset.
    let end = match prefabs.items.get(r.prefab) {
        Some(p) => {
            let size = item_sprite.as_ref().map_or([0.0; 2], |s| s.source_size());
            let o = [
                size[0] * p.scale * (r.def.origin[0] - 0.5),
                size[1] * p.scale * (r.def.origin[1] - 0.5),
            ];
            let (s, c) = r.target_angle.sin_cos();
            [
                target[0] + o[0] * c - o[1] * s,
                target[1] + o[0] * s + o[1] * c,
            ]
        }
        None => target,
    };
    let color = rgba(r.def.sprite_color);
    let (tex, src, depth) = match &sprites.line {
        Some(l) if l.texture.is_some() => (
            l.texture.clone(),
            l.source,
            (item_depth + (l.depth - item_depth)).min(0.999),
        ),
        _ => (None, [0.0, 0.0, 1.0, 1.0], item_depth + 0.001),
    };
    let mut out: Vec<Drawn> = Vec::new();
    let mut line = |a: [f32; 2], b: [f32; 2], width: f32| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        if length <= 0.0 {
            return;
        }
        let dir = [dx / length, dy / length];
        let at = |x: f32| [a[0] + dir[0] * x, a[1] + dir[1] * x];
        let pieces = if r.def.tile && tex.is_some() {
            tile_segments(length, src[2])
        } else {
            vec![(0.0, length)]
        };
        for (from, to) in pieces {
            if let Some(q) = quad(at(from), at(to), width, src, color) {
                out.push((tex.clone(), q, depth));
            }
        }
    };
    if r.snapped {
        let duration = r.def.snap_anim_duration.max(f32::EPSILON);
        let s = 1.0 - r.snap_timer / duration;
        let width = (r.def.sprite_width as f32 * s).trunc();
        if width > 0.0 {
            let w = [target[0] - start[0], target[1] - start[1]];
            for (a, b) in snap_pieces(start, end, w, s, r.def.break_from_middle) {
                line(a, b, width);
            }
        }
    } else {
        line(start, end, r.def.sprite_width as f32);
    }
    // Start and end sprites (§11.5).
    let angle = (end[1] - start[1]).atan2(end[0] - start[0]);
    let mut point = |sprite: &SpriteDef, at: [f32; 2]| {
        let Some(t) = sprite.texture.clone() else {
            return;
        };
        let size = sprite.source_size();
        out.push((
            Some(t),
            WorldSprite {
                pivot: at,
                offset: [-sprite.origin[0] * size[0], -sprite.origin[1] * size[1]],
                size,
                rotation: -angle,
                light: 0.0,
                body: 0.0,
                pad: [0.0; 3],
                src: sprite.source,
                color,
            },
            (item_depth + (sprite.depth - item_depth)).min(0.999),
        ));
    };
    if let Some(s) = &sprites.start {
        point(s, start);
    }
    if let Some(s) = &sprites.end
        && (!r.snapped || r.def.break_from_middle)
    {
        point(s, end);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_is_centred_on_the_line() {
        let q = quad([0.0, 0.0], [100.0, 0.0], 4.0, [0.0; 4], [1.0; 4]).expect("test value");
        assert_eq!(q.size, [100.0, 4.0]);
        assert_eq!(q.offset, [0.0, -2.0]);
        assert_eq!(q.rotation, 0.0);
        let q = quad([0.0, 0.0], [0.0, 50.0], 4.0, [0.0; 4], [1.0; 4]).expect("test value");
        assert!((q.rotation + std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert!(quad([0.0, 0.0], [0.5, 0.0], 4.0, [0.0; 4], [1.0; 4]).is_none());
    }
}
