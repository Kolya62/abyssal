// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wires drawn from the simulation's wire state each frame: their
//! sections, and for a wire held by the controlled character the stretch to
//! the next node and the node marker.
//! Rules: `docs/specs/map-entity-prefabs.md` §4.8 "Wire",
//! `docs/specs/wiring.md` §7.10.

use std::sync::Arc;

use abyssal_content::prefabs::{MapPrefabs, SpriteDef};
use abyssal_render::world::WorldSprite;
use abyssal_sim::EntityId;
use abyssal_sim::sim::wiring::WireView;

use super::draw::{Part, Tex};

/// A section from `a` to `b` (world, Y up) of thickness `t`.
fn section(
    tex: Tex,
    src: [f32; 4],
    a: [f32; 2],
    b: [f32; 2],
    t: f32,
    color: [f32; 4],
    depth: f32,
) -> Option<Part> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dy);
    if length < 0.01 {
        return None;
    }
    Some(Part {
        tex,
        sprite: WorldSprite {
            pivot: a,
            offset: [0.0, -t / 2.0],
            size: [length, t],
            rotation: (-dy).atan2(dx),
            light: 0.0,
            body: 0.0,
            pad: [0.0; 3],
            src,
            color,
        },
        depth,
        decorative: false,
    })
}

/// The parts of every visible wire. `sub_positions` are the drawn
/// submarine frames; `depth_of` gives an item's saved sprite depth;
/// `controlled` is the controlled character (its held wire shows the next
/// node).
pub fn wire_parts(
    wires: &[WireView],
    prefabs: &MapPrefabs,
    default_sprite: Option<&SpriteDef>,
    sub_positions: &[[f32; 2]],
    depth_of: &dyn Fn(EntityId) -> Option<f32>,
    controlled: Option<EntityId>,
) -> Vec<Part> {
    let mut out = Vec::new();
    for w in wires {
        if w.hidden || (w.nodes.len() < 2 && !w.active) {
            continue;
        }
        let Some(wire_def) = prefabs.items.get(w.prefab).and_then(|p| p.wire.as_ref()) else {
            continue;
        };
        let Some(sprite) = wire_def.sprite.as_ref().or(default_sprite) else {
            continue;
        };
        let Some(path) = &sprite.texture else {
            continue;
        };
        let src = sprite.source;
        let thickness = w.width * src[3];
        let o = w
            .sub
            .and_then(|s| sub_positions.get(s).copied())
            .unwrap_or([0.0; 2]);
        let at = |p: [f32; 2]| [o[0] + p[0], o[1] + p[1]];
        let base = if w.use_sprite_depth {
            depth_of(w.item).unwrap_or(sprite.depth)
        } else {
            sprite.depth
        };
        let depth = base + f32::from(w.item.0 % 100) * 0.000_001;
        let c = w.color;
        let color = [
            f32::from(c[0]) / 255.0,
            f32::from(c[1]) / 255.0,
            f32::from(c[2]) / 255.0,
            f32::from(c[3]) / 255.0,
        ];
        let tex = || Tex::File(Arc::clone(path));
        for pair in w.nodes.windows(2) {
            out.extend(section(
                tex(),
                src,
                at(pair[0]),
                at(pair[1]),
                thickness,
                color,
                depth,
            ));
        }
        // The held wire's preview (§7.10).
        if w.active
            && w.held_by == controlled
            && controlled.is_some()
            && let (Some(&last), Some(hand)) = (w.nodes.last(), w.holder_position)
        {
            match w.next_node.filter(|_| w.length < w.max_length) {
                Some(next) => {
                    out.extend(section(
                        tex(),
                        src,
                        at(last),
                        at(next),
                        thickness,
                        color,
                        depth,
                    ));
                    out.extend(section(
                        tex(),
                        src,
                        at(next),
                        at(hand),
                        thickness,
                        color,
                        depth,
                    ));
                    let p = at(next);
                    out.push(Part {
                        tex: Tex::White,
                        sprite: WorldSprite {
                            pivot: p,
                            offset: [-3.0, -3.0],
                            size: [6.0, 6.0],
                            rotation: 0.0,
                            light: 0.0,
                            body: 0.0,
                            pad: [0.0; 3],
                            src: [0.0, 0.0, 1.0, 1.0],
                            color,
                        },
                        depth: 0.0,
                        decorative: false,
                    });
                }
                None => {
                    out.extend(section(
                        tex(),
                        src,
                        at(last),
                        at(hand),
                        thickness,
                        color,
                        depth,
                    ));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_are_rotated_quads() {
        let p = section(
            Tex::White,
            [0.0, 0.0, 16.0, 12.0],
            [0.0, 0.0],
            [10.0, 0.0],
            3.6,
            [1.0; 4],
            0.85,
        )
        .expect("part");
        assert_eq!(p.sprite.size, [10.0, 3.6]);
        assert_eq!(p.sprite.rotation, 0.0);
        assert!(
            section(
                Tex::White,
                [0.0; 4],
                [1.0, 1.0],
                [1.0, 1.0],
                1.0,
                [1.0; 4],
                0.5
            )
            .is_none()
        );
    }
}
