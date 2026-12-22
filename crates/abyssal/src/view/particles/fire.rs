// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What fires show on the client: flame and smoke particles and one
//! flickering point light per fire.
//!
//! Rules: docs/specs/fire.md §14.1 (light), §14.2 (flames, smoke and
//! steam). The fire sounds (§14.3) are in `view::audio`.
//!
//! The light is kept in world coordinates; the original parents it to the
//! submarine, which only differs while the submarine moves.

use abyssal_core::collections::HashMap;

use abyssal_core::random;
use abyssal_sim::sim::FireSnapshot;

use super::{Env, ParticleSystem, Spawn};

// Matches original behaviour: fire light constants (fire.md §14.1).
const LIGHT_START_RANGE: f32 = 50.0;
const LIGHT_START_COLOR: [u8; 3] = [255, 229, 178];
const LIGHT_COLOR: [u8; 3] = [255, 114, 76];
const LIGHT_OFFSET_Y: f32 = 30.0;
/// Steam starts this far above the fire (§14.2).
const STEAM_ABOVE: f32 = 10.0;

/// One fire's light as the renderer gets it (world px, colour 0–1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FireLight {
    /// Position.
    pub position: [f32; 2],
    /// Range.
    pub range: f32,
    /// Colour; the flicker is in the alpha.
    pub color: [f32; 4],
}

#[derive(Debug, Clone, Copy)]
struct Visual {
    timer: f32,
    light: FireLight,
}

/// Client state of every burning fire, by fire id.
#[derive(Debug, Default)]
pub struct FireEmitter {
    fires: HashMap<u64, Visual>,
}

/// What a fire's hull gives its visuals.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FireHull {
    /// Index into [`Env::hulls`] (the particles' hull guess).
    pub index: Option<usize>,
    /// Oxygen ÷ volume.
    pub oxygen_fraction: f32,
}

/// Steam of a fire that water or a tool puts out (§14.2). `hull` is the
/// particles' hull guess.
pub fn steam(
    system: &mut ParticleSystem,
    env: &Env,
    s: &abyssal_sim::sim::fire::FireSteam,
    hull: Option<usize>,
) {
    let Some(prefab) = system.prefab_index("steam") else {
        return;
    };
    let ([x, y], [w, h]) = (s.position, s.size);
    let count = random::range_f32(&mut system.rng, -5.0, s.count);
    let mut i = 0;
    while (i as f32) < count {
        i += 1;
        let px = x + random::range_f32(&mut system.rng, 0.0, w);
        let py = if s.by_tool {
            random::range_f32(&mut system.rng, y - h, y) + STEAM_ABOVE
        } else {
            y + STEAM_ABOVE
        };
        let rise = w.max(0.0).sqrt() * random::range_f32(&mut system.rng, 20.0, 25.0);
        let mut spawn = Spawn::at(prefab, [px, py], [px - (x + w / 2.0), rise]);
        spawn.hull_guess = hull;
        system.create(env, spawn);
    }
}

impl FireEmitter {
    /// One tick: lights follow their fires (§14.1), flames and smoke are
    /// emitted (§14.2). `hull` describes a fire's hull.
    pub fn update(
        &mut self,
        system: &mut ParticleSystem,
        env: &Env,
        fires: &[FireSnapshot],
        hull: impl Fn(&FireSnapshot) -> FireHull,
        dt: f32,
    ) {
        self.fires.retain(|id, _| fires.iter().any(|f| f.id == *id));
        let flame = system.prefab_index("flame");
        let smoke = system.prefab_index("smoke");
        let flame_radius = flame
            .and_then(|i| system.prefabs().prefabs.get(i))
            .map_or(0.0, |p| p.collision_radius);
        for fire in fires {
            let [x, y] = fire.position;
            let [w, h] = fire.size;
            let visual = self.fires.entry(fire.id).or_insert_with(|| Visual {
                timer: 0.0,
                light: FireLight {
                    position: fire.position,
                    range: LIGHT_START_RANGE,
                    color: rgba(LIGHT_START_COLOR, 255),
                },
            });
            // §14.1: an intensity flicker (only the alpha is scaled).
            let flicker = random::range_f32(&mut system.rng, 0.8, 1.0);
            visual.light.color = rgba(LIGHT_COLOR, (255.0 * flicker) as u8);
            let size = w.max(h);
            if (visual.light.range * 0.2 - size).abs() > 1.0 {
                visual.light.range = 5.0 * size;
            }
            let d = [visual.light.position[0] - x, visual.light.position[1] - y];
            if d[0] * d[0] + d[1] * d[1] > 5.0 {
                visual.light.position = [x, y + LIGHT_OFFSET_Y];
            }
            // §14.2: flames at a rate of clamp(w / 2, 10, 200) per second.
            let info = hull(fire);
            let oxygen = info.oxygen_fraction.max(0.4);
            let growth = (info.oxygen_fraction * 100.0 / 10.0 - 1.0).min(1.0);
            let Some(flame) = flame else {
                continue;
            };
            let interval = 1.0 / (w / 2.0).clamp(10.0, 200.0);
            visual.timer += dt;
            let base = y - h;
            let centre = x + w / 2.0;
            while visual.timer >= interval {
                visual.timer -= interval;
                let px = x + random::range_f32(&mut system.rng, 0.0, w);
                let py = base + flame_radius;
                let vx = (px - centre).clamp(-200.0, 200.0);
                let vy =
                    (w.sqrt() * random::range_f32(&mut system.rng, 0.0, 15.0) * growth).max(0.0);
                let mut spawn = Spawn::at(flame, [px, py], [vx, vy]);
                spawn.hull_guess = info.index;
                if let Some(i) = system.create(env, spawn) {
                    scale(system, i, (w / 60.0 * oxygen).clamp(0.5, 1.0));
                }
                if random::range_i32(&mut system.rng, 0, 5) == 1
                    && let Some(smoke) = smoke
                {
                    let mut spawn = Spawn::at(smoke, [px, py], [vx, vy * 0.1]);
                    spawn.hull_guess = info.index;
                    if let Some(i) = system.create(env, spawn) {
                        scale(system, i, (w / 100.0 * oxygen).clamp(0.5, 1.0));
                    }
                }
            }
        }
    }

    /// No fire is tracked.
    pub fn is_empty(&self) -> bool {
        self.fires.is_empty()
    }

    /// The lights of the live fires, in fire order.
    pub fn lights<'a>(&'a self, fires: &'a [FireSnapshot]) -> impl Iterator<Item = FireLight> + 'a {
        fires
            .iter()
            .filter_map(|f| self.fires.get(&f.id).map(|v| v.light))
    }
}

fn rgba(rgb: [u8; 3], a: u8) -> [f32; 4] {
    let c = |v: u8| f32::from(v) / 255.0;
    [c(rgb[0]), c(rgb[1]), c(rgb[2]), c(a)]
}

fn scale(system: &mut ParticleSystem, i: usize, k: f32) {
    if let Some(p) = system.particle_mut(i) {
        p.size = [p.size[0] * k, p.size[1] * k];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_truncated_bytes() {
        assert_eq!(
            rgba(LIGHT_COLOR, 255),
            [1.0, 114.0 / 255.0, 76.0 / 255.0, 1.0]
        );
        // 0.8 × 255 = 204.
        assert_eq!((255.0f32 * 0.8) as u8, 204);
    }
}
