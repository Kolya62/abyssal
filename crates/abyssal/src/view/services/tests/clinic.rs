// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Healing in the clinic of a city.

use abyssal_world::services::clinic::{patients, treatments};

use super::*;

impl Game {
    fn hurt(&mut self, id: EntityId, what: &[(&str, f32)]) {
        for (affliction, strength) in what {
            assert!(
                self.round
                    .sim
                    .apply_affliction(id, affliction, *strength, Some(0), true),
                "{affliction}"
            );
        }
        self.round.sim.tick();
    }

    fn entry(&self, id: EntityId) -> (i32, Rect) {
        let identity = self
            .round
            .sim
            .character_info(id)
            .expect("an info")
            .original_identity_hash();
        let at = self.services.clinic.screen.entry_of(identity);
        (identity, at.expect("an entry"))
    }

    fn healthy(&self, what: &str) {
        let problems = self.services.clinic.screen.layout_problems();
        assert!(problems.is_empty(), "{what}: {problems:#?}");
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn the_healed_stay_healed() {
    let content = load();
    let dir = Folder::new("clinic");
    let mut g = Game::new(&content, &dir, "English", (1920, 1080), 1_000_000);
    let [ann, bo, cid] = g.round.info.crew[..] else {
        panic!("three of a crew");
    };
    g.hurt(
        bo,
        &[("lacerations", 30.0), ("burn", 20.0), ("bitewounds", 20.0)],
    );
    g.hurt(cid, &[("gunshotwound", 15.0)]);
    g.visit(InteractionType::MedicalClinic);
    g.picture("clinic-start");
    let all = patients(&g.round.view());
    assert_eq!(all.len(), 3);
    let c = Arc::clone(&g.content);
    let offered = treatments(&g.round.view(), &c, bo);
    for t in &offered {
        eprintln!("{t:?}");
        assert!(t.price > 0);
    }
    assert!(offered.len() >= 3);
    assert!(treatments(&g.round.view(), &c, ann).is_empty());
    // Two of Bo's, and everything of Cid's through the big button.
    let (who, at) = g.entry(bo);
    g.click(at);
    g.picture("clinic-list");
    for row in 0..2 {
        let add = g.services.clinic.screen.add_button(row).expect("a row");
        g.click(add);
    }
    assert!(g.sounds.contains(&UiSound::Cart));
    g.picture("clinic-added");
    let (_, at) = g.entry(cid);
    g.click(at);
    let everything = g.services.clinic.screen.treat_all_button().expect("button");
    g.click(everything);
    let total = g.services.clinic.model.total;
    let pending: Vec<String> = {
        let view = g.round.view();
        let list = abyssal_world::services::clinic::pending(&view).expect("a list");
        assert_eq!(list.pending.len(), 2);
        assert_eq!(list.total(), total);
        let bo = list.entry(who).expect("Bo's");
        bo.treatments.iter().map(|t| t.affliction.clone()).collect()
    };
    assert_eq!(pending.len(), 2);
    let before = g.balance();
    let [_, heal, _] = g.services.clinic.screen.buttons().expect("buttons");
    g.click(heal);
    assert!(g.sounds.contains(&UiSound::ConfirmTransaction));
    assert_eq!(g.balance(), before - total);
    g.picture("clinic-healed");
    let left = |g: &mut Game, id: EntityId| -> Vec<String> {
        let c = Arc::clone(&g.content);
        treatments(&g.round.view(), &c, id)
            .into_iter()
            .map(|t| t.affliction)
            .collect()
    };
    let rest = left(&mut g, bo);
    eprintln!("Bo still has {rest:?}");
    assert!(!rest.is_empty() && rest.iter().all(|a| !pending.contains(a)));
    assert!(left(&mut g, cid).is_empty());
    g.healthy("healed");
    let mut next = g.reload(&content, "English");
    assert_eq!(next.balance(), before - total);
    let [_, bo, cid] = next.round.info.crew[..] else {
        panic!("three of a crew");
    };
    let rest = left(&mut next, bo);
    assert!(
        !rest.is_empty() && rest.iter().all(|a| !pending.contains(a)),
        "{rest:?}"
    );
    assert!(left(&mut next, cid).is_empty());
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn no_text_leaves_its_place() {
    let content = load();
    let dir = Folder::new("clinic-layout");
    let many = [
        ("lacerations", 60.0),
        ("burn", 40.0),
        ("huskinfection", 90.0),
        ("opiateaddiction", 50.0),
        ("concussion", 10.0),
        ("radiationsickness", 60.0),
        ("gunshotwound", 20.0),
        ("bitewounds", 20.0),
        ("nausea", 50.0),
    ];
    for language in LANGUAGES {
        for size in SIZES {
            let what = format!("{language} {size:?}");
            let mut g = Game::new(&content, &dir, language, size, 1_999_999_999);
            let crew = g.round.info.crew.clone();
            g.round.sim.rename_character(crew[1], LONG);
            for id in &crew {
                g.hurt(*id, &many);
            }
            {
                let s = g.round.session.as_mut().expect("session");
                let here = s.map.current_location.expect("location");
                s.map.locations[here].price_multiplier = 40.0;
            }
            g.visit(InteractionType::MedicalClinic);
            g.healthy(&what);
            let [everyone, ..] = g.services.clinic.screen.buttons().expect("buttons");
            g.click(everyone);
            g.healthy(&format!("{what}, everybody"));
            let (_, at) = g.entry(crew[1]);
            g.click(at);
            g.healthy(&format!("{what}, somebody"));
            g.picture(&format!("clinic-{language}-{}", size.0));
            eprintln!("{what}: fits");
        }
    }
}

/// The outpost does not heal those it fights, unless its own people of an
/// event began the fight (§6 "Heal" step 2).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn a_fight_closes_the_clinic_but_not_for_the_attacked() {
    use abyssal_sim::sim::ai::conduct::{EventCombat, set_event_combat};
    use abyssal_world::services::clinic::{Healed, add_everybody, heal};
    let content = load();
    let dir = Folder::new("clinic-fight");
    let mut g = Game::new(&content, &dir, "English", (1280, 720), 1_000_000);
    let crew = g.round.info.crew.clone();
    g.hurt(crew[1], &[("lacerations", 30.0)]);
    let c = Arc::clone(&g.content);
    add_everybody(&mut g.round.view(), &c);
    // Hitting the doctor brings the guards.
    let sim = &mut g.round.sim;
    let me = sim.controlled().expect("somebody");
    let doctor = sim
        .npc_views()
        .into_iter()
        .find(|v| v.kind == InteractionType::MedicalClinic)
        .expect("a doctor")
        .id;
    let at = sim.npc_position(doctor).expect("the doctor");
    sim.teleport_character(me, [at[0] - 60.0, at[1]]);
    (0..10).for_each(|_| sim.tick());
    sim.ai_report_attack(doctor, Some(me), 30.0);
    let fighters = |sim: &abyssal_sim::Simulation| -> Vec<EntityId> {
        let all = sim.character_briefs();
        let ids = all.iter().map(|b| b.id);
        ids.filter(|&i| sim.ai_fights(i) == Some(me)).collect()
    };
    for _ in 0..300 {
        sim.tick();
        if !fighters(sim).is_empty() {
            break;
        }
    }
    assert!(!fighters(sim).is_empty(), "nobody fights");
    assert_eq!(heal(&mut g.round.view(), &c), Some(Healed::Refused));
    let sim = &mut g.round.sim;
    let angry = fighters(sim);
    eprintln!("{} fight", angry.len());
    for i in angry {
        let world = sim.world_mut();
        let e = world.resource::<abyssal_sim::sim::EntityIndex>().get(i);
        let began = EventCombat {
            instigator: true,
            guard_reaction: None,
            witness_reaction: None,
        };
        set_event_combat(world, e.expect("it"), began);
    }
    assert_ne!(heal(&mut g.round.view(), &c), Some(Healed::Refused));
}
