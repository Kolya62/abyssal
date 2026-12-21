// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The pure rules of ropes: the `<Rope>` data, the capped force helper as
//! ropes use it, the angle snap, and the source and target pull formulas.
//!
//! Rules: `docs/specs/ropes.md` §2, §5.3, §5.7–§5.9, §12, §13.

use abyssal_xml::Element;
use abyssal_xml::values;

// Matches original behaviour: ropes.md §13 constants.
/// The collision ray runs when its timer exceeds this (s).
pub const RAY_INTERVAL: f32 = 0.2;
/// The angle check needs a rope longer than this, squared (px²).
pub const ANGLE_MIN_SQUARED: f32 = 2500.0;
/// Below this length the force direction is not normalised (px).
pub const NORMALISE_MIN: f32 = 0.001;
/// Forces at or below this magnitude count as zero.
pub const FORCE_EPSILON: f32 = 0.001;
/// Source force factor on land.
pub const LAND_FACTOR: f32 = 0.1;
/// Counter-force multiplier and cap (§5.7 a).
pub const COUNTER: (f32, f32) = (5.0, 250.0);
/// Same-direction multiplier (§5.7 a).
pub const SAME_DIRECTION: f32 = 25.0;
/// Catch-up distances (m), strengths and offset (m) (§5.7 a).
pub const CATCH_UP: ([f32; 2], [f32; 2], f32) = ([1.0, 10.0], [10.0, 64.0], 0.4);
/// Max body velocity (m/s).
pub const MAX_VELOCITY: f32 = 64.0;
/// Target pull caps (m/s): live targets, and ragdolled targets out of water.
pub const TARGET_CAPS: (f32, f32) = (MAX_VELOCITY * 0.25, MAX_VELOCITY * 0.075);
/// Absolute minimum pull distance and the live target's max pull distance
/// (px).
pub const PULL_DISTANCES: (f32, f32) = (50.0, 200.0);
/// Escape multiplier constant (§5.8 step 6).
pub const ESCAPE: f32 = 2.5;
/// Reel pitch limits (§2.2).
pub const PITCH_LIMITS: (f32, f32) = (0.25, 4.0);
/// Draw size margin (§11.1).
pub const DRAW_MARGIN: f32 = 2.2;
/// Tile overlap (px, §11.3).
pub const TILE_OVERLAP: f32 = 5.0;

/// The `<Rope>` element (§2.1, §2.2). Prefab-only.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RopeDef {
    /// `ProjectilePullForce` (N).
    pub projectile_pull: f32,
    /// `TargetPullForce` (N).
    pub target_pull: f32,
    /// `SourcePullForce` (N).
    pub source_pull: f32,
    /// `MaxLength` (px).
    pub max_length: f32,
    /// `MinPullDistance` (px).
    pub min_pull_distance: f32,
    /// `MaxAngle` (degrees).
    pub max_angle: f32,
    /// `SnapOnCollision`.
    pub snap_on_collision: bool,
    /// `SnapWhenNotAimed`.
    pub snap_when_not_aimed: bool,
    /// `SnapWhenWeaponFiredAgain`.
    pub snap_when_fired_again: bool,
    /// `BarrelLengthMultiplier`.
    pub barrel_length_multiplier: f32,
    /// `TargetMinMass` (kg).
    pub target_min_mass: f32,
    /// `LerpForces`.
    pub lerp_forces: bool,
    /// `IncreaseForceForEscapingTargets`.
    pub increase_escaping: bool,
    /// `SnapAnimDuration` (s).
    pub snap_anim_duration: f32,
    /// `SpriteWidth` (px).
    pub sprite_width: i32,
    /// `SpriteColor`.
    pub sprite_color: [u8; 4],
    /// `Tile`.
    pub tile: bool,
    /// `Origin` (relative).
    pub origin: [f32; 2],
    /// `BreakFromMiddle`.
    pub break_from_middle: bool,
    /// `ReelSoundPitchSlide`.
    pub reel_pitch: [f32; 2],
}

impl Default for RopeDef {
    fn default() -> Self {
        Self {
            projectile_pull: 0.0,
            target_pull: 0.0,
            source_pull: 0.0,
            max_length: 1000.0,
            min_pull_distance: 200.0,
            max_angle: 360.0,
            snap_on_collision: true,
            snap_when_not_aimed: true,
            snap_when_fired_again: true,
            barrel_length_multiplier: 0.9,
            target_min_mass: 30.0,
            lerp_forces: false,
            increase_escaping: true,
            snap_anim_duration: 1.0,
            sprite_width: 5,
            sprite_color: [255; 4],
            tile: false,
            origin: [0.5, 0.5],
            break_from_middle: true,
            reel_pitch: [1.0, 1.0],
        }
    }
}

impl RopeDef {
    /// Reads the `<Rope>` element (attribute names ignore case; a bad value
    /// keeps the default; `snapped` is not an attribute).
    pub fn parse(el: &Element) -> Self {
        let mut d = Self::default();
        for (name, value) in &el.attributes {
            let v = value.trim();
            let f = |x: &mut f32| {
                if let Ok(n) = values::parse_f32(v) {
                    *x = n;
                }
            };
            let b = |x: &mut bool| {
                if let Ok(n) = values::parse_bool(v) {
                    *x = n;
                }
            };
            match name.to_ascii_lowercase().as_str() {
                "projectilepullforce" => f(&mut d.projectile_pull),
                "targetpullforce" => f(&mut d.target_pull),
                "sourcepullforce" => f(&mut d.source_pull),
                "maxlength" => f(&mut d.max_length),
                "minpulldistance" => f(&mut d.min_pull_distance),
                "maxangle" => f(&mut d.max_angle),
                "snaponcollision" => b(&mut d.snap_on_collision),
                "snapwhennotaimed" => b(&mut d.snap_when_not_aimed),
                "snapwhenweaponfiredagain" => b(&mut d.snap_when_fired_again),
                "barrellengthmultiplier" => f(&mut d.barrel_length_multiplier),
                "targetminmass" => f(&mut d.target_min_mass),
                "lerpforces" => b(&mut d.lerp_forces),
                "increaseforceforescapingtargets" => b(&mut d.increase_escaping),
                "snapanimduration" => f(&mut d.snap_anim_duration),
                "spritewidth" => {
                    if let Ok(n) = values::parse_i32(v) {
                        d.sprite_width = n;
                    }
                }
                "spritecolor" => d.sprite_color = abyssal_xml::color::parse_color_or_white(v),
                "tile" => b(&mut d.tile),
                "origin" => {
                    if let Ok(o) = values::parse_vec2(v) {
                        d.origin = o;
                    }
                }
                "breakfrommiddle" => b(&mut d.break_from_middle),
                "reelsoundpitchslide" => {
                    if let Ok(p) = values::parse_vec2(v) {
                        d.reel_pitch = [p[0].max(PITCH_LIMITS.0), p[1].min(PITCH_LIMITS.1)];
                    }
                }
                _ => {}
            }
        }
        d
    }
}

/// `inverse_lerp(a, b, v)` clamped to 0…1 (0 when a = b).
pub fn inverse_lerp(a: f32, b: f32, v: f32) -> f32 {
    if (b - a).abs() < f32::EPSILON {
        return 0.0;
    }
    ((v - a) / (b - a)).clamp(0.0, 1.0)
}

/// `lerp(a, b, t)`.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn len(a: [f32; 2]) -> f32 {
    a[0].hypot(a[1])
}

fn scale(a: [f32; 2], k: f32) -> [f32; 2] {
    [a[0] * k, a[1] * k]
}

fn normalize(a: [f32; 2]) -> [f32; 2] {
    let l = len(a);
    if l > 0.0 {
        scale(a, 1.0 / l)
    } else {
        [f32::NAN; 2]
    }
}

/// §5.3: the angle (degrees) between the launch direction and the rope.
pub fn rope_angle(launch: [f32; 2], rope: [f32; 2]) -> f32 {
    let c = dot(normalize(launch), normalize(rope)).clamp(-1.0, 1.0);
    c.acos().to_degrees()
}

/// §5.7 (a) inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SourceInputs {
    /// The user is in water.
    pub in_water: bool,
    /// The user is ragdolled.
    pub ragdolled: bool,
    /// A character is stuck and it is not incapacitated.
    pub live_target: bool,
    /// Rope length L (px).
    pub length: f32,
}

/// §5.7 (a): reeling, the length factor k and the force along d (N).
pub fn holder_source_force(def: &RopeDef, i: SourceInputs) -> (bool, f32, f32) {
    let reeling = (i.in_water && i.ragdolled) || (!i.in_water && i.live_target);
    let k = inverse_lerp(0.0, def.max_length / 2.0, i.length);
    if !reeling {
        return (false, k, 0.0);
    }
    let mut f = def.source_pull;
    if !i.in_water {
        f *= LAND_FACTOR;
    }
    (true, k, if def.lerp_forces { f * k } else { f })
}

/// §5.7 (a) velocity terms for a character target: the forces on S from
/// T's velocity `vt` (mass `mt`) and S's velocity `vs` (mass `ms`).
pub fn velocity_terms(
    d: [f32; 2],
    vt: [f32; 2],
    mt: f32,
    vs: [f32; 2],
    ms: f32,
    k: f32,
) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    if dot(vt, vt) <= 0.0 || dot(vs, vs) <= 0.0 {
        return out;
    }
    let ut = normalize(vt);
    let m = dot(normalize(vs), ut);
    if m < 0.0 {
        let c = (COUNTER.0 * mt).min(COUNTER.1);
        out.push(scale(vt, c * ms * -m * (1.0 - k)));
    }
    let f = dot(d, ut);
    if f > 0.0 {
        out.push(scale(d, len(vt) * ms * SAME_DIRECTION * f * k));
    }
    out
}

/// §5.7 (a) catch-up strength for a main limb `delta` m from S (`None`
/// within 1 m).
pub fn catch_up_strength(delta: f32) -> Option<f32> {
    if delta <= CATCH_UP.0[0] {
        return None;
    }
    Some(lerp(
        CATCH_UP.1[0],
        CATCH_UP.1[1],
        inverse_lerp(CATCH_UP.0[0], CATCH_UP.0[1], delta),
    ))
}

/// §5.7 (b): the force along d on any other source body.
pub fn other_source_force(def: &RopeDef, distance: f32) -> f32 {
    if def.lerp_forces {
        lerp(
            0.0,
            def.source_pull,
            inverse_lerp(0.0, def.max_length / 2.0, distance),
        )
    } else {
        def.source_pull
    }
}

/// What §5.8 knows of a stuck character.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StuckCharacter {
    /// Ragdolled.
    pub ragdolled: bool,
    /// Unconscious or dead.
    pub unconscious: bool,
    /// In water.
    pub in_water: bool,
}

/// §5.8 steps 2–5: the target force (N, towards the source) and its cap
/// (m/s), or `None` below the minimum pull distance.
pub fn target_force(
    def: &RopeDef,
    length: f32,
    stuck: Option<StuckCharacter>,
) -> Option<(f32, f32)> {
    let mut cap = TARGET_CAPS.0;
    let mut p_max = def.max_length / 3.0;
    let mut p_min = def.min_pull_distance;
    if let Some(c) = stuck {
        if c.ragdolled || c.unconscious {
            if !c.in_water {
                cap = TARGET_CAPS.1;
            }
        } else {
            p_min = PULL_DISTANCES.0;
            p_max = PULL_DISTANCES.1;
        }
    }
    p_min = p_min.max(PULL_DISTANCES.0);
    if length < p_min {
        return None;
    }
    p_max = p_max.max(2.0 * p_min);
    let force = if def.lerp_forces {
        lerp(0.0, def.target_pull, inverse_lerp(p_min, p_max, length))
    } else {
        def.target_pull
    };
    Some((force, cap))
}

/// §5.8 step 6: the escape multiplier of the collider pull.
pub fn escape_multiplier(
    def: &RopeDef,
    able: bool,
    target_movement: [f32; 2],
    d: [f32; 2],
    mass: f32,
) -> f32 {
    if !able || !def.increase_escaping {
        return 1.0;
    }
    let a = dot(normalize(target_movement), d);
    // A zero movement normalises to NaN: the comparison fails.
    if a > 0.0 {
        let mass_factor = (mass / 10.0).ln().max(1.0);
        (len(target_movement) * mass_factor * ESCAPE * a).max(1.0)
    } else {
        1.0
    }
}

/// §12: reel gain and pitch for rope length L.
pub fn reel_sound(def: &RopeDef, length: f32) -> (f32, f32) {
    let gain = inverse_lerp(def.min_pull_distance, def.max_length, length.powf(1.5));
    let t = inverse_lerp(def.min_pull_distance, def.max_length, length);
    (gain, lerp(def.reel_pitch[0], def.reel_pitch[1], t))
}

/// §11.3: the pieces of a tiled line of `length` px with tiles `s` px wide,
/// as (from, to) distances along the line.
pub fn tile_segments(length: f32, s: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    if s <= 0.0 {
        out.push((0.0, length));
        return out;
    }
    let mut x = 0.0;
    while x <= length - s {
        out.push((x - TILE_OVERLAP, x + s));
        x += s;
    }
    if length - x > 0.0 {
        out.push((x - TILE_OVERLAP, length));
    }
    out
}

/// §11.4: the two retracting pieces of a snapped rope at progress `s`
/// (1 → 0): (start → start + w·h) and, breaking from the middle,
/// (end − w·h → end); `w` = target − start.
pub fn snap_pieces(
    start: [f32; 2],
    end: [f32; 2],
    w: [f32; 2],
    s: f32,
    from_middle: bool,
) -> Vec<([f32; 2], [f32; 2])> {
    let h = if from_middle { s / 2.0 } else { s };
    let mut out = Vec::new();
    if from_middle {
        out.push(([end[0] - w[0] * h, end[1] - w[1] * h], end));
    }
    out.push((start, [start[0] + w[0] * h, start[1] + w[1] * h]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32, e: f32) -> bool {
        (a - b).abs() <= e
    }

    #[test]
    fn parse_defaults_and_clamps() {
        let el = abyssal_xml::Document::parse("<Rope/>").expect("test value");
        assert_eq!(RopeDef::parse(&el.root), RopeDef::default());
        let el = abyssal_xml::Document::parse(
            r#"<Rope SourcePullForce="300" targetpullforce="150" ProjectilePullForce="5"
                MaxLength="1500" snaponcollision="false" targetminmass="10" lerpforces="true"
                snapanimduration="0.5" spritewidth="3" tile="true" origin="0.05,0.5"
                ReelSoundPitchSlide="0.1,5" snapped="true"/>"#,
        )
        .expect("test value");
        let d = RopeDef::parse(&el.root);
        assert_eq!(d.source_pull, 300.0);
        assert_eq!(d.target_pull, 150.0);
        assert_eq!(d.projectile_pull, 5.0);
        assert_eq!(d.max_length, 1500.0);
        assert!(!d.snap_on_collision && d.lerp_forces && d.tile);
        assert_eq!(d.target_min_mass, 10.0);
        assert_eq!(d.snap_anim_duration, 0.5);
        assert_eq!(d.sprite_width, 3);
        assert_eq!(d.origin, [0.05, 0.5]);
        assert_eq!(d.reel_pitch, [0.25, 4.0]);
    }

    #[test]
    fn projectile_pull_through_the_shared_helper() {
        // §5.9 is the shared helper (`physics.md` §6.6): 5 N on 0.48 kg →
        // Δv 0.17361 m/s per tick, a slowing force, not capped.
        let f = crate::physics::limit_force(
            abyssal_physics::Vec2::new(-5.0, 0.0),
            abyssal_physics::Vec2::new(25.0, 0.0),
            0.48,
            MAX_VELOCITY,
        )
        .expect("test value");
        assert_eq!(f.x, -5.0);
        assert!(close(5.0 / 0.48 / 60.0, 0.17361, 1e-5));
    }

    #[test]
    fn worked_example_15_1_source_pull() {
        let d = RopeDef {
            source_pull: 300.0,
            target_pull: 150.0,
            max_length: 1500.0,
            lerp_forces: true,
            target_min_mass: 10.0,
            ..RopeDef::default()
        };
        // Swimmer not ragdolled: no reeling.
        let (r, _, f) = holder_source_force(
            &d,
            SourceInputs {
                in_water: true,
                ragdolled: false,
                live_target: false,
                length: 600.0,
            },
        );
        assert!(!r && f == 0.0);
        // Ragdolled: k = 0.8 → 240 N; Δv 1.30560 on the 3.06372 kg collider.
        let (r, k, f) = holder_source_force(
            &d,
            SourceInputs {
                in_water: true,
                ragdolled: true,
                live_target: false,
                length: 600.0,
            },
        );
        assert!(r);
        assert!(close(k, 0.8, 1e-6));
        assert!(close(f, 240.0, 1e-3));
        assert!(close(f / 3.06372 / 60.0, 1.30560, 1e-4));
        // At 300 px: 120 N. Land, live target: 30 × k.
        let (_, _, f) = holder_source_force(
            &d,
            SourceInputs {
                in_water: true,
                ragdolled: true,
                live_target: false,
                length: 300.0,
            },
        );
        assert!(close(f, 120.0, 1e-3));
        let (r, _, f) = holder_source_force(
            &d,
            SourceInputs {
                in_water: false,
                ragdolled: false,
                live_target: true,
                length: 800.0,
            },
        );
        assert!(r && close(f, 30.0, 1e-4));
        assert!(close(30.0 / 3.06372 / 60.0, 0.16320, 1e-4));
        // A target not alive on land: no reeling.
        let (r, _, _) = holder_source_force(
            &d,
            SourceInputs {
                in_water: false,
                ragdolled: false,
                live_target: false,
                length: 800.0,
            },
        );
        assert!(!r);
        // Submarine drifting at (2, 0): v_T × mass_S = (6.127, 0) N.
        let v = [2.0f32, 0.0];
        assert!(close(v[0] * 3.06372, 6.127, 1e-3));
        // Reel sound at 600 px: gain 1, pitch 1.38462.
        let d = RopeDef {
            reel_pitch: [1.0, 2.25],
            ..d
        };
        let (g, p) = reel_sound(&d, 600.0);
        assert!(close(g, 1.0, 1e-6) && close(p, 1.38462, 1e-4));
    }

    #[test]
    fn velocity_terms_and_catch_up() {
        // Moving apart: the counter force.
        let t = velocity_terms([1.0, 0.0], [1.0, 0.0], 10.0, [-1.0, 0.0], 3.0, 0.5);
        assert_eq!(t.len(), 2);
        assert!(close(t[0][0], 1.0 * 50.0 * 3.0 * 1.0 * 0.5, 1e-4));
        assert!(close(t[1][0], 1.0 * 3.0 * 25.0 * 1.0 * 0.5, 1e-4));
        // No velocity: nothing.
        assert!(velocity_terms([1.0, 0.0], [0.0; 2], 10.0, [1.0, 0.0], 3.0, 0.5).is_empty());
        // Catch-up at 2 m: lerp(10, 64, 1/9) = 16.
        assert!(close(
            catch_up_strength(2.0).expect("test value"),
            16.0,
            1e-4
        ));
        assert!(catch_up_strength(0.9).is_none());
        // Branch (b), §15.3: 20000 × inverse_lerp(0, 4000, 3000) = 15000.
        let d = RopeDef {
            source_pull: 20000.0,
            max_length: 8000.0,
            lerp_forces: true,
            ..RopeDef::default()
        };
        assert!(close(other_source_force(&d, 3000.0), 15000.0, 1e-2));
    }

    #[test]
    fn worked_example_15_2_target_pull() {
        let d = RopeDef {
            source_pull: 300.0,
            target_pull: 150.0,
            max_length: 1500.0,
            lerp_forces: true,
            ..RopeDef::default()
        };
        let live = StuckCharacter {
            ragdolled: false,
            unconscious: false,
            in_water: true,
        };
        let (f, cap) = target_force(&d, 800.0, Some(live)).expect("test value");
        assert!(close(f, 150.0, 1e-4) && cap == 16.0);
        let m = escape_multiplier(&d, true, [4.0, 0.0], [1.0, 0.0], 23.1);
        assert!(close(m, 10.0, 1e-4));
        assert!(close(1500.0 / 11.70661 / 60.0, 2.13554, 1e-4));
        // Zero target movement: multiplier 1.
        assert_eq!(escape_multiplier(&d, true, [0.0; 2], [1.0, 0.0], 23.1), 1.0);
        // A ragdolled target out of water: 4.8 m/s cap, P_min 200.
        let down = StuckCharacter {
            ragdolled: true,
            unconscious: false,
            in_water: false,
        };
        assert!(target_force(&d, 150.0, Some(down)).is_none());
        let (_, cap) = target_force(&d, 900.0, Some(down)).expect("test value");
        assert!(close(cap, 4.8, 1e-5));
        // §15.1 step 5: a submarine, 600 px → 150 N; §15.4: 1000 px Latcher.
        assert!(close(
            target_force(&d, 600.0, None).expect("test value").0,
            150.0,
            1e-4
        ));
        let tongue = RopeDef {
            target_pull: 200_000.0,
            max_length: 5000.0,
            lerp_forces: true,
            ..RopeDef::default()
        };
        let (f, _) = target_force(&tongue, 1000.0, None).expect("test value");
        assert!(close(f, 109_090.9, 1.0), "{f}");
    }

    #[test]
    fn angle_and_drawing_pieces() {
        assert!(close(rope_angle([1.0, 0.0], [1.0, 1.0]), 45.0, 1e-3));
        assert!(rope_angle([1.0, 0.0], [0.5, 0.9]) > 60.0);
        // §15.5: 600 px, 174 px tiles.
        let t = tile_segments(600.0, 174.0);
        assert_eq!(
            t,
            vec![
                (-5.0, 174.0),
                (169.0, 348.0),
                (343.0, 522.0),
                (517.0, 600.0)
            ]
        );
        let p = snap_pieces([0.0, 0.0], [100.0, 0.0], [100.0, 0.0], 0.5, true);
        assert_eq!(
            p,
            vec![([75.0, 0.0], [100.0, 0.0]), ([0.0, 0.0], [25.0, 0.0])]
        );
        let p = snap_pieces([0.0, 0.0], [100.0, 0.0], [100.0, 0.0], 0.5, false);
        assert_eq!(p, vec![([0.0, 0.0], [50.0, 0.0])]);
    }
}
