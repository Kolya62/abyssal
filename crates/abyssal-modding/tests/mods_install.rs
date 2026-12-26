// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Popular Lua mods in a round. Needs the game (`ABYSSAL_GAME_DIR`) and the mods (`ABYSSAL_TEST_MODS_DIR`, one
//! folder for each, named after its number in the Workshop).
//!
//! Rules: `docs/specs/lua-mods.md`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use abyssal_content::ContentPackage;
use abyssal_modding::lua::{self, Mod, Scripts, Settings};
use abyssal_platform::GameInstall;
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::health::{AttackAffliction, DamageTarget};
use abyssal_sim::sim::machines::SonarState;
use abyssal_sim::sim::{EntityOrder, Simulation, scripting};
use abyssal_world::flow::JobContext;
use abyssal_world::round::test_round::{TestSetup, build_test_round};
use abyssal_world::round::{BuiltRound, RoundContent, round_content_of};

/// A folder for what the mods write, gone afterwards.
struct Data(PathBuf);

impl Drop for Data {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The game's content with a mod, or without one, and the mod.
fn content(workshop: Option<&str>) -> (RoundContent, Option<Mod>, PathBuf) {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let mods = std::env::var_os("ABYSSAL_TEST_MODS_DIR").expect("set ABYSSAL_TEST_MODS_DIR");
    let found = abyssal_content::discover(&install, None, &[mods.into()]).packages;
    let mut enabled = vec![found.first().unwrap().clone()];
    let package = workshop.map(|id| {
        let wanted = |p: &&ContentPackage| p.dir.ends_with(id);
        found.iter().find(wanted).expect("the mod").clone()
    });
    enabled.extend(package.clone());
    let (content, _) = round_content_of(&install, &found, &enabled).unwrap();
    let this = package.map(|p| Mod {
        name: p.name.clone(),
        root: p.dir.clone(),
        workshop_id: p.workshop_id,
    });
    (content, this, install.root)
}

fn build(content: &RoundContent, install: &Path) -> BuiltRound {
    let setup = TestSetup {
        sub: install.join("Content/Submarines/Humpback.sub"),
        reactor_on: true,
        supplies: None,
        supplies_seed: None,
        start_item_set: String::new(),
        unsynced_seed: 3,
        outpost: None,
        level: None,
    };
    build_test_round(content, setup, &JobContext::detached()).unwrap()
}

/// A round with a mod whose scripts run.
fn round(workshop: &str) -> (BuiltRound, Data) {
    let (content, this, install) = content(Some(workshop));
    let mut round = build(&content, &install);
    let data = std::env::temp_dir().join(format!("abyssal-mods-{workshop}-{}", std::process::id()));
    let mods: Vec<Mod> = this.into_iter().collect();
    let settings = Settings {
        packages: mods.clone(),
        mods,
        data: data.clone(),
        ..Settings::default()
    };
    lua::start(round.sim.world_mut(), settings);
    lua::round(round.sim.world_mut(), true);
    (round, Data(data))
}

fn run(sim: &mut Simulation, seconds: f64) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.tick();
        lua::update(sim.world_mut(), 1.0 / 60.0, false);
    }
}

/// What the scripts have said, and what they have asked in vain.
fn said(sim: &mut Simulation) -> Vec<String> {
    let mut scripts = sim.world_mut().resource_mut::<Scripts>();
    let lines = scripts.take_lines();
    for line in &lines {
        eprintln!("{} {}", if line.error { "!" } else { " " }, line.text);
    }
    { lines.into_iter().filter(|l| l.error) }
        .map(|l| l.text)
        .collect()
}

fn strength(sim: &Simulation, of: EntityId, identifier: &str) -> f32 {
    let registry = sim.affliction_prefabs().unwrap();
    let wanted = registry.index(identifier);
    let health = sim.character_health(of).unwrap();
    { health.afflictions() }
        .filter(|(a, _)| Some(a.prefab) == wanted)
        .map(|(a, _)| a.strength)
        .sum()
}

/// A ping hurts who swims near the submarine, and nobody inside it.
#[test]
#[ignore = "needs the game install and Real Sonar"]
fn real_sonar() {
    let (mut round, _data) = round("2936760984");
    let sim = &mut round.sim;
    run(sim, 1.0);
    let errors = said(sim);
    let (inside, diver) = (round.info.crew[0], round.info.crew[1]);
    let at = sim
        .physics()
        .submarine_world_position(round.info.main_sub)
        .unwrap_or_default();
    assert!(sim.teleport_character(diver, [at[0], at[1] - 2500.0]));
    let items = sim.world().resource::<EntityOrder>().items.clone();
    let terminals: Vec<EntityId> = { items.into_iter() }
        .filter(|&e| sim.world().get::<SonarState>(e).is_some())
        .filter_map(|e| scripting::id_of(sim.world(), e))
        .collect();
    for &id in &terminals {
        if let Some(mut sonar) = sim.sonar_mut(id) {
            sonar.active = true;
        }
    }
    run(sim, 6.0);
    let more = said(sim);
    // A ping turns into these at once.
    for (injury, least) in [
        ("acoustictrauma", 5.0),
        ("vibrationdamage", 1.0),
        ("sonarslow", 10.0),
    ] {
        let hurt = strength(sim, diver, injury);
        assert!(hurt > least, "the diver has {hurt} of {injury}");
        assert_eq!(strength(sim, inside, injury), 0.0, "{injury} inside");
    }
    // Inside there is only the sound.
    let heard = ["sonarPingAirClose", "sonarTailAirClose"].map(|s| strength(sim, inside, s));
    assert!(heard.iter().any(|s| *s > 0.0), "nobody inside hears it");
    let wrong: Vec<_> = { errors.iter().chain(&more) }
        .filter(|l| l.contains("ERROR"))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn all_of(sim: &Simulation, of: EntityId) -> Vec<String> {
    let registry = sim.affliction_prefabs().unwrap();
    let health = sim.character_health(of).unwrap();
    { health.afflictions() }
        .filter(|(a, _)| a.strength > 0.0)
        .map(|(a, _)| {
            let name = &registry.prefabs[a.prefab].identifier;
            format!("{name} {:.1}", a.strength)
        })
        .collect()
}

/// The old Neurotrauma: everybody gets a blood group, a wound bleeds as the mod has it, and nothing of
/// what it does while it runs ends in an error.
#[test]
#[ignore = "needs the game install and Neurotrauma (Lua)"]
fn neurotrauma() {
    let (mut round, _data) = round("3190189044");
    let sim = &mut round.sim;
    run(sim, 6.0);
    let started = said(sim);
    let (healthy, wounded) = (round.info.crew[0], round.info.crew[1]);
    let gun = sim
        .affliction_prefabs()
        .unwrap()
        .index("gunshotwound")
        .unwrap();
    let hit = [AttackAffliction::new(gun, 30.0)];
    sim.damage_character(wounded, DamageTarget::Limb(0), &hit, 0.0, 1.0, None);
    run(sim, 8.0);
    let later = said(sim);
    eprintln!("healthy: {}", all_of(sim, healthy).join(", "));
    eprintln!("wounded: {}", all_of(sim, wounded).join(", "));
    let blood = |id| {
        let all = all_of(sim, id);
        all.iter()
            .any(|a| a.contains("plus") || a.contains("minus"))
    };
    assert!(
        blood(healthy) && blood(wounded),
        "somebody has no blood group"
    );
    // What a bullet in the torso means with the mod is a matter of chance; this always follows.
    let (bleeds, pressure) = ("internalbleeding", "bloodpressure");
    assert!(strength(sim, wounded, bleeds) > 0.0, "no internal bleeding");
    assert!(strength(sim, wounded, pressure) < strength(sim, healthy, pressure));
    assert_eq!(strength(sim, healthy, bleeds), 0.0);
    let wrong: Vec<_> = { started.iter().chain(&later) }
        .filter(|l| l.contains("ERROR"))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Both start; what they lack is listed.
#[test]
#[ignore = "needs the game install, Neurotrauma and Enhanced Immersion"]
fn others_start() {
    for workshop in ["2968896556", "3190189044"] {
        let (mut round, _data) = round(workshop);
        run(&mut round.sim, 5.0);
        eprintln!("== {workshop}");
        said(&mut round.sim);
    }
}

/// Every creature and every item a mod adds comes into a round and lives there for a moment.
fn everything_appears(workshop: &str) {
    let (vanilla, ..) = content(None);
    let (content, this, install) = content(Some(workshop));
    let mut round = build(&content, &install);
    let sim = &mut round.sim;
    let at = { sim.physics() }
        .submarine_world_position(round.info.main_sub)
        .unwrap_or_default();
    let known: HashSet<String> = { vanilla.characters.species.iter() }
        .map(|s| s.identifier.to_lowercase())
        .collect();
    let new: Vec<&str> = { content.characters.species.iter() }
        .map(|s| s.identifier.as_str())
        .filter(|s| !known.contains(&s.to_lowercase()))
        .collect();
    let mut wrong = Vec::new();
    for (i, species) in new.iter().enumerate() {
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let place = [at[0] + side * 6000.0, at[1] - 1500.0];
        match sim.spawn_character(&content.characters, species, place) {
            Ok(id) => {
                run(sim, 0.4);
                sim.remove_character(id);
            }
            Err(e) => wrong.push(format!("{species}: {e}")),
        }
    }
    let known: HashSet<String> = { vanilla.prefabs.items.iter() }
        .map(|p| p.identifier.to_lowercase())
        .collect();
    let items: Vec<String> = { content.prefabs.items.iter() }
        .map(|p| p.identifier.clone())
        .filter(|s| !known.contains(&s.to_lowercase()))
        .collect();
    for (i, item) in items.iter().enumerate() {
        if sim
            .spawn_item_at(item, [at[0], at[1] - 100.0], None)
            .is_none()
        {
            wrong.push(format!("item {item}"));
        }
        if i % 20 == 0 {
            run(sim, 0.1);
        }
    }
    run(sim, 1.0);
    let name = this.map_or_else(String::new, |m| m.name);
    eprintln!(
        "{name}: {} creatures, {} items, {} wrong",
        new.len(),
        items.len(),
        wrong.len()
    );
    assert!(wrong.is_empty(), "{name}: {wrong:#?}");
}

#[test]
#[ignore = "needs the game install and Barotraumatic"]
fn barotraumatic_appears() {
    everything_appears("2518816103");
}

#[test]
#[ignore = "needs the game install and the other mods with content"]
fn other_mods_appear() {
    for workshop in [
        "2085783214",
        "2532991202",
        "3114087512",
        "2968896556",
        "3744761298",
    ] {
        everything_appears(workshop);
    }
}
