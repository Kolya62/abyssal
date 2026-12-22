// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Particles of water flowing through gaps.
//! Rules: `docs/specs/gap-particles.md` (§3 exits, §4 base position, §5
//! density, §6 regimes and timer, §7–§9 emission, §10 spatter).

use abyssal_core::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI};

use abyssal_core::random;

use super::{Env, EnvGap, ParticleSystem, Spawn, clamp, sign};

// Matches original behaviour: constants of gap-particles.md §12.
const HEAVY: f32 = 20_000.0;
const DRIP: f32 = 100.0;
const WALL_SECTION: f32 = 96.0;
const SPLASH_FULL: f32 = 0.95;
const BUBBLE_WATER: f32 = 0.1;

/// The four prefabs gaps use, by name (`gap-particles.md` §11).
#[derive(Debug, Clone, Copy, Default)]
struct Prefabs {
    splash: Option<usize>,
    drop: Option<usize>,
    spatter: Option<usize>,
    bubbles: Option<usize>,
}

/// Per-gap particle timers (`T`, §2), keyed by the gap's creation index
/// (breach gaps made one after another can share a freed id).
#[derive(Debug, Default)]
pub struct GapEmitter {
    timers: HashMap<u32, f32>,
}

/// `Math.Max` of floats: NaN when either is NaN (§5: a NaN density keeps
/// the vertical rate NaN).
fn max_nan(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else {
        a.max(b)
    }
}

/// One emission pass of a gap: its state, the target hull and the world
/// offset of the gap's submarine.
struct Pass<'a> {
    env: &'a Env,
    gap: &'a EnvGap,
    target: usize,
    offset: [f32; 2],
    prefabs: Prefabs,
}

impl Pass<'_> {
    fn world(&self, p: [f32; 2]) -> [f32; 2] {
        [p[0] + self.offset[0], p[1] + self.offset[1]]
    }

    fn target_water(&self) -> (f32, f32) {
        let h = &self.env.hulls[self.target];
        (h.water, h.volume())
    }

    /// Creates a particle by name at hidden-frame point `p` with the target
    /// hull as the guess; returns the slot.
    fn create(
        &self,
        system: &mut ParticleSystem,
        prefab: Option<usize>,
        p: [f32; 2],
        velocity: [f32; 2],
        rotation: f32,
    ) -> Option<usize> {
        let spawn = Spawn {
            rotation,
            hull_guess: Some(self.target),
            ..Spawn::at(prefab?, self.world(p), velocity)
        };
        system.create(self.env, spawn)
    }

    /// A splash or spatter of heavy flow: removed at once without a hull,
    /// else scaled by `factor`.
    fn scale_or_remove(system: &mut ParticleSystem, slot: Option<usize>, factor: f32) {
        let Some(slot) = slot else { return };
        let no_hull = system.particle(slot).is_some_and(|p| p.hull.is_none());
        if no_hull {
            // The size change of the removed object has no effect (§15.7).
            system.remove(slot);
        } else if let Some(p) = system.particle_mut(slot) {
            p.size = [p.size[0] * factor, p.size[1] * factor];
        }
    }

    /// §10.
    fn spatter(&self, system: &mut ParticleSystem, p: [f32; 2]) {
        let [x, y, w, h] = self.gap.rect;
        let l = self.gap.smoothed;
        let (q, rotation) = if self.gap.horizontal {
            let rot = if l[0] > 0.0 { 0.0 } else { PI };
            ([p[0], (y - h / 2) as f32], rot)
        } else {
            let rot = if l[1] > 0.0 { -FRAC_PI_2 } else { FRAC_PI_2 };
            ([(x + w / 2) as f32, p[1]], rot)
        };
        let slot = self.create(system, self.prefabs.spatter, q, [0.0; 2], rotation);
        let factor = clamp(l[0].hypot(l[1]) / 200.0, 0.5, 1.0);
        Self::scale_or_remove(system, slot, factor);
    }

    /// Spatters only for small room-to-room gaps and outside gaps.
    fn spatters(&self) -> bool {
        self.gap.size() <= WALL_SECTION || !self.gap.is_room_to_room()
    }
}

impl GapEmitter {
    /// Emits the flow particles of every gap whose update reached its end
    /// this tick, in the order the gaps ran (`gap-particles.md` §1).
    pub fn emit(&mut self, system: &mut ParticleSystem, env: &Env) {
        let prefabs = Prefabs {
            splash: system.prefab_index("watersplash"),
            drop: system.prefab_index("waterdrop"),
            spatter: system.prefab_index("waterspatter"),
            bubbles: system.prefab_index("bubbles"),
        };
        let mut runs: Vec<(u32, f32, usize)> = env
            .gaps
            .iter()
            .enumerate()
            .filter_map(|(i, g)| g.emission.map(|(dt, order)| (order, dt, i)))
            .collect();
        runs.sort_by_key(|r| r.0);
        for (_, dt, i) in runs {
            let gap = &env.gaps[i];
            let timer = self.timers.entry(gap.creation).or_insert(0.0);
            emit_gap(system, env, gap, dt, timer, prefabs);
        }
        // Gaps that no longer exist (repaired breaches) drop their timers.
        if self.timers.len() > env.gaps.len() {
            let live: abyssal_core::collections::HashSet<u32> =
                env.gaps.iter().map(|g| g.creation).collect();
            self.timers.retain(|id, _| live.contains(id));
        }
    }
}

/// True when both hulls belong to one editor-linked room (§3 exit 2).
fn same_room(env: &Env, a: usize, b: usize) -> bool {
    let linked = |h: usize| env.hulls.get(h).map_or(&[][..], |x| &x.linked[..]);
    if linked(a).contains(&b) {
        return true;
    }
    let both = |h: usize| linked(h).contains(&a) && linked(h).contains(&b);
    linked(a).iter().any(|&h| both(h)) || linked(b).iter().any(|&h| both(h))
}

/// One gap's emission (§3–§10).
fn emit_gap(
    system: &mut ParticleSystem,
    env: &Env,
    gap: &EnvGap,
    dt: f32,
    timer: &mut f32,
    prefabs: Prefabs,
) {
    // §3.
    let Some(target) = gap.target.filter(|&t| t < env.hulls.len()) else {
        return;
    };
    if gap.is_room_to_room() && same_room(env, gap.links[0], gap.links[1]) {
        return;
    }
    let pass = Pass {
        env,
        gap,
        target,
        offset: env.offset(gap.sub),
        prefabs,
    };
    let [x, y, w, h] = gap.rect;
    let (f, l) = (gap.force, gap.smoothed);
    // §4.
    let mut p = [x as f32 + w as f32 / 2.0, y as f32 - h as f32 / 2.0];
    if gap.horizontal {
        p[0] += sign(f[0]) as f32;
        let r = random::range_f32(&mut system.rng, gap.higher, gap.lower);
        p[1] = clamp(r, (y - h) as f32, y as f32);
    }
    let [tx, ty, tw, th] = env.hulls[target].rect;
    p[0] = clamp(p[0], (tx + 1) as f32, (tx + tw - 1) as f32);
    p[1] = clamp(p[1], (ty - th + 1) as f32, (ty - 1) as f32);
    // §5.
    let fill = system.count() as f32 / system.limit() as f32;
    let m = (1.0 - fill) * (1.0 - fill);
    // §6.
    let l2 = l[0] * l[0] + l[1] * l[1];
    if l2 > HEAVY {
        *timer += dt;
        if gap.horizontal {
            heavy_horizontal(system, &pass, p, m, timer);
        } else {
            heavy_vertical(system, &pass, p, m, timer);
        }
    } else if l2 > DRIP && pass.spatters() {
        *timer += dt;
        drip(system, &pass, p, m, timer);
    } else {
        *timer = 0.0;
    }
}

/// §7.
fn heavy_horizontal(
    system: &mut ParticleSystem,
    pass: &Pass<'_>,
    base: [f32; 2],
    m: f32,
    t: &mut f32,
) {
    let gap = pass.gap;
    let [_, y, _, h] = gap.rect;
    let f = gap.force;
    let mut rate = gap.open * h as f32 * 0.1 * m;
    if gap.opened > 0.0 {
        rate *= 1.0 + gap.opened * 10.0;
    }
    let interval = 1.0 / rate;
    let mut p = base;
    while *t > interval {
        let vx = clamp(f[0], -5000.0, 5000.0) * random::range_f32(&mut system.rng, 0.5, 0.7);
        let vy = f[1] * random::range_f32(&mut system.rng, 0.5, 0.7);
        let v = [vx, vy];
        let (water, volume) = pass.target_water();
        if water < SPLASH_FULL * volume {
            let jitter = random::range_f32(&mut system.rng, 0.0, 10.0);
            let slot = pass.create(system, pass.prefabs.splash, [p[0], p[1] - jitter], v, 0.0);
            Pass::scale_or_remove(system, slot, (f[0].abs() / 500.0).min(5.0));
            if pass.spatters() {
                pass.spatter(system, p);
            }
        }
        if f[0].abs() > 300.0 && water > BUBBLE_WATER * volume {
            // Matches original behaviour: the shift accumulates and is used
            // by the following splashes of this call.
            p[0] += sign(f[0]) as f32 * 10.0;
            p[1] = if h < 32 {
                (y - h / 2) as f32
            } else {
                let lo = (y - h + 16) as f32;
                let hi = clamp(gap.lower, lo, (y - 16) as f32);
                random::range_f32(&mut system.rng, lo, hi)
            };
            pass.create(system, pass.prefabs.bubbles, p, v, 0.0);
        }
        *t -= interval;
    }
}

/// §8.
fn heavy_vertical(
    system: &mut ParticleSystem,
    pass: &Pass<'_>,
    base: [f32; 2],
    m: f32,
    t: &mut f32,
) {
    let gap = pass.gap;
    let env = pass.env;
    let [x, y, w, h] = gap.rect;
    let (f, l) = (gap.force, gap.smoothed);
    let centre_y =
        |rect: [i32; 4], sub: usize| rect[1] as f32 - rect[3] as f32 / 2.0 + env.offset(sub)[1];
    let target = &env.hulls[pass.target];
    let toward = centre_y(target.rect, target.sub) - centre_y([x, y, w, h], gap.sub);
    // Matches original behaviour: the timer keeps growing while the flow
    // points away from the target (§15.4).
    if sign(toward) != sign(l[1]) {
        return;
    }
    let rate = max_nan(gap.open * w as f32 * m, 10.0);
    let interval = 1.0 / rate;
    let mut p = base;
    while *t > interval {
        p[0] = random::range_i32(&mut system.rng, x, x + w + 1) as f32;
        let vx = l[0] * random::range_f32(&mut system.rng, 0.5, 0.7);
        let vy = clamp(l[1], -500.0, 1000.0) * random::range_f32(&mut system.rng, 0.5, 0.7);
        let v = [vx, vy];
        let (water, volume) = pass.target_water();
        if water < SPLASH_FULL * volume {
            let slot = pass.create(system, pass.prefabs.splash, p, v, 0.0);
            Pass::scale_or_remove(system, slot, clamp(w as f32 / 50.0, 1.5, 4.0));
            if pass.spatters() {
                pass.spatter(system, p);
            }
        }
        if f[1].abs() > 190.0
            && random::value(&mut system.rng) < 0.3
            && water > BUBBLE_WATER * volume
        {
            pass.create(
                system,
                pass.prefabs.bubbles,
                p,
                [f[0] / 2.0, f[1] / 2.0],
                0.0,
            );
        }
        *t -= interval;
    }
}

/// §9.
fn drip(system: &mut ParticleSystem, pass: &Pass<'_>, p: [f32; 2], m: f32, t: &mut f32) {
    let gap = pass.gap;
    let rate = gap.open * 10.0 * m;
    let interval = 1.0 / rate;
    while *t > interval {
        let mut v = gap.force;
        if !gap.horizontal {
            v[0] *= random::range_f32(&mut system.rng, 1.0, 3.0);
        }
        let (water, volume) = pass.target_water();
        if water < volume {
            let prefab = if random::range_f32(&mut system.rng, 0.0, gap.open) < 0.05 {
                pass.prefabs.drop
            } else {
                pass.prefabs.splash
            };
            pass.create(system, prefab, p, v, 0.0);
            pass.spatter(system, p);
        }
        pass.create(system, pass.prefabs.bubbles, p, v, 0.0);
        *t -= interval;
    }
}
