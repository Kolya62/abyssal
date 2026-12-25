// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Connects the submarine view's [`GameCamera`] to the simulation once per
//! tick: the follow target (the controlled character or the item its
//! controller focuses), the offset amount and pressure zoom of local
//! control, explosion shake and submarine impact shake and spin, then the
//! camera update itself.
//!
//! Rules: `docs/specs/camera.md` §2, §4, §5, §8, §9.1, §11.

use abyssal_core::collections::HashSet;

use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::{EntityId, EntityKind, Simulation, World};

use super::camera::{CameraInput, GameCamera, OffsetInputs, offset_amount, shifted_target};

/// What the view's UI and input say about this tick.
#[derive(Debug, Clone, Copy, Default)]
pub struct CameraUi {
    /// Mouse position (screen px).
    pub cursor: [f32; 2],
    /// The cursor is over a UI element or an inventory.
    pub cursor_over_ui: bool,
    /// An inventory slot is selected and nothing is dragged to the world
    /// (the inventory's freeze, §3.5, before the offset test).
    pub slot_selected: bool,
    /// The cursor is inside an open sub-inventory frame (freeze, §3.5).
    pub in_sub_inventory: bool,
    /// The health window is open (no offset; character at 60 % of the
    /// width, §5).
    pub health_window: bool,
    /// The command interface is open (no offset).
    pub command_open: bool,
    /// A conversation is open (no offset; character at 40 % of the height,
    /// §5).
    pub talking: bool,
    /// A selected item's interface frame is drawn (§4.2 case 4).
    pub interface_open: bool,
    /// A text field has the keyboard.
    pub text_focus: bool,
    /// Free mode keys and wheel (§3.1).
    pub direction: [f32; 2],
    /// Left Shift.
    pub fast: bool,
    /// Left Control.
    pub slow: bool,
    /// F held.
    pub keep_position: bool,
    /// Wheel notches.
    pub wheel: f32,
    /// Developer pan (screen px).
    pub pan: [f32; 2],
}

/// Display units in a unit of the physics.
const DISPLAY_PER_SIM: f32 = 100.0;

/// Per-view state of the camera connection.
#[derive(Debug)]
pub struct CameraLink {
    rng: fastrand::Rng,
    last_pressure_timer: f32,
    /// Structures that cast no shadow: the visibility ray ignores them
    /// (§4.2 case 6).
    no_shadow: HashSet<EntityId>,
    /// Border size of each submarine in solver units (spin, §11).
    borders: Vec<[f32; 2]>,
    /// `enablemouselook`.
    pub mouse_look: bool,
    /// The free camera goes with the submarine that is closest to it (§3.1).
    pub follow_sub: bool,
}

impl CameraLink {
    /// The link for a loaded world.
    pub fn new(world: &World, mouse_look: bool) -> Self {
        let no_shadow = world
            .submarines
            .iter()
            .flat_map(|s| &s.entities)
            .filter(|e| matches!(&e.kind, EntityKind::Structure(s) if !s.cast_shadow))
            .map(|e| e.id)
            .collect();
        let borders = world
            .submarines
            .iter()
            .map(|s| {
                abyssal_sim::physics::hull_bounds(s)
                    .map_or([0.0; 2], |r| [r.w as f32 * 0.01, r.h as f32 * 0.01])
            })
            .collect();
        Self {
            rng: fastrand::Rng::new(),
            last_pressure_timer: 0.0,
            no_shadow,
            borders,
            mouse_look,
            follow_sub: true,
        }
    }

    /// How the free camera is carried along, in the drawn frame: that is the main submarine's, so
    /// what stays with the main submarine has no velocity.
    fn carried(&self, sim: &Simulation, centre: [f32; 2]) -> [f32; 2] {
        let physics = sim.physics();
        let velocity = |sub: usize| {
            let v = physics.submarine_velocity(sub);
            [v.x * DISPLAY_PER_SIM, v.y * DISPLAY_PER_SIM]
        };
        let closest = { self.follow_sub.then(|| sim.closest_submarine(centre)) }.flatten();
        let [x, y] = closest.map_or([0.0; 2], velocity);
        let frame = velocity(0);
        [x - frame[0], y - frame[1]]
    }

    /// One camera tick (`game-loop.md` step 11), after the simulation tick
    /// whose events are `weapon_events`. Positions are drawn in the frame
    /// shifted by `drift` from the simulation's world.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        camera: &mut GameCamera,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        ui: &CameraUi,
        weapon_events: &[WeaponEvent],
        drift: [f32; 2],
        size: (u32, u32),
        dt: f32,
    ) {
        let draw = |p: [f32; 2]| [p[0] - drift[0], p[1] - drift[1]];
        // Explosions: every machine computes the shake (§11).
        for e in weapon_events {
            if let WeaponEvent::Exploded(ev) = e {
                camera.explosion_shake(ev.camera_shake.0, ev.camera_shake.1, draw(ev.position));
            }
        }
        // Submarine impacts on the controlled character's sub (§11).
        for hit in sim.take_camera_impacts() {
            if Some(hit.character) != controlled {
                continue;
            }
            let borders = self.borders.get(hit.sub).filter(|_| hit.tilts);
            let spin = borders.and_then(|&[w, h]| {
                (w > 0.0 && h > 0.0).then(|| {
                    let d = [
                        hit.point[0] - hit.body_center[0],
                        hit.point[1] - hit.body_center[1],
                    ];
                    (0.1 * (d[0] / (w / 2.0) * hit.impulse[1] - d[1] / (h / 2.0) * hit.impulse[0]))
                        .clamp(-1.0, 1.0)
                })
            });
            camera.submarine_impact(hit.impact, spin);
        }
        // Level side bounds push and crush-depth wall damage on the
        // controlled character's sub (§11).
        let own_sub = controlled
            .and_then(|id| sim.character(id))
            .and_then(|(_, rd)| rd.sub);
        for (sub, shake) in sim.take_level_camera_shakes() {
            if Some(sub) == own_sub {
                camera.shake_at_least(shake);
            }
        }
        // What the controlled character's own body goes through: effects,
        // impacts, the pull of flowing water (§11).
        if let Some(id) = controlled {
            if let Some(shake) = sim.take_effect_shake(id) {
                camera.set_shake(shake);
            }
            let jolt = sim.jolt(id);
            if let Some(impact) = jolt.impact {
                camera.body_impact(impact);
            }
            camera.shake_at_least(jolt.flow);
        }
        // Vents and currents (`level-objects.md` §5.3 step 7).
        camera.shake_at_least(sim.level_object_shake());
        let mut input = CameraInput {
            direction: ui.direction,
            fast: ui.fast,
            slow: ui.slow,
            keep_position: ui.keep_position,
            text_focus: ui.text_focus,
            wheel: ui.wheel,
            cursor: ui.cursor,
            allow_zoom: !ui.cursor_over_ui,
            cursor_over_ui: ui.cursor_over_ui,
            no_offset: ui.health_window || ui.command_open || ui.talking,
            mouse_look: self.mouse_look,
            pan: ui.pan,
            ..CameraInput::default()
        };
        let inputs = controlled.and_then(|id| sim.camera_inputs(id).map(|i| (id, i)));
        match inputs {
            Some((id, c)) => {
                // Local control runs only for a living character (§9.1).
                if c.alive {
                    let cursor = camera.camera.screen_to_world(ui.cursor, size);
                    let cursor = [cursor[0] + drift[0], cursor[1] + drift[1]];
                    let far = ((cursor[0] - c.first_limb[0]).powi(2)
                        + (cursor[1] - c.first_limb[1]).powi(2))
                    .sqrt()
                        > 100.0;
                    let visibility = far.then(|| match sim.camera_ray(id, cursor) {
                        Some((_, Some(owner))) if self.no_shadow.contains(&owner) => 1.0,
                        Some((fraction, _)) => fraction,
                        None => 1.0,
                    });
                    camera.offset_amount = offset_amount(&OffsetInputs {
                        humanoid: c.humanoid,
                        mass: c.mass,
                        paused: false,
                        focus: c.focus.map(|(_, offset)| offset),
                        aim: (c.aim_offset > 0.0).then_some(c.aim_offset),
                        interface_open: ui.interface_open && c.focus.is_none() && !c.incapacitated,
                        mouse_look: self.mouse_look,
                        view_is_self: c.focus.is_none(),
                        incapacitated: c.incapacitated,
                        cursor_over_ui: ui.cursor_over_ui,
                        visibility,
                        ticking: dt > 0.0,
                    });
                    let random = self.rng.f32() * 0.2 + 0.9;
                    camera.pressure_zoom(c.pressure, random, self.mouse_look, dt);
                }
                // Implosion zoom (§4.1).
                if c.pressure_timer >= 100.0 && self.last_pressure_timer < 100.0 {
                    camera.implode();
                }
                self.last_pressure_timer = c.pressure_timer;
                // The follow target (§5): the focused item (turrets: the
                // barrel), else the character, shifted while the health
                // window is open (aligned left: the character at 60 %).
                let target = match c.focus {
                    Some((at, _)) => draw(at),
                    None if ui.health_window => shifted_target(
                        draw(c.position),
                        [size.0 as f32 * 0.6, size.1 as f32 / 2.0],
                        camera.zoom,
                        size,
                    ),
                    None if ui.talking => shifted_target(
                        draw(c.position),
                        [size.0 as f32 / 2.0, size.1 as f32 * 0.4],
                        camera.zoom,
                        size,
                    ),
                    None => draw(c.position),
                };
                camera.target = target;
            }
            // No controlled character: the free camera (§2, §9.3).
            None => {
                camera.release();
                let centre = [camera.position[0] + drift[0], camera.position[1] + drift[1]];
                input.follow_velocity = Some(self.carried(sim, centre));
            }
        }
        // Inventory freeze (§3.5).
        input.freeze =
            ui.in_sub_inventory || (ui.slot_selected && camera.last_offset_zoom_out() <= 0.25);
        camera.update(&input, dt);
    }

    /// Where the listener is (`world-audio.md` §3.1), in simulation space:
    /// the controlled character's view target (a focused item) or the
    /// character, else the view centre.
    pub fn listener(
        sim: &Simulation,
        controlled: Option<EntityId>,
        camera: &GameCamera,
        drift: [f32; 2],
    ) -> [f32; 2] {
        controlled.and_then(|id| sim.camera_inputs(id)).map_or(
            [camera.position[0] + drift[0], camera.position[1] + drift[1]],
            |c| c.focus.map_or(c.position, |(at, _)| at),
        )
    }
}
