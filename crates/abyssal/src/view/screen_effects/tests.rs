// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Worked examples of `character-hud.md` §8 and `afflictions.md` §5.3 with
//! hand-written affliction fixtures.

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::health::{AfflictionSnapshot, HealthSnapshot, RecentAttack};
use abyssal_xml::Document;

use super::*;

const DT: f32 = 1.0 / 60.0;

/// Written for the tests (not taken from the game files).
const AFFLICTIONS: &str = r#"<Afflictions>
  <Affliction identifier="haze" type="debuff" maxstrength="100">
    <Effect minstrength="0" maxstrength="100" minchromaticaberration="0" maxchromaticaberration="2"
      minscreenblur="0" maxscreenblur="4" minradialdistort="1" maxradialdistort="3"/>
  </Affliction>
  <Affliction identifier="gated" type="debuff" maxstrength="100" activationthreshold="50">
    <Effect minstrength="0" maxstrength="100" minscreenblur="1" maxscreenblur="1"/>
  </Affliction>
  <Affliction identifier="reversed" type="debuff" maxstrength="100">
    <Effect minstrength="0" maxstrength="100" minscreenblur="2" maxscreenblur="1"
      minscreendistort="0" maxscreendistort="1"/>
  </Affliction>
  <Affliction identifier="wobble" type="debuff" maxstrength="100">
    <Effect minstrength="0" maxstrength="100" minscreendistort="1" maxscreendistort="1"
      screeneffectfluctuationfrequency="0.25"/>
  </Affliction>
  <Affliction identifier="static" type="debuff" maxstrength="100" grainburst="2">
    <Effect minstrength="0" maxstrength="100" mingrainstrength="0.5" maxgrainstrength="0.5"
      graincolor="255,0,0,255"/>
  </Affliction>
  <Affliction identifier="veil" type="debuff" maxstrength="10" afflictionoverlayalphaislinear="true">
    <Effect minstrength="0" maxstrength="10"/>
    <AfflictionOverlay texture="Content/UI/veil.png"/>
  </Affliction>
  <Affliction identifier="shade" type="debuff" maxstrength="30">
    <Effect minstrength="0" maxstrength="20" minafflictionoverlayalphamultiplier="0"
      maxafflictionoverlayalphamultiplier="0.8"/>
    <Effect minstrength="20" maxstrength="30" minafflictionoverlayalphamultiplier="0.8"
      maxafflictionoverlayalphamultiplier="1"/>
    <AfflictionOverlay texture="Content/UI/shade.png"/>
  </Affliction>
</Afflictions>"#;

fn registry() -> AfflictionPrefabs {
    let doc = Document::parse(AFFLICTIONS).expect("fixture");
    let r = AfflictionPrefabs::build(&[AfflictionFile {
        root: &doc.root,
        priority: 0,
        file: "test.xml".to_owned(),
    }]);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    r
}

fn health(vitality: f32, oxygen: f32, afflictions: &[(&str, f32)]) -> HealthSnapshot {
    HealthSnapshot {
        vitality,
        max_vitality: 100.0,
        oxygen,
        oxygen_available: 100.0,
        alive: true,
        unconscious: false,
        afflictions: afflictions
            .iter()
            .map(|(id, s)| AfflictionSnapshot {
                identifier: (*id).to_owned(),
                strength: *s,
                limb_health: None,
            })
            .collect(),
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn full_health_has_no_effects() {
    let reg = registry();
    let mut fx = HealthFx::default();
    fx.tick(&health(100.0, 100.0, &[]), &reg, DT);
    assert_eq!(
        fx.strengths(),
        Strengths {
            grain_color: OXYGEN_GRAIN,
            ..Strengths::default()
        }
    );
    assert_eq!(fx.damage_overlay_alpha(&health(100.0, 100.0, &[])), 0.0);
}

#[test]
fn low_oxygen_blurs_distorts_and_adds_grain() {
    let reg = registry();
    // Oxygen 75, half vitality: o = 0.5, blur = lerp(0.5, 1, 0.5) × 0.5.
    let mut fx = HealthFx::default();
    fx.tick(&health(50.0, 75.0, &[]), &reg, DT);
    let s = fx.strengths();
    let speed = (0.375_f32 + 1.0).powi(4);
    let t = DT * speed;
    assert!(near(s.blur, (t.sin() + 1.5) * 0.25 * 0.375), "{s:?}");
    assert!(near(s.distort, (t.sin() + 1.0) * 0.05 * 0.1875), "{s:?}");
    assert!(near(s.grain, 5.25), "{s:?}");
    assert_eq!(s.grain_color, OXYGEN_GRAIN);
    // Oxygen at or below 50: o is capped at 1, grain 10.
    let mut fx = HealthFx::default();
    fx.tick(&health(100.0, -40.0, &[]), &reg, DT);
    let s = fx.strengths();
    assert!(near(s.grain, 10.0), "{s:?}");
    let t = DT * 1.5_f32.powi(4);
    assert!(near(s.blur, (t.sin() + 1.5) * 0.25 * 0.5), "{s:?}");
}

#[test]
fn unconscious_blurs_without_grain() {
    let reg = registry();
    let mut h = health(100.0, 20.0, &[]);
    h.unconscious = true;
    let mut fx = HealthFx::default();
    fx.tick(&h, &reg, DT);
    let s = fx.strengths();
    assert!(near(s.blur, (DT.sin() + 1.5) * 0.25), "{s:?}");
    assert_eq!(s.distort, 0.0, "no distortion without a distort value");
    assert_eq!(s.grain, 0.0);
    // The timer advances at speed 1 and wraps at 2π.
    for _ in 0..400 {
        fx.tick(&h, &reg, DT);
    }
    assert!(fx.timer < TAU);
}

#[test]
fn an_affliction_raises_aberration_blur_and_radial_distortion() {
    let reg = registry();
    let mut fx = HealthFx::default();
    fx.tick(&health(100.0, 100.0, &[("haze", 50.0)]), &reg, DT);
    let s = fx.strengths();
    assert!(near(s.aberration, 1.0), "{s:?}");
    assert!(near(s.radial, 2.0), "{s:?}");
    // Blur 2 from the affliction, at speed 0 the timer stays at 0.
    assert!(near(s.blur, 1.5 * 0.25 * 2.0), "{s:?}");
    let built = ScreenFxBuilder::new(Box::new(|_| None), None).build(
        &fx,
        &health(100.0, 100.0, &[("haze", 50.0)]),
        &reg,
        false,
    );
    assert_eq!(built.radial_distort, 0.0, "radial distortion setting off");
    assert!(near(built.chromatic_aberration, 1.0));
}

#[test]
fn activation_threshold_and_reversed_ranges_give_nothing() {
    let reg = registry();
    let mut fx = HealthFx::default();
    fx.tick(&health(100.0, 100.0, &[("gated", 40.0)]), &reg, DT);
    assert_eq!(fx.strengths().blur, 0.0, "below the activation threshold");
    fx.tick(&health(100.0, 100.0, &[("gated", 60.0)]), &reg, DT);
    assert!(fx.strengths().blur > 0.0);
    let mut fx = HealthFx::default();
    fx.tick(&health(100.0, 100.0, &[("reversed", 50.0)]), &reg, DT);
    // Blur max < min → 0; the distortion alone does not show (blur 0).
    assert_eq!(fx.strengths().blur, 0.0);
    assert_eq!(fx.strengths().distort, 0.0);
}

#[test]
fn fluctuation_follows_the_timer() {
    let reg = registry();
    let prefab = reg.get("wobble").expect("wobble");
    let mut state = AfflictionFx {
        strength: 50.0,
        fluctuation: 0.0,
        grain: 0.0,
        pending: -1.0,
    };
    assert!(near(affliction_screen(prefab, 50.0, &state).distort, 0.5));
    state.fluctuation = 0.25;
    assert!(near(affliction_screen(prefab, 50.0, &state).distort, 1.0));
    state.fluctuation = 0.75;
    assert!(near(affliction_screen(prefab, 50.0, &state).distort, 0.0));
    // The client update advances it by dt × frequency.
    let mut fx = HealthFx::default();
    let h = health(100.0, 100.0, &[("wobble", 50.0)]);
    for _ in 0..60 {
        fx.tick(&h, &reg, DT);
    }
    let timer = fx.afflictions[&("wobble".to_owned(), None)].fluctuation;
    assert!(near(timer, 0.25), "{timer}");
}

#[test]
fn grain_bursts_on_increase_and_tints_the_grain() {
    let reg = registry();
    let mut fx = HealthFx::default();
    fx.tick(&health(100.0, 100.0, &[]), &reg, DT);
    // A new affliction after the first tick starts a burst of 2 s.
    fx.tick(&health(100.0, 100.0, &[("static", 50.0)]), &reg, DT);
    let s = fx.strengths();
    assert!(near(s.grain, 0.5), "{s:?}");
    assert_eq!(
        s.grain_color,
        [1.0, 0.0, 0.0, 1.0],
        "o = 0: the effect's colour"
    );
    for _ in 0..90 {
        fx.tick(&health(100.0, 100.0, &[("static", 50.0)]), &reg, DT);
    }
    // 1.5 s into the burst the grain value (0.75) exceeds the effect's.
    let s = fx.strengths();
    assert!(near(s.grain, 0.75), "{s:?}");
    // With low oxygen the colour moves only (1 − o)² toward the effect's.
    let mut fx = HealthFx::default();
    fx.tick(&health(100.0, 75.0, &[("static", 50.0)]), &reg, DT);
    let c = fx.strengths().grain_color;
    assert!(
        near(c[0], 0.1 + 0.9 * 0.25) && near(c[1], 0.1 * 0.75),
        "{c:?}"
    );
}

#[test]
fn damage_overlay_timing() {
    let reg = registry();
    let me = EntityId(3);
    let h = health(80.0, 100.0, &[]);
    let mut fx = HealthFx::default();
    // Own attacks and tiny ones are ignored.
    fx.attacked(
        &[
            RecentAttack {
                damage: 20.0,
                attacker: Some(me),
            },
            RecentAttack {
                damage: 0.005,
                attacker: None,
            },
        ],
        me,
        100.0,
    );
    fx.tick(&h, &reg, DT);
    assert_eq!(fx.damage_overlay_alpha(&h), 0.0);
    // 20 damage on 100 vitality: timer 0.2, intensity 1, pulse 1 s.
    fx.attacked(
        &[RecentAttack {
            damage: 20.0,
            attacker: None,
        }],
        me,
        100.0,
    );
    assert!(near(fx.overlay_timer(), 0.2));
    fx.tick(&h, &reg, DT);
    let alpha = fx.damage_overlay_alpha(&h);
    assert!(near(alpha, 0.5 * (1.0 - DT) * (1.0 - 0.1 * DT)), "{alpha}");
    // The pulse ends after one second; the overlay timer after 0.2 s.
    for _ in 0..60 {
        fx.tick(&h, &reg, DT);
    }
    assert_eq!(fx.damage_overlay_alpha(&h), 0.0);
    assert_eq!(fx.overlay_timer(), 0.0);
    // Below 10 % vitality: 1 − V / M × 10, at least the overlay timer.
    let low = health(5.0, 100.0, &[]);
    assert!(near(fx.damage_overlay_alpha(&low), 0.5));
    fx.attacked(
        &[RecentAttack {
            damage: 80.0,
            attacker: None,
        }],
        me,
        100.0,
    );
    assert!(near(fx.damage_overlay_alpha(&low), 0.8));
}

#[test]
fn overlay_multipliers() {
    let reg = registry();
    let veil = reg.get("veil").expect("veil");
    assert!(near(overlay_multiplier(veil, 4.0), 0.4), "linear: s / max");
    let shade = reg.get("shade").expect("shade");
    assert!(near(overlay_multiplier(shade, 10.0), 0.4));
    assert!(near(overlay_multiplier(shade, 25.0), 0.9));
    assert_eq!(overlay_multiplier(shade, 0.0), 0.0, "no active effect");
    // The builder resolves the texture and stretches it over the screen.
    let mut fx = HealthFx::default();
    let h = health(100.0, 100.0, &[("shade", 10.0)]);
    fx.tick(&h, &reg, DT);
    let mut b = ScreenFxBuilder::new(
        Box::new(|raw: &str| Some(PathBuf::from(format!("/install/{raw}")))),
        Some("Content/UI/damage.png"),
    );
    let built = b.build(&fx, &h, &reg, true);
    assert_eq!(built.overlays.len(), 1, "no damage overlay at full health");
    assert_eq!(
        built.overlays[0].texture.as_ref(),
        Path::new("/install/Content/UI/shade.png")
    );
    assert!(near(built.overlays[0].alpha, 0.4));
}

#[test]
fn sheet_frames_advance_with_time() {
    let sprite = OverlaySprite {
        texture: Arc::from(Path::new("x.png")),
        source: None,
        columns: 4,
        rows: 2,
        frames: 7,
        anim_speed: 2.0,
    };
    let r = [0.0, 0.0, 1024.0, 512.0];
    assert_eq!(sheet_frame(r, &sprite, 0.0), [0.0, 0.0, 256.0, 256.0]);
    assert_eq!(sheet_frame(r, &sprite, 2.6), [256.0, 256.0, 256.0, 256.0]);
    // Frame 7 wraps to 0 (one empty frame).
    assert_eq!(sheet_frame(r, &sprite, 3.5), [0.0, 0.0, 256.0, 256.0]);
}

#[test]
fn los_colour_flashes_red_with_the_ambient_luminance() {
    let ambient = [0.2, 0.3, 0.4, 1.0];
    assert_eq!(los_color(ambient, 0.0), ambient);
    let c = los_color(ambient, 2.0);
    let (_, l, _) = to_hls(c);
    let (_, la, _) = to_hls(ambient);
    assert!(near(l, la), "{c:?}");
    assert!(c[0] > c[2], "toward red: {c:?}");
}
