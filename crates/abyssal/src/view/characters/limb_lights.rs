// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Lights on limbs: the `<lightsource>` elements of a ragdoll (glowing
//! monsters). The lights of worn items are in `view/items/lights.rs`.
//!
//! Rules: `docs/specs/character-rendering.md` §7 (state, glow sprites and
//! their map), `docs/specs/world-rendering.md` §4.2 (animation).

use abyssal_core::collections::HashMap;
use std::f32::consts::PI;
use std::path::Path;
use std::sync::Arc;

use abyssal_content::characters::appearance::LimbLight;
use abyssal_render::world::characters::{
    CharacterSprite, DeformMesh, LimbLights, MeshInstance, SpriteMode,
};
use abyssal_render::world::{LightAnim, WorldLight};
use abyssal_sim::EntityId;
use abyssal_sim::sim::{CharacterSnapshot, LimbSnapshot};

use super::worn::Worn;
use super::{Quad, Visual, draw_position, lerp, own_hidden, quad};
use crate::view::deform::{Deformation, combine, combine_glow_left};
use crate::view::scene::light_brightness;

/// What the lights need of the simulation and the scene.
#[derive(Clone, Copy)]
pub struct LightInputs<'a> {
    /// Light animation timer (s), still while paused.
    pub time: f32,
    /// Scene textures of light textures, by file.
    pub textures: &'a HashMap<Arc<Path>, u32>,
    /// The default light texture.
    pub default_texture: Option<u32>,
    /// Do the conditionals of a limb's light hold?
    pub limb_holds: &'a dyn Fn(EntityId, usize, &LimbLight) -> bool,
}

/// The files of one limb light.
#[derive(Debug, Clone)]
pub(super) struct LightArt {
    /// Limb index and the light's index among the limb's.
    pub limb: usize,
    pub light: usize,
    /// Frame texture and source rect of the glow sprites.
    pub sprite: Option<(u32, [f32; 4])>,
    pub deformable: Option<(u32, [f32; 4])>,
    /// Light texture file.
    pub texture: Option<Arc<Path>>,
}

/// Where a light on a limb is and how it is turned.
struct Pose {
    position: [f32; 2],
    /// Body rotation (counter-clockwise).
    rotation: f32,
    left: bool,
}

impl Pose {
    fn of(l: &LimbSnapshot, alpha: f32) -> Self {
        Self {
            position: draw_position(l, alpha),
            rotation: lerp(l.body.prev_rotation, l.body.rotation, alpha),
            left: l.dir < 0.0,
        }
    }

    /// Direction of the light texture: half a turn more facing left.
    fn light(&self, fixed: f32) -> f32 {
        self.rotation - fixed - if self.left { PI } else { 0.0 }
    }
}

/// A light's colour with its animation `a` folded in: once on the colour
/// for a volume, on every channel for a plain sprite
/// (`light-component.md` §8).
fn animated(color: [f32; 4], a: f32, shadows: bool) -> [f32; 4] {
    let [r, g, b, alpha] = color;
    let alpha = if shadows { alpha } else { alpha * a };
    [r * a, g * a, b * a, alpha]
}

/// The pivot of a glow sprite in texels: its origin plus the turned offset,
/// mirrored with the limb.
fn pivot(origin: [f32; 2], size: [f32; 2], offset: [f32; 2], turn: f32, left: bool) -> [f32; 2] {
    let (s, c) = turn.sin_cos();
    let x = origin[0] * size[0] + offset[0] * c - offset[1] * s;
    let y = origin[1] * size[1] + offset[0] * s + offset[1] * c;
    [if left { size[0] - x } else { x }, y]
}

/// The lights of one character: glow sprites into `out`, light sources
/// into `lights`.
#[allow(clippy::too_many_arguments)]
pub(super) fn add_limb_lights(
    v: &Visual,
    c: &CharacterSnapshot,
    worn: &Worn<'_>,
    alpha: f32,
    inputs: &LightInputs<'_>,
    grids: &mut Vec<[f32; 2]>,
    out: &mut LimbLights,
    lights: &mut Vec<WorldLight>,
) {
    let snapshot = |limb: usize| {
        c.limbs
            .iter()
            .find(|l| l.index == limb && l.body.enabled && !l.severed)
    };
    for art in &v.lights {
        let (Some(l), Some(app)) = (snapshot(art.limb), v.art.looks.limbs.get(art.limb)) else {
            continue;
        };
        let Some(def) = app.lights.get(art.light) else {
            continue;
        };
        if own_hidden(v, c, worn, art.limb) || !(inputs.limb_holds)(c.id, art.limb, def) {
            continue;
        }
        let a = light_brightness(
            &LightAnim {
                flicker: def.flicker[0],
                flicker_speed: def.flicker[1],
                pulse_frequency: def.pulse[0],
                pulse_amount: def.pulse[1],
                blink_frequency: def.blink,
            },
            inputs.time,
        );
        if a <= 0.0 {
            continue;
        }
        let mut color = super::unit(def.color);
        if let Some(random) = v.random.get(art.limb).copied().flatten() {
            color[..3].copy_from_slice(&super::unit(random)[..3]);
        }
        let pose = Pose::of(l, alpha);
        if v.visible {
            let mut glow = color;
            glow[3] = def.sprite_alpha.unwrap_or(color[3]) * a;
            add_glow(v, c, art, def, &pose, glow, grids, out);
        }
        let texture = match &art.texture {
            Some(path) => inputs.textures.get(path).copied(),
            None => inputs.default_texture,
        };
        if let Some(texture) = texture.filter(|_| def.range >= 1.0 && color[3] > 0.0) {
            lights.push(WorldLight {
                position: pose.position,
                range: def.range,
                color: animated(color, a, def.cast_shadows),
                texture,
                cast_shadows: def.cast_shadows,
                behind_subs: false,
                anim: LightAnim::default(),
                origin: def.texture.as_ref().map_or(WorldLight::CENTRED, |t| t.1),
                rotation: pose.light(def.rotation),
            });
        }
    }
}

/// The glow sprites of one limb light at the limb's depth.
#[allow(clippy::too_many_arguments)]
fn add_glow(
    v: &Visual,
    c: &CharacterSnapshot,
    art: &LightArt,
    def: &LimbLight,
    pose: &Pose,
    color: [f32; 4],
    grids: &mut Vec<[f32; 2]>,
    out: &mut LimbLights,
) {
    let rd = &v.art.ragdoll;
    let Some(lp) = rd.limbs.get(art.limb) else {
        return;
    };
    let scale = lp.scale * rd.limb_scale * rd.texture_scale;
    let depth = v.layers.depth(art.limb);
    if let (Some((texture, src)), Some((sprite, cells))) = (art.deformable, &def.deformable) {
        // Bent by the limb's own deformations, for the limb sprite's size.
        let active: Vec<&Deformation> = v
            .limb_deforms
            .get(art.limb)
            .map(|ds| ds.iter().map(|&i| &v.deforms[i]).collect())
            .unwrap_or_default();
        let size = match (
            v.art
                .looks
                .limbs
                .get(art.limb)
                .and_then(|a| a.deformable.as_ref()),
            v.textures.get(art.limb),
        ) {
            (Some(d), Some(t)) => [t.src[2] * d.sprite.size[0], t.src[3] * d.sprite.size[1]],
            _ => [src[2], src[3]],
        };
        let (res, grid) = if pose.left {
            combine_glow_left(&active, size, c.flipped)
        } else {
            let (res, grid, _) = combine(&active, size, c.flipped);
            (res, grid)
        };
        let base = grids.len();
        grids.extend(grid);
        let origin = pivot(
            sprite.origin,
            [src[2], src[3]],
            def.offset,
            def.rotation,
            pose.left,
        );
        out.meshes.push(DeformMesh {
            texture,
            instance: MeshInstance {
                position: pose.position,
                rotation: pose.rotation - def.rotation,
                mirror: f32::from(u8::from(pose.left)),
                scale: [scale; 2],
                origin,
                src,
                color,
                cells: [cells[0] as f32, cells[1] as f32],
                grid_res: [res[0] as f32, res[1] as f32],
                grid_base: base as f32,
                mode: SpriteMode::Plain.value(),
                pad: [0.0; 2],
            },
        });
    }
    if let (Some((texture, src)), Some(sprite)) = (art.sprite, &def.sprite) {
        let part: CharacterSprite = quad(Quad {
            texture,
            position: pose.position,
            rotation: def.rotation - pose.rotation,
            src,
            origin: pivot(
                sprite.origin,
                [src[2], src[3]],
                def.offset,
                def.rotation,
                pose.left,
            ),
            scale: [scale; 2],
            flip: [pose.left, false],
            color,
            depth: depth.unwrap_or(sprite.depth),
            mode: SpriteMode::Plain,
            mask: None,
        });
        out.sprites.push(part);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pivot_follows_the_offset_and_the_mirror() {
        // A quarter turn takes the offset (10, 0) to (0, 10).
        let turn = std::f32::consts::FRAC_PI_2;
        let p = pivot([0.5, 0.5], [100.0, 40.0], [10.0, 0.0], turn, false);
        assert!((p[0] - 50.0).abs() < 1e-4 && (p[1] - 30.0).abs() < 1e-4);
        let p = pivot([0.25, 0.5], [100.0, 40.0], [10.0, 0.0], 0.0, true);
        assert_eq!(p, [65.0, 20.0]);
    }

    #[test]
    fn plain_lights_fade_with_the_square() {
        let c = [1.0, 0.5, 0.0, 0.8];
        assert_eq!(animated(c, 0.5, true), [0.5, 0.25, 0.0, 0.8]);
        assert_eq!(animated(c, 0.5, false), [0.5, 0.25, 0.0, 0.4]);
    }

    #[test]
    fn a_light_facing_left_is_turned_half_round() {
        let pose = Pose {
            position: [0.0; 2],
            rotation: 0.3,
            left: true,
        };
        assert!((pose.light(0.1) - (0.2 - PI)).abs() < 1e-6);
    }
}
