// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Destructible level walls being hit and falling to pieces: particles and
//! the fragments that tumble away and fade.
//!
//! Rules: `docs/specs/level-generation.md` §24.2, `docs/specs/level-rendering.md`
//! §7.3–§7.4. Fragments touch nothing in the original (their bodies have no
//! collision category), so they are moved here and not in the physics.

use std::sync::Arc;

use abyssal_core::random::{range_f32, range_i32, vector};
use abyssal_render::level::{ExtraWallMesh, LevelScene, LevelWall};
use abyssal_sim::sim::level::{LevelWallEvent, WallPiece};

use super::particles::{Env, ParticleSystem, Spawn};

// Matches original behaviour: `level-generation.md` §24.2.
const FADE_OUT: f32 = 20.0;
/// Gravity of the level (m/s²) times the fragments' own scale.
const GRAVITY: f32 = -9.82 * 0.1;
const BURST: usize = 5;
const BURST_SPEED: [f32; 2] = [50.0, 1000.0];
const BURST_SIZE: [f32; 2] = [1.0, 5.0];
const BURST_SHADE: [f32; 2] = [0.7, 1.0];
const HITS: [i32; 2] = [1, 10];
const HIT_SPREAD: f32 = 5.0;
/// Speed along the hit's direction and random speed of the two kinds.
const HIT_SMALL: ([f32; 2], f32) = ([30.0, 500.0], 20.0);
const HIT_SHARDS: ([f32; 2], f32) = ([100.0, 500.0], 100.0);
const TO_DISPLAY: f32 = 100.0;

/// A piece on its way.
#[derive(Debug, Clone)]
struct Fragment {
    piece: WallPiece,
    position: [f32; 2],
    angle: f32,
    velocity: [f32; 2],
    spin: f32,
    age: f32,
}

impl Fragment {
    fn step(&mut self, dt: f32) {
        self.age += dt;
        let damped = |v: f32, damping: f32| v * (1.0 - dt * damping).clamp(0.0, 1.0);
        self.velocity = [
            damped(self.velocity[0], self.piece.damping[0]),
            damped(self.velocity[1] + GRAVITY * dt, self.piece.damping[0]),
        ];
        self.spin = damped(self.spin, self.piece.damping[1]);
        for k in 0..2 {
            self.position[k] += self.velocity[k] * dt * TO_DISPLAY;
        }
        self.angle += self.spin * dt;
    }
}

/// The fragments of the level's broken walls.
#[derive(Debug, Default)]
pub struct Fragments {
    list: Vec<Fragment>,
    scene: Option<Arc<LevelScene>>,
    generation: u64,
    stale: bool,
}

impl Fragments {
    /// One tick of the fragments.
    pub fn tick(&mut self, dt: f32) {
        for f in &mut self.list {
            f.step(dt);
        }
        let before = self.list.len();
        self.list.retain(|f| f.age <= FADE_OUT);
        self.stale |= self.list.len() != before;
    }

    /// Takes what happened to the walls in this tick.
    pub fn take(&mut self, events: Vec<LevelWallEvent>, particles: &mut ParticleSystem, env: &Env) {
        for e in events {
            match e {
                LevelWallEvent::Hit {
                    position,
                    direction,
                    amount,
                } => hit(particles, env, position, direction, amount),
                LevelWallEvent::Broken(pieces) => {
                    for piece in pieces {
                        burst(particles, env, &piece);
                        self.list.push(Fragment {
                            position: piece.centre,
                            angle: 0.0,
                            velocity: piece.velocity,
                            spin: piece.spin,
                            age: 0.0,
                            piece,
                        });
                    }
                    self.stale = true;
                }
            }
        }
    }

    /// The meshes and this frame's places; `mesh` builds a piece's mesh.
    pub fn frame(
        &mut self,
        mesh: &dyn Fn(&[[f32; 2]]) -> ExtraWallMesh,
        scene: &dyn Fn(u64, &[ExtraWallMesh]) -> LevelScene,
    ) -> Option<(Arc<LevelScene>, Vec<LevelWall>)> {
        if std::mem::take(&mut self.stale) {
            self.generation += 1;
            let meshes: Vec<ExtraWallMesh> = self
                .list
                .iter()
                .enumerate()
                .map(|(i, f)| ExtraWallMesh {
                    wall: i as u32,
                    ..mesh(&f.piece.vertices)
                })
                .collect();
            self.scene = (!meshes.is_empty()).then(|| Arc::new(scene(self.generation, &meshes)));
        }
        let walls = self.list.iter().map(|f| LevelWall {
            position: f.position,
            angle: f.angle,
            visible: true,
            alpha: (FADE_OUT - f.age).clamp(0.0, 1.0),
            damage: 1.0,
        });
        Some((Arc::clone(self.scene.as_ref()?), walls.collect()))
    }

    /// How many are on their way.
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.list.len()
    }
}

/// Ice dust where a piece breaks off.
fn burst(particles: &mut ParticleSystem, env: &Env, piece: &WallPiece) {
    let prefab = particles.prefab_index("iceexplosion");
    let corners = &piece.vertices;
    let n = corners.len().max(1);
    for _ in 0..BURST {
        let rng = &mut particles.rng;
        let side = range_i32(rng, 0, n as i32) as usize;
        let corner = |i: usize| corners.get(i % n).copied().unwrap_or_default();
        let (a, b) = (corner(side), corner(side + 1));
        let t = range_f32(rng, 0.0, 1.0);
        let at = [0, 1].map(|k| piece.centre[k] + a[k] + (b[k] - a[k]) * t);
        let speed = range_f32(rng, BURST_SPEED[0], BURST_SPEED[1]);
        let v = vector(rng, speed);
        let velocity = [0, 1].map(|k| v[k] + piece.velocity[k] * TO_DISPLAY);
        let Some(i) = prefab.and_then(|p| particles.create(env, Spawn::at(p, at, velocity))) else {
            continue;
        };
        let size = range_f32(&mut particles.rng, BURST_SIZE[0], BURST_SIZE[1]);
        let shade = range_f32(&mut particles.rng, BURST_SHADE[0], BURST_SHADE[1]);
        if let Some(p) = particles.particle_mut(i) {
            p.size = p.size.map(|s| s * size);
            p.color_multiplier = p.color_multiplier.map(|c| c * shade);
        }
    }
}

/// Splinters where a wall is hit.
fn hit(
    particles: &mut ParticleSystem,
    env: &Env,
    position: [f32; 2],
    direction: [f32; 2],
    amount: f32,
) {
    let kinds = [("iceexplosionsmall", HIT_SMALL), ("iceshards", HIT_SHARDS)]
        .map(|(name, speeds)| (particles.prefab_index(name), speeds));
    for _ in 0..(amount as i32).clamp(HITS[0], HITS[1]) {
        for (prefab, (along, random)) in kinds {
            let rng = &mut particles.rng;
            let o = vector(rng, HIT_SPREAD);
            let speed = range_f32(rng, along[0], along[1]);
            let v = vector(rng, random);
            let at = [0, 1].map(|k| position[k] + o[k]);
            let velocity = [0, 1].map(|k| direction[k] * speed + v[k]);
            if let Some(p) = prefab {
                particles.create(env, Spawn::at(p, at, velocity));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece() -> WallPiece {
        WallPiece {
            vertices: vec![[0.0, 0.0], [300.0, 0.0], [0.0, 300.0]],
            centre: [1000.0, 2000.0],
            velocity: [2.0, 0.0],
            spin: 0.5,
            damping: [0.25, 0.1],
        }
    }

    fn simple(_: &[[f32; 2]]) -> ExtraWallMesh {
        ExtraWallMesh::default()
    }

    fn scene(generation: u64, m: &[ExtraWallMesh]) -> LevelScene {
        assert!(!m.is_empty());
        LevelScene {
            generation,
            ..LevelScene::default()
        }
    }

    /// The pieces fly on, sink, turn, fade in their last second and are
    /// gone after 20 seconds.
    #[test]
    fn pieces_sink_and_fade() {
        let prefabs = abyssal_content::prefabs::particles::ParticlePrefabs::default();
        let mut particles = ParticleSystem::new(prefabs, 100, 7);
        let mut f = Fragments::default();
        let env = Env::default();
        assert!(f.frame(&simple, &scene).is_none());
        let broken = LevelWallEvent::Broken(vec![piece()]);
        f.take(vec![broken], &mut particles, &env);
        let (s, walls) = f.frame(&simple, &scene).expect("drawn");
        assert_eq!((s.generation, walls[0].position), (1, [1000.0, 2000.0]));
        let run = |f: &mut Fragments, seconds: f32| {
            for _ in 0..(seconds * 60.0) as u32 {
                f.tick(1.0 / 60.0);
            }
            f.frame(&simple, &scene)
        };
        let (s, walls) = run(&mut f, 5.0).expect("drawn");
        assert_eq!(s.generation, 1, "the same meshes");
        let w = walls[0];
        assert!(w.position[0] > 1400.0 && w.position[1] < 1500.0, "{w:?}");
        assert!(w.angle > 1.0 && w.alpha == 1.0 && w.damage == 1.0);
        let (_, walls) = run(&mut f, 14.5).expect("drawn");
        assert!((walls[0].alpha - 0.5).abs() < 0.05, "{:?}", walls[0]);
        assert!(run(&mut f, 1.0).is_none());
        assert_eq!(f.count(), 0);
    }
}
