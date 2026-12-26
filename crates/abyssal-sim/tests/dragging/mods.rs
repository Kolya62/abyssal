// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The places where mods have a say in what happens to characters (`docs/specs/lua-mods.md` §4, §5).

use std::sync::Mutex;

use abyssal_sim::sim::characters::health::{AttackAffliction, AttackResult, DamageTarget};
use abyssal_sim::sim::scripting::{Arg, Args, Method, ModHost, Mods};
use bevy_ecs::world::World;

use super::*;

type Before = fn(&mut Args) -> Option<Arg>;

/// A mod with one patch; it remembers what was called.
struct Patch {
    of: &'static str,
    before: Before,
    calls: Mutex<Vec<String>>,
}

impl ModHost for Patch {
    fn hears(&self, _: &World, _: &str) -> bool {
        false
    }
    fn event(&self, _: &mut World, _: &str, _: Vec<Arg>) -> Arg {
        Arg::Nil
    }
    fn patched(&self, _: &World, _: &str, method: &str) -> bool {
        method == self.of
    }
    fn before(&self, _: &mut World, method: Method, _: Arg, args: &mut Args) -> Option<Arg> {
        let mut calls = self.calls.lock().expect("calls");
        calls.push(format!("before {}", method.name));
        (self.before)(args)
    }
    fn after(&self, _: &mut World, method: Method, _: Arg, _: &Args, _: Arg) -> Option<Arg> {
        let mut calls = self.calls.lock().expect("calls");
        calls.push(format!("after {}", method.name));
        None
    }
}

fn patch(sim: &mut Simulation, of: &'static str, before: Before) -> Arc<Patch> {
    let calls = Mutex::default();
    let patch = Arc::new(Patch { of, before, calls });
    sim.world_mut().insert_resource(Mods(patch.clone()));
    patch
}

fn calls(patch: &Patch) -> Vec<String> {
    std::mem::take(&mut *patch.calls.lock().expect("calls"))
}

/// Hits somebody with 10 of an affliction; how much of it they have then.
fn hit(sim: &mut Simulation, who: EntityId) -> (AttackResult, f32) {
    let index = { sim.affliction_prefabs() }.and_then(|r| r.index("internaldamage"));
    let index = index.expect("affliction");
    let blow = [AttackAffliction::new(index, 10.0)];
    let result = sim.damage_character(who, DamageTarget::Limb(0), &blow, 0.0, 1.0, None);
    (result.expect("a result"), strength(sim, who, index))
}

fn strength(sim: &Simulation, who: EntityId, affliction: usize) -> f32 {
    let health = sim.character_health(who).expect("health");
    let same = health.afflictions().filter(|(a, _)| a.prefab == affliction);
    same.map(|(a, _)| a.strength).sum()
}

fn set(args: &mut Args, name: &str, value: Arg) {
    let arg = args.iter_mut().find(|(n, _)| *n == name);
    arg.expect("an argument of this name").1 = value;
}

/// Doubles the afflictions of an argument.
fn double(args: &mut Args, name: &str) {
    for (n, arg) in args {
        if let Arg::Afflictions(all) | Arg::AttackResult(all, _) = arg
            && *n == name
        {
            all.iter_mut().for_each(|(_, s)| *s *= 2.0);
        }
    }
}

fn wounded(of: &'static str, before: Before) -> (f32, Vec<String>) {
    let chars = characters(true);
    let mut sim = room();
    let who = walker(&mut sim, &chars, 0.0, false, false);
    let patch = patch(&mut sim, of, before);
    let (result, strength) = hit(&mut sim, who);
    // Whoever hits is told what the hit is worth, whatever mods make of it.
    assert_eq!(result.afflictions.len(), 1);
    (strength, calls(&patch))
}

#[test]
fn mods_have_a_say_in_a_hit() {
    let (untouched, asked) = wounded("nothing", |_| None);
    assert!((untouched - 10.0).abs() < 1e-3, "{untouched}");
    assert!(asked.is_empty());

    let (left_out, asked) = wounded("DamageLimb", |_| Some(Arg::Nil));
    assert_eq!(
        (left_out, asked),
        (0.0, vec!["before DamageLimb".to_owned()])
    );

    let (weaker, asked) = wounded("DamageLimb", |args| {
        set(args, "damageMultiplier", Arg::Number(0.5));
        None
    });
    assert!((weaker - 5.0).abs() < 1e-3, "{weaker}");
    assert_eq!(asked, ["before DamageLimb", "after DamageLimb"]);

    let (more, _) = wounded("DamageLimb", |args| {
        double(args, "afflictions");
        None
    });
    assert!((more - 20.0).abs() < 1e-3, "{more}");
}

#[test]
fn mods_have_a_say_in_what_a_hit_does_to_the_health() {
    let (kept, asked) = wounded("ApplyDamage", |_| Some(Arg::Nil));
    assert_eq!((kept, asked), (0.0, vec!["before ApplyDamage".to_owned()]));

    let (more, asked) = wounded("ApplyDamage", |args| {
        double(args, "attackResult");
        None
    });
    assert!((more - 20.0).abs() < 1e-3, "{more}");
    assert_eq!(asked, ["before ApplyDamage", "after ApplyDamage"]);

    // A list without anything: C# cannot say what it is a list of.
    let (none, _) = wounded("ApplyDamage", |args| {
        set(args, "attackResult", Arg::Things(Vec::new()));
        None
    });
    assert!(none.abs() < 1e-3, "{none}");
}

#[test]
fn a_mod_can_keep_somebody_dead() {
    let chars = characters(true);
    let mut sim = room();
    let who = walker(&mut sim, &chars, 0.0, false, false);
    let patch = patch(&mut sim, "Revive", |_| Some(Arg::Nil));
    assert!(!sim.revive_character(who, true));
    assert_eq!(calls(&patch), ["before Revive"]);
    patch_nothing(&mut sim);
    assert!(sim.revive_character(who, true));
}

fn patch_nothing(sim: &mut Simulation) {
    sim.world_mut().remove_resource::<Mods>();
}
