// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The example mod in a round. Needs the game (`ABYSSAL_GAME_DIR`) and the built example
//! (`cargo xtask mod-build mods/example`).
//!
//! Rules: `docs/adr/0036-how-rust-mods-run.md`, `mods/README.md`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::path::Path;
use std::time::Instant;

use abyssal_content::discover;
use abyssal_modding::wasm::{self, Mod, Settings};
use abyssal_platform::GameInstall;
use abyssal_sim::sim::scripting::{self, Property, Target};
use abyssal_sim::sim::{EntityOrder, Simulation};
use abyssal_world::flow::JobContext;
use abyssal_world::round::round_content_of;
use abyssal_world::round::test_round::{TestSetup, build_test_round};

fn run(sim: &mut Simulation, seconds: f64) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.tick();
        wasm::update(sim.world_mut(), 1.0 / 60.0);
    }
}

fn lines(sim: &mut Simulation) -> Vec<String> {
    let lines = wasm::take_lines(sim.world_mut());
    assert!(lines.iter().all(|l| !l.error), "{lines:?}");
    lines.into_iter().map(|l| l.text).collect()
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR and the built example mod"]
fn the_example_mod_in_a_round() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let found = discover(&install, None, &[]).packages;
    let enabled = vec![found.first().unwrap().clone()];
    let (content, _) = round_content_of(&install, &found, &enabled).unwrap();
    let setup = TestSetup {
        sub: install.root.join("Content/Submarines/Humpback.sub"),
        reactor_on: true,
        supplies: None,
        supplies_seed: None,
        start_item_set: String::new(),
        unsynced_seed: 3,
        outpost: None,
        level: None,
    };
    let mut round = build_test_round(&content, setup, &JobContext::detached()).unwrap();
    let sim = &mut round.sim;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/example/target/package");
    assert!(root.is_dir(), "cargo xtask mod-build mods/example");
    let settings = Settings {
        mods: vec![Mod {
            name: "Example mod".to_owned(),
            root,
        }],
        data: std::env::temp_dir().join(format!("abyssal-example-{}", std::process::id())),
        ..Settings::default()
    };
    wasm::start(sim.world_mut(), &settings);
    assert_eq!(lines(sim), ["[Example mod] the example mod runs"]);

    // Somebody bleeds and is asked how they are.
    let world = sim.world_mut();
    let speaker = world.resource::<EntityOrder>().characters[0];
    let bleeding = {
        let registry = world.resource::<abyssal_sim::sim::characters::health::AfflictionRegistry>();
        let mut all = registry.0.prefabs.iter();
        all.position(|p| p.identifier == "bleeding").unwrap()
    };
    scripting::apply_affliction(world, speaker, bleeding, 30.0, Some(0), true);
    scripting::say(world, speaker, "status", 0.0, "", 0.0);
    // One item is nearly worn out.
    let worn = world.resource::<EntityOrder>().items.iter().copied().find(|e| {
        matches!(scripting::read(world, Target::Item(*e), "condition"), Some(Property::Float(c)) if c > 90.0)
    });
    let worn = Target::Item(worn.unwrap());
    assert!(scripting::write(
        world,
        worn,
        "condition",
        Property::Float(10.0)
    ));
    run(sim, 1.0);
    let events = sim.take_chat_events();
    let said: Vec<String> = events.iter().map(|e| format!("{e:?}")).collect();
    assert!(said.iter().any(|t| t.contains("bleeding")), "{said:?}");
    assert!(said.iter().all(|t| !t.contains("status")), "{said:?}");

    // After five seconds the items are looked through on all cores: always the same lines.
    run(sim, 4.2);
    let first = lines(sim);
    assert!(
        first.iter().any(|l| l.contains("nearly worn out")),
        "{first:?}"
    );
    let items = sim.world().resource::<EntityOrder>().items.len();
    let started = Instant::now();
    run(sim, 60.0);
    let second = lines(sim);
    eprintln!(
        "{items} items, {} lines, a minute of the round in {:?}",
        second.len(),
        started.elapsed()
    );
    assert!(
        second.iter().any(|l| l.contains("nearly worn out")),
        "{second:?}"
    );
    wasm::stop(sim.world_mut());
}
