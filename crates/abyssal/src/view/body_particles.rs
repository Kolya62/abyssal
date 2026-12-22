// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Particles of bodies: blood and sparks of hits, dripping wounds, gibs of
//! severed limbs and implosions, splashes of limbs and items that cross a
//! water surface, and the drops of wet limbs.
//!
//! Rules: `docs/specs/particles.md` §9.1 (blood, gibs), §9.2 (splashes,
//! drips); the hits are `docs/specs/character-health.md` §5.5 step 4 and
//! §8.3, severing `docs/specs/ragdoll.md` §9.5 step 6.

use abyssal_core::collections::HashMap;

use abyssal_content::characters::{CharacterPrefab, CharacterPrefabs};
use abyssal_content::prefabs::particles::{DrawTarget, EmitterPrefab};
use abyssal_core::random::{MtRandom, range_f32, vector};
use abyssal_sim::sim::characters::health::{HealthEvent, HitLook};
use abyssal_sim::sim::characters::{Character, CharacterEvent, Ragdoll};
use abyssal_sim::sim::item_contacts::ItemContact;
use abyssal_sim::sim::presentation::BleedingWound;
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::{Element, values};

use super::particles::emitter::{EmitCall, EmitterState, emit};
use super::particles::{Env, ParticleSystem, Spawn};

const PX_PER_M: f32 = 100.0;
// Matches original behaviour: a hit of 5 or more shows in full; wounds
// below 1 show nothing.
const FULL_HIT: f32 = 5.0;
const MIN_WOUND: f32 = 1.0;
const MIN_AMOUNT: f32 = 0.001;
/// Smallest blood particles of a hit.
const MIN_BLOOD: f32 = 0.1;
/// Seconds between the drops of a wound: slight to worst.
const DROP_INTERVAL: [f32; 2] = [2.0, 0.5];
/// Wet limbs dry in 10 s; soaked ones drip ten times as much.
const DRYING: f32 = 0.1;
const SOAKED: f32 = 0.9;
const DRIP_RATE: [f32; 2] = [5.0, 50.0];

/// What a species bleeds and breaks into.
#[derive(Debug, Clone, PartialEq)]
struct Kind {
    damage: Vec<EmitterPrefab>,
    blood: Vec<EmitterPrefab>,
    gibs: Vec<EmitterPrefab>,
    /// Particles of wounds in air and in water.
    drops: [String; 2],
    /// `bleedparticlemultiplier`.
    drop_factor: f32,
}

impl Kind {
    fn read(el: &Element) -> Self {
        let all = |name: &str| -> Vec<EmitterPrefab> {
            el.children
                .iter()
                .filter(|c| c.name.eq_ignore_ascii_case(name))
                .map(EmitterPrefab::parse)
                .collect()
        };
        let text = |name: &str, default: &str| el.attr(name).unwrap_or(default).trim().to_owned();
        Self {
            damage: all("damageemitter"),
            blood: all("bloodemitter"),
            gibs: all("gibemitter"),
            drops: [
                text("bleedparticleair", "blooddrop"),
                text("bleedparticlewater", "waterblood"),
            ],
            drop_factor: el
                .attr("bleedparticlemultiplier")
                .and_then(|v| values::parse_f32(v.trim()).ok())
                .unwrap_or(1.0),
        }
    }
}

/// Emitter timers and wetness of one body.
#[derive(Debug, Default)]
struct Body {
    damage: Vec<EmitterState>,
    blood: Vec<EmitterState>,
    gibs: Vec<EmitterState>,
    drop_timer: f32,
    /// Per limb: wetness and the drip timer.
    limbs: Vec<(f32, f32)>,
}

/// The events of a tick that make particles.
#[derive(Debug, Clone, Copy)]
pub struct BodyEvents<'a> {
    /// `Simulation::take_health_events`.
    pub health: &'a [HealthEvent],
    /// `Simulation::take_character_events`.
    pub characters: &'a [CharacterEvent],
    /// `Simulation::take_item_contacts`.
    pub items: &'a [ItemContact],
}

/// The running state of all bodies.
#[derive(Debug, Default)]
pub struct BodyParticles {
    kinds: HashMap<String, Kind>,
    bodies: HashMap<EntityId, Body>,
}

/// Where and how a body part moves.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Part {
    /// World position (px).
    at: [f32; 2],
    /// Velocity (m/s).
    velocity: [f32; 2],
    wet: bool,
    mass: f32,
    /// Smallest half extent (m).
    radius: f32,
    enabled: bool,
}

fn part(sim: &Simulation, rd: &Ragdoll, limb: usize) -> Option<Part> {
    let l = rd.limbs.get(limb)?;
    let physics = sim.physics();
    let body = physics.solver().body(l.body)?;
    let o = rd.sub.map_or([0.0; 2], |s| {
        let w = physics.submarine_world_position(s).unwrap_or([0.0; 2]);
        let h = physics.hidden_position(s).unwrap_or([0.0; 2]);
        [w[0] - h[0], w[1] - h[1]]
    });
    let (p, v) = (body.position(), body.linear_velocity());
    Some(Part {
        at: [p.x * PX_PER_M + o[0], p.y * PX_PER_M + o[1]],
        velocity: [v.x, v.y],
        wet: l.in_water,
        mass: l.mass,
        radius: if l.radius > 0.0 {
            l.radius
        } else {
            l.width.min(l.height)
        },
        enabled: body.is_enabled(),
    })
}

/// Air emitters stay quiet in water and water emitters in air.
fn fits(target: DrawTarget, wet: bool) -> bool {
    target
        != if wet {
            DrawTarget::AIR
        } else {
            DrawTarget::WATER
        }
}

/// One burst of every emitter that fits.
fn burst(
    particles: &mut ParticleSystem,
    env: &Env,
    emitters: &[EmitterPrefab],
    states: &mut Vec<EmitterState>,
    wet: bool,
    call: &EmitCall,
) {
    states.resize(emitters.len(), EmitterState::default());
    for (em, state) in emitters.iter().zip(states) {
        let target = particles
            .prefabs()
            .index(&em.particle)
            .and_then(|i| particles.prefabs().prefabs.get(i))
            .map(|p| p.draw_target);
        if target.is_some_and(|t| fits(t, wet)) {
            emit(particles, env, em, state, call);
        }
    }
}

/// Share of the full amount of particles a hit of `damage` makes.
fn hit_amount(damage: f32) -> f32 {
    (damage / FULL_HIT).min(1.0)
}

/// One particle with a size factor.
fn drop(particles: &mut ParticleSystem, env: &Env, name: &str, spawn: Spawn, size: f32) {
    let Some(prefab) = particles.prefab_index(name) else {
        return;
    };
    if let Some(slot) = particles.create(env, Spawn { prefab, ..spawn })
        && let Some(p) = particles.particle_mut(slot)
    {
        p.size = p.size.map(|s| s * size);
    }
}

impl BodyParticles {
    /// One tick: the events, then dripping wounds and wet limbs. `hulls`
    /// gives the index of a hull in `env`.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        sim: &Simulation,
        species: &CharacterPrefabs,
        events: BodyEvents<'_>,
        hulls: &HashMap<EntityId, usize>,
        particles: &mut ParticleSystem,
        env: &Env,
        dt: f32,
    ) {
        let hull_of = |ch: &Character| {
            let id = sim.world().get::<abyssal_sim::sim::GameId>(ch.hull?)?;
            hulls.get(&id.0).copied()
        };
        for e in events.health {
            match e {
                HealthEvent::LimbHit { character, look } => {
                    let Some((ch, rd)) = sim.character(*character) else {
                        continue;
                    };
                    if sim.invisible(*character) {
                        continue;
                    }
                    let Some(kind) = kind_of(&mut self.kinds, species, &ch.species) else {
                        continue;
                    };
                    let body = self.bodies.entry(*character).or_default();
                    if let Some(p) = part(sim, rd, look.limb) {
                        hit(particles, env, kind, body, look, &p, hull_of(ch));
                    }
                }
                HealthEvent::Imploded { character } => {
                    if let Some((_, rd)) = sim.character(*character)
                        && let Some(at) = collider_at(sim, rd)
                    {
                        implode(particles, env, at, rd.sub.is_none());
                    }
                }
                _ => {}
            }
        }
        for e in events.characters {
            match e {
                CharacterEvent::Severed {
                    character,
                    joint,
                    disable_effects: false,
                    ..
                } => {
                    let Some((ch, rd)) = sim.character(*character) else {
                        continue;
                    };
                    let Some(kind) = kind_of(&mut self.kinds, species, &ch.species) else {
                        continue;
                    };
                    let body = self.bodies.entry(*character).or_default();
                    let Some(j) = species
                        .ragdoll(&ch.species)
                        .and_then(|r| r.joints.get(*joint))
                    else {
                        continue;
                    };
                    for limb in [j.limb1, j.limb2] {
                        let Some(p) = usize::try_from(limb).ok().and_then(|l| part(sim, rd, l))
                        else {
                            continue;
                        };
                        let call = EmitCall {
                            hull_guess: hull_of(ch),
                            amount_multiplier: (p.mass / rd.mass).clamp(0.1, 1.0),
                            ..EmitCall::new(1.0, p.at)
                        };
                        burst(
                            particles,
                            env,
                            &kind.gibs,
                            &mut body.gibs,
                            rd.in_water,
                            &call,
                        );
                    }
                }
                CharacterEvent::Splash {
                    hull, at, velocity, ..
                } => limb_splash(particles, env, *at, *velocity, hulls.get(hull).copied()),
                _ => {}
            }
        }
        for c in events.items {
            if let ItemContact::Splash {
                hull,
                at,
                velocity,
                mass,
                ..
            } = c
            {
                item_splash(
                    particles,
                    env,
                    *at,
                    *velocity,
                    *mass,
                    hulls.get(hull).copied(),
                );
            }
        }
        for w in sim.bleeding_wounds() {
            let Some((ch, rd)) = sim.character(w.character) else {
                continue;
            };
            let Some(kind) = kind_of(&mut self.kinds, species, &ch.species) else {
                continue;
            };
            let body = self.bodies.entry(w.character).or_default();
            body.drop_timer -= dt * w.strength / 10.0;
            if body.drop_timer > 0.0 || sim.invisible(w.character) {
                continue;
            }
            let Some(p) = wounded_limb(rd, w.limb_health).and_then(|l| part(sim, rd, l)) else {
                continue;
            };
            body.drop_timer = bleed(particles, env, kind, &w, &p, rd.in_water, hull_of(ch));
        }
        self.drip(sim, particles, env, &hull_of, dt);
    }

    /// Wet limbs lose drops for 10 s, the more the heavier they are.
    fn drip(
        &mut self,
        sim: &Simulation,
        particles: &mut ParticleSystem,
        env: &Env,
        hull_of: &dyn Fn(&Character) -> Option<usize>,
        dt: f32,
    ) {
        let world = sim.world();
        let order = &world.resource::<abyssal_sim::sim::EntityOrder>().characters;
        self.bodies.retain(|id, _| sim.character(*id).is_some());
        for &e in order {
            let (Some(ch), Some(rd)) = (world.get::<Character>(e), world.get::<Ragdoll>(e)) else {
                continue;
            };
            if !ch.enabled || ch.removed {
                continue;
            }
            let body = self.bodies.entry(ch.id).or_default();
            body.limbs.resize(rd.limbs.len(), (0.0, 0.0));
            for (i, l) in rd.limbs.iter().enumerate() {
                let (wet, timer) = &mut body.limbs[i];
                if l.in_water {
                    *wet = 1.0;
                    continue;
                }
                if *wet <= 0.0 {
                    continue;
                }
                *wet -= dt * DRYING;
                *timer += drip_rate(*wet, l.mass) * dt;
                if *timer <= 1.0 {
                    continue;
                }
                *timer = 0.0;
                let Some(p) = part(sim, rd, i).filter(|p| p.enabled) else {
                    continue;
                };
                let rng = &mut particles.rng;
                let reach = range_f32(rng, 0.0, p.radius * PX_PER_M);
                let o = vector(rng, reach);
                let spawn = Spawn {
                    hull_guess: hull_of(ch),
                    ..Spawn::at(
                        0,
                        [p.at[0] + o[0], p.at[1] + o[1]],
                        p.velocity.map(|v| v * PX_PER_M),
                    )
                };
                drop(particles, env, "waterdrop", spawn, 1.0);
            }
        }
    }
}

fn kind_of<'k>(
    kinds: &'k mut HashMap<String, Kind>,
    species: &CharacterPrefabs,
    name: &str,
) -> Option<&'k Kind> {
    if !kinds.contains_key(name) {
        let prefab: &CharacterPrefab = species.get(name)?;
        kinds.insert(name.to_owned(), Kind::read(&prefab.element));
    }
    kinds.get(name)
}

fn collider_at(sim: &Simulation, rd: &Ragdoll) -> Option<[f32; 2]> {
    let physics = sim.physics();
    let p = physics.solver().body(rd.collider()?.body)?.position();
    let o = rd.sub.map_or([0.0; 2], |s| {
        let w = physics.submarine_world_position(s).unwrap_or([0.0; 2]);
        let h = physics.hidden_position(s).unwrap_or([0.0; 2]);
        [w[0] - h[0], w[1] - h[1]]
    });
    Some([p.x * PX_PER_M + o[0], p.y * PX_PER_M + o[1]])
}

/// Drops per second of a limb: `wet` 1 = just out of the water.
fn drip_rate(wet: f32, mass: f32) -> f32 {
    let rate = DRIP_RATE[usize::from(wet > SOAKED)];
    wet.max(0.0) * mass * rate
}

/// §9.1: the damage and blood emitters of a hit.
fn hit(
    particles: &mut ParticleSystem,
    env: &Env,
    kind: &Kind,
    body: &mut Body,
    look: &HitLook,
    p: &Part,
    hull: Option<usize>,
) {
    let wound = if look.damage < MIN_WOUND {
        0.0
    } else {
        hit_amount(look.damage) * look.damage_factor
    };
    let base = EmitCall {
        hull_guess: hull,
        ..EmitCall::new(1.0, p.at)
    };
    if wound > MIN_AMOUNT {
        let call = EmitCall {
            amount_multiplier: wound,
            override_prefab: look
                .particle
                .as_deref()
                .and_then(|n| particles.prefab_index(n)),
            ..base
        };
        burst(particles, env, &kind.damage, &mut body.damage, p.wet, &call);
    }
    if look.bleeding > 0.0 {
        let call = EmitCall {
            amount_multiplier: hit_amount(look.bleeding) * look.bleeding_factor,
            size_multiplier: hit_amount(look.bleeding).max(MIN_BLOOD),
            ..base
        };
        burst(particles, env, &kind.blood, &mut body.blood, p.wet, &call);
    }
}

/// The limb a wound drips from: the last one with that limb health.
fn wounded_limb(rd: &Ragdoll, health: Option<usize>) -> Option<usize> {
    let alive = |l: usize| {
        rd.params.joints.iter().any(|j| {
            j.can_be_severed_alive
                && [j.limb1, j.limb2]
                    .iter()
                    .any(|&k| usize::try_from(k) == Ok(l))
        })
    };
    let has = |l: &abyssal_sim::sim::characters::Limb| {
        rd.params
            .limbs
            .iter()
            .find(|p| usize::try_from(p.id) == Ok(l.id))
            .is_some_and(|p| usize::try_from(p.health_index).ok() == health)
    };
    health
        .and_then(|_| {
            let fit = || {
                rd.limbs
                    .iter()
                    .filter(|l| !l.severed && !l.hidden && has(l))
                    .map(|l| l.id)
            };
            fit().rfind(|&l| alive(l)).or_else(|| fit().next_back())
        })
        .or_else(|| rd.main_limb())
}

/// One drop of a wound; the time to the next (§9.1).
fn bleed(
    particles: &mut ParticleSystem,
    env: &Env,
    kind: &Kind,
    w: &BleedingWound,
    p: &Part,
    wet: bool,
    hull: Option<usize>,
) -> f32 {
    let severity = (w.strength / w.max.max(f32::EPSILON) * kind.drop_factor).min(1.0);
    let target = if wet {
        DrawTarget::WATER
    } else {
        DrawTarget::AIR
    };
    // The first blood emitter for air or water gives the sizes.
    let scale = kind
        .blood
        .iter()
        .find(|em| {
            let list = particles.prefabs();
            list.index(&em.particle)
                .and_then(|i| list.prefabs.get(i))
                .is_some_and(|q| q.draw_target == target || q.draw_target == DrawTarget::BOTH)
        })
        .map_or([0.5, 1.0], |em| em.scale);
    let mut size = scale[0] + (scale[1] - scale[0]) * severity;
    let mut velocity = vector(&mut particles.rng, w.strength * 0.1);
    if !wet {
        size *= 2.0;
        velocity = p.velocity.map(|v| v * 100.0);
    }
    let spawn = Spawn {
        hull_guess: hull,
        ..Spawn::at(0, p.at, velocity)
    };
    drop(particles, env, &kind.drops[usize::from(wet)], spawn, size);
    DROP_INTERVAL[0] + (DROP_INTERVAL[1] - DROP_INTERVAL[0]) * severity
}

/// §9.1: a body crushed by pressure.
fn implode(particles: &mut ParticleSystem, env: &Env, at: [f32; 2], outside: bool) {
    let near = |rng: &mut MtRandom, reach: f32| {
        let o = vector(rng, reach);
        [at[0] + o[0], at[1] + o[1]]
    };
    let flying = |rng: &mut MtRandom, speed: [f32; 2]| {
        let reach = range_f32(rng, 0.0, 50.0);
        let from = near(rng, reach);
        let angle = range_f32(rng, 0.0, std::f32::consts::TAU);
        let v = range_f32(rng, speed[0], speed[1]);
        Spawn {
            rotation: angle,
            ..Spawn::at(0, from, [angle.cos() * v, -angle.sin() * v])
        }
    };
    for _ in 0..10 {
        let from = near(&mut particles.rng, 5.0);
        let v = vector(&mut particles.rng, 10.0);
        drop(particles, env, "waterblood", Spawn::at(0, from, v), 2.0);
        // Matches original behaviour: the bubbles are placed without the
        // submarine's offset, so they are only seen outside.
        if outside {
            let from = near(&mut particles.rng, 5.0);
            let v = [
                range_f32(&mut particles.rng, -50.0, 50.0),
                range_f32(&mut particles.rng, -100.0, 50.0),
            ];
            drop(particles, env, "bubbles", Spawn::at(0, from, v), 1.0);
        }
        let spawn = flying(&mut particles.rng, [200.0, 700.0]);
        drop(particles, env, "gib", spawn, 1.0);
    }
    for _ in 0..30 {
        let spawn = flying(&mut particles.rng, [50.0, 500.0]);
        drop(particles, env, "heavygib", spawn, 1.0);
    }
}

/// `count` splashes thrown up at the surface.
fn splashes(
    particles: &mut ParticleSystem,
    env: &Env,
    at: [f32; 2],
    count: f32,
    (up, spread): (f32, f32),
    size: f32,
    hull: Option<usize>,
) {
    for _ in 0..count.ceil() as usize {
        let v = vector(&mut particles.rng, spread);
        let rotation = range_f32(&mut particles.rng, 0.0, std::f32::consts::TAU);
        let spawn = Spawn {
            rotation,
            hull_guess: hull,
            ..Spawn::at(0, at, [v[0], up + v[1]])
        };
        drop(particles, env, "watersplash", spawn, size);
    }
}

fn bubbles(
    particles: &mut ParticleSystem,
    env: &Env,
    at: [f32; 2],
    velocity: [f32; 2],
    hull: Option<usize>,
) {
    let spawn = Spawn {
        hull_guess: hull,
        ..Spawn::at(0, at, velocity)
    };
    drop(particles, env, "bubbles", spawn, 1.0);
}

/// §9.2: a limb crossed the surface.
fn limb_splash(
    particles: &mut ParticleSystem,
    env: &Env,
    at: [f32; 2],
    v: [f32; 2],
    hull: Option<usize>,
) {
    let speed = v[1].abs();
    let size = (speed * 0.1).clamp(1.0, 2.0);
    let push = (speed * 20.0, speed * 10.0);
    splashes(particles, env, at, speed.clamp(1.0, 5.0), push, size, hull);
    bubbles(particles, env, at, v.map(|x| x * 0.001), hull);
    if v[1] < 0.0 {
        // Some follow the diver down.
        bubbles(particles, env, at, v.map(|x| x * 10.0), hull);
    }
}

/// §9.2: an item fell into the water.
fn item_splash(
    particles: &mut ParticleSystem,
    env: &Env,
    at: [f32; 2],
    v: [f32; 2],
    mass: f32,
    hull: Option<usize>,
) {
    let (speed, mass) = (v[1].abs(), mass.clamp(0.5, 20.0));
    let size = (speed * 0.1 * mass).clamp(1.0, 4.0);
    let push = (speed * mass, speed * 10.0);
    splashes(particles, env, at, speed.clamp(1.0, 10.0), push, size, hull);
    bubbles(particles, env, at, v.map(|x| x * mass), hull);
}

#[cfg(test)]
#[path = "body_particles_tests.rs"]
mod tests;
