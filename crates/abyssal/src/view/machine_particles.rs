// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What running machines stir up: the wake of a propeller and the water at a
//! pump's mouth.
//!
//! Rules: `docs/specs/engine-steering.md` §4.7, `docs/specs/pumps-vents-oxygen.md`
//! §3.3 step 14.

use std::collections::HashMap;
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::particles::EmitterPrefab;
use abyssal_sim::sim::ItemRef;
use abyssal_sim::sim::inventory::Placements;
use abyssal_sim::{EntityId, Simulation};

use super::particles::emitter::{EmitCall, EmitterState, emit};
use super::particles::{Env, ParticleSystem, Spawn};

// Matches original behaviour: the bubbles of a propeller.
const BUBBLES_PER_SECOND: f32 = 60.0;
const MOST_THRUST: f32 = 5000.0;
const THRUST_TO_SPEED: f32 = 1.0 / 5.0;
const SPEED_SPREAD: [f32; 2] = [0.8, 1.1];

/// An emitter of a machine component.
#[derive(Debug, Clone)]
struct Emitter {
    prefab: EmitterPrefab,
    /// From the item's top left corner (unscaled px).
    position: [f32; 2],
    /// Works while water is pumped in; else while it is pumped out.
    inward: bool,
}

/// The particles of engines and pumps.
#[derive(Debug, Default)]
pub struct MachineParticles {
    /// By item prefab: the emitters of its pump or engine.
    emitters: HashMap<usize, Arc<Vec<Emitter>>>,
    states: HashMap<(EntityId, usize), EmitterState>,
    /// Seconds towards the next bubble of each engine.
    timers: HashMap<EntityId, f32>,
}

fn emitters_of(prefabs: &MapPrefabs, prefab: usize) -> Vec<Emitter> {
    let Some(p) = prefabs.items.get(prefab) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for c in &p.components {
        let engine = c.name.eq_ignore_ascii_case("engine");
        if !engine && !c.name.eq_ignore_ascii_case("pump") {
            continue;
        }
        for el in &c.element.children {
            let inward = el.is("pumpinemitter");
            let wanted = if engine {
                el.is("particleemitter")
            } else {
                inward || el.is("pumpoutemitter")
            };
            if wanted {
                out.push(Emitter {
                    prefab: EmitterPrefab::parse(el),
                    position: el
                        .attr("position")
                        .and_then(|v| abyssal_xml::values::parse_vec2(v).ok())
                        .unwrap_or_default(),
                    inward,
                });
            }
        }
    }
    out
}

/// Velocity of a bubble behind a propeller with this thrust.
fn wake(thrust: [f32; 2], spread: f32) -> [f32; 2] {
    let l = thrust[0].hypot(thrust[1]);
    let k = if l > MOST_THRUST {
        MOST_THRUST / l
    } else {
        1.0
    };
    thrust.map(|t| -t * k * THRUST_TO_SPEED * spread)
}

/// The mouth of a pump lies at or below the water's surface.
fn under_water(env: &Env, hull: Option<usize>, y: f32) -> bool {
    hull.and_then(|h| env.hulls.get(h)).is_none_or(|h| {
        let offset = env.sub_offset.get(h.sub).map_or(0.0, |o| o[1]);
        h.surface + offset >= y
    })
}

impl MachineParticles {
    fn emitters(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        id: EntityId,
    ) -> Arc<Vec<Emitter>> {
        let world = sim.world();
        let prefab = world
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(id)
            .and_then(|e| world.get::<ItemRef>(e))
            .map(|r| r.prefab);
        prefab.map_or_else(Arc::default, |p| {
            Arc::clone(
                self.emitters
                    .entry(p)
                    .or_insert_with(|| Arc::new(emitters_of(prefabs, p))),
            )
        })
    }

    /// One tick of every running engine and pump.
    pub fn tick(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        particles: &mut ParticleSystem,
        env: &Env,
        rng: &mut fastrand::Rng,
        dt: f32,
    ) {
        let machines = sim.snapshot();
        for e in &machines.engines {
            self.engine(
                sim,
                prefabs,
                (e.id, e.force, e.thrust),
                particles,
                env,
                rng,
                dt,
            );
        }
        for p in &machines.pumps {
            if p.active && p.current_flow != 0.0 {
                self.pump(sim, prefabs, (p.id, p.current_flow), particles, env, dt);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn engine(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        (id, force, thrust): (EntityId, f32, [f32; 2]),
        particles: &mut ParticleSystem,
        env: &Env,
        rng: &mut fastrand::Rng,
        dt: f32,
    ) {
        if thrust == [0.0; 2] {
            return;
        }
        let (Some(state), Some(at)) = (sim.engine(id), sim.item_audio(id).map(|a| a.position))
        else {
            return;
        };
        if state.disable_propeller_particles {
            return;
        }
        let offset = state.propeller_offset(None);
        let at = [at[0] + offset[0], at[1] + offset[1]];
        let ahead = state.direction(1.0, None);
        for (i, e) in self.emitters(sim, prefabs, id).iter().enumerate() {
            let back = (-ahead[1]).atan2(-ahead[0]);
            let call = EmitCall {
                angle: back,
                particle_rotation: back,
                velocity_multiplier: force.abs() / 100.0,
                ..EmitCall::new(dt, at)
            };
            let state = self.states.entry((id, i)).or_default();
            emit(particles, env, &e.prefab, state, &call);
        }
        let Some(bubbles) = particles.prefab_index("bubbles") else {
            return;
        };
        let timer = self.timers.entry(id).or_default();
        *timer += dt;
        while *timer > 1.0 / BUBBLES_PER_SECOND {
            *timer -= 1.0 / BUBBLES_PER_SECOND;
            let spread = SPEED_SPREAD[0] + (SPEED_SPREAD[1] - SPEED_SPREAD[0]) * rng.f32();
            let spawn = Spawn {
                hull_guess: env.find_hull_world(at, None),
                ..Spawn::at(bubbles, at, wake(thrust, spread))
            };
            particles.create(env, spawn);
        }
    }

    fn pump(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        (id, flow): (EntityId, f32),
        particles: &mut ParticleSystem,
        env: &Env,
        dt: f32,
    ) {
        let emitters = self.emitters(sim, prefabs, id);
        if emitters.is_empty() {
            return;
        }
        let (Some((rect, _)), Some(centre), Some(most)) = (
            sim.item_interaction_rects(id),
            sim.item_audio(id).map(|a| a.position),
            sim.pump(id).map(|p| p.max_flow),
        ) else {
            return;
        };
        let (scale, flipped, rotation) = sim
            .world()
            .get_resource::<Placements>()
            .and_then(|p| p.0.get(&id))
            .map_or((1.0, [false; 2], 0.0), |p| (p.scale, p.flipped, p.rotation));
        let hull = env.find_hull_world(centre, None);
        for (i, e) in emitters.iter().enumerate() {
            if e.inward != (flow > 0.0)
                || (!e.inward && !under_water(env, hull, rect[1] + e.position[1]))
            {
                continue;
            }
            let mut rel = [
                rect[0] + e.position[0] * scale - centre[0],
                rect[1] + e.position[1] * scale - centre[1],
            ];
            for k in 0..2 {
                if flipped[k] {
                    rel[k] = -rel[k];
                }
            }
            let (s, c) = (-rotation).sin_cos();
            let call = EmitCall {
                hull_guess: hull,
                angle: -rotation
                    + if flipped[0] {
                        std::f32::consts::PI
                    } else {
                        0.0
                    },
                // Matches original behaviour: a pump that pumps out has a
                // negative share, so its particles are slower.
                velocity_multiplier: 0.5 + 0.5 * flow / most.max(f32::EPSILON),
                mirror: flipped[0] ^ flipped[1],
                ..EmitCall::new(
                    dt,
                    [
                        centre[0] + rel[0] * c - rel[1] * s,
                        centre[1] + rel[0] * s + rel[1] * c,
                    ],
                )
            };
            let state = self.states.entry((id, i)).or_default();
            emit(particles, env, &e.prefab, state, &call);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::particles::EnvHull;
    use super::*;

    #[test]
    fn the_wake_flows_away_from_the_thrust() {
        assert_eq!(wake([1000.0, 0.0], 1.0), [-200.0, 0.0]);
        let fast = wake([0.0, -20_000.0], 1.1);
        assert!(
            (fast[1] - 1100.0).abs() < 0.01 && fast[0] == 0.0,
            "{fast:?}"
        );
    }

    #[test]
    fn a_dry_mouth_does_not_bubble() {
        let env = Env {
            hulls: vec![EnvHull {
                rect: [0, 100, 200, 100],
                sub: 0,
                surface: 50.0,
                water: 1.0,
                gaps: Vec::new(),
                linked: Vec::new(),
            }],
            sub_offset: vec![[0.0, 1000.0]],
            ..Env::default()
        };
        assert!(under_water(&env, Some(0), 1050.0));
        assert!(!under_water(&env, Some(0), 1051.0));
        assert!(under_water(&env, None, 9999.0), "outside");
    }

    #[test]
    fn emitters_of_engines_and_pumps() {
        let doc = abyssal_xml::Document::parse(
            r#"<Items><Item identifier="p"><Sprite texture="p.png" sourcerect="0,0,9,9"/>
              <Pump maxflow="100"><PumpInEmitter particle="bubbles" position="7,-51"/>
                <PumpOutEmitter particle="bubbles"/></Pump>
              <Repairable><ParticleEmitter particle="smoke"/></Repairable></Item></Items>"#,
        )
        .expect("xml");
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let prefabs = MapPrefabs::build(&[abyssal_content::prefabs::PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: abyssal_content::prefabs::PrefabKind::Item,
        }]);
        let e = emitters_of(&prefabs, 0);
        let read: Vec<_> = e.iter().map(|e| (e.inward, e.position)).collect();
        assert_eq!(read, [(true, [7.0, -51.0]), (false, [0.0, 0.0])]);
    }
}
