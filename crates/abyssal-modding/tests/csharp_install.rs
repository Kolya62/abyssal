// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! C# mods in a round. Needs the game (`ABYSSAL_GAME_DIR`), the mods (`ABYSSAL_TEST_MODS_DIR`), .NET 8 (`DOTNET_ROOT` or
//! that of the system) and the built assemblies of `compat/` in `ABYSSAL_COMPAT_DIR`.
//!
//! Rules: `docs/adr/0037-how-csharp-mods-run.md`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use abyssal_content::ContentPackage;
use abyssal_dotnet::{Runtime, with_answers};
use abyssal_modding::csharp::{self, Answers, Dotnet, Package, Settings};
use abyssal_platform::GameInstall;
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::health::{AttackAffliction, DamageTarget};
use abyssal_sim::sim::{EntityOrder, Simulation, scripting};
use abyssal_world::flow::JobContext;
use abyssal_world::round::round_content_of;
use abyssal_world::round::test_round::{TestSetup, build_test_round};

struct Net(Runtime);

impl Dotnet for Net {
    fn request(&self, bytes: &[u8], answers: Answers) -> Vec<u8> {
        with_answers(answers, || self.0.request(bytes))
    }
}

fn run(sim: &mut Simulation, seconds: f64) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.tick();
        csharp::update(sim.world_mut(), 1.0 / 60.0, false);
    }
}

/// What the mods have written, each line once; the errors.
fn said(sim: &mut Simulation) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let lines = csharp::take_lines(sim.world_mut());
    let mut errors = Vec::new();
    for line in lines {
        if seen.insert(line.text.clone()) {
            eprintln!("{} {}", if line.error { "!" } else { " " }, line.text);
            if line.error {
                errors.push(line.text);
            }
        }
    }
    errors
}

fn all_of(sim: &Simulation, of: EntityId) -> Vec<String> {
    let world = sim.world();
    let registry = world.resource::<abyssal_sim::sim::characters::health::AfflictionRegistry>();
    let health = sim.character_health(of).unwrap();
    let mut all: Vec<_> = { health.afflictions() }
        .map(|(a, _)| {
            format!(
                "{} {:.1}",
                registry.0.prefabs[a.prefab].identifier, a.strength
            )
        })
        .collect();
    all.sort();
    all
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR, ABYSSAL_TEST_MODS_DIR, .NET 8 and ABYSSAL_COMPAT_DIR"]
fn neurotrauma() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let mods = std::env::var_os("ABYSSAL_TEST_MODS_DIR").expect("set ABYSSAL_TEST_MODS_DIR");
    let compat = PathBuf::from(std::env::var_os("ABYSSAL_COMPAT_DIR").expect("ABYSSAL_COMPAT_DIR"));
    let found = abyssal_content::discover(&install, None, &[mods.into()]).packages;
    let wanted = |p: &&ContentPackage| p.dir.ends_with("3744761298");
    let package = found.iter().find(wanted).expect("Neurotrauma CS").clone();
    let enabled = vec![found.first().unwrap().clone(), package.clone()];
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

    let started = Instant::now();
    run(sim, 10.0);
    eprintln!("ten seconds without mods in {:?}", started.elapsed());

    let runtime = abyssal_dotnet::find(Path::new("/nowhere"), None).expect("a .NET 8 runtime");
    let dotnet = Arc::new(Net(Runtime::start(&runtime, &compat).unwrap()));
    let library = package.dir.join("bin/Client/Linux/Neurotrauma.dll");
    let of = |p: &ContentPackage, libraries| Package {
        name: p.name.clone(),
        root: p.dir.clone(),
        workshop_id: p.workshop_id,
        version: String::new(),
        libraries,
        plugin: Vec::new(),
    };
    let data = std::env::temp_dir().join(format!("abyssal-csharp-{}", std::process::id()));
    let settings = Settings {
        packages: vec![of(&enabled[0], Vec::new()), of(&enabled[1], vec![library])],
        data: data.clone(),
        language: "English".to_owned(),
        ..Settings::default()
    };
    let started = Instant::now();
    csharp::start(sim.world_mut(), dotnet, settings);
    eprintln!("started in {:?}", started.elapsed());
    let mut errors = said(sim);

    let people = sim.world().resource::<EntityOrder>().characters.clone();
    let id = |e| scripting::id_of(sim.world(), e).unwrap();
    let (healthy, shot) = (id(people[0]), id(people[1]));
    run(sim, 5.0);
    errors.extend(said(sim));
    eprintln!("healthy: {}", all_of(sim, healthy).join(", "));
    // A bullet into the chest.
    let gunshot = {
        let registry = sim
            .world()
            .resource::<abyssal_sim::sim::characters::health::AfflictionRegistry>();
        registry
            .0
            .prefabs
            .iter()
            .position(|p| p.identifier == "gunshotwound")
            .unwrap()
    };
    let torso = scripting::limb_of_kind(sim.world(), people[1], 12).unwrap_or(0);
    let hit = [AttackAffliction::new(gunshot, 40.0)];
    sim.damage_character(shot, DamageTarget::Limb(torso), &hit, 0.0, 1.0, None);
    let started = Instant::now();
    run(sim, 10.0);
    eprintln!("ten seconds of the round in {:?}", started.elapsed());
    errors.extend(said(sim));
    eprintln!("shot: {}", all_of(sim, shot).join(", "));
    csharp::stop(sim.world_mut());
    let _ = std::fs::remove_dir_all(data);
    assert!(
        errors.iter().all(|e| !e.contains("C# ERROR")),
        "{errors:#?}"
    );
}
