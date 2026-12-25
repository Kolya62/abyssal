// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The install's talents (`docs/specs/talents/`): what each one needs, a
//! campaign crew that learns, is saved, loaded and still acts, and what the
//! talents cost in time. Everything is written to temporary folders.
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test
//! talents_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use abyssal_content::talents::program::{TalentProgram, Trigger};
use abyssal_content::talents::record::IdentifierSet;
use abyssal_content::talents::stats::{ItemStat, StatType};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::EntityIndex;
use abyssal_sim::sim::talents::AbilityObject;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::campaign::round_state::update;
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

mod install;
use install::{Scratch, content};

const JOBS: [&str; 6] = [
    "captain",
    "engineer",
    "mechanic",
    "securityofficer",
    "medicaldoctor",
    "assistant",
];

fn session(content: &RoundContent, scratch: &Scratch) -> GameSession {
    let root = GameInstall::discover(None).unwrap().root;
    let sub = CaseInsensitiveResolver::new()
        .resolve(&root.join("Content/Submarines/Humpback.sub"))
        .unwrap()
        .path;
    let crew = JOBS.map(|j| (j.to_owned(), format!("The {j}")));
    let setup = NewCampaignSetup {
        sub,
        save_path: scratch.0.join("Talents.save"),
        seed: "talents".to_owned(),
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

/// The table of all talents: each is read without an error, can be learned
/// by a body and lives through every trigger.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn every_vanilla_talent_has_what_it_needs() {
    let content = content();
    let scratch = Scratch::new("talent-table");
    let mut round = start(&content, session(&content, &scratch));
    run(&mut round, &content, 60);
    let talents = Arc::clone(&content.crew.talents);
    assert!(talents.errors.is_empty(), "{:?}", talents.errors);
    let mut home: BTreeMap<String, String> = BTreeMap::new();
    for tree in &talents.trees {
        for (sub, stage) in tree
            .subtrees
            .iter()
            .flat_map(|s| s.stages.iter().map(move |x| (s, x)))
        {
            for t in &stage.talents {
                let place = format!("{}/{}", tree.job, sub.identifier);
                home.insert(t.to_ascii_lowercase(), place);
            }
        }
    }
    let who = round.info.crew.clone();
    for (i, t) in talents.talents.iter().enumerate() {
        let c = who[i % who.len()];
        let program: Option<Arc<TalentProgram>> = round.sim.talent_program(&t.identifier);
        let program = program.unwrap_or_else(|| panic!("{} has no program", t.identifier));
        assert!(
            program.errors.is_empty(),
            "{}: {:?}",
            t.identifier,
            program.errors
        );
        round.sim.give_talent(c, &t.identifier);
        assert!(
            round
                .sim
                .active_talents(c)
                .iter()
                .any(|x| x.eq_ignore_ascii_case(&t.identifier)),
            "{} acts",
            t.identifier
        );
        let place = home.get(&t.identifier.to_ascii_lowercase());
        eprintln!(
            "{:<40} {:<40} {} groups, {} recipes",
            place.map_or("(no tree)", String::as_str),
            t.identifier,
            program.groups.len(),
            program.recipes.len()
        );
    }
    eprintln!("{} talents", talents.talents.len());
    // Every trigger, with an item and a character to look at.
    let item = round.sim.item_saves()[0].id;
    let e = |sim: &Simulation, id: EntityId| sim.world().resource::<EntityIndex>().get(id);
    for &trigger in Trigger::ALL {
        for &c in &who {
            let mut o = AbilityObject {
                character: e(&round.sim, who[0]),
                item: e(&round.sim, item),
                ..AbilityObject::value(1.0)
            };
            round.sim.raise_talents(c, trigger, &mut o);
        }
    }
    run(&mut round, &content, 1200);
}

/// Unlocks what the points allow, stage by stage.
fn learn(sim: &mut Simulation, c: EntityId) -> Vec<String> {
    let crew = Arc::clone(&sim.crew_content());
    let info = sim.character_info(c).unwrap().clone();
    let job = info.job.as_ref().unwrap().identifier().to_owned();
    let tree = Arc::clone(crew.talents.tree(&job).unwrap());
    let mut wanted = IdentifierSet::default();
    for stage in tree.subtrees.iter().flat_map(|s| &s.stages) {
        for t in stage.talents.iter().take(stage.max_chosen_talents as usize) {
            if tree.viable(&info, t, &wanted) {
                wanted.insert(t);
            }
        }
    }
    let chosen = tree.check_selection(&info, &wanted);
    for t in chosen.iter() {
        assert!(sim.give_talent(c, t), "{t}");
    }
    chosen.iter().map(str::to_owned).collect()
}

#[derive(Debug, PartialEq)]
struct Now {
    name: String,
    talents: Vec<String>,
    stats: Vec<(&'static str, f32)>,
    skills: Vec<(String, f32)>,
}

/// What the talents give for good. Bonuses for standing near somebody last a second, are gone and
/// come back with every step, and no save keeps them.
fn now(sim: &Simulation, content: &RoundContent, crew: &[EntityId]) -> Vec<Now> {
    let afflictions = &content.characters.afflictions.prefabs;
    let passing = |c: EntityId, s: StatType| -> f32 {
        let health = sim.character_health(c).unwrap();
        { health.afflictions() }
            .map(|(a, _)| (a, &afflictions[a.prefab]))
            .filter(|(_, p)| p.affliction_type.eq_ignore_ascii_case("talentbuff"))
            .map(|(a, p)| a.stat_value(p, s.key()))
            .sum()
    };
    crew.iter()
        .map(|&c| {
            let info = sim.character_info(c).unwrap();
            let lasting = |s: StatType| (sim.stat(c, s) - passing(c, s)) * 1000.0;
            let stat = |s: &StatType| (s.name(), lasting(*s).round() / 1000.0);
            Now {
                name: info.name.clone(),
                talents: sim.active_talents(c),
                stats: StatType::ALL
                    .iter()
                    .map(stat)
                    .filter(|(_, v)| *v != 0.0)
                    .collect(),
                skills: info.job.as_ref().map_or_else(Vec::new, |j| {
                    j.skills
                        .iter()
                        .map(|s| (s.identifier.clone(), sim.skill_level(c, &s.identifier)))
                        .collect()
                }),
            }
        })
        .collect()
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_crew_keeps_its_talents_over_a_save() {
    let content = Arc::new(content());
    let builder = RoundBuilderImpl::new(Arc::clone(&content));
    let scratch = Scratch::new("talent-save");
    let mut round = start(&content, session(&content, &scratch));
    run(&mut round, &content, 30);
    let crew = round.info.crew.clone();
    for &c in &crew {
        // Level 8.
        round.sim.give_experience(c, 16_600);
        let got = learn(&mut round.sim, c);
        assert!(got.len() >= 6, "{got:?}");
    }
    // Long enough for every group that runs by time.
    run(&mut round, &content, 3700);
    let before = now(&round.sim, &content, &crew);
    let devices = |sim: &Simulation| -> Vec<(String, ItemStat, f32)> {
        let mut out = Vec::new();
        for i in sim.item_saves() {
            for s in sim.item_stats(i.id) {
                out.push((i.identifier.clone(), s.stat, s.value));
            }
        }
        out.sort_by(|a, b| a.partial_cmp(b).unwrap());
        out
    };
    let machines = devices(&round.sim);
    for m in &before {
        eprintln!("{m:?}");
    }
    eprintln!("{machines:?}");
    assert!(before.iter().any(|m| !m.stats.is_empty()));
    let request = builder.capture_save(&mut round).unwrap().unwrap();
    let path = request.path.clone();
    request.payload.write(&path, false).unwrap();
    let loaded = GameSession::load(&path, &path, &content, 1).unwrap();
    let records = loaded.campaign().unwrap().crew.characters.clone();
    let mut second = start(&content, loaded);
    let crew = second.info.crew.clone();
    run(&mut second, &content, 3700);
    let after = now(&second.sim, &content, &crew);
    for (a, b) in before.iter().zip(&after) {
        assert_eq!(a.talents, b.talents, "{}", a.name);
        assert_eq!(a.stats, b.stats, "{}", a.name);
        assert_eq!(a.skills.len(), b.skills.len());
    }
    assert_eq!(machines, devices(&second.sim));
    // Written again, the records say the same.
    let request = builder.capture_save(&mut second).unwrap().unwrap();
    request.payload.write(&path, false).unwrap();
    let again = GameSession::load(&path, &path, &content, 1).unwrap();
    for (a, b) in records
        .iter()
        .zip(&again.campaign().unwrap().crew.characters)
    {
        let ids = |r: &abyssal_formats::save::session::CharacterInfo| -> Vec<String> {
            r.talents
                .talents
                .iter()
                .map(|t| t.identifier.clone())
                .collect()
        };
        assert_eq!(ids(a), ids(b));
        assert_eq!(a.saved_stats.stats.len(), b.saved_stats.stats.len());
        assert_eq!(a.experience_points, b.experience_points);
    }
}

/// What a tick costs with a crew without talents and with talents.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_time_of_a_tick() {
    let content = content();
    let scratch = Scratch::new("talent-time");
    let mut round = start(&content, session(&content, &scratch));
    run(&mut round, &content, 600);
    let time = |round: &mut BuiltRound| {
        let mut all: Vec<f64> = (0..1200)
            .map(|_| {
                let t = Instant::now();
                round.sim.tick();
                t.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        all.sort_by(f64::total_cmp);
        (
            all[all.len() / 2],
            all.iter().sum::<f64>() / all.len() as f64,
        )
    };
    // Two windows without talents: how much the round changes by itself.
    let without = [time(&mut round), time(&mut round)];
    for c in round.info.crew.clone() {
        round.sim.give_experience(c, 16_600);
        learn(&mut round.sim, c);
    }
    let with = [time(&mut round), time(&mut round)];
    // The same crew after a reset.
    for c in round.info.crew.clone() {
        round
            .sim
            .edit_character_info(c, |i| i.talents.refund_points = 1);
        assert!(round.sim.reset_talents(c));
    }
    let again = time(&mut round);
    // What asking costs when nobody listens.
    let c = round.info.crew[0];
    let t = Instant::now();
    for _ in 0..1_000_000 {
        round
            .sim
            .raise_talents(c, Trigger::OnGiveOrder, &mut AbilityObject::default());
    }
    let asking = t.elapsed().as_secs_f64() * 1e3;
    for c in round.info.crew.clone() {
        round.sim.give_experience(c, 16_600);
        learn(&mut round.sim, c);
    }
    // Only the groups that go by time, called by hand.
    let t = Instant::now();
    for _ in 0..1000 {
        round.sim.run_talent_intervals();
    }
    let own = t.elapsed().as_secs_f64() * 1e3;
    eprintln!(
        "tick, median/mean µs: without talents {without:.0?}, with {with:.0?}, \
         without again {again:.0?}; the interval groups of 6 bodies {own:.2} µs; \
         a trigger nobody waits for {asking:.0} ns"
    );
}
