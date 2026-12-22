// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Per-item decorative sprite state: the animated values and the per-tick
//! state update.
//!
//! Rules: `docs/specs/item-sprites.md` §3 (state), §4.2 (update steps), §5
//! (animated values, the formulas of `character-rendering.md` §5.8).

use abyssal_core::collections::HashMap;
use std::f32::consts::TAU;

use abyssal_content::prefabs::{AnimKind, ContainedSprite, DecorativeSprite, candidates};
use abyssal_content::status_effects::Comparison;
use abyssal_core::perlin::NoiseMap;

/// Matches original behaviour: the noise speed factor of decorative
/// sprites (`character-rendering.md` §5.8).
const NOISE_SPEED: f32 = 0.1;
/// Matches original behaviour: a blinking sprite is off in the second half
/// of its period.
const BLINK_OFF: f32 = 0.5;

/// A deterministic value in [0, 1) for the unsynced random factors of
/// decorative sprite `index` of entity `id` (`item-sprites.md` §3; the
/// original's draws differ per run, `map-entity-prefabs.md` §4.7).
pub fn unit_random(id: u16, index: usize, salt: u32) -> f32 {
    let mut x = u32::from(id).wrapping_mul(0x9E37_79B9)
        ^ (index as u32).wrapping_mul(0xC2B2_AE35)
        ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// The state of one decorative sprite of one item (§3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecoState {
    /// Offset animation time (s), wrapped when read.
    pub offset_t: f32,
    /// Rotation animation time (s), wrapped when read (except continuous
    /// rotation).
    pub rotation_t: f32,
    /// Scale animation time (s), wrapped when read.
    pub scale_t: f32,
    /// Random offset multiplier per axis in [−1, 1).
    pub random_offset: [f32; 2],
    /// Random rotation lerp factor in [0, 1).
    pub random_rotation: f32,
    /// Random scale lerp factor in [0, 1).
    pub random_scale: f32,
    /// Result of the last state update (§4.2).
    pub active: bool,
}

impl DecoState {
    /// The initial state of decorative sprite `index` of entity `id`: zero
    /// times, the four random draws in the order offset x, offset y,
    /// rotation, scale.
    pub fn new(id: u16, index: usize) -> Self {
        Self {
            offset_t: 0.0,
            rotation_t: 0.0,
            scale_t: 0.0,
            random_offset: [
                unit_random(id, index, 0) * 2.0 - 1.0,
                unit_random(id, index, 1) * 2.0 - 1.0,
            ],
            random_rotation: unit_random(id, index, 2),
            random_scale: unit_random(id, index, 3),
            active: true,
        }
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `noise(t, v)` of `character-rendering.md` §5.8: wraps `t` in place.
fn noise2(noise: &NoiseMap, t: &mut f32, v: f32) -> [f32; 2] {
    let v = NOISE_SPEED * v;
    *t %= 1.0 / v;
    let u = *t * v;
    [
        noise.sample(u, u) - 0.5,
        noise.sample(u + 0.5, u + 0.5) - 0.5,
    ]
}

/// The animated offset plus the random part (world px before item scale,
/// Y up); wraps the state in place (§5).
pub fn offset(dec: &DecorativeSprite, st: &mut DecoState, noise: &NoiseMap) -> [f32; 2] {
    let v = dec.offset_anim_speed;
    let o = dec.offset;
    let base = if v > 0.0 {
        match dec.offset_anim {
            AnimKind::Sine => {
                st.offset_t %= TAU / v;
                let s = (v * st.offset_t).sin();
                [o[0] * s, o[1] * s]
            }
            AnimKind::Circle => {
                st.offset_t %= TAU / v;
                let a = v * st.offset_t;
                [o[0] * a.cos(), o[1] * a.sin()]
            }
            AnimKind::Noise => {
                let n = noise2(noise, &mut st.offset_t, v);
                [o[0] * n[0], o[1] * n[1]]
            }
            AnimKind::None => o,
        }
    } else {
        o
    };
    [
        base[0] + dec.random_offset[0] * st.random_offset[0],
        base[1] + dec.random_offset[1] * st.random_offset[1],
    ]
}

/// The animated rotation in radians (positive = clockwise on screen) with
/// the random part; wraps the state in place (§5).
pub fn rotation(dec: &DecorativeSprite, st: &mut DecoState, noise: &NoiseMap) -> f32 {
    let rho = dec.rotation.to_radians();
    let omega = dec.rotation_speed.to_radians();
    let random = lerp(
        dec.random_rotation[0],
        dec.random_rotation[1],
        st.random_rotation,
    )
    .to_radians();
    let value = match dec.rotation_anim {
        AnimKind::Sine => {
            // IEEE: t mod ∞ = t (ω = 0 gives the random part only).
            st.rotation_t %= TAU / omega.abs();
            rho * (omega * st.rotation_t).sin()
        }
        AnimKind::Noise => {
            st.rotation_t %= 1.0 / omega.abs();
            let u = omega.abs() * st.rotation_t;
            rho * (noise.sample(u, u) - 0.5)
        }
        AnimKind::None | AnimKind::Circle => rho + omega * st.rotation_t,
    };
    value + random
}

/// The animated scale per axis (before item scale); wraps the state in
/// place. On items the scale state advances (§5).
pub fn scale(dec: &DecorativeSprite, st: &mut DecoState, noise: &NoiseMap) -> [f32; 2] {
    let s = if dec.random_scale != [0.0, 0.0] {
        lerp(dec.random_scale[0], dec.random_scale[1], st.random_scale)
    } else {
        dec.scale
    };
    let v = dec.scale_anim_speed;
    let a = dec.scale_anim_amount;
    if v <= 0.0 {
        return [s, s];
    }
    match dec.scale_anim {
        AnimKind::Sine => {
            st.scale_t %= TAU / v;
            let k = (v * st.scale_t).sin();
            [s * (1.0 + a[0] * k), s * (1.0 + a[1] * k)]
        }
        AnimKind::Noise => {
            let n = noise2(noise, &mut st.scale_t, v);
            [s * (1.0 + a[0] * n[0]), s * (1.0 + a[1] * n[1])]
        }
        AnimKind::None | AnimKind::Circle => [s, s],
    }
}

/// `decorativespritebehavior` gate (§4.2 step 1): true when every prefab
/// decorative sprite is hidden this update. `active` is the index of the
/// contained sprite the item uses, if any.
pub fn contained_hides(contained: &[ContainedSprite], active: Option<usize>) -> bool {
    match active {
        Some(i) => contained.get(i).is_some_and(|c| {
            c.decorative_behavior
                .eq_ignore_ascii_case("hidewhenvisible")
        }),
        None => contained.iter().any(|c| {
            c.decorative_behavior
                .eq_ignore_ascii_case("hidewhennotvisible")
        }),
    }
}

/// Inputs of one item's state update.
pub struct UpdateInputs<'a> {
    /// Entity id (random groups).
    pub id: u16,
    /// Prefab index (shared blink timers).
    pub prefab: usize,
    /// The prefab's contained sprites and the one in use.
    pub contained: &'a [ContainedSprite],
    /// Index of the contained sprite in use.
    pub active_contained: Option<usize>,
    /// Evaluates a conditional list for the item (item matching, And).
    pub holds: &'a dyn Fn(&[Comparison]) -> bool,
    /// Tick length (0 = refresh active flags only, §4.3).
    pub dt: f32,
}

/// Blink timers shared by every entity of a prefab, per decorative sprite
/// (§4.2 step 5).
pub type BlinkTimers = HashMap<(usize, usize), f32>;

/// One item's state update (§4.2 steps 1–6; upgrade sprites do not exist
/// in vanilla and contained items are updated by the caller).
pub fn update(
    decs: &[DecorativeSprite],
    states: &mut [DecoState],
    input: &UpdateInputs<'_>,
    blink: &mut BlinkTimers,
) {
    if contained_hides(input.contained, input.active_contained) {
        for st in states.iter_mut() {
            st.active = false;
        }
        return;
    }
    let candidates = candidates(decs, input.id);
    for (i, (dec, st)) in decs.iter().zip(states.iter_mut()).enumerate() {
        // Steps 2–3: random groups, then the active conditionals.
        if dec.sprite.is_none() || !candidates.contains(&i) {
            st.active = false;
            continue;
        }
        st.active = (input.holds)(&dec.active_conditionals);
        if !st.active {
            continue;
        }
        // Step 5: the prefab's timer, advanced once per active instance.
        if dec.blink_frequency > 0.0 {
            let timer = blink.entry((input.prefab, i)).or_insert(0.0);
            *timer = (*timer + input.dt * dec.blink_frequency) % 1.0;
            if *timer > BLINK_OFF {
                st.active = false;
                continue;
            }
        }
        // Step 6.
        if input.dt > 0.0 && (input.holds)(&dec.animation_conditionals) {
            st.offset_t += input.dt;
            st.rotation_t += input.dt;
            st.scale_t += input.dt;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::prefabs::SpriteDef;

    fn deco() -> DecorativeSprite {
        DecorativeSprite {
            sprite: Some(SpriteDef {
                texture_raw: "t.png".into(),
                texture: None,
                source: [0.0, 0.0, 10.0, 10.0],
                origin: [0.5, 0.5],
                size: [1.0, 1.0],
                depth: 0.5,
                can_flip: [true; 2],
                flip: [false; 2],
                color: [255; 4],
            }),
            offset: [0.0; 2],
            random_offset: [0.0; 2],
            offset_anim: AnimKind::None,
            offset_anim_speed: 0.0,
            rotation: 0.0,
            random_rotation: [0.0; 2],
            rotation_anim: AnimKind::None,
            rotation_speed: 0.0,
            scale: 1.0,
            random_scale: [0.0; 2],
            scale_anim: AnimKind::None,
            scale_anim_speed: 0.0,
            scale_anim_amount: [0.0; 2],
            blink_frequency: 0.0,
            flip: [false; 2],
            color: [255; 4],
            random_group: 0,
            conditions: Vec::new(),
            active_conditionals: Vec::new(),
            animation_conditionals: Vec::new(),
        }
    }

    fn cmp(name: &str) -> Comparison {
        let doc = abyssal_xml::Document::parse(&format!(r#"<c {name}="gt 10"/>"#)).unwrap();
        abyssal_content::status_effects::parse_conditional(&doc.root, &mut Vec::new()).remove(0)
    }

    fn inputs<'a>(holds: &'a dyn Fn(&[Comparison]) -> bool, dt: f32) -> UpdateInputs<'a> {
        UpdateInputs {
            id: 542,
            prefab: 0,
            contained: &[],
            active_contained: None,
            holds,
            dt,
        }
    }

    #[test]
    fn vent_fan_turns_six_degrees_per_tick_while_flow_is_high() {
        // §12.1: rotationspeed 360, animation conditional on the flow.
        let mut fan = deco();
        fan.rotation_speed = 360.0;
        fan.animation_conditionals = vec![cmp("SmoothedTotalOxygenFlow")];
        let decs = [fan];
        let mut st = [DecoState::new(542, 0)];
        let noise = abyssal_core::perlin::noise_map();
        let mut blink = BlinkTimers::default();
        let flowing = |_: &[Comparison]| true;
        for _ in 0..15 {
            update(&decs, &mut st, &inputs(&flowing, 1.0 / 60.0), &mut blink);
        }
        let angle = rotation(&decs[0], &mut st[0], noise).to_degrees();
        assert!((angle - 90.0).abs() < 1e-3, "{angle}");
        // §12.2: the flow drops below 10: drawn, frozen at its angle.
        let still = |list: &[Comparison]| list.is_empty();
        for _ in 0..30 {
            update(&decs, &mut st, &inputs(&still, 1.0 / 60.0), &mut blink);
        }
        assert!(st[0].active);
        let frozen = rotation(&decs[0], &mut st[0], noise).to_degrees();
        assert!((frozen - 90.0).abs() < 1e-3);
    }

    #[test]
    fn active_conditionals_hide_and_freeze() {
        let mut d = deco();
        d.rotation_speed = 360.0;
        d.active_conditionals = vec![cmp("Condition")];
        let decs = [d];
        let mut st = [DecoState::new(1, 0)];
        let mut blink = BlinkTimers::default();
        let broken = |list: &[Comparison]| list.is_empty();
        update(&decs, &mut st, &inputs(&broken, 1.0 / 60.0), &mut blink);
        assert!(!st[0].active);
        assert_eq!(st[0].rotation_t, 0.0, "inactive sprites keep their state");
        // dt = 0 refreshes flags without animating (§4.3).
        let ok = |_: &[Comparison]| true;
        update(&decs, &mut st, &inputs(&ok, 0.0), &mut blink);
        assert!(st[0].active);
        assert_eq!(st[0].rotation_t, 0.0);
    }

    #[test]
    fn random_groups_pick_by_id_with_empty_entries() {
        // Group 1: a sprite, an empty entry, a sprite (3 entries).
        let mut a = deco();
        a.random_group = 1;
        let mut empty = deco();
        empty.sprite = None;
        empty.random_group = 1;
        let mut b = deco();
        b.random_group = 1;
        let decs = [a, empty, b, deco()];
        let mut blink = BlinkTimers::default();
        let ok = |_: &[Comparison]| true;
        for (id, want) in [
            (3u16, [true, false, false]),
            (4, [false, false, false]),
            (5, [false, false, true]),
        ] {
            let mut st = [DecoState::new(id, 0); 4];
            let mut inp = inputs(&ok, 0.0);
            inp.id = id;
            update(&decs, &mut st, &inp, &mut blink);
            assert_eq!([st[0].active, st[1].active, st[2].active], want, "id {id}");
            assert!(st[3].active, "ungrouped sprites are always candidates");
        }
    }

    #[test]
    fn blink_timer_is_shared_per_prefab() {
        let mut d = deco();
        d.blink_frequency = 1.0;
        let decs = [d];
        let ok = |_: &[Comparison]| true;
        let mut blink = BlinkTimers::default();
        let mut one = [DecoState::new(1, 0)];
        // One instance: off after half a second.
        for _ in 0..31 {
            update(&decs, &mut one, &inputs(&ok, 1.0 / 60.0), &mut blink);
        }
        assert!(!one[0].active);
        // Two instances advance the same timer twice per tick.
        let mut blink = BlinkTimers::default();
        let mut two = [DecoState::new(2, 0)];
        for _ in 0..16 {
            update(&decs, &mut one, &inputs(&ok, 1.0 / 60.0), &mut blink);
            update(&decs, &mut two, &inputs(&ok, 1.0 / 60.0), &mut blink);
        }
        assert!(!two[0].active, "32 advances pass the half period");
    }

    #[test]
    fn contained_sprite_behaviour_gates_everything() {
        let c = |b: &str| ContainedSprite {
            sprite: deco().sprite.unwrap(),
            use_when_attached: true,
            allowed_containers: Vec::new(),
            allowed_tags: Vec::new(),
            decorative_behavior: b.into(),
        };
        let minerals = [c("HideWhenNotVisible")];
        assert!(
            contained_hides(&minerals, None),
            "detached: clusters hidden"
        );
        assert!(!contained_hides(&minerals, Some(0)), "attached: shown");
        assert!(contained_hides(&[c("HideWhenVisible")], Some(0)));
        assert!(!contained_hides(&[c("None")], None));
    }

    #[test]
    fn animated_values() {
        let noise = abyssal_core::perlin::noise_map();
        let mut d = deco();
        d.offset = [10.0, 4.0];
        d.offset_anim = AnimKind::Sine;
        d.offset_anim_speed = 2.0;
        let mut st = DecoState::new(1, 0);
        st.random_offset = [0.0; 2];
        st.offset_t = std::f32::consts::FRAC_PI_4;
        let o = offset(&d, &mut st, noise);
        assert!((o[0] - 10.0).abs() < 1e-4 && (o[1] - 4.0).abs() < 1e-4);
        // Circle wraps the state at 2π/v.
        d.offset_anim = AnimKind::Circle;
        st.offset_t = std::f32::consts::PI + 0.25;
        let o = offset(&d, &mut st, noise);
        assert!((st.offset_t - 0.25).abs() < 1e-5);
        assert!((o[0] - 10.0 * 0.5f32.cos()).abs() < 1e-4);
        // Speed 0: the plain offset.
        d.offset_anim_speed = 0.0;
        assert_eq!(offset(&d, &mut st, noise), [10.0, 4.0]);
        // Scale state advances on items: Sine pulses.
        let mut s = deco();
        s.scale = 2.0;
        s.scale_anim = AnimKind::Sine;
        s.scale_anim_speed = 20.0;
        s.scale_anim_amount = [0.01, 0.02];
        st.scale_t = std::f32::consts::PI / 40.0;
        let k = scale(&s, &mut st, noise);
        assert!((k[0] - 2.02).abs() < 1e-4 && (k[1] - 2.04).abs() < 1e-4);
        // Sine rotation with ω = 0: t mod ∞ = t, only the random part.
        let mut r = deco();
        r.rotation = 30.0;
        r.rotation_anim = AnimKind::Sine;
        r.random_rotation = [10.0, 10.0];
        st.rotation_t = 5.0;
        assert!((rotation(&r, &mut st, noise) - 10f32.to_radians()).abs() < 1e-5);
        assert_eq!(st.rotation_t, 5.0);
        // Noise rotation with ω = 0: ρ · (P(0, 0) − 0.5) + random.
        r.rotation_anim = AnimKind::Noise;
        let want = 30f32.to_radians() * (noise.sample(0.0, 0.0) - 0.5) + 10f32.to_radians();
        assert!((rotation(&r, &mut st, noise) - want).abs() < 1e-5);
        // Continuous rotation accumulates as f32 without wrapping.
        let mut c = deco();
        c.rotation_speed = -360.0;
        st.rotation_t = 2.25;
        assert!((rotation(&c, &mut st, noise) + 2.25 * TAU).abs() < 1e-4);
    }

    #[test]
    fn random_factors_are_deterministic_and_in_range() {
        let a = DecoState::new(1234, 3);
        assert_eq!(a, DecoState::new(1234, 3));
        assert_ne!(a.random_rotation, DecoState::new(1234, 4).random_rotation);
        for id in 0..200u16 {
            let s = DecoState::new(id, 1);
            assert!((-1.0..1.0).contains(&s.random_offset[0]));
            assert!((0.0..1.0).contains(&s.random_scale));
        }
    }
}
