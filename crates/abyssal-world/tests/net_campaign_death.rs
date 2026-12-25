// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Dying in a multiplayer campaign with hand-written fixtures: what it costs to come back at once or
//! with the next round, permanent death, the experience some leave behind, and going on as a bot.
//!
//! Rules: `docs/specs/net-campaign.md` §7.4, §14.2, §14.3.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use abyssal_formats::save::character_data_path;
use abyssal_formats::save::session::{
    CampaignKind, CharacterData, PlayerRecord, SavedStat, UNAUTHENTICATED,
};
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::health::{CauseOfDeath, CauseOfDeathType};
use abyssal_sim::sim::purse::Purse;
use abyssal_world::campaign::death::{self, Death, Entrance, Losses};
use abyssal_world::campaign::money::{self, Actor, on_behalf_of};
use abyssal_world::campaign::players::{self, Who};
use abyssal_world::campaign::round_state::CampaignRole;
use abyssal_world::campaign::takeover::{self, Stand};
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent, start_campaign_round};
use abyssal_world::services::hiring::{self, bench, replace};
use abyssal_world::session::multiplayer::write_character;

mod common;
use common::afflictions;
use common::town::{Folder, town, visit};

const LOSSES: Losses = Losses {
    skills: 50.0,
    at_once: 20.0,
};

fn who(name: &str) -> Who {
    Who {
        name: name.to_owned(),
        account: format!("{UNAUTHENTICATED}{name}"),
        address: "127.0.0.1".to_owned(),
    }
}

/// The round of a server in a town.
struct Table {
    content: Arc<RoundContent>,
    round: BuiltRound,
    _dir: Folder,
}

impl Table {
    fn new(name: &str) -> Self {
        let mut content = town();
        Arc::make_mut(&mut content.characters).afflictions = Arc::new(afflictions());
        let dir = Folder::new(name);
        let mut session = visit(&dir, 100_000);
        let campaign = session.campaign_mut().unwrap();
        campaign.kind = CampaignKind::MultiPlayer;
        campaign.wallet.reward_distribution = 10;
        session.players = Some(Box::default());
        let job = JobContext::detached();
        let mut round = start_campaign_round(&content, session, &job).unwrap();
        round.campaign.role = CampaignRole::Server;
        // Nobody sits at a server.
        round.sim.set_controlled(None);
        let mut view = round.view();
        hiring::prepare(&mut view, &content);
        hiring::number(&mut view);
        Self {
            content: Arc::new(content),
            round,
            _dir: dir,
        }
    }

    /// Gives a player their character, or a new one.
    fn seat(&mut self, name: &str) -> EntityId {
        let (content, round) = (&self.content, &mut self.round);
        let session = round.session.as_mut().unwrap();
        let info = players::character_of(content, session, &who(name)).unwrap_or_else(|| {
            let job = content.crew.jobs.get("mechanic").cloned().map(|j| (j, 0));
            { &mut round.sim }.create_info(&content.characters, "human", job, name)
        });
        let main = round.info.main_sub;
        let crew =
            { &mut round.sim }.spawn_crew_at(&content.characters, vec![info], main, main, &[]);
        let arrival = crew[0].clone().unwrap();
        players::arrive(content, round, &who(name), &arrival, None);
        self.controls(arrival.id);
        arrival.id
    }

    fn controls(&mut self, character: EntityId) {
        let mut all = self.round.sim.players();
        all.push(character);
        self.round.sim.set_client_characters(all);
    }

    fn kill(&mut self, character: EntityId, kind: CauseOfDeathType) {
        let cause = CauseOfDeath {
            kind,
            affliction: None,
            killer: None,
        };
        assert!(self.round.sim.net_kill(character, cause), "it has health");
    }

    /// Everybody's players are here except `gone`.
    fn watch(&mut self, here: &[&str], forever: bool) -> Vec<Death> {
        let here: Vec<Who> = here.iter().map(|n| who(n)).collect();
        for seat in &mut self.round.campaign.seats {
            seat.present = here.contains(&seat.who);
        }
        death::watch(&self.content, &mut self.round, &here, forever)
    }

    fn learn(&mut self, character: EntityId, level: f32) {
        self.round.sim.edit_character_info(character, |info| {
            for s in &mut info.job.as_mut().unwrap().skills {
                s.level = level;
            }
        });
    }

    fn record(&self, name: &str) -> &PlayerRecord {
        players::record(self.round.session.as_ref().unwrap(), &who(name)).unwrap()
    }

    fn entrance(&self, name: &str) -> Entrance {
        death::entrance(&self.round, &who(name))
    }

    /// The level of the skill whose beginners have 40 to 50.
    fn skill(&self, name: &str) -> f32 {
        let person = self.record(name).character.as_ref().unwrap();
        let skills = &person.job.as_ref().unwrap().skills;
        { skills.iter() }
            .find(|s| s.identifier == "mechanical")
            .unwrap()
            .level
    }

    /// Saves the round as at its end.
    fn save(&mut self) {
        self.round.campaign.losses = LOSSES;
        let builder = RoundBuilderImpl::new(Arc::clone(&self.content));
        builder.capture_save(&mut self.round).unwrap().unwrap();
    }

    fn members(&mut self) -> Vec<String> {
        let all = hiring::members(&self.round.view(), &self.content).into_iter();
        all.map(|m| m.info.name).collect()
    }

    fn id_of(&mut self, name: &str) -> u16 {
        let all = hiring::members(&self.round.view(), &self.content).into_iter();
        { all }.find(|m| m.info.name == name).unwrap().info.id
    }
}

#[test]
fn whoever_comes_back_at_once_pays_twice() {
    let mut t = Table::new("death-at-once");
    let cy = t.seat("Cy");
    assert_eq!(t.entrance("Cy"), Entrance::No, "they play");
    assert_eq!(t.entrance("Dee"), Entrance::New);
    t.learn(cy, 90.0);
    let purse = Purse {
        money: 70,
        salary: 25,
    };
    t.round.sim.set_purse(cy, purse);
    t.round.sim.edit_character_info(cy, |i| i.experience = 500);
    // What they had at the last save.
    let session = t.round.session.as_mut().unwrap();
    let players = session.players.as_mut().unwrap();
    let mut records = players.records.iter_mut();
    let record = records.find(|r| r.name == "Cy").unwrap();
    record.wallet.as_mut().unwrap().balance = 30;
    assert!(t.watch(&["Cy"], false).is_empty());

    t.kill(cy, CauseOfDeathType::Unknown);
    let death = Death {
        who: who("Cy"),
        forever: false,
    };
    assert_eq!(t.watch(&["Cy"], false), [death]);
    assert!(t.watch(&["Cy"], false).is_empty(), "once");
    assert_eq!(t.entrance("Cy"), Entrance::AfterDeath);
    // The record knows what they have learned, but nothing is paid yet.
    assert_eq!(t.skill("Cy"), 90.0);
    assert!(t.record("Cy").inventory.is_none());

    // The body stays behind with what it had; the skills do not need it any more.
    let had = t.round.sim.carried_items(cy).len();
    assert!(had > 0);
    t.round.sim.clear_body(cy);
    assert!(t.round.sim.character_brief(cy).is_none_or(|b| b.removed));
    let content = Arc::clone(&t.content);
    death::pay(&content, &mut t.round, &who("Cy"), LOSSES);
    // 90 → 70 → 66: what goes beyond 50 shrinks twice.
    assert!((t.skill("Cy") - 66.0).abs() < 0.01, "{}", t.skill("Cy"));
    let again = t.seat("Cy");
    let sim = &t.round.sim;
    let kept = Purse { money: 30, ..purse };
    assert_eq!(sim.purse(again), kept, "the rest stayed with the body");
    assert_eq!(sim.character_info(again).unwrap().experience, 500);
    assert_eq!(
        sim.carried_items(again).len(),
        had,
        "the job's first things"
    );
    assert_eq!(t.entrance("Cy"), Entrance::No);

    // Nothing more is taken at the end of the round.
    t.save();
    assert!((t.skill("Cy") - 66.0).abs() < 0.01);
    assert!(t.record("Cy").inventory.is_some());
}

#[test]
fn whoever_waits_pays_once_and_talents_help() {
    let mut t = Table::new("death-waits");
    let names = ["Cy", "Dee", "Eve"];
    let [cy, dee, eve] = names.map(|n| t.seat(n));
    for c in [cy, dee, eve] {
        t.learn(c, 90.0);
    }
    let resist = |t: &mut Table, who, id: &str, factor| {
        let health = t.round.sim.character_health_mut(who).unwrap();
        let entry = (id.to_owned(), "talent".to_owned(), factor);
        health.ability_resistances.push(entry);
    };
    resist(&mut t, dee, "skilllossdeath", 0.5);
    resist(&mut t, eve, "skilllossdeath", 0.0);
    resist(&mut t, eve, "skilllossrespawn", 0.25);
    for c in [cy, dee, eve] {
        t.kill(c, CauseOfDeathType::Unknown);
    }
    assert_eq!(t.watch(&names, false).len(), 3);
    // Dee's and Eve's bodies are gone before anybody asks.
    for c in [dee, eve] {
        t.round.sim.clear_body(c);
    }
    let content = Arc::clone(&t.content);
    death::pay(&content, &mut t.round, &who("Eve"), LOSSES);
    // Nothing by death; a quarter of the 20 % of what goes beyond 50.
    assert!((t.skill("Eve") - 88.0).abs() < 0.01, "{}", t.skill("Eve"));
    t.seat("Eve");
    t.save();
    assert!((t.skill("Cy") - 70.0).abs() < 0.01, "{}", t.skill("Cy"));
    assert!((t.skill("Dee") - 80.0).abs() < 0.01, "{}", t.skill("Dee"));
    assert!(t.record("Cy").inventory.is_none() && t.record("Cy").wallet.is_none());
    // The salary is another matter: the next character has it too.
    let person = t.record("Cy").character.as_ref().unwrap();
    assert_eq!(person.last_reward_distribution, 10);
}

#[test]
fn bonuses_end_with_death() {
    let mut t = Table::new("death-bonuses");
    let cy = t.seat("Cy");
    t.kill(cy, CauseOfDeathType::Unknown);
    t.watch(&["Cy"], false);
    let session = t.round.session.as_mut().unwrap();
    let records = &mut session.players.as_mut().unwrap().records;
    let person = records[0].character.as_mut().unwrap();
    let stat = |remove_on_death| SavedStat {
        value: 3.0,
        remove_on_death,
        ..SavedStat::default()
    };
    person.saved_stats.stats = vec![stat(true), stat(false)];
    t.save();
    let person = t.record("Cy").character.as_ref().unwrap();
    let left: Vec<f32> = person.saved_stats.stats.iter().map(|s| s.value).collect();
    assert_eq!(left, [0.0, 3.0]);
}

#[test]
fn whoever_has_only_left_finds_everything_again() {
    let mut t = Table::new("death-left");
    let cy = t.seat("Cy");
    let had = t.round.sim.carried_items(cy).len();
    t.learn(cy, 90.0);
    t.kill(cy, CauseOfDeathType::Disconnected);
    // Permanent death does not count that.
    assert!(t.watch(&[], true).is_empty());
    assert_eq!(t.entrance("Cy"), Entrance::No, "the body waits for them");
    assert!(t.round.sim.revive_abandoned(cy));
    t.watch(&["Cy"], true);
    assert!(t.round.sim.character_alive(cy));

    // This time they stay away, and the body disappears with what it had.
    t.kill(cy, CauseOfDeathType::Disconnected);
    t.watch(&[], true);
    t.round.sim.clear_body(cy);
    t.save();
    let kept = t.record("Cy").inventory.as_ref().unwrap();
    assert!(!kept.items.is_empty());
    assert_eq!(t.skill("Cy"), 90.0);
    let again = t.seat("Cy");
    assert_eq!(t.round.sim.carried_items(again).len(), had);
}

#[test]
fn some_are_dead_for_good() {
    let mut t = Table::new("death-forever");
    let [cy, dee] = ["Cy", "Dee"].map(|n| t.seat(n));
    t.save();
    // What a server has written at the last save.
    let save = t.round.session.as_ref().unwrap().save_path.clone();
    let players = t.round.session.as_ref().unwrap().players.clone().unwrap();
    let file = character_data_path(&save);
    std::fs::write(&file, players.to_bytes()).unwrap();
    // Saving has taken the seats.
    for (name, c) in [("Cy", cy), ("Dee", dee)] {
        let content = Arc::clone(&t.content);
        let arrival = abyssal_sim::sim::info::Arrival { id: c, home: None };
        players::arrive(&content, &mut t.round, &who(name), &arrival, None);
    }

    t.kill(cy, CauseOfDeathType::Unknown);
    let death = Death {
        who: who("Cy"),
        forever: true,
    };
    assert_eq!(t.watch(&["Cy", "Dee"], true), [death]);
    assert_eq!(t.entrance("Cy"), Entrance::No);
    let r = t.record("Cy");
    assert!(r.inventory.is_none() && r.health.is_none() && r.wallet.is_none());
    let session = t.round.session.as_mut().unwrap();
    assert!(players::is_gone(session, &who("Cy")));
    assert!(players::character_of(&t.content, session, &who("Cy")).is_none());
    let known = players::known_character(&t.content, session, &who("Cy"));
    assert_eq!(known.unwrap().name, "Cy", "the lobby still shows them");
    let deaths = &session.archive.session.permadeaths;
    assert_eq!(deaths.len(), 1);
    assert_eq!(
        (deaths[0].count, &deaths[0].account_id),
        (1, &who("Cy").account)
    );

    // Ironman: only this record changes in the file.
    let read = || {
        CharacterData::parse(&std::fs::read(&file).unwrap())
            .unwrap()
            .0
    };
    let before = read();
    write_character(&save, t.record("Cy")).unwrap();
    let after = read();
    assert_eq!(after.records.len(), 2);
    let of = |all: &CharacterData, name: &str| {
        let who = who(name);
        all.of(&who.account, &who.address).unwrap().clone()
    };
    assert_eq!(of(&after, "Dee").inventory, of(&before, "Dee").inventory);
    let dead = of(&after, "Cy");
    assert!(dead.character.unwrap().permanently_dead && dead.inventory.is_none());

    // A console brings them back to life: they are not dead for good after all.
    assert!(t.round.sim.revive_character(cy, true));
    t.watch(&["Cy", "Dee"], true);
    assert!(!players::is_gone(
        t.round.session.as_ref().unwrap(),
        &who("Cy")
    ));
}

#[test]
fn a_dead_player_goes_on_as_a_bot() {
    let mut t = Table::new("takeover");
    let cy = t.seat("Cy");
    let salary = Purse {
        money: 5,
        salary: 40,
    };
    t.round.sim.set_purse(cy, salary);
    t.kill(cy, CauseOfDeathType::Unknown);
    t.watch(&["Cy"], true);
    let content = Arc::clone(&t.content);

    // Bo is in the round: control of them changes, and so does whose record it is.
    let bo = t.id_of("Bo");
    let Some(Stand::Here(body)) = takeover::find(&mut t.round, bo) else {
        panic!("Bo is here");
    };
    assert!(takeover::go_on_as(
        &content,
        &mut t.round,
        &who("Cy"),
        body,
        false
    ));
    t.controls(body);
    let r = t.record("Cy");
    let person = r.character.as_ref().unwrap();
    assert_eq!(person.name, "Bo");
    assert!(person.renaming_enabled && !person.permanently_dead);
    assert_eq!(t.round.sim.purse(body).salary, 10, "what new ones get");
    assert_eq!(
        takeover::find(&mut t.round, bo),
        None,
        "somebody plays them"
    );
    // They may be called something else, once.
    assert!(players::rename(&mut t.round, &who("Cy"), "Cyrus"));
    assert!(!players::rename(&mut t.round, &who("Cy"), "Cyrus II"));
    assert_eq!(t.round.sim.character_info(body).unwrap().name, "Cyrus");

    // They are saved once, as a player's.
    assert_eq!(t.members().len(), 2);
    t.save();
    assert_eq!(t.members(), ["Ann"]);
    let person = t.record("Cy").character.as_ref().unwrap();
    assert_eq!(person.name, "Cyrus");
    assert!(t.record("Cy").inventory.is_some());
}

#[test]
fn a_candidate_costs_a_share_and_keeps_the_salary() {
    let mut t = Table::new("takeover-hire");
    let cy = t.seat("Cy");
    let salary = Purse {
        money: 0,
        salary: 40,
    };
    t.round.sim.set_purse(cy, salary);
    t.kill(cy, CauseOfDeathType::Unknown);
    t.watch(&["Cy"], true);
    let content = Arc::clone(&t.content);
    let offer = hiring::offer(&t.round.view()).unwrap().clone();
    let first = &offer.available[0].info;
    let id = first.id;
    assert_eq!(takeover::find(&mut t.round, id), Some(Stand::Candidate));
    let price = replace::price(&t.round.view(), first, 50.0);
    assert!(price > 0 && price < hiring::price(&t.round.view(), first));
    let player = |bank| Actor {
        character: Some(cy),
        number: 1,
        bank,
    };
    // Without the bank there is nothing to pay with.
    let hire = |t: &mut Table, actor, id| {
        on_behalf_of(&mut t.round.view(), actor, |v| {
            replace::hire(v, &content, id, 50.0)
        })
    };
    assert!(!hire(&mut t, player(false), id));
    let last = offer.available.last().unwrap().info.id;
    assert!(!hire(&mut t, player(true), last), "asks for more trust");
    assert!(hire(&mut t, player(true), id));
    assert_eq!(money::bank(&t.round.view()), 100_000 - price);
    assert_eq!(
        takeover::find(&mut t.round, id),
        Some(Stand::Away { bench: false })
    );
    let arrival = takeover::appear(&content, &mut t.round, id).unwrap();
    assert_eq!(t.round.sim.character_info(arrival.id).unwrap().id, id);
    assert!(takeover::go_on_as(
        &content,
        &mut t.round,
        &who("Cy"),
        arrival.id,
        true
    ));
    assert_eq!(t.round.sim.purse(arrival.id).salary, 40);
    assert_eq!(t.entrance("Cy"), Entrance::No, "they play");
    t.controls(arrival.id);
    t.save();
    assert_eq!(t.members(), ["Ann", "Bo"]);
}

#[test]
fn somebody_from_the_bench_comes_with_the_shuttle() {
    let mut t = Table::new("takeover-bench");
    let cy = t.seat("Cy");
    let content = Arc::clone(&t.content);
    let id = hiring::offer(&t.round.view()).unwrap().available[0].info.id;
    hiring::add_pending(&mut t.round.view(), id, true);
    assert_eq!(hiring::validate(&mut t.round.view(), &content).bench, 1);
    assert_eq!(
        takeover::find(&mut t.round, id),
        Some(Stand::Away { bench: true })
    );
    t.kill(cy, CauseOfDeathType::Unknown);
    t.watch(&["Cy"], true);
    assert!(takeover::wait_for_shuttle(&mut t.round, &who("Cy"), id));
    assert_eq!(t.entrance("Cy"), Entrance::Chosen);
    assert_eq!(takeover::find(&mut t.round, id), None, "they are taken");
    assert!(!bench_of(&mut t, id), "in active service");

    // They come under the number everybody knows.
    let new = t.seat("Cy");
    assert_eq!(t.round.sim.character_info(new).unwrap().id, id);
    assert!(!t.record("Cy").waiting_for_shuttle);
    assert_eq!(t.entrance("Cy"), Entrance::No);
    t.save();
    assert_eq!(t.members(), ["Ann", "Bo"]);
    assert!(!bench::toggle(&mut t.round.view(), id));
}

fn bench_of(t: &mut Table, id: u16) -> bool {
    let all = hiring::members(&t.round.view(), &t.content).into_iter();
    { all }.find(|m| m.info.id == id).unwrap().bench
}

#[test]
fn a_round_that_ends_first_keeps_who_was_chosen() {
    let mut t = Table::new("takeover-late");
    let cy = t.seat("Cy");
    let content = Arc::clone(&t.content);
    let id = hiring::offer(&t.round.view()).unwrap().available[0].info.id;
    hiring::add_pending(&mut t.round.view(), id, true);
    hiring::validate(&mut t.round.view(), &content);
    t.kill(cy, CauseOfDeathType::Unknown);
    t.watch(&["Cy"], true);
    takeover::wait_for_shuttle(&mut t.round, &who("Cy"), id);
    t.save();
    assert!(t.record("Cy").waiting_for_shuttle);
    assert_eq!(t.members(), ["Ann", "Bo"], "they are saved once");
    let person = t.record("Cy").character.as_ref().unwrap();
    assert!(!person.permanently_dead);
}
