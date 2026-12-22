// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Prefab loading and texts with hand-written fixtures (`missions.md`
//! §16.1 "Prefab parsing", "Texts").

use std::path::PathBuf;

use abyssal_xml::Document;

use super::*;
use crate::events::actions::{ActionKind, DataOp};

fn package(name: &str, vanilla: bool) -> MissionPackage {
    MissionPackage {
        name: name.to_owned(),
        vanilla,
        accent_color: "10,20,30".to_owned(),
    }
}

fn build(files: &[(&str, &str, bool)]) -> MissionContent {
    let docs: Vec<Document> = files
        .iter()
        .map(|(_, xml, _)| Document::parse(xml).unwrap())
        .collect();
    let resolve = |raw: &str| Some(PathBuf::from(format!("/game/{raw}")));
    let sources: Vec<MissionSource<'_>> = docs
        .iter()
        .zip(files)
        .enumerate()
        .map(|(i, (d, (name, _, vanilla)))| MissionSource {
            root: &d.root,
            priority: i,
            package: package(name, *vanilla),
            folder: format!("Mods/{name}"),
            resolve: &resolve,
        })
        .collect();
    MissionContent::build(&sources)
}

fn one(xml: &str) -> MissionContent {
    build(&[("Base", xml, true)])
}

#[test]
fn classes_by_name_and_legacy_type() {
    let c = one(r#"<Missions>
        <SalvageMission identifier="a" type="SalvageCave"/>
        <OutpostDestroyMission identifier="b" type="OutpostDestroy"/>
        <AlienRuinClearMission identifier="c" type="clearalienruins"/>
        <AlienRuinScanMission identifier="d" type="ScanAlienRuins"/>
        <GotoMission identifier="e"/>
        <PirateMission identifier="f"/>
        <Missions><CargoMission identifier="g"/></Missions>
        <OddMission identifier="h" type="nothing"/>
        <CargoMission/>
      </Missions>"#);
    let class = |id: &str| c.get(id).unwrap().class;
    assert_eq!(class("a"), Some(MissionClass::Salvage));
    assert_eq!(class("b"), Some(MissionClass::AbandonedOutpost));
    assert_eq!(class("c"), Some(MissionClass::EliminateTargets));
    assert_eq!(class("d"), Some(MissionClass::Scan));
    assert_eq!(class("e"), Some(MissionClass::GoTo));
    assert_eq!(class("f"), Some(MissionClass::SubmarineEncounter));
    assert_eq!(class("G"), Some(MissionClass::Cargo));
    assert_eq!(class("h"), None);
    assert_eq!(c.errors.len(), 2, "{:?}", c.errors);
}

#[test]
fn defaults() {
    let c = one(r#"<Missions><CargoMission identifier="m"/></Missions>"#);
    let m = c.get("m").unwrap();
    assert!(c.errors.is_empty() && c.warnings.is_empty());
    assert_eq!((m.commonness, m.reward, m.reward_defined), (1, 1, false));
    assert_eq!(m.difficulty, None);
    assert_eq!(m.level_difficulty, [0, 100]);
    assert_eq!((m.time_limit, m.show_in_menus_after_state), (-1, -1));
    assert!(m.show_in_menus && m.allow_other_missions);
    assert!(!m.allow_multiple && !m.disallow_same_type && !m.side_objective);
    assert!(!m.selected_automatically());
    assert_eq!(m.text_identifier, "m");
    assert_eq!(m.continue_path, CompletionCondition::OnlyWhenCompleted);
    assert_eq!(m.failure_condition, prefab::ResultCondition::Never);
    assert_eq!(m.incapacitated_thresholds, [0.2, 0.5]);
    assert_eq!(m.outpost_destroyed_thresholds, [0.1, 0.8]);
    assert!(m.level.load_submarines && m.level.allow_outpost_npcs);
    assert_eq!(m.level.force_outpost_team_mission_mode, None);
    assert_eq!(m.level.force_respawn_mode, None);
    let p = &m.presentation;
    assert_eq!(p.end_message, CompletionCondition::Always);
    assert!(p.sonar_labels && p.start_message && p.completion_state && p.arrival_time);
    assert_eq!((p.max_progress_state, p.hud_icon_max_distance), (1, 1000.0));
    assert!(p.icon.is_none());
    assert_eq!(m.icon_color(), [255; 4]);
}

#[test]
fn derived_and_clamped_attributes() {
    let c = one(r#"<Missions>
        <MonsterMission identifier="m" difficulty="5" minleveldifficulty="120" maxleveldifficulty="50"
          showinmenusafterreachingstate="2" requirethalamuswreck="true" sideobjective="true"
          tags="x, Y" ForceRespawnMode="nonsense" forceoutpostteaminmissionmode="?" LoadSubmarines="false"
          continuepathcondition="true" reward="12.7"/>
      </Missions>"#);
    let m = c.get("m").unwrap();
    assert_eq!(m.difficulty, Some(4));
    assert_eq!(m.level_difficulty, [50, 50]);
    assert!(m.allows_difficulty(50.0) && !m.allows_difficulty(50.5));
    assert!(!m.show_in_menus, "hidden until the state is reached");
    assert_eq!(m.presentation.end_message, CompletionCondition::Never);
    assert!(m.level.require_wreck && m.side_objective && m.selected_automatically());
    assert!(m.has_tag("y") && !m.has_tag("z"));
    assert_eq!(m.continue_path, CompletionCondition::Always);
    assert_eq!(
        m.level.force_respawn_mode,
        Some(prefab::RespawnMode::MidRound)
    );
    assert_eq!(
        m.level.force_outpost_team_mission_mode,
        Some(crate::events::actions::TeamId::FriendlyNpc)
    );
    assert_eq!(c.warnings.len(), 1, "LoadSubmarines: {:?}", c.warnings);
    assert_eq!(c.errors.len(), 1, "the respawn mode: {:?}", c.errors);
}

#[test]
fn child_elements() {
    let c = one(r#"<Missions><CargoMission identifier="m">
        <LocationType identifier="City"/><LocationType from="anyoutpost" to="Any"/>
        <ConnectionType from="a"/>
        <Reputation identifier="location" amount="5" amountforopposingfaction="-2"/>
        <ReputationReward identifier="guild" amount="1.5"/>
        <Metadata identifier="k" value="true"/><Metadata identifier="n" value="2" operation="Add"/>
        <Metadata identifier="" value="1"/><Metadata identifier="bad" value="1" operation="add"/>
        <TriggerEvent eventidentifier="e" state="2" delay="1.5" campaignonly="true"/>
        <ActionsOnComplete CampaignOnly="true"><WaitAction time="1"/></ActionsOnComplete>
        <ActionsOnSuccess><Label name="x"/></ActionsOnSuccess>
        <ActionsOnFailure CampaignOnly="true"><MoneyAction amount="-5"/></ActionsOnFailure>
        <LocationTypeChange from="x" to="y"/><LocationTypeChange from="q" to="z"/>
        <Icon texture="icons.png" sourcerect="1,2,3,4" color="9,8,7,255"/>
        <MapIcon texture="Content/map.png" scale="0.7" pulsate="true"/>
        <Portrait texture="Content/p.png"/><OverrideMusic state="4" type="boss"/>
        <Items><Item identifier="crate"/></Items>
      </CargoMission></Missions>"#);
    let m = c.get("m").unwrap();
    assert_eq!(m.allowed_locations, ["City"]);
    assert_eq!(m.allowed_connections.len(), 2);
    assert_eq!(m.allowed_connections[0].from, "anyoutpost");
    assert_eq!(m.allowed_connections[1].to, "");
    assert_eq!(m.reputation_rewards.len(), 2);
    assert_eq!(m.reputation_rewards[0].opposing_amount, -2.0);
    let ops: Vec<DataOp> = m.data_rewards.iter().map(|d| d.operation).collect();
    assert_eq!(ops, [DataOp::Set, DataOp::Add]);
    assert_eq!(c.errors.len(), 1, "the operation name: {:?}", c.errors);
    let t = &m.trigger_events[0];
    assert_eq!((t.state, t.probability, t.delay), (2, 1.0, 1.5));
    // A later element replaces the flag but appends its actions.
    assert!(!m.on_complete.campaign_only && m.on_failure.campaign_only);
    assert_eq!(m.on_complete.actions.len(), 2);
    assert!(matches!(
        m.on_failure.actions[0].kind,
        ActionKind::Money { amount: -5, .. }
    ));
    let change = m.location_type_change.as_ref().unwrap();
    assert_eq!(change.attr("to"), Some("z"), "the last one counts");
    let icon = m.presentation.icon.as_ref().unwrap();
    assert_eq!(
        icon.element.attr("texture"),
        Some("/game/Mods/Base/icons.png"),
        "a bare file name is relative to the defining file"
    );
    assert_eq!(m.icon_color(), [9, 8, 7, 255]);
    let map = m.presentation.map_icon.as_ref().unwrap();
    assert_eq!((map.scale, map.pulsate, map.rotate), (0.7, true, false));
    assert_eq!(m.presentation.override_music, [(4, "boss".to_owned())]);
    assert!(m.element.child("items").is_some(), "class data is kept");
}

#[test]
fn overrides_and_variants() {
    let c = build(&[
        (
            "Mod",
            r#"<Override><Missions><CargoMission identifier="A" reward="7"/></Missions></Override>"#,
            false,
        ),
        (
            "Other",
            r#"<Missions>
                <CargoMission identifier="v" variantof="base" reward="*2" commonness="3"/>
                <CargoMission identifier="orphan" variantof="missing"/>
                <CargoMission identifier="x" variantof="y"/><CargoMission identifier="y" inherit="x"/>
              </Missions>"#,
            false,
        ),
        (
            "Base",
            r#"<Missions><CargoMission identifier="a" reward="1"/>
                <CargoMission identifier="base" reward="100" commonness="1" textidentifier="shared">
                  <Icon texture="i.png"/></CargoMission></Missions>"#,
            true,
        ),
    ]);
    assert_eq!(c.get("a").unwrap().reward, 7);
    assert_eq!(c.get("a").unwrap().package.name, "Mod");
    let v = c.get("v").unwrap();
    assert_eq!((v.reward, v.commonness), (200, 3));
    assert_eq!(v.text_identifier, "shared");
    let icon = v.presentation.icon.as_ref().unwrap();
    assert_eq!(
        icon.element.attr("texture"),
        Some("/game/Mods/Base/i.png"),
        "relative to the parent's file"
    );
    assert!(c.get("orphan").is_none() && c.get("x").is_none());
    assert_eq!(c.errors.len(), 3, "{:?}", c.errors);
}

#[test]
fn tags_are_picked_in_numeric_id_order() {
    let c = one(r#"<Missions><CargoMission identifier="one" tags="t"/>
        <CargoMission identifier="two" tags="t"/><CargoMission identifier="three" tags="T,u"/>
        <CargoMission identifier="four" tags="u"/></Missions>"#);
    let v = c.with_tag("t");
    assert_eq!(v.len(), 3);
    assert!(v.windows(2).all(|w| w[0].numeric_id < w[1].numeric_id));
    assert_eq!(
        c.get("one").unwrap().numeric_id,
        crate::jobs::numeric_id("one")
    );
}

#[test]
fn text_fallbacks() {
    let c = build(&[(
        "Pack",
        r#"<Missions>
          <CargoMission identifier="m"/>
          <CargoMission identifier="n" textidentifier="shared" name="tag" description="Raw text"
             successmessage="Won" sonarlabel="wreck">
            <message header="h" text="Raw 0"/><message text="Raw 1"/><message text="Raw 2"/></CargoMission>
        </Missions>"#,
        false,
    )]);
    let t = |k: &str| -> Option<String> {
        Some(
            match k {
                "MissionName.m" => "Name M",
                "MissionDescription.m" => "Desc",
                "MissionMessage0.m" => "first",
                "MissionHeader0.m" => "head",
                "MissionMessage2.m" => "third",
                "tag" => "Tagged",
                "missioncompleted" => "Done",
                "missionfailed" => "Lost",
                "MissionSonarLabel.wreck" => "Wreck!",
                "MissionMessage1.shared" => "Text 1",
                _ => return None,
            }
            .to_owned(),
        )
    };
    let m = c.get("m").unwrap();
    assert_eq!(m.display_name(&t), "Name M");
    assert_eq!(m.success_text(&t), "Done");
    assert_eq!(m.failure_text(&t), "Lost");
    assert_eq!(m.neutral_text(&t), None);
    assert_eq!(m.sonar_label_text(&t), None);
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(
        m.message_texts(&t),
        [pair("head", "first"), pair("", "third")]
    );
    assert_eq!(
        m.name_with_package(&t),
        "Name M\n‖color:10,20,30‖[Pack]‖color:end‖"
    );
    let n = c.get("n").unwrap();
    assert_eq!(n.display_name(&t), "Tagged");
    assert_eq!(n.description_text(&t), "Raw text");
    assert_eq!(n.success_text(&t), "Won");
    assert_eq!(n.sonar_label_text(&t).as_deref(), Some("Wreck!"));
    // The compacted numbered text (index 1 → slot 0) is replaced by the
    // first `message` element.
    assert_eq!(
        n.message_texts(&t),
        [pair("h", "Raw 0"), pair("", "Text 1"), pair("", "Raw 2")]
    );
}
