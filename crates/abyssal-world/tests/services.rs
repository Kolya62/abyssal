// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outpost services with hand-written fixtures: each one acts on the
//! campaign, survives a save and works in the next round.
//! Hiring: `docs/specs/round-flow.md` §16.1–§16.3.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use abyssal_content::jobs::names::{NameTable, SpeciesNames};
use abyssal_content::outposts::OutpostContent;
use abyssal_formats::save::session::MetaValue;
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::map::{Location, MapContent, MapContentFiles};
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent, start_campaign_round};
use abyssal_world::services::{self, hiring};
use abyssal_world::session::GameSession;
use abyssal_xml::Document;

mod common;
use common::*;

const HUMAN: &str = r#"<Character SpeciesName="human" humanoid="true" caninteract="true" specifierTags="true">
  <health vitality="100"/>
  <inventory slots="Card, Head, InnerClothes, RightHand, LeftHand, Any, Any, Any, Any, Any" accessiblewhenalive="true"/>
  <Heads><Head tags="head1,male" sheetindex="0,0"/></Heads>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const TYPES: &str = r#"<locationtypes>
  <Town hasoutpost="true" nameidentifiers="generic">
    <Hireable identifier="mechanic" commonness="1" AlwaysAvailableIfMissingFromCrew="true"/>
  </Town>
  <Village hasoutpost="true" nameidentifiers="generic"/>
  <Ending hasoutpost="false" nameidentifiers="generic">
    <AreaSettings biome="testend" commonness="1"/>
  </Ending>
</locationtypes>"#;

const LEVELS: &str = r#"<LevelGenerationParameters>
  <Biomes><Biome identifier="testbiome"/><Biome identifier="testend" endbiome="true"/></Biomes>
</LevelGenerationParameters>"#;

const FACTIONS: &str = r#"<Factions>
  <Faction identifier="alpha">
    <Hireable npcsetidentifier="set" npcidentifier="guard" minreputation="20"/>
    <Hireable from="set" identifier="veteran" minreputation="50"/>
    <Hireable from="set" identifier="nobody"/>
  </Faction>
</Factions>"#;

const NPCS: &str = r#"<NPCSets><NPCSet identifier="set">
  <npc identifier="guard" job="mechanic" basesalary="100" experiencepoints="500">
    <itemset commonness="1"><item identifier="cap" equip="true"/><item identifier="idcard" equip="true" tags="id_guard"/></itemset>
  </npc>
  <npc identifier="veteran" job="mechanic"/>
</NPCSet></NPCSets>"#;

const NAMES: &str = r#"<names format="[firstname] [lastname]">
  <firstname value="Ada"/><firstname value="Eve"/><firstname value="Kim"/>
  <lastname value="One"/><lastname value="Two"/><lastname value="Three"/>
</names>"#;

fn town() -> RoundContent {
    let mut c = content_with(characters_with("human", HUMAN));
    let doc = |t: &str| Document::parse(t).unwrap().root;
    let (types, factions, levels) = (doc(TYPES), doc(FACTIONS), doc(LEVELS));
    c.map = Arc::new(MapContent::build(&MapContentFiles {
        location_types: vec![&types],
        factions: vec![&factions],
        level_params: vec![&levels],
        ..MapContentFiles::default()
    }));
    let mut outposts = OutpostContent::default();
    outposts.npc_sets.add_file(&doc(NPCS));
    c.outposts = Arc::new(outposts);
    let crew = Arc::make_mut(&mut c.crew);
    crew.names.insert(
        "human".to_owned(),
        SpeciesNames::Table(NameTable::read(&doc(NAMES))),
    );
    c
}

struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let d =
            std::env::temp_dir().join(format!("abyssal-services-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn visit(dir: &Folder, money: i32) -> GameSession {
    let mut s = session();
    s.save_path = dir.0.join("Town.save");
    s.load_path = s.save_path.clone();
    let mut l = Location::new("Town", [0.0, 0.0]);
    l.faction = Some("alpha".to_owned());
    s.map.locations = vec![l, Location::new("Village", [50.0, 0.0])];
    let c = s.campaign_mut().unwrap();
    c.wallet.set_balance(money);
    c.metadata
        .set("reputation.faction.alpha", MetaValue::Float(19.5));
    for r in &mut c.crew.characters {
        r.species_name = "human".to_owned();
    }
    s
}

fn play(content: &RoundContent, s: GameSession) -> BuiltRound {
    start_campaign_round(content, s, &JobContext::detached()).unwrap()
}

/// Saves and quits, loads the save and starts its round.
fn reload(content: &Arc<RoundContent>, round: &mut BuiltRound) -> BuiltRound {
    let builder = RoundBuilderImpl::new(Arc::clone(content));
    let save = builder.capture_save(round).unwrap().unwrap();
    let path = save.path.clone();
    save.payload.write(&path, false).unwrap();
    play(
        content,
        GameSession::load(&path, &path, content, 9).unwrap(),
    )
}

fn names(round: &BuiltRound) -> Vec<String> {
    let c = round.session.as_ref().unwrap().campaign().unwrap();
    c.crew.characters.iter().map(|r| r.name.clone()).collect()
}

fn worn(round: &BuiltRound, id: abyssal_sim::EntityId) -> Vec<String> {
    let items = round.sim.item_saves();
    items
        .iter()
        .filter(|i| {
            matches!(i.place, abyssal_sim::sim::item_view::ItemPlace::Character { character, .. }
                if character == id)
        })
        .map(|i| i.identifier.clone())
        .collect()
}

#[test]
fn candidates_come_from_the_town_and_its_factions() {
    let c = town();
    let dir = Folder::new("candidates");
    let mut r = play(&c, visit(&dir, 0));
    let mut v = r.view();
    hiring::prepare(&mut v, &c);
    let offer = hiring::offer(&v).unwrap().clone();
    // Nobody is missing from the crew; the unknown NPC is only reported.
    assert_eq!(offer.available.len(), hiring::MAX_CANDIDATES + 2);
    for a in &offer.available[..hiring::MAX_CANDIDATES] {
        assert!(a.requirement.is_none() && a.npc.is_none());
        assert!(a.info.salary > 0 && !a.info.name.is_empty());
        assert_eq!(hiring::price(&v, &a.info), a.info.salary);
    }
    let [guard, veteran] = &offer.available[hiring::MAX_CANDIDATES..] else {
        panic!("two NPCs");
    };
    assert_eq!(guard.npc, Some(("set".to_owned(), "guard".to_owned())));
    assert_eq!(guard.info.experience, 500);
    // 19.5 counts as 20.
    assert!(hiring::enough_reputation(&v, &c, guard));
    assert!(!hiring::enough_reputation(&v, &c, veteran));
    // Asking again keeps them; another kind of town does not.
    hiring::prepare(&mut v, &c);
    assert_eq!(hiring::offer(&v), Some(&offer));
    v.session.as_deref_mut().unwrap().map.locations[0].location_type = "Village".to_owned();
    hiring::prepare(&mut v, &c);
    assert_eq!(
        hiring::offer(&v).unwrap().available.len(),
        2,
        "the faction's"
    );
}

#[test]
fn a_missing_job_is_always_offered() {
    let c = town();
    let dir = Folder::new("missing");
    let mut s = visit(&dir, 0);
    for r in &mut s.campaign_mut().unwrap().crew.characters {
        r.job.as_mut().unwrap().identifier = "cook".to_owned();
    }
    let mut r = play(&c, s);
    let mut v = r.view();
    hiring::prepare(&mut v, &c);
    assert_eq!(
        hiring::offer(&v).unwrap().available.len(),
        hiring::MAX_CANDIDATES + 2
    );
}

#[test]
fn hires_are_paid_saved_and_there_in_the_next_round() {
    let c = Arc::new(town());
    let dir = Folder::new("hire");
    let mut r = play(&c, visit(&dir, 100_000));
    let crew = r.info.crew.clone();
    let mut v = r.view();
    hiring::prepare(&mut v, &c);
    let offer = hiring::offer(&v).unwrap().clone();
    let (first, guard) = (
        &offer.available[0],
        &offer.available[hiring::MAX_CANDIDATES],
    );
    assert!(hiring::add_pending(&mut v, first.info.id));
    assert!(hiring::add_pending(&mut v, guard.info.id));
    assert!(hiring::add_pending(&mut v, offer.available[1].info.id));
    hiring::remove_pending(&mut v, offer.available[1].info.id);
    assert_eq!(hiring::total(&v), first.info.salary + guard.info.salary);
    // A nickname stays with the hire; an empty or the same one is refused.
    let who = hiring::Named::Pending(first.info.id);
    assert!(hiring::rename(&mut v, who, " Rusty\n"));
    assert!(!hiring::rename(&mut v, who, "Rusty"));
    assert!(!hiring::rename(&mut v, who, "  "));
    assert_eq!(hiring::validate(&mut v, &c), 2);
    let left = 100_000 - first.info.salary - guard.info.salary;
    assert_eq!(services::balance(&v), left);
    assert_eq!(hiring::crew_size(&v), 4);
    let now = hiring::offer(&v).unwrap();
    assert!(now.pending.is_empty());
    assert_eq!(now.available.len(), offer.available.len() - 2);
    assert!(hiring::crew(&v, &c)[2].character.is_none(), "not here yet");
    assert_eq!(r.info.crew, crew);

    let mut next = reload(&c, &mut r);
    assert_eq!(names(&next), ["Ann", "Bo", "Rusty", &guard.info.name]);
    assert_eq!(next.info.crew.len(), 4);
    let (rusty, g) = (next.info.crew[2], next.info.crew[3]);
    let info = next.sim.character_info(rusty).unwrap();
    assert_eq!(info.original_name, first.info.name);
    assert_eq!(info.job, first.info.job);
    // The mechanic has the job's items, the guard those of the NPC.
    assert!(worn(&next, rusty).contains(&"welder".to_owned()));
    let mut has = worn(&next, g);
    has.sort();
    assert_eq!(has, ["cap", "idcard"]);
    let c4 = next.session.as_ref().unwrap().campaign().unwrap().clone();
    assert_eq!(c4.wallet.balance, left);
    let rec = &c4.crew.characters[3];
    assert_eq!(rec.npc_id.as_deref(), Some("guard"));
    assert_eq!(rec.faction, Some(("alpha".to_owned(), 20.0)));
    // Their items came with them once only.
    let again = reload(&c, &mut next);
    let mut has = worn(&again, again.info.crew[3]);
    has.sort();
    assert_eq!(has, ["cap", "idcard"]);
}

#[test]
fn hiring_stops_at_money_reputation_and_the_crew_limit() {
    let c = town();
    let dir = Folder::new("limits");
    let mut r = play(&c, visit(&dir, 100));
    let mut v = r.view();
    hiring::prepare(&mut v, &c);
    let ids: Vec<u16> = hiring::offer(&v)
        .unwrap()
        .available
        .iter()
        .map(|a| a.info.id)
        .collect();
    assert!(hiring::add_pending(&mut v, ids[0]));
    assert_eq!(hiring::validate(&mut v, &c), 0, "too poor");
    assert_eq!(hiring::offer(&v).unwrap().pending, [ids[0]]);
    assert_eq!(services::balance(&v), 100);
    // The one nobody trusts us with stops the rest.
    let campaign = v.session.as_deref_mut().unwrap().campaign_mut().unwrap();
    campaign.wallet.set_balance(1_000_000);
    assert!(hiring::add_pending(&mut v, *ids.last().unwrap()));
    assert!(hiring::add_pending(&mut v, ids[1]));
    assert_eq!(hiring::validate(&mut v, &c), 1);
    assert!(hiring::offer(&v).unwrap().pending.is_empty());
    assert_eq!(hiring::crew_size(&v), 3);
    // Sixteen at most, pending hires included.
    let crew = &mut v
        .session
        .as_deref_mut()
        .unwrap()
        .campaign_mut()
        .unwrap()
        .crew;
    while crew.characters.len() < hiring::MAX_CREW - 1 {
        crew.characters.push(record("Extra", 9, false));
    }
    assert!(hiring::add_pending(&mut v, ids[1]));
    assert!(hiring::full(&v));
    assert!(!hiring::add_pending(&mut v, ids[2]));
}

#[test]
fn the_fired_are_not_saved_and_the_renamed_keep_their_card() {
    let c = Arc::new(town());
    let dir = Folder::new("fire");
    let mut r = play(&c, visit(&dir, 0));
    let bo = r.info.crew[1];
    let ann = r.info.crew[0];
    let mut v = r.view();
    assert!(hiring::rename(&mut v, hiring::Named::Crew(0), "Annie"));
    assert!(!hiring::rename(&mut v, hiring::Named::Crew(0), "Annie"));
    assert_eq!(v.sim.character_info(ann).unwrap().name, "Annie");
    let card = |sim: &abyssal_sim::Simulation| {
        sim.item_saves()
            .into_iter()
            .find(|i| i.identifier == "idcard")
            .unwrap()
            .tags
    };
    let tags = card(v.sim);
    assert!(tags.iter().any(|t| t == "name:Annie"), "{tags:?}");
    assert!(!tags.iter().any(|t| t == "name:Ann"));
    // The first leaves: the other's record moves up and still is theirs.
    assert!(hiring::fire(&mut v, 0));
    assert_eq!(v.campaign.crew_records, [(0, bo)]);
    assert!(!hiring::can_fire(&v), "the last one stays");
    assert!(!hiring::fire(&mut v, 0));
    assert!(v.sim.character_brief(ann).unwrap().alive);
    let next = reload(&c, &mut r);
    assert_eq!(names(&next), ["Bo"]);
}
