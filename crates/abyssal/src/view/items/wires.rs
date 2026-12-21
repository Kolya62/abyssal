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

/// The debug wiring view of the visible wires (`wiring.md` §5.9, §7.10):
/// powered wires as wide red sections pulsing with the voltage, and
/// moving dots for a signal sent less than a second ago. Returns the parts
/// drawn in the world (alpha 0.2, depth 0) and the same shapes for the
/// light map (alpha 0.4, additive). `time` = unpaused time (s), `view` =
/// the camera's view centre (world).
pub fn debug_parts(
    wires: &[WireView],
    debug: &[abyssal_sim::sim::equipped::WireDebug],
    prefabs: &MapPrefabs,
    default_sprite: Option<&SpriteDef>,
    sub_positions: &[[f32; 2]],
    time: f32,
    view: [f32; 2],
) -> (Vec<Part>, Vec<abyssal_render::world::SceneSprite>) {
    // Matches original behaviour: the debug wiring constants.
    const PULSE_LOW: f32 = 5.0;
    const PULSE_HIGH: f32 = 10.0;
    const SCALE_LOW: f32 = 1.5;
    const SCALE_HIGH: f32 = 2.5;
    const DOT_INTERVAL: f32 = 15.0;
    const DOT_SPEED: f32 = 100.0;
    const WORLD_ALPHA: f32 = 0.2;
    const LIGHT_ALPHA: f32 = 0.4;
    let mut world = Vec::new();
    let mut light = Vec::new();
    let push = |p: Part, world: &mut Vec<Part>, light: &mut Vec<_>| {
        let mut l = p.sprite;
        let a = LIGHT_ALPHA / WORLD_ALPHA;
        l.color[3] *= a;
        light.push(abyssal_render::world::SceneSprite {
            texture: abyssal_render::world::WHITE_TEXTURE,
            sprite: l,
        });
        world.push(p);
    };
    for w in wires {
        if w.hidden || w.nodes.len() < 2 {
            continue;
        }
        let Some(d) = debug.iter().find(|d| d.item == w.item) else {
            continue;
        };
        let Some(sprite) = prefabs
            .items
            .get(w.prefab)
            .and_then(|p| p.wire.as_ref())
            .and_then(|wd| wd.sprite.as_ref())
            .or(default_sprite)
        else {
            continue;
        };
        let thickness = w.width * sprite.source[3];
        let o = w
            .sub
            .and_then(|s| sub_positions.get(s).copied())
            .unwrap_or([0.0; 2]);
        let at = |p: [f32; 2]| [o[0] + p[0], o[1] + p[1]];
        if d.voltage > 0.0 {
            let speed = if d.voltage > 1.2 {
                PULSE_HIGH
            } else {
                PULSE_LOW
            };
            let pulse = ((time * speed).sin() + 1.5) / 2.5;
            let v = d.voltage.min(1.0);
            let scale = SCALE_LOW + (SCALE_HIGH - SCALE_LOW) * v;
            // The original's colour × factor is premultiplied; here the
            // factor goes to the alpha of a straight-alpha sprite.
            let k = v * pulse * WORLD_ALPHA;
            let color = [1.0, 0.0, 0.0, k];
            for pair in w.nodes.windows(2) {
                if let Some(p) = section(
                    Tex::White,
                    [0.0, 0.0, 1.0, 1.0],
                    at(pair[0]),
                    at(pair[1]),
                    thickness * scale,
                    color,
                    0.0,
                ) {
                    push(p, &mut world, &mut light);
                }
            }
        }
        let Some((age, value, forward)) = &d.signal else {
            continue;
        };
        if *age >= 1.0 {
            continue;
        }
        let rgb = signal_color(value);
        let offset = if w.item.0 % 2 == 1 {
            DOT_INTERVAL / 2.0
        } else {
            0.0
        };
        let dir = if *forward { 1.0 } else { -1.0 };
        let progress = ((time * DOT_SPEED + offset) % DOT_INTERVAL) * dir;
        for pair in w.nodes.windows(2) {
            let (a, b) = (at(pair[0]), at(pair[1]));
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            if len < 0.01 {
                continue;
            }
            let u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            let mut x = 0.0;
            while x < len {
                let s = x + progress;
                x += DOT_INTERVAL;
                if !(0.0..=len).contains(&s) {
                    continue;
                }
                let p = [a[0] + u[0] * s, a[1] + u[1] * s];
                let fade = 1.0 - (p[0] - view[0]).hypot(p[1] - view[1]) / 500.0;
                if fade < 0.0 {
                    continue;
                }
                let k = fade * (1.0 - age) * WORLD_ALPHA;
                let color = [rgb[0], rgb[1], rgb[2], k];
                push(
                    Part {
                        tex: Tex::White,
                        sprite: WorldSprite {
                            pivot: p,
                            offset: [-2.5, -2.5],
                            size: [5.0, 5.0],
                            rotation: 0.0,
                            light: 0.0,
                            body: 0.0,
                            pad: [0.0; 3],
                            src: [0.0, 0.0, 1.0, 1.0],
                            color,
                        },
                        depth: 0.0,
                        decorative: false,
                    },
                    &mut world,
                    &mut light,
                );
            }
        }
    }
    (world, light)
}

/// The colour of a signal's dots (§7.10): "0" red, "1" light green,
/// numbers on a white → violet gradient by |value| / 200, other text light
/// blue.
fn signal_color(value: &str) -> [f32; 3] {
    let c = |r: u8, g: u8, b: u8| {
        [
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
        ]
    };
    match value {
        "0" => c(255, 0, 0),
        "1" => c(144, 238, 144),
        _ => match value.trim().parse::<f32>() {
            Ok(v) if v.is_finite() => {
                // White, LightBlue, CornflowerBlue, Blue, BlueViolet, Violet.
                let stops = [
                    c(255, 255, 255),
                    c(173, 216, 230),
                    c(100, 149, 237),
                    c(0, 0, 255),
                    c(138, 43, 226),
                    c(238, 130, 238),
                ];
                let t = (v / 200.0).abs().clamp(0.0, 1.0) * (stops.len() - 1) as f32;
                let i = (t.floor() as usize).min(stops.len() - 2);
                let f = t - i as f32;
                let (a, b) = (stops[i], stops[i + 1]);
                [
                    a[0] + (b[0] - a[0]) * f,
                    a[1] + (b[1] - a[1]) * f,
                    a[2] + (b[2] - a[2]) * f,
                ]
            }
            _ => c(173, 216, 230),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_view_draws_powered_wires_and_signal_dots() {
        let wire = WireView {
            item: EntityId(7),
            prefab: 0,
            sub: None,
            nodes: vec![[0.0, 0.0], [100.0, 0.0]],
            width: 0.3,
            color: [255; 4],
            active: false,
            next_node: None,
            hidden: false,
            use_sprite_depth: false,
            length: 100.0,
            max_length: 1000.0,
            held_by: None,
            holder_position: None,
            ends: [Some((EntityId(1), 0)), Some((EntityId(2), 0))],
        };
        let sprite = SpriteDef {
            texture_raw: String::new(),
            texture: None,
            source: [0.0, 0.0, 14.0, 16.0],
            origin: [0.5, 0.5],
            size: [1.0, 1.0],
            depth: 0.855,
            can_flip: [true; 2],
            flip: [false; 2],
            color: [255; 4],
        };
        let debug = [abyssal_sim::sim::equipped::WireDebug {
            item: EntityId(7),
            voltage: 1.0,
            signal: Some((0.5, "1".to_owned(), true)),
        }];
        let (world, light) = debug_parts(
            &[wire],
            &debug,
            &MapPrefabs::default(),
            Some(&sprite),
            &[],
            0.0,
            [50.0, 0.0],
        );
        // One red section plus dots every 15 px along 100 px.
        assert!(world.len() >= 7, "{}", world.len());
        assert_eq!(world.len(), light.len());
        let red = &world[0].sprite;
        assert_eq!(
            (red.color[0], red.color[1], red.color[3] > 0.0),
            (1.0, 0.0, true)
        );
        // Width × lerp(1.5, 2.5, 1) = 2.5 × the wire thickness.
        assert!((red.size[1] - 0.3 * 16.0 * 2.5).abs() < 1e-4);
        // The light-map copy is twice as opaque (0.4 vs 0.2).
        assert!((light[0].sprite.color[3] - 2.0 * red.color[3]).abs() < 1e-6);
    }

    #[test]
    fn signal_colours() {
        assert_eq!(signal_color("0"), [1.0, 0.0, 0.0]);
        assert_eq!(signal_color("0.0")[0], 1.0, "number 0: white");
        assert_eq!(signal_color("200")[2], 238.0 / 255.0, "violet at 200");
        assert_eq!(signal_color("hello")[2], 230.0 / 255.0);
    }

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
