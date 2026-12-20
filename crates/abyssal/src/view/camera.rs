// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The free camera: keyboard movement, wheel zoom about the cursor and
//! middle-mouse panning. Rules: `docs/specs/world-rendering.md` §2.

use abyssal_render::world::Camera;

/// Zoom limits (not scaled by the resolution, §2.2).
pub const MIN_ZOOM: f32 = 0.1;
/// Zoom limits.
pub const MAX_ZOOM: f32 = 2.0;

/// Global zoom scale for a screen: |(UI width, H)| / |(1920, 1080)|, where
/// ultrawide screens (aspect > 2.3) use H × 16/9 as the width (§2.2).
pub fn global_zoom_scale(size: (u32, u32)) -> f32 {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let ui_width = if h > 0.0 && w / h > 2.3 {
        h * 16.0 / 9.0
    } else {
        w
    };
    (ui_width * ui_width + h * h).sqrt() / (1920.0_f32 * 1920.0 + 1080.0 * 1080.0).sqrt()
}

/// Input for one fixed update.
#[derive(Debug, Clone, Copy, Default)]
pub struct CameraInput {
    /// Movement direction (−1..1 per axis, Y up).
    pub direction: [f32; 2],
    /// Left Shift held (×2 speed).
    pub fast: bool,
    /// Left Control held (×0.5 speed).
    pub slow: bool,
    /// Wheel movement in notches since the last update.
    pub wheel: f32,
    /// Cursor position in screen pixels.
    pub cursor: [f32; 2],
    /// Mouse movement while the middle button is held (pixels).
    pub pan: [f32; 2],
}

/// The free camera state.
#[derive(Debug, Clone, Copy)]
pub struct FreeCamera {
    /// Current camera.
    pub camera: Camera,
    /// Zoom the wheel aims for.
    pub target_zoom: f32,
    velocity: [f32; 2],
}

impl FreeCamera {
    /// A camera at `position` with the default zoom for the screen.
    pub fn new(position: [f32; 2], size: (u32, u32)) -> Self {
        let zoom = global_zoom_scale(size).clamp(MIN_ZOOM, MAX_ZOOM);
        Self {
            camera: Camera { position, zoom },
            target_zoom: zoom,
            velocity: [0.0; 2],
        }
    }

    /// One fixed update of `dt` seconds (60 Hz in the original).
    pub fn update(&mut self, input: &CameraInput, dt: f32, size: (u32, u32)) {
        let z = self.camera.zoom;
        let mut speed = 20.0 / z;
        if input.fast {
            speed *= 2.0;
        }
        if input.slow {
            speed *= 0.5;
        }
        let t = (dt * 10.0).min(1.0);
        for axis in 0..2 {
            self.velocity[axis] += (input.direction[axis] - self.velocity[axis]) * t;
            self.camera.position[axis] += self.velocity[axis] * speed * dt * 60.0;
        }
        // Middle-mouse pan (sub editor rule, §2.3 step 5).
        self.camera.position[0] -= input.pan[0] * (dt * 60.0) / z;
        self.camera.position[1] += input.pan[1] * (dt * 60.0) / z;
        // One notch (120) adds 12 % of the current zoom to the target.
        if input.wheel != 0.0 {
            self.target_zoom =
                (self.target_zoom + input.wheel * 120.0 / 1000.0 * z).clamp(MIN_ZOOM, MAX_ZOOM);
        }
        let before = self.camera.screen_to_world(input.cursor, size);
        let zoom = if input.slow {
            z + (self.target_zoom - z) / 80.0
        } else {
            z + (self.target_zoom - z) * t
        };
        self.camera.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        // Keep the world point under the cursor where it was.
        let after = self.camera.screen_to_world(input.cursor, size);
        self.camera.position[0] += before[0] - after[0];
        self.camera.position[1] += before[1] - after[1];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_scale_for_resolutions() {
        assert!((global_zoom_scale((1920, 1080)) - 1.0).abs() < 1e-6);
        assert!((global_zoom_scale((3840, 2160)) - 2.0).abs() < 1e-6);
        assert!((global_zoom_scale((1280, 720)) - 2.0 / 3.0).abs() < 1e-6);
        // Ultrawide uses the 16:9 width.
        assert!((global_zoom_scale((2560, 1080)) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn wheel_zoom_keeps_the_cursor_point() {
        let size = (1920, 1080);
        let mut cam = FreeCamera::new([0.0, 0.0], size);
        let cursor = [1500.0, 300.0];
        let anchor = cam.camera.screen_to_world(cursor, size);
        let input = CameraInput {
            wheel: 1.0,
            cursor,
            ..CameraInput::default()
        };
        cam.update(&input, 1.0 / 60.0, size);
        assert!(cam.target_zoom > 1.1);
        let now = cam.camera.screen_to_world(cursor, size);
        assert!((now[0] - anchor[0]).abs() < 1e-3 && (now[1] - anchor[1]).abs() < 1e-3);
    }

    #[test]
    fn movement_eases_in() {
        let size = (1920, 1080);
        let mut cam = FreeCamera::new([0.0, 0.0], size);
        let input = CameraInput {
            direction: [1.0, 0.0],
            ..CameraInput::default()
        };
        cam.update(&input, 1.0 / 60.0, size);
        let first = cam.camera.position[0];
        cam.update(&input, 1.0 / 60.0, size);
        assert!(first > 0.0 && cam.camera.position[0] - first > first);
    }
}
