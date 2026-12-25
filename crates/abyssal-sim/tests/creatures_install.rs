// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Husks, pets and the effect actions of characters with the content of the
//! install, on Humpback (`docs/specs/afflictions.md` §7.2,
//! `docs/specs/pets.md`, `docs/specs/status-effects.md` §10.2, §11). Ignored
//! by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-sim --test creatures_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use std::sync::{Arc, OnceLock};

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::jobs::Team;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::ai::enemy::EnemyState;
use abyssal_sim::sim::characters::health::{AttackAffliction, DamageTarget};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};

struct Content {
    install: GameInstall,
    prefabs: MapPrefabs,
    characters: Arc<CharacterPrefabs>,
}

fn content() -> &'static Content {
    static CONTENT: OnceLock<Content> = OnceLock::new();
    CONTENT.get_or_init(|| {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let discovery = abyssal_content::discover(&install, None, &[]);
        let core: Vec<_> = discovery
            .packages
            .iter()
            .filter(|p| p.origin == abyssal_content::PackageOrigin::Vanilla)
            .cloned()
            .collect();
        let resolver = CaseInsensitiveResolver::new();
        let reports = abyssal_content::load_package_files(
            &core,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let prefabs = abyssal_content::prefabs::build_from_reports(
            &core,
            &reports,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let characters = Arc::new(abyssal_content::characters::build_from_reports(
            &core,
            &reports,
            &discovery.packages,
            &install.root,
            &resolver,
        ));
        Content {
            install,
            prefabs,
            characters,
        }
    })
}

fn humpback() -> Simulation {
    let c = content();
    let doc = abyssal_formats::sub_file::read_submarine_file(
        &c.install.root.join("Content/Submarines/Humpback.sub"),
    )
    .expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &c.prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &c.prefabs, SimOptions::default());
    sim.neutralize_ballast(0);
    sim.set_character_content(Arc::clone(&c.characters));
    sim
}

/// The middle of the widest dry room.
fn room(sim: &Simulation) -> [f32; 2] {
    let world = sim.world();
    let hull = world
        .resource::<abyssal_sim::sim::EntityOrder>()
        .hulls
        .iter()
        .filter_map(|&e| world.get::<abyssal_sim::sim::HullState>(e))
        .filter(|h| h.water <= 0.0 && h.rect.h > 180)
        .max_by_key(|h| h.rect.w)
        .expect("a room");
    let c = hull.rect.center();
    [c[0], hull.rect.bottom() as f32 + 90.0]
}

fn human(sim: &mut Simulation, at: [f32; 2]) -> EntityId {
    let c = content();
    let id = sim
        .spawn_character(&c.characters, "human", at)
        .expect("human");
    sim.create_character_inventory(&c.characters, id, "");
    id
}

fn species(sim: &Simulation, name: &str) -> Vec<EntityId> {
    sim.snapshot()
        .characters
        .iter()
        .filter(|c| c.species.eq_ignore_ascii_case(name))
        .map(|c| c.id)
        .collect()
}

fn run(sim: &mut Simulation, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.tick();
    }
}

fn strength(sim: &Simulation, id: EntityId, affliction: &str) -> f32 {
    let reg = sim.affliction_prefabs().expect("registry");
    let i = reg.index(affliction).expect("affliction");
    sim.character_health(id).map_or(0.0, |h| {
        h.afflictions()
            .filter(|(a, _)| a.prefab == i)
            .map(|(a, _)| a.strength)
            .sum()
    })
}

/// An infected human grows the appendage at 75, dies of the final stage,
/// rises as a husk with what it wore, and goes for a healthy human.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn an_infected_human_turns_and_attacks() {
    let mut sim = humpback();
    let at = room(&sim);
    let victim = human(&mut sim, at);
    let suit = sim.spawn_item_at("divingmask", at, Some(0)).expect("mask");
    assert!(sim.equip_item(victim, suit));
    let limbs = |sim: &Simulation, id| sim.character(id).map(|(_, rd)| rd.limbs.len());
    let bare = limbs(&sim, victim).expect("human");
    sim.apply_affliction(victim, "huskinfection", 49.0, None, true);
    run(&mut sim, 1.0);
    assert_eq!(limbs(&sim, victim), Some(bare));
    // 0.3 per second from 49 to 75.
    run(&mut sim, 90.0);
    let s = strength(&sim, victim, "huskinfection");
    eprintln!(
        "infection {s:.1}, limbs {bare} -> {:?}",
        limbs(&sim, victim)
    );
    assert!(s > 75.0, "{s}");
    assert_eq!(limbs(&sim, victim), Some(bare + 8));
    run(&mut sim, 90.0);
    let mut husk = None;
    for second in 0..60 {
        run(&mut sim, 1.0);
        husk = species(&sim, "humanhusk").first().copied();
        if husk.is_some() {
            eprintln!("turned after {second} s in the final stage");
            break;
        }
    }
    let husk = husk.expect("it turns");
    assert!(sim.character(victim).is_none(), "the body is gone");
    assert_eq!(
        limbs(&sim, husk),
        Some(bare + 8),
        "a husk has its appendage"
    );
    assert!(sim.held_and_worn_items(husk).contains(&suit));
    assert_eq!(
        sim.enemy_ai(husk).map(|en| en.limbs.len()),
        Some(1),
        "the appendage strikes"
    );
    let prey = human(&mut sim, [at[0] + 250.0, at[1]]);
    sim.set_character_info(prey, crew_info());
    let mut attacked = false;
    for _ in 0..40 {
        run(&mut sim, 1.0);
        attacked |= sim.enemy_state(husk) == Some(EnemyState::Attack);
        if strength(&sim, prey, "bitewounds") > 0.0 {
            break;
        }
    }
    eprintln!(
        "bite wounds {:.1}, infection {:.1}",
        strength(&sim, prey, "bitewounds"),
        strength(&sim, prey, "huskinfection")
    );
    assert!(attacked, "{:?}", sim.enemy_state(husk));
    assert!(strength(&sim, prey, "bitewounds") > 0.0);
}

fn hurt(sim: &mut Simulation, id: EntityId, affliction: &str, strength: f32) {
    let i = sim
        .affliction_prefabs()
        .and_then(|r| r.index(affliction))
        .expect("affliction");
    sim.damage_character(
        id,
        DamageTarget::Limb(0),
        &[AttackAffliction::new(i, strength)],
        0.0,
        1.0,
        None,
    );
}

fn crew_info() -> abyssal_content::jobs::CharacterInfo {
    let mut info = abyssal_content::jobs::CharacterInfo::with_job("Human", "Tester", None);
    info.team = Team::Team1;
    info
}

/// Runs until `done`, at most `seconds`; returns the time it took.
fn until(
    sim: &mut Simulation,
    seconds: f32,
    mut done: impl FnMut(&mut Simulation) -> bool,
) -> Option<f32> {
    for t in 0..(seconds * 60.0) as u32 {
        sim.tick();
        if done(sim) {
            return Some(t as f32 / 60.0);
        }
    }
    None
}

fn items(sim: &Simulation, identifier: &str) -> Vec<EntityId> {
    sim.item_saves()
        .into_iter()
        .filter(|i| i.identifier.eq_ignore_ascii_case(identifier))
        .map(|i| i.id)
        .collect()
}

fn crew_member(sim: &mut Simulation, at: [f32; 2]) -> EntityId {
    let id = human(sim, at);
    sim.set_character_info(id, crew_info());
    id
}

/// Every pet egg hatches in the hand of whoever gives it blood, and the
/// pet belongs to that person.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn pet_eggs_hatch_for_their_carrier() {
    let mut sim = humpback();
    let at = room(&sim);
    let keeper = crew_member(&mut sim, at);
    for (egg, pet) in [
        ("peanutegg", "Peanut"),
        ("psilotoadegg", "Psilotoad"),
        ("orangeboyegg", "Orangeboy"),
        ("balloonegg", "Balloon"),
    ] {
        let e = sim.spawn_item_at(egg, at, Some(0)).expect("egg");
        assert!(sim.equip_item(keeper, e), "{egg} in hand");
        run(&mut sim, 0.5);
        assert!(species(&sim, pet).is_empty(), "{egg} waits for blood");
        sim.spawn_item_in_container(e, 0, "antibloodloss1")
            .expect("blood");
        run(&mut sim, 1.0);
        let hatched = species(&sim, pet);
        assert_eq!(hatched.len(), 1, "{egg}");
        assert!(items(&sim, egg).is_empty(), "{egg} is gone");
        assert_eq!(sim.pet_owner(hatched[0]), Some(keeper), "{pet}");
        assert_eq!(sim.pet(hatched[0]).map(|p| p.hunger.round()), Some(50.0));
        assert!(sim.can_play_with(hatched[0], keeper));
    }
}

/// A hungry peanut walks to its food, gnaws it up and is glad; full and
/// happy it lays things.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_peanut_eats_plays_and_produces() {
    let c = content();
    let mut sim = humpback();
    let at = room(&sim);
    let keeper = crew_member(&mut sim, [at[0] - 250.0, at[1]]);
    let peanut = sim
        .spawn_creature(&c.characters, "Peanut", at, "abc")
        .expect("peanut");
    run(&mut sim, 1.0);
    // Playing: glad and mine.
    let before = sim.pet(peanut).map(|p| p.happiness).expect("pet");
    let ground = sim.character_brief(peanut).expect("peanut").position[1];
    sim.play_with(peanut, keeper);
    assert_eq!(sim.pet_owner(peanut), Some(keeper));
    let p = sim.pet(peanut).expect("pet");
    assert!((p.happiness - before - 10.0).abs() < 0.01);
    let mut top = ground;
    let mut limp = 0;
    for _ in 0..60 {
        sim.tick();
        top = top.max(sim.character_brief(peanut).expect("peanut").position[1]);
        limp += i32::from(sim.character(peanut).is_some_and(|(c, _)| c.ragdolled));
    }
    // A standing pet only slumps (`pets.md` §5, quirk).
    eprintln!("hop: {:.0} px, limp for {limp} ticks", top - ground);
    assert!((1..=60).contains(&limp));
    // Food.
    let food = sim
        .spawn_item_at("food", [at[0] + 150.0, at[1]], Some(0))
        .expect("food");
    let took = until(&mut sim, 60.0, |sim| !items(sim, "food").contains(&food));
    let p = sim.pet(peanut).expect("pet");
    eprintln!(
        "eaten after {took:?} s, hunger {:.1}, happiness {:.1}",
        p.hunger, p.happiness
    );
    assert!(took.is_some(), "{:?}", sim.enemy_state(peanut));
    assert!(p.hunger < 10.0, "{}", p.hunger);
    // Products: slow, so the pet stays full and glad for a while.
    let mut made = Vec::new();
    for _ in 0..15 {
        if let Some(p) = sim.pet_mut(peanut) {
            p.hunger = 0.0;
            p.happiness = 100.0;
        }
        run(&mut sim, 60.0);
        made = ["poop", "mucusball", "peanutegg"]
            .iter()
            .map(|i| items(&sim, i).len())
            .collect();
        if made[0] > 0 && made[1] > 0 {
            break;
        }
    }
    eprintln!("poop, mucus, eggs: {made:?}");
    assert!(made[0] > 0 && made[1] > 0);
}

/// What the husk container holds falls out when it dies, and it goes.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_dead_husk_container_drops_its_contents_and_vanishes() {
    let c = content();
    let mut sim = humpback();
    let at = room(&sim);
    let id = sim
        .spawn_creature(&c.characters, "Huskcontainer", at, "abc")
        .expect("container");
    let item = sim.spawn_item_at("wrench", at, Some(0)).expect("wrench");
    assert!(sim.put_in_character(id, item, None, None));
    run(&mut sim, 0.5);
    hurt(&mut sim, id, "internaldamage", 100.0);
    run(&mut sim, 1.0);
    assert!(species(&sim, "Huskcontainer").is_empty());
    let left = sim.item_saves().into_iter().find(|i| i.id == item);
    assert!(left.is_some(), "the wrench is still there");
}

/// The spawner turns into a robot of the team that had it; without
/// ammunition a hit scares it.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_defense_bot_joins_the_team_and_flees_without_ammunition() {
    let mut sim = humpback();
    let at = room(&sim);
    let keeper = crew_member(&mut sim, at);
    for _ in 0..3 {
        let s = sim
            .spawn_item_at("defensebotspawner", at, Some(0))
            .expect("spawner");
        sim.put_in_character(keeper, s, None, None);
        run(&mut sim, 1.0);
    }
    let bots = species(&sim, "Defensebot");
    assert_eq!(bots.len(), 2, "at most two of a team");
    let bot = bots[0];
    let brief = sim.character_brief(bot).expect("bot");
    assert_eq!(brief.team, Team::Team1);
    assert_eq!(sim.pet_owner(bot), Some(keeper));
    let crawler = sim
        .spawn_creature(
            &content().characters,
            "crawler",
            [at[0] + 400.0, at[1]],
            "abc",
        )
        .expect("crawler");
    let shot = until(&mut sim, 20.0, |sim| {
        sim.character_health(crawler)
            .is_none_or(|h| h.vitality < h.max_vitality)
    });
    eprintln!(
        "bot {:?}, first hit after {shot:?} s, ammunition {:?}",
        sim.enemy_state(bot),
        sim.held_and_worn_items(bot).len()
    );
    // Without ammunition.
    for i in sim.held_and_worn_items(bot) {
        sim.remove_item(i);
    }
    let whole = sim.character_health(bot).map(|h| h.vitality);
    hurt(&mut sim, bot, "blunttrauma", 5.0);
    eprintln!(
        "vitality {whole:?} -> {:?}, entry {:?}, holds {}",
        sim.character_health(bot).map(|h| h.vitality),
        sim.enemy_ai(bot).map(|e| e.entry),
        sim.held_and_worn_items(bot).len()
    );
    let fled = until(&mut sim, 2.0, |sim| {
        sim.enemy_state(bot) == Some(EnemyState::Escape)
    });
    eprintln!("hit without ammunition: flees after {fled:?} s");
    assert!(shot.is_some(), "it shoots");
    assert!(fled.is_some(), "{:?}", sim.enemy_state(bot));
}

/// A spineling that has shot hides its spike for a while.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn spinelings_hide_the_spikes_they_shoot() {
    let c = content();
    let mut sim = humpback();
    // In the open sea, where it can turn to its prey.
    let prey = crew_member(&mut sim, [-300.0, 6000.0]);
    let id = sim
        .spawn_creature(&c.characters, "Spineling", [200.0, 6000.0], "abc")
        .expect("spineling");
    let hidden = |sim: &Simulation| {
        sim.character(id).map_or(0, |(_, rd)| {
            rd.limbs.iter().filter(|l| l.concealed.is_some()).count()
        })
    };
    let shot = until(&mut sim, 60.0, |sim| hidden(sim) > 0);
    eprintln!(
        "spike hidden after {shot:?} s, state {:?}",
        sim.enemy_state(id)
    );
    assert!(shot.is_some());
    sim.remove_character(prey);
    sim.set_enemy_ai_enabled(false);
    run(&mut sim, 5.2);
    assert_eq!(hidden(&sim), 0, "spikes grow back after 5 s");
}

/// A white blood cell that has bitten is used up.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_leucocyte_goes_after_its_bite() {
    let c = content();
    let mut sim = humpback();
    // It picks between two attacks, and only one of them is its end: the
    // prey may die first.
    let gone = (0..5).find_map(|k| {
        let x = k as f32 * 3000.0;
        let prey = sim
            .spawn_creature(&c.characters, "Crawler", [x - 100.0, 6000.0], "abc")
            .expect("crawler");
        let cell = sim
            .spawn_creature(&c.characters, "Leucocyte", [x + 100.0, 6000.0], "abc")
            .expect("leucocyte");
        // It outruns the cell otherwise.
        hurt(&mut sim, prey, "paralysis", 100.0);
        let gone = until(&mut sim, 20.0, |sim| sim.character(cell).is_none());
        eprintln!("cell {k}: gone after {gone:?} s");
        assert!(gone.is_none() || sim.character(prey).is_some());
        gone
    });
    assert!(gone.is_some());
}

/// A worn-out duffel bag leaves what was in it.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_broken_duffel_bag_leaves_its_contents() {
    let mut sim = humpback();
    let at = room(&sim);
    let keeper = crew_member(&mut sim, at);
    let bag = sim.spawn_item_at("duffelbag", at, Some(0)).expect("bag");
    let inside = sim
        .spawn_item_in_container(bag, 0, "wrench")
        .expect("wrench");
    assert!(sim.equip_item(keeper, bag));
    sim.set_item_condition(bag, 0.4);
    run(&mut sim, 2.0);
    let left: Vec<EntityId> = sim.item_saves().into_iter().map(|i| i.id).collect();
    assert!(!left.contains(&bag) && left.contains(&inside));
}

/// The autoinjector headset gives its drug below half the vitality, once.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn an_autoinjector_treats_its_wearer() {
    let mut sim = humpback();
    let at = room(&sim);
    let id = crew_member(&mut sim, at);
    let set = sim
        .spawn_item_at("autoinjectorheadset", at, Some(0))
        .expect("headset");
    assert!(sim.equip_item(id, set));
    let drug = sim
        .spawn_item_in_container(set, 0, "antidama1")
        .expect("morphine");
    run(&mut sim, 2.0);
    let used = |sim: &Simulation| !items(sim, "antidama1").contains(&drug);
    assert!(!used(&sim), "healthy: not needed");
    hurt(&mut sim, id, "blunttrauma", 120.0);
    run(&mut sim, 2.0);
    eprintln!(
        "vitality {:?}, worn {}, used {}, addiction {:.1}",
        sim.character_health(id)
            .map(|h| h.vitality / h.max_vitality),
        sim.inventories()
            .is_some_and(|i| i.has_equipped(id, set, None)),
        used(&sim),
        strength(&sim, id, "opiateaddiction")
    );
    assert!(strength(&sim, id, "opiateaddiction") > 0.0);
}

/// The player of an infected body strikes with the husk's stinger.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_player_strikes_with_the_appendage() {
    let mut sim = humpback();
    let at = room(&sim);
    let me = crew_member(&mut sim, at);
    let other = crew_member(&mut sim, [at[0] + 60.0, at[1]]);
    sim.set_controlled(Some(me));
    sim.set_character_input(me, Some(Default::default()));
    hurt(&mut sim, me, "huskinfection", 80.0);
    run(&mut sim, 1.0);
    assert!(sim.has_appendage(me));
    let before = sim.character_health(other).map(|h| h.vitality);
    let took = until(&mut sim, 10.0, |sim| {
        let to = sim.character_brief(other).map(|b| b.position);
        sim.set_character_cursor(me, to);
        let held = abyssal_sim::sim::interaction::KeyState {
            held: true,
            hit: false,
        };
        sim.set_interaction_input(
            me,
            abyssal_sim::sim::interaction::InteractionInput {
                attack: held,
                ..Default::default()
            },
        );
        sim.character_health(other).map(|h| h.vitality) < before
    });
    eprintln!("hurt after {took:?} s");
    assert!(took.is_some());
    // It turns, and the player with it.
    hurt(&mut sim, me, "huskinfection", 30.0);
    let turned = until(&mut sim, 120.0, |sim| !species(sim, "Humanhusk").is_empty());
    assert!(turned.is_some());
    let husk = species(&sim, "Humanhusk")[0];
    eprintln!("turned after {turned:?} s");
    // The vanilla infection does not give the player the husk
    // (`controlhusk`).
    assert!(sim.take_control_transfers().is_empty(), "{husk:?}");
}

/// Paint covers the wall under the cursor, a cleaning liquid takes it off
/// again, and the painted wall is in the saved hull.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_sprayer_paints_and_cleans() {
    let mut sim = humpback();
    let at = room(&sim);
    let me = crew_member(&mut sim, at);
    sim.set_controlled(Some(me));
    sim.set_character_input(me, Some(Default::default()));
    let sprayer = sim.spawn_item_at("sprayer", at, Some(0)).expect("sprayer");
    assert!(sim.equip_item(me, sprayer));
    let paint = sim
        .spawn_item_in_container(sprayer, 0, "redpaint")
        .expect("paint");
    let spray = |sim: &mut Simulation, seconds: f32| {
        until(sim, seconds, |sim| {
            let p = sim.character_brief(me).expect("me").position;
            sim.set_character_cursor(me, Some([p[0] + 150.0, p[1] + 20.0]));
            let held = abyssal_sim::sim::interaction::KeyState {
                held: true,
                hit: false,
            };
            sim.set_interaction_input(
                me,
                abyssal_sim::sim::interaction::InteractionInput {
                    aim: held,
                    shoot: held,
                    ..Default::default()
                },
            );
            false
        });
    };
    spray(&mut sim, 2.0);
    let painted = sim.painted_cells();
    let red = painted.iter().filter(|c| c.color[0] > c.color[1]).count();
    eprintln!(
        "{} cells painted, {red} red; mark {:?}",
        painted.len(),
        sim.spray_mark(me)
    );
    assert!((9..=30).contains(&painted.len()) && red == painted.len());
    let saved = sim.item_saves().into_iter().find(|i| i.id == paint);
    assert!(
        saved.is_none_or(|i| i.condition.0 < i.condition.1),
        "paint is used up"
    );
    // One section only.
    sim.turn_nozzle(sprayer, true);
    assert_eq!(sim.spray_mark(me).map(|m| m.across), Some(1));
    sim.turn_nozzle(sprayer, false);
    sim.remove_item(paint);
    sim.spawn_item_in_container(sprayer, 0, "ethanol")
        .expect("ethanol");
    spray(&mut sim, 3.0);
    let left = sim.painted_cells().len();
    eprintln!("{left} cells left after cleaning");
    assert!(left < painted.len() / 2, "{left}");
}

/// Everything a full psychosis shows, within a few minutes.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_psychosis_shows_what_is_not_there() {
    let mut sim = humpback();
    let at = room(&sim);
    let me = crew_member(&mut sim, at);
    let others: Vec<EntityId> = (0..6)
        .map(|i| crew_member(&mut sim, [at[0] + 20.0 * i as f32, at[1]]))
        .collect();
    sim.set_controlled(Some(me));
    let view = [-1.0e5, 1.0e5, -1.0e5, 1.0e5];
    let (mut blows, mut flood, mut fires, mut vanished, mut broken) = (0, 0, 0, 0, 0);
    // The visions run ten times as fast as the rest, before the air is used
    // up.
    for t in 0..6 * 3600 {
        if t % 10 == 0 {
            hurt(&mut sim, me, "psychosis", 100.0);
            sim.tick();
        }
        blows += i32::from(sim.tick_psychosis(Some(me), view).is_some());
        flood += i32::from(sim.imagines_flood());
        fires = fires.max(sim.fires().iter().filter(|f| f.fake).count());
        vanished = vanished.max(others.iter().filter(|&&o| sim.invisible(o)).count());
        let odd = |r: &abyssal_sim::sim::repair::RepairSnapshot| r.looks == 0.0 && r.percent > 0.0;
        broken = broken.max(sim.repair_snapshots().iter().filter(|r| odd(r)).count());
    }
    eprintln!(
        "strength {}, {:?}",
        sim.psychosis(me),
        sim.character_brief(me).map(|b| b.alive)
    );
    eprintln!(
        "blows {blows}, flood {flood} ticks, fires {fires}, vanished {vanished}, broken {broken}"
    );
    assert!(blows >= 5 && flood > 0 && fires > 0 && vanished > 0 && broken > 0);
    // Without it everything is as it is.
    sim.set_controlled(None);
    sim.tick_psychosis(None, view);
    sim.tick();
    assert!(sim.fires().iter().all(|f| !f.fake) && !sim.imagines_flood());
    assert!(sim.repair_snapshots().iter().all(|r| r.looks == r.percent));
}

/// The cursor on a pet focuses it, but an item nearer to the cursor wins.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_nearer_item_takes_the_focus_from_a_pet() {
    let c = content();
    let mut sim = humpback();
    let at = room(&sim);
    let me = crew_member(&mut sim, at);
    sim.set_controlled(Some(me));
    sim.set_character_input(me, Some(Default::default()));
    sim.set_enemy_ai_enabled(false);
    let pet = sim
        .spawn_creature(&c.characters, "Peanut", [at[0] + 50.0, at[1]], "abc")
        .expect("pet");
    let item = sim
        .spawn_item_at("wrench", [at[0] + 85.0, at[1]], Some(0))
        .expect("wrench");
    run(&mut sim, 2.0);
    let focus = |sim: &mut Simulation, p: Option<[f32; 2]>| {
        sim.set_character_cursor(me, p);
        sim.set_interaction_input(me, Default::default());
        run(sim, 0.2);
        let v = sim.interaction(me).expect("interaction");
        (v.focused_character, v.focused_item)
    };
    let of = |sim: &Simulation, id| sim.character_brief(id).map(|b| b.position);
    let on_pet = of(&sim, pet);
    assert_eq!(focus(&mut sim, on_pet).0, Some(pet));
    let on_item = sim.item_audio(item).map(|a| a.position);
    assert_eq!(focus(&mut sim, on_item), (None, Some(item)));
}

/// Limbs blink (`animation.md` §3.8.1): the lids of the last boss move
/// their sprites, stay shut while it sleeps, and the Endworm's teeth reach
/// the time in which they hurt.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn eyelids_and_teeth_blink() {
    let c = content();
    let mut sim = humpback();
    let origins = |sim: &Simulation, id: EntityId| -> Vec<f32> {
        let s = sim.snapshot();
        let me = s.characters.iter().find(|c| c.id == id).expect("there");
        me.limbs
            .iter()
            .filter_map(|l| l.blink_origin.map(|o| o[1]))
            .collect()
    };
    let boss = sim
        .spawn_character(&c.characters, "Jove", [30_000.0, 0.0])
        .expect("Jove");
    sim.keep_eyes_shut(boss, true);
    run(&mut sim, 1.0);
    let shut = origins(&sim, boss);
    assert!(shut.len() > 10, "its lids: {shut:?}");
    let mut moved = 0.0f32;
    for _ in 0..120 {
        sim.tick();
        for (a, b) in shut.iter().zip(origins(&sim, boss)) {
            moved = moved.max((a - b).abs());
        }
    }
    assert!(moved < 1e-5, "asleep, but moved {moved}");
    sim.keep_eyes_shut(boss, false);
    let mut range = [f32::MAX, f32::MIN];
    for _ in 0..1200 {
        sim.tick();
        for (a, b) in shut.iter().zip(origins(&sim, boss)) {
            range = [range[0].min(b - a), range[1].max(b - a)];
        }
    }
    eprintln!("lids move by {range:?} of their sprite");
    assert!(range[1] - range[0] > 0.4, "awake: {range:?}");
    let worm = sim
        .spawn_character(&c.characters, "Endworm", [-30_000.0, 0.0])
        .expect("Endworm");
    let mut least = 0.0f32;
    for _ in 0..1200 {
        sim.tick();
        let (_, rd) = sim.character(worm).expect("worm");
        let teeth = rd.limbs.iter().map(|l| l.blink.timer);
        least = teeth.fold(least, f32::min);
    }
    eprintln!("the Endworm's timers go down to {least:.2} s");
    assert!(least < -1.0);
}

/// `pets.md` §3, `ai-human.md` §6.8, `ai-enemy.md` §4.3: a pet goes for
/// whatever has hurt its owner, and for the crew an owner turns on.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn pets_defend_their_owner() {
    use abyssal_content::jobs::Team;
    let c = content();
    let mut sim = humpback();
    let at = room(&sim);
    let owner = crew_member(&mut sim, at);
    let pet = sim
        .spawn_creature(&c.characters, "Mudraptor_pet", [at[0] + 60.0, at[1]], "")
        .expect("pet");
    sim.set_pet_owner(pet, Some(owner));
    let foe = sim
        .spawn_creature(&c.characters, "Crawler", [at[0] - 150.0, at[1]], "")
        .expect("crawler");
    run(&mut sim, 1.0);
    sim.report_ai_attack(owner, Some(foe), 5.0);
    let mut struck = false;
    until(&mut sim, 10.0, |sim| {
        struck |= sim.enemy_target(pet) == Some(foe);
        struck
    });
    assert!(
        struck,
        "it goes for the crawler: {:?}",
        sim.enemy_state(pet)
    );

    // An outpost owner that turns on the crew.
    let owner = human(&mut sim, at);
    sim.set_character_team(owner, Team::FriendlyNpc);
    sim.set_pet_owner(pet, Some(owner));
    assert!(sim.mark_team_hostile(owner, Team::Team1));
    let marked = sim.enemy_ai(pet).expect("pet").attackers.len();
    assert!(marked > 0, "the crew counts as its attackers");
}

/// `afflictions.md` §7.2: whom monsters leave alone they leave alone as a
/// husk too.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_spared_human_stays_spared_as_a_husk() {
    let mut sim = humpback();
    let at = room(&sim);
    let id = crew_member(&mut sim, at);
    sim.ignored_by_enemies(id);
    sim.apply_affliction(id, "huskinfection", 99.0, None, true);
    let turned = until(&mut sim, 120.0, |sim| !species(sim, "humanhusk").is_empty());
    assert!(turned.is_some(), "it turns");
    let husk = species(&sim, "humanhusk")[0];
    let spared = sim
        .character_health(husk)
        .is_some_and(|h| h.flags.iter().any(|f| f == "ignoredbyenemyai"));
    assert!(spared);
}

/// In a multiplayer round a creature's belongings come with the next tick, after everything the
/// round is built of (`net-missions.md` §3.2); alone they are there at once.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn belongings_come_later_in_multiplayer() {
    let c = content();
    let carries = |p: &abyssal_content::characters::CharacterPrefab| {
        let layout = p.inventory_layout("abc");
        !p.params.humanoid && layout.is_some_and(|l| !l.items.is_empty())
    };
    let species = { c.characters.species.iter() }
        .find(|p| carries(p))
        .map(|p| p.identifier.clone())
        .expect("a creature that carries something");
    for multiplayer in [false, true] {
        let mut sim = humpback();
        sim.set_multiplayer(multiplayer);
        let id = sim
            .spawn_creature(&c.characters, &species, [200.0, 6000.0], "abc")
            .expect("the creature");
        assert_eq!(sim.held_and_worn_items(id).is_empty(), multiplayer);
        sim.tick();
        assert!(!sim.held_and_worn_items(id).is_empty(), "{species}");
    }
}
