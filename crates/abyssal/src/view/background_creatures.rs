// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The creatures far behind the level: swarms of fish, jellyfish, clouds
//! and lightning, seen only by this client.
//!
//! Rules: `docs/specs/level-creatures.md` §12. They are drawn between the
//! back level objects by depth, in every frame; the original only puts them
//! there when it lists the objects anew (§12.6, a quirk left out).

use std::sync::Arc;

use abyssal_content::background_creatures::{BackgroundCreature, BackgroundCreatures};
use abyssal_content::level_objects::LevelDeformable;
use abyssal_content::prefabs::sprite::SpriteDef;
use abyssal_core::perlin::NoiseMap;
use abyssal_core::random::{
    GameRng, MtRandom, range_f32, range_i32, value, vector, weighted_index,
};
use abyssal_render::world::WorldSprite;
use abyssal_render::world::characters::{
    CharacterFrame, CharacterSprite, DeformMesh, MeshInstance, SpriteMode,
};
use abyssal_sim::Vec2 as SimVec2;
use abyssal_sim::sim::ai::steering::Steering;
use abyssal_world::level::{Level, Vec2};

use super::deform::{Deformation, combine};

// Matches original behaviour: the numbers of level-creatures.md §12.
const MAX_GROUPS: i32 = 100;
/// How often the visible creatures are chosen (s).
const LOOK: f32 = 1.0;
const MARGIN: f32 = 500.0;
const WALL_CHECK: f32 = 5.0;
const WALL_RANGE: f32 = 5000.0;
/// Depth that counts as infinitely far.
const FAR: f32 = 10_000.0;
const LEAST_SCALE: f32 = 0.05;
/// Nothing is drawn below this zoom.
const LEAST_ZOOM: f32 = 0.05;

/// A view rectangle: left, top, width, height (Y up).
type View = [f32; 4];

/// The frame textures of a prefab: sprite, light sprite, mesh, light mesh.
type Textures = [Option<u32>; 4];

/// What is drawn of a creature.
#[derive(Debug, Default)]
pub struct Picture {
    /// Its sprite and its mesh.
    pub sprite: Option<CharacterSprite>,
    /// See `sprite`.
    pub mesh: Option<DeformMesh>,
    /// The same in the light map.
    pub light: Option<CharacterSprite>,
    /// See `light`.
    pub light_mesh: Option<DeformMesh>,
}

/// One creature (§12.4).
#[derive(Debug, Clone)]
struct Creature {
    prefab: usize,
    position: [f32; 2],
    velocity: [f32; 3],
    depth: f32,
    alpha: f32,
    flipped: bool,
    group: Option<usize>,
    steering: Steering,
    /// What the steering said last.
    steered: SimVec2,
    wall_check: f32,
    obstacle: [f32; 2],
    obstacle_distance: f32,
    flash: f32,
    wobble: f32,
    deformations: Vec<Deformation>,
    /// Which of them bend the body and which the light.
    bends: [Vec<usize>; 2],
}

/// The creatures of a level.
#[derive(Debug)]
pub struct BackCreatures {
    prefabs: Arc<BackgroundCreatures>,
    textures: Vec<Textures>,
    creatures: Vec<Creature>,
    /// The members of each group.
    groups: Vec<Vec<usize>>,
    /// Visible ones, deepest first.
    visible: Vec<usize>,
    look: f32,
    time: f32,
    rng: MtRandom,
    /// `BackgroundTextureColor`.
    tint: [u8; 4],
}

/// Largest and smallest corner of the picture of a prefab at `at` (§12.5
/// "Extents": every sprite widens the box of the ones before).
fn extents(p: &BackgroundCreature, at: [f32; 2], s: f32) -> [[f32; 2]; 2] {
    let (mut lo, mut hi) = (at, at);
    let mesh = |d: &Option<LevelDeformable>| d.as_ref().map(|d| d.sprite.clone());
    let sprites = [
        p.sprite.clone(),
        p.light_sprite.clone(),
        mesh(&p.deformable),
        mesh(&p.deformable_light),
    ];
    for d in sprites.iter().flatten() {
        let size = d.source_size();
        for k in 0..2 {
            lo[k] = lo[k].min(lo[k] - size[k] * d.origin[k] * s);
            hi[k] = hi[k].max(hi[k] + size[k] * (1.0 - d.origin[k]) * s);
        }
    }
    [lo, hi]
}

impl Creature {
    fn scale(&self, p: &BackgroundCreature) -> f32 {
        (1.0 - self.depth / FAR).max(LEAST_SCALE) * p.scale
    }

    /// Where it appears from a view centre (§12.6).
    fn seen_at(&self, centre: [f32; 2]) -> [f32; 2] {
        let k = self.depth.max(0.0) / FAR;
        [0, 1].map(|i| self.position[i] - (self.position[i] - centre[i]) * k)
    }

    /// Rotation, clockwise on screen.
    fn rotation(&self, p: &BackgroundCreature) -> f32 {
        if p.disable_rotation {
            return 0.0;
        }
        let a = (-self.velocity[1]).atan2(self.velocity[0]);
        if self.flipped {
            a - std::f32::consts::PI
        } else {
            a
        }
    }
}

impl BackCreatures {
    /// The creatures of a new level (§12.3): always the same ones for the
    /// same seed. `register` gives a sprite its frame texture, `rng` makes
    /// the phases (the unsynced stream).
    pub fn new(
        level: &Level,
        seed: i32,
        prefabs: Arc<BackgroundCreatures>,
        tint: [u8; 4],
        register: &mut dyn FnMut(&SpriteDef) -> Option<u32>,
        mut rng: MtRandom,
    ) -> Self {
        let params = &level.params;
        let keys: Vec<&str> = [
            Some(params.identifier.as_str()),
            params.old_identifier.as_deref(),
            Some(level.biome.as_str()),
        ]
        .into_iter()
        .flatten()
        .collect();
        let points: Vec<Vec2> = level
            .waypoints
            .iter()
            .filter(|w| !w.removed && w.submarine.is_none())
            .map(|w| w.position())
            .collect();
        let (creatures, groups) = match MtRandom::new(seed) {
            Ok(mut synced) => spawn(
                &prefabs.prefabs,
                &|p| p.commonness_in(&keys),
                &points,
                params.background_creature_amount,
                &mut synced,
                &mut rng,
            ),
            Err(e) => {
                tracing::warn!("background creatures: {e}");
                Default::default()
            }
        };
        let mut used = vec![false; prefabs.prefabs.len()];
        for c in &creatures {
            used[c.prefab] = true;
        }
        let textures = prefabs.prefabs.iter().zip(used).map(|(p, used)| {
            if !used {
                return Textures::default();
            }
            let mut of = |s: Option<&SpriteDef>| s.and_then(&mut *register);
            [
                of(p.sprite.as_ref()),
                of(p.light_sprite.as_ref()),
                of(p.deformable.as_ref().map(|d| &d.sprite)),
                of(p.deformable_light.as_ref().map(|d| &d.sprite)),
            ]
        });
        Self {
            textures: textures.collect(),
            creatures,
            groups,
            visible: Vec::new(),
            look: 0.0,
            time: 0.0,
            rng,
            tint,
            prefabs,
        }
    }

    /// How many there are, and how many of them are looked at (tests).
    #[cfg(test)]
    pub fn count(&self) -> (usize, usize) {
        (self.creatures.len(), self.visible.len())
    }

    /// Where the nearest visible creature with an ordinary size is (tests).
    #[cfg(test)]
    pub fn somebody(&self) -> Option<[f32; 2]> {
        let small = |&&i: &&usize| {
            let c = &self.creatures[i];
            self.prefabs.prefabs[c.prefab].scale <= 1.0 && c.alpha > 0.0
        };
        let i = self.visible.iter().rev().find(small)?;
        Some(self.creatures[*i].position)
    }

    /// One tick (§12.5): only the visible ones move. `centre` is the
    /// camera's, both in the simulation's world.
    pub fn tick(&mut self, dt: f32, view: View, centre: [f32; 2], level: &Level, noise: &NoiseMap) {
        self.time += dt;
        if self.look < 0.0 {
            self.look = LOOK;
            self.look_around(view, centre);
        } else {
            self.look -= dt;
        }
        for n in 0..self.visible.len() {
            self.step(self.visible[n], dt, level, noise);
        }
    }

    /// Chooses the visible creatures, deepest first.
    fn look_around(&mut self, [x, y, w, h]: View, centre: [f32; 2]) {
        let mut seen: Vec<usize> = (0..self.creatures.len())
            .filter(|&i| {
                let c = &self.creatures[i];
                let p = &self.prefabs.prefabs[c.prefab];
                let [lo, hi] = extents(p, c.seen_at(centre), c.scale(p));
                hi[0] >= x - MARGIN
                    && lo[0] <= x + w + MARGIN
                    && hi[1] >= y - h - MARGIN
                    && lo[1] <= y + MARGIN
            })
            .collect();
        seen.sort_by(|&a, &b| {
            let depth = |i: usize| self.creatures[i].depth;
            depth(b).total_cmp(&depth(a))
        });
        self.visible = seen;
    }

    fn step(&mut self, i: usize, dt: f32, level: &Level, noise: &NoiseMap) {
        let flock = self.creatures[i].group.map(|g| {
            let members = &self.groups[g];
            let n = members.len().max(1) as f32;
            let sum = |f: &dyn Fn(&Creature) -> f32| {
                members.iter().map(|&m| f(&self.creatures[m])).sum::<f32>() / n
            };
            let middle = [0, 1].map(|k| sum(&|c| c.position[k]));
            (middle, [0, 1].map(|k| sum(&|c| c.velocity[k])))
        });
        let c = &mut self.creatures[i];
        let p = &self.prefabs.prefabs[c.prefab];
        // 1.
        for k in 0..2 {
            c.position[k] += c.velocity[k] * dt;
        }
        c.depth = (c.depth + c.velocity[2] * dt).clamp(p.depth[0], p.depth[1].max(p.depth[0]));
        // 2.
        if p.flash_interval > 0.0 {
            c.flash -= dt;
            c.alpha = if c.flash > 0.0 {
                0.0
            } else {
                let t = -c.flash / p.flash_duration.max(f32::EPSILON);
                (t * std::f32::consts::PI).sin() * noise.sample(self.time, self.time * 0.5)
            };
            if c.flash < -p.flash_duration {
                c.flash = p.flash_interval;
            }
        }
        // 3.
        c.wall_check -= dt;
        if c.wall_check <= 0.0 {
            c.wall_check = WALL_CHECK;
            c.look_for_walls(level);
        }
        // 4.
        let to_sim = |v: [f32; 2]| SimVec2::new(v[0] / 100.0, v[1] / 100.0);
        if let Some((middle, velocity)) = flock {
            let at = c.position;
            let far = (middle[0] - at[0]).hypot(middle[1] - at[1]);
            if far > p.swarm_radius {
                let weight = (far / p.swarm_radius - 1.0) * p.speed;
                c.steering.seek_simple(to_sim(at), to_sim(middle), weight);
            }
            let pull = velocity.map(|v| v * p.swarm_cohesion);
            c.steering.manual(SimVec2::new(pull[0], pull[1]));
        }
        // 5.
        if p.wander_amount > 0.0 {
            c.steering.wander(c.steered, p.speed, value(&mut self.rng));
        }
        // 6.
        if c.obstacle != [0.0; 2] {
            let k = -(1.0 - c.obstacle_distance / WALL_RANGE) * p.speed;
            let away = c.obstacle.map(|v| v * k);
            c.steering.manual(SimVec2::new(away[0], away[1]));
        }
        // 7.
        c.steered = c.steering.update(p.speed, false);
        // 8.
        if p.wander_z_amount > 0.0 {
            c.wobble += range_f32(&mut self.rng, -p.wander_z_amount, p.wander_z_amount);
            c.velocity[2] = c.wobble.sin() * p.speed;
        }
        // 9.
        for (v, wanted) in c.velocity.iter_mut().zip([c.steered.x, c.steered.y]) {
            *v += (wanted - *v) * dt;
        }
        // 10.
        if c.velocity[0].abs() > 0.1 * p.speed {
            c.flipped = !p.disable_flipping && c.velocity[0] < 0.0;
        }
        // 11.
        for d in &mut c.deformations {
            d.update(dt, noise);
        }
    }

    /// Depths of the visible creatures, deepest first.
    pub fn depths(&self, zoom: f32) -> Vec<(usize, f32)> {
        if zoom <= LEAST_ZOOM {
            return Vec::new();
        }
        let of = |&i: &usize| (i, self.creatures[i].depth);
        self.visible.iter().map(of).collect()
    }

    /// The creature has a mesh (the batch restarts when that changes).
    pub fn has_mesh(&self, i: usize) -> bool {
        let p = self.creatures[i].prefab;
        self.prefabs.prefabs[p].deformable.is_some()
    }

    /// The picture of creature `i` seen from `centre` and its lights.
    pub fn draw(
        &self,
        i: usize,
        centre: [f32; 2],
        drift: [f32; 2],
        frame: &mut CharacterFrame,
    ) -> Picture {
        let c = &self.creatures[i];
        let p = &self.prefabs.prefabs[c.prefab];
        let [sprite, light, mesh, light_mesh] = self.textures[c.prefab];
        let alpha = (c.alpha.clamp(0.0, 1.0) * 255.0).trunc() / 255.0;
        if alpha <= 0.0 {
            return Picture::default();
        }
        let at = c.seen_at(centre);
        let at = [at[0] - drift[0], at[1] - drift[1]];
        let glow = [1.0, 1.0, 1.0, alpha];
        let mut color = glow;
        if p.fade_out {
            let k = (c.depth / p.fade_out_depth).clamp(0.0, 1.0);
            for (channel, tint) in color.iter_mut().zip(self.tint).take(3) {
                *channel = (255.0 + (f32::from(tint) - 255.0) * k).trunc() / 255.0;
            }
        }
        let flat = |def: &Option<SpriteDef>, texture: Option<u32>, color| {
            Some(c.sprite(p, def.as_ref()?, texture?, at, color))
        };
        let grids = &mut frame.grids;
        let mut bent =
            |def: &Option<LevelDeformable>, which: usize, texture: Option<u32>, color| {
                let bends = &c.bends[which];
                Some(c.mesh(p, def.as_ref()?, bends, texture?, at, color, grids))
            };
        Picture {
            mesh: bent(&p.deformable, 0, mesh, color),
            light_mesh: bent(&p.deformable_light, 1, light_mesh, glow),
            sprite: flat(&p.sprite, sprite, color),
            light: flat(&p.light_sprite, light, glow),
        }
    }
}

impl Creature {
    /// §12.5 step 3.
    fn look_for_walls(&mut self, level: &Level) {
        let [x, y] = self.position;
        self.obstacle = if y > level.height as f32 {
            [0.0, 1.0]
        } else if y < 0.0 {
            [0.0, -1.0]
        } else if x < 0.0 {
            [-1.0, 0.0]
        } else if x > level.width as f32 {
            [1.0, 0.0]
        } else {
            let here = Vec2::new(x, y);
            let near: Vec<Vec2> = level
                .cells_near(here, 1)
                .into_iter()
                .map(|c| level.geometry.centre(c) - here)
                .filter(|d| d.length() < WALL_RANGE)
                .collect();
            let mut sum = Vec2::ZERO;
            for d in &near {
                sum = sum + *d;
            }
            let mean = sum * (1.0 / near.len().max(1) as f32);
            let length = mean.length();
            if near.is_empty() || length <= 0.0 {
                [0.0; 2]
            } else {
                self.obstacle_distance = length;
                [mean.x / length, mean.y / length]
            }
        };
    }

    fn sprite(
        &self,
        p: &BackgroundCreature,
        def: &SpriteDef,
        texture: u32,
        at: [f32; 2],
        color: [f32; 4],
    ) -> CharacterSprite {
        let size = def.source_size();
        let s = self.scale(p);
        let mut src = def.source;
        if self.flipped {
            src = [src[0] + src[2], src[1], -src[2], src[3]];
        }
        CharacterSprite {
            texture,
            mask: None,
            depth: (self.depth / FAR).min(1.0),
            sprite: WorldSprite {
                pivot: at,
                offset: [-def.origin[0] * size[0] * s, -def.origin[1] * size[1] * s],
                size: [size[0] * s, size[1] * s],
                rotation: self.rotation(p),
                light: 0.0,
                src,
                color,
                body: 0.0,
                pad: [0.0; 3],
            },
        }
    }

    #[allow(clippy::too_many_arguments)] // what a mesh is made of
    fn mesh(
        &self,
        p: &BackgroundCreature,
        def: &LevelDeformable,
        bends: &[usize],
        texture: u32,
        at: [f32; 2],
        color: [f32; 4],
        grids: &mut Vec<[f32; 2]>,
    ) -> DeformMesh {
        let size = def.sprite.source_size();
        let active: Vec<&Deformation> = bends.iter().map(|&i| &self.deformations[i]).collect();
        let (res, grid, _) = combine(&active, size, self.flipped);
        let base = grids.len();
        grids.extend(grid);
        DeformMesh {
            texture,
            instance: MeshInstance {
                position: at,
                rotation: -self.rotation(p),
                mirror: if self.flipped { 1.0 } else { 0.0 },
                scale: [self.scale(p); 2],
                origin: [0, 1].map(|k| def.sprite.origin[k] * size[k]),
                src: def.sprite.source,
                color,
                cells: def.subdivisions.map(|n| n as f32),
                grid_res: res.map(|n| n as f32),
                grid_base: base as f32,
                mode: SpriteMode::Plain.value(),
                pad: [0.0; 2],
            },
        }
    }
}

/// The groups of a new level (§12.3): the creatures and the members of each
/// group.
fn spawn(
    prefabs: &[BackgroundCreature],
    weight: &dyn Fn(&BackgroundCreature) -> f32,
    points: &[Vec2],
    amount: i32,
    synced: &mut MtRandom,
    rng: &mut MtRandom,
) -> (Vec<Creature>, Vec<Vec<usize>>) {
    let mut left: Vec<usize> = (0..prefabs.len()).collect();
    let mut creatures: Vec<Creature> = Vec::new();
    let mut groups = Vec::new();
    for _ in 0..amount.min(MAX_GROUPS) {
        let centre = match points.len() {
            0 => vector(synced, 2000.0),
            n => {
                let p = points[synced.next_below(n as i32) as usize];
                let o = vector(synced, 200.0);
                [p.x.trunc() - 3.0 + o[0], p.y.trunc() + 3.0 + o[1]]
            }
        };
        let weights: Vec<f32> = left.iter().map(|&i| weight(&prefabs[i])).collect();
        // Matches original behaviour: without any weight the first one comes.
        let Some(chosen) = weighted_index(synced, &weights).or((!left.is_empty()).then_some(0))
        else {
            break;
        };
        let k = left[chosen];
        let p = &prefabs[k];
        let count = range_i32(synced, p.swarm[0], p.swarm[1].saturating_add(1));
        let first = creatures.len();
        for _ in 0..count {
            let r = range_f32(synced, 0.0, p.swarm_radius);
            let o = vector(synced, r);
            let at = [centre[0] + o[0], centre[1] + o[1]];
            creatures.push(creature(k, p, at, synced, rng));
        }
        if count > 1 {
            for c in &mut creatures[first..] {
                c.group = Some(groups.len());
            }
            groups.push((first..creatures.len()).collect());
        }
        let there = creatures.iter().filter(|c| c.prefab == k).count();
        if there as i64 > i64::from(p.max_count) {
            left.remove(chosen);
            if left.is_empty() {
                break;
            }
        }
    }
    (creatures, groups)
}

/// One creature (§12.4).
fn creature(
    prefab: usize,
    p: &BackgroundCreature,
    position: [f32; 2],
    synced: &mut MtRandom,
    rng: &mut MtRandom,
) -> Creature {
    let steering = Steering::new(range_f32(rng, 0.0, std::f32::consts::TAU), 0.0);
    let velocity = [
        range_f32(synced, -p.speed, p.speed),
        range_f32(synced, -p.speed, p.speed),
        range_f32(synced, 0.0, p.wander_z_amount),
    ];
    let depth = range_f32(synced, p.depth[0], p.depth[1]);
    let wall_check = range_f32(synced, 0.0, WALL_CHECK);
    let noise = abyssal_core::perlin::noise_map();
    let mut deformations: Vec<Deformation> = Vec::new();
    let mut bends = [Vec::new(), Vec::new()];
    let body = p.deformable.as_ref().map_or(&[][..], |d| &d.deformations);
    for (which, def) in [&p.deformable, &p.deformable_light].into_iter().enumerate() {
        let mut fresh = 0;
        for d in def.iter().flat_map(|d| &d.deformations) {
            let shared = deformations.iter().position(|o| {
                d.sync >= 0 && o.params.sync == d.sync && o.params.type_name == d.type_name
            });
            let index = match shared {
                Some(i) => i,
                None => {
                    // A light's new deformation takes the numbers of the
                    // body's at the same place.
                    let Some(params) = body.get(fresh) else {
                        tracing::warn!(
                            "{}: more light deformations than the body has",
                            p.identifier
                        );
                        continue;
                    };
                    fresh += 1;
                    deformations.push(Deformation::new(params, rng, noise));
                    deformations.len() - 1
                }
            };
            bends[which].push(index);
        }
    }
    Creature {
        prefab,
        position,
        velocity,
        depth,
        alpha: 1.0,
        flipped: false,
        group: None,
        steering,
        steered: SimVec2::ZERO,
        wall_check,
        obstacle: [0.0; 2],
        obstacle_distance: 0.0,
        flash: range_f32(rng, 0.0, p.flash_interval),
        wobble: 0.0,
        deformations,
        bends,
    }
}

#[cfg(test)]
#[path = "background_creatures_tests.rs"]
mod tests;
