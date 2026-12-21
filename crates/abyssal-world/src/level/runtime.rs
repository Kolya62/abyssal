// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level walls at runtime: moving extra walls, destructible walls (damage,
//! destruction, fragments, hit points for particles) and the values of
//! their network events. The physics bodies are reached through
//! [`WallPhysics`]; message framing belongs to the multiplayer layer (these
//! are the hooks it calls).
//!
//! Rules: `docs/specs/level-generation.md` §24.

use abyssal_core::random::GameRng;

use super::Level;
use super::graph::CellType;
use super::math::{Vec2, gift_wrap, line_intersection};
use super::walls::edge_normal;

/// Fragments stop splitting below this side length (§24.2).
pub const FRAGMENT_MIN_SIDE: f32 = 1000.0;
/// At most this many fragment triangles (§24.2).
pub const FRAGMENT_MAX: usize = 32;
/// Fade-out of fragments in seconds (§24.2).
pub const FRAGMENT_FADE_OUT: f32 = 20.0;
/// Interval of the "all moving walls" event (§24.3).
pub const MOVING_WALLS_INTERVAL: f32 = 5.0;

/// The physics side of the extra walls (index = extra wall index).
pub trait WallPhysics {
    /// Body position in sim units.
    fn position(&self, wall: usize) -> Option<Vec2>;
    /// Body mass.
    fn mass(&self, wall: usize) -> f32;
    /// Applies a force (sim units) at the centre of mass.
    fn apply_force(&mut self, wall: usize, force: Vec2);
    /// Takes the body out of the world.
    fn remove(&mut self, wall: usize);
}

/// Runtime state of one extra wall.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WallState {
    /// Position at the first update (display units).
    pub original_position: Option<Vec2>,
    /// Movement phase, 0…2π.
    pub move_state: f32,
    /// Damage taken (destructible walls).
    pub damage: f32,
    /// Destroyed.
    pub destroyed: bool,
    /// Fade-out duration (0 = none).
    pub fade_out_duration: f32,
    /// Fade-out timer.
    pub fade_out_timer: f32,
    /// A single-wall network event is pending (§24.3).
    pub network_update_pending: bool,
}

/// A fragment of a destroyed wall (§24.2), to become a decorative
/// destructible wall in the unsynced wall list.
#[derive(Debug, Clone, PartialEq)]
pub struct Fragment {
    /// Gift-wrapped vertices relative to `centre`.
    pub vertices: Vec<Vec2>,
    /// Centroid (display units, world).
    pub centre: Vec2,
    /// Linear damping.
    pub linear_damping: f32,
    /// Angular damping.
    pub angular_damping: f32,
    /// Velocity (sim units).
    pub velocity: Vec2,
    /// Angular velocity.
    pub angular_velocity: f32,
}

/// What a damage call did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DamageResult {
    /// Hit particle position and direction [client] (§24.2 hit particles).
    pub hit: Option<(Vec2, Vec2)>,
    /// The wall was destroyed: its world position for the `icebreak`
    /// sound and the fragments.
    pub destroyed: Option<(Vec2, Vec<Fragment>)>,
}

/// The extra walls' runtime state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelWalls {
    /// Per extra wall, in list order.
    pub states: Vec<WallState>,
    /// Time since the last "all moving walls" event.
    pub moving_event_timer: f32,
}

/// The split of a destroyed wall into triangles (§24.2 Fragments):
/// per cell, per edge, (p1 + t, p2 + t, cell centre); then the triangle
/// with the longest side (first wins: triangles in order, sides v0v1,
/// v1v2, v2v0) is split at that side's midpoint while it is at least
/// 1000 long and there are fewer than 32 triangles.
pub fn fragment_triangles(level: &Level, cells: &[usize]) -> Vec<[Vec2; 3]> {
    let geo = &level.geometry;
    let mut tris: Vec<[Vec2; 3]> = Vec::new();
    for &c in cells {
        let t = geo.cells[c].translation;
        let centre = geo.centre(c);
        for &e in &geo.cells[c].edges {
            let e = &geo.edges[e];
            tris.push([e.p1 + t, e.p2 + t, centre]);
        }
    }
    split_triangles(tris)
}

/// The split loop of [`fragment_triangles`].
pub fn split_triangles(mut tris: Vec<[Vec2; 3]>) -> Vec<[Vec2; 3]> {
    while tris.len() < FRAGMENT_MAX {
        let mut best: Option<(usize, usize, f32)> = None;
        for (i, t) in tris.iter().enumerate() {
            for s in 0..3 {
                let len = t[s].distance(t[(s + 1) % 3]);
                if best.is_none_or(|(_, _, b)| len > b) {
                    best = Some((i, s, len));
                }
            }
        }
        let Some((i, s, len)) = best else {
            break;
        };
        if len < FRAGMENT_MIN_SIDE {
            break;
        }
        let t = tris[i];
        let (a, b, c) = (t[s], t[(s + 1) % 3], t[(s + 2) % 3]);
        let mid = (a + b) * 0.5;
        tris[i] = [a, mid, c];
        tris.push([mid, b, c]);
    }
    tris
}

/// `WriteRangedSingle` value: `trunc(((v − min) / (max − min)) × (2^bits −
/// 1))` as an unsigned integer.
pub fn ranged_to_bits(v: f32, min: f32, max: f32, bits: u32) -> u32 {
    let unit = ((v - min) / (max - min)).clamp(0.0, 1.0);
    let max_val = ((1u64 << bits) - 1) as f32;
    (max_val * unit) as u32
}

/// The inverse of [`ranged_to_bits`].
pub fn ranged_from_bits(value: u32, min: f32, max: f32, bits: u32) -> f32 {
    let max_val = ((1u64 << bits) - 1) as f32;
    min + (max - min) * (value as f32 / max_val)
}

impl LevelWalls {
    /// The state for every extra wall of `level`, with the destructible
    /// walls' starting damage.
    pub fn new(level: &Level) -> Self {
        Self {
            states: level
                .extra_walls
                .iter()
                .map(|w| WallState {
                    damage: w.destructible.map_or(0.0, |d| d.damage),
                    destroyed: w.destructible.is_some_and(|d| d.destroyed),
                    ..WallState::default()
                })
                .collect(),
            moving_event_timer: 0.0,
        }
    }

    /// §24.1–§24.2 update of every non-static wall.
    pub fn update(&mut self, level: &mut Level, physics: &mut dyn WallPhysics, dt: f32) {
        for i in 0..level.extra_walls.len().min(self.states.len()) {
            let wall = &level.extra_walls[i];
            if wall.body.is_static || self.states[i].destroyed {
                continue;
            }
            let Some(pos) = physics.position(i) else {
                continue;
            };
            let display = pos * 100.0;
            for &c in &wall.cells {
                level.geometry.cells[c].translation = display;
            }
            let state = &mut self.states[i];
            let original = *state.original_position.get_or_insert(display);
            let amount = wall.move_amount;
            if amount.length_squared() > 0.0 && wall.move_speed > 0.0 {
                let tau = std::f32::consts::TAU;
                state.move_state =
                    (state.move_state + wall.move_speed / amount.length() * dt) % tau;
                let target = original + amount * state.move_state.sin();
                let mut f = target * 0.01 - pos;
                if f.length_squared() > 1.0 {
                    f = f.normalize();
                }
                physics.apply_force(i, f * physics.mass(i));
            }
            if state.fade_out_duration > 0.0 {
                state.fade_out_timer += dt;
                if state.fade_out_timer > state.fade_out_duration {
                    self.destroy(level, physics, i);
                }
            }
        }
    }

    /// Sets the move state from the network (clamped to [0, 2π]).
    pub fn set_move_state(&mut self, wall: usize, value: f32) {
        if let Some(s) = self.states.get_mut(wall) {
            s.move_state = value.clamp(0.0, std::f32::consts::TAU);
        }
    }

    /// §24.2 damage at a world position (authority). `client_only` = a
    /// client in multiplayer: only the hit particles. Fragment draws use
    /// the unsynced stream.
    #[allow(clippy::too_many_arguments)] // mirrors the hook's inputs
    pub fn damage(
        &mut self,
        level: &mut Level,
        physics: &mut dyn WallPhysics,
        wall: usize,
        amount: f32,
        world_pos: Vec2,
        client_only: bool,
        unsynced: &mut dyn GameRng,
    ) -> DamageResult {
        let mut out = DamageResult::default();
        let Some(def) = level.extra_walls.get(wall) else {
            return out;
        };
        let Some(d) = def.destructible else {
            return out;
        };
        if amount > 0.0 {
            out.hit = hit_point(level, physics, wall, world_pos);
        }
        if client_only || self.states[wall].destroyed {
            return out;
        }
        let state = &mut self.states[wall];
        if amount != 0.0 {
            state.network_update_pending = true;
        }
        state.damage += amount;
        if state.damage >= d.max_health {
            out.destroyed = Some(self.destroy_with_fragments(level, physics, wall, unsynced));
        }
        out
    }

    /// Client: damage from the network (§24.2 "set damage").
    pub fn set_damage(
        &mut self,
        level: &mut Level,
        physics: &mut dyn WallPhysics,
        wall: usize,
        value: f32,
        unsynced: &mut dyn GameRng,
    ) -> Option<(Vec2, Vec<Fragment>)> {
        let d = level.extra_walls.get(wall)?.destructible?;
        let state = self.states.get_mut(wall)?;
        state.damage = value;
        if state.damage >= d.max_health && !state.destroyed {
            return Some(self.destroy_with_fragments(level, physics, wall, unsynced));
        }
        None
    }

    fn destroy_with_fragments(
        &mut self,
        level: &mut Level,
        physics: &mut dyn WallPhysics,
        wall: usize,
        unsynced: &mut dyn GameRng,
    ) -> (Vec2, Vec<Fragment>) {
        let pos = physics.position(wall).unwrap_or_default();
        let cells = level.extra_walls[wall].cells.clone();
        let tris = fragment_triangles(level, &cells);
        let mut frags = Vec::with_capacity(tris.len());
        let r = |rng: &mut dyn GameRng, a: f32, b: f32| {
            (rng.next_double() * (f64::from(b) - f64::from(a)) + f64::from(a)) as f32
        };
        for t in tris {
            let centre = (t[0] + t[1] + t[2]) * (1.0 / 3.0);
            let rel: Vec<Vec2> = t.iter().map(|v| *v - centre).collect();
            let linear_damping = r(unsynced, 0.2, 0.3);
            let angular_damping = r(unsynced, 0.1, 0.2);
            let angle = r(unsynced, 0.0, std::f32::consts::TAU);
            let random = Vec2::new(angle.cos(), angle.sin()) * 0.5;
            let mut velocity = centre * 0.01 - pos + random;
            if velocity.length() > 15.0 {
                velocity = velocity.normalize() * 15.0;
            }
            frags.push(Fragment {
                vertices: gift_wrap(&rel),
                centre,
                linear_damping,
                angular_damping,
                velocity,
                angular_velocity: r(unsynced, -0.5, 0.5),
            });
        }
        self.destroy(level, physics, wall);
        (pos * 100.0, frags)
    }

    /// §24.2 destroy: once; every cell Removed; the body leaves the world.
    pub fn destroy(&mut self, level: &mut Level, physics: &mut dyn WallPhysics, wall: usize) {
        let Some(state) = self.states.get_mut(wall) else {
            return;
        };
        if state.destroyed {
            return;
        }
        state.destroyed = true;
        for &c in &level.extra_walls[wall].cells {
            level.geometry.cells[c].cell_type = CellType::Removed;
        }
        if let Some(d) = &mut level.extra_walls[wall].destructible {
            d.destroyed = true;
        }
        physics.remove(wall);
    }

    /// §24.3 single wall event payload: the wall index (65535 when absent)
    /// and the damage byte.
    pub fn single_event(&self, level: &Level, wall: Option<usize>) -> (u16, u8) {
        let Some(i) = wall else {
            return (u16::MAX, 0);
        };
        let max = level
            .extra_walls
            .get(i)
            .and_then(|w| w.destructible)
            .map_or(1.0, |d| d.max_health);
        let damage = self.states.get(i).map_or(0.0, |s| s.damage);
        let t = if max == 0.0 {
            0.0
        } else {
            (damage / max).clamp(0.0, 1.0)
        };
        let byte = ((t * 255.0) as i32).clamp(0, 255) as u8;
        (u16::try_from(i).unwrap_or(u16::MAX), byte)
    }

    /// Client side of [`LevelWalls::single_event`]: the damage value.
    pub fn damage_from_byte(level: &Level, wall: u16, byte: u8) -> Option<(usize, f32)> {
        let i = usize::from(wall);
        let d = level.extra_walls.get(i)?.destructible?;
        Some((i, d.max_health * f32::from(byte) / 255.0))
    }

    /// §24.3 "all moving walls" payload: per non-static wall in list
    /// order, the body position (sim) and the 16-bit move state.
    pub fn moving_event(&self, level: &Level, physics: &dyn WallPhysics) -> Vec<(Vec2, u32)> {
        level
            .extra_walls
            .iter()
            .enumerate()
            .filter(|(_, w)| !w.body.is_static)
            .map(|(i, _)| {
                let p = physics.position(i).unwrap_or_default();
                let s = self.states.get(i).map_or(0.0, |s| s.move_state);
                (p, ranged_to_bits(s, 0.0, std::f32::consts::TAU, 16))
            })
            .collect()
    }

    /// Server: the walls whose single event is due (pending flags are
    /// cleared), and whether the all-walls event is due this update.
    pub fn due_events(&mut self, level: &Level, dt: f32) -> (Vec<usize>, bool) {
        let mut singles = Vec::new();
        for (i, s) in self.states.iter_mut().enumerate() {
            if s.network_update_pending {
                s.network_update_pending = false;
                singles.push(i);
            }
        }
        let any_moving = level.extra_walls.iter().any(|w| !w.body.is_static);
        self.moving_event_timer += dt;
        let all = any_moving && self.moving_event_timer >= MOVING_WALLS_INTERVAL;
        if all {
            self.moving_event_timer = 0.0;
        }
        (singles, all)
    }

    /// Alpha of a fading wall [client]: 1 until the last second.
    pub fn alpha(&self, wall: usize) -> f32 {
        let Some(s) = self.states.get(wall) else {
            return 1.0;
        };
        if s.fade_out_duration <= 0.0 {
            return 1.0;
        }
        (s.fade_out_duration - s.fade_out_timer).clamp(0.0, 1.0)
    }
}

/// §24.2 hit particles: the position and direction.
fn hit_point(
    level: &Level,
    physics: &dyn WallPhysics,
    wall: usize,
    p: Vec2,
) -> Option<(Vec2, Vec2)> {
    let pos = physics.position(wall)? * 100.0;
    let mut dir = p - pos;
    if dir.length_squared() > 0.0001 {
        dir = dir.normalize();
    }
    let geo = &level.geometry;
    let cells = &level.extra_walls[wall].cells;
    if cells.iter().any(|&c| geo.contains(c, p)) {
        return Some((p, dir));
    }
    for &c in cells {
        let t = geo.cells[c].translation;
        let centre = geo.centre(c);
        for &e in &geo.cells[c].edges {
            let e = &geo.edges[e];
            if let Some(hit) = line_intersection(p, centre, e.p1 + t, e.p2 + t, true) {
                let n = edge_normal(e.p1 + t, e.p2 + t, Some(centre));
                return Some((hit, n));
            }
        }
    }
    Some((p, dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragments_split_long_sides_up_to_32() {
        let big = vec![[
            Vec2::new(0.0, 0.0),
            Vec2::new(8000.0, 0.0),
            Vec2::new(0.0, 8000.0),
        ]];
        let out = split_triangles(big);
        assert_eq!(out.len(), FRAGMENT_MAX);
        let small = vec![[
            Vec2::new(0.0, 0.0),
            Vec2::new(900.0, 0.0),
            Vec2::new(0.0, 900.0),
        ]];
        // The hypotenuse (1273) is split once, then every side is < 1000.
        let out = split_triangles(small);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0][1], Vec2::new(450.0, 450.0));
    }

    #[test]
    fn ranged_move_state_round_trips() {
        let tau = std::f32::consts::TAU;
        assert_eq!(ranged_to_bits(0.0, 0.0, tau, 16), 0);
        assert_eq!(ranged_to_bits(tau, 0.0, tau, 16), 65535);
        let v = ranged_from_bits(ranged_to_bits(1.0, 0.0, tau, 16), 0.0, tau, 16);
        assert!((v - 1.0).abs() < tau / 65535.0 * 1.01);
    }
}
