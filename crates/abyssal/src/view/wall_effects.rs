// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Particles of walls that are struck and breached.
//!
//! Rules: `docs/specs/wall-damage.md` §12 (struck sections), §6.7 step 4
//! (breaches). The blast itself runs in the simulation; its sound is in
//! [`super::audio`].

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::EntityId;
use abyssal_sim::sim::{BreachEffect, StruckSection, WallEvent};

use super::particles::{Env, ParticleSystem, Spawn};

// Matches original behaviour: damage 100 throws 25 pieces, a fragment flies
// up to 50 px/s and ignores the wall it came from for a second.
const FULL_DAMAGE: f32 = 100.0;
const PIECES: f32 = 25.0;
const PIECE_SPEED: [f32; 2] = [1.0, 50.0];
const PIECE_IGNORES_WALLS: f32 = 1.0;
/// Chance of a piece from a hit too small for one (a plasma cutter's).
const SMALL_HIT_CHANCE: f32 = 0.1;
/// Pieces of shrapnel, and as many sparks, of a breach.
const BREACH_PAIRS: usize = 51;
const BREACH_SPREAD: f32 = 0.2;
const SHRAPNEL_SPEED: [f32; 2] = [100.0, 3000.0];
const SPARK_SPEED: [f32; 2] = [1000.0, 3000.0];

/// How many pieces a hit of `damage` throws.
fn piece_count(damage: f32, random: &mut dyn FnMut() -> f32) -> usize {
    let varied = damage * between([0.75, 1.25], random);
    let count = (varied / FULL_DAMAGE).clamp(0.0, 1.0) * PIECES;
    if count >= 1.0 {
        count as usize
    } else {
        usize::from(random() < SMALL_HIT_CHANCE)
    }
}

fn between([lo, hi]: [f32; 2], random: &mut dyn FnMut() -> f32) -> f32 {
    lo + (hi - lo) * random()
}

/// A random point of a struck section.
fn section_point(s: &StruckSection, random: &mut dyn FnMut() -> f32) -> [f32; 2] {
    let x = (random() - 0.5) * s.size[0];
    let y = (random() - 0.5) * s.size[1];
    let (sin, cos) = s.rotation.sin_cos();
    [
        s.position[0] + x * cos - y * sin,
        s.position[1] + x * sin + y * cos,
    ]
}

/// The particles of this tick's wall events. `random` gives values in
/// [0, 1), `hulls` the index of a hull in `env`.
pub fn wall_particles(
    events: &[WallEvent],
    prefabs: &MapPrefabs,
    hulls: &HashMap<EntityId, usize>,
    particles: &mut ParticleSystem,
    env: &Env,
    random: &mut dyn FnMut() -> f32,
) {
    for e in events {
        match e {
            WallEvent::Struck(s) => struck(s, prefabs, particles, env, random),
            WallEvent::Breach(b) => breach(b, hulls, particles, env, random),
            _ => {}
        }
    }
}

fn struck(
    s: &StruckSection,
    prefabs: &MapPrefabs,
    particles: &mut ParticleSystem,
    env: &Env,
    random: &mut dyn FnMut() -> f32,
) {
    let count = piece_count(s.damage, random);
    if count == 0 {
        return;
    }
    let Some(prefab) = prefabs
        .structures
        .get(s.prefab)
        .and_then(|p| particles.prefab_index(&p.damage_particle))
    else {
        return;
    };
    for _ in 0..count {
        let at = section_point(s, random);
        let angle = random() * std::f32::consts::TAU;
        let speed = between(PIECE_SPEED, random);
        let spawn = Spawn {
            collision_ignore: PIECE_IGNORES_WALLS,
            ..Spawn::at(prefab, at, [angle.cos() * speed, angle.sin() * speed])
        };
        if particles.create(env, spawn).is_none() {
            break;
        }
    }
}

fn breach(
    b: &BreachEffect,
    hulls: &HashMap<EntityId, usize>,
    particles: &mut ParticleSystem,
    env: &Env,
    random: &mut dyn FnMut() -> f32,
) {
    let Some((hull, inward)) = b.inward else {
        return;
    };
    let (Some(shrapnel), Some(spark)) = (
        particles.prefab_index("shrapnel"),
        particles.prefab_index("whitespark"),
    ) else {
        return;
    };
    let hull_guess = hulls.get(&hull).copied();
    let [left, top, width, height] = b.rect;
    for _ in 0..BREACH_PAIRS {
        let at = [left + random() * width, top - random() * height];
        let spread = [-BREACH_SPREAD, BREACH_SPREAD];
        let way = [
            inward[0] + between(spread, random),
            inward[1] + between(spread, random),
        ];
        let mut full = false;
        for (prefab, speeds, collision_ignore) in
            [(shrapnel, SHRAPNEL_SPEED, 0.1), (spark, SPARK_SPEED, 0.05)]
        {
            let speed = between(speeds, random);
            let spawn = Spawn {
                hull_guess,
                collision_ignore,
                ..Spawn::at(prefab, at, [way[0] * speed, way[1] * speed])
            };
            full |= particles.create(env, spawn).is_none();
        }
        if full {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cycle(values: &'static [f32]) -> impl FnMut() -> f32 {
        let mut k = 0;
        move || {
            k += 1;
            values[(k - 1) % values.len()]
        }
    }

    #[test]
    fn pieces_follow_the_damage() {
        // × 1.0 of the variation.
        assert_eq!(piece_count(100.0, &mut cycle(&[0.5])), 25);
        assert_eq!(piece_count(1000.0, &mut cycle(&[0.5])), 25);
        assert_eq!(piece_count(20.0, &mut cycle(&[0.5])), 5);
        // A tiny hit: one piece in ten.
        assert_eq!(piece_count(1.0, &mut cycle(&[0.5, 0.09])), 1);
        assert_eq!(piece_count(1.0, &mut cycle(&[0.5, 0.1])), 0);
    }

    #[test]
    fn pieces_start_inside_the_turned_section() {
        let s = StruckSection {
            prefab: 0,
            position: [100.0, 50.0],
            size: [96.0, 10.0],
            rotation: std::f32::consts::FRAC_PI_2,
            damage: 100.0,
        };
        // The right end of a section turned by 90° is above its centre.
        let p = section_point(&s, &mut cycle(&[1.0, 0.5]));
        assert!((p[0] - 100.0).abs() < 1e-3 && (p[1] - 98.0).abs() < 1e-3);
    }
}
