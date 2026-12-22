// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The moving parts of a turret drawn with its item: rail, barrel (with
//! recoil) and charge sprites, turned to the simulated barrel rotation.
//!
//! Rules: `docs/specs/turrets.md` §3.1 (angle convention), §3.2 (barrel
//! pivot), §3.3 (fixed firing rotation), §13 (rendering hooks).

use std::f32::consts::FRAC_PI_2;

use abyssal_content::prefabs::{ChargeMotion, SpriteDef, TurretDef};
use abyssal_sim::Rect;

use super::draw::{Part, Tex, rotate_ccw, simple, unit};

/// The client-side recoil attributes of a turret (§2.1 client-only
/// attributes; instance values win over the prefab's).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Recoil {
    /// `Reload` (s).
    pub reload: f32,
    /// `RecoilDistance` (px).
    pub distance: f32,
    /// `RecoilTime` (s).
    pub time: f32,
    /// `RetractionDelay` (s).
    pub delay: f32,
    /// `RetractionDurationMultiplier`.
    pub duration_multiplier: f32,
}

impl Recoil {
    /// The prefab's values.
    pub fn of(def: &TurretDef) -> Self {
        Self {
            reload: def.reload,
            distance: def.recoil_distance,
            time: def.recoil_time,
            delay: def.retraction_delay,
            duration_multiplier: def.retraction_duration_multiplier,
        }
    }

    /// The recoil timer set on a launch: the retraction time
    /// max(`Reload` × multiplier, `RecoilTime`) (§13; the user's attack
    /// speed bonus is 0 without talents).
    pub fn retraction_time(&self) -> f32 {
        (self.reload * self.duration_multiplier).max(self.time)
    }

    /// The barrel's recoil offset (px before the item scale) with `timer`
    /// seconds left (§13): moving back during the first `RecoilTime`,
    /// held for the retraction delay, then returning linearly.
    pub fn offset(&self, timer: f32) -> f32 {
        if timer <= 0.0 || self.distance == 0.0 {
            return 0.0;
        }
        let d = self.retraction_time() - self.time;
        if timer >= d {
            if self.time <= 0.0 {
                return self.distance;
            }
            self.distance * (1.0 - (timer - d) / self.time)
        } else if timer <= d - self.delay {
            let span = d - self.delay;
            if span <= 0.0 {
                0.0
            } else {
                self.distance * timer / span
            }
        } else {
            self.distance
        }
    }
}

/// A turret's moving state this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TurretPose {
    /// Barrel rotation (rad, clockwise convention §3.1).
    pub rotation: f32,
    /// Recoil offset (px before the item scale).
    pub recoil: f32,
    /// Charge ratio 0–1.
    pub charge: f32,
    /// Turn of the spinning barrels (degrees).
    pub spin: f32,
    /// Rotation limits (rad).
    pub limits: [f32; 2],
}

/// The spinning barrels' turn after `dt` seconds (§13): three turns per
/// second at full charge.
pub fn spin_step(spin: f32, charge: f32, dt: f32) -> f32 {
    (spin + 360.0 * charge * dt * 3.0) % 360.0
}

/// How one of the spinning barrels is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spinning {
    /// Distance from the pivot across the barrel (px before the item
    /// scale), to subtract.
    pub shift: f32,
    /// Grey level (0–1) the sprite colour is drawn to by 80 %.
    pub shade: f32,
    /// Depth added: the back half lies behind.
    pub depth: f32,
}

/// Barrel `i` of `n` on its circle turned by `spin` degrees (§13).
pub fn spinning(i: usize, n: usize, spin: f32, distance: f32) -> Spinning {
    let at = (360.0 * i as f32 / n.max(1) as f32 + spin) % 360.0;
    let t = (at - 180.0).abs() / 180.0;
    let lit = ((at + 90.0) % 360.0 - 180.0).abs() / 180.0;
    Spinning {
        shift: t * t * (3.0 - 2.0 * t) * distance,
        // Matches original behaviour: from black to mid grey (128).
        shade: lit * 128.0 / 255.0,
        depth: if at > 180.0 { 0.0 } else { 0.001 },
    }
}

/// The unit direction of a turret angle (§3.1: (cos θ, −sin θ), Y up).
pub fn direction(theta: f32) -> [f32; 2] {
    [theta.cos(), -theta.sin()]
}

/// The barrel pivot in the drawn world (§3.2 without an offset): `BarrelPos`
/// × scale from the rect's top-left (Y down), rotated about the rect centre
/// by the item rotation (`rotation`, radians, clockwise). `origin` is the
/// submarine position the rect is relative to.
pub fn pivot(
    rect: Rect,
    origin: [f32; 2],
    scale: f32,
    rotation: f32,
    barrel_pos: [f32; 2],
) -> [f32; 2] {
    let tl = [origin[0] + rect.x as f32, origin[1] + rect.y as f32];
    let c = rect.center();
    let centre = [origin[0] + c[0], origin[1] + c[1]];
    let raw = [
        tl[0] + barrel_pos[0] * scale - centre[0],
        tl[1] - barrel_pos[1] * scale - centre[1],
    ];
    let rel = rotate_ccw(raw, -rotation);
    [centre[0] + rel[0], centre[1] + rel[1]]
}

/// The rotation shots fly along (§3.3): the item rotation − π/2 with a
/// fixed firing position, else the barrel rotation.
pub fn firing_rotation(def: &TurretDef, barrel: f32, item_rotation: f32) -> f32 {
    if def.fixed_firing {
        item_rotation - FRAC_PI_2
    } else {
        barrel
    }
}

/// Where and how one turret is drawn.
#[derive(Debug, Clone, Copy)]
pub struct TurretDraw {
    /// Barrel pivot (drawn world).
    pub pivot: [f32; 2],
    /// Item scale.
    pub scale: f32,
    /// Item rotation (rad, clockwise).
    pub item_rotation: f32,
    /// The item's tie-broken depth.
    pub depth: f32,
    /// Depth of the item's main sprite (part depths are relative to it).
    pub main_depth: f32,
    /// Sprite colour.
    pub color: [u8; 4],
    /// Condition ≤ 0.
    pub broken: bool,
}

/// The rail, barrel and charge sprites of a turret (§13).
pub fn parts(
    def: &TurretDef,
    at: &TurretDraw,
    pose: &TurretPose,
    source: &dyn Fn(&SpriteDef) -> Option<[f32; 4]>,
    out: &mut Vec<Part>,
) {
    let fire = firing_rotation(def, pose.rotation, at.item_rotation);
    let dir = direction(fire);
    let recoil = [
        -dir[0] * pose.recoil * at.scale,
        -dir[1] * pose.recoil * at.scale,
    ];
    let pick = |normal: &Option<SpriteDef>, broken: &Option<SpriteDef>| -> Option<SpriteDef> {
        if at.broken {
            broken.clone().or_else(|| normal.clone())
        } else {
            normal.clone()
        }
    };
    let mut push = |sprite: &SpriteDef, motion: Option<ChargeMotion>, shift: [f32; 2]| {
        let (Some(src), Some(path)) = (source(sprite), sprite.texture.clone()) else {
            return;
        };
        let (rotation, offset) = charge_placement(pose.rotation, motion, pose.charge, at.scale);
        out.push(simple(
            Tex::File(path),
            src,
            sprite.origin,
            [
                at.pivot[0] + shift[0] - offset[0],
                at.pivot[1] + shift[1] - offset[1],
            ],
            [at.scale; 2],
            rotation,
            [false; 2],
            unit(at.color),
            at.depth + (sprite.depth - at.main_depth),
        ));
    };
    // The rail turns with the barrel but does not recoil.
    if let Some(rail) = pick(&def.rail, &def.rail_broken) {
        push(&rail, def.rail_charge, [0.0; 2]);
    }
    if !(at.broken && def.hide_barrel_when_broken)
        && let Some(barrel) = pick(&def.barrel, &def.barrel_broken)
    {
        push(&barrel, def.barrel_charge, recoil);
    }
    for (sprite, motion) in &def.charge_sprites {
        push(sprite, Some(*motion), [0.0; 2]);
    }
    if at.broken && def.hide_barrel_when_broken {
        return;
    }
    // The spinning barrels circle around the barrel's axis.
    let rotation = pose.rotation + FRAC_PI_2;
    let base = unit(at.color);
    let n = def.spinning_barrels.len();
    for (i, sprite) in def.spinning_barrels.iter().enumerate() {
        let (Some(src), Some(path)) = (source(sprite), sprite.texture.clone()) else {
            continue;
        };
        let s = spinning(i, n, pose.spin, def.spinning_barrel_distance);
        let across = rotate_ccw([s.shift * at.scale, 0.0], -rotation);
        let mix = |c: f32| c + (s.shade - c) * 0.8;
        out.push(simple(
            Tex::File(path),
            src,
            sprite.origin,
            [at.pivot[0] - across[0], at.pivot[1] - across[1]],
            [at.scale; 2],
            rotation,
            [false; 2],
            [
                mix(base[0]),
                mix(base[1]),
                mix(base[2]),
                base[3] + (1.0 - base[3]) * 0.8,
            ],
            at.depth + (sprite.depth - at.main_depth) + s.depth,
        ));
    }
}

/// A part's draw rotation (clockwise on screen) and charge offset (drawn
/// world, to subtract from the position): rotation = barrel + π/2, turned
/// by the charge rotation × charge ratio; offset = charge offset × ratio ×
/// scale (sprite axes, Y down) turned by that rotation (§13).
pub fn charge_placement(
    barrel: f32,
    motion: Option<ChargeMotion>,
    ratio: f32,
    scale: f32,
) -> (f32, [f32; 2]) {
    let base = barrel + FRAC_PI_2;
    let Some(m) = motion else {
        return (base, [0.0; 2]);
    };
    let ratio = ratio.clamp(0.0, 1.0);
    let rotation = base + m.rotation.to_radians() * ratio;
    let local = [m.offset[0] * ratio * scale, m.offset[1] * ratio * scale];
    // Clockwise on screen in Y-down axes, then to Y up.
    let (s, c) = rotation.sin_cos();
    let turned = [local[0] * c - local[1] * s, local[0] * s + local[1] * c];
    (rotation, [turned[0], -turned[1]])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
    }

    #[test]
    fn recoil_moves_back_holds_and_returns() {
        // Coilgun: reload 0.25, recoil 50 px in 0.1 s, no delay.
        let r = Recoil {
            reload: 0.25,
            distance: 50.0,
            time: 0.1,
            delay: 0.0,
            duration_multiplier: 1.0,
        };
        assert!((r.retraction_time() - 0.25).abs() < 1e-6);
        // Just fired: not moved yet; after the recoil time: full distance.
        assert!(r.offset(0.25).abs() < 1e-4);
        assert!((r.offset(0.20) - 25.0).abs() < 1e-3);
        assert!((r.offset(0.15) - 50.0).abs() < 1e-3);
        // Returning over the remaining 0.15 s.
        assert!((r.offset(0.075) - 25.0).abs() < 1e-3);
        assert_eq!(r.offset(0.0), 0.0);
        // A retraction delay holds the full distance.
        let held = Recoil { delay: 0.05, ..r };
        assert!((held.offset(0.12) - 50.0).abs() < 1e-3);
        assert!((held.offset(0.05) - 25.0).abs() < 1e-3);
        // A short reload: the retraction time is the recoil time.
        let fast = Recoil { reload: 0.05, ..r };
        assert!((fast.retraction_time() - 0.1).abs() < 1e-6);
    }

    #[test]
    fn pivot_follows_barrel_pos_scale_and_rotation() {
        // Coilgun: rect 124 × 124 at (1167, 471), scale 0.5, BarrelPos
        // (126, 82) → (63, 41) from the top-left.
        let rect = Rect {
            x: 1167,
            y: 471,
            w: 124,
            h: 124,
        };
        let p = pivot(rect, [0.0; 2], 0.5, 0.0, [126.0, 82.0]);
        assert!(close(p, [1230.0, 430.0]), "{p:?}");
        // Rotated by 90° clockwise about the centre (1229, 409): the
        // offset (1, 21 up) becomes (21 right, −1).
        let p = pivot(rect, [0.0; 2], 0.5, FRAC_PI_2, [126.0, 82.0]);
        assert!(close(p, [1250.0, 408.0]), "{p:?}");
    }

    #[test]
    fn spinning_barrels_circle_with_the_charge() {
        // Full charge: three turns a second; no charge: at rest.
        assert!((spin_step(0.0, 1.0, 1.0 / 60.0) - 18.0).abs() < 1e-3);
        assert!((spin_step(350.0, 1.0, 1.0 / 60.0) - 8.0).abs() < 1e-3);
        assert_eq!(spin_step(40.0, 0.0, 1.0 / 60.0), 40.0);
        // Five barrels, chaingun distance 45: the first at the far side,
        // half lit; opposite it nothing is shifted.
        let a = spinning(0, 5, 0.0, 45.0);
        assert!((a.shift - 45.0).abs() < 1e-3 && a.depth == 0.001);
        assert!((a.shade - 0.5 * 128.0 / 255.0).abs() < 1e-3);
        assert!(spinning(0, 5, 180.0, 45.0).shift.abs() < 1e-3);
        // At 90° it is darkest and drawn behind, at 270° lightest in front.
        let (dark, light) = (spinning(0, 5, 90.0, 45.0), spinning(0, 5, 270.0, 45.0));
        assert!(dark.shade < 1e-3 && dark.depth == 0.001);
        assert!((light.shade - 128.0 / 255.0).abs() < 1e-3 && light.depth == 0.0);
        assert!((dark.shift - 22.5).abs() < 1e-3);
        // The five are spread evenly.
        let all: Vec<f32> = (0..5).map(|i| spinning(i, 5, 0.0, 45.0).shift).collect();
        assert!((all[1] - all[4]).abs() < 1e-3 && (all[2] - all[3]).abs() < 1e-3);
    }

    #[test]
    fn directions_are_clockwise() {
        assert!(close(direction(0.0), [1.0, 0.0]));
        assert!(close(direction(FRAC_PI_2), [0.0, -1.0]));
        assert!(close(direction(3.0 * FRAC_PI_2), [0.0, 1.0]));
    }

    #[test]
    fn charge_sprites_open_with_the_charge() {
        // Barrel pointing up (270°): sprites stand upright (rotation 2π ≡ 0).
        let up = 3.0 * FRAC_PI_2;
        let m = ChargeMotion {
            offset: [25.0, 15.0],
            rotation: 0.0,
        };
        let (rot, off) = charge_placement(up, Some(m), 0.0, 0.5);
        assert!((rot - 2.0 * std::f32::consts::PI).abs() < 1e-5);
        assert!(close(off, [0.0, 0.0]));
        // Full charge: 12.5 px right and 7.5 px down in sprite axes,
        // subtracted from the position (moves left and up).
        let (_, off) = charge_placement(up, Some(m), 1.0, 0.5);
        assert!(close(off, [12.5, -7.5]), "{off:?}");
        // No motion: just the barrel rotation + π/2.
        let (rot, off) = charge_placement(0.3, None, 1.0, 1.0);
        assert!((rot - (0.3 + FRAC_PI_2)).abs() < 1e-6 && off == [0.0; 2]);
    }
}
