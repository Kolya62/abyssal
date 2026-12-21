// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ice particles of a submarine hitting a level wall.
//!
//! Rules: `docs/specs/physics.md` §6.8.7 (ice particles); draw order
//! `docs/specs/random.md` §8 (unsynced, values not a parity target).

use abyssal_core::random::{range_f32, vector};
use abyssal_sim::sim::sub_level::IceImpact;

use super::particles::{Env, ParticleSystem, Spawn};

// Matches original behaviour: physics.md §6.8.7 counts and speeds.
const MAX_COUNT: f32 = 10.0;
const SHARDS_PER_COUNT: usize = 5;
const OFFSET: (f32, f32) = (1.0, 50.0);
const SHARD_SPREAD: f32 = 0.9;
const SHARD_SPEED: (f32, f32) = (100.0, 10_000.0);
const EXPLOSION_SPREAD: f32 = 0.5;
const EXPLOSION_SPEED: f32 = 500.0;
const BURST_MIN_SPEED: f32 = 5.0;
const BURST_SPREAD: f32 = 0.25;

/// Creates the `iceshards`, `iceexplosion` and `iceburst` particles of one
/// level impact. The draws happen whether or not a particle is created.
pub fn ice_impact(particles: &mut ParticleSystem, env: &Env, hit: &IceImpact) {
    let w = hit.speed;
    // trunc(min(w₀, 10)); w₀ ≥ 3 for every impact that reaches here.
    let count = w.min(MAX_COUNT) as usize;
    let f = (w / MAX_COUNT).clamp(0.0, 1.0);
    let n = hit.normal;
    let q = hit.position;
    let at = |rng: &mut abyssal_core::random::MtRandom| {
        let len = range_f32(rng, OFFSET.0, OFFSET.1);
        let o = vector(rng, len);
        [q[0] + o[0], q[1] + o[1]]
    };
    let shards = particles.prefab_index("iceshards");
    for _ in 0..SHARDS_PER_COUNT * count {
        let position = at(&mut particles.rng);
        let dir = vector(&mut particles.rng, SHARD_SPREAD);
        let speed = range_f32(&mut particles.rng, SHARD_SPEED.0, SHARD_SPEED.1) * f;
        let velocity = [(dir[0] + n[0]) * speed, (dir[1] + n[1]) * speed];
        if let Some(prefab) = shards {
            particles.create(env, Spawn::at(prefab, position, velocity));
        }
    }
    let explosion = particles.prefab_index("iceexplosion");
    for _ in 0..count {
        let m = range_f32(&mut particles.rng, 0.0, 1.0);
        let position = at(&mut particles.rng);
        let dir = vector(&mut particles.rng, EXPLOSION_SPREAD);
        let k = m * EXPLOSION_SPEED * f;
        let velocity = [(dir[0] + n[0]) * k, (dir[1] + n[1]) * k];
        let Some(prefab) = explosion else {
            continue;
        };
        if let Some(i) = particles.create(env, Spawn::at(prefab, position, velocity)) {
            let multiplier = m * range_f32(&mut particles.rng, 0.0, 1.0);
            if let Some(p) = particles.particle_mut(i) {
                p.accel_multiplier = multiplier;
                let s = m.max(0.0);
                p.size = [p.size[0] * s, p.size[1] * s];
            }
        }
    }
    if w <= BURST_MIN_SPEED {
        return;
    }
    let burst = particles.prefab_index("iceburst");
    for _ in 0..count {
        let position = at(&mut particles.rng);
        let d = vector(&mut particles.rng, BURST_SPREAD);
        let rotation = (-n[1] + d[1]).atan2(n[0] + d[0]);
        if let Some(prefab) = burst {
            let mut spawn = Spawn::at(prefab, position, [0.0; 2]);
            spawn.rotation = rotation;
            particles.create(env, spawn);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §6.8.7 example: w₀ = 4 → 20 shards, 4 explosions, no bursts (with
    /// no prefabs nothing is created, but the draws still happen: 4 per
    /// shard and 4 per explosion).
    #[test]
    fn counts_and_draws() {
        let prefabs = abyssal_content::prefabs::particles::ParticlePrefabs::default();
        let mut a = ParticleSystem::new(prefabs.clone(), 100, 7);
        let env = Env::default();
        ice_impact(
            &mut a,
            &env,
            &IceImpact {
                position: [0.0; 2],
                normal: [0.0, 1.0],
                speed: 4.0,
            },
        );
        let mut b = ParticleSystem::new(prefabs, 100, 7);
        for _ in 0..(20 * 4 + 4 * 4) {
            range_f32(&mut b.rng, 0.0, 1.0);
        }
        assert_eq!(
            range_f32(&mut a.rng, 0.0, 1.0),
            range_f32(&mut b.rng, 0.0, 1.0)
        );
        assert_eq!(a.count(), 0);
    }
}
