// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Somebody in the deconstructor of a campaign submarine, and what closed
//! things say, with the install's content (`docs/specs/fabricators.md` §4.9,
//! `docs/specs/doors.md` §5.3).
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test
//! occupant_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use std::sync::Arc;

use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::{Force, InteractionEvent};
use abyssal_sim::sim::item_view::ItemPlace;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::campaign::round_state::update;
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

mod install;
use install::{Scratch, content};

fn start(content: &RoundContent, scratch: &Scratch) -> BuiltRound {
    let root = GameInstall::discover(None).unwrap().root;
    let path = root.join("Content/Submarines/Humpback.sub");
    let crew = ["captain", "mechanic", "assistant"];
    let setup = NewCampaignSetup {
        sub: CaseInsensitiveResolver::new().resolve(&path).unwrap().path,
        save_path: scratch.0.join("Machine.save"),
        seed: "machine".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: crew.map(|j| (j.to_owned(), format!("The {j}"))).to_vec(),
    };
    let s = GameSession::new_campaign(setup, content, 1).unwrap();
    start_campaign_round(content, s, &JobContext::detached()).unwrap()
}

fn run(round: &mut BuiltRound, content: &RoundContent, seconds: f32) {
    for _ in 0..(seconds * 60.0) as usize {
        round.sim.tick();
        update(&mut round.view(), content, 1.0 / 60.0);
    }
}

fn machine(sim: &Simulation, sub: usize) -> EntityId {
    let all = sim.item_saves();
    let mut of_sub = all
        .iter()
        .filter(|i| i.sub == sub && i.place == ItemPlace::Free);
    of_sub.find(|i| i.identifier == "deconstructor").unwrap().id
}

fn contents(sim: &Simulation, id: EntityId, container: usize) -> Vec<EntityId> {
    let store = sim.inventories().unwrap();
    store
        .get(store.owned_by(id)[container])
        .unwrap()
        .all_items()
}

/// Puts `who` into the machine by the hands of `by`.
fn put(
    round: &mut BuiltRound,
    content: &RoundContent,
    by: EntityId,
    who: EntityId,
    into: EntityId,
) {
    let sim = &mut round.sim;
    let (rect, _) = sim.item_interaction_rects(into).unwrap();
    let front = [rect[0] + rect[2] / 2.0, rect[1] - rect[3] / 2.0];
    for c in [by, who] {
        assert!(sim.teleport_character(c, front));
    }
    assert!(sim.set_character_input(by, Some(MovementInput::default())));
    assert!(sim.set_character_stun(who, 90.0, false));
    run(round, content, 0.5);
    let sim = &mut round.sim;
    assert!(sim.set_selected_character(by, Some(who)));
    let prompts = sim.interaction_prompts(by, into);
    assert!(
        prompts
            .iter()
            .any(|p| p.visible && p.msg == "ItemMsgPutInside"),
        "{prompts:?}"
    );
    sim.try_interact(by, into, Force::Use);
    run(round, content, 0.5);
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_deconstructor_takes_a_person_apart() {
    let content = Arc::new(content());
    let builder = RoundBuilderImpl::new(Arc::clone(&content));
    let scratch = Scratch::new("machine");
    let mut round = start(&content, &scratch);
    run(&mut round, &content, 2.0);
    let decon = machine(&round.sim, round.info.main_sub);
    let [_, mechanic, victim] = round.info.crew[..] else {
        panic!("crew")
    };
    let owned = {
        let store = round.sim.inventories().unwrap();
        let inv = store.character_inventory(victim).unwrap();
        store.get(inv).unwrap().all_items()
    };
    assert!(!owned.is_empty());
    put(&mut round, &content, mechanic, victim, decon);
    let inside = contents(&round.sim, decon, 0);
    assert_eq!(inside.len(), 1);
    assert_eq!(round.sim.occupant(inside[0]), Some(victim));
    let picture = round.sim.occupant_picture(inside[0]).unwrap();
    assert_eq!(picture.attr("sourcerect"), Some("512,128,64,64"));
    let prompts = round.sim.interaction_prompts(mechanic, decon);
    assert!(
        prompts
            .iter()
            .any(|p| p.visible && p.msg == "ItemMsgTakeOut"),
        "{prompts:?}"
    );
    round
        .sim
        .set_deconstructor_active(decon, true, Some(mechanic));
    let vitality = |sim: &Simulation| sim.character_health(victim).map(|h| h.vitality);
    let mut seconds = 0;
    let mut before = vitality(&round.sim).unwrap();
    eprintln!("vitality {before}");
    while round.sim.character_brief(victim).is_some() && seconds < 90 {
        run(&mut round, &content, 1.0);
        seconds += 1;
        if seconds % 5 == 0
            && let Some(now) = vitality(&round.sim)
        {
            eprintln!("{seconds} s: vitality {now}");
            assert!(now < before, "it hurts");
            before = now;
        }
    }
    eprintln!("gone after {seconds} s");
    assert!((10..=45).contains(&seconds), "{seconds}");
    // Everything the victim had is in the output or on the floor.
    let all = round.sim.item_saves();
    for id in owned {
        let there = all.iter().find(|i| i.id == id);
        assert!(
            there.is_some_and(|i| !matches!(i.place, ItemPlace::Character { .. })),
            "{id:?}"
        );
    }
    let output = contents(&round.sim, decon, 1);
    let kinds: Vec<&str> = output
        .iter()
        .filter_map(|id| all.iter().find(|i| i.id == *id))
        .map(|i| i.identifier.as_str())
        .collect();
    eprintln!("output: {kinds:?}");
    assert_eq!(output.len(), 5, "full");
    assert!(all.iter().any(|i| i.identifier == "humanmeat"));
    // One less in the save, and nobody waits in the machine.
    let request = builder.capture_save(&mut round).unwrap().unwrap();
    let path = request.path.clone();
    request.payload.write(&path, false).unwrap();
    let loaded = GameSession::load(&path, &path, &content, 1).unwrap();
    assert_eq!(loaded.campaign().unwrap().crew.characters.len(), 2);
}

/// Somebody is in the machine while the game is saved: after loading they
/// stand beside it, and the item that stood for them is gone.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_save_lets_everybody_out() {
    let content = Arc::new(content());
    let builder = RoundBuilderImpl::new(Arc::clone(&content));
    let scratch = Scratch::new("machine-save");
    let mut round = start(&content, &scratch);
    run(&mut round, &content, 2.0);
    let decon = machine(&round.sim, round.info.main_sub);
    let (by, who) = (round.info.crew[1], round.info.crew[2]);
    put(&mut round, &content, by, who, decon);
    assert_eq!(contents(&round.sim, decon, 0).len(), 1);
    let request = builder.capture_save(&mut round).unwrap().unwrap();
    let path = request.path.clone();
    request.payload.write(&path, false).unwrap();
    let loaded = GameSession::load(&path, &path, &content, 1).unwrap();
    let mut second = start_campaign_round(&content, loaded, &JobContext::detached()).unwrap();
    assert_eq!(second.info.crew.len(), 3);
    run(&mut second, &content, 0.1);
    let decon = machine(&second.sim, second.info.main_sub);
    assert!(contents(&second.sim, decon, 0).is_empty());
}

/// Every door and button of the submarine and the outpost for somebody
/// without a card: whoever is refused with words gets words that exist.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn closed_doors_of_the_install_say_why() {
    let content = Arc::new(content());
    let scratch = Scratch::new("doors");
    let mut round = start(&content, &scratch);
    run(&mut round, &content, 1.0);
    let who = round.info.crew[2];
    let sim = &mut round.sim;
    // Without anything in the pockets.
    let carried = {
        let store = sim.inventories().unwrap();
        store
            .get(store.character_inventory(who).unwrap())
            .unwrap()
            .all_items()
    };
    for i in carried {
        sim.remove_item(i);
    }
    assert!(sim.set_character_input(who, Some(MovementInput::default())));
    let mut said = std::collections::BTreeMap::<(String, String), usize>::new();
    let mut silent = 0;
    for i in sim.item_saves() {
        if !matches!(i.place, ItemPlace::Free) {
            continue;
        }
        let Some((r, _)) = sim.item_interaction_rects(i.id) else {
            continue;
        };
        for key in [Force::Select, Force::Use] {
            sim.teleport_character(who, [r[0] + r[2] / 2.0, r[1] - r[3] / 2.0]);
            sim.take_interaction_events();
            sim.try_interact(who, i.id, key);
            sim.select_item(who, None);
            let mut any = false;
            for e in sim.take_interaction_events() {
                if let InteractionEvent::Refused { notice, .. } = e {
                    any = true;
                    let kind = i.identifier.clone();
                    *said.entry((kind, notice.text)).or_default() += 1;
                }
            }
            silent += usize::from(!any);
        }
    }
    eprintln!("{silent} tries without a word");
    for ((kind, text), n) in &said {
        let shown = content.texts.english.get(text);
        eprintln!("{n} {kind}: {text} = {shown:?}");
        assert!(shown.is_some_and(|t| !t.is_empty()), "{text}");
    }
    let texts: Vec<&str> = said.keys().map(|(_, t)| t.as_str()).collect();
    assert!(texts.contains(&"DoorMsgCannotOpen"), "{texts:?}");
    assert!(texts.contains(&"ItemMsgUnauthorizedAccess"), "{texts:?}");
}
