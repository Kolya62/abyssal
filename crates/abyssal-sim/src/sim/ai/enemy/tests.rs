// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Unit tests of the enemy AI rules (docs/specs/ai-enemy.md §23).

use std::sync::Arc;

use abyssal_content::characters::ai::{AttackContext, LimbAttackAi};
use abyssal_physics::Vec2;
use abyssal_xml::Document;

use super::attack::{context_fits, limb_score, root_force};
use super::*;

fn attack(xml: &str) -> LimbAttack {
    let doc = Document::parse(xml).expect("xml");
    let mut errors = Vec::new();
    let ai = LimbAttackAi::read(&doc.root, &mut errors);
    let def = abyssal_content::prefabs::weapons::AttackDef::parse(&doc.root, &mut errors);
    LimbAttack {
        limb: 0,
        ai,
        attack: Arc::new(CompiledAttack {
            def,
            effects: Vec::new(),
            key_base: 0,
        }),
        timer: 0.0,
        running: false,
        cooldown: 0.0,
        secondary: 0.0,
        random_part: 0.0,
        forces_applied: false,
    }
}

/// §2.7: derived sizes of the three monsters.
#[test]
fn derived_sizes() {
    // Crawler: radius 50 × 0.65, height 120 × 0.65 (sim units).
    let c = Sizes::of(0.0, 0.78, 0.325);
    assert!((c.min_gap - 65.0).abs() < 0.01);
    assert!((c.length - 143.0).abs() < 0.01);
    assert_eq!(c.look_ahead, 3.0);
    assert_eq!(c.holes, 1);
    // Hammerhead: 1.6 × 4.6 m → min gap 160, look-ahead 4.45, 2 holes.
    let h = Sizes::of(0.0, 3.0, 0.8);
    assert!((h.min_gap - 160.0).abs() < 0.01);
    assert!((h.look_ahead - 4.45).abs() < 1e-4);
    assert_eq!(h.holes, 2);
}

/// §8.2.1: the contexts table.
#[test]
fn contexts() {
    assert!(context_fits(AttackContext::Any, true, true));
    assert!(context_fits(AttackContext::NotDefined, false, false));
    assert!(context_fits(AttackContext::Water, true, false));
    assert!(!context_fits(AttackContext::Water, false, false));
    assert!(context_fits(AttackContext::Ground, false, true));
    assert!(!context_fits(AttackContext::Ground, true, true));
    assert!(context_fits(AttackContext::Inside, false, true));
    assert!(!context_fits(AttackContext::Inside, false, false));
    assert!(context_fits(AttackContext::Outside, true, false));
    assert!(!context_fits(AttackContext::Outside, true, true));
}

/// §8.3 and §21.1: the crawler in dry engineering, 150 px from a human on
/// the same floor: Jaw 0.895, Jump 20 → Jump.
#[test]
fn crawler_limb_scores() {
    let jaw = attack(
        r#"<attack context="Ground" targettype="Character" range="50" damagerange="50" priority="0"/>"#,
    );
    let jump = attack(
        r#"<attack context="Ground" targettype="Character" range="200" damagerange="100" priority="1"/>"#,
    );
    let limb = [0.0, 0.0];
    let target = [150.0, 0.0];
    let a = limb_score(&jaw, limb, target, false, 1.0 + jaw.ai.priority);
    let b = limb_score(&jump, limb, target, false, 1.0 + jump.ai.priority);
    assert!((a - (1.0 - 100.0 / 950.0)).abs() < 1e-5, "{a}");
    assert_eq!(b, 20.0);
    // On land, a vertical offset beyond the damage range scores 0.
    assert_eq!(limb_score(&jump, limb, [150.0, 120.0], false, 2.0), 0.0);
    // In water the vertical limit does not apply.
    assert_eq!(limb_score(&jump, limb, [100.0, 120.0], true, 2.0), 20.0);
    // Beyond max(range × 3, 1000) → 0.
    assert_eq!(limb_score(&jaw, limb, [1001.0, 0.0], true, 1.0), 0.0);
    // `priorityignoresdistance` out of range keeps b.
    let far = attack(r#"<attack range="50" priority="2" priorityignoresdistance="true"/>"#);
    assert_eq!(limb_score(&far, limb, [500.0, 0.0], true, 3.0), 3.0);
}

/// §21.2: dry airlock, all three mudraptor limbs in range → HeadArmor.
#[test]
fn mudraptor_limb_scores() {
    let jaw = attack(r#"<attack range="100" damagerange="100" priority="1.25"/>"#);
    let head = attack(r#"<attack range="100" damagerange="80" priority="2"/>"#);
    let foot = attack(r#"<attack range="100" damagerange="50" priority="0.75"/>"#);
    let s = |a: &LimbAttack| limb_score(a, [0.0, 0.0], [80.0, 0.0], false, 1.0 + a.ai.priority);
    assert_eq!((s(&head), s(&jaw), s(&foot)), (30.0, 22.5, 17.5));
}

/// §9.4: the root force Bézier (crawler jump: (0,25)/(10,50)/(10,−50)).
#[test]
fn root_force_curve() {
    let a = attack(
        r#"<attack rootforceworldstart="0,25" rootforceworldmiddle="10,50" rootforceworldend="10,-50" roottransitioneasing="Smooth"/>"#,
    );
    assert_eq!(root_force(&a.ai, 0.0), [0.0, 25.0]);
    assert_eq!(root_force(&a.ai, 1.0), [10.0, -50.0]);
    let mid = root_force(&a.ai, 0.5);
    assert!(
        (mid[0] - 7.5).abs() < 1e-5 && (mid[1] - 18.75).abs() < 1e-5,
        "{mid:?}"
    );
    assert!(a.ai.root_motion());
}

/// §9.3: two unsynced draws even with factor 0; the random part spans
/// ±c·f.
#[test]
fn cooldown_draws() {
    let mut world = World::new();
    world.insert_resource(Unsynced(abyssal_core::random::MtRandom::from_u32(7)));
    let mut a =
        attack(r#"<attack cooldown="3" secondarycooldown="1" cooldownrandomfactor="0.25"/>"#);
    attack::start_cooldown(&mut world, &mut a);
    assert!(a.cooldown >= 2.25 && a.cooldown <= 3.75, "{}", a.cooldown);
    assert!(a.secondary >= 0.75 && a.secondary <= 1.25);
    assert!((a.cooldown - 3.0 - a.random_part).abs() < 1e-6);
    // Factor 0: exact values, and the stream still advances by two draws.
    let mut b = attack(r#"<attack cooldown="5"/>"#);
    let mut w2 = World::new();
    w2.insert_resource(Unsynced(abyssal_core::random::MtRandom::from_u32(7)));
    attack::start_cooldown(&mut w2, &mut b);
    assert_eq!(b.cooldown, 5.0);
    let next_a = value(&mut world);
    let next_b = value(&mut w2);
    assert_eq!(next_a, next_b, "both consumed two draws");
}

/// §16.3: separation, centre seeking and cohesion with three members.
#[test]
fn swarm_steering() {
    let tm = Vec2::new(1.0, 0.0);
    // Too close to the nearest member: away from it.
    let v = swarm::steering(
        [0.0, 0.0],
        &[([0.0, 0.0], tm), ([50.0, 0.0], tm), ([500.0, 0.0], tm)],
        200.0,
        1000.0,
        0.0,
    );
    assert!(
        (v.x + 0.5).abs() < 1e-6 && v.y == 0.0,
        "half a metre: {v:?}"
    );
    // Exactly on top.
    let v = swarm::steering(
        [0.0, 0.0],
        &[([0.0, 0.0], tm), ([0.0, 0.0], tm)],
        200.0,
        1000.0,
        0.0,
    );
    assert!(v.x > 0.0 || v == Vec2::ZERO);
    // Far from the centre: seek it with weight (d − max) / 10, in metres.
    let v = swarm::steering(
        [0.0, 0.0],
        &[
            ([0.0, 0.0], Vec2::ZERO),
            ([3000.0, 0.0], Vec2::ZERO),
            ([3300.0, 0.0], Vec2::ZERO),
        ],
        200.0,
        1000.0,
        0.0,
    );
    assert!((v.x - 1.1).abs() < 1e-5, "{v:?}");
    // Cohesion adds the average target movement × cohesion.
    let v = swarm::steering(
        [0.0, 0.0],
        &[([0.0, 0.0], tm), ([300.0, 0.0], tm), ([600.0, 0.0], tm)],
        200.0,
        1000.0,
        0.05,
    );
    assert!((v.x - 0.05).abs() < 1e-6, "{v:?}");
}

/// §2.6: capabilities from the crawler's attacks.
#[test]
fn capabilities_flags() {
    let limbs = [
        attack(r#"<attack targettype="Character" range="50"/>"#),
        attack(r#"<attack targettype="Structure" structuredamage="35" itemdamage="10"/>"#),
    ];
    let caps = |limbs: &[LimbAttack]| capabilities(limbs, |_| false, false);
    let c = caps(&limbs);
    assert!(c.walls && c.doors && c.items && c.characters);
    let only_bite = caps(&limbs[..1]);
    assert!(!only_bite.walls && !only_bite.doors && only_bite.characters);
    // A latch onto subs grants wall attacks (§2.6); a severed limb counts
    // for nothing.
    assert!(capabilities(&limbs[..1], |_| false, true).walls);
    assert!(!capabilities(&limbs, |_| true, false).characters);
}
