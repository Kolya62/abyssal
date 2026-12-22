// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The steering managers: the persistent accumulator with seek, wander and
//! manual steering (outdoor manager), and the indoor manager's state
//! (path, target, timers, remembered door).
//!
//! Rules: docs/specs/ai-pathfinding.md §6 (outdoor manager), §7 (indoor
//! state and timers). Path planning and following live in [`super::nav`],
//! the ray casts of obstacle avoidance (§6.4) in [`super::rays`].

use abyssal_physics::{BodyHandle, Vec2};
use bevy_ecs::prelude::Entity;

use super::pathfinder::SteeringPath;

/// A fixed step of the indoor timers (§7: 1/60 s per update call).
pub const INDOOR_STEP: f32 = 1.0 / 60.0;
// Matches original behaviour: wander circle and angle step (§6.3).
const WANDER_DISTANCE: f32 = 2.5;
const WANDER_RADIUS: f32 = 0.3;
const WANDER_ANGLE_STEP: f32 = 1.5;
/// Distance from the level's sides where the wander turns back (px).
const EDGE_MARGIN: f32 = 5000.0;

/// State of the obstacle avoidance (§6.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Avoid {
    /// Simulation time of the last casts (s).
    pub cast_at: f64,
    /// The last casts met an obstacle.
    pub hit: bool,
    /// The last hit point (solver space, m).
    pub point: Vec2,
    /// The direction the casts asked for.
    pub desired: Vec2,
    /// The smoothed direction in use.
    pub dir: Vec2,
}

impl Default for Avoid {
    fn default() -> Self {
        Self {
            cast_at: f64::NEG_INFINITY,
            hit: false,
            point: Vec2::ZERO,
            desired: Vec2::ZERO,
            dir: Vec2::ZERO,
        }
    }
}

/// Both steering managers of a controller; `indoor` says which is current.
#[derive(Debug, Clone, PartialEq)]
pub struct Steering {
    /// The accumulator (m/s), persistent between ticks (§6.1).
    pub acc: Vec2,
    /// Wander angle (rad).
    pub wander_angle: f32,
    /// Last seek direction.
    pub last_seek: Option<Vec2>,
    /// Obstacle avoidance.
    pub avoid: Avoid,
    /// The indoor manager is current.
    pub indoor: bool,
    /// The current path.
    pub path: Option<SteeringPath>,
    /// The target the path was planned for (host frame, m).
    pub target: Option<Vec2>,
    /// The path is dirty.
    pub dirty: bool,
    /// Path timer (s).
    pub path_timer: f32,
    /// Door check timer (s).
    pub door_timer: f32,
    /// Wander wall-ray timer (s).
    pub wander_timer: f32,
    /// Button press cooldown (s).
    pub button_timer: f32,
    /// The remembered door and whether it should be open.
    pub last_door: Option<(Entity, bool)>,
    /// The wall or item-blocking bodies left and right of the character,
    /// found by the wander rays every 1 s (§7.6); `None` before the first
    /// cast. The distances to them are measured every update.
    pub wander_bodies: Option<[Option<BodyHandle>; 2]>,
}

impl Steering {
    /// A new pair of managers (unsynced draws: wander angle U(0, 2π), path
    /// timer U(0, 1)).
    pub fn new(wander_angle: f32, path_timer: f32) -> Self {
        Self {
            acc: Vec2::ZERO,
            wander_angle,
            last_seek: None,
            avoid: Avoid::default(),
            indoor: true,
            path: None,
            target: None,
            dirty: false,
            path_timer,
            door_timer: 0.0,
            wander_timer: 0.0,
            button_timer: 0.0,
            last_door: None,
            wander_bodies: None,
        }
    }

    /// Resets the accumulator.
    pub fn reset(&mut self) {
        self.acc = Vec2::ZERO;
    }

    /// Drops the path (dirty).
    pub fn reset_path(&mut self) {
        self.path = None;
        self.dirty = true;
    }

    /// Switches to the indoor manager: its steering and path are reset
    /// (`ai-core.md` §3.6).
    pub fn use_indoor(&mut self) {
        if !self.indoor {
            self.indoor = true;
            self.reset();
            self.reset_path();
        }
    }

    /// Switches to the outdoor manager: its steering is reset.
    pub fn use_outdoor(&mut self) {
        if self.indoor {
            self.indoor = false;
            self.reset();
        }
    }

    /// Plain seek (§6.1): `weight` × the unit vector toward the target.
    pub fn seek_simple(&mut self, host: Vec2, target: Vec2, weight: f32) {
        let d = target - host;
        let l = d.length();
        if l < 0.00001f32.sqrt() {
            return;
        }
        let u = (1.0 / l) * d;
        self.last_seek = Some(u);
        self.acc += weight * u;
    }

    /// Adds a manual steering vector when finite.
    pub fn manual(&mut self, v: Vec2) {
        if v.is_valid() {
            self.acc += v;
        }
    }

    /// Wander (§6.3) without the level-edge term. `host` = the host's
    /// current steering, `draw` = an unsynced U(0, 1) draw.
    pub fn wander(&mut self, host: Vec2, weight: f32, draw: f32) {
        self.wander_inside(host, weight, draw, None);
    }

    /// Wander (§6.3); `level` = the host's world x and the level's width
    /// (px): beyond the sides the wander leans back.
    pub fn wander_inside(&mut self, host: Vec2, weight: f32, draw: f32, level: Option<(f32, f32)>) {
        let mut centre = if host.length_squared() > 0.0 {
            host
        } else {
            Vec2::new(0.0, 1.0)
        };
        centre.normalize();
        let centre = WANDER_DISTANCE * centre;
        let disp = Vec2::new(self.wander_angle.cos(), self.wander_angle.sin());
        self.wander_angle += draw * WANDER_ANGLE_STEP - WANDER_ANGLE_STEP / 2.0;
        let mut new = centre + WANDER_RADIUS * disp;
        if let Some((x, width)) = level {
            if x < -EDGE_MARGIN {
                new.x += (-EDGE_MARGIN - x) * weight / EDGE_MARGIN;
            } else if x > width - EDGE_MARGIN {
                new.x -= (x - (width - EDGE_MARGIN)) * weight / EDGE_MARGIN;
            }
        }
        if (new + host).length() > weight {
            new.normalize();
            new = weight * new;
        }
        self.acc += new;
    }

    /// The update (§6.2): returns the host steering. `invert` = the
    /// character has an `invertcontrols` affliction.
    pub fn update(&mut self, speed: f32, invert: bool) -> Vec2 {
        if !self.acc.is_valid() || self.acc.length_squared() == 0.0 {
            self.acc = Vec2::ZERO;
            return Vec2::ZERO;
        }
        let l = self.acc.length();
        if l > speed.abs() {
            self.acc = (speed.abs() / l) * self.acc;
        }
        if invert {
            self.acc = -self.acc;
        }
        self.acc
    }

    /// The indoor timers (§7): a fixed 1/60 s per call. `door_settled` =
    /// there is no remembered door, it should be closed, or it is fully
    /// open.
    pub fn indoor_timers(&mut self, door_settled: bool) {
        self.door_timer -= INDOOR_STEP;
        self.wander_timer -= INDOOR_STEP;
        self.path_timer -= INDOOR_STEP;
        if door_settled {
            self.button_timer = 0.0;
        } else {
            self.button_timer -= INDOOR_STEP;
        }
    }

    /// Has a valid path (`ai-core.md` §3.5).
    pub fn has_valid_path(&self, require_not_dirty: bool, require_unfinished: bool) -> bool {
        if !self.indoor {
            return false;
        }
        let Some(p) = &self.path else {
            return false;
        };
        !p.unreachable
            && (!require_unfinished || !p.finished())
            && (!require_not_dirty || !self.dirty)
    }

    /// The current path is unreachable (`ai-core.md` §3.5).
    pub fn path_unreachable(&self) -> bool {
        self.indoor && !self.dirty && self.path.as_ref().is_some_and(|p| p.unreachable)
    }

    /// The current path is null or unreachable.
    pub fn path_null_or_unreachable(&self) -> bool {
        self.path_unreachable() || (self.indoor && self.path.is_none())
    }

    /// The current path is finished.
    pub fn path_finished(&self) -> bool {
        self.indoor && !self.dirty && self.path.as_ref().is_some_and(SteeringPath::finished)
    }
}
