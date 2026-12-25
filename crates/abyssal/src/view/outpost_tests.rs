// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Fire, power and air of a generated outpost with a submarine docked to
//! it, headless on the install.
//! Run with `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal --bin abyssal
//! outpost_tests -- --ignored --nocapture`.

use abyssal_core::collections::HashMap;
use std::path::Path;

use abyssal_config::Settings;
use abyssal_platform::GameInstall;
use abyssal_sim::EntityId;
use abyssal_sim::sim::power::{PowerNet, Role};
use abyssal_sim::sim::{EntityOrder, GameId, HullState, SubIndex};
use abyssal_world::flow::JobContext;
use abyssal_world::round::outpost::OutpostOptions;
use abyssal_world::round::test_round::build_test_round;
use abyssal_world::round::{BuiltRound, TestSetup};

use super::particles::ParticleSystem;
use super::particles::fire::{FireEmitter, FireHull};

fn load() -> crate::play::Content {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    crate::play::load_content(&install, &Settings::default()).expect("content")
}

/// Humpback, its reactor off, alone or docked to an outpost.
fn round(content: &crate::play::Content, docked: bool) -> BuiltRound {
    let sub = super::viewer::find_sub(&content.install_root, Path::new("Humpback"));
    let setup = TestSetup {
        sub: sub.expect("a submarine"),
        reactor_on: false,
        supplies: None,
        supplies_seed: None,
        start_item_set: String::new(),
        unsynced_seed: 3,
        outpost: docked.then(|| OutpostOptions {
            seed: 1,
            params: None,
            location_type: "outpost".to_owned(),
        }),
        level: None,
    };
    let rc = crate::play::flow::round_content(content, &Settings::default());
    build_test_round(&rc, setup, &JobContext::detached()).expect("a round")
}

/// The outpost's rooms, the widest first.
fn rooms(round: &BuiltRound, outpost: usize) -> Vec<(EntityId, abyssal_sim::Rect)> {
    let world = round.sim.world();
    let hulls = &world.resource::<EntityOrder>().hulls;
    let mut out: Vec<_> = hulls
        .iter()
        .filter_map(|&h| Some((world.get::<GameId>(h)?.0, world.get::<HullState>(h)?)))
        .filter(|(_, h)| h.sub == outpost)
        .map(|(id, h)| (id, h.rect))
        .collect();
    out.sort_by_key(|(_, r)| -r.w);
    out
}

fn outpost_of(round: &BuiltRound) -> usize {
    let main = round.info.main_sub;
    let docked = round.sim.docked_to(main);
    docked.first().copied().expect("docked to the outpost")
}

/// A fire in an outpost grows and spreads, burns who stands in it, throws
/// flames and smoke, lights the room and eats its air.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn an_outpost_burns() {
    let content = load();
    let mut round = round(&content, true);
    let outpost = outpost_of(&round);
    let (room, rect) = rooms(&round, outpost)[0];
    let origin = round.sim.physics().submarine_world_position(outpost);
    let origin = origin.expect("the outpost");
    let floor = [
        origin[0] + rect.x as f32 + rect.w as f32 / 2.0,
        origin[1] + (rect.y - rect.h) as f32,
    ];
    let at = [floor[0], floor[1] + 60.0];
    let victim = round
        .sim
        .spawn_human(&content.characters, [at[0], floor[1] + 100.0])
        .expect("a human");
    for _ in 0..120 {
        round.sim.tick();
    }
    let vitality = |r: &BuiltRound| {
        r.sim
            .character_health(victim)
            .map_or(0.0, |h| h.vitality_read())
    };
    let healthy = vitality(&round);
    let air = round.sim.hull_oxygen_fraction(room).expect("the room");
    // Under the victim, wherever that one went.
    let under = round.sim.npc_position(victim).expect("the victim");
    let fire = round.sim.start_fire([under[0], at[1]], Some([100.0, 40.0]));
    assert!(fire.is_some(), "no fire at {under:?}");
    let first: f32 = round.sim.fires().iter().map(|f| f.size[0]).sum();

    let mut particles = ParticleSystem::new(content.particles.clone(), 10_000, 1);
    let mut visuals = FireEmitter::default();
    let index: HashMap<EntityId, usize> = {
        let hulls = round.sim.snapshot().hulls;
        hulls.iter().enumerate().map(|(i, h)| (h.id, i)).collect()
    };
    let view = [under[0] - 1000.0, under[1] + 1000.0, 2000.0, 2000.0];
    let (mut most, mut widest, mut brightest) = (0usize, 0.0f32, 0.0f32);
    let mut seen: HashMap<String, usize> = HashMap::default();
    for _ in 0..1200 {
        round.sim.tick();
        let fires = round.sim.fires();
        let env = super::viewer::particle_env(&round.sim, view);
        let hull = |f: &abyssal_sim::sim::FireSnapshot| FireHull {
            index: index.get(&f.hull).copied(),
            oxygen_fraction: round.sim.hull_oxygen_fraction(f.hull).unwrap_or(0.0),
        };
        visuals.update(&mut particles, &env, &fires, hull, 1.0 / 60.0);
        particles.update(&env, 1.0 / 60.0, 10_000);
        most = most.max(particles.count());
        widest = widest.max(fires.iter().map(|f| f.size[0]).sum());
        for l in visuals.lights(&fires) {
            brightest = brightest.max(l.range * l.color[3]);
        }
        for i in 0..particles.count() {
            let prefab = particles.particle(i).map(|p| p.prefab);
            if let Some(p) = prefab.and_then(|p| particles.prefabs().prefabs.get(p)) {
                *seen.entry(p.identifier.to_lowercase()).or_default() += 1;
            }
        }
    }
    let after = round.sim.hull_oxygen_fraction(room).expect("the room");
    eprintln!(
        "fire {first:.0} → {widest:.0} px wide, {} now; vitality {healthy:.0} → {:.0}; at most \
         {most} particles {seen:?}; light {brightest:.0}; air {air:.3} → {after:.3}",
        round.sim.fires().len(),
        vitality(&round)
    );
    assert!(widest > first * 1.5, "it did not spread: {widest}");
    assert!(vitality(&round) < healthy - 5.0, "nobody was hurt");
    assert!(seen.contains_key("flame") && seen.contains_key("smoke"));
    assert!(brightest > 200.0, "no light: {brightest}");
    assert!(after < air, "the fire took no air");
}

/// Mean voltage of the devices of submarine `sub` that draw power.
fn mean_voltage(round: &BuiltRound, sub: usize) -> f32 {
    let world = round.sim.world();
    let items = &world.resource::<EntityOrder>().items;
    let own: abyssal_core::collections::HashSet<EntityId> = items
        .iter()
        .filter(|&&e| world.get::<SubIndex>(e).is_some_and(|s| s.0 == sub))
        .filter_map(|&e| Some(world.get::<GameId>(e)?.0))
        .collect();
    let consumers: Vec<f32> = world
        .resource::<PowerNet>()
        .snapshot()
        .iter()
        .filter(|d| own.contains(&d.id) && d.min_voltage > 0.0 && d.charge.is_none())
        .map(|d| d.voltage)
        .collect();
    consumers.iter().sum::<f32>() / consumers.len().max(1) as f32
}

/// The outpost powers a docked submarine whose reactor is off; one alone
/// goes dark once its batteries are empty.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn an_outpost_powers_the_docked_submarine() {
    let content = load();
    let run = |docked: bool| {
        let mut round = round(&content, docked);
        let main = round.info.main_sub;
        // No help from its engineer, who would start the reactor, nor from its own batteries.
        round.sim.set_crew_ai_enabled(false);
        let own: abyssal_core::collections::HashSet<EntityId> = round.records.submarines[main]
            .entities
            .iter()
            .map(|e| e.id)
            .collect();
        let batteries: Vec<(EntityId, usize)> = round
            .sim
            .world()
            .resource::<PowerNet>()
            .snapshot()
            .iter()
            .filter(|d| d.charge.is_some() && own.contains(&d.id))
            .map(|d| (d.id, d.component))
            .collect();
        for _ in 0..600 {
            let mut net = round.sim.world_mut().resource_mut::<PowerNet>();
            for &(id, component) in &batteries {
                if let Some(d) = net.device_of_mut(id, component)
                    && let Role::Battery(b) = &mut d.role
                {
                    b.set_charge(0.0);
                }
            }
            round.sim.tick();
        }
        mean_voltage(&round, main)
    };
    let (docked, alone) = (run(true), run(false));
    eprintln!("mean voltage docked {docked:.2}, alone {alone:.2}");
    assert!(docked > 0.7, "docked {docked}");
    assert!(alone < 0.01, "alone {alone}");
}

/// The outpost's oxygen generators fill its rooms.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn an_outpost_makes_its_air() {
    let content = load();
    let mut round = round(&content, true);
    let outpost = outpost_of(&round);
    let world = round.sim.world_mut();
    let hulls = world.resource::<EntityOrder>().hulls.clone();
    for h in hulls {
        if let Some(mut h) = world.get_mut::<HullState>(h)
            && h.sub == outpost
        {
            h.oxygen = h.volume() * 0.3;
        }
    }
    let mean = |r: &BuiltRound| {
        let all: Vec<f32> = rooms(r, outpost)
            .iter()
            .filter_map(|(id, _)| r.sim.hull_oxygen_fraction(*id))
            .collect();
        all.iter().sum::<f32>() / all.len().max(1) as f32
    };
    let before = mean(&round);
    for _ in 0..3600 {
        round.sim.tick();
    }
    let after = mean(&round);
    eprintln!("oxygen of the outpost {before:.3} → {after:.3} in a minute");
    assert!(after > before + 0.05, "{before} → {after}");
}
