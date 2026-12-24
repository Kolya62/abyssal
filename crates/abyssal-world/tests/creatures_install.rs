// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Creatures in the campaign save, with the install's content
//! (`docs/specs/pets.md` §10): a pet keeps its owner, its needs and what it
//! carries; what is left in an outpost is not saved. Everything is written to a temporary
//! folder. `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world
//! --test creatures_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Instant;

use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::{EntityOrder, HullState};
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::campaign::round_state::update;
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

mod install;
use install::{Scratch, content};

fn session(content: &RoundContent, scratch: &Scratch) -> GameSession {
    let root = GameInstall::discover(None).unwrap().root;
    let sub = CaseInsensitiveResolver::new()
        .resolve(&root.join("Content/Submarines/Humpback.sub"))
        .unwrap()
        .path;
    let crew = ["captain", "mechanic"].map(|j| (j.to_owned(), format!("The {j}")));
    let setup = NewCampaignSetup {
        sub,
        save_path: scratch.0.join("Pets.save"),
        seed: "pets".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: crew.to_vec(),
    };
    GameSession::new_campaign(setup, content, 1).unwrap()
}

fn start(content: &RoundContent, s: GameSession) -> BuiltRound {
    start_campaign_round(content, s, &JobContext::detached()).unwrap()
}

fn run(round: &mut BuiltRound, content: &RoundContent, ticks: usize) {
    for _ in 0..ticks {
        round.sim.tick();
        update(&mut round.view(), content, 1.0 / 60.0);
    }
}

fn species(sim: &Simulation, name: &str) -> Vec<EntityId> {
    sim.character_briefs()
        .iter()
        .filter(|c| c.species.eq_ignore_ascii_case(name) && c.alive)
        .map(|c| c.id)
        .collect()
}

/// In the widest dry room of the crew's submarine.
fn aboard(round: &BuiltRound) -> [f32; 2] {
    let world = round.sim.world();
    let main = round.info.main_sub;
    let rect = world
        .resource::<EntityOrder>()
        .hulls
        .iter()
        .filter_map(|&h| world.get::<HullState>(h))
        .filter(|h| h.sub == main && h.water <= 0.0)
        .map(|h| h.rect)
        .max_by_key(|r| r.w)
        .unwrap();
    let origin = round.sim.physics().submarine_world_position(main).unwrap();
    [
        origin[0] + (rect.x + rect.w / 2) as f32,
        origin[1] + (rect.y - rect.h) as f32 + 60.0,
    ]
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_pet_comes_back_from_a_save() {
    let content = Arc::new(content());
    let builder = RoundBuilderImpl::new(Arc::clone(&content));
    let scratch = Scratch::new("pet-save");
    let mut round = start(&content, session(&content, &scratch));
    run(&mut round, &content, 30);
    let owner = round.info.crew[1];
    let outside = round.sim.character_brief(owner).unwrap();
    assert_ne!(outside.sub, Some(round.info.main_sub), "in the outpost");
    let at = aboard(&round);
    let pet = round
        .sim
        .spawn_creature(&content.characters, "Peanut", at, "pet seed")
        .unwrap();
    round
        .sim
        .spawn_creature(&content.characters, "Crawler", outside.position, "monster")
        .unwrap();
    round.sim.play_with(pet, owner);
    if let Some(p) = round.sim.pet_mut(pet) {
        p.hunger = 33.0;
        p.happiness = 71.0;
    }
    let request = builder.capture_save(&mut round).unwrap().unwrap();
    let path = request.path.clone();
    request.payload.write(&path, false).unwrap();

    let loaded = GameSession::load(&path, &path, &content, 1).unwrap();
    let saved = loaded.campaign().unwrap().creatures.list.clone();
    assert_eq!(saved.len(), 1, "the monster stays in the outpost");
    let mut second = start(&content, loaded);
    let pets = species(&second.sim, "Peanut");
    assert_eq!(pets.len(), 1);
    // With the DLC the outpost remembers what lives there
    // (`home-harbor/09-animals.md` §4); it did not come aboard.
    let aboard = |id: &EntityId| {
        let b = second.sim.character_brief(*id);
        b.is_some_and(|b| b.sub == Some(second.info.main_sub))
    };
    assert!(!species(&second.sim, "Crawler").iter().any(aboard));
    let p = second.sim.pet(pets[0]).unwrap();
    eprintln!("hunger {}, happiness {}", p.hunger, p.happiness);
    assert!((p.hunger - 33.0).abs() < 0.5 && (p.happiness - 71.0).abs() < 0.5);
    assert_eq!(second.sim.pet_owner(pets[0]), Some(second.info.crew[1]));
    // Once more: still one pet.
    run(&mut second, &content, 60);
    let request = builder.capture_save(&mut second).unwrap().unwrap();
    request.payload.write(&path, false).unwrap();
    let again = GameSession::load(&path, &path, &content, 1).unwrap();
    assert_eq!(again.campaign().unwrap().creatures.list.len(), 1);
}

/// What the pets, husks and visions cost: a crew of six on Humpback, with
/// and without eight pets.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_time_of_a_tick() {
    let content = Arc::new(content());
    let scratch = Scratch::new("pet-ticks");
    let mut round = start(&content, session(&content, &scratch));
    run(&mut round, &content, 300);
    let time = |round: &mut BuiltRound| {
        let t = Instant::now();
        run(round, &content, 1200);
        t.elapsed().as_secs_f64() / 1200.0 * 1000.0
    };
    let alone = time(&mut round);
    let at = round
        .sim
        .character_brief(round.info.crew[0])
        .unwrap()
        .position;
    for i in 0..8 {
        round
            .sim
            .spawn_creature(&content.characters, "Peanut", at, &format!("{i}"))
            .unwrap();
    }
    run(&mut round, &content, 300);
    let with = time(&mut round);
    eprintln!("tick {alone:.3} ms, with 8 pets {with:.3} ms");
}
