// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What comes off a singularity that nothing holds, and how it bends the
//! picture (Home & Harbor).
//!
//! Rules: `docs/specs/home-harbor/10-singularity.md` §2, §4.

use abyssal_core::collections::HashMap;
use abyssal_render::world::Pull;
use abyssal_sim::sim::misc_items::singularity::{DistortionView, SingularityView};
use abyssal_sim::{EntityId, Simulation};

use super::particles::{Env, ParticleSystem, Spawn};

/// Particles per second of the weakest and of the strongest.
const PER_SECOND: [f32; 2] = [5.0, 25.0];

/// The free singularities: how long since the last particle of each (s).
#[derive(Debug, Default)]
pub struct Singularities {
    since: HashMap<EntityId, f32>,
}

/// How many particles one throws off in `dt`, given the time since the last.
fn due(since: &mut f32, strength: f32, dt: f32) -> usize {
    let every = 1.0 / (PER_SECOND[0] + (PER_SECOND[1] - PER_SECOND[0]) * strength.clamp(0.0, 1.0));
    *since += dt;
    let n = (*since / every).floor().max(0.0);
    *since -= n * every;
    n as usize
}

impl Singularities {
    /// One tick.
    pub fn tick(&mut self, sim: &Simulation, particles: &mut ParticleSystem, env: &Env, dt: f32) {
        let mut free: Vec<SingularityView> = sim.singularities();
        free.retain(|s| !s.held && !s.particle.is_empty());
        self.since.retain(|i, _| free.iter().any(|s| s.item == *i));
        for s in &free {
            let since = self.since.entry(s.item).or_default();
            let count = due(since, s.strength, dt);
            let Some(prefab) = particles.prefab_index(&s.particle) else {
                continue;
            };
            for _ in 0..count {
                let one = particles.create(env, Spawn::at(prefab, s.position, s.velocity));
                if let Some(p) = one.and_then(|i| particles.particle_mut(i)) {
                    p.size = p.size.map(|v| v * s.scale);
                }
            }
        }
    }
}

/// What bends the picture; `place` moves a point of the simulation to where
/// it is drawn in this frame.
pub fn pulls(sim: &Simulation, place: &dyn Fn([f32; 2]) -> [f32; 2]) -> Vec<Pull> {
    let one = |d: DistortionView| Pull {
        position: place(d.position),
        strength: d.strength,
        radius: d.radius,
    };
    sim.distortions().into_iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strong_one_throws_off_more() {
        let count = |strength: f32| {
            let mut since = 0.0;
            (0..600)
                .map(|_| due(&mut since, strength, 1.0 / 60.0))
                .sum::<usize>()
        };
        assert!((49..=50).contains(&count(0.0)), "{}", count(0.0));
        assert!((249..=250).contains(&count(1.0)), "{}", count(1.0));
    }
}
