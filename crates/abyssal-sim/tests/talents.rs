// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Talents on living characters: the worked examples of
//! `docs/specs/talents/08-examples.md` (their numbers, on talents written
//! for these tests) and the rules of the groups.

mod weapon_support;

use std::sync::Arc;

use abyssal_content::jobs::{CharacterInfo, CrewContent, Job, JobsFile, Team};
use abyssal_content::prefab_files::PrefabSource;
use abyssal_content::prefabs::weapons::AttackDef;
use abyssal_content::talents::TalentContent;
use abyssal_content::talents::program::Trigger;
use abyssal_content::talents::stats::{ItemStat, StatType};
use abyssal_sim::sim::EntityIndex;
use abyssal_sim::sim::campaign::CampaignEvent;
use abyssal_sim::sim::info::InfoEvent;
use abyssal_sim::sim::talents::{AbilityObject, TalentRequest};
use abyssal_sim::sim::weapons::CompiledAttack;
use abyssal_sim::sim::weapons::attack::{Hit, attack_limb};
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::Document;
use weapon_support::*;

const JOBS: &str = r#"<Jobs>
  <Job identifier="captain"><Skills><Skill identifier="helm" level="40,40"/><Skill identifier="weapons" level="40,40"/></Skills></Job>
  <Job identifier="mechanic"><Skills><Skill identifier="mechanical" level="40,40"/></Skills></Job>
  <Job identifier="assistant"><Skills><Skill identifier="helm" level="10,10"/><Skill identifier="weapons" level="10,10"/></Skills></Job>
</Jobs>"#;

const TREES: &str = r#"<TalentTrees>
  <TalentTree jobidentifier="captain"><SubTree identifier="base" type="primary">
    <TalentOptions maxchosentalents="2" requiredtalents="1"><TalentOption identifier="steady"/><TalentOption identifier="counter"/></TalentOptions>
  </SubTree></TalentTree>
  <TalentTree jobidentifier="mechanic">
    <SubTree identifier="base" type="primary"><TalentOptions><TalentOption identifier="counter"/></TalentOptions></SubTree>
    <SubTree identifier="fixing"><TalentOptions><TalentOption identifier="fix_a"/><TalentOption identifier="fix_b"/></TalentOptions></SubTree>
  </TalentTree>
  <TalentTree jobidentifier="assistant"><SubTree identifier="base" type="primary"><TalentOptions><TalentOption identifier="graduate"/></TalentOptions></SubTree></TalentTree>
</TalentTrees>"#;

/// Hands `TALENTS` and `TREES` to the simulation.
fn teach(sim: &mut Simulation, talents: &str) {
    let jobs = Document::parse(JOBS).expect("jobs");
    let talents =
        Document::parse(&format!("<Talents>{talents}</Talents>")).expect("talents fixture");
    let trees = Document::parse(TREES).expect("trees");
    let mut crew = CrewContent::build(
        &[JobsFile {
            root: &jobs.root,
            package: 0,
        }],
        &[],
        &[],
    );
    let source = |d: &'static Document| PrefabSource {
        root: &d.root,
        priority: 0,
    };
    let (talents, trees) = (Box::leak(Box::new(talents)), Box::leak(Box::new(trees)));
    let content = TalentContent::build(&[source(talents)], &[source(trees)]);
    assert!(content.errors.is_empty(), "{:?}", content.errors);
    crew.talents = Arc::new(content);
    sim.set_crew_content(Arc::new(crew), true, false);
    sim.sub_access_mut().0[0].team = Team::Team1;
    sim.set_round_rules(abyssal_sim::sim::level::RoundRules {
        session: true,
        test_mode: false,
    });
}

/// A settled crew member with a job and experience.
fn member(sim: &mut Simulation, x: f32, job: &str, experience: i32) -> EntityId {
    let chars = characters();
    let ch = walker(sim, &chars, x, true);
    let prefab = Arc::clone(sim.crew_content().jobs.get(job).expect("job"));
    let skills = prefab
        .skills
        .iter()
        .map(|s| abyssal_content::jobs::info::Skill {
            identifier: s.identifier.clone(),
            level: 40.0,
            highest_level: 40.0,
            price_multiplier: 1.0,
        })
        .collect();
    let mut info = CharacterInfo::with_job(
        "Walker",
        job,
        Some(Job {
            prefab,
            variant: 0,
            skills,
        }),
    );
    info.team = Team::Team1;
    info.experience = experience;
    assert!(sim.set_character_info(ch, info));
    sim.add_to_crew(ch);
    ch
}

fn entity(sim: &Simulation, id: EntityId) -> bevy_ecs::entity::Entity {
    sim.world()
        .resource::<EntityIndex>()
        .get(id)
        .expect("entity")
}

fn experience(sim: &Simulation, ch: EntityId) -> i32 {
    sim.character_info(ch).expect("info").experience
}

fn saved(sim: &Simulation, ch: EntityId, stat: StatType, id: &str) -> f32 {
    let info = sim.character_info(ch).expect("info");
    info.talents.saved.matching(stat, id)
}

fn attack(xml: &str) -> CompiledAttack {
    let doc = Document::parse(xml).expect("attack");
    CompiledAttack {
        def: AttackDef::parse(&doc.root, &mut Vec::new()),
        effects: Vec::new(),
        key_base: 7_000,
    }
}

/// Hits the torso of `target` and gives what it took.
fn strike(
    sim: &mut Simulation,
    a: &CompiledAttack,
    by: EntityId,
    with: Option<EntityId>,
    target: EntityId,
) -> f32 {
    let hit = Hit {
        attack: a,
        multiplier: 1.0,
        attacker: Some(entity(sim, by)),
        source: with.map(|w| entity(sim, w)),
        penetration: 0.0,
        dt: 1.0,
    };
    let (t, at) = (
        entity(sim, target),
        sim.character_brief(target).expect("target").position,
    );
    attack_limb(sim.world_mut(), &hit, t, 0, at).damage
}

fn requests(sim: &mut Simulation) -> Vec<TalentRequest> {
    sim.take_campaign_events()
        .into_iter()
        .filter_map(|e| match e {
            CampaignEvent::Talent(r) => Some(r),
            _ => None,
        })
        .collect()
}

/// What a crew member gets for a mission worth 1000 (§3).
fn mission_pay(sim: &mut Simulation, crew: &[EntityId], who: EntityId) -> i32 {
    let mut o = AbilityObject {
        character: Some(entity(sim, who)),
        mission: Some(Default::default()),
        ..AbilityObject::value(1.0)
    };
    for &c in crew.iter().filter(|c| **c != who) {
        sim.raise_talents(c, Trigger::OnAllyGainMissionExperience, &mut o);
    }
    sim.raise_talents(who, Trigger::OnGainMissionExperience, &mut o);
    (1000.0 * o.value.expect("value")) as i32
}

/// `08-examples.md` §3, §10.1.
#[test]
fn mission_experience_with_friends_and_the_lowest_level() {
    let mut sim = build("");
    teach(
        &mut sim,
        r#"<Talent identifier="friends">
          <AbilityGroupEffect abilityeffecttype="OnAllyGainMissionExperience"><Conditions><AbilityConditionNoCrewDied/></Conditions>
            <Abilities><CharacterAbilityModifyValue multiplyvalue="1.1"/></Abilities></AbilityGroupEffect>
          <AbilityGroupEffect abilityeffecttype="OnGainMissionExperience"><Conditions><AbilityConditionNoCrewDied/></Conditions>
            <Abilities><CharacterAbilityModifyValue multiplyvalue="1.1"/></Abilities></AbilityGroupEffect></Talent>
        <Talent identifier="pupil">
          <AbilityGroupEffect abilityeffecttype="OnAllyGainMissionExperience"><Conditions><AbilityConditionLowestLevel/></Conditions>
            <Abilities><CharacterAbilityModifyValue multiplyvalue="1.5"/></Abilities></AbilityGroupEffect>
          <AbilityGroupEffect abilityeffecttype="OnGainMissionExperience"><Conditions><AbilityConditionLowestLevel/></Conditions>
            <Abilities><CharacterAbilityModifyValue multiplyvalue="1.5"/></Abilities></AbilityGroupEffect></Talent>"#,
    );
    let c = member(&mut sim, -300.0, "captain", 4800);
    let s = member(&mut sim, 0.0, "assistant", 450);
    let m = member(&mut sim, 300.0, "mechanic", 2850);
    assert!(sim.give_talent(c, "friends") && sim.give_talent(s, "pupil"));
    let crew = [c, s, m];
    assert_eq!(
        crew.map(|x| mission_pay(&mut sim, &crew, x)),
        [1100, 1650, 1100]
    );
    // A dead assistant does not count, a dead mechanic does.
    let kill = |sim: &mut Simulation, x| {
        for _ in 0..4 {
            sim.apply_affliction(x, "oxygenlow", 200.0, None, true);
            sim.apply_affliction(x, "gunshotwound", 500.0, None, true);
            sim.tick();
        }
        assert!(!sim.character_alive(x));
    };
    kill(&mut sim, m);
    assert_eq!(mission_pay(&mut sim, &crew, c), 1000);
}

/// `08-examples.md` §5.1: the talent and the medal's own effect.
#[test]
fn a_medal_brings_to_level_five() {
    let mut sim = build("");
    teach(
        &mut sim,
        r#"<Talent identifier="honour"><AbilityGroupEffect abilityeffecttype="OnAttack">
            <Conditions><AbilityConditionAttackData itemidentifier="club"/></Conditions>
            <Abilities><CharacterAbilityGiveExperience level="5" amount="-550"/></Abilities>
          </AbilityGroupEffect></Talent>"#,
    );
    let c = member(&mut sim, -300.0, "captain", 0);
    let t = member(&mut sim, 0.0, "mechanic", 3000);
    sim.give_talent(c, "honour");
    let club = arm(&mut sim, c, "club", "round", 0);
    let a = attack("<Attack/>");
    strike(&mut sim, &a, c, Some(club), t);
    assert_eq!(experience(&sim, t), 6700);
    strike(&mut sim, &a, c, None, t);
    assert_eq!(experience(&sim, t), 6700, "not without the medal");
    let e = entity(&sim, t);
    abyssal_sim::sim::info::give_experience(sim.world_mut(), e, 550);
    strike(&mut sim, &a, c, Some(club), t);
    assert_eq!(experience(&sim, t), 7250, "level 5: −550 is ignored");
}

const MACHINES: &str = r#"<Item ID="20" name="" identifier="crate" rect="-400,-100,40,40"/>
  <Item ID="21" name="" identifier="battery" rect="-300,-100,32,32"/>"#;

/// `08-examples.md` §5.2, §8.1: what stacks and what does not.
#[test]
fn item_stats_of_two_crew_members() {
    let mut sim = build(MACHINES);
    teach(
        &mut sim,
        r#"<Talent identifier="helm">
          <AbilityGroupInterval interval="60"><Abilities>
            <CharacterAbilityGiveItemStatToTags tags="crate" stattype="PumpSpeed" value="1.2" stackable="false"/></Abilities></AbilityGroupInterval>
          <AbilityGroupEffect><Abilities><CharacterAbilityGiveStat stattype="HelmSkillBonus" value="30"/>
            <CharacterAbilityGiveItemStatToTags tags="crate" stattype="PumpSpeed" value="1.2" stackable="false"/></Abilities></AbilityGroupEffect></Talent>
        <Talent identifier="power"><AbilityGroupEffect><Abilities>
            <CharacterAbilityGiveItemStatToTags tags="battery" stattype="BatteryCapacity" value="1.1"/></Abilities></AbilityGroupEffect></Talent>"#,
    );
    let a = member(&mut sim, -300.0, "captain", 0);
    let b = member(&mut sim, 0.0, "captain", 0);
    for c in [a, b] {
        assert!(sim.give_talent(c, "helm") && sim.give_talent(c, "power"));
        assert_eq!(sim.skill_level(c, "helm"), 70.0);
        assert!(!sim.give_talent(c, "helm"), "it is there already");
    }
    let factor = |sim: &Simulation, name: &str, s: ItemStat| {
        let e = entity(sim, item_id(sim, name));
        abyssal_sim::sim::talents::item_stats::multiplied(sim.world(), e, s, 1.0)
    };
    assert_eq!(factor(&sim, "crate", ItemStat::PumpSpeed), 1.2);
    assert!((factor(&sim, "battery", ItemStat::BatteryCapacity) - 1.21).abs() < 1e-5);
    let capacity = |sim: &Simulation| {
        let d = sim
            .power()
            .first_device(item_id(sim, "battery"))
            .expect("battery");
        match &d.role {
            abyssal_sim::sim::power::Role::Battery(b) => b.effective_capacity(),
            _ => panic!("no battery"),
        }
    };
    assert!((capacity(&sim) - 24.2).abs() < 1e-3);

    // After loading, the unsaved stats come back with the interval group.
    let mut sim = build(MACHINES);
    teach(
        &mut sim,
        r#"<Talent identifier="helm">
          <AbilityGroupInterval interval="1"><Abilities>
            <CharacterAbilityGiveItemStatToTags tags="crate" stattype="PumpSpeed" value="1.2" stackable="false"/></Abilities></AbilityGroupInterval>
          <AbilityGroupEffect><Abilities>
            <CharacterAbilityGiveItemStatToTags tags="crate" stattype="PumpSpeed" value="1.2" stackable="false"/></Abilities></AbilityGroupEffect></Talent>"#,
    );
    let c = member(&mut sim, 0.0, "captain", 0);
    sim.edit_character_info(c, |i| {
        i.talents.unlocked.insert("helm");
        i.talents.unlocked.insert("gone");
    });
    sim.load_talents(c);
    assert_eq!(factor(&sim, "crate", ItemStat::PumpSpeed), 1.0);
    let known = &sim.character_info(c).expect("info").talents.unlocked;
    assert_eq!(
        known.iter().collect::<Vec<_>>(),
        ["helm"],
        "unknown ones go"
    );
    assert!(
        sim.take_info_events()
            .iter()
            .all(|e| !matches!(e, InfoEvent::TalentUnlocked { .. }))
    );
    for _ in 0..59 {
        sim.tick();
    }
    assert_eq!(factor(&sim, "crate", ItemStat::PumpSpeed), 1.0);
    for _ in 0..3 {
        sim.tick();
    }
    assert_eq!(factor(&sim, "crate", ItemStat::PumpSpeed), 1.2);
}

/// `08-examples.md` §6.1.
#[test]
fn a_bonus_that_is_given_once() {
    let mut sim = build("");
    teach(
        &mut sim,
        r#"<Talent identifier="camp">
          <AbilityGroupEffect><Abilities><CharacterAbilityGivePermanentStat statidentifier="camp_open" value="1" maxvalue="1"/></Abilities></AbilityGroupEffect>
          <AbilityGroupEffect abilityeffecttype="OnGainMissionExperience"><Conditions><AbilityConditionHasLevel maxlevel="4"/></Conditions>
            <Abilities><CharacterAbilityModifyValue multiplyvalue="1.5"/></Abilities></AbilityGroupEffect>
          <AbilityGroupEffect abilityeffecttype="OnAnyMissionCompleted"><Conditions>
              <AbilityConditionHasPermanentStat statidentifier="camp_open" min="1"/><AbilityConditionHasLevel minlevel="5"/></Conditions>
            <Abilities><CharacterAbilityGivePermanentStat stattype="WeaponsSkillBonus" statidentifier="camp" value="15" setvalue="true"/>
              <CharacterAbilityResetPermanentStat statidentifier="camp_open"/></Abilities></AbilityGroupEffect></Talent>"#,
    );
    let c = member(&mut sim, 0.0, "captain", 2850);
    sim.give_talent(c, "camp");
    assert_eq!(mission_pay(&mut sim, &[c], c), 1500);
    sim.raise_crew_talents(Trigger::OnAnyMissionCompleted, None);
    assert_eq!(sim.skill_level(c, "weapons"), 40.0, "level 3");
    sim.edit_character_info(c, |i| i.experience = 7250);
    assert_eq!(mission_pay(&mut sim, &[c], c), 1000);
    sim.raise_crew_talents(Trigger::OnAnyMissionCompleted, None);
    assert_eq!(sim.skill_level(c, "weapons"), 55.0);
    assert_eq!(saved(&sim, c, StatType::None, "camp_open"), 0.0);
    // Another body has it at once.
    sim.load_talents(c);
    assert_eq!(sim.skill_level(c, "weapons"), 55.0);
}

/// `08-examples.md` §6.2 and the stats of the attacker (`03` §5).
#[test]
fn enemies_nearby_make_a_hit_harder() {
    let mut sim = build("");
    let group = |n: i32| {
        format!(
            r#"<AbilityGroupEffect abilityeffecttype="OnAttack"><Conditions>
                <AbilityConditionAttackData weapontype="NoWeapon"/>
                <AbilityConditionNearbyCharacterCount distance="500" targettypes="Enemy" count="{n}"/></Conditions>
              <Abilities><CharacterAbilityModifyAttackData addeddamagemultiplier="0.1"/></Abilities></AbilityGroupEffect>"#
        )
    };
    let groups: String = (1..=5).map(group).collect();
    teach(
        &mut sim,
        &format!(
            r#"<Talent identifier="lord">{groups}</Talent>
        <Talent identifier="strong"><AbilityGroupEffect><Abilities><CharacterAbilityGiveStat stattype="AttackMultiplier" value="0.5"/></Abilities></AbilityGroupEffect></Talent>"#
        ),
    );
    let c = member(&mut sim, 0.0, "captain", 0);
    let foes = [100.0, -100.0, 200.0].map(|x| member(&mut sim, x, "mechanic", 0));
    for f in foes {
        sim.edit_character_info(f, |i| i.team = Team::Team2);
    }
    let a = attack(r#"<Attack><Affliction identifier="gunshotwound" strength="10"/></Attack>"#);
    let plain = strike(&mut sim, &a, c, None, foes[0]);
    sim.give_talent(c, "lord");
    let lord = strike(&mut sim, &a, c, None, foes[0]);
    assert!((lord / plain - 1.3).abs() < 1e-3, "{plain} → {lord}");
    sim.give_talent(c, "strong");
    let both = strike(&mut sim, &a, c, None, foes[0]);
    assert!((both / plain - 1.95).abs() < 1e-3, "{plain} → {both}");
}

/// `08-examples.md` §7.1: counters, thresholds in file order, requests.
#[test]
fn a_tracked_counter() {
    let mut sim = build(MACHINES);
    let step = |flag: &str, min: i32, then: &str| {
        format!(
            r#"<AbilityGroupEffect abilityeffecttype="OnRepairComplete"><Conditions>
                <AbilityConditionHasPermanentStat statidentifier="{flag}" min="1"/>
                <AbilityConditionHasPermanentStat statidentifier="fixed" min="{min}"/></Conditions>
              <Abilities>{then}<CharacterAbilityResetPermanentStat statidentifier="{flag}"/></Abilities></AbilityGroupEffect>"#
        )
    };
    teach(
        &mut sim,
        &format!(
            r#"<Talent identifier="counter">
        <AbilityGroupEffect><Abilities><CharacterAbilityGivePermanentStat statidentifier="f_1" value="1" maxvalue="1"/>
          <CharacterAbilityGivePermanentStat statidentifier="f_2" value="1" maxvalue="1"/></Abilities></AbilityGroupEffect>
        <AbilityGroupEffect abilityeffecttype="OnRepairComplete"><Conditions><AbilityConditionItem identifiers="crate"/></Conditions>
          <Abilities><CharacterAbilityGivePermanentStat statidentifier="fixed" value="1"/></Abilities></AbilityGroupEffect>{}{}</Talent>"#,
            step(
                "f_1",
                12,
                r#"<CharacterAbilityGiveExperience amount="500"/><CharacterAbilityGivePermanentStat stattype="MechanicalSkillBonus" statidentifier="counter" value="10" setvalue="true"/>"#
            ),
            step(
                "f_2",
                20,
                r#"<CharacterAbilityUpgradeSubmarine upgradeprefab="flow" upgradecategory="pumps" level="1"/>"#
            )
        ),
    );
    let c = member(&mut sim, 0.0, "mechanic", 0);
    sim.give_talent(c, "counter");
    let fix = |sim: &mut Simulation, item: &str| {
        let mut o = AbilityObject::item(entity(sim, item_id(sim, item)));
        sim.raise_talents(c, Trigger::OnRepairComplete, &mut o);
    };
    for _ in 0..11 {
        fix(&mut sim, "crate");
        fix(&mut sim, "battery");
    }
    assert_eq!(
        (experience(&sim, c), saved(&sim, c, StatType::None, "fixed")),
        (0, 11.0)
    );
    fix(&mut sim, "crate");
    assert_eq!(experience(&sim, c), 500);
    assert_eq!(sim.skill_level(c, "mechanical"), 50.0);
    for _ in 0..12 {
        fix(&mut sim, "crate");
    }
    assert_eq!(experience(&sim, c), 500, "once");
    let upgrades = requests(&mut sim);
    assert_eq!(upgrades.len(), 1, "{upgrades:?}");
    assert!(matches!(
        &upgrades[0],
        TalentRequest::Upgrade { level: 1, .. }
    ));
}

/// `08-examples.md` §7.2.
#[test]
fn an_item_stat_that_grows_with_the_level() {
    let mut sim = build(MACHINES);
    let group = |cond: &str, v: f32| {
        format!(
            r#"<AbilityGroupInterval interval="0.5"><Conditions><AbilityConditionHasLevel {cond}/></Conditions>
              <Abilities><CharacterAbilityGiveItemStatToTags tags="crate" stattype="EngineMaxSpeed" stackable="false" value="{v}"/></Abilities></AbilityGroupInterval>"#
        )
    };
    teach(
        &mut sim,
        &format!(
            r#"<Talent identifier="engine">{}{}{}</Talent>"#,
            group(r#"levelequals="1""#, 1.025),
            group(r#"levelequals="2""#, 1.05),
            group(r#"minlevel="3""#, 1.2)
        ),
    );
    let c = member(&mut sim, 0.0, "mechanic", 0);
    sim.give_talent(c, "engine");
    let at = |sim: &mut Simulation, xp: i32| {
        sim.edit_character_info(c, |i| i.experience = xp);
        for _ in 0..35 {
            sim.tick();
        }
        let e = entity(sim, item_id(sim, "crate"));
        abyssal_sim::sim::talents::item_stats::multiplied(
            sim.world(),
            e,
            ItemStat::EngineMaxSpeed,
            1.0,
        )
    };
    assert_eq!(at(&mut sim, 0), 1.0);
    assert_eq!(at(&mut sim, 1400), 1.05);
    assert_eq!(at(&mut sim, 7250), 1.2);
    assert_eq!(at(&mut sim, 450), 1.2, "the higher value stays");
}

/// `08-examples.md` §8.2: a charge that softens a hit and strikes back.
#[test]
fn a_guard_that_charges() {
    let mut sim = build("");
    teach(
        &mut sim,
        r#"<Talent identifier="wizard">
          <AbilityGroupInterval interval="1"><Abilities><CharacterAbilityGiveAffliction affliction="guarded" strength="1"/></Abilities></AbilityGroupInterval>
          <AbilityGroupEffect abilityeffecttype="OnAttacked"><Conditions>
              <AbilityConditionHasAffliction afflictionidentifier="guarded" minimumpercentage="1"/>
              <AbilityConditionAttackData weapontype="NoWeapon,Melee" ignorenonharmfulattacks="true" ignoreownattacks="true"/></Conditions>
            <Abilities><CharacterAbilityModifyAttackData addeddamagemultiplier="-0.8"/>
              <CharacterAbilityApplyStatusEffectsToAttacker><StatusEffects>
                <StatusEffect type="OnAbility" target="Character" disabledeltatime="true"><Affliction identifier="blunttrauma" strength="10"/></StatusEffect>
              </StatusEffects></CharacterAbilityApplyStatusEffectsToAttacker></Abilities></AbilityGroupEffect>
          <AbilityGroupEffect abilityeffecttype="OnAttackedResult"><Abilities><CharacterAbilityApplyStatusEffects><StatusEffects>
                <StatusEffect type="OnAbility" target="Character" disabledeltatime="true"><ReduceAffliction identifier="guarded" amount="10"/></StatusEffect>
              </StatusEffects></CharacterAbilityApplyStatusEffects></Abilities></AbilityGroupEffect></Talent>"#,
    );
    let c = member(&mut sim, 0.0, "captain", 0);
    let foe = member(&mut sim, 200.0, "mechanic", 0);
    let a = attack(r#"<Attack><Affliction identifier="gunshotwound" strength="10"/></Attack>"#);
    let plain = strike(&mut sim, &a, foe, None, c);
    sim.give_talent(c, "wizard");
    for _ in 0..310 {
        sim.tick();
    }
    let charge = affliction(&sim, c, "guarded");
    assert!((charge - 5.0).abs() < 0.1, "{charge}");
    let full = strike(&mut sim, &a, foe, None, c);
    assert!(
        (full - plain).abs() < 1e-3,
        "not charged yet: {plain} → {full}"
    );
    assert_eq!(affliction(&sim, c, "guarded"), 0.0);
    for _ in 0..620 {
        sim.tick();
    }
    assert_eq!(affliction(&sim, foe, "blunttrauma"), 0.0);
    let soft = strike(&mut sim, &a, foe, None, c);
    assert!((soft / plain - 0.2).abs() < 1e-3, "{plain} → {soft}");
    assert!(affliction(&sim, foe, "blunttrauma") > 0.0);
    assert_eq!(affliction(&sim, c, "guarded"), 0.0);
}

/// `08-examples.md` §9.1: 15 points of healing on one wound.
#[test]
fn a_doctor_who_cares_less_for_assistants() {
    let mut sim = build("");
    teach(
        &mut sim,
        r#"<Talent identifier="nobody"><AbilityGroupEffect abilityeffecttype="OnReduceAffliction">
            <Conditions><AbilityConditionCharacter targetabilitytarget="true"><Conditional jobidentifier="assistant"/></AbilityConditionCharacter></Conditions>
            <Abilities><CharacterAbilityModifyValue multiplyvalue="0.8"/></Abilities>
            <FallbackAbilities><CharacterAbilityModifyValue multiplyvalue="1.1"/></FallbackAbilities></AbilityGroupEffect>
          <AbilityGroupEffect abilityeffecttype="OnGiveOrder"><Abilities><CharacterAbilityReduceAffliction affliction="bleeding" amount="15"/></Abilities></AbilityGroupEffect></Talent>"#,
    );
    let doc = member(&mut sim, 0.0, "captain", 0);
    sim.give_talent(doc, "nobody");
    for (x, job, healed) in [(200.0, "mechanic", 16.5), (-200.0, "assistant", 12.0)] {
        let p = member(&mut sim, x, job, 0);
        sim.apply_affliction(p, "bleeding", 40.0, Some(0), true);
        let before = affliction(&sim, p, "bleeding");
        let mut o = AbilityObject::character(entity(&sim, p));
        sim.raise_talents(doc, Trigger::OnGiveOrder, &mut o);
        let got = before - affliction(&sim, p, "bleeding");
        assert!((got - healed).abs() < 1e-3, "{job}: {got}");
    }
}

/// `08-examples.md` §9.2.
#[test]
fn insurance_after_a_close_call() {
    let mut sim = build("");
    teach(
        &mut sim,
        r#"<Talent identifier="insured">
          <AbilityGroupInterval interval="0.1"><Conditions>
              <AbilityConditionHasPermanentStat statidentifier="hurt" min="1" invert="true"/>
              <AbilityConditionAboveVitality vitalitypercentage="0.3" invert="true"/></Conditions>
            <Abilities><CharacterAbilityGivePermanentStat statidentifier="hurt" value="1"/></Abilities></AbilityGroupInterval>
          <AbilityGroupEffect abilityeffecttype="OnAnyMissionCompleted"><Conditions><AbilityConditionHasPermanentStat statidentifier="hurt" min="1"/></Conditions>
            <Abilities><CharacterAbilityGiveMoney amount="100"/><CharacterAbilityResetPermanentStat statidentifier="hurt"/></Abilities></AbilityGroupEffect></Talent>"#,
    );
    let c = member(&mut sim, 0.0, "captain", 0);
    sim.give_talent(c, "insured");
    let paid = |sim: &mut Simulation| {
        for _ in 0..12 {
            sim.tick();
        }
        sim.raise_crew_talents(Trigger::OnAnyMissionCompleted, None);
        requests(sim)
    };
    assert!(paid(&mut sim).is_empty());
    sim.apply_affliction(c, "gunshotwound", 75.0, Some(0), true);
    let money = TalentRequest::Money {
        character: c,
        amount: 100,
    };
    assert_eq!(paid(&mut sim), [money]);
}

/// `08-examples.md` §10.2.
#[test]
fn a_graduate_gets_one_specialisation() {
    let mut sim = build("");
    teach(
        &mut sim,
        r#"<Talent identifier="apprentice"><AbilityGroupEffect><Abilities>
             <CharacterAbilityGivePermanentStat stattype="Apprenticeship" statidentifier="mechanic" value="1"/></Abilities></AbilityGroupEffect></Talent>
        <Talent identifier="graduate"><AbilityGroupEffect><Conditions><AbilityConditionHasPermanentStat statidentifier="graduate" min="1" invert="true"/></Conditions>
             <Abilities><CharacterAbilityUnlockApprenticeshipTalentTree/><CharacterAbilityGivePermanentStat statidentifier="graduate" value="1"/></Abilities></AbilityGroupEffect></Talent>
        <Talent identifier="fix_a"><AbilityGroupEffect><Abilities><CharacterAbilityGivePermanentStat stattype="MaxAttachableCount" statidentifier="pump" value="2"/></Abilities></AbilityGroupEffect></Talent>
        <Talent identifier="fix_b"/><Talent identifier="counter"/>"#,
    );
    let c = member(&mut sim, 0.0, "assistant", 1400);
    sim.give_talent(c, "apprentice");
    sim.give_talent(c, "graduate");
    assert_eq!(
        sim.active_talents(c),
        ["apprentice", "graduate", "fix_a", "fix_b"]
    );
    assert_eq!(saved(&sim, c, StatType::MaxAttachableCount, "pump"), 2.0);
    let tree = sim.crew_content().talents.tree("assistant").cloned();
    let info = sim.character_info(c).expect("info");
    assert_eq!(
        info.available_talent_points(tree.as_deref()),
        1,
        "they are free"
    );
    assert!(info.talents.resettable.contains("fix_a"));
    // A reset takes the gifts, keeps the other extra talent and forgets
    // the permanent stats.
    assert!(!sim.reset_talents(c), "no refund point");
    sim.edit_character_info(c, |i| {
        i.talents.refund_points = 1;
        i.talents.reset_count = 1;
        i.experience = 7250;
    });
    assert!(sim.reset_talents(c));
    assert_eq!(sim.active_talents(c), ["apprentice"]);
    let info = sim.character_info(c).expect("info");
    assert_eq!((info.experience, info.talents.reset_count), (4300, 2));
    assert_eq!(saved(&sim, c, StatType::MaxAttachableCount, "pump"), 0.0);
    assert_eq!(saved(&sim, c, StatType::Apprenticeship, "mechanic"), 1.0);
}

/// `03-abilities.md` test plan 1–3 and 6.
#[test]
fn groups_count_fall_back_and_follow_their_conditions() {
    let mut sim = build("");
    teach(
        &mut sim,
        r#"<Talent identifier="mix">
          <AbilityGroupEffect abilityeffecttype="OnGiveOrder" maxtriggercount="2"><Conditions><AbilityConditionInWater/></Conditions>
            <Abilities><CharacterAbilityGiveExperience amount="1"/></Abilities>
            <FallbackAbilities><CharacterAbilityGiveExperience amount="10"/><CharacterAbilityModifyValue addedvalue="1"/></FallbackAbilities></AbilityGroupEffect>
          <AbilityGroupInterval effectdelay="0.5"><Conditions><AbilityConditionCrouched/></Conditions>
            <Abilities><CharacterAbilityModifyStat stattype="MovementSpeed" value="0.25"/>
              <CharacterAbilityModifyFlag flagtype="IgnoredByEnemyAI"/>
              <CharacterAbilityModifyResistance resistanceid="bleeding" multiplier="0.5"/></Abilities></AbilityGroupInterval>
          <AbilityGroupEffect><Conditions><AbilityConditionInWater/></Conditions>
            <Abilities><CharacterAbilityGiveStat stattype="MovementSpeed" value="9"/></Abilities></AbilityGroupEffect></Talent>"#,
    );
    let c = member(&mut sim, 0.0, "captain", 0);
    sim.give_talent(c, "mix");
    let speed = |sim: &Simulation| sim.stat(c, StatType::MovementSpeed);
    let mut o = AbilityObject::value(1.0);
    sim.preview_talents(c, Trigger::OnGiveOrder, &mut o);
    assert_eq!(
        (o.value, experience(&sim, c)),
        (Some(2.0), 0),
        "a preview changes nothing"
    );
    for _ in 0..5 {
        sim.raise_talents(c, Trigger::OnGiveOrder, &mut o);
    }
    assert_eq!(
        (o.value, experience(&sim, c)),
        (Some(4.0), 20),
        "twice at most"
    );
    let run = |sim: &mut Simulation, crouch: bool, ticks: usize| {
        let input = abyssal_sim::sim::characters::MovementInput {
            crouch,
            ..Default::default()
        };
        sim.set_character_input(c, Some(input));
        for _ in 0..ticks {
            sim.tick();
        }
    };
    assert_eq!(speed(&sim), 0.0);
    run(&mut sim, true, 20);
    assert_eq!(speed(&sim), 0.0, "not for half a second yet");
    run(&mut sim, true, 20);
    assert_eq!(speed(&sim), 0.25);
    let resists = |sim: &Simulation| {
        let h = sim.character_health(c).expect("health");
        (h.flags.len(), h.ability_resistances.len())
    };
    assert_eq!(resists(&sim), (1, 1));
    run(&mut sim, false, 5);
    assert_eq!(speed(&sim), 0.0);
    assert_eq!(resists(&sim), (0, 0));
}

/// `03-abilities.md` test plan 5: a talent that does not stack counts once.
#[test]
fn a_talent_of_the_whole_crew() {
    let mut sim = build("");
    let talent = |id: &str, stacks: bool| {
        format!(
            r#"<Talent identifier="{id}" abilityeffectsstackwithsametalent="{stacks}"><AbilityGroupEffect abilityeffecttype="OnGainMissionMoney">
              <Abilities><CharacterAbilityModifyValue multiplyvalue="2"/></Abilities></AbilityGroupEffect></Talent>"#
        )
    };
    teach(&mut sim, &(talent("alone", false) + &talent("each", true)));
    let crew = [0.0, 200.0].map(|x| member(&mut sim, x, "captain", 0));
    let pay = |sim: &mut Simulation| {
        let mut o = AbilityObject::value(1.0);
        sim.raise_crew_talents_once(Trigger::OnGainMissionMoney, &mut o);
        o.value.expect("value")
    };
    for c in crew {
        sim.give_talent(c, "alone");
    }
    assert_eq!(pay(&mut sim), 2.0);
    for c in crew {
        sim.give_talent(c, "each");
    }
    assert_eq!(pay(&mut sim), 8.0);
}

/// `character-health.md` §5.5 step 3: talents change one kind of damage.
#[test]
fn more_bleeding_from_the_same_wound() {
    let mut sim = build("");
    teach(
        &mut sim,
        r#"<Talent identifier="cuts"><AbilityGroupEffect abilityeffecttype="OnAddDamageAffliction"><Abilities>
            <CharacterAbilityModifyAffliction afflictionidentifiers="bleeding" addedmultiplier="0.5"/></Abilities></AbilityGroupEffect></Talent>"#,
    );
    let c = member(&mut sim, 0.0, "captain", 0);
    let a = attack(
        r#"<Attack><Affliction identifier="gunshotwound" strength="10"/><Affliction identifier="bleeding" strength="10"/></Attack>"#,
    );
    let hurt = |sim: &mut Simulation, x: f32| {
        let t = member(sim, x, "mechanic", 0);
        strike(sim, &a, c, None, t);
        [
            affliction(sim, t, "gunshotwound"),
            affliction(sim, t, "bleeding"),
        ]
    };
    let before = hurt(&mut sim, 200.0);
    sim.give_talent(c, "cuts");
    let after = hurt(&mut sim, -200.0);
    assert_eq!(before[0], after[0]);
    assert!(
        (after[1] / before[1] - 1.5).abs() < 1e-4,
        "{before:?} {after:?}"
    );
}

/// Status effects that give experience, talents and refund points, and
/// recipes (`status-effects.md` §11.6, §11.9; `05` §6).
#[test]
fn gifts_and_recipes() {
    let mut sim = build("");
    teach(
        &mut sim,
        r#"<Talent identifier="cook"><AddedRecipe itemidentifier="club"/><AddedStoreItem itemtag="rare"/></Talent>
        <Talent identifier="steady"/>
        <Talent identifier="taught"><AbilityGroupEffect abilityeffecttype="OnGiveOrder"><Abilities><CharacterAbilityApplyStatusEffects><StatusEffects>
          <StatusEffect type="OnAbility" target="Character" UnlockRecipe="gun"><GiveExperience amount="200"/><RefundTalents/>
            <GiveTalentInfo talentidentifiers="steady,cook" giverandom="true"/></StatusEffect>
        </StatusEffects></CharacterAbilityApplyStatusEffects></Abilities></AbilityGroupEffect></Talent>"#,
    );
    let c = member(&mut sim, 0.0, "captain", 0);
    assert!(!sim.has_recipe(c, "club") && !sim.has_recipe(c, "gun"));
    sim.give_talent(c, "taught");
    sim.raise_talents(c, Trigger::OnGiveOrder, &mut AbilityObject::default());
    // "steady" is in the captain's own tree: only "cook" can be given.
    assert_eq!(sim.active_talents(c), ["taught", "cook"]);
    assert!(sim.has_recipe(c, "CLUB") && sim.has_recipe(c, "gun"));
    assert!(sim.has_store_access(c, &["rare".to_owned()]));
    let info = sim.character_info(c).expect("info");
    assert_eq!((info.experience, info.talents.refund_points), (200, 1));
    let recipe = TalentRequest::Recipe { item: "gun".into() };
    assert_eq!(requests(&mut sim), [recipe]);
}
