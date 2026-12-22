// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Particle draw lists for the world renderer.
//! Rules: `docs/specs/particles.md` §8.2 (draw parameters), §8.4 (filter
//! and passes), §8.5 (order).

use abyssal_content::prefabs::particles::{DrawOrder, DrawTarget, ParticleBlend, ParticlePrefabs};
use abyssal_render::world::{ParticleLists, SceneSprite, WorldSprite};

use super::{Env, Particle, ParticleSystem};

/// How one sprite of a prefab is drawn: texture, frames and origin.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawSprite {
    /// Index into `WorldScene::textures`.
    pub texture: u32,
    /// Source rectangle of each frame (one for plain sprites).
    pub frames: Vec<[f32; 4]>,
    /// Origin in texels (relative origin × source or cell size).
    pub origin: [f32; 2],
}

/// Draw data of every prefab sprite: `[prefab][sprite]`; `None` when the
/// texture is missing (not drawn).
pub type SpriteTable = Vec<Vec<Option<DrawSprite>>>;

/// Maps a sprite to its scene texture index and resolved source rect.
pub type TextureLookup<'a> =
    dyn FnMut(&abyssal_content::prefabs::SpriteDef) -> Option<(u32, [f32; 4])> + 'a;

/// Builds the table with `texture`.
pub fn sprite_table(prefabs: &ParticlePrefabs, texture: &mut TextureLookup<'_>) -> SpriteTable {
    prefabs
        .prefabs
        .iter()
        .map(|p| {
            p.sprites
                .iter()
                .map(|s| {
                    let (index, source) = texture(&s.sprite)?;
                    let o = s.sprite.origin;
                    Some(match s.sheet {
                        Some(sheet) => {
                            let cell = sheet.cell(source);
                            DrawSprite {
                                texture: index,
                                frames: sheet.frames(source),
                                origin: [o[0] * cell[0], o[1] * cell[1]],
                            }
                        }
                        None => DrawSprite {
                            texture: index,
                            frames: vec![source],
                            origin: [o[0] * source[2], o[1] * source[3]],
                        },
                    })
                })
                .collect()
        })
        .collect()
}

/// One draw call's filter (§8.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Filter {
    /// Blend state of the call.
    pub blend: ParticleBlend,
    /// Target flag of the call.
    pub target: DrawTarget,
    /// `Some(true)`: particles in hulls (plus foreground); `Some(false)`:
    /// outside ones (plus foreground); `None`: all.
    pub in_sub: Option<bool>,
    /// `Some(true)`: only background order; `Some(false)`: all but it.
    pub background: Option<bool>,
}

impl Filter {
    /// True when the call draws `p` (with prefab values `blend`, `target`).
    pub fn accepts(&self, p: &Particle, blend: ParticleBlend, target: DrawTarget) -> bool {
        if blend != self.blend || !target.has(self.target) {
            return false;
        }
        if let Some(in_sub) = self.in_sub
            && p.draw_order != DrawOrder::Foreground
            && p.hull.is_none() == in_sub
        {
            return false;
        }
        if let Some(bg) = self.background
            && (p.draw_order == DrawOrder::Background) != bg
        {
            return false;
        }
        true
    }
}

/// The calls of a game-screen frame, in [`ParticleLists`] field order, the
/// level background call last (§8.4 table).
pub const CALLS: [Filter; 9] = [
    // §3.2 step 5, behind subs.
    Filter {
        blend: ParticleBlend::AlphaBlend,
        target: DrawTarget::WATER,
        in_sub: Some(false),
        background: Some(false),
    },
    Filter {
        blend: ParticleBlend::Additive,
        target: DrawTarget::WATER,
        in_sub: Some(false),
        background: Some(false),
    },
    // Step 7, into the water copy.
    Filter {
        blend: ParticleBlend::AlphaBlend,
        target: DrawTarget::WATER,
        in_sub: Some(true),
        background: Some(false),
    },
    // Step 8, into the scene.
    Filter {
        blend: ParticleBlend::AlphaBlend,
        target: DrawTarget::AIR,
        in_sub: None,
        background: Some(false),
    },
    Filter {
        blend: ParticleBlend::Additive,
        target: DrawTarget::AIR,
        in_sub: None,
        background: Some(false),
    },
    // Step 12, into the final image.
    Filter {
        blend: ParticleBlend::Additive,
        target: DrawTarget::WATER,
        in_sub: Some(true),
        background: Some(false),
    },
    // Light map, first and last additive groups.
    Filter {
        blend: ParticleBlend::Additive,
        target: DrawTarget::WATER,
        in_sub: None,
        background: Some(false),
    },
    Filter {
        blend: ParticleBlend::Additive,
        target: DrawTarget::AIR,
        in_sub: None,
        background: Some(false),
    },
    // Step 5, behind the level walls: the only call that draws the
    // background order (`level-rendering.md` §4.2 step 3).
    Filter {
        blend: ParticleBlend::AlphaBlend,
        target: DrawTarget::WATER,
        in_sub: Some(false),
        background: Some(true),
    },
];

/// `smoothstep` without clamping: t² (3 − 2t).
fn smooth_step(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// The vertex colour (§8.2): bytes of colour × multiplier, then the alpha
/// byte scaled by itself (RGB unchanged).
pub fn vertex_color(color: [u8; 4], multiplier: [f32; 4]) -> [u8; 4] {
    // colour/255 × multiplier back to bytes, truncated; computed as
    // colour × multiplier so a multiplier of 1 keeps the byte exactly.
    let c: [u8; 4] = std::array::from_fn(|i| (f32::from(color[i]) * multiplier[i]) as u8);
    let a = f32::from(c[3]);
    [c[0], c[1], c[2], (a * (a / 255.0)) as u8]
}

/// The quad of one particle, or `None` when it is not drawn.
fn quad(
    p: &Particle,
    system: &ParticleSystem,
    table: &SpriteTable,
    env: &Env,
) -> Option<SceneSprite> {
    if p.start_delay > 0.0 {
        return None;
    }
    let prefab = system.prefabs().prefabs.get(p.prefab)?;
    let sprite = table.get(p.prefab)?.get(p.sprite)?.as_ref()?;
    let mut scale = p.size;
    let age = p.lifetime_total - p.lifetime_left;
    if prefab.grow_time > 0.0 && age < prefab.grow_time {
        let s = smooth_step(age / prefab.grow_time);
        scale = [scale[0] * s, scale[1] * s];
    }
    let c = vertex_color(p.color, p.color_multiplier);
    let (pos, rotation) = system.placed(p, env);
    let frame = p.frame.min(sprite.frames.len().saturating_sub(1));
    let src = *sprite.frames.get(frame)?;
    Some(SceneSprite {
        texture: sprite.texture,
        sprite: WorldSprite {
            pivot: pos,
            offset: [-sprite.origin[0] * scale[0], -sprite.origin[1] * scale[1]],
            size: [src[2] * scale[0], src[3] * scale[1]],
            rotation,
            light: 0.0,
            src,
            color: c.map(|v| f32::from(v) / 255.0),
            body: 0.0,
            pad: [0.0; 3],
        },
    })
}

/// The particle lists of a frame (§8.4), each in creation-list order:
/// newest first, so older particles end up on top (§8.5).
pub fn lists(system: &ParticleSystem, table: &SpriteTable, env: &Env) -> ParticleLists {
    let mut live: Vec<&Particle> = system.live().collect();
    live.sort_by_key(|p| std::cmp::Reverse(p.serial));
    let mut out: [Vec<SceneSprite>; CALLS.len()] = Default::default();
    for p in live {
        let Some(prefab) = system.prefabs().prefabs.get(p.prefab) else {
            continue;
        };
        let mut drawn: Option<Option<SceneSprite>> = None;
        for (call, list) in CALLS.iter().zip(out.iter_mut()) {
            if call.accepts(p, prefab.blend, prefab.draw_target) {
                let q = *drawn.get_or_insert_with(|| quad(p, system, table, env));
                if let Some(q) = q {
                    list.push(q);
                }
            }
        }
    }
    let [
        behind_alpha,
        behind_additive,
        water_alpha,
        air_alpha,
        air_additive,
        sub_additive,
        light_water,
        light_air,
        level_background,
    ] = out;
    ParticleLists {
        behind_alpha,
        behind_additive,
        water_alpha,
        air_alpha,
        air_additive,
        sub_additive,
        light_water,
        light_air,
        level_background,
        ..ParticleLists::default()
    }
}
