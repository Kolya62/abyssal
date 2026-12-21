// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Running particle emitters.
//! Rules: `docs/specs/particles.md` §3.2.

use abyssal_content::prefabs::particles::{DrawOrder, EmitterPrefab};
use abyssal_core::random;

use super::{Attachment, Env, ParticleSystem, Spawn};

/// Per-instance emitter timers (all start at 0).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EmitterState {
    /// Rate accumulator.
    pub emit_timer: f32,
    /// Burst countdown.
    pub burst_timer: f32,
    /// Emit-call time accumulated against the initial delay.
    pub delay: f32,
}

/// Arguments of one emit call.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmitCall {
    /// Time step.
    pub dt: f32,
    /// World position.
    pub position: [f32; 2],
    /// Hull tried first.
    pub hull_guess: Option<usize>,
    /// Emission angle (rad, world Y up).
    pub angle: f32,
    /// Rotation of the created particles.
    pub particle_rotation: f32,
    /// Speed multiplier.
    pub velocity_multiplier: f32,
    /// Size multiplier.
    pub size_multiplier: f32,
    /// Amount multiplier.
    pub amount_multiplier: f32,
    /// The caller's colour multiplier.
    pub color_multiplier: Option<[f32; 4]>,
    /// Prefab used instead of the emitter's.
    pub override_prefab: Option<usize>,
    /// Mirror the angle.
    pub mirror: bool,
    /// Hitscan ray.
    pub tracer: Option<[[f32; 2]; 2]>,
    /// Added to every emitted velocity.
    pub base_velocity: [f32; 2],
    /// Moving frame the particles are drawn in (Abyssal, `super::attach`).
    pub attach: Option<Attachment>,
}

impl EmitCall {
    /// A call with neutral multipliers.
    pub fn new(dt: f32, position: [f32; 2]) -> Self {
        Self {
            dt,
            position,
            hull_guess: None,
            angle: 0.0,
            particle_rotation: 0.0,
            velocity_multiplier: 1.0,
            size_multiplier: 1.0,
            amount_multiplier: 1.0,
            color_multiplier: None,
            override_prefab: None,
            mirror: false,
            tracer: None,
            base_velocity: [0.0; 2],
            attach: None,
        }
    }
}

/// `NearlyEqual(x, 0)` with ε = 0.0001.
fn nearly_zero(x: f32) -> bool {
    x.abs() <= 1e-4
}

/// One emit call (§3.2).
pub fn emit(
    system: &mut ParticleSystem,
    env: &Env,
    em: &EmitterPrefab,
    state: &mut EmitterState,
    call: &EmitCall,
) {
    if state.delay < em.initial_delay {
        state.delay += call.dt;
        return;
    }
    state.emit_timer += call.dt * call.amount_multiplier;
    state.burst_timer -= call.dt;
    if em.emit_across_ray_interval > 0.0
        && let Some([a, b]) = call.tracer
    {
        let d = [b[0] - a[0], b[1] - a[1]];
        let length2 = d[0] * d[0] + d[1] * d[1];
        if length2 > 0.001 {
            let length = length2.sqrt();
            let mut z = 0.0f32;
            while z < length {
                let t = z / length;
                let p = [a[0] + d[0] * t, a[1] + d[1] * t];
                emit_one(system, env, em, call, p, false);
                z += em.emit_across_ray_interval;
            }
        }
    }
    if em.particles_per_second > 0.0 {
        let interval = 1.0 / em.particles_per_second;
        while state.emit_timer > interval {
            emit_one(system, env, em, call, call.position, true);
            state.emit_timer -= interval;
        }
    }
    if state.burst_timer > 0.0 {
        return;
    }
    state.burst_timer = em.emit_interval;
    let amount = em.particle_amount as f32 * call.amount_multiplier;
    let mut i = 0.0f32;
    while i < amount {
        emit_one(system, env, em, call, call.position, true);
        i += 1.0;
    }
}

/// §3.2 step 7.
fn emit_one(
    system: &mut ParticleSystem,
    env: &Env,
    em: &EmitterPrefab,
    call: &EmitCall,
    position: [f32; 2],
    pass_tracer: bool,
) {
    let prefab = match call.override_prefab {
        Some(p) => p,
        None => match system.prefabs().index(&em.particle) {
            Some(p) => p,
            None => {
                tracing::warn!("emitter particle prefab \"{}\" not found", em.particle);
                return;
            }
        },
    };
    let mut position = position;
    let mut velocity = [0.0f32; 2];
    if !nearly_zero(em.velocity[1] * call.velocity_multiplier) || !nearly_zero(em.distance[1]) {
        let spread = random::range_f32(&mut system.rng, em.angle[0], em.angle[1]);
        let angle = call.angle + if call.mirror { -spread } else { spread };
        let dir = [angle.cos(), angle.sin()];
        let speed = random::range_f32(&mut system.rng, em.velocity[0], em.velocity[1])
            * call.velocity_multiplier;
        velocity = [dir[0] * speed, dir[1] * speed];
        let distance = random::range_f32(&mut system.rng, em.distance[0], em.distance[1]);
        position = [
            position[0] + dir[0] * distance,
            position[1] + dir[1] * distance,
        ];
    }
    velocity = [
        velocity[0] + call.base_velocity[0],
        velocity[1] + call.base_velocity[1],
    ];
    let Some(particle_prefab) = system.prefabs().prefabs.get(prefab) else {
        return;
    };
    let draw_order = if particle_prefab.draw_order != DrawOrder::Default {
        particle_prefab.draw_order
    } else if em.draw_order != DrawOrder::Default {
        em.draw_order
    } else {
        particle_prefab.draw_order
    };
    let spawn = Spawn {
        rotation: call.particle_rotation,
        hull_guess: call.hull_guess,
        draw_order,
        lifetime_multiplier: em.lifetime_multiplier,
        tracer: if em.use_tracer_points && pass_tracer {
            call.tracer
        } else {
            None
        },
        attach: call.attach,
        ..Spawn::at(prefab, position, velocity)
    };
    let Some(slot) = system.create(env, spawn) else {
        return;
    };
    let scale = random::range_f32(&mut system.rng, em.scale[0], em.scale[1]) * call.size_multiplier;
    let white = em.color_multiplier == [255; 4];
    let emitter_color = em.color_multiplier.map(|c| f32::from(c) / 255.0);
    if let Some(p) = system.particle_mut(slot) {
        p.size = [
            p.size[0] * scale * em.scale_multiplier[0],
            p.size[1] * scale * em.scale_multiplier[1],
        ];
        p.high_quality = em.high_quality_collision;
        if let Some(c) = call.color_multiplier {
            p.color_multiplier = c;
        } else if !white {
            p.color_multiplier = emitter_color;
        }
    }
}
