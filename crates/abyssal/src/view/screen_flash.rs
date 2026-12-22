// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The whole screen lights up when something big explodes near the camera.
//!
//! Rules: `docs/specs/attacks-and-explosions.md` §10 (screen colour).

use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_ui::UiDrawList;

/// The colour over the screen, fading out.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScreenFlash {
    color: [u8; 4],
    duration: f32,
    /// Seconds since it began.
    age: f32,
}

impl ScreenFlash {
    /// The explosions of a tick; `camera`: the camera's world position (px).
    /// The latest one counts.
    pub fn take(&mut self, events: &[WeaponEvent], camera: [f32; 2]) {
        for e in events {
            let WeaponEvent::Exploded(x) = e else {
                continue;
            };
            let Some((color, range, duration)) = x.screen else {
                continue;
            };
            // Matches original behaviour: half the distance counts.
            let d = (camera[0] - x.position[0]).hypot(camera[1] - x.position[1]) / 2.0;
            let share = if range > 0.0 {
                ((range - d) / range).max(0.0)
            } else {
                0.0
            };
            if duration > 0.0 {
                *self = Self {
                    color: color.map(|c| (f32::from(c) * share) as u8),
                    duration,
                    age: 0.0,
                };
            }
        }
    }

    /// The colour now, `dt` seconds after the last call.
    pub fn step(&mut self, dt: f32) -> Option<[u8; 4]> {
        if self.age >= self.duration {
            return None;
        }
        let left = 1.0 - self.age / self.duration;
        self.age += dt;
        Some(self.color.map(|c| (f32::from(c) * left) as u8)).filter(|c| c[3] > 0)
    }

    /// Draws the colour over everything drawn so far.
    pub fn draw(&mut self, list: &mut UiDrawList, size: (u32, u32), dt: f32) {
        if let Some(c) = self.step(dt) {
            let color = c.map(|v| f32::from(v) / 255.0);
            list.rect([0.0, 0.0, size.0 as f32, size.1 as f32], color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_sim::sim::weapons::explosion::ExplosionEvent;

    #[test]
    fn a_near_explosion_lights_the_screen() {
        let blast = |x: f32| {
            WeaponEvent::Exploded(ExplosionEvent {
                position: [x, 0.0],
                range: 500.0,
                underwater: false,
                flash: None,
                camera_shake: (0.0, 0.0),
                particles: [false; 6],
                screen: Some(([255, 255, 255, 200], 100.0, 0.5)),
            })
        };
        let mut f = ScreenFlash::default();
        assert_eq!(f.step(0.1), None);
        f.take(&[blast(0.0)], [0.0, 0.0]);
        assert_eq!(f.step(0.25), Some([255, 255, 255, 200]));
        assert_eq!(f.step(0.25), Some([127, 127, 127, 100]));
        assert_eq!(f.step(0.1), None);
        // Half the distance counts: 100 px away is half as bright.
        f.take(&[blast(100.0)], [0.0, 0.0]);
        assert_eq!(f.step(0.1), Some([127, 127, 127, 100]));
        f.take(&[blast(500.0)], [0.0, 0.0]);
        assert_eq!(f.step(0.1), None);
    }
}
