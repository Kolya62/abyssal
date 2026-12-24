// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What changes over time in the look of a level: the water scroll, the
//! lightning flash, the aberration share, and the ambient light with its
//! depth darkening.
//!
//! Rules: `docs/specs/level-rendering.md` §3 (per-tick update, `WavePos`),
//! §4.1 (ambient), §10 (flash), §11 (aberration, collapse).

use abyssal_content::levels::LevelParams;

/// Seconds a flash lasts are 1 ÷ this.
const FLASH_FADE: f32 = 0.5;
/// How fast the aberration strength decays (per second).
const ABERRATION_FADE: f32 = 10.0;
/// Largest aberration strength.
const MAX_ABERRATION: f32 = 100.0;

/// The noise `M(x, y)` of `perlin-noise.md` §3.2 (the shared noise map).
pub type Noise<'a> = dyn Fn(f32, f32) -> f32 + Sync + 'a;

/// The lightning of a parameter set with a flash interval (§10).
#[derive(Debug, Clone, PartialEq)]
struct Flash {
    interval: [f32; 2],
    color: [u8; 4],
    cooldown: f32,
    timer: f32,
    now: [u8; 4],
}

/// The level's visual state.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelEffects {
    /// `WaterParticleVelocity`.
    base_velocity: [f32; 2],
    /// Current water velocity: eases in from rest.
    velocity: [f32; 2],
    /// `WavePos` (§3.4).
    wave_pos: [f32; 2],
    flash: Option<Flash>,
    aberration: f32,
    /// Strength of the collapse and where it pulls to (§11.2).
    collapse: (f32, [f32; 2]),
    /// Total time (s).
    time: f32,
}

/// `colour × factor`, every channel, truncated and clamped.
fn multiply(c: [u8; 4], factor: f32) -> [u8; 4] {
    c.map(|v| (f32::from(v) * factor).clamp(0.0, 255.0) as u8)
}

impl LevelEffects {
    /// The state at the start of a round on a level of `entry`.
    pub fn new(entry: Option<&LevelParams>) -> Self {
        Self {
            base_velocity: entry.map_or([0.0; 2], |e| e.water_particle_velocity),
            velocity: [0.0; 2],
            wave_pos: [0.0; 2],
            flash: entry.filter(|e| e.flash_interval[1] > 0.0).map(|e| Flash {
                interval: e.flash_interval,
                color: e.flash_color,
                cooldown: 0.0,
                timer: 0.0,
                now: [0; 4],
            }),
            aberration: 0.0,
            collapse: (0.0, [0.0; 2]),
            time: 0.0,
        }
    }

    /// One tick of `dt` (§3.2). `flow` is the summed flow of the visible
    /// currents at the view centre, `random` draws a number between two
    /// bounds. Returns true when a flash starts (its sound plays then).
    pub fn tick(
        &mut self,
        dt: f32,
        flow: [f32; 2],
        random: &mut dyn FnMut(f32, f32) -> f32,
        noise: &Noise<'_>,
    ) -> bool {
        // The steady scroll of the water, before the level's own (§3.1).
        self.wave_pos[1] -= dt;
        self.time += dt;
        self.collapse.0 = (self.collapse.0 - dt).max(0.0);
        self.aberration = (self.aberration - ABERRATION_FADE * dt).max(0.0);
        let mut started = false;
        if let Some(f) = &mut self.flash {
            f.cooldown -= dt;
            if f.cooldown <= 0.0 {
                f.timer = 1.0;
                f.cooldown = random(f.interval[0], f.interval[1]);
                started = true;
            }
            f.now = if f.timer > 0.0 {
                // Matches original behaviour: 1.1 × timer − 0.1 × noise.
                let brightness = 1.1 * f.timer - 0.1 * noise(self.time, 0.66 * self.time);
                f.timer -= FLASH_FADE * dt;
                multiply(f.color, brightness.clamp(0.0, 1.0))
            } else {
                [0; 4]
            };
        }
        for (axis, along) in flow.iter().enumerate() {
            let target = self.base_velocity[axis] + along;
            self.velocity[axis] += (target - self.velocity[axis]) * dt;
            self.wave_pos[axis] -= self.velocity[axis] * dt;
        }
        started
    }

    /// The current water velocity: scrolls the water particle layers.
    pub fn velocity(&self) -> [f32; 2] {
        self.velocity
    }

    /// `WavePos`.
    pub fn wave_pos(&self) -> [f32; 2] {
        self.wave_pos
    }

    /// The flash colour added to the ambient light.
    pub fn flash(&self) -> [u8; 4] {
        self.flash.as_ref().map_or([0; 4], |f| f.now)
    }

    /// The aberration strength, 0–100.
    pub fn aberration(&self) -> f32 {
        self.aberration
    }

    /// Lightning now, whatever the interval says (the end of the last
    /// level, §11.2). Without a flash interval nothing lights up.
    pub fn strike(&mut self) {
        if let Some(f) = &mut self.flash {
            f.timer = 1.0;
        }
    }

    /// Everything outside the player's submarines is pulled to `origin`
    /// (§11.2).
    pub fn set_collapse(&mut self, strength: f32, origin: [f32; 2]) {
        self.collapse = (strength, origin);
    }

    /// The collapse now: strength and origin, `None` when nothing moves.
    pub fn collapse(&self) -> Option<(f32, [f32; 2])> {
        Some(self.collapse).filter(|(s, _)| *s > 0.0)
    }

    /// Total time (s), for the noise.
    pub fn time(&self) -> f32 {
        self.time
    }

    /// Sets the aberration strength (§11.1).
    pub fn set_aberration(&mut self, strength: f32) {
        self.aberration = strength.clamp(0.0, MAX_ABERRATION);
    }
}

/// How bright the ambient light is at camera height `y` of a level of
/// height `level_height` (§4.1 step 1).
pub fn depth_factor(y: f32, level_height: f32) -> f32 {
    (1.1 + (y - level_height) / 100_000.0).clamp(0.1, 1.0)
}

/// The ambient light at a depth factor, plus the flash (§4.1 steps 2–5):
/// the lightness of the colour is scaled in hue/lightness/saturation space,
/// with the original's precision and truncation to bytes.
pub fn ambient(color: [u8; 4], factor: f32, flash: [u8; 4]) -> [u8; 4] {
    let (h, l, s) = to_hls([color[0], color[1], color[2]]);
    let rgb = from_hls(h, l * factor, s);
    [
        rgb[0].saturating_add(flash[0]),
        rgb[1].saturating_add(flash[1]),
        rgb[2].saturating_add(flash[2]),
        255,
    ]
}

/// Hue (degrees), lightness and saturation: channels as single floats,
/// computed in double, stored as single.
fn to_hls(rgb: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = rgb.map(|c| f64::from(f32::from(c) / 255.0));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let diff = max - min;
    let l = (max + min) / 2.0;
    // Matches original behaviour: below this the colour counts as grey.
    if diff.abs() < 0.00001 {
        return (0.0, l as f32, 0.0);
    }
    let s = if l <= 0.5 {
        diff / (max + min)
    } else {
        diff / (2.0 - max - min)
    };
    let distance = |c: f64| (max - c) / diff;
    let sixth = if r == max {
        distance(b) - distance(g)
    } else if g == max {
        2.0 + distance(r) - distance(b)
    } else {
        4.0 + distance(g) - distance(r)
    };
    let degrees = sixth * 60.0;
    let hue = if degrees < 0.0 {
        degrees + 360.0
    } else {
        degrees
    };
    (hue as f32, l as f32, s as f32)
}

/// Back to bytes, truncated.
fn from_hls(h: f32, l: f32, s: f32) -> [u8; 3] {
    let (h, l, s) = (f64::from(h), f64::from(l), f64::from(s));
    let high = if l <= 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let low = 2.0 * l - high;
    let channel = |hue: f64| {
        let hue = if hue > 360.0 {
            hue - 360.0
        } else if hue < 0.0 {
            hue + 360.0
        } else {
            hue
        };
        if hue < 60.0 {
            low + (high - low) * hue / 60.0
        } else if hue < 180.0 {
            high
        } else if hue < 240.0 {
            low + (high - low) * (240.0 - hue) / 60.0
        } else {
            low
        }
    };
    let rgb = if s == 0.0 {
        [l; 3]
    } else {
        [channel(h + 120.0), channel(h), channel(h - 120.0)]
    };
    rgb.map(|v| (v * 255.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::prefabs::sprite::TextureContext;
    use abyssal_xml::Document;

    const DT: f32 = 1.0 / 60.0;

    fn entry(attributes: &str) -> LevelParams {
        let doc = Document::parse(&format!("<A identifier=\"a\" {attributes}/>")).unwrap();
        let ctx = TextureContext {
            folder: "",
            resolve: &|_| None,
        };
        LevelParams::parse(&doc.root, ctx, &mut Vec::new())
    }

    /// The table of `level-rendering.md` §4.1.
    #[test]
    fn ambient_table() {
        let rows: [([u8; 3], [[u8; 3]; 5]); 5] = [
            (
                [4, 6, 8],
                [[4, 6, 8], [3, 4, 6], [2, 3, 4], [1, 1, 2], [0, 0, 0]],
            ),
            (
                [4, 16, 4],
                [[3, 16, 3], [3, 12, 3], [2, 9, 2], [1, 4, 1], [0, 1, 0]],
            ),
            (
                [10, 10, 0],
                [[10, 10, 0], [8, 8, 0], [6, 6, 0], [3, 3, 0], [1, 1, 0]],
            ),
            (
                [32, 8, 0],
                [[32, 8, 0], [25, 6, 0], [19, 4, 0], [9, 2, 0], [3, 0, 0]],
            ),
            (
                [32, 16, 0],
                [[32, 16, 0], [25, 12, 0], [19, 9, 0], [9, 4, 0], [3, 1, 0]],
            ),
        ];
        for ([r, g, b], wanted) in rows {
            for (k, want) in [1.0, 0.8, 0.6, 0.3, 0.1].into_iter().zip(wanted) {
                let got = ambient([r, g, b, 255], k, [0; 4]);
                assert_eq!(got[..3], want, "{:?} × {k}", [r, g, b]);
                assert_eq!(got[3], 255);
            }
        }
    }

    #[test]
    fn depth_darkens_down_to_a_tenth() {
        // `coldcavernsbasic`: H = 60 000.
        for (y, k) in [
            (60_000.0, 1.0),
            (50_000.0, 1.0),
            (30_000.0, 0.8),
            (10_000.0, 0.6),
            (-20_000.0, 0.3),
            (-90_000.0, 0.1),
        ] {
            assert!((depth_factor(y, 60_000.0) - k).abs() < 1e-6, "{y}");
        }
    }

    #[test]
    fn the_flash_is_added_and_saturates() {
        assert_eq!(
            ambient([32, 16, 0, 255], 1.0, [102, 102, 255, 255]),
            [134, 118, 255, 255]
        );
        assert_eq!(
            ambient([200, 200, 200, 255], 1.0, [102, 102, 255, 255]),
            [255, 255, 255, 255]
        );
    }

    #[test]
    fn flash_timeline() {
        let e = entry(r#"flashinterval="10,60" flashcolor="102,102,255,255""#);
        let mut fx = LevelEffects::new(Some(&e));
        let mut draws = Vec::new();
        let mut random = |a: f32, b: f32| {
            draws.push([a, b]);
            4.0
        };
        // The first flash comes with the first tick, at full strength.
        assert!(fx.tick(DT, [0.0; 2], &mut random, &|_, _| 0.0));
        assert_eq!(fx.flash(), [102, 102, 255, 255]);
        let mut starts = Vec::new();
        let mut half = [0; 4];
        let mut after = [1; 4];
        for i in 2..=250 {
            if fx.tick(DT, [0.0; 2], &mut random, &|_, _| 0.5) {
                starts.push(i);
            }
            // Timer 0.5 after one second: 1.1 × 0.5 − 0.05 = 0.5.
            if i == 61 {
                half = fx.flash();
            }
            if i == 130 {
                after = fx.flash();
            }
        }
        assert!((50..=51).contains(&half[0]) && (126..=127).contains(&half[2]));
        assert_eq!(after, [0; 4], "over after two seconds");
        assert_eq!(draws, vec![[10.0, 60.0]; 2]);
        assert!(
            starts.len() == 1 && (240..=242).contains(&starts[0]),
            "the drawn cooldown counts from the flash: {starts:?}"
        );
    }

    #[test]
    fn no_interval_no_flash() {
        let mut fx = LevelEffects::new(Some(&entry(r#"flashcolor="255,255,255""#)));
        let mut never = |_: f32, _: f32| -> f32 { panic!("no draw") };
        for _ in 0..10 {
            assert!(!fx.tick(DT, [0.0; 2], &mut never, &|_, _| 0.0));
        }
        assert_eq!(fx.flash(), [0; 4]);
    }

    #[test]
    fn water_velocity_eases_in_and_scrolls_the_pattern() {
        let mut fx = LevelEffects::new(Some(&entry(r#"waterparticlevelocity="0,10""#)));
        let mut none = |_: f32, _: f32| 0.0;
        fx.tick(0.1, [20.0, 0.0], &mut none, &|_, _| 0.0);
        // A tenth of the way to (0, 10) + (20, 0).
        assert_eq!(fx.velocity(), [2.0, 1.0]);
        let w = fx.wave_pos();
        assert!((w[0] + 0.2).abs() < 1e-6 && (w[1] + 0.2).abs() < 1e-6);
        for _ in 0..200 {
            fx.tick(0.1, [20.0, 0.0], &mut none, &|_, _| 0.0);
        }
        let v = fx.velocity();
        assert!((v[0] - 20.0).abs() < 1e-3 && (v[1] - 10.0).abs() < 1e-3);
    }

    #[test]
    fn aberration_is_clamped_and_decays() {
        let mut fx = LevelEffects::new(None);
        fx.set_aberration(250.0);
        assert_eq!(fx.aberration(), 100.0);
        let mut none = |_: f32, _: f32| 0.0;
        fx.tick(1.0, [0.0; 2], &mut none, &|_, _| 0.0);
        assert_eq!(fx.aberration(), 90.0);
    }
}
