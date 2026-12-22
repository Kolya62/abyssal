// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of the ballast flora: branch sprites, flowers
//! and leaves in the main back-to-front batch, infected item sprites,
//! damage, death and shrapnel particles and the burst sound.
//!
//! Rules: `docs/specs/ballast-flora.md` §16 (drawing: depths, colours,
//! growth, pulse, the depth-counter quirk), §9.2 (infected sprites,
//! `item-sprites.md` §1 row 3), §17 (particles and sounds).
//!
//! The flora is drawn with the root hull's back pass, i.e. in the main
//! below-water batch, sorted by depth with the items (the sprites join
//! the characters' sorted list). Missing sprites are skipped with one
//! warning each instead of failing (§16.2).

use abyssal_core::collections::{HashMap, HashSet};
use std::path::Path;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::SpriteDef;
use abyssal_content::prefabs::ballast_flora::BallastFloraPrefab;
use abyssal_render::world::WorldSprite;
use abyssal_render::world::characters::{CharacterSprite, SpriteMode};
use abyssal_sim::Simulation;
use abyssal_sim::sim::ballast_flora::{FloraEvent, FloraView};

use super::particles::emitter::{EmitCall, EmitterState, emit};
use super::particles::{Env, ParticleSystem, Spawn};

// Matches original behaviour: draw depths and offsets of §16.2.
const ROOT_GROWTH_DEPTH: f32 = 0.2;
const FLOWER_LAYER: f32 = 0.01;
const BRANCH_LAYER: f32 = 0.02;
const LEAF_LAYER: f32 = 0.03;
const DEPTH_STEP: f32 = 0.000_001;
const INFECTED_DEPTH: f32 = 0.001;
const DAMAGED_INFECTED_DEPTH: f32 = 0.002;
// Matches original behaviour: the burst sound range (§17.2).
const BURST_RANGE: f32 = 800.0;
// Matches original behaviour: shrapnel count and speed (§17.1).
const SHRAPNEL: (i32, i32) = (16, 32);
const SHRAPNEL_SPEED: f32 = 250.0;

/// What a tick's flora events ask of the world sounds.
#[derive(Debug, Clone, PartialEq)]
pub struct BurstSound {
    /// Damage-sound type.
    pub kind: String,
    /// Damage value.
    pub damage: f32,
    /// World position (simulation frame).
    pub position: [f32; 2],
    /// Range.
    pub range: f32,
}

/// Flora visuals of the view.
#[derive(Debug)]
pub struct FloraVisuals {
    /// Emitter timers shared by all branches (§17.1), by (prefab, list,
    /// emitter).
    states: HashMap<(usize, bool, usize), EmitterState>,
    rng: fastrand::Rng,
    warned: HashSet<String>,
}

impl Default for FloraVisuals {
    fn default() -> Self {
        Self {
            states: HashMap::default(),
            rng: fastrand::Rng::with_seed(0x666c_6f72),
            warned: HashSet::default(),
        }
    }
}

/// The premultiplied health colour as a straight-alpha tint.
fn straight(c: [f32; 4]) -> [f32; 4] {
    if c[3] <= 0.0 {
        return [1.0, 1.0, 1.0, 0.0];
    }
    [
        (c[0] / c[3]).min(1.0),
        (c[1] / c[3]).min(1.0),
        (c[2] / c[3]).min(1.0),
        c[3],
    ]
}

fn unit(c: [u8; 4]) -> [f32; 4] {
    c.map(|v| f32::from(v) / 255.0)
}

/// One quad: pivot (world, Y up), source rect, pixel origin, scale,
/// clockwise rotation (rad).
#[allow(clippy::too_many_arguments)]
fn quad(
    texture: u32,
    pivot: [f32; 2],
    src: [f32; 4],
    origin: [f32; 2],
    scale: f32,
    rotation: f32,
    color: [f32; 4],
    depth: f32,
) -> CharacterSprite {
    CharacterSprite {
        texture,
        mask: None,
        depth,
        sprite: WorldSprite {
            pivot,
            offset: [-origin[0] * scale, -origin[1] * scale],
            size: [src[2] * scale, src[3] * scale],
            rotation,
            light: 0.0,
            src,
            color,
            body: 0.0,
            pad: [0.0, SpriteMode::Plain.value(), 0.0],
        },
    }
}

impl FloraVisuals {
    fn warn_once(&mut self, key: String) {
        if self.warned.insert(key.clone()) {
            tracing::warn!("ballast flora: {key}; not drawn");
        }
    }

    /// One tick: particles of the events; returns the burst sounds to play.
    pub fn tick(
        &mut self,
        events: &[FloraEvent],
        prefabs: &MapPrefabs,
        particles: &mut ParticleSystem,
        env: &Env,
    ) -> Vec<BurstSound> {
        let mut sounds = Vec::new();
        for e in events {
            match e {
                FloraEvent::Shrapnel { position } => {
                    let Some(prefab) = particles.prefab_index("shrapnel") else {
                        continue;
                    };
                    let n = self.rng.i32(SHRAPNEL.0..SHRAPNEL.1);
                    for _ in 0..n {
                        let speed = self.rng.f32() * SHRAPNEL_SPEED;
                        let angle = self.rng.f32() * std::f32::consts::TAU;
                        let rotation = self.rng.f32() * 360.0;
                        let mut s = Spawn::at(
                            prefab,
                            *position,
                            [angle.cos() * speed, angle.sin() * speed],
                        );
                        s.rotation = rotation;
                        particles.create(env, s);
                    }
                }
                FloraEvent::Burst {
                    position,
                    sound,
                    damage,
                } => {
                    if !sound.is_empty() {
                        sounds.push(BurstSound {
                            kind: sound.clone(),
                            damage: *damage,
                            position: *position,
                            range: BURST_RANGE,
                        });
                    }
                }
                FloraEvent::Damage {
                    prefab,
                    position,
                    amount,
                } => {
                    let Some(p) = prefabs.ballast_flora.prefabs.get(*prefab) else {
                        continue;
                    };
                    for (k, em) in p.damage_particles.iter().enumerate() {
                        let state = self.states.entry((*prefab, false, k)).or_default();
                        emit(
                            particles,
                            env,
                            em,
                            state,
                            &EmitCall::new(*amount, *position),
                        );
                    }
                }
                FloraEvent::Death { prefab, position } => {
                    let Some(p) = prefabs.ballast_flora.prefabs.get(*prefab) else {
                        continue;
                    };
                    for (k, em) in p.death_particles.iter().enumerate() {
                        let state = self.states.entry((*prefab, true, k)).or_default();
                        emit(particles, env, em, state, &EmitCall::new(1.0, *position));
                    }
                }
            }
        }
        sounds
    }

    /// This frame's flora and infected-item sprites for the main
    /// below-water batch. `sub_origin` gives a submarine's drawn world
    /// position; `register` a texture's frame id.
    pub fn sprites(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        sub_origin: &dyn Fn(usize) -> [f32; 2],
        register: &mut dyn FnMut(&Path) -> u32,
    ) -> Vec<CharacterSprite> {
        let mut out = Vec::new();
        for view in sim.ballast_flora_views() {
            let Some(prefab) = prefabs.ballast_flora.prefabs.get(view.prefab) else {
                continue;
            };
            let s = sub_origin(view.sub);
            let o = [s[0] + view.origin[0], s[1] + view.origin[1]];
            self.flora(&view, prefab, o, register, &mut out);
        }
        self.infected(sim, prefabs, sub_origin, register, &mut out);
        out
    }

    /// §16.2 for one flora.
    fn flora(
        &mut self,
        view: &FloraView,
        prefab: &BallastFloraPrefab,
        origin: [f32; 2],
        register: &mut dyn FnMut(&Path) -> u32,
        out: &mut Vec<CharacterSprite>,
    ) {
        let props = &view.props;
        let branch_tex = prefab.branch_atlas.as_deref().map(&mut *register);
        let decay_tex = prefab.decay_atlas.as_deref().map(&mut *register);
        // The depth counters of §16.2, reproduced with their quirk.
        let mut k1 = DEPTH_STEP;
        let mut k2 = DEPTH_STEP;
        for b in &view.branches {
            let base = [origin[0] + b.position[0], origin[1] + b.position[1]];
            let d = if b.root_growth {
                ROOT_GROWTH_DEPTH
            } else {
                props.branch_depth
            };
            let color = if b.root_colored {
                unit(props.root_color)
            } else {
                [1.0; 4]
            };
            let damaged = b.health.0 < b.health.1;
            let health_color = straight(b.health_color);
            // 1. Branch (after breakthrough).
            if view.broken_through
                && let Some(tex) = branch_tex
            {
                match prefab
                    .branch_regions
                    .get(usize::from(b.tile))
                    .copied()
                    .flatten()
                {
                    Some(region) => {
                        let src = region.source;
                        let origin_px = [region.origin[0] * src[2], region.origin[1] * src[3]];
                        let scale = props.base_branch_scale * b.steps.0;
                        let p = [base[0] + b.growth_offset[0], base[1] + b.growth_offset[1]];
                        out.push(quad(
                            tex,
                            p,
                            src,
                            origin_px,
                            scale,
                            0.0,
                            color,
                            d + BRANCH_LAYER,
                        ));
                        if damaged && let Some(dt) = decay_tex {
                            out.push(quad(
                                dt,
                                p,
                                src,
                                origin_px,
                                scale,
                                0.0,
                                health_color,
                                d + BRANCH_LAYER - DEPTH_STEP,
                            ));
                        }
                    }
                    None => self.warn_once(format!(
                        "\"{}\" has no branch sprite for tile type {}",
                        prefab.identifier, b.tile
                    )),
                }
            }
            // 2. Flower (also before breakthrough).
            if b.flower.variant >= 0 {
                let v = b.flower.variant as usize;
                let list = if view.broken_through {
                    &prefab.flowers
                } else {
                    &prefab.hidden_flowers
                };
                match list.get(v) {
                    Some(sprite) => {
                        let mut scale = props.base_flower_scale * b.flower.scale * b.steps.1;
                        if view.broken_through {
                            scale *= b.pulse;
                        }
                        let rotation = b.flower.rotation.to_radians();
                        let depth = d + FLOWER_LAYER - k1;
                        if let Some(q) =
                            sprite_quad(sprite, base, scale, rotation, color, depth, register)
                        {
                            out.push(q);
                        }
                        if damaged
                            && view.broken_through
                            && let Some(dmg) = prefab.damaged_flowers.get(v)
                        {
                            // The flower sprite's origin (§16.2).
                            let mut over = dmg.clone();
                            over.origin = sprite.origin;
                            if let Some(q) = sprite_quad(
                                &over,
                                base,
                                scale,
                                rotation,
                                health_color,
                                depth - DEPTH_STEP,
                                register,
                            ) {
                                out.push(q);
                            }
                        }
                    }
                    None => self.warn_once(format!(
                        "\"{}\" has no flower sprite {v}",
                        prefab.identifier
                    )),
                }
                k1 -= DEPTH_STEP;
            }
            // 3. Leaf (after breakthrough).
            if b.leaf.variant >= 0 && view.broken_through {
                let v = b.leaf.variant as usize;
                match prefab.leaves.get(v) {
                    Some(sprite) => {
                        let scale = props.base_leaf_scale * b.leaf.scale * b.steps.1;
                        let rotation = b.leaf.rotation.to_radians();
                        let depth = d + LEAF_LAYER + k2;
                        if let Some(q) =
                            sprite_quad(sprite, base, scale, rotation, color, depth, register)
                        {
                            out.push(q);
                        }
                        if damaged
                            && let Some(dmg) = prefab.damaged_leaves.get(v)
                            && let Some(q) = sprite_quad(
                                dmg,
                                base,
                                scale,
                                rotation,
                                health_color,
                                depth - DEPTH_STEP,
                                register,
                            )
                        {
                            out.push(q);
                        }
                    }
                    None => {
                        self.warn_once(format!("\"{}\" has no leaf sprite {v}", prefab.identifier))
                    }
                }
                k2 += DEPTH_STEP;
                // Matches original behaviour: the reset clears the flower
                // counter, not the leaf counter (§16.2).
                if k2 > 0.01 {
                    k1 = DEPTH_STEP;
                }
            }
        }
    }

    /// §9.2: infected sprites of claimed static items.
    fn infected(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        sub_origin: &dyn Fn(usize) -> [f32; 2],
        register: &mut dyn FnMut(&Path) -> u32,
        out: &mut Vec<CharacterSprite>,
    ) {
        for it in sim.ballast_flora_infected_items() {
            if !it.broken_through {
                continue;
            }
            let Some(st) = sim.item_draw_state(it.item) else {
                continue;
            };
            let Some(p) = prefabs.items.get(st.prefab) else {
                continue;
            };
            if p.resize[0] || p.resize[1] || st.has_body {
                continue;
            }
            let base_depth = p.sprite.as_ref().map_or(0.5, |s| s.depth);
            let s = sub_origin(st.sub);
            let c = st.rect.center();
            let pos = [s[0] + c[0], s[1] + c[1]];
            let parts = [
                (
                    p.infected_sprite.as_ref(),
                    unit(p.sprite_color),
                    INFECTED_DEPTH,
                ),
                (
                    p.damaged_infected_sprite.as_ref(),
                    straight(it.health_color),
                    DAMAGED_INFECTED_DEPTH,
                ),
            ];
            for (sprite, color, k) in parts {
                let Some(sprite) = sprite else { continue };
                let flip = [
                    st.flipped[0] && sprite.can_flip[0],
                    st.flipped[1] && sprite.can_flip[1],
                ];
                if let Some(mut q) = sprite_quad(
                    sprite,
                    pos,
                    st.scale,
                    st.rotation,
                    color,
                    base_depth - k,
                    register,
                ) {
                    flip_quad(&mut q, flip);
                    out.push(q);
                }
            }
        }
    }
}

/// A quad of a sprite definition about its relative origin.
fn sprite_quad(
    sprite: &SpriteDef,
    pivot: [f32; 2],
    scale: f32,
    rotation: f32,
    color: [f32; 4],
    depth: f32,
    register: &mut dyn FnMut(&Path) -> u32,
) -> Option<CharacterSprite> {
    let path = sprite.texture.as_deref()?;
    let src = sprite.source;
    if src[2] <= 0.0 || src[3] <= 0.0 {
        return None;
    }
    let texture = register(path);
    let origin = [sprite.origin[0] * src[2], sprite.origin[1] * src[3]];
    Some(quad(
        texture, pivot, src, origin, scale, rotation, color, depth,
    ))
}

/// Mirrors a quad's source rect and origin (instance flips).
fn flip_quad(q: &mut CharacterSprite, flip: [bool; 2]) {
    let s = &mut q.sprite;
    for axis in 0..2 {
        if !flip[axis] {
            continue;
        }
        let w = s.src[axis + 2];
        s.src[axis] += w;
        s.src[axis + 2] = -w;
        s.offset[axis] = -s.size[axis] - s.offset[axis];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_alpha_of_the_health_colour() {
        assert_eq!(straight([0.5; 4]), [1.0, 1.0, 1.0, 0.5]);
        assert_eq!(straight([0.0; 4]), [1.0, 1.0, 1.0, 0.0]);
    }

    #[test]
    fn flips_mirror_about_the_pivot() {
        let mut q = quad(
            1,
            [0.0; 2],
            [0.0, 0.0, 10.0, 4.0],
            [2.0, 1.0],
            1.0,
            0.0,
            [1.0; 4],
            0.5,
        );
        flip_quad(&mut q, [true, false]);
        assert_eq!(q.sprite.src, [10.0, 0.0, -10.0, 4.0]);
        assert_eq!(q.sprite.offset, [-8.0, -1.0]);
    }
}
