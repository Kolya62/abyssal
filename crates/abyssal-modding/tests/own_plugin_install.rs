// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A plugin of our own (`compat/tests/OwnPlugin`, `fixtures/own_plugin`) does everything `docs/specs/plugins.md`
//! names: components with properties, signals and time, one that goes wrong, bodies, windows and drawing. Needs the
//! game (`ABYSSAL_GAME_DIR`), .NET 8 (`DOTNET_ROOT` or that of the system), the built assemblies of `compat/` in
//! `ABYSSAL_COMPAT_DIR` and the built plugin in `ABYSSAL_OWN_PLUGIN`.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::{ContentPackage, plugin_files};
use abyssal_dotnet::{Runtime, with_answers};
use abyssal_modding::csharp::drawing::{self, Content};
use abyssal_modding::csharp::{self, Answers, Dotnet, Package, Screen, Settings};
use abyssal_modding::windows::Kind;
use abyssal_platform::GameInstall;
use abyssal_sim::EntityId;
use abyssal_sim::sim::items::RuntimePrefabs;
use abyssal_sim::sim::level_map;
use abyssal_sim::sim::power::PowerNet;
use abyssal_sim::sim::scripting::{self, Put, Target};
use abyssal_sim::sim::{GameId, Simulation};
use abyssal_world::flow::JobContext;
use abyssal_world::round::test_round::{TestLevel, TestSetup, build_test_round};
use abyssal_world::round::{RoundContent, round_content_of};

struct Net(Runtime);

impl Dotnet for Net {
    fn request(&self, bytes: &[u8], answers: Answers) -> Vec<u8> {
        with_answers(answers, || self.0.request(bytes))
    }
}

fn folder(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("set {name}")))
}

/// The package with the built assembly in it.
fn package(install: &GameInstall) -> (Vec<ContentPackage>, PathBuf) {
    let mods = std::env::temp_dir().join(format!("abyssal-own-plugin-{}", std::process::id()));
    let own = mods.join("Own");
    std::fs::create_dir_all(&own).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/own_plugin");
    for file in std::fs::read_dir(fixture).unwrap().flatten() {
        std::fs::copy(file.path(), own.join(file.file_name())).unwrap();
    }
    let built = folder("ABYSSAL_OWN_PLUGIN").join("OwnPlugin.dll");
    std::fs::copy(built, own.join("OwnPlugin.dll")).unwrap();
    let found = abyssal_content::discover(install, None, std::slice::from_ref(&mods)).packages;
    (found, mods)
}

struct Stage {
    sim: Simulation,
    content: RoundContent,
}

impl Stage {
    fn go(&mut self, ticks: usize) -> Vec<(String, bool)> {
        for _ in 0..ticks {
            self.sim.tick();
            csharp::update(self.sim.world_mut(), 1.0 / 60.0, false);
            csharp::carry_out(&mut self.sim);
        }
        self.said()
    }

    /// What the plugin has said, and whether it was an error.
    fn said(&mut self) -> Vec<(String, bool)> {
        let lines = csharp::take_lines(self.sim.world_mut()).into_iter();
        let mark = "[Own plugin] own: ";
        lines
            .map(|l| {
                (
                    l.text.strip_prefix(mark).unwrap_or(&l.text).to_owned(),
                    l.error,
                )
            })
            .collect()
    }

    fn spawn(&mut self, identifier: &str, at: [f32; 2]) -> EntityId {
        let world = self.sim.world_mut();
        let prefabs = &world.resource::<RuntimePrefabs>().0;
        let prefab = { prefabs.iter() }.position(|p| p.identifier == identifier);
        let item = scripting::spawn_item(world, prefab.unwrap(), Put::At(at), None, None).unwrap();
        world.get::<GameId>(item).unwrap().0
    }

    fn at(&self, item: EntityId) -> [f32; 2] {
        let e = self
            .sim
            .world()
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(item);
        scripting::world_position(self.sim.world(), Target::Item(e.unwrap())).unwrap()
    }
}

fn texts(all: &[(String, bool)]) -> Vec<&str> {
    all.iter().map(|(t, _)| t.as_str()).collect()
}

fn stage(install: &GameInstall, found: &[ContentPackage], data: &Path) -> Stage {
    let own = found.iter().find(|p| p.name == "Own plugin").unwrap();
    let enabled = vec![found.first().unwrap().clone(), own.clone()];
    let (content, _) = round_content_of(install, found, &enabled).unwrap();
    let setup = TestSetup {
        sub: install.root.join("Content/Submarines/Humpback.sub"),
        reactor_on: false,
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
    let mut sim = build_test_round(&content, setup, &JobContext::detached())
        .unwrap()
        .sim;
    let runtime = abyssal_dotnet::find(Path::new("/nowhere"), None).expect("a .NET 8 runtime");
    let compat = folder("ABYSSAL_COMPAT_DIR");
    let dotnet = Arc::new(Net(Runtime::start(&runtime, &compat).unwrap()));
    let of = |p: &ContentPackage| Package {
        name: p.name.clone(),
        root: p.dir.clone(),
        plugin: plugin_files(p, false, "linux", &|_| false)
            .map(|f| f.assemblies)
            .unwrap_or_default(),
        ..Package::default()
    };
    let settings = Settings {
        packages: enabled.iter().map(of).collect(),
        language: "English".to_owned(),
        data: data.to_owned(),
        ..Settings::default()
    };
    csharp::start(sim.world_mut(), dotnet, settings);
    Stage { sim, content }
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR, .NET 8, ABYSSAL_COMPAT_DIR and ABYSSAL_OWN_PLUGIN"]
fn a_plugin_of_our_own() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (found, mods) = package(&install);
    let mut s = stage(&install, &found, &mods.join("data"));
    assert_eq!(
        texts(&s.said()),
        ["init 0.25 3 0", "content loaded", "round started"]
    );
    let middle = s.sim.physics().submarine_world_position(0).unwrap();

    // Properties, signals and time.
    let adder = s.spawn("own_adder", middle);
    let said = s.go(2);
    assert_eq!(said[0].0, "adder 3 hello 4/5 0 Angry with 2 connections");
    let wrong: Vec<_> = said.iter().filter(|(_, error)| *error).collect();
    assert_eq!(wrong.len(), 1, "an error is told once: {said:?}");
    assert!(wrong[0].0.contains("OwnThrower") && wrong[0].0.contains("on purpose"));
    assert!(s.sim.deliver_signal(adder, "number_in", "2"));
    let said = s.go(20);
    assert_eq!(texts(&said), ["sum 6", "rests after 3"]);
    assert!(csharp::command(
        s.sim.world_mut(),
        "ownplugin",
        &["a".to_owned()]
    ));
    assert_eq!(texts(&s.said()), ["command a after some ticks"]);
    let machines = ["machines".to_owned()];
    assert!(csharp::command(s.sim.world_mut(), "ownplugin", &machines));
    let found = "sonar far, light shines, door closed, steering obeys";
    assert_eq!(texts(&s.said()), [found]);

    // What it wants of the power is known, although nothing is wired to it here.
    let eater = s.spawn("own_eater", middle);
    s.go(3);
    let wanted = |s: &Stage| {
        let net = s.sim.world().resource::<PowerNet>();
        let item = &net.items()[net.item_index(eater).unwrap()];
        net.devices()[item.devices[0]].power_consumption
    };
    assert_eq!(wanted(&s), 0.0);
    assert!(s.sim.deliver_signal(eater, "eat", "1"));
    s.go(3);
    assert_eq!(wanted(&s), 100.0);

    // Open water above the submarine.
    let open = |at: [f32; 2]| {
        (-6..=8).all(|k| !level_map::in_rock(s.sim.world(), [at[0], at[1] + k as f32 * 50.0]))
    };
    let above = { 0..100 }.map(|k| [middle[0], middle[1] + 1200.0 + k as f32 * 100.0]);
    let water = { above }.find(|at| open(*at)).expect("water");

    // Bodies: one fence holds what falls on it, the other lets it through.
    for (fence, holds) in [("own_fence", true), ("own_weak_fence", false)] {
        let at = water;
        let fence = s.spawn(fence, at);
        s.said();
        let falls = s.spawn("wrench", [at[0] + 150.0, at[1] + 200.0]);
        let said = s.go(900);
        let end = s.at(falls)[1] - at[1];
        let word = if holds { "holds" } else { "lets through" };
        assert_eq!(said[0].0, format!("fence {word} Item, up 1"), "{said:?}");
        assert_eq!(end > 0.0, holds, "it lies {end} above the fence");
        for item in [fence, falls] {
            let e = s
                .sim
                .world()
                .resource::<abyssal_sim::sim::EntityIndex>()
                .get(item);
            scripting::remove_item(s.sim.world_mut(), e.unwrap());
        }
        s.go(2);
    }

    // A window, a control of its own in it, and a mark in the world.
    let shower = s.spawn("own_shower", middle);
    let characters = s.content.characters.clone();
    let who = s.sim.spawn_crew_human(&characters, middle).unwrap();
    s.sim.set_controlled(Some(who));
    s.go(1);
    let picture = drawing::frame(s.sim.world_mut(), 0.02).unwrap();
    assert!(picture.shown.is_empty() && picture.over.is_empty());
    assert_eq!(picture.world.len(), 1, "the mark is there all the time");
    s.sim.select_item(who, Some(shower));
    csharp::tell_screen(
        s.sim.world_mut(),
        Screen {
            camera: (middle, 1.0),
            size: [1920.0, 1080.0],
            ..Screen::default()
        },
    );
    let picture = drawing::frame(s.sim.world_mut(), 0.02).unwrap();
    let text = picture.over[0].text.as_ref().unwrap();
    assert_eq!(text.1, "over the screen");
    let [(map, strokes)] = &picture.own[..] else {
        panic!("one control draws itself: {:?}", picture.own);
    };
    // The picture and the twelve sides of the circle.
    assert_eq!(strokes.len(), 13);
    let image = { picture.images.iter() }.find(|i| Some(i.number) == strokes[0].image);
    let Content::Strokes(inside) = &image.unwrap().content else {
        panic!("what was drawn into it comes along");
    };
    assert_eq!(inside.len(), 2, "black, and a line");
    let again = drawing::frame(s.sim.world_mut(), 0.02).unwrap();
    assert!(again.images.is_empty(), "an image comes once");
    // A press reaches it also when no tick has passed since.
    s.said();
    let press = Screen {
        mouse: [321.0, 5.0],
        buttons: [[true, true, false], [false; 3]],
        ..Screen::default()
    };
    csharp::tell_screen(s.sim.world_mut(), press);
    drawing::frame(s.sim.world_mut(), 0.02).unwrap();
    assert_eq!(texts(&s.said()), ["map pressed at 321"]);
    let windows = csharp::windows(s.sim.world_mut()).unwrap();
    assert_eq!(windows.get(*map).unwrap().kind, Kind::Own);
    let frame = windows.get(picture.shown[0]).unwrap();
    assert_eq!(frame.place.relative, [0.3, 0.4]);
    assert_eq!(frame.place.min, Some([300, 200]));

    csharp::stop(s.sim.world_mut());
    let _ = std::fs::remove_dir_all(mods);
}
