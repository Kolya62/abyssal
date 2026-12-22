// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of `docs/specs/character-info.md` §3–§5 (hand-written fixtures)
//! and install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`).

use std::sync::Arc;

use abyssal_core::random::{GameRng, MtRandom, string_to_int};
use abyssal_xml::{Document, Element};

use super::info::{JobChoice, NewInfo};
use super::*;
use crate::characters::appearance::{HeadChoice, HeadLooks};

fn root(xml: &str) -> Element {
    Document::parse(xml).unwrap().root
}

/// A stream returning fixed doubles (then 0) and counting draws.
struct Fixed(Vec<f64>, usize);

impl GameRng for Fixed {
    fn next_double(&mut self) -> f64 {
        let v = self.0.get(self.1).copied().unwrap_or(0.0);
        self.1 += 1;
        v
    }
    fn next_below(&mut self, max: i32) -> i32 {
        (self.next_double() * f64::from(max)) as i32
    }
}

const JOBS: &str = r#"<Jobs>
  <ItemRepairPriorities>
    <Item tag="reactor" priority="2"/>
    <Item tag="pump"/>
  </ItemRepairPriorities>
  <Job identifier="Pilot" initialcount="1" uicolor="0.5,0.5,1" idlebehavior="StayInHull"
       pricemultiplier="1.3" vitalitymodifier="5" maxnumber="2">
    <Skills>
      <Skill identifier="weapons" level="5,6"/>
      <Skill identifier="medical" level="5,9" primary="true"/>
      <Skill identifier="helm" level="10,12" pvplevel="70" pricemultiplier="20" primary="true"/>
    </Skills>
    <ItemSet>
      <Item identifier="card" equip="true" showpreview="false"/>
      <Item identifier="hat" identifierteam2="bandana" equip="true" gamemode="PvE"/>
      <Item identifier="gun" GameMode="PvP">
        <Item identifier="round" amount="6"/>
      </Item>
      <Item identifier="welder" GameMode="PvE">
        <Item identifier="tank"/>
      </Item>
      <Item name="Old Thing"><Item identifier="lost"/></Item>
      <Item><Item identifier="promoted"/></Item>
    </ItemSet>
    <ItemSet/>
    <AutonomousObjectives><Order identifier="fixleaks" prioritymodifier="-1"/></AutonomousObjectives>
    <AppropriateOrders><Order identifier="steer"/></AppropriateOrders>
    <JobIcon><sprite texture="x.png"/></JobIcon>
    <Unknown/>
  </Job>
  <Job identifier="ghost" hiddenjob="true" idlebehavior="Wander" initialcount="bad"/>
  <Job initialcount="1"/>
  <Override>
    <Job identifier="cook" initialcount="2"><ItemSet/></Job>
  </Override>
</Jobs>"#;

fn jobs() -> JobPrefabs {
    let r = root(JOBS);
    JobPrefabs::build(&[JobsFile {
        root: &r,
        package: 0,
    }])
}

#[test]
fn jobs_file_attributes_items_and_errors() {
    let jobs = jobs();
    let ids: Vec<_> = jobs.jobs.iter().map(|j| j.identifier.as_str()).collect();
    assert_eq!(ids, ["Pilot", "ghost", "cook"]);
    let pilot = jobs.get("pilot").unwrap();
    assert_eq!(pilot.ui_color, [127, 127, 255, 255]);
    assert_eq!(pilot.idle_behavior, IdleBehavior::StayInHull);
    assert_eq!(
        (
            pilot.initial_count,
            pilot.campaign_setup_ui_order,
            pilot.max_number
        ),
        (1, 10, 2)
    );
    assert!((pilot.price_multiplier - 1.3).abs() < 1e-6);
    assert_eq!(pilot.vitality_modifier, 5.0);
    assert_eq!(pilot.variant_count(), 2);
    // §16.2 sort: helm (10) first, then medical, weapons (unstable).
    let skills: Vec<_> = pilot.skills.iter().map(|s| s.identifier.as_str()).collect();
    assert_eq!(skills, ["helm", "medical", "weapons"]);
    assert_eq!(pilot.primary_skill().unwrap().identifier, "helm");
    assert_eq!(pilot.skills[0].pvp_level, [70.0, 70.0]);
    assert_eq!(pilot.skills[0].price_multiplier, 20.0);
    assert_eq!(pilot.skills[1].price_multiplier, 15.0);
    assert_eq!(pilot.skills[1].pvp_level, pilot.skills[1].level);
    let items: Vec<_> = pilot.item_sets[0]
        .items
        .iter()
        .map(|i| (i.identifier.as_str(), i.parent, i.game_mode, i.amount))
        .collect();
    assert_eq!(
        items,
        [
            ("card", None, JobGameMode::Any, 1),
            ("hat", None, JobGameMode::PvE, 1),
            ("gun", None, JobGameMode::PvP, 1),
            ("round", Some(2), JobGameMode::PvP, 6),
            ("welder", None, JobGameMode::PvE, 1),
            ("tank", Some(4), JobGameMode::PvE, 1),
            ("promoted", None, JobGameMode::Any, 1),
        ]
    );
    let card = &pilot.item_sets[0].items[0];
    assert!(card.equip && !card.show_preview);
    let hat = &pilot.item_sets[0].items[1];
    assert_eq!(hat.effective_identifier(true, false), Some("bandana"));
    assert_eq!(hat.effective_identifier(false, false), Some("hat"));
    assert_eq!(hat.effective_identifier(false, true), None);
    assert_eq!(
        pilot.item_sets[0].items[2].effective_identifier(false, false),
        None
    );
    assert_eq!(pilot.autonomous_objectives[0].priority_modifier, 0.0);
    assert_eq!(pilot.appropriate_orders, ["steer"]);
    assert!(pilot.icon.is_some());
    let ghost = jobs.get("ghost").unwrap();
    assert!(ghost.hidden);
    assert_eq!(ghost.idle_behavior, IdleBehavior::Passive);
    assert_eq!(ghost.initial_count, 0);
    assert!(jobs.get("cook").unwrap().is_override);
    let messages: Vec<_> = jobs.errors.iter().map(|(_, m)| m.as_str()).collect();
    for wanted in [
        "use identifiers instead of names",
        "has no identifier",
        "invalid idlebehavior",
        "invalid int",
        "priority missing",
    ] {
        assert!(
            messages.iter().any(|m| m.contains(wanted)),
            "{wanted}: {messages:?}"
        );
    }
    assert_eq!(jobs.repair_priorities.len(), 2);
}

#[test]
fn overrides_and_duplicates() {
    let a = root(r#"<Jobs><Job identifier="a" initialcount="1"/></Jobs>"#);
    let b = root(r#"<Jobs><Job identifier="A" initialcount="2"/></Jobs>"#);
    let o = root(r#"<Override><Job identifier="a" initialcount="3"/></Override>"#);
    let jobs = JobPrefabs::build(&[
        JobsFile {
            root: &o,
            package: 0,
        },
        JobsFile {
            root: &a,
            package: 1,
        },
        JobsFile {
            root: &b,
            package: 1,
        },
    ]);
    assert_eq!(jobs.jobs.len(), 1);
    assert_eq!(jobs.jobs[0].initial_count, 3);
    assert!(
        jobs.errors
            .iter()
            .any(|(_, m)| m.contains("already exists"))
    );
    // The override keeps the numeric id of the identifier.
    assert_eq!(jobs.jobs[0].numeric_id, numeric_id("a"));
}

#[test]
fn numeric_ids_order_personality_traits() {
    // §5.5: vanilla traits ordered by numeric id.
    let xml = r#"<PersonalityTraits>
        <PersonalityTrait identifier="professional" commonness="1"/>
        <PersonalityTrait identifier="laid-back" commonness="1"/>
        <PersonalityTrait identifier="rude" commonness="1"/>
        <PersonalityTrait identifier="tough" commonness="1"/>
        <PersonalityTrait identifier="joker" commonness="0.5"/>
        <PersonalityTrait identifier="brokenenglish" commonness="0.5"/>
        <PersonalityTrait identifier="fearful" commonness="0.5"/>
        <PersonalityTrait name="crazy" commonness="0.5"/>
      </PersonalityTraits>"#;
    let r = root(xml);
    let mut errors = Vec::new();
    let traits = PersonalityTraits::build(&PersonalityTraits::elements(&r), &mut errors);
    assert!(errors.is_empty());
    let order: Vec<_> = traits
        .traits
        .iter()
        .map(|t| t.identifier.as_str())
        .collect();
    assert_eq!(
        order,
        [
            "joker",
            "laid-back",
            "professional",
            "rude",
            "brokenenglish",
            "crazy",
            "fearful",
            "tough"
        ]
    );
    // §16.1 vectors.
    let male = ["head6".to_owned(), "male".to_owned()];
    assert_eq!(
        PersonalityTraits::seed_text("Test Name", &male),
        "Test Namehead6male"
    );
    assert_eq!(string_to_int("Test Namehead6male"), -604_427_102);
    assert_eq!(traits.pick("Test Name", &male).unwrap().identifier, "tough");
    let female = ["head6".to_owned(), "female".to_owned()];
    assert_eq!(
        PersonalityTraits::seed_text("Test Name", &female),
        "Test Namefemalehead6"
    );
    assert_eq!(string_to_int("Test Namefemalehead6"), 854_112_785);
    assert_eq!(
        traits.pick("Test Name", &female).unwrap().identifier,
        "brokenenglish"
    );
    assert_eq!(
        traits.get("broken english").unwrap().identifier,
        "brokenenglish"
    );
}

#[test]
fn skill_settings_defaults_and_overrides() {
    let base = root(
        r#"<SkillSettings SingleRoundSkillGainMultiplier="5" skillincreaseperrepair="40" OutpostSkills="farming;hospitality"/>"#,
    );
    let over = root(r#"<Override><SkillSettings SkillIncreasePerRepair="7"/></Override>"#);
    let c = CrewContent::build(&[], &[(&base, 1)], &[]);
    let s = &c.skill_settings;
    assert_eq!(s.single_round_multiplier, 5.0);
    assert_eq!(s.per_repair, 40.0);
    assert_eq!(s.per_sabotage, 3.0);
    assert!(s.is_outpost_skill("Farming"));
    assert_eq!(s.gain(settings::GainKind::Repair, false), 200.0);
    assert_eq!(s.gain(settings::GainKind::Repair, true), 40.0);
    let c = CrewContent::build(&[], &[(&base, 1), (&over, 0)], &[]);
    assert_eq!(c.skill_settings.per_repair, 7.0);
    assert_eq!(
        c.skill_settings.single_round_multiplier, 4.0,
        "code default"
    );
    assert_eq!(SkillSettings::default().assistant_multiplier, 1.1);
}

fn mechanic() -> Arc<JobPrefab> {
    let r = root(
        r#"<Job identifier="mechanic" pricemultiplier="1">
          <Skills>
            <Skill identifier="mechanical" level="40,50" primary="true" pricemultiplier="20"/>
            <Skill identifier="electrical" level="25,35"/>
            <Skill identifier="weapons" level="15,25"/>
            <Skill identifier="medical" level="15,25"/>
            <Skill identifier="helm" level="5,10" pricemultiplier="10"/>
          </Skills>
          <ItemSet/><ItemSet/>
        </Job>"#,
    );
    let mut errors = Vec::new();
    Arc::new(JobPrefab::read(&r, 0, false, &mut errors).unwrap())
}

#[test]
fn skill_roll_salary_and_gain() {
    // §16.1 draws 10–14.
    let mut rng = Fixed(vec![0.37, 0.81, 0.05, 0.62, 0.50], 0);
    let job = Job::roll(mechanic(), 0, false, &mut rng);
    assert_eq!(rng.1, 5);
    let levels: Vec<f32> = job.skills.iter().map(|s| s.level).collect();
    assert_eq!(levels, [43.7, 33.1, 15.5, 21.2, 7.5]);
    let info = CharacterInfo {
        id: 1,
        species: "human".into(),
        has_specifier_tags: true,
        head: None,
        name: "Test Name".into(),
        original_name: "Test Name".into(),
        job: Some(job),
        salary: 0,
        personality: None,
        team: Team::None,
        start_items_given: false,
        experience: 0,
        additional_talent_points: 0,
        talents: Default::default(),
    };
    assert_eq!(info.compute_salary(0.0, 1.0), 1995);
    let mut unnamed = info.clone();
    unnamed.name.clear();
    assert_eq!(unnamed.compute_salary(0.0, 1.0), 0);
    // Repair gain in test mode: 200 / 43.7^1.5 = 0.692 → 44.39.
    let settings = SkillSettings {
        single_round_multiplier: 5.0,
        per_repair: 40.0,
        ..SkillSettings::default()
    };
    let mut job = info.job.clone().unwrap();
    let g = settings.gain(settings::GainKind::Repair, false);
    let inc = job.gain_increase("mechanical", g, 2.0, &settings);
    assert!((inc - 0.692).abs() < 0.001, "{inc}");
    job.increase_skill("mechanical", inc, false, &settings);
    assert!((job.level("mechanical") - 44.39).abs() < 0.01);
    // Floor 15: capped at 2.
    job.set_skill("helm", 10.0, &settings);
    assert_eq!(job.gain_increase("helm", g, 2.0, &settings), 2.0);
    // Missing skill is added unclamped; above max a positive gain does
    // nothing; clamp at 0 and 100.
    job.increase_skill("farming", 150.0, false, &settings);
    assert_eq!(job.level("farming"), 150.0);
    job.increase_skill("farming", 5.0, false, &settings);
    assert_eq!(job.level("farming"), 150.0);
    job.increase_skill("farming", -1.0, false, &settings);
    assert_eq!(job.level("farming"), 100.0);
    job.increase_skill("helm", -50.0, false, &settings);
    assert_eq!(job.level("helm"), 0.0);
    job.set_skill("weapons", 99.5, &settings);
    job.increase_skill("weapons", 5.0, true, &settings);
    assert_eq!(job.level("weapons"), 104.5);
    assert_eq!(job.level(""), 0.0);
}

const HUMAN: &str = r#"<Character speciesname="human" specifiertags="true"
    skincolors="(#ff0000,100);(#00ff00,100)">
  <Heads>
    <Head tags="head1,male" sheetindex="0,0"/>
    <Head tags="head1,female" sheetindex="1,0"/>
  </Heads>
  <HeadAttachments>
    <Wearable type="Hair" tags="male"/>
    <Wearable type="Beard" tags="male"/>
    <Wearable type="Hair" tags="female"/>
  </HeadAttachments>
</Character>"#;

#[test]
fn info_creation_draw_order() {
    let human = root(HUMAN);
    let looks = HeadLooks::read(&human).unwrap();
    assert!(info::has_specifier_tags(&human));
    let names = names::SpeciesNames::Table(NameTable::read(&root(
        r#"<names format="[firstname] [lastname]">
            <firstname tags="male" value="Bob"/><firstname tags="female" value="Ann"/>
            <lastname value="Doe"/></names>"#,
    )));
    let traits = PersonalityTraits::default();
    let mut ids = InfoIdCounter::default();
    // Head preset 0.0 → male; hair (2 entries), beard, moustache, face,
    // three colours, five skills, two name groups = 15 draws.
    let mut rng = Fixed(vec![0.0, 0.9, 0.9, 0.5, 0.5, 0.5, 0.5, 0.9], 0);
    let info = CharacterInfo::create(
        NewInfo {
            species: "human",
            has_specifier_tags: true,
            looks: Some(&looks),
            head: None,
            names: Some(&names),
            traits: &traits,
            name: "",
            original_name: "",
            job: JobChoice::Prefab(mechanic(), 1),
            pvp: false,
        },
        &mut ids,
        &mut rng,
    );
    assert_eq!(rng.1, 1 + 4 + 3 + 5 + 2);
    assert_eq!(info.id, 1);
    assert_eq!(info.name, "Bob Doe");
    assert_eq!(info.original_name, "Bob Doe");
    let head = info.head.as_ref().unwrap();
    assert!(head.is_male() && !head.is_female());
    assert_eq!(head.choice.hair, Some(0));
    assert_eq!(head.list_indices[0], 1);
    assert_eq!(head.choice.beard, Some(1));
    assert_eq!(head.list_indices[1], 1);
    assert_eq!(head.choice.skin_color, [0, 255, 0, 255]);
    assert_eq!(info.job.as_ref().unwrap().variant, 1);
    assert!(info.salary > 0);
    // A supplied name and job: 8 draws only.
    let job = info.job.clone().unwrap();
    let mut rng = Fixed(vec![], 0);
    let other = CharacterInfo::create(
        NewInfo {
            species: "human",
            has_specifier_tags: true,
            looks: Some(&looks),
            head: None,
            names: Some(&names),
            traits: &traits,
            name: "Given",
            original_name: "Orig",
            job: JobChoice::Ready(job),
            pvp: false,
        },
        &mut ids,
        &mut rng,
    );
    assert_eq!(rng.1, 8);
    assert_eq!(other.id, 2);
    assert!(other.has_nickname());
    // A ready head too (the New Game panel's appearance): no draws at all.
    let ready = HeadChoice {
        preset: 1,
        hair: Some(2),
        beard: None,
        moustache: None,
        face_attachment: None,
        hair_color: [1, 2, 3, 255],
        facial_hair_color: [4, 5, 6, 255],
        skin_color: [7, 8, 9, 255],
    };
    let mut rng = Fixed(vec![], 0);
    let chosen = CharacterInfo::create(
        NewInfo {
            species: "human",
            has_specifier_tags: true,
            looks: Some(&looks),
            head: Some(ready),
            names: Some(&names),
            traits: &traits,
            name: "Given",
            original_name: "",
            job: JobChoice::Ready(other.job.clone().unwrap()),
            pvp: false,
        },
        &mut ids,
        &mut rng,
    );
    assert_eq!(rng.1, 0);
    let head = chosen.head.as_ref().unwrap();
    assert_eq!(head.choice, ready);
    assert!(head.is_female());
    assert_eq!(head.list_indices, [1, 0, 0, 0]);
    // A preset the species does not have: rolled as usual.
    let mut rng = Fixed(vec![], 0);
    let rolled = CharacterInfo::create(
        NewInfo {
            species: "human",
            has_specifier_tags: true,
            looks: Some(&looks),
            head: Some(HeadChoice { preset: 7, ..ready }),
            names: Some(&names),
            traits: &traits,
            name: "Given",
            original_name: "",
            job: JobChoice::Ready(other.job.clone().unwrap()),
            pvp: false,
        },
        &mut ids,
        &mut rng,
    );
    assert_eq!(rng.1, 8);
    assert!(rolled.head.is_some());
    // No specifier tags: no draws, no head, no job.
    let mut rng = Fixed(vec![], 0);
    let creature = CharacterInfo::create(
        NewInfo {
            species: "crawler",
            has_specifier_tags: false,
            looks: None,
            head: None,
            names: None,
            traits: &traits,
            name: "",
            original_name: "",
            job: JobChoice::Prefab(mechanic(), 0),
            pvp: false,
        },
        &mut ids,
        &mut rng,
    );
    assert_eq!(rng.1, 0);
    assert!(creature.head.is_none() && creature.job.is_none());
    assert_eq!(creature.display_name(), "crawler");
}

#[test]
fn random_job_and_test_crew() {
    let jobs = jobs();
    // Hidden ghost excluded: Pilot and cook by numeric id.
    let mut rng = Fixed(vec![0.0, 0.99], 0);
    let (job, variant) = jobs.random_job(&mut rng).unwrap();
    assert!(!job.hidden);
    assert_eq!(rng.1, 2, "job and variant draws");
    assert!(variant < job.variant_count().max(1) as i32);
    let mut rng = MtRandom::from_u32(3);
    let crew = jobs.test_mode_crew(&mut rng);
    let ids: Vec<_> = crew.iter().map(|(j, _)| j.identifier.as_str()).collect();
    assert_eq!(ids, ["cook", "cook", "Pilot"], "sorted by identifier");
    assert_eq!(crew[0].1, 0, "one item set → variant 0");
}

#[test]
fn identity_hash_and_info_ids() {
    let mut ids = InfoIdCounter(u16::MAX);
    assert_eq!(ids.new_info(), u16::MAX);
    assert_eq!(ids.0, 1, "skips 0");
    let mut ids = InfoIdCounter(u16::MAX);
    ids.loaded_info();
    assert_eq!(ids.0, 0, "no skip for loaded infos");
    let human = root(HUMAN);
    let looks = HeadLooks::read(&human).unwrap();
    let choice = looks.roll(&mut Fixed(vec![0.0, 0.9, 0.9], 0));
    let mut info = CharacterInfo {
        id: 1,
        species: "human".into(),
        has_specifier_tags: true,
        head: Some(info::InfoHead::new(&looks, choice)),
        name: "Test Name".into(),
        original_name: "Old".into(),
        job: Some(Job::bare(mechanic())),
        salary: 0,
        personality: None,
        team: Team::Team1,
        start_items_given: false,
        experience: 0,
        additional_talent_points: 0,
        talents: Default::default(),
    };
    let expected =
        string_to_int("Test Namehead1male") ^ (1 << 12) ^ (1 << 18) ^ string_to_int("mechanic");
    assert_eq!(info.identity_hash(), expected);
    assert_ne!(info.original_identity_hash(), expected);
    info.job = None;
    assert_eq!(
        info.identity_hash(),
        string_to_int("Test Namehead1male") ^ (1 << 12) ^ (1 << 18)
    );
}

fn install_file(relative: &str) -> Option<Element> {
    let dir = std::env::var_os("ABYSSAL_GAME_DIR")?;
    let bytes = std::fs::read(std::path::Path::new(&dir).join(relative)).ok()?;
    Some(Document::parse_bytes(&bytes).ok()?.root)
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn vanilla_jobs_settings_traits_and_names_load_without_errors() {
    let Some(jobs_root) = install_file("Content/Jobs.xml") else {
        return;
    };
    let dlc = install_file("DLC/Home & Harbor/Content/Jobs.xml").unwrap();
    let settings = install_file("Content/SkillSettings.xml").unwrap();
    let traits = install_file("Content/Characters/Human/PersonalityTraits.xml").unwrap();
    let c = CrewContent::build(
        &[
            JobsFile {
                root: &jobs_root,
                package: 0,
            },
            JobsFile {
                root: &dlc,
                package: 1,
            },
        ],
        &[(&settings, 0)],
        &[(&traits, 0)],
    );
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    assert_eq!(c.jobs.jobs.len(), 16 + 8);
    let row = |id: &str| {
        let j = c.jobs.get(id).unwrap();
        (
            j.initial_count,
            j.campaign_setup_ui_order,
            j.variant_count(),
            j.skills
                .iter()
                .map(|s| s.identifier.clone())
                .collect::<Vec<_>>(),
        )
    };
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        row("captain"),
        (
            1,
            0,
            3,
            s(&["helm", "weapons", "mechanical", "electrical", "medical"])
        )
    );
    assert_eq!(
        row("mechanic"),
        (
            1,
            2,
            2,
            s(&["mechanical", "electrical", "weapons", "medical", "helm"])
        )
    );
    assert_eq!(
        row("outpostdweller").3,
        s(&[
            "farming",
            "hospitality",
            "weapons",
            "mechanical",
            "electrical",
            "medical",
            "helm"
        ])
    );
    let mechanic = c.jobs.get("mechanic").unwrap();
    assert_eq!(mechanic.primary_skill().unwrap().identifier, "mechanical");
    assert_eq!(mechanic.item_sets[0].items.len(), 19);
    let pve: Vec<_> = mechanic.item_sets[0]
        .items
        .iter()
        .filter_map(|i| i.effective_identifier(false, false))
        .collect();
    assert_eq!(
        pve,
        [
            "idcard",
            "baseballcap",
            "bluejumpsuit1",
            "headset",
            "toolbelt",
            "wrench",
            "screwdriver",
            "weldingtool",
            "weldingfueltank",
            "plasmacutter",
            "oxygentank"
        ]
    );
    let crew = c.jobs.test_mode_crew(&mut MtRandom::from_u32(1));
    let ids: Vec<_> = crew.iter().map(|(j, _)| j.identifier.as_str()).collect();
    assert_eq!(ids, ["captain", "engineer", "mechanic"]);
    assert_eq!(c.skill_settings.single_round_multiplier, 5.0);
    assert_eq!(c.skill_settings.per_repair, 40.0);
    assert_eq!(c.traits.traits.len(), 8);
    // names.xml counts (233 male / 209 female first names, 262 last).
    let names = NameTable::read(&install_file("Content/Characters/Human/names.xml").unwrap());
    let male = ["head1".to_owned(), "male".to_owned()];
    let female = ["head1".to_owned(), "female".to_owned()];
    assert_eq!(names.candidates("firstname", &male).len(), 233);
    assert_eq!(names.candidates("firstname", &female).len(), 209);
    assert_eq!(names.candidates("lastname", &male).len(), 262);
    let mut rng = MtRandom::from_u32(9);
    for tags in [&male, &female] {
        for _ in 0..50 {
            let n = names.generate(tags, &mut rng);
            let parts: Vec<_> = n.split(' ').collect();
            assert!(
                parts.len() >= 2 && parts.iter().all(|p| !p.is_empty()),
                "{n:?}"
            );
        }
    }
}

#[test]
fn experience_levels_match_the_worked_examples() {
    // character-info.md §16.3, talents/01-experience.md §2.1.
    use super::info::{experience_for_level, level_for_experience};
    assert_eq!(level_for_experience(0), 0);
    assert_eq!(level_for_experience(449), 0);
    assert_eq!(level_for_experience(450), 1);
    assert_eq!(level_for_experience(1399), 1);
    assert_eq!(level_for_experience(1400), 2);
    assert_eq!(level_for_experience(2850), 3);
    assert_eq!(experience_for_level(10), 27_000);
    let mut info = CharacterInfo::with_job("human", "A", None);
    assert_eq!(info.give_experience(500, 0.0), Some((0, 500)));
    assert_eq!(info.level(), 1);
    // × (1 + 0.5), truncated.
    assert_eq!(info.give_experience(333, 0.5), Some((500, 999)));
    assert_eq!(info.give_experience(-10, 0.0), None);
    assert_eq!(info.experience, 999);
}
