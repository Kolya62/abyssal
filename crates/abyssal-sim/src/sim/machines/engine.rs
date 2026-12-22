// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The engine: saved state, force smoothing, power draw ratio, thrust
//! magnitude and direction, propeller timer and `set_force`.
//! Rules: `docs/specs/engine-steering.md` §2–§5.

use abyssal_xml::Element;
use abyssal_xml::values::{parse_serialized_bool, parse_vec2};
use bevy_ecs::prelude::{Component, Entity};

use crate::sim::power::math::{lerp, nmin, parse_serialized_f32, xclamp};

// Matches original behaviour: engine constants (engine-steering.md §2–§5).
const DEFAULT_MAX_FORCE: f32 = 500.0;
const FORCE_SMOOTHING: f32 = 10.0;
const POWER_EXPONENT: f32 = 1.5;
const MAX_OVERVOLTAGE: f32 = 2.0;
const VOLTAGE_EXPONENT: f32 = 2.0 / 3.0;
const BASE_MULTIPLIER: f32 = 0.1;
const OPERATING_FORCE: f32 = 1.0;
const LOCK_TIME: f32 = 0.1;
const BROKEN_DECAY: f32 = 0.1;
const DAMAGE_PERIOD: f32 = 0.5;
const DAMAGE_RESTART: f32 = 0.1;

/// State of an `Engine` component (§2).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct EngineState {
    /// Index of the component among the prefab's components.
    pub component: usize,
    max_force: f32,
    /// The item's talent stats: maximum speed and speed (1 = none).
    pub talents: [f32; 2],
    /// `PropellerPos` with the item's current flips applied.
    pub propeller_pos: [f32; 2],
    /// `DisablePropellerDamage`.
    pub disable_propeller_damage: bool,
    /// `DisablePropellerParticles`.
    pub disable_propeller_particles: bool,
    /// `RotationAffectsThrustDirection`.
    pub rotation_affects_thrust: bool,
    /// `AllowBackwardsThrust` (prefab only).
    pub allow_backwards: bool,
    force: f32,
    /// Target force f* (−100…100).
    pub target_force: f32,
    /// The last `set_force` value; never cleared by the engine itself.
    pub last_received: Option<f32>,
    /// The character whose `helm` skill scales the thrust.
    pub user: Option<Entity>,
    /// Signal lock indicator timer (HUD).
    pub lock_timer: f32,
    /// Propeller damage timer.
    pub damage_timer: f32,
    /// The `propellerdamage` attack's damage range (px, before item scale).
    pub propeller_damage_range: Option<f32>,
    /// The item has a turret component (rotatable thruster).
    pub has_turret: bool,
    /// The item is flipped horizontally.
    pub flipped_x: bool,
    /// Item rotation in degrees.
    pub rotation: f32,
    /// Item scale.
    pub scale: f32,
    /// The thrust vector applied in the last update (N, sim units).
    pub last_thrust: [f32; 2],
}

impl EngineState {
    /// Builds the state from the prefab element and the saved element
    /// (attributes in element order through the setters).
    /// `legacy_sub` = loaded from a saved sub older than 1.15 (§2 legacy
    /// rule).
    pub fn load(
        component: usize,
        prefab: &Element,
        saved: Option<&Element>,
        flipped: [bool; 2],
        legacy_sub: bool,
    ) -> Self {
        let mut e = Self {
            component,
            max_force: DEFAULT_MAX_FORCE,
            talents: [1.0; 2],
            propeller_pos: [0.0; 2],
            disable_propeller_damage: false,
            disable_propeller_particles: false,
            rotation_affects_thrust: true,
            allow_backwards: true,
            force: 0.0,
            target_force: 0.0,
            last_received: None,
            user: None,
            lock_timer: 0.0,
            damage_timer: 0.0,
            propeller_damage_range: prefab.child("propellerdamage").map(|a| {
                a.attr("damagerange")
                    .and_then(parse_serialized_f32)
                    .unwrap_or(0.0)
            }),
            has_turret: false,
            flipped_x: flipped[0],
            rotation: 0.0,
            scale: 1.0,
            last_thrust: [0.0; 2],
        };
        if let Some(v) = prefab.attr("allowbackwardsthrust") {
            e.allow_backwards = parse_serialized_bool(v);
        }
        for el in std::iter::once(prefab).chain(saved) {
            for (name, value) in &el.attributes {
                match name.to_ascii_lowercase().as_str() {
                    "maxforce" => {
                        if let Some(v) = parse_serialized_f32(value) {
                            e.max_force = v.max(0.0);
                        }
                    }
                    "propellerpos" => {
                        if let Ok(v) = parse_vec2(value) {
                            e.propeller_pos = v;
                        }
                    }
                    "disablepropellerdamage" => {
                        e.disable_propeller_damage = parse_serialized_bool(value);
                    }
                    "disablepropellerparticles" => {
                        e.disable_propeller_particles = parse_serialized_bool(value);
                    }
                    "rotationaffectsthrustdirection" => {
                        e.rotation_affects_thrust = parse_serialized_bool(value);
                    }
                    _ => {}
                }
            }
        }
        // Saved unflipped (§4.6): the item's flips apply on load.
        if flipped[0] {
            e.propeller_pos[0] = -e.propeller_pos[0];
        }
        if flipped[1] {
            e.propeller_pos[1] = -e.propeller_pos[1];
        }
        if legacy_sub {
            e.rotation_affects_thrust = false;
        }
        e
    }

    /// `MaxForce`.
    pub fn max_force(&self) -> f32 {
        self.max_force
    }

    /// Minimum thrust: −100, or 0 without backwards thrust.
    pub fn min_thrust(&self) -> f32 {
        if self.allow_backwards { -100.0 } else { 0.0 }
    }

    /// Smoothed force f.
    pub fn force(&self) -> f32 {
        self.force
    }

    /// Force setter (clamped to [min thrust, 100]).
    pub fn set_force(&mut self, v: f32) {
        self.force = xclamp(v, self.min_thrust(), 100.0);
    }

    /// The draw ratio of §3: (|f*| ÷ 100)^1.5 (× power consumption and
    /// the repair factor in the power rule).
    pub fn draw_ratio(&self) -> f32 {
        (self.target_force.abs() / 100.0).powf(POWER_EXPONENT)
    }

    /// `set_force` (§5): `value` already parsed (`None` = ignored).
    pub fn receive_force(&mut self, value: Option<f32>, sender: Option<Entity>) -> bool {
        let Some(v) = value else {
            return false;
        };
        self.lock_timer = LOCK_TIME;
        self.last_received = Some(xclamp(v, self.min_thrust(), 100.0));
        self.user = sender;
        true
    }

    /// §4.1 steps 3, 5 and 6. `powered` = voltage ≥ min voltage.
    pub fn smooth(&mut self, dt: f32, powered: bool) {
        self.lock_timer -= dt;
        if let Some(v) = self.last_received {
            self.target_force = v;
        }
        let goal = if powered { self.target_force } else { 0.0 };
        let f = self.force;
        self.set_force(f + (goal - f) * FORCE_SMOOTHING * dt);
    }

    /// The broken update (§4.6): force decays by 0.1 per tick.
    pub fn broken_update(&mut self) {
        let f = self.force;
        self.set_force(f + (0.0 - f) * BROKEN_DECAY);
        self.last_thrust = [0.0; 2];
    }

    /// Operating: |f| > 1.
    pub fn operating(&self) -> bool {
        self.force.abs() > OPERATING_FORCE
    }

    /// Thrust magnitude F (§4.2). `min_voltage` as read (0 when the draw
    /// is 0); `helm` = the user's `helm` skill if there is a user;
    /// `sub_flipped` = the submarine is flipped horizontally.
    pub fn thrust(
        &self,
        voltage: f32,
        min_voltage: f32,
        condition_ratio: f32,
        helm: Option<f32>,
        sub_flipped: bool,
    ) -> f32 {
        let v = if min_voltage <= 0.0 {
            1.0
        } else {
            nmin(voltage, MAX_OVERVOLTAGE)
        };
        let mut f = self.force * v.powf(VOLTAGE_EXPONENT);
        let mut m = BASE_MULTIPLIER;
        if let Some(skill) = helm {
            m *= lerp(0.5, 2.0, (skill / 100.0).sqrt());
        }
        // There is no tinkering yet.
        f = f * (self.max_force * self.talents[0]) * m;
        f *= lerp(0.5, 2.0, condition_ratio);
        f *= self.talents[1];
        if sub_flipped != (self.flipped_x && self.has_turret) {
            f = -f;
        }
        f
    }

    /// The rotation of §4.3 applied to (x, y): by −θ in double precision.
    /// `barrel` = the turret's barrel rotation (radians), if known.
    fn rotate(&self, mut x: f32, y: f32, barrel: Option<f32>) -> [f32; 2] {
        if self.has_turret && self.flipped_x {
            x = -x;
        }
        let theta = if self.has_turret {
            // Assumption: without turret state the barrel points so that
            // θ = 0.
            barrel.map_or(0.0, |b| f64::from(b) - std::f64::consts::PI)
        } else {
            f64::from(self.rotation.to_radians())
        };
        let (s, c) = (-theta).sin_cos();
        let (x, y) = (f64::from(x), f64::from(y));
        [(x * c - y * s) as f32, (x * s + y * c) as f32]
    }

    /// The thrust vector for magnitude `f` (§4.3).
    pub fn direction(&self, f: f32, barrel: Option<f32>) -> [f32; 2] {
        if !self.has_turret && !self.rotation_affects_thrust {
            return [f, 0.0];
        }
        self.rotate(f, 0.0, barrel)
    }

    /// Propeller offset from the item centre in world px (rotated, ×
    /// scale; §4.5).
    pub fn propeller_offset(&self, barrel: Option<f32>) -> [f32; 2] {
        let p = self.rotate(self.propeller_pos[0], self.propeller_pos[1], barrel);
        [p[0] * self.scale, p[1] * self.scale]
    }

    /// The propeller damage timer (§4.5): true when a hit is due.
    pub fn propeller_tick(&mut self, dt: f32) -> bool {
        if self.disable_propeller_damage {
            return false;
        }
        self.damage_timer += dt;
        if self.damage_timer >= DAMAGE_PERIOD {
            self.damage_timer = DAMAGE_RESTART;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = (1.0f64 / 60.0) as f32;

    fn engine() -> EngineState {
        let el = abyssal_xml::Document::parse(
            r#"<Engine minvoltage="0.5" powerconsumption="2000.0" maxforce="300" propellerpos="-320,0"/>"#,
        )
        .expect("xml");
        EngineState::load(0, &el.root, None, [false; 2], false)
    }

    /// §17.1.
    #[test]
    fn force_at_fifty_percent() {
        let mut e = engine();
        e.target_force = 50.0;
        assert!((e.draw_ratio() * 2000.0 - 707.1068).abs() < 1e-3);
        e.smooth(DT, true);
        assert!((e.force() - 50.0 / 6.0).abs() < 1e-4);
        e.smooth(DT, true);
        assert!((e.force() - 15.277_778).abs() < 1e-4);
        let mut n = 2;
        while e.force() < 49.0 {
            e.smooth(DT, true);
            n += 1;
        }
        assert_eq!(n, 22);
        e.force = 50.0;
        assert!((e.thrust(1.0, 0.5, 1.0, None, false) - 3000.0).abs() < 1e-2);
        assert!((e.thrust(2.0, 0.5, 1.0, None, false) - 4762.2).abs() < 0.5);
        assert!((e.thrust(3.0, 0.5, 1.0, None, false) - 4762.2).abs() < 0.5);
        assert!((e.thrust(0.6, 0.5, 1.0, None, false) - 2134.0).abs() < 0.5);
        assert!((e.thrust(1.0, 0.5, 1.0, Some(50.0), false) - 4682.1).abs() < 0.5);
        assert!((e.thrust(1.0, 0.5, 1.0, Some(0.0), false) - 1500.0).abs() < 1e-2);
        assert!((e.thrust(1.0, 0.5, 1.0, Some(100.0), false) - 6000.0).abs() < 1e-2);
        assert!((e.thrust(1.0, 0.5, 0.5, None, false) - 1875.0).abs() < 1e-2);
        // A flipped sub negates.
        assert!((e.thrust(1.0, 0.5, 1.0, None, true) + 3000.0).abs() < 1e-2);
        // Below min voltage the goal is 0.
        e.smooth(DT, false);
        assert!((e.force() - 50.0 * 5.0 / 6.0).abs() < 1e-3);
    }

    #[test]
    fn set_force_and_backwards_rule() {
        let mut e = engine();
        assert!(!e.receive_force(None, None));
        assert!(e.receive_force(Some(-150.0), None));
        assert_eq!(e.last_received, Some(-100.0));
        e.allow_backwards = false;
        e.receive_force(Some(-50.0), None);
        assert_eq!(e.last_received, Some(0.0));
        e.set_force(-30.0);
        assert_eq!(e.force(), 0.0);
        // The last received target persists.
        e.receive_force(Some(40.0), None);
        e.smooth(DT, true);
        e.target_force = 0.0;
        e.smooth(DT, true);
        assert_eq!(e.target_force, 40.0);
    }

    #[test]
    fn direction_rules() {
        let mut e = engine();
        assert_eq!(e.direction(100.0, None), [100.0, 0.0]);
        e.rotation = 90.0;
        let d = e.direction(100.0, None);
        assert!(d[0].abs() < 1e-4 && (d[1] + 100.0).abs() < 1e-4, "{d:?}");
        e.rotation_affects_thrust = false;
        assert_eq!(e.direction(100.0, None), [100.0, 0.0]);
        // Turret: barrel rotation − π; flipped turret negates x first.
        e.has_turret = true;
        let d = e.direction(100.0, Some(std::f32::consts::PI));
        assert!((d[0] - 100.0).abs() < 1e-3 && d[1].abs() < 1e-3, "{d:?}");
        e.flipped_x = true;
        let d = e.direction(100.0, Some(std::f32::consts::PI));
        assert!((d[0] + 100.0).abs() < 1e-3, "{d:?}");
    }

    #[test]
    fn broken_decay_and_propeller_timer() {
        let mut e = engine();
        e.set_force(50.0);
        e.broken_update();
        assert!((e.force() - 45.0).abs() < 1e-5);
        let hits: Vec<usize> = (1..=60).filter(|_| e.propeller_tick(DT)).collect();
        // First after 0.5 s, then every 0.4 s.
        assert_eq!(hits.len(), 2);
        let mut f = engine();
        let mut ticks = Vec::new();
        for t in 1..=60 {
            if f.propeller_tick(DT) {
                ticks.push(t);
            }
        }
        assert!(ticks[0] == 30 || ticks[0] == 31, "{ticks:?}");
        assert!(
            ticks[1] - ticks[0] == 24 || ticks[1] - ticks[0] == 25,
            "{ticks:?}"
        );
    }

    #[test]
    fn flips_and_legacy() {
        let el = abyssal_xml::Document::parse(r#"<Engine propellerpos="-320,10"/>"#).expect("xml");
        let e = EngineState::load(0, &el.root, None, [true, true], true);
        assert_eq!(e.propeller_pos, [320.0, -10.0]);
        assert!(!e.rotation_affects_thrust);
        assert_eq!(e.max_force(), 500.0);
    }
}
