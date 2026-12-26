// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Plugins of the game's own system in a round: every package with one in `ABYSSAL_TEST_MODS_DIR` runs on a
//! submarine of its own, and what goes wrong is listed. Needs the game (`ABYSSAL_GAME_DIR`), .NET 8 (`DOTNET_ROOT` or
//! that of the system) and the built assemblies of `compat/` in `ABYSSAL_COMPAT_DIR`.
//!
//! Rules: `docs/specs/plugins.md`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::{ContentPackage, plugin_files};
use abyssal_dotnet::{Runtime, with_answers};
use abyssal_modding::csharp::{self, Answers, Dotnet, Package, Screen, Settings, drawing};
use abyssal_platform::GameInstall;
use abyssal_sim::EntityId;
use abyssal_sim::sim::{EntityOrder, GameId, Simulation, mod_components, scripting};
use abyssal_world::flow::JobContext;
use abyssal_world::round::round_content_of;
use abyssal_world::round::test_round::{TestLevel, TestSetup, build_test_round};

struct Net(Runtime);

impl Dotnet for Net {
    fn request(&self, bytes: &[u8], answers: Answers) -> Vec<u8> {
        with_answers(answers, || self.0.request(bytes))
    }
}

/// The largest submarine of a package that players use.
fn submarine_of(package: &ContentPackage) -> Option<PathBuf> {
    let files = std::fs::read_dir(&package.dir).ok()?.flatten();
    let subs = { files.map(|f| f.path()) }.filter(|p| p.extension().is_some_and(|e| e == "sub"));
    subs.max_by_key(|p| std::fs::metadata(p).map_or(0, |m| m.len()))
}

fn round(
    install: &GameInstall,
    found: &[ContentPackage],
    package: &ContentPackage,
) -> (Simulation, Arc<CharacterPrefabs>) {
    let enabled = vec![found.first().unwrap().clone(), package.clone()];
    let (content, _) = round_content_of(install, found, &enabled).unwrap();
    let vanilla = install.root.join("Content/Submarines/Humpback.sub");
    let setup = TestSetup {
        sub: submarine_of(package).unwrap_or(vanilla),
        reactor_on: true,
        supplies: None,
        supplies_seed: None,
        start_item_set: String::new(),
        unsynced_seed: 3,
        outpost: None,
        level: Some(TestLevel {
            seed: "plugins".to_owned(),
            ..TestLevel::default()
        }),
    };
    let round = build_test_round(&content, setup, &JobContext::detached()).unwrap();
    (round.sim, content.characters.clone())
}

/// Somebody takes hold of one item with each kind of component the plugin brings, for a second: what it shows is listed.
fn look_at_all(sim: &mut Simulation, characters: &CharacterPrefabs) {
    let mut one_of_each: BTreeMap<String, EntityId> = BTreeMap::new();
    let world = sim.world();
    for &item in &world.resource::<EntityOrder>().items {
        let id = world.get::<GameId>(item).map(|g| g.0);
        for k in 0..scripting::component_count(world, item) {
            if mod_components::stand(world, item, k).is_some()
                && let (Some(name), Some(id)) =
                    (scripting::component_name(world, item, k as u16), id)
            {
                one_of_each.entry(name).or_insert(id);
            }
        }
    }
    let at = sim.physics().submarine_world_position(0).unwrap();
    let who = sim.spawn_crew_human(characters, at).unwrap();
    sim.set_controlled(Some(who));
    for (name, item) in one_of_each {
        let mut last = drawing::Picture::default();
        let mut images = 0;
        for _ in 0..60 {
            csharp::tell_screen(
                sim.world_mut(),
                Screen {
                    camera: (at, 0.5),
                    size: [1920.0, 1080.0],
                    mouse: [960.0, 540.0],
                    ..Screen::default()
                },
            );
            sim.tick();
            csharp::update(sim.world_mut(), 1.0 / 60.0, false);
            csharp::carry_out(sim);
            // It may be too far away to stay selected.
            sim.select_item(who, Some(item));
            last = drawing::frame(sim.world_mut(), 1.0 / 60.0).unwrap();
            images += last.images.len();
        }
        let own: Vec<usize> = last.own.iter().map(|(_, s)| s.len()).collect();
        eprintln!(
            "      {name}: {} windows, controls draw {own:?}, over the screen {}, in the world {}, images {images}",
            last.shown.len(),
            last.over.len(),
            last.world.len()
        );
    }
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR, ABYSSAL_TEST_MODS_DIR, .NET 8 and ABYSSAL_COMPAT_DIR"]
fn every_plugin_runs() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let mods = std::env::var_os("ABYSSAL_TEST_MODS_DIR").expect("set ABYSSAL_TEST_MODS_DIR");
    let compat = PathBuf::from(std::env::var_os("ABYSSAL_COMPAT_DIR").expect("ABYSSAL_COMPAT_DIR"));
    let found = abyssal_content::discover(&install, None, &[mods.into()]).packages;
    let runtime = abyssal_dotnet::find(Path::new("/nowhere"), None).expect("a .NET 8 runtime");
    let dotnet = Arc::new(Net(Runtime::start(&runtime, &compat).unwrap()));
    let data = std::env::temp_dir().join(format!("abyssal-plugins-{}", std::process::id()));
    let mut errors = 0;
    for (package, server) in { found.iter().skip(1) }.flat_map(|p| [(p, false), (p, true)]) {
        let Some(files) = plugin_files(package, server, std::env::consts::OS, &|_| false) else {
            continue;
        };
        let side = if server { "server" } else { "client" };
        eprintln!("== {}, {side}: {:?}", package.name, files);
        let (mut sim, characters) = round(&install, &found, package);
        let of = |p: &ContentPackage, plugin| Package {
            name: p.name.clone(),
            root: p.dir.clone(),
            workshop_id: p.workshop_id,
            plugin,
            ..Package::default()
        };
        let settings = Settings {
            packages: vec![of(&found[0], Vec::new()), of(package, files.assemblies)],
            data: data.clone(),
            language: "English".to_owned(),
            server,
            multiplayer: server,
            ..Settings::default()
        };
        csharp::start(sim.world_mut(), dotnet.clone(), settings);
        for _ in 0..600 {
            sim.tick();
            csharp::update(sim.world_mut(), 1.0 / 60.0, false);
            csharp::carry_out(&mut sim);
        }
        if !server {
            look_at_all(&mut sim, &characters);
        }
        let mut said: BTreeMap<String, u32> = BTreeMap::new();
        for line in csharp::take_lines(sim.world_mut()) {
            errors += u32::from(line.error);
            let mark = if line.error { "! " } else { "  " };
            *said.entry(format!("{mark}{}", line.text)).or_default() += 1;
        }
        for (line, count) in said {
            let short: Vec<&str> = line.lines().take(5).collect();
            eprintln!("{count:5} {}", short.join("\n        "));
        }
        csharp::stop(sim.world_mut());
    }
    let _ = std::fs::remove_dir_all(data);
    assert_eq!(errors, 0, "see above");
}
