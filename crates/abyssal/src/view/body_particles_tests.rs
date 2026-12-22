// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The rules of `docs/specs/particles.md` §9.1 and §9.2 on hand-written
//! prefabs.

use std::path::PathBuf;

use abyssal_content::prefabs::particles::{ParticleFile, ParticlePrefabs};
use abyssal_xml::Document;

use super::*;

const NAMES: [(&str, &str); 9] = [
    ("spark", "Both"),
    ("scale", "Both"),
    ("airblood", "Air"),
    ("waterblood", "Water"),
    ("blooddrop", "Air"),
    ("gib", "Both"),
    ("heavygib", "Both"),
    ("bubbles", "Water"),
    ("watersplash", "Air"),
];

fn system() -> ParticleSystem {
    let body: String = NAMES
        .iter()
        .map(|(n, target)| {
            format!(
                r#"<{n} lifetime="10" drawtarget="{target}"><sprite texture="a.png" sourcerect="0,0,8,8"/></{n}>"#
            )
        })
        .collect();
    let doc = Document::parse(&format!("<particles>{body}</particles>")).expect("fixture");
    let none = |_: &str| -> Option<PathBuf> { None };
    let prefabs = ParticlePrefabs::build(&[ParticleFile {
        root: &doc.root,
        priority: 0,
        resolve: &none,
    }]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    ParticleSystem::new(prefabs, 1000, 1)
}

fn env() -> Env {
    Env {
        view: [-100_000.0, 100_000.0, 200_000.0, 200_000.0],
        ..Env::default()
    }
}

fn kind() -> Kind {
    let doc = Document::parse(
        r#"<Character bleedparticlemultiplier="2">
          <DamageEmitter particle="spark" particleamount="10"/>
          <BloodEmitter particle="airblood" particleamount="10" scalemin="1" scalemax="2"/>
          <BloodEmitter particle="waterblood" particleamount="10" scalemin="2" scalemax="4"/>
          <GibEmitter particle="gib" particleamount="20"/>
        </Character>"#,
    )
    .expect("fixture");
    Kind::read(&doc.root)
}

fn part_at(wet: bool) -> Part {
    Part {
        at: [0.0; 2],
        velocity: [1.0, -2.0],
        wet,
        mass: 5.0,
        radius: 0.1,
        enabled: true,
    }
}

fn look(damage: f32, bleeding: f32) -> HitLook {
    HitLook {
        limb: 0,
        damage,
        bleeding,
        damage_factor: 1.0,
        bleeding_factor: 1.0,
        particle: None,
    }
}

fn count(s: &ParticleSystem, name: &str) -> usize {
    let i = s.prefabs().index(name);
    s.live().filter(|p| Some(p.prefab) == i).count()
}

fn after_hit(l: &HitLook, wet: bool) -> ParticleSystem {
    let mut s = system();
    let mut body = Body::default();
    hit(&mut s, &env(), &kind(), &mut body, l, &part_at(wet), None);
    s
}

#[test]
fn hits_show_up_to_the_full_amount() {
    for (damage, sparks) in [(0.9, 0), (1.0, 2), (2.5, 5), (50.0, 10)] {
        assert_eq!(
            count(&after_hit(&look(damage, 0.0), false), "spark"),
            sparks
        );
    }
}

#[test]
fn blood_is_for_air_or_water() {
    let s = after_hit(&look(0.0, 5.0), false);
    assert_eq!((count(&s, "airblood"), count(&s, "waterblood")), (10, 0));
    let s = after_hit(&look(0.0, 5.0), true);
    assert_eq!((count(&s, "airblood"), count(&s, "waterblood")), (0, 10));
}

/// Armour changes the amount and the particle.
#[test]
fn armour_shows_its_own_particle() {
    let mut l = look(5.0, 0.0);
    l.damage_factor = 0.5;
    l.particle = Some("scale".to_owned());
    let s = after_hit(&l, false);
    assert_eq!((count(&s, "spark"), count(&s, "scale")), (0, 5));
}

/// A worst wound (here half the maximum with factor 2) drips every half
/// second, a slight one every two; drops in air are twice as big and fly
/// with the limb.
#[test]
fn wounds_drip_by_their_severity() {
    let mut s = system();
    let w = |strength| BleedingWound {
        character: EntityId(1),
        limb_health: None,
        strength,
        max: 100.0,
    };
    let next = bleed(
        &mut s,
        &env(),
        &kind(),
        &w(50.0),
        &part_at(false),
        false,
        None,
    );
    assert!((next - 0.5).abs() < 1e-5);
    let p = s.live().next().expect("a drop");
    assert_eq!(p.velocity, [100.0, -200.0]);
    assert!((p.size[0] - 4.0).abs() < 1e-5, "{:?}", p.size);
    let mut s = system();
    let next = bleed(
        &mut s,
        &env(),
        &kind(),
        &w(0.001),
        &part_at(true),
        true,
        None,
    );
    assert!((next - 2.0).abs() < 1e-3);
    assert_eq!(count(&s, "waterblood"), 1);
}

#[test]
fn an_implosion_throws_blood_and_gibs() {
    let mut s = system();
    implode(&mut s, &env(), [0.0; 2], true);
    let all = ["waterblood", "bubbles", "gib", "heavygib"].map(|n| count(&s, n));
    assert_eq!(all, [10, 10, 10, 30]);
    let mut s = system();
    implode(&mut s, &env(), [0.0; 2], false);
    assert_eq!(count(&s, "bubbles"), 0);
}

#[test]
fn splashes_grow_with_the_speed() {
    let mut s = system();
    limb_splash(&mut s, &env(), [0.0; 2], [0.0, -5.5], None);
    assert_eq!((count(&s, "watersplash"), count(&s, "bubbles")), (5, 2));
    let mut s = system();
    limb_splash(&mut s, &env(), [0.0; 2], [0.0, 6.0], None);
    assert_eq!(count(&s, "bubbles"), 1, "none follow a limb that comes out");
    let mut s = system();
    item_splash(&mut s, &env(), [0.0; 2], [0.0, -8.0], 100.0, None);
    assert_eq!((count(&s, "watersplash"), count(&s, "bubbles")), (8, 1));
    let p = s.live().next().expect("a splash");
    assert_eq!(p.size[0], 4.0, "the largest");
}

/// Just out of the water a limb drips ten times as much.
#[test]
fn limbs_dry() {
    assert!((drip_rate(1.0, 2.0) - 100.0).abs() < 1e-4);
    assert!((drip_rate(0.5, 2.0) - 5.0).abs() < 1e-4);
    assert_eq!(drip_rate(-0.1, 2.0), 0.0);
}
