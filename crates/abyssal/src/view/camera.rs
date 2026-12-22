// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The gameplay camera: one camera with a free mode (no follow target) and
//! a follow mode (the controlled character or the item a controller
//! focuses), the computed zoom, the offset amount, shake and the spin
//! spring, updated once per fixed tick and interpolated per frame.
//!
//! Rules: `docs/specs/camera.md` (§1 state, §3 per-tick update, §4 the
//! character inputs, §11 shake and spin sources, §12 interpolation);
//! transforms and zoom limits: `docs/specs/world-rendering.md` §2.1–§2.2.

use abyssal_render::world::Camera;

/// Default lower zoom limit (not scaled by the resolution, §1).
pub const MIN_ZOOM: f32 = 0.1;
/// Default upper zoom limit.
pub const MAX_ZOOM: f32 = 2.0;
/// `DefaultZoom` with mouse look on (§1).
pub const DEFAULT_ZOOM_MOUSE_LOOK: f32 = 1.3;
/// `DefaultZoom` with mouse look off.
pub const DEFAULT_ZOOM: f32 = 1.0;
/// Zoom and move smoothness (`Kz`, `Km`, §1).
const SMOOTHNESS: f32 = 8.0;
/// Spin spring damping and stiffness per tick (§3.3).
const SPIN_DAMPING: f32 = 0.05;
const SPIN_STIFFNESS: f32 = 0.2;
/// Offset length at which the follow zoom reaches `MinZoom` (§3.2 step 6).
const FULL_ZOOM_OUT_OFFSET: f32 = 1000.0;

/// Global zoom scale for a screen: |(UI width, H)| / |(1920, 1080)|, where
/// ultrawide screens (aspect > 2.3) use H × 16/9 as the width
/// (`world-rendering.md` §2.2).
pub fn global_zoom_scale(size: (u32, u32)) -> f32 {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let ui_width = if h > 0.0 && w / h > 2.3 {
        h * 16.0 / 9.0
    } else {
        w
    };
    (ui_width * ui_width + h * h).sqrt() / (1920.0_f32 * 1920.0 + 1080.0 * 1080.0).sqrt()
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn length(v: [f32; 2]) -> f32 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

/// Input of one camera update (§3), sampled by the client before it.
#[derive(Debug, Clone, Copy)]
pub struct CameraInput {
    /// Free mode: direction from the movement bindings (summed, −1..1 per
    /// axis, Y up; diagonals not normalised).
    pub direction: [f32; 2],
    /// Left Shift held (× 2 speed).
    pub fast: bool,
    /// Left Control held (× 0.5 speed, slow zoom easing).
    pub slow: bool,
    /// The F key is held: the free zoom does not keep the cursor point.
    pub keep_position: bool,
    /// A text field has keyboard focus (no free-camera keys).
    pub text_focus: bool,
    /// Wheel notches since the previous update (one notch = delta 120);
    /// read only in free mode.
    pub wheel: f32,
    /// Mouse position in screen pixels.
    pub cursor: [f32; 2],
    /// `allowMove` (§3).
    pub allow_move: bool,
    /// `allowZoom`: the cursor is not over UI or an inventory (§3).
    pub allow_zoom: bool,
    /// `allowInput`.
    pub allow_input: bool,
    /// The cursor is over any UI element (§3.2 step 3).
    pub cursor_over_ui: bool,
    /// The health window, the command interface or a conversation is open:
    /// no cursor offset (§3.2 step 4).
    pub no_offset: bool,
    /// `freeze` requested by the UI this tick (§3.5).
    pub freeze: bool,
    /// Mouse look setting (`enablemouselook`).
    pub mouse_look: bool,
    /// Free mode follow-sub: velocity of the closest submarine in display
    /// units per second (§3.1 step 2); `None` when not following.
    pub follow_velocity: Option<[f32; 2]>,
    /// Abyssal debug pan (developer mode only): mouse movement with the
    /// middle button held, screen pixels (the sub editor's rule, §3.6).
    pub pan: [f32; 2],
}

impl Default for CameraInput {
    fn default() -> Self {
        Self {
            direction: [0.0; 2],
            fast: false,
            slow: false,
            keep_position: false,
            text_focus: false,
            wheel: 0.0,
            cursor: [0.0; 2],
            allow_move: true,
            allow_zoom: true,
            allow_input: true,
            cursor_over_ui: false,
            no_offset: false,
            freeze: false,
            mouse_look: true,
            follow_velocity: None,
            pan: [0.0; 2],
        }
    }
}

/// The game screen camera (§1).
#[derive(Debug, Clone)]
pub struct GameCamera {
    /// The transform of the last drawn frame (interpolated); screen ↔ world
    /// conversions between frames use it (§12.1).
    pub camera: Camera,
    /// `P`: the view centre after the last tick.
    pub position: [f32; 2],
    /// `z`.
    pub zoom: f32,
    prev_position: [f32; 2],
    prev_zoom: f32,
    /// `z_target`: the free-camera zoom target.
    pub target_zoom: f32,
    velocity: [f32; 2],
    /// `T`: the follow target; (0, 0) means free mode (§2).
    pub target: [f32; 2],
    /// `A`: how far the cursor may push the view (§4.2).
    pub offset_amount: f32,
    prev_offset: [f32; 2],
    /// `s`: shake strength.
    pub shake: f32,
    shake_offset: [f32; 2],
    shake_time: f32,
    /// `r`: rotation of the spin spring (radians).
    pub rotation: f32,
    /// `ω`: its angular velocity.
    pub angular_velocity: f32,
    spin_ready: bool,
    /// Movement lock timer (free-camera keys ignored while > 0).
    pub lock: f32,
    /// `MinZoom`.
    pub min_zoom: f32,
    /// `MaxZoom`.
    pub max_zoom: f32,
    /// Console override of `DefaultZoom` (clamped 0.5..2).
    pub default_zoom_override: Option<f32>,
    /// Free-camera speed factor (`setfreecamspeed`).
    pub free_speed: f32,
    /// `togglescreenshake`: shake disabled.
    pub shake_disabled: bool,
    /// Debug draw lowers the zoom floor (§1).
    pub debug_draw: bool,
    /// Pressure zoom timer `τ` (§4.1).
    pressure_timer: f32,
    size: (u32, u32),
    scale: f32,
}

impl GameCamera {
    /// A camera at `position` with zoom `1 × g` for the screen (§1, §12.3).
    pub fn new(position: [f32; 2], size: (u32, u32)) -> Self {
        let scale = global_zoom_scale(size);
        let zoom = scale.clamp(MIN_ZOOM, MAX_ZOOM);
        Self {
            camera: Camera {
                position,
                zoom,
                rotation: 0.0,
            },
            position,
            zoom,
            prev_position: position,
            prev_zoom: zoom,
            target_zoom: zoom,
            velocity: [0.0; 2],
            target: [0.0; 2],
            offset_amount: 0.0,
            prev_offset: [0.0; 2],
            shake: 0.0,
            shake_offset: [0.0; 2],
            shake_time: 0.0,
            rotation: 0.0,
            angular_velocity: 0.0,
            spin_ready: false,
            lock: 0.0,
            min_zoom: MIN_ZOOM,
            max_zoom: MAX_ZOOM,
            default_zoom_override: None,
            free_speed: 1.0,
            shake_disabled: false,
            debug_draw: false,
            pressure_timer: 0.0,
            size,
            scale,
        }
    }

    /// Sets position and zoom at once, without interpolation (scripted
    /// starts, `--camera`).
    pub fn place(&mut self, position: [f32; 2], zoom: f32) {
        self.position = position;
        self.prev_position = position;
        self.set_zoom(zoom);
        self.prev_zoom = self.zoom;
        self.target_zoom = self.zoom;
        self.camera = Camera {
            position,
            zoom: self.zoom,
            rotation: self.rotation,
        };
    }

    /// A camera transition holds the view this tick (§10.1 step 3): the
    /// shake comes on top, and the frames between are interpolated.
    pub fn hold(&mut self, position: [f32; 2], zoom: f32) {
        self.target = [0.0; 2];
        self.position = [0, 1].map(|i| position[i] + self.shake_offset[i]);
        self.set_zoom(zoom);
        self.target_zoom = self.zoom;
    }

    /// `DefaultZoom` (§1).
    pub fn default_zoom(&self, mouse_look: bool) -> f32 {
        match self.default_zoom_override {
            Some(z) => z.clamp(0.5, 2.0),
            None if mouse_look => DEFAULT_ZOOM_MOUSE_LOOK,
            None => DEFAULT_ZOOM,
        }
    }

    /// True in follow mode (`T ≠ (0, 0)`, §2; a target exactly at the
    /// origin counts as free, as in the original).
    pub fn following(&self) -> bool {
        self.target != [0.0; 2]
    }

    /// The zoom setter (§1): clamped to the limits (floor 0.01 with debug
    /// draw).
    pub fn set_zoom(&mut self, zoom: f32) {
        let floor = if self.debug_draw { 0.01 } else { self.min_zoom };
        if zoom.is_finite() {
            self.zoom = zoom.clamp(floor, self.max_zoom);
        }
    }

    /// Screen size change (§12.3): `z`, `z_target` and `z_prev` scale by
    /// `g_new / g_old`.
    pub fn resize(&mut self, size: (u32, u32)) {
        if size == self.size || size.0 == 0 || size.1 == 0 {
            return;
        }
        let scale = global_zoom_scale(size);
        let ratio = scale / self.scale.max(f32::EPSILON);
        self.size = size;
        self.scale = scale;
        self.set_zoom(self.zoom * ratio);
        self.target_zoom *= ratio;
        self.prev_zoom *= ratio;
    }

    /// The transform of a frame drawn `alpha` of the way into the next
    /// tick (§12.1); it becomes the transform for cursor conversions.
    pub fn frame(&mut self, alpha: f32) -> Camera {
        let a = alpha.clamp(0.0, 1.0);
        self.camera = Camera {
            position: [
                lerp(self.prev_position[0], self.position[0], a),
                lerp(self.prev_position[1], self.position[1], a),
            ],
            zoom: lerp(self.prev_zoom, self.zoom, a),
            // Not interpolated (§3.3).
            rotation: self.rotation,
        };
        self.camera
    }

    /// One fixed update of `dt` seconds (§3).
    pub fn update(&mut self, input: &CameraInput, dt: f32) {
        // 1.
        self.prev_position = self.position;
        self.prev_zoom = self.zoom;
        self.lock -= dt;
        let mut freeze = input.freeze;
        // 2.
        let mut moved = [0.0; 2];
        if !self.following() {
            moved = self.update_free(input, dt, freeze);
        } else if input.allow_move {
            moved = self.update_follow(input, &mut freeze);
        }
        // 3.
        self.update_spin(dt);
        // 4.
        self.update_shake(dt);
        // 5.
        self.position[0] += moved[0] + self.shake_offset[0];
        self.position[1] += moved[1] + self.shake_offset[1];
    }

    /// §3.1: keyboard movement and wheel zoom about the cursor.
    fn update_free(&mut self, input: &CameraInput, dt: f32, freeze: bool) -> [f32; 2] {
        let mut moved = [0.0; 2];
        if input.allow_move && !freeze {
            let mut speed = 20.0 / self.zoom;
            let mut direction = [0.0; 2];
            if !input.text_focus && input.allow_input && self.lock <= 0.0 {
                if input.fast && !input.slow {
                    speed *= 2.0;
                } else if input.slow && !input.fast {
                    speed *= 0.5;
                }
                direction = input.direction;
            }
            let t = dt * 10.0;
            for (axis, m) in moved.iter_mut().enumerate() {
                self.velocity[axis] = lerp(self.velocity[axis], direction[axis], t);
                *m = self.velocity[axis] * speed * dt * self.free_speed * 60.0;
            }
            if let Some(v) = input.follow_velocity {
                moved[0] += v[0] * dt;
                moved[1] += v[1] * dt;
            }
            // Abyssal debug pan (developer mode).
            moved[0] -= input.pan[0] * dt * 60.0 / self.zoom;
            moved[1] += input.pan[1] * dt * 60.0 / self.zoom;
        }
        if input.allow_zoom {
            let cursor = self.camera.screen_to_world(input.cursor, self.size);
            let anchor = [
                (cursor[0] - self.position[0]) * self.zoom,
                (cursor[1] - self.position[1]) * self.zoom,
            ];
            let floor = if self.debug_draw {
                self.min_zoom * 0.1
            } else {
                self.min_zoom
            };
            self.target_zoom = (self.target_zoom + input.wheel * 120.0 / 1000.0 * self.zoom)
                .clamp(floor, self.max_zoom);
            let zoom = if input.slow {
                self.zoom + (self.target_zoom - self.zoom) / (SMOOTHNESS * 10.0)
            } else {
                lerp(self.zoom, self.target_zoom, dt * 10.0)
            };
            self.set_zoom(zoom);
            if !input.keep_position {
                self.position = [
                    cursor[0] - anchor[0] / self.zoom,
                    cursor[1] - anchor[1] / self.zoom,
                ];
            }
        }
        moved
    }

    /// §3.2: follow the target plus the cursor offset; the computed zoom.
    fn update_follow(&mut self, input: &CameraInput, freeze: &mut bool) -> [f32; 2] {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        // 1.
        let mut o = [
            (input.cursor[0] - w / 2.0) / (0.4 * w),
            -(input.cursor[1] - h / 2.0) / (0.3 * h),
        ];
        let len = length(o);
        if len > 1.0 {
            o = [o[0] / len, o[1] / len];
        }
        let raw = length(o);
        // 2.
        o = [o[0] * self.offset_amount, o[1] * self.offset_amount];
        // 3.
        if input.cursor_over_ui && self.offset_amount > 0.0 {
            *freeze = true;
        }
        // 4.
        if input.no_offset {
            o = [0.0; 2];
            *freeze = false;
        }
        // 5.
        if *freeze {
            if o[0] * o[0] + o[1] * o[1] > 0.001 {
                o = self.prev_offset;
            }
        } else {
            self.prev_offset = o;
        }
        // 6.
        if input.allow_zoom {
            let target = follow_zoom(
                length(o),
                raw,
                self.default_zoom(input.mouse_look),
                self.min_zoom,
                self.scale,
                input.mouse_look,
            );
            self.set_zoom(self.zoom + (target - self.zoom) / SMOOTHNESS);
        }
        // 7.
        self.target_zoom = self.zoom;
        // 8.
        [
            (self.target[0] + o[0] - self.position[0]) / SMOOTHNESS,
            (self.target[1] + o[1] - self.position[1]) / SMOOTHNESS,
        ]
    }

    /// §3.3: the spin spring (per tick, not scaled by `dt` except `r`).
    fn update_spin(&mut self, dt: f32) {
        let (damping, stiffness) = if self.spin_ready {
            (SPIN_DAMPING, SPIN_STIFFNESS)
        } else {
            (0.0, 0.0)
        };
        self.rotation += self.angular_velocity * dt;
        self.angular_velocity *= 1.0 - damping;
        self.angular_velocity -= self.rotation * stiffness;
        self.spin_ready = true;
    }

    /// §3.4: Perlin-noise shake; the displacement is added to `P`.
    fn update_shake(&mut self, dt: f32) {
        if self.shake < 0.01 || self.shake_disabled {
            self.shake_offset = [0.0; 2];
            self.shake_time = 0.0;
            return;
        }
        self.shake_time += dt * 5.0;
        let t = f64::from(self.shake_time);
        let n = |z: f64| abyssal_core::perlin::noise01(t, t, z) as f32 - 0.5;
        self.shake_offset = [n(0.0) * self.shake * 2.0, n(0.5) * self.shake * 2.0];
        self.shake = lerp(self.shake, 0.0, dt * 2.0);
    }

    /// `min(|o_prev| / 1000, 1)`: the inventory's freeze test (§3.5).
    pub fn last_offset_zoom_out(&self) -> f32 {
        (length(self.prev_offset) / FULL_ZOOM_OUT_OFFSET).min(1.0)
    }

    /// An explosion seen by this camera (§11): an **assignment** scaled by
    /// the distance, `d = |P − centre| / 2`. A non-positive range means no
    /// shake (user decision 2 of the spec).
    pub fn explosion_shake(&mut self, shake: f32, range: f32, centre: [f32; 2]) {
        if range <= 0.0 || !shake.is_finite() {
            return;
        }
        let d = length([self.position[0] - centre[0], self.position[1] - centre[1]]) / 2.0;
        self.shake = shake * ((range - d) / range).max(0.0);
    }

    /// The `max` writers of §11 (impacts, triggers, water flow, …).
    pub fn shake_at_least(&mut self, shake: f32) {
        if shake.is_finite() {
            self.shake = self.shake.max(shake);
        }
    }

    /// The controlled character's body hits something (§11): `s ←
    /// min(max(impact, s), 3)`, which also calms a stronger shake.
    pub fn body_impact(&mut self, impact: f32) {
        // Matches original behaviour: the limit of a body's own impacts.
        const BODY_SHAKE: f32 = 3.0;
        if impact.is_finite() {
            self.shake = self.shake.max(impact).min(BODY_SHAKE);
        }
    }

    /// An effect sets the shake (§11).
    pub fn set_shake(&mut self, shake: f32) {
        if shake.is_finite() {
            self.shake = shake;
        }
    }

    /// A blow that only the player feels (§11, psychosis): sets the shake
    /// and the spin.
    pub fn imagined_blow(&mut self, shake: f32, spin: f32) {
        self.set_shake(shake);
        self.angular_velocity = spin;
    }

    /// A submarine impact on the controlled character's sub (§11):
    /// `s ← max(impact × 10, s)`, `ω ← spin` when given.
    pub fn submarine_impact(&mut self, impact: f32, spin: Option<f32>) {
        self.shake_at_least(impact * 10.0);
        if let Some(w) = spin.filter(|w| w.is_finite()) {
            self.angular_velocity = w;
        }
    }

    /// Clears the follow target: the camera becomes free (§2).
    pub fn release(&mut self) {
        self.target = [0.0; 2];
    }

    /// §4.1 pressure zoom, run during local control before the camera
    /// update. `lethal` is `Some(p)` when the character is unprotected
    /// and outside (100) or in a hull with lethal pressure > 0; `random`
    /// is one draw of U(0.9, 1.1).
    pub fn pressure_zoom(&mut self, lethal: Option<f32>, random: f32, mouse_look: bool, dt: f32) {
        let Some(p) = lethal else {
            self.pressure_timer = 0.0;
            return;
        };
        self.pressure_timer += dt;
        if self.pressure_timer > 1.0 {
            let strength = (p / 100.0).clamp(0.0, 1.0);
            let wanted = self.default_zoom(mouse_look) + p.max(10.0) / 150.0 * random;
            self.set_zoom(lerp(self.zoom, wanted, strength));
        }
    }

    /// The implosion zoom (§4.1): `z ← 5`, clamped by the setter.
    pub fn implode(&mut self) {
        self.set_zoom(5.0);
    }
}

/// The steady-state follow zoom `z*` (§3.2 step 6): `offset` is `|o|` in
/// px, `cursor` the normalised cursor length `λ`.
pub fn follow_zoom(
    offset: f32,
    cursor: f32,
    default_zoom: f32,
    min_zoom: f32,
    scale: f32,
    mouse_look: bool,
) -> f32 {
    let q = (offset / FULL_ZOOM_OUT_OFFSET).min(1.0);
    let scaled = lerp(default_zoom, min_zoom, q) * scale;
    let k = if mouse_look { cursor.sqrt() } else { 0.3 };
    scaled * (1.0 + lerp(0.3 * (1.0 - scale.min(1.0)), 0.0, k))
}

/// What decides the offset amount `A` of a tick (§4.2).
#[derive(Debug, Clone, Copy, Default)]
pub struct OffsetInputs {
    /// Humanoid character (base 250).
    pub humanoid: bool,
    /// Ragdoll mass (non-humanoid base: clamped to 250..1500).
    pub mass: f32,
    /// The pause menu is open.
    pub paused: bool,
    /// Case 2: the view target is a `focusonselected` item; its
    /// `offsetonselected` × multipliers.
    pub focus: Option<f32>,
    /// Case 3: the largest `cameraaimoffset` (> 0) of an aimable held item
    /// while `Aim` is held.
    pub aim: Option<f32>,
    /// Case 4: a selected item's interface frame is drawn (no character
    /// view target, not incapacitated).
    pub interface_open: bool,
    /// `enablemouselook`.
    pub mouse_look: bool,
    /// The view target is the character itself.
    pub view_is_self: bool,
    /// Incapacitated (stunned, unconscious, dead).
    pub incapacitated: bool,
    /// The cursor is over UI.
    pub cursor_over_ui: bool,
    /// The cursor is farther than 1 m from the first limb: the visibility
    /// ray's hit fraction (1 when nothing that counts is hit).
    pub visibility: Option<f32>,
    /// `dt > 0`.
    pub ticking: bool,
}

/// The offset amount of one tick (§4.2): the base is written first, then
/// the first matching case, then one `lerp(A, a, 0.05)` step from that
/// base.
pub fn offset_amount(i: &OffsetInputs) -> f32 {
    let base = if i.humanoid {
        250.0
    } else {
        i.mass.clamp(250.0, 1500.0)
    };
    let (amount, wanted) = if i.paused {
        (0.0, 0.0)
    } else if let Some(f) = i.focus {
        (f, f)
    } else if let Some(a) = i.aim.filter(|a| *a > 0.0) {
        (a, a)
    } else if i.interface_open || !i.mouse_look {
        (0.0, 0.0)
    } else if i.view_is_self {
        if (i.paused || i.incapacitated) && i.ticking {
            (0.0, 0.0)
        } else if i.cursor_over_ui {
            (base, base)
        } else if let Some(f) = i.visibility {
            (base, (500.0 * f).max(250.0))
        } else {
            (base, 0.0)
        }
    } else {
        (base, 0.0)
    };
    lerp(amount, wanted, 0.05)
}

/// The follow target shifted so the character sits at `screen` (pixels)
/// instead of the screen centre (§5: health window at 60 %/40 % of the
/// width, conversation at 40 % of the height).
pub fn shifted_target(target: [f32; 2], screen: [f32; 2], zoom: f32, size: (u32, u32)) -> [f32; 2] {
    let centre = [(size.0 / 2) as f32, (size.1 / 2) as f32];
    let shift = [screen[0] - centre[0], -(screen[1] - centre[1])];
    let z = zoom.max(f32::EPSILON);
    [target[0] - shift[0] / z, target[1] - shift[1] / z]
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;
    const HD: (u32, u32) = (1920, 1080);

    fn close(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn a_body_shakes_the_view_a_little() {
        let mut cam = GameCamera::new([0.0, 0.0], HD);
        cam.body_impact(2.0);
        assert_eq!(cam.shake, 2.0);
        cam.shake_at_least(20.0);
        cam.body_impact(0.0);
        assert_eq!(cam.shake, 3.0, "it calms a stronger shake");
        cam.set_shake(5.0);
        cam.set_shake(f32::NAN);
        assert_eq!(cam.shake, 5.0);
        cam.imagined_blow(10.0, -0.5);
        assert_eq!((cam.shake, cam.angular_velocity), (10.0, -0.5));
    }

    #[test]
    fn zoom_scale_for_resolutions() {
        assert!(close(global_zoom_scale(HD), 1.0, 1e-6));
        assert!(close(global_zoom_scale((3840, 2160)), 2.0, 1e-6));
        assert!(close(global_zoom_scale((1280, 720)), 2.0 / 3.0, 1e-6));
        // Ultrawide uses the 16:9 width.
        assert!(close(global_zoom_scale((2560, 1080)), 1.0, 1e-6));
    }

    #[test]
    fn free_wheel_step_keeps_the_cursor_point() {
        let mut cam = GameCamera::new([0.0, 0.0], HD);
        let cursor = [1500.0, 300.0];
        let anchor = cam.camera.screen_to_world(cursor, HD);
        let input = CameraInput {
            wheel: 1.0,
            cursor,
            ..CameraInput::default()
        };
        cam.update(&input, DT);
        // One notch: +12 % of the current zoom on the target.
        assert!(close(cam.target_zoom, 1.12, 1e-5));
        assert!(close(cam.zoom, 1.0 + 0.12 * DT * 10.0, 1e-5));
        let now = cam.frame(1.0).screen_to_world(cursor, HD);
        assert!(close(now[0], anchor[0], 1e-2) && close(now[1], anchor[1], 1e-2));
    }

    #[test]
    fn free_f_key_suppresses_the_anchor_and_ctrl_eases_slowly() {
        let mut cam = GameCamera::new([0.0, 0.0], HD);
        let input = CameraInput {
            wheel: 1.0,
            cursor: [1500.0, 300.0],
            keep_position: true,
            slow: true,
            ..CameraInput::default()
        };
        cam.update(&input, DT);
        assert_eq!(cam.position, [0.0, 0.0]);
        assert!(close(cam.zoom, 1.0 + 0.12 / 80.0, 1e-6));
    }

    #[test]
    fn free_speed_with_shift_ctrl_and_lock() {
        let step = |fast: bool, slow: bool, lock: f32| {
            let mut cam = GameCamera::new([0.0, 0.0], HD);
            cam.lock = lock;
            let input = CameraInput {
                direction: [1.0, 1.0],
                fast,
                slow,
                allow_zoom: false,
                ..CameraInput::default()
            };
            cam.update(&input, DT);
            cam.position
        };
        // v = lerp(0, 1, 1/6); m = v × 20 × dt × 60 = 3.333 (diagonal not
        // normalised).
        let base = step(false, false, 0.0);
        assert!(close(base[0], 20.0 / 6.0, 1e-4) && close(base[1], 20.0 / 6.0, 1e-4));
        assert!(close(step(true, false, 0.0)[0], 2.0 * base[0], 1e-4));
        assert!(close(step(false, true, 0.0)[0], 0.5 * base[0], 1e-4));
        assert!(close(step(true, true, 0.0)[0], base[0], 1e-4));
        // A movement lock ignores the keys.
        assert_eq!(step(false, false, 2.0), [0.0, 0.0]);
    }

    fn following(cursor: [f32; 2], amount: f32, mouse_look: bool, size: (u32, u32)) -> GameCamera {
        let mut cam = GameCamera::new([0.0, 0.0], size);
        cam.place([100.0, 100.0], DEFAULT_ZOOM_MOUSE_LOOK);
        cam.target = [100.0, 100.0];
        cam.offset_amount = amount;
        let input = CameraInput {
            cursor,
            mouse_look,
            ..CameraInput::default()
        };
        cam.update(&input, DT);
        cam
    }

    #[test]
    fn example_a_cursor_at_the_right_edge() {
        let cam = following([1920.0, 540.0], 262.5, true, HD);
        assert!(
            close(cam.zoom, 1.3 + (0.985 - 1.3) / 8.0, 1e-5),
            "{}",
            cam.zoom
        );
        assert!(close(cam.position[0] - 100.0, 262.5 / 8.0, 1e-3));
        assert!(close(cam.position[1], 100.0, 1e-4));
        assert!(close(
            follow_zoom(262.5, 1.0, 1.3, MIN_ZOOM, 1.0, true),
            0.985,
            1e-5
        ));
    }

    #[test]
    fn example_b_mouse_look_off_at_720p() {
        let g = global_zoom_scale((1280, 720));
        let z = follow_zoom(0.0, 0.3, DEFAULT_ZOOM, MIN_ZOOM, g, false);
        assert!(close(z, 0.7133, 1e-4), "{z}");
        // Mouse look on, cursor at the centre, and at the edge (§6 table).
        assert!(close(
            follow_zoom(0.0, 0.0, 1.3, MIN_ZOOM, g, true),
            0.953,
            1e-3
        ));
        assert!(close(
            follow_zoom(250.0, 1.0, 1.3, MIN_ZOOM, g, true),
            0.6667,
            1e-3
        ));
    }

    #[test]
    fn examples_c_d_periscope_and_scope() {
        assert!(close(
            follow_zoom(800.0, 1.0, 1.3, MIN_ZOOM, 1.0, true),
            0.34,
            1e-5
        ));
        assert!(close(
            follow_zoom(800.0, 1.0, 1.0, MIN_ZOOM, 1.0, false),
            0.28,
            1e-5
        ));
        assert!(close(
            follow_zoom(500.0, 1.0, 1.3, MIN_ZOOM, 1.0, true),
            0.7,
            1e-5
        ));
        // 4K: 2.6 is clamped to MaxZoom by the setter.
        let mut cam = GameCamera::new([0.0, 0.0], (3840, 2160));
        cam.target = [1.0, 1.0];
        for _ in 0..200 {
            cam.update(
                &CameraInput {
                    cursor: [1920.0, 1080.0],
                    ..CameraInput::default()
                },
                DT,
            );
        }
        assert!(close(cam.zoom, 2.0, 1e-6));
    }

    #[test]
    fn follow_ignores_the_wheel_and_hands_the_zoom_to_free_mode() {
        let mut cam = following([960.0, 540.0], 250.0, true, HD);
        let before = cam.zoom;
        cam.update(
            &CameraInput {
                cursor: [960.0, 540.0],
                wheel: 5.0,
                allow_zoom: false,
                ..CameraInput::default()
            },
            DT,
        );
        assert_eq!(cam.zoom, before);
        assert_eq!(cam.target_zoom, cam.zoom);
        // Releasing keeps the zoom.
        cam.release();
        assert!(!cam.following());
        cam.update(
            &CameraInput {
                cursor: [960.0, 540.0],
                ..CameraInput::default()
            },
            DT,
        );
        assert!(close(cam.zoom, before, 1e-5));
    }

    #[test]
    fn follow_with_allow_move_false_moves_nothing() {
        let mut cam = GameCamera::new([0.0, 0.0], HD);
        cam.place([0.0, 0.0], 1.0);
        cam.target = [500.0, 0.0];
        cam.update(
            &CameraInput {
                allow_move: false,
                cursor: [960.0, 540.0],
                ..CameraInput::default()
            },
            DT,
        );
        assert_eq!(cam.position, [0.0, 0.0]);
        assert_eq!(cam.zoom, 1.0);
    }

    #[test]
    fn origin_target_counts_as_free() {
        let mut cam = GameCamera::new([0.0, 0.0], HD);
        cam.target = [0.0, 0.0];
        assert!(!cam.following());
        cam.target = [0.0, 1.0];
        assert!(cam.following());
    }

    #[test]
    fn offset_normalisation_and_freeze() {
        // Cursor at the corner: (1.25, 1.667) → unit length.
        let cam = following([1920.0, 0.0], 250.0, true, HD);
        let moved = [
            (cam.position[0] - 100.0) * 8.0,
            (cam.position[1] - 100.0) * 8.0,
        ];
        assert!(close(length(moved), 250.0, 1e-2), "{moved:?}");
        // Freeze keeps the previous offset.
        let mut cam = following([1920.0, 540.0], 250.0, true, HD);
        let input = CameraInput {
            cursor: [0.0, 540.0],
            freeze: true,
            ..CameraInput::default()
        };
        let p = cam.position;
        cam.update(&input, DT);
        // Still pulled to the right offset.
        assert!(cam.position[0] > p[0]);
        // No offset while the health window is open.
        let mut cam = following([1920.0, 540.0], 250.0, true, HD);
        cam.position = [100.0, 100.0];
        cam.update(
            &CameraInput {
                cursor: [1920.0, 540.0],
                no_offset: true,
                ..CameraInput::default()
            },
            DT,
        );
        assert!(close(cam.position[0], 100.0, 1e-4));
    }

    #[test]
    fn offset_amount_cases() {
        let human = OffsetInputs {
            humanoid: true,
            mouse_look: true,
            view_is_self: true,
            ticking: true,
            ..OffsetInputs::default()
        };
        assert!(close(offset_amount(&human), 237.5, 1e-4));
        let clear = OffsetInputs {
            visibility: Some(1.0),
            ..human
        };
        assert!(close(offset_amount(&clear), 262.5, 1e-4));
        let half = OffsetInputs {
            visibility: Some(0.5),
            ..human
        };
        assert!(close(offset_amount(&half), 250.0, 1e-4));
        let blocked = OffsetInputs {
            visibility: Some(0.8),
            ..human
        };
        assert!(close(offset_amount(&blocked), 257.5, 1e-4));
        let ui = OffsetInputs {
            cursor_over_ui: true,
            ..human
        };
        assert!(close(offset_amount(&ui), 250.0, 1e-4));
        let scope = OffsetInputs {
            aim: Some(500.0),
            ..clear
        };
        assert_eq!(offset_amount(&scope), 500.0);
        for zero in [
            OffsetInputs {
                interface_open: true,
                ..clear
            },
            OffsetInputs {
                mouse_look: false,
                ..clear
            },
            OffsetInputs {
                paused: true,
                ..clear
            },
            OffsetInputs {
                incapacitated: true,
                ..clear
            },
        ] {
            assert_eq!(offset_amount(&zero), 0.0);
        }
        // A turret pans even with mouse look off; it precedes the aim case.
        let turret = OffsetInputs {
            focus: Some(800.0),
            aim: Some(500.0),
            mouse_look: false,
            ..human
        };
        assert_eq!(offset_amount(&turret), 800.0);
        // Non-humanoid base from mass.
        let heavy = OffsetInputs {
            humanoid: false,
            mass: 5000.0,
            cursor_over_ui: true,
            ..human
        };
        assert_eq!(offset_amount(&heavy), 1500.0);
    }

    #[test]
    fn example_f_pressure_zoom() {
        let mut cam = GameCamera::new([0.0, 0.0], HD);
        cam.place([0.0, 0.0], 1.3);
        cam.target = [0.0, 1.0];
        let input = CameraInput {
            cursor: [960.0, 540.0],
            ..CameraInput::default()
        };
        // Up to 1 s (inclusive) nothing happens.
        cam.pressure_zoom(Some(100.0), 1.0, true, 0.5);
        cam.pressure_zoom(Some(100.0), 1.0, true, 0.5);
        assert!(close(cam.zoom, 1.3, 1e-6));
        cam.pressure_zoom(Some(100.0), 0.9, true, DT);
        // 1.3 + 0.667 × 0.9 = 1.9.
        assert!(close(cam.zoom, 1.9, 1e-4), "{}", cam.zoom);
        cam.update(&input, DT);
        assert!(close(cam.zoom, 1.9 + (1.3 - 1.9) / 8.0, 1e-4));
        // Lethal pressure 30 settles near 1.436.
        let mut cam = GameCamera::new([0.0, 0.0], HD);
        cam.place([0.0, 0.0], 1.3);
        cam.target = [0.0, 1.0];
        for _ in 0..600 {
            cam.pressure_zoom(Some(30.0), 1.0, true, DT);
            cam.update(&input, DT);
        }
        assert!(close(cam.zoom, 1.436, 2e-3), "{}", cam.zoom);
        // Protected: the timer resets.
        cam.pressure_zoom(None, 1.0, true, DT);
        cam.pressure_zoom(Some(30.0), 1.0, true, DT);
        let z = cam.zoom;
        cam.pressure_zoom(Some(30.0), 1.0, true, DT);
        assert_eq!(cam.zoom, z);
        // Implosion: 5 clamped to MaxZoom.
        cam.implode();
        assert_eq!(cam.zoom, MAX_ZOOM);
    }

    #[test]
    fn example_g_explosion_shake_decay() {
        let mut cam = GameCamera::new([0.0, 0.0], HD);
        cam.explosion_shake(50.0, 1000.0, [400.0, 0.0]);
        assert!(close(cam.shake, 40.0, 1e-4));
        let input = CameraInput {
            allow_zoom: false,
            ..CameraInput::default()
        };
        let mut ticks = 0;
        while cam.shake >= 0.01 {
            cam.update(&input, DT);
            ticks += 1;
            assert!(ticks < 1000);
        }
        assert_eq!(ticks, 245);
        // Free mode keeps the accumulated drift.
        assert!(cam.position != [0.0, 0.0]);
        // The next update produces no displacement.
        let p = cam.position;
        cam.update(&input, DT);
        assert_eq!(cam.position, p);
    }

    #[test]
    fn shake_writers_and_guards() {
        let mut cam = GameCamera::new([0.0, 0.0], HD);
        cam.shake = 30.0;
        // Assignment: a weaker explosion lowers the shake.
        cam.explosion_shake(10.0, 1000.0, [0.0, 0.0]);
        assert_eq!(cam.shake, 10.0);
        // Non-positive range: no shake (and no NaN).
        cam.explosion_shake(10.0, 0.0, [0.0, 0.0]);
        assert_eq!(cam.shake, 10.0);
        cam.shake_at_least(5.0);
        assert_eq!(cam.shake, 10.0);
        cam.submarine_impact(2.0, Some(0.2));
        assert_eq!(cam.shake, 20.0);
        assert_eq!(cam.angular_velocity, 0.2);
        // Disabled: no displacement, no decay.
        cam.shake_disabled = true;
        let p = cam.position;
        cam.update(
            &CameraInput {
                allow_zoom: false,
                ..CameraInput::default()
            },
            DT,
        );
        assert_eq!(cam.position, p);
        assert_eq!(cam.shake, 20.0);
    }

    #[test]
    fn shake_noise_matches_the_reference_noise() {
        let mut cam = GameCamera::new([0.0, 0.0], HD);
        cam.shake = 1.0;
        cam.update(
            &CameraInput {
                allow_zoom: false,
                ..CameraInput::default()
            },
            DT,
        );
        let t = f64::from(DT * 5.0);
        let x = (abyssal_core::perlin::noise01(t, t, 0.0) as f32 - 0.5) * 2.0;
        let y = (abyssal_core::perlin::noise01(t, t, 0.5) as f32 - 0.5) * 2.0;
        assert!(close(cam.shake_offset[0], x, 1e-6) && close(cam.shake_offset[1], y, 1e-6));
    }

    #[test]
    fn spin_spring_peaks() {
        let peak = |w: f32| {
            let mut cam = GameCamera::new([0.0, 0.0], HD);
            // The first update uses zero damping and stiffness.
            cam.update(&CameraInput::default(), DT);
            cam.angular_velocity = w;
            let mut best = (0.0f32, 0);
            for tick in 1..200 {
                cam.update(
                    &CameraInput {
                        allow_zoom: false,
                        ..CameraInput::default()
                    },
                    DT,
                );
                if cam.rotation > best.0 {
                    best = (cam.rotation, tick);
                }
            }
            best
        };
        let (r, _) = peak(0.2);
        assert!(close(r, 0.034, 3e-3), "{r}");
        let (r, _) = peak(1.0);
        assert!(close(r, 0.17, 1.5e-2), "{r}");
    }

    #[test]
    fn interpolation_and_resize() {
        let mut cam = GameCamera::new([0.0, 0.0], HD);
        cam.place([0.0, 0.0], 1.0);
        cam.target = [800.0, 1.0];
        cam.update(
            &CameraInput {
                cursor: [960.0, 540.0],
                allow_zoom: false,
                ..CameraInput::default()
            },
            DT,
        );
        let half = cam.frame(0.5);
        assert!(close(half.position[0], 50.0, 1e-3));
        // 1080p → 720p scales the zoom by 2/3.
        cam.resize((1280, 720));
        assert!(close(cam.zoom, 2.0 / 3.0, 1e-5));
        assert!(close(cam.target_zoom, 2.0 / 3.0, 1e-5));
    }

    #[test]
    fn health_window_shift() {
        // Character at 60 % of the width: the target moves left of it.
        let t = shifted_target([0.0, 0.0], [1152.0, 540.0], 1.0, HD);
        assert!(close(t[0], -192.0, 1e-4) && close(t[1], 0.0, 1e-4));
    }
}
