// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The placed level objects in the game view: which ones are visible, their
//! swing, scale pulse, deformations and lights, their particle emitters and
//! sounds, and the draw lists of the three layers.
//!
//! Rules: `docs/specs/level-objects.md` §4.8 (grid), §5.6 (water flow), §6
//! (presentation); frame placement: `docs/specs/level-rendering.md` §4.
//!
//! What is bound to a trigger follows the simulation's triggers
//! ([`LevelObjectViews::set_states`]). Nothing pushes the positional
//! deformations yet (§6.3).

use abyssal_core::collections::HashSet;
use std::sync::Arc;

use abyssal_content::level_objects::{LevelObjectPrefab, LevelObjectPrefabs, TriggerDef};
use abyssal_content::prefabs::particles::ParticlePrefabs;
use abyssal_content::prefabs::sprite::SpriteDef;
use abyssal_content::round_sound::RoundSound;
use abyssal_core::perlin::NoiseMap;
use abyssal_core::random::{GameRng, range_f32};
use abyssal_render::world::characters::{
    CharacterFrame, CharacterSprite, DeformMesh, MeshInstance, SpriteMode,
};
use abyssal_render::world::{LevelLayer, LevelObjectRun, WorldLight, WorldSprite};
use abyssal_sim::sim::level_triggers::LevelObjectView;
use abyssal_world::level::Level;
use abyssal_world::level::objects::LevelObject;
use abyssal_xml::values;

use super::background_creatures::BackCreatures;
use super::deform::{Deformation, combine};
use super::particles::emitter::{EmitCall, EmitterState, emit};
use super::particles::{Env, ParticleSystem};
use super::scene::light_brightness;

/// Side of a grid bucket (§4.1).
const BUCKET: f32 = 2000.0;
/// Most objects of one visible list (§6.4).
const MAX_VISIBLE: usize = 600;
/// Parallax per unit of depth (§6.5).
const PARALLAX: f32 = 0.0001;
/// Depth at which a deformable sprite reaches the background tint (§6.5).
const DEFORMABLE_FADE: f32 = 5000.0;

/// A view rectangle: left, top, width, height (Y up).
type View = [f32; 4];

/// The water flow of one trigger (§5.6).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Flow {
    /// The trigger.
    trigger: usize,
    position: [f32; 2],
    radius: f32,
    velocity: [f32; 2],
}

impl Flow {
    /// The flow at a point for the trigger's fluctuation: falls off
    /// linearly to the collider's radius.
    fn at(&self, p: [f32; 2], fluctuation: f32) -> [f32; 2] {
        let d = (p[0] - self.position[0]).hypot(p[1] - self.position[1]);
        let velocity = self.velocity.map(|v| v * fluctuation);
        let v2 = velocity[0].powi(2) + velocity[1].powi(2);
        if v2 < 0.1 || d > self.radius || self.radius <= 0.0 {
            return [0.0; 2];
        }
        let k = 1.0 - d / self.radius;
        velocity.map(|v| v * k)
    }
}

/// A light of a prefab, ready to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LightView {
    texture: u32,
    origin: [f32; 2],
}

/// What the instances of one prefab share.
#[derive(Debug, Clone, Default)]
struct PrefabView {
    /// Frame texture of each sprite.
    sprites: Vec<Option<u32>>,
    deformable: Option<u32>,
    /// Scene texture of each light (trigger-bound ones included).
    lights: Vec<Option<LightView>>,
    /// Sprites and deformable sprite of each override slot (§2.5).
    overrides: Vec<(Vec<Option<u32>>, Option<u32>)>,
}

/// One object with its presentation state.
#[derive(Debug, Clone)]
struct ObjectView {
    prefab: usize,
    position: [f32; 2],
    z: f32,
    scale: f32,
    /// θ (radians, clockwise on screen).
    rotation: f32,
    /// Index into the prefab's sprites.
    sprite: Option<usize>,
    swing_phase: f32,
    swing_amount: f32,
    pulse_phase: f32,
    pulse: [f32; 2],
    /// ρ and the scale of this tick.
    shown_rotation: f32,
    shown_scale: [f32; 2],
    deformations: Vec<Deformation>,
    emitters: Vec<EmitterState>,
    flows: Vec<Flow>,
    /// The state of its triggers; `None` until the simulation tells.
    state: Option<LevelObjectView>,
}

/// A sound that runs while the listener is in its range (§6.2 step 6).
#[derive(Debug, Clone, Copy)]
pub struct ObjectSound<'a> {
    /// Object and sound number.
    pub key: (u32, u32),
    /// The sound.
    pub sound: &'a RoundSound,
    /// World position.
    pub position: [f32; 2],
    /// Its trigger is on (or it has none); else it fades out.
    pub on: bool,
}

/// The bucket range a view covers (§6.4): x0, y0, x1, y1, inclusive.
type Buckets = [i32; 4];

/// The level's objects.
#[derive(Debug)]
pub struct LevelObjectViews {
    prefabs: Arc<LevelObjectPrefabs>,
    views: Vec<PrefabView>,
    objects: Vec<ObjectView>,
    /// Buckets by column, then row; objects ascending by depth.
    grid: Vec<Vec<u32>>,
    size: [i32; 2],
    /// `BottomPos`.
    bottom: f32,
    /// Level height: lights above it are skipped.
    height: f32,
    /// `BackgroundTextureColor`.
    tint: [u8; 4],
    /// Visible objects by [`LevelLayer`], far to near.
    visible: [Vec<u32>; 3],
    shown: Option<Buckets>,
    /// Seconds until the lists may follow the camera again.
    wait: f32,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A local point turned by the object rotation θ (§4.7 step 4).
fn turned(p: [f32; 2], theta: f32) -> [f32; 2] {
    let (s, c) = theta.sin_cos();
    [c * p[0] + s * p[1], -s * p[0] + c * p[1]]
}

/// A point of the object's own space in the world (§6.2 "local to world").
fn local_to_world(o: &ObjectView, p: [f32; 2]) -> [f32; 2] {
    let t = turned([p[0] * o.scale, p[1] * o.scale], o.rotation);
    [o.position[0] + t[0], o.position[1] + t[1]]
}

/// Where an object at depth `z` appears from a view centre (§6.5).
fn parallax(p: [f32; 2], z: f32, centre: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|i| p[i] - (p[i] - centre[i]) * z * PARALLAX)
}

/// The sprite colour at depth `z` (§6.5): toward colour × background tint,
/// reached at `fade`.
fn depth_color(color: [u8; 4], tint: [u8; 4], z: f32, fade: f32) -> [f32; 4] {
    let t = if fade > 0.0 {
        (z / fade).clamp(0.0, 1.0)
    } else if z > 0.0 {
        1.0
    } else {
        0.0
    };
    std::array::from_fn(|i| {
        let c = f32::from(color[i]);
        let far = (c * f32::from(tint[i]) / 255.0).trunc();
        lerp(c, far, t).trunc() / 255.0
    })
}

/// The layer of a depth (§6.4 step 4).
fn layer_of(z: f32) -> LevelLayer {
    if z >= 0.0 {
        LevelLayer::Back
    } else if z < -1.0 {
        LevelLayer::Front
    } else {
        LevelLayer::Mid
    }
}

fn number(t: &TriggerDef, name: &str) -> Option<f32> {
    t.element
        .attr(name)
        .and_then(|v| values::parse_f32(v.trim()).ok())
}

/// Width, height and radius of a trigger's body (0 = not given), scaled.
fn trigger_size(t: &TriggerDef, scale: f32) -> [f32; 3] {
    ["width", "height", "radius"].map(|n| number(t, n).unwrap_or(0.0) * scale)
}

/// The flow of a trigger at full strength (§5.6); `None` = none.
fn trigger_flow(
    trigger: usize,
    t: &TriggerDef,
    scale: f32,
    theta: f32,
    position: [f32; 2],
) -> Option<Flow> {
    // A value without a comma is the x component (§3.1).
    let force = t.element.attr("force")?;
    let force = if force.contains(',') {
        values::parse_vec2(force).ok()?
    } else {
        [values::parse_f32(force.trim()).ok()?, 0.0]
    };
    if force == [0.0; 2] {
        return None;
    }
    // Matches original behaviour: factors 1000 and 60 (the fixed step).
    let factor = match t.element.attr("forcemode").map(str::trim) {
        Some("LimitVelocity") => return None,
        Some("Acceleration") => 1000.0,
        Some("Impulse") => 60.0,
        _ => 1.0,
    };
    let mut velocity = turned(force, theta).map(|v| v * factor);
    let limit = number(t, "forcevelocitylimit").unwrap_or(f32::MAX);
    let length = velocity[0].hypot(velocity[1]);
    if length > limit {
        velocity = velocity.map(|v| v / length * limit);
    }
    let [w, h, r] = trigger_size(t, scale);
    let radius = r.max(w / 2.0).max(h / 2.0);
    (radius > 0.0).then_some(Flow {
        trigger,
        position,
        radius,
        velocity,
    })
}

/// A growing box: min x, min y, max x, max y.
#[derive(Debug, Clone, Copy)]
struct Bounds([f32; 4]);

impl Bounds {
    fn add(&mut self, p: [f32; 2], half: [f32; 2]) {
        let b = &mut self.0;
        b[0] = b[0].min(p[0] - half[0]);
        b[1] = b[1].min(p[1] - half[1]);
        b[2] = b[2].max(p[0] + half[0]);
        b[3] = b[3].max(p[1] + half[1]);
    }
}

/// The box of a sprite placed on an object (§4.8 step 2).
fn sprite_bounds(o: &ObjectView, size: [f32; 2], origin: [f32; 2]) -> Bounds {
    let half = [size[0] * o.scale / 2.0, size[1] * o.scale / 2.0];
    let pivot = [
        half[0] - origin[0] * size[0] * o.scale,
        origin[1] * size[1] * o.scale - half[1],
    ];
    let mut out = Bounds([f32::MAX, f32::MAX, f32::MIN, f32::MIN]);
    for corner in [[-1.0, -1.0], [-1.0, 1.0], [1.0, 1.0], [1.0, -1.0]] {
        let p = turned(
            [
                pivot[0] + corner[0] * half[0],
                pivot[1] + corner[1] * half[1],
            ],
            o.rotation,
        );
        out.add([o.position[0] + p[0], o.position[1] + p[1]], [0.0; 2]);
    }
    out
}

/// Registers a sprite's texture: its index, or `None` when it is missing.
pub type Register<'a> = dyn FnMut(&SpriteDef) -> Option<u32> + 'a;

impl LevelObjectViews {
    /// The views of `level`'s objects. `frame_texture` registers a sprite
    /// with the character pass, `scene_texture` a light texture with the
    /// scene (`default_light` is the light texture otherwise); only the
    /// prefabs the level uses are registered. The phases come from `rng`
    /// (the unsynced stream).
    #[allow(clippy::too_many_arguments)] // the registries of the view
    pub fn new(
        level: &Level,
        prefabs: Arc<LevelObjectPrefabs>,
        tint: [u8; 4],
        particles: &ParticlePrefabs,
        frame_texture: &mut Register<'_>,
        scene_texture: &mut Register<'_>,
        default_light: Option<u32>,
        rng: &mut impl GameRng,
    ) -> Self {
        let noise = abyssal_core::perlin::noise_map();
        let bottom = level.sea_floor.bottom_pos;
        let mut out = Self {
            views: vec![PrefabView::default(); prefabs.prefabs.len()],
            objects: Vec::with_capacity(level.objects.len()),
            grid: Vec::new(),
            size: [level.width / 2000, (level.height - bottom) / 2000].map(|n| n.max(0)),
            bottom: bottom as f32,
            height: level.height as f32,
            tint,
            visible: Default::default(),
            shown: None,
            wait: 0.0,
            prefabs: Arc::clone(&prefabs),
        };
        out.grid = vec![Vec::new(); (out.size[0] * out.size[1]) as usize];
        let mut registered = HashSet::default();
        for placed in &level.objects {
            let Some(prefab) = prefabs.prefabs.get(placed.prefab) else {
                continue;
            };
            if registered.insert(placed.prefab) {
                let v = &prefab.visual;
                out.views[placed.prefab] = PrefabView {
                    sprites: v.sprites.iter().map(&mut *frame_texture).collect(),
                    deformable: v.deformable.as_ref().and_then(|d| frame_texture(&d.sprite)),
                    lights: v
                        .lights
                        .iter()
                        .map(|l| match &l.item.texture {
                            Some(s) => scene_texture(s).map(|texture| LightView {
                                texture,
                                origin: s.origin,
                            }),
                            None => default_light.map(|texture| LightView {
                                texture,
                                origin: WorldLight::CENTRED,
                            }),
                        })
                        .collect(),
                    overrides: prefab
                        .overrides
                        .iter()
                        .map(|o| {
                            o.as_ref().map_or_else(Default::default, |o| {
                                let v = &o.visual;
                                (
                                    v.sprites.iter().map(&mut *frame_texture).collect(),
                                    v.deformable.as_ref().and_then(|d| frame_texture(&d.sprite)),
                                )
                            })
                        })
                        .collect(),
                };
            }
            out.add(placed, prefab, particles, rng, noise);
        }
        out.log();
        out
    }

    /// Lists the prefabs in the level with an example position each (for
    /// finding them with `--camera`).
    fn log(&self) {
        if !tracing::enabled!(tracing::Level::DEBUG) {
            return;
        }
        for (i, p) in self.prefabs.prefabs.iter().enumerate() {
            let mut of_prefab = self.objects.iter().filter(|o| o.prefab == i);
            if let Some(o) = of_prefab.next() {
                tracing::debug!(
                    "level objects: {} × {}, one at {:.0},{:.0} depth {:.1}",
                    1 + of_prefab.count(),
                    p.identifier,
                    o.position[0],
                    o.position[1],
                    o.z
                );
            }
        }
    }

    fn add(
        &mut self,
        placed: &LevelObject,
        prefab: &LevelObjectPrefab,
        particles: &ParticlePrefabs,
        rng: &mut impl GameRng,
        noise: &NoiseMap,
    ) {
        let v = &prefab.visual;
        let [x, y, z] = placed.position;
        let mut o = ObjectView {
            prefab: placed.prefab,
            position: [x, y],
            z,
            scale: placed.scale,
            rotation: placed.rotation,
            sprite: usize::try_from(placed.sprite_index).ok(),
            swing_phase: range_f32(rng, 0.0, std::f32::consts::TAU),
            swing_amount: prefab.swing_amount,
            pulse_phase: range_f32(rng, 0.0, std::f32::consts::TAU),
            pulse: prefab.scale_oscillation,
            shown_rotation: placed.rotation,
            shown_scale: [placed.scale; 2],
            deformations: v
                .deformable
                .iter()
                .filter(|d| !d.in_trigger)
                .flat_map(|d| &d.deformations)
                .map(|d| Deformation::new(d, rng, noise))
                .collect(),
            emitters: vec![EmitterState::default(); v.emitters.len()],
            flows: Vec::new(),
            state: None,
        };
        o.flows = prefab
            .triggers
            .iter()
            .zip(&placed.triggers)
            .enumerate()
            .filter_map(|(k, (t, p))| trigger_flow(k, t, o.scale, o.rotation, [p.x, p.y]))
            .collect();
        // §4.8: the box of the sprite, triggers and particles. Without a
        // sprite it starts at the world origin (original quirk).
        let sprite = o
            .sprite_of(prefab.sprites.len())
            .and_then(|i| prefab.sprites.get(i))
            .or(prefab.deformable_sprite.as_ref());
        let mut b = sprite.map_or(Bounds([0.0; 4]), |s| sprite_bounds(&o, s.size, s.origin));
        b.0 = [b.0[0] - z, b.0[1] - z, b.0[2] + z, b.0[3] + z];
        for (t, p) in prefab.triggers.iter().zip(&placed.triggers) {
            let [w, h, r] = trigger_size(t, o.scale);
            if w.max(h).max(r) > 0.0 {
                let (s, c) = o.rotation.sin_cos();
                let half = [w / 2.0 + r, h / 2.0 + r];
                b.add(
                    [p.x, p.y],
                    [
                        c.abs() * half[0] + s.abs() * half[1],
                        s.abs() * half[0] + c.abs() * half[1],
                    ],
                );
            }
        }
        for e in &v.emitters {
            if let Some(half) = particle_reach(particles, &e.item.emitter) {
                b.add(o.position, [half, half]);
            }
        }
        b.0[1] -= self.bottom;
        b.0[3] -= self.bottom;
        // §4.8 step 4: a tiny jitter keeps equal depths apart.
        o.z += ((b.0[0] + b.0[1]) % 100.0) * 0.00001;
        let index = self.objects.len() as u32;
        let depth = o.z;
        self.objects.push(o);
        let Some([x0, y0, x1, y1]) =
            clamp_buckets(b.0.map(|v| (v / BUCKET).floor() as i32), self.size)
        else {
            return;
        };
        for bx in x0..=x1 {
            for by in y0..=y1 {
                let bucket = &mut self.grid[(bx * self.size[1] + by) as usize];
                let at = bucket.partition_point(|&i| {
                    // The new object is not in a bucket yet.
                    self.objects[i as usize].z < depth
                });
                bucket.insert(at, index);
            }
        }
    }

    fn prefab(&self, o: &ObjectView) -> &LevelObjectPrefab {
        &self.prefabs.prefabs[o.prefab]
    }

    /// The active prefab (§2.5): the override of the last triggered
    /// trigger that has one.
    fn active(&self, o: &ObjectView) -> &LevelObjectPrefab {
        let p = self.prefab(o);
        o.state
            .as_ref()
            .and_then(|s| p.overrides.get(s.active?)?.as_deref())
            .unwrap_or(p)
    }

    /// The simulation's triggers (§5.3) of the objects that can change, by
    /// place; every tick. An object that is gone for good leaves the lists. `states` gets the
    /// old ones, whose lists the next tick fills again.
    pub fn set_states(&mut self, states: &mut [(u32, LevelObjectView)]) {
        for (k, s) in states {
            let Some(o) = self.objects.get_mut(*k as usize) else {
                continue;
            };
            let old = o.state.get_or_insert_default();
            if s.hidden && !old.hidden {
                self.shown = None;
            }
            std::mem::swap(old, s);
        }
    }

    /// Can the object ever be seen (§6.1)?
    fn can_be_visible(&self, o: &ObjectView) -> bool {
        let p = self.prefab(o);
        if o.state.as_ref().is_some_and(|s| s.hidden) {
            return false;
        }
        (o.sprite.is_some() && !p.sprites.is_empty())
            || p.visual.deformable.is_some()
            || !p.visual.emitters.is_empty()
            || p.overrides
                .iter()
                .flatten()
                .any(|o| !o.sprites.is_empty() || o.deformable_sprite.is_some())
    }

    /// Follows the camera (§6.4): rebuilds the visible lists when the view
    /// (world) covers other buckets. `elapsed` seconds passed since the
    /// last call.
    pub fn update_visible(&mut self, view: View, zoom: f32, elapsed: f32) {
        self.wait -= elapsed;
        let index = |v: f32| (v / BUCKET).floor() as i32;
        let covered = clamp_buckets(
            [
                index(view[0]),
                index(view[1] - view[3] - self.bottom),
                index(view[0] + view[2]) + 1,
                index(view[1] - self.bottom) + 1,
            ],
            self.size,
        );
        let Some(covered) = covered else {
            for list in &mut self.visible {
                list.clear();
            }
            self.shown = None;
            return;
        };
        if self.shown == Some(covered) || (self.shown.is_some() && self.wait > 0.0) {
            return;
        }
        let mut lists: [Vec<u32>; 3] = Default::default();
        let mut seen = HashSet::default();
        let [x0, y0, x1, y1] = covered;
        let middle = [(x0 + x1) / 2, (y0 + y1) / 2];
        let others = (x0..=x1)
            .flat_map(|x| (y0..=y1).map(move |y| [x, y]))
            .filter(|b| *b != middle);
        for [x, y] in std::iter::once(middle).chain(others) {
            for &i in &self.grid[(x * self.size[1] + y) as usize] {
                let o = &self.objects[i as usize];
                if !self.can_be_visible(o) || self.too_small(o, zoom) {
                    continue;
                }
                let list = &mut lists[layer_of(o.z) as usize];
                if list.len() >= MAX_VISIBLE || !seen.insert(i) {
                    continue;
                }
                let at = list.partition_point(|&k| self.objects[k as usize].z <= o.z);
                list.insert(at, i);
            }
        }
        for list in &mut lists {
            list.reverse();
        }
        self.visible = lists;
        self.shown = Some(covered);
        if zoom < 0.1 {
            self.wait = lerp(1.0, 0.0, zoom * 10.0);
        }
    }

    /// Left out when zoomed far out (§6.4 step 3).
    fn too_small(&self, o: &ObjectView, zoom: f32) -> bool {
        if zoom >= 0.05 {
            return false;
        }
        let p = self.prefab(o);
        let side = |s: [f32; 2]| s[0].min(s[1]) * zoom;
        let least = lerp(10.0, 5.0, (zoom * 20.0).min(1.0));
        o.sprite_of(p.sprites.len())
            .and_then(|i| p.sprites.get(i))
            .is_some_and(|s| side(s.size) < 5.0)
            || p.deformable_sprite.is_some_and(|s| side(s.size) < least)
            || o.z > lerp(5000.0, 500.0, (0.05 - zoom) * 20.0)
    }

    /// One tick of the visible objects (§6.2): motion, deformations and
    /// particles.
    pub fn tick(&mut self, dt: f32, particles: &mut ParticleSystem, env: &Env, noise: &NoiseMap) {
        for list in &self.visible {
            for &i in list {
                let o = &mut self.objects[i as usize];
                let p = &self.prefabs.prefabs[o.prefab];
                let active = o
                    .state
                    .as_ref()
                    .and_then(|s| p.overrides.get(s.active?)?.as_deref())
                    .unwrap_or(p);
                o.animate(active, dt);
                if let Some(d) = &active.visual.deformable {
                    o.push(&d.sprite, dt);
                }
                for d in &mut o.deformations {
                    d.update(dt, noise);
                }
                for (k, e) in p.visual.emitters.iter().enumerate() {
                    if !o.on(e.trigger) {
                        continue;
                    }
                    let mut call = EmitCall::new(dt, local_to_world(o, e.item.position));
                    if e.item.emitter.copy_entity_angle {
                        call.angle = -o.shown_rotation + std::f32::consts::PI;
                    }
                    emit(particles, env, &e.item.emitter, &mut o.emitters[k], &call);
                }
            }
        }
    }

    /// The water flow at the view centre (`level-rendering.md` §3.2 step
    /// 4): the strongest flow of every visible object, summed.
    pub fn flow(&self, centre: [f32; 2]) -> [f32; 2] {
        let mut sum = [0.0f32; 2];
        for &i in self.visible.iter().flatten() {
            let o = &self.objects[i as usize];
            let strongest = o
                .flows
                .iter()
                .map(|f| {
                    let k = o
                        .state
                        .as_ref()
                        .and_then(|s| s.fluctuation.get(f.trigger))
                        .copied()
                        .unwrap_or(1.0);
                    f.at(centre, k)
                })
                .fold([0.0f32; 2], |a, b| {
                    let len = |v: [f32; 2]| v[0] * v[0] + v[1] * v[1];
                    if len(b) > len(a) { b } else { a }
                });
            sum = [sum[0] + strongest[0], sum[1] + strongest[1]];
        }
        sum
    }

    /// The sounds of the visible objects (§6.2 step 6).
    pub fn sounds(&self) -> Vec<ObjectSound<'_>> {
        let mut out = Vec::new();
        for &i in self.visible.iter().flatten() {
            let o = &self.objects[i as usize];
            for (k, s) in self.prefab(o).visual.sounds.iter().enumerate() {
                out.push(ObjectSound {
                    key: (i, k as u32),
                    sound: &s.item.sound,
                    position: local_to_world(o, s.item.position),
                    on: o.on(s.trigger),
                });
            }
        }
        out
    }

    /// The lights of the visible objects whose reach touches the view
    /// (world), as background lights in the drawn frame (§6.2 step 3).
    pub fn lights(&self, view: View, time: f32, drift: [f32; 2]) -> Vec<WorldLight> {
        let centre = [view[0] + view[2] / 2.0, view[1] - view[3] / 2.0];
        let mut out = Vec::new();
        for &i in self.visible.iter().flatten() {
            let o = &self.objects[i as usize];
            let lights = &self.prefab(o).visual.lights;
            for (light, texture) in lights.iter().zip(&self.views[o.prefab].lights) {
                let (true, Some(texture)) = (o.on(light.trigger), texture) else {
                    continue;
                };
                let def = &light.item;
                let p = parallax(o.position, o.z, centre);
                let reach = def.range * 2.0;
                if p[1] > self.height
                    || p[0] + reach < view[0]
                    || p[0] - reach > view[0] + view[2]
                    || p[1] - reach > view[1]
                    || p[1] + reach < view[1] - view[3]
                {
                    continue;
                }
                let anim = abyssal_render::world::LightAnim {
                    flicker: def.flicker,
                    flicker_speed: def.flicker_speed,
                    pulse_frequency: def.pulse_frequency,
                    pulse_amount: def.pulse_amount,
                    blink_frequency: def.blink_frequency,
                };
                let a = light_brightness(&anim, time);
                out.push(WorldLight {
                    position: [p[0] - drift[0], p[1] - drift[1]],
                    range: def.range,
                    // A plain sprite: every channel × brightness
                    // (`world-rendering.md` §4.4).
                    color: def.color.map(|c| f32::from(c) / 255.0 * a),
                    texture: texture.texture,
                    cast_shadows: false,
                    behind_subs: true,
                    anim: Default::default(),
                    origin: texture.origin,
                    rotation: -o.shown_rotation,
                });
            }
        }
        out
    }

    /// Adds the three layers to the frame (§6.5), seen from `centre`
    /// (world); `creatures` swim between the back ones
    /// (`level-creatures.md` §12.6).
    pub fn draw(
        &self,
        centre: [f32; 2],
        drift: [f32; 2],
        zoom: f32,
        creatures: Option<&BackCreatures>,
        frame: &mut CharacterFrame,
    ) {
        let swimming = creatures.map_or_else(Vec::new, |c| c.depths(zoom));
        let mut swimming = swimming.into_iter().peekable();
        let mut glow: (Vec<CharacterSprite>, Vec<DeformMesh>) = Default::default();
        for (layer, list) in self.visible.iter().enumerate() {
            let mut runs: Vec<LevelObjectRun> = Vec::new();
            let mut deformable = None;
            let back = layer == LevelLayer::Back as usize;
            // Whoever is at least as deep as the next object comes first.
            let mut swim = |next: f32,
                            runs: &mut Vec<LevelObjectRun>,
                            deformable: &mut Option<bool>,
                            frame: &mut CharacterFrame| {
                let Some(all) = creatures.filter(|_| back) else {
                    return;
                };
                while let Some((i, _)) = swimming.next_if(|(_, depth)| *depth >= next) {
                    let has = all.has_mesh(i);
                    if *deformable != Some(has) {
                        runs.push(LevelObjectRun::default());
                        *deformable = Some(has);
                    }
                    let p = all.draw(i, centre, drift, frame);
                    glow.0.extend(p.light);
                    glow.1.extend(p.light_mesh);
                    if let Some(run) = runs.last_mut() {
                        run.sprites.extend(p.sprite);
                        run.meshes.extend(p.mesh);
                    }
                }
            };
            for &i in list {
                let o = &self.objects[i as usize];
                swim(o.z, &mut runs, &mut deformable, frame);
                let p = self.prefab(o);
                let view = &self.views[o.prefab];
                let active = self.active(o);
                let slot = o
                    .state
                    .as_ref()
                    .and_then(|s| s.active)
                    .and_then(|k| view.overrides.get(k));
                let own = (&view.sprites, view.deformable);
                let theirs = slot.map_or(own, |s| (&s.0, s.1));
                // The sprite is the active prefab's when it has any.
                let (sprites, textures) = if active.visual.sprites.is_empty() {
                    (&p.visual.sprites, own.0)
                } else {
                    (&active.visual.sprites, theirs.0)
                };
                let has = active.visual.deformable.is_some();
                // The batch restarts when this changes.
                if deformable != Some(has) {
                    runs.push(LevelObjectRun::default());
                    deformable = Some(has);
                }
                let Some(run) = runs.last_mut() else {
                    continue;
                };
                let at = parallax(o.position, o.z, centre);
                let at = [at[0] - drift[0], at[1] - drift[1]];
                if let Some(s) = o.sprite_of(sprites.len())
                    && let (Some(def), Some(Some(texture))) = (sprites.get(s), textures.get(s))
                {
                    let color = depth_color(p.sprite_color, self.tint, o.z, p.fade_out_depth);
                    run.sprites.push(sprite(o, def, *texture, at, color));
                }
                if let (Some(d), Some(texture)) = (&active.visual.deformable, theirs.1) {
                    let size = d.sprite.source_size();
                    let active: Vec<&Deformation> = o.deformations.iter().collect();
                    let (res, grid, _) = combine(&active, size, false);
                    let base = frame.grids.len();
                    frame.grids.extend(grid);
                    run.meshes.push(DeformMesh {
                        texture,
                        instance: MeshInstance {
                            position: at,
                            rotation: -o.shown_rotation,
                            mirror: 0.0,
                            scale: o.shown_scale,
                            origin: [d.sprite.origin[0] * size[0], d.sprite.origin[1] * size[1]],
                            src: d.sprite.source,
                            color: depth_color(p.sprite_color, self.tint, o.z, DEFORMABLE_FADE),
                            cells: d.subdivisions.map(|n| n as f32),
                            grid_res: res.map(|n| n as f32),
                            grid_base: base as f32,
                            mode: SpriteMode::Plain.value(),
                            pad: [0.0; 2],
                        },
                    });
                }
            }
            swim(f32::NEG_INFINITY, &mut runs, &mut deformable, frame);
            frame.level_objects[layer] = runs;
        }
        frame.background_lights.sprites = glow.0;
        frame.background_lights.meshes = glow.1;
    }
}

impl ObjectView {
    /// The sprite of a list of `count` (§4.7 "current sprite").
    fn sprite_of(&self, count: usize) -> Option<usize> {
        self.sprite.filter(|_| count > 0).map(|i| i % count)
    }

    /// Something bound to `trigger` runs (§2.4).
    fn on(&self, trigger: Option<usize>) -> bool {
        trigger.is_none_or(|t| {
            self.state
                .as_ref()
                .is_some_and(|s| s.triggered.get(t).copied().unwrap_or(false))
        })
    }

    /// What moves through the object's triggers pushes its pliable parts
    /// aside (§6.3).
    fn push(&mut self, sprite: &SpriteDef, dt: f32) {
        let Some(state) = self.state.as_ref().filter(|s| !s.pushes.is_empty()) else {
            return;
        };
        let size = sprite.source_size();
        let k = self.scale;
        if size[0] <= 0.0 || size[1] <= 0.0 || k <= 0.0 {
            return;
        }
        let (sin, cos) = self.shown_rotation.sin_cos();
        let turn = |v: [f32; 2]| [v[0] * cos - v[1] * sin, v[0] * sin + v[1] * cos];
        for p in &state.pushes {
            let at = turn([p.at[0] - self.position[0], p.at[1] - self.position[1]]);
            let at = [
                at[0] / (k * size[0]) + sprite.origin[0],
                -at[1] / (k * size[1]) + sprite.origin[1],
            ];
            let moved = turn(p.moved);
            let moved = [moved[0] / (k * size[0]), -moved[1] / (k * size[1])];
            for d in self.deformations.iter_mut().filter(|d| d.is_pushed()) {
                d.push(at, moved, dt);
            }
        }
    }

    /// Swing and scale pulse of one tick (§6.2 steps 1–2).
    fn animate(&mut self, p: &LevelObjectPrefab, dt: f32) {
        let tau = std::f32::consts::TAU;
        self.shown_rotation = self.rotation;
        if p.swing_frequency > 0.0 {
            self.swing_phase = (self.swing_phase + dt * p.swing_frequency) % tau;
            self.swing_amount = lerp(self.swing_amount, p.swing_amount, dt * 10.0);
            if p.swing_amount > 0.0 {
                self.shown_rotation += self.swing_phase.sin() * self.swing_amount;
            }
        }
        self.shown_scale = [self.scale; 2];
        if p.scale_oscillation_frequency > 0.0 {
            self.pulse_phase = (self.pulse_phase + dt * p.scale_oscillation_frequency) % tau;
            let wave = self.pulse_phase.sin();
            for axis in 0..2 {
                self.pulse[axis] = lerp(self.pulse[axis], p.scale_oscillation[axis], dt * 10.0);
                self.shown_scale[axis] *= 1.0 + wave * self.pulse[axis];
            }
        }
    }
}

/// The quad of an object's sprite (§6.5).
fn sprite(
    o: &ObjectView,
    def: &SpriteDef,
    texture: u32,
    at: [f32; 2],
    color: [f32; 4],
) -> CharacterSprite {
    let size = def.source_size();
    let scaled = [size[0] * o.shown_scale[0], size[1] * o.shown_scale[1]];
    CharacterSprite {
        texture,
        mask: None,
        depth: 0.0,
        sprite: WorldSprite {
            pivot: at,
            offset: [-def.origin[0] * scaled[0], -def.origin[1] * scaled[1]],
            size: scaled,
            rotation: o.shown_rotation,
            light: 0.0,
            src: def.source,
            color,
            body: 0.0,
            pad: [0.0; 3],
        },
    }
}

/// A bucket range clamped into the grid; `None` when it lies outside (§4.8
/// step 5, §6.4).
fn clamp_buckets(b: Buckets, size: [i32; 2]) -> Option<Buckets> {
    if b[0] >= size[0] || b[1] >= size[1] || b[2] < 0 || b[3] < 0 {
        return None;
    }
    Some([
        b[0].max(0),
        b[1].max(0),
        b[2].min(size[0] - 1),
        b[3].min(size[1] - 1),
    ])
}

/// How far the particles of an emitter get from it (§4.8 "particle
/// bounds", as a circle: the box only decides which buckets hold the
/// object); `None` for an unknown particle.
fn particle_reach(
    particles: &ParticlePrefabs,
    e: &abyssal_content::prefabs::particles::EmitterPrefab,
) -> Option<f32> {
    let p = &particles.prefabs[particles.index(&e.particle)?];
    let t = p.lifetime;
    let change = p.velocity_change_water;
    let travel = e.velocity[1].abs() * t + 0.5 * change[0].hypot(change[1]) * t * t;
    let size = |axis: usize| p.start_size[1][axis] + 0.5 * p.size_change[1][axis] * t * t;
    let extent = p
        .sprites
        .iter()
        .map(|s| {
            let [w, h] = s.sprite.source_size();
            (w * size(0)).max(h * size(1))
        })
        .fold(0.0, f32::max);
    Some(travel + e.distance[1] + extent / 2.0)
}

#[cfg(test)]
#[path = "level_objects_tests.rs"]
mod tests;
