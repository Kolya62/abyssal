// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Unit tests of `status-effects.md` §5.5 (intervals), §6.4 (modified),
//! §6.5 (stacked speed multiplier) and the f32 timer counts of §8.2.

use std::sync::Arc;

use abyssal_content::status_effects::{AcceptAll, parse_status_effect};
use abyssal_xml::Document;
use bevy_ecs::prelude::World;

use super::apply::{gate, modified};
use super::{EffectRef, EffectStates, SpeedStack, StateKey};

const STEP: f32 = crate::sim::clock::STEP as f32;

fn effect(xml: &str) -> EffectRef {
    let el = Document::parse(xml).expect("fixture").root;
    let (def, _) = parse_status_effect(&el, &AcceptAll, false);
    EffectRef {
        def: Arc::new(def),
        key: StateKey::External(1),
    }
}

/// Attempts between successful applications with an interval: the gate,
/// and after a pass the timer reset of the core apply.
fn fire_gaps(interval: &str, attempts: usize) -> Vec<usize> {
    let mut world = World::new();
    world.insert_resource(EffectStates::default());
    let e = world.spawn_empty().id();
    let eff = effect(&format!(
        r#"<StatusEffect target="This" interval="{interval}" Condition="-1"/>"#
    ));
    let mut last = None;
    let mut gaps = Vec::new();
    for n in 0..attempts {
        if gate(&mut world, &eff, Some(e), STEP) {
            super::apply::with_state(&mut world, eff.key, |s| {
                let map = s.intervals.get_or_insert_with(Vec::new);
                map.retain(|(x, _)| *x != e);
                map.push((e, eff.def.interval));
            });
            if let Some(l) = last {
                gaps.push(n - l);
            }
            last = Some(n);
        }
    }
    gaps
}

#[test]
fn interval_counts_follow_f32_arithmetic() {
    assert!(fire_gaps("0.2", 100).iter().all(|&g| g == 13));
    assert!(fire_gaps("0.5", 200).iter().all(|&g| g == 30));
    assert!(fire_gaps("1", 300).iter().all(|&g| g == 61));
}

#[test]
fn randomized_initial_interval_only_for_the_first_entity() {
    let mut world = World::new();
    world.insert_resource(EffectStates::default());
    let a = world.spawn_empty().id();
    let b = world.spawn_empty().id();
    let eff = effect(
        r#"<StatusEffect target="This" interval="1" randomizeinitialinterval="true" Condition="-1"/>"#,
    );
    assert!(!gate(&mut world, &eff, Some(a), STEP), "first entity waits");
    assert!(gate(&mut world, &eff, Some(b), STEP), "later entities go");
}

#[test]
fn modified_values() {
    let add = effect(r#"<StatusEffect target="This" Condition="-1"/>"#);
    assert_eq!(modified(&add.def, 10.0, -1.0, 0.5), 9.5);
    let set = effect(r#"<StatusEffect target="This" Condition="3" setvalue="true"/>"#);
    assert_eq!(modified(&set.def, 10.0, 3.0, 0.5), 3.0);
    let per = effect(r#"<StatusEffect target="This" Condition="-2" disabledeltatime="true"/>"#);
    assert_eq!(modified(&per.def, 10.0, -2.0, 0.5), 8.0);
    // An int property with +1/s per tick never changes (truncation).
    let v = modified(&add.def, 5.0, 1.0, STEP) as i32;
    assert_eq!(v, 5);
}

#[test]
fn speed_multipliers_stack() {
    let mut s = SpeedStack::default();
    s.push(1.2);
    s.push(0.5);
    s.push(1.1);
    assert!((s.resolve() - 0.7).abs() < 1e-6);
    assert_eq!(s.resolve(), 1.0, "reset after each movement update");
    s.push(0.1);
    s.push(0.2);
    assert!((s.resolve() - 0.1).abs() < 1e-6);
}

#[test]
fn duration_timers_count_ticks_in_f32() {
    let ticks = |d: f32| {
        let mut t = d;
        let mut n = 0;
        loop {
            n += 1;
            t -= STEP;
            if t <= 0.0 {
                return n;
            }
        }
    };
    assert_eq!(ticks(1.0), 61);
    assert_eq!(ticks(4.0), 241);
    assert_eq!(ticks(20.0), 1201);
    assert_eq!(ticks(0.25), 16);
    assert_eq!(ticks(0.3), 18);
}
