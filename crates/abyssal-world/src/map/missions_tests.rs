// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Missions of the campaign map with hand-written fixtures (`missions.md`
//! §16.1: allowed locations, unlocking, connection weights, world steps,
//! removal, save).

use abyssal_content::missions::{MissionContent, MissionPackage, MissionSource};
use abyssal_core::random::MtRandom;
use abyssal_xml::lossless::Layout;
use abyssal_xml::{Document, RawDocument, RawElement};

use super::super::content::MapContent;
use super::super::model::{CampaignMap, InitialMission, PendingTypeChange};
use super::super::save::{self, LoadOptions};
use super::super::type_change::{LocationFacts, TypeChangeInput, process_location};
use super::super::{GenerationMode, fixtures};
use super::*;

const LAYOUT: Layout<'static> = Layout {
    newline: "\n",
    indent: "  ",
};

const MISSIONS: &str = r#"<Missions>
  <CargoMission identifier="cargo1" type="cargo" tags="cargo" commonness="10">
    <LocationType from="anyoutpost" to="any"/></CargoMission>
  <CargoMission identifier="cargo2" type="cargo" tags="cargo" commonness="10">
    <LocationType from="anyoutpost" to="any"/></CargoMission>
  <CargoMission identifier="cargo3" type="cargo" tags="cargo" commonness="10" minleveldifficulty="80">
    <LocationType from="anyoutpost" to="any"/></CargoMission>
  <MonsterMission identifier="zero" type="kill" tags="zero" commonness="0">
    <LocationType from="any" to="any"/></MonsterMission>
  <AbandonedOutpostMission identifier="ruins1" type="ruins" tags="abandonedoutpost"
      blocklocationtypechanges="true" allowothermissionsinlevel="false">
    <LocationType identifier="Abandoned"/>
    <LocationTypeChange from="Abandoned" to="Outpost" requireddurationrange="2,3"/></AbandonedOutpostMission>
  <CustomMission identifier="inside" type="x"><LocationType identifier="anyoutpost"/></CustomMission>
  <CustomMission identifier="faction" type="x" requiredlocationfaction="beta"><LocationType identifier="any"/></CustomMission>
  <CustomMission identifier="todeep" requireddestinationfaction="alpha"><LocationType from="any" to="any"/></CustomMission>
  <CustomMission identifier="solo" type="solo" disallowmissionsofsametype="true"><LocationType from="any" to="any"/></CustomMission>
  <CustomMission identifier="solo2" type="solo"><LocationType from="any" to="any"/></CustomMission>
  <CustomMission identifier="weak" type="weak" disallowmissionsofsametype="true" allowreplacingwithmissionofsametype="true"
      allowreplacingwithothermissions="true"><LocationType from="any" to="any"/></CustomMission>
  <CustomMission identifier="weak2" type="weak"><LocationType from="any" to="any"/></CustomMission>
  <CustomMission identifier="pushy" type="p" replaceothermissionsinlevel="true"><LocationType from="any" to="any"/></CustomMission>
  <CustomMission identifier="auto" type="a" showinmenus="false"><LocationType from="any" to="any"/></CustomMission>
  <BeaconMission identifier="beacon" type="Beacon"><LocationType from="any" to="any"/></BeaconMission>
  <CustomMission identifier="timed" timelimitworldsteps="2"><LocationType from="any" to="any"/></CustomMission>
  <CustomMission identifier="timedgood" timelimitworldsteps="1" completewhentimelimitreached="true"><LocationType from="any" to="any"/></CustomMission>
  <CustomMission identifier="retry" allowretry="true"><LocationType from="any" to="any"/></CustomMission>
  <OddMission identifier="classless" type="?"/>
</Missions>"#;

pub(crate) fn content() -> MapContent {
    let doc = Document::parse(MISSIONS).unwrap();
    let missions = MissionContent::build(&[MissionSource {
        root: &doc.root,
        priority: 0,
        package: MissionPackage::default(),
        folder: String::new(),
        resolve: &|_| None,
    }]);
    // The Outpost fixture has two change rules; `City` guarantees itself.
    let mut c = fixtures::content().with_missions(missions);
    for t in &mut c.location_types {
        if t.identifier == "City" {
            t.guarantee_as_mission_destination = true;
        }
    }
    c
}

/// An outpost (0) linked to an empty place (1), an abandoned outpost (2) and
/// a capital (3) on its left; 1 is linked to the end location (4).
fn map_xml(extra: &str) -> String {
    let location = |i: usize, ty: &str, biome: &str, x: f32, more: &str, body: &str| {
        format!(
            r#"<location type="{ty}" originaltype="{ty}" name="n" biome="{biome}" position="{x},100" PriceMultiplier="1" IsGateBetweenBiomes="false" MechanicalPriceMultiplier="1" TimeSinceLastTypeChange="0" LastTypeChangeMessage="" turnsinradiation="0" WorldStepsSinceVisited="0" TimesVisited="0" nameIdentifier="LocationName.generic.{i}" nameFormatIndex="0" {more} i="{i}">
    <Level seed="l{i}" biome="{biome}" type="Outpost" difficulty="20" size="8000,6000" generationparams="shallowsoutpost" initialdepth="700" exhaustedEventSets="" />{body}
  </location>"#
        )
    };
    let connection = |i: usize, a: usize, b: usize| {
        format!(
            r#"<connection passed="false" locked="false" difficulty="10" biome="shallows" i="{i}" locations="{a},{b}">
    <Level seed="c{i}" biome="shallows" type="LocationConnection" difficulty="10" size="12000,8000" generationparams="shallowsa" initialdepth="1500" exhaustedEventSets="" />
  </connection>"#
        )
    };
    let parts = [
        location(0, "Outpost", "shallows", 200.0, r#"Faction="alpha""#, extra),
        location(1, "City", "shallows", 500.0, "", ""),
        location(2, "Abandoned", "shallows", 350.0, "", ""),
        location(3, "Capital", "shallows", 100.0, r#"Faction="alpha""#, ""),
        location(4, "EndLocation", "abyssend", 1000.0, "", ""),
        location(5, "EndLocation", "abyssend", 1100.0, "", ""),
        // The before-end location is forced to `None`: keep it out of the way.
        location(6, "None", "shallows", 900.0, "", ""),
        connection(0, 0, 1),
        connection(1, 2, 0),
        connection(2, 0, 3),
        connection(3, 6, 4),
        connection(4, 1, 6),
    ];
    format!(
        r#"<map version="1.15.40.0" currentlocation="0" worldstepcount="0" width="1200" height="300" selectedlocation="1" startlocation="0" endlocations="4,5" seed="s">
  {}
  <Radiation Amount="-100" Enabled="False" />
</map>"#,
        parts.join("\n  ")
    )
}

fn load_text(xml: &str, c: &MapContent) -> (CampaignMap, Vec<String>) {
    let raw: RawElement = RawDocument::parse(xml).unwrap().root;
    let opts = LoadOptions {
        radiation_enabled: false,
        mode: GenerationMode::Client,
        level_difficulty_multiplier: 1.0,
    };
    let l = save::load(&raw, c, &fixtures::texts(), &opts, &mut rng()).unwrap();
    (l.map, l.issues)
}

pub(crate) fn map(c: &MapContent) -> CampaignMap {
    load_text(&map_xml(""), c).0
}

pub(crate) fn rng() -> MtRandom {
    MtRandom::from_u32(7)
}

pub(crate) fn here(m: &CampaignMap, l: usize) -> Vec<&str> {
    m.locations[l]
        .missions
        .available()
        .map(|m| m.prefab.identifier.as_str())
        .collect()
}

fn by_id(m: &mut CampaignMap, c: &MapContent, l: usize, id: &str, forced: Option<usize>) -> bool {
    unlock_by_identifier(m, c, l, id, forced, &mut rng()).is_some()
}

#[test]
fn allowed_truth_table() {
    let c = content();
    let mut m = map(&c);
    let ok = |m: &CampaignMap, id: &str, a, b| allowed(m, &c, c.missions.get(id).unwrap(), a, b);
    // Connections: `anyoutpost` needs an outpost that is not `abandoned`.
    assert!(ok(&m, "cargo1", 0, 1) && ok(&m, "cargo1", 0, 2));
    assert!(!ok(&m, "cargo1", 2, 0) && !ok(&m, "cargo1", 6, 1));
    // Location types are ignored for connections and the other way round.
    assert!(!ok(&m, "inside", 0, 1) && !ok(&m, "cargo1", 0, 0));
    // In a location `anyoutpost` includes abandoned outposts.
    assert!(ok(&m, "inside", 0, 0) && ok(&m, "inside", 2, 2) && !ok(&m, "inside", 6, 6));
    assert!(!ok(&m, "faction", 0, 0));
    m.locations[0].faction = Some("beta".into());
    assert!(ok(&m, "faction", 0, 0));
}

#[test]
fn unlocking_by_identifier_and_duplicates() {
    let c = content();
    let mut m = map(&c);
    assert!(!by_id(&mut m, &c, 0, "missing", None));
    assert!(!by_id(&mut m, &c, 0, "classless", None));
    // Location missions stay in the location, connection ones pick an end.
    assert!(by_id(&mut m, &c, 0, "INSIDE", None));
    assert!(by_id(&mut m, &c, 0, "cargo1", Some(1)));
    let list: Vec<_> = m.locations[0].missions.available().collect();
    assert_eq!(list[0].locations, [0, 0]);
    assert_eq!(list[1].locations, [0, 2], "the forced connection");
    assert_eq!((list[1].origin, list[1].steps_since_unlocked), (Some(0), 0));
    assert!(!by_id(&mut m, &c, 0, "cargo1", Some(0)), "same prefab");
    // It only works in locations and this one does not fit.
    assert!(!by_id(&mut m, &c, 6, "inside", None));
    // The other end is only checked for automatic missions.
    assert!(by_id(&mut m, &c, 0, "retry", Some(0)) && by_id(&mut m, &c, 1, "retry", Some(0)));
    assert!(by_id(&mut m, &c, 0, "auto", Some(0)) && !by_id(&mut m, &c, 1, "auto", Some(0)));
}

#[test]
fn replacing_and_blocking() {
    let c = content();
    let mut m = map(&c);
    assert!(by_id(&mut m, &c, 0, "solo", Some(0)));
    assert!(!by_id(&mut m, &c, 0, "solo2", Some(0)), "blocked");
    assert!(by_id(&mut m, &c, 0, "solo2", Some(1)), "another connection");
    assert!(by_id(&mut m, &c, 0, "weak", Some(0)));
    assert!(by_id(&mut m, &c, 0, "weak2", Some(0)), "replaces its like");
    assert_eq!(here(&m, 0), ["solo", "solo2", "weak2"]);
    assert!(by_id(&mut m, &c, 0, "weak", Some(1)));
    assert!(by_id(&mut m, &c, 0, "pushy", Some(1)));
    assert_eq!(here(&m, 0), ["solo", "solo2", "weak2", "pushy"]);
    // A mission that allows no others clears the list and blocks it.
    assert!(by_id(&mut m, &c, 2, "timed", None));
    assert!(by_id(&mut m, &c, 2, "ruins1", None));
    assert_eq!(here(&m, 2), ["ruins1"]);
    assert!(!by_id(&mut m, &c, 2, "timed", None));
    assert!(unlock_by_tag(&mut m, &c, 2, "cargo", TagOptions::default(), &mut rng()).is_none());
}

fn tagged(
    m: &mut CampaignMap,
    c: &MapContent,
    seed: u32,
    difficulty: Option<f32>,
) -> Option<String> {
    let mut g = MtRandom::from_u32(seed);
    let options = TagOptions {
        generator: Some(&mut g),
        difficulty,
        ..TagOptions::default()
    };
    unlock_by_tag(m, c, 0, "cargo", options, &mut rng()).map(|m| m.prefab.identifier.clone())
}

#[test]
fn unlocking_by_tag_is_decided_by_the_generator() {
    let c = content();
    let base = map(&c);
    let picks: Vec<_> = (0..20)
        .map(|s| tagged(&mut base.clone(), &c, s, None).unwrap())
        .collect();
    let again: Vec<_> = (0..20)
        .map(|s| tagged(&mut base.clone(), &c, s, None).unwrap())
        .collect();
    assert_eq!(picks, again, "the same seed gives the same mission");
    // Expected pick: weighted over the prefabs in numeric id order.
    let mut order: Vec<_> = ["cargo1", "cargo2"]
        .map(|i| c.missions.get(i).unwrap())
        .to_vec();
    order.sort_by_key(|p| p.numeric_id);
    for (s, got) in picks.iter().enumerate() {
        let i = weighted_index(&mut MtRandom::from_u32(s as u32), &[10.0, 10.0]).unwrap();
        assert_eq!(got, &order[i].identifier);
    }
    assert!(picks.contains(&"cargo1".to_owned()) && picks.contains(&"cargo2".to_owned()));
    // The own level's difficulty (20) excludes cargo3; 90 allows all three.
    assert!(!picks.contains(&"cargo3".to_owned()));
    assert!((0..40).any(|s| tagged(&mut base.clone(), &c, s, Some(90.0)).unwrap() == "cargo3"));
    // Every mission with the tag once, the difficulty rule falling back.
    let mut m = base.clone();
    let mut got: Vec<_> = (0..4).map(|s| tagged(&mut m, &c, s, None)).collect();
    assert_eq!(got.pop(), Some(None), "nothing left");
    assert_eq!(got[2].as_deref(), Some("cargo3"));
    // Zero weights: the pick may be any entry with r ≤ 0, here the only one.
    let mut m = base;
    assert!(unlock_by_tag(&mut m, &c, 0, "zero", TagOptions::default(), &mut rng()).is_some());
    assert!(unlock_by_tag(&mut m, &c, 0, "nosuch", TagOptions::default(), &mut rng()).is_none());
}

#[test]
fn a_forced_connection_has_no_fallback() {
    let c = content();
    let mut m = map(&c);
    let tag = |m: &mut CampaignMap, forced| {
        let options = TagOptions {
            forced: Some(forced),
            ..TagOptions::default()
        };
        unlock_by_tag(m, &c, 2, "cargo", options, &mut rng()).is_some()
    };
    // From an abandoned outpost no cargo mission is suitable.
    assert!(!tag(&mut m, 1));
    // Without a forced connection every unused prefab becomes a candidate.
    assert!(unlock_by_tag(&mut m, &c, 2, "cargo", TagOptions::default(), &mut rng()).is_some());
}

#[test]
fn connection_weights() {
    let c = content();
    let mut m = map(&c);
    let w = |m: &CampaignMap, conn| connection_weight(m, &c, 0, conn);
    // City guarantees itself while no visible mission leads there.
    assert_eq!(w(&m, 0), GUARANTEED_WEIGHT);
    // The first zone prefers the right: dx = 150 → lerp(1, 2, 0.5).
    assert!((w(&m, 1) - 1.5).abs() < 1e-6);
    assert!((w(&m, 2) - 0.1).abs() < 1e-6, "to the left");
    m.connections[1].passed = true;
    assert!((w(&m, 1) - 1.1).abs() < 1e-6);
    // One visible mission: ÷ 2 (dx = 300 → 2.0); two: ÷ 4.
    assert!(by_id(&mut m, &c, 0, "auto", Some(0)));
    assert_eq!(w(&m, 0), GUARANTEED_WEIGHT, "hidden missions do not count");
    assert!(by_id(&mut m, &c, 0, "cargo1", Some(0)));
    assert!((w(&m, 0) - 1.0).abs() < 1e-6);
    assert!(by_id(&mut m, &c, 0, "cargo2", Some(0)));
    assert!((w(&m, 0) - 0.5).abs() < 1e-6);
    let r = m.radiation.as_mut().unwrap();
    (r.enabled, r.amount) = (true, 600.0);
    assert!((w(&m, 0) - 0.0005).abs() < 1e-6);
}

#[test]
fn world_steps_expiry_and_time_limits() {
    let c = content();
    let mut m = map(&c);
    for id in ["cargo1", "timed", "timedgood", "retry"] {
        assert!(by_id(&mut m, &c, 0, id, Some(0)));
    }
    let list = m.locations[0].missions.available_mut();
    list[0].steps_until_expiry = 2;
    list[3].steps_until_expiry = 1;
    list[3].in_round = true;
    // At the round's location nothing expires, but time limits run.
    world_step(&mut m, Some(0));
    assert_eq!(here(&m, 0), ["cargo1", "timed", "retry"]);
    world_step(&mut m, Some(1));
    assert_eq!(here(&m, 0), ["cargo1", "retry"], "timed failed");
    world_step(&mut m, Some(1));
    assert_eq!(here(&m, 0), ["retry"], "a played mission does not expire");
    assert_eq!(
        m.locations[0]
            .missions
            .available()
            .next()
            .unwrap()
            .steps_since_unlocked,
        3
    );
}

#[test]
fn removal_matrix() {
    let c = content();
    let of = |id: &str| Mission::new(c.missions.get(id).unwrap(), [0, 1]);
    let mut a = of("cargo1");
    assert!(!a.removable());
    a.failed = true;
    assert!(a.removable());
    let mut b = of("retry");
    b.failed = true;
    assert!(!b.removable(), "can be played again");
    b.completed = true;
    assert!(b.removable());
    b.force_failure = true;
    b.force_retry = true;
    assert!(!b.removable(), "force retry wins");
}

#[test]
fn pending_picks_and_destination_checks() {
    let c = content();
    let mut m = map(&c);
    m.locations[2].initial_missions = vec![InitialMission::Tag("abandonedoutpost".into())];
    m.locations[0].initial_missions = vec![InitialMission::Identifier("inside".into())];
    settle(&mut m, &c, &mut rng());
    assert_eq!((here(&m, 2), here(&m, 0)), (vec!["ruins1"], vec!["inside"]));
    assert!(m.locations.iter().all(|l| l.initial_missions.is_empty()));
    assert!(m.locations[2].type_changes_blocked(&c));
    assert!(by_id(&mut m, &c, 0, "todeep", Some(2)));
    settle(&mut m, &c, &mut rng());
    assert_eq!(here(&m, 0), ["inside", "todeep"]);
    m.locations[3].faction = Some("beta".into());
    settle(&mut m, &c, &mut rng());
    assert_eq!(here(&m, 0), ["inside"], "its destination changed hands");
    // Without mission content the picks wait.
    let bare = fixtures::content();
    m.locations[0].initial_missions = vec![InitialMission::Identifier("inside".into())];
    settle(&mut m, &bare, &mut rng());
    assert_eq!(m.locations[0].initial_missions.len(), 1);
}

#[test]
fn a_mission_changes_its_locations_type() {
    let c = content();
    let mut m = map(&c);
    m.current_location = None;
    m.locations[2].pending_type_change = Some(PendingTypeChange::Mission {
        identifier: "ruins1".into(),
        timer: 2,
    });
    let texts = fixtures::texts();
    let input = TypeChangeInput {
        content: &c,
        texts: &texts,
    };
    let facts = LocationFacts {
        population_fraction: 1.0,
    };
    let mut notices = Vec::new();
    let mut step =
        |m: &mut CampaignMap| process_location(m, &input, 2, true, facts, &mut rng(), &mut notices);
    assert!(!step(&mut m));
    assert!(step(&mut m));
    assert!(m.locations[2].is_type("Outpost"));
    assert_eq!(m.locations[2].pending_type_change, None);
    assert_eq!(
        notices[0].message_tag,
        "LocationChange.Abandoned.ChangeTo.Outpost"
    );
}

#[test]
fn beacon_missions_adjust_their_level() {
    let c = content();
    let mut m = map(&c);
    m.connections[0].level.as_mut().unwrap().is_beacon_active = true;
    assert!(by_id(&mut m, &c, 0, "beacon", Some(0)));
    let l = m.connections[0].level.as_ref().unwrap();
    assert!(l.has_beacon_station && !l.is_beacon_active);
}

#[test]
fn the_rounds_list() {
    let c = content();
    let mut m = map(&c);
    assert!(by_id(&mut m, &c, 0, "inside", None));
    for (id, conn) in [("cargo1", 0), ("cargo2", 0), ("auto", 1)] {
        assert!(by_id(&mut m, &c, 0, id, Some(conn)));
    }
    m.locations[0].missions.available_mut()[1].selected = true;
    let round = |m: &CampaignMap| -> Vec<String> {
        m.locations[0]
            .missions
            .available()
            .filter(|m| m.in_round)
            .map(|m| m.prefab.identifier.clone())
            .collect()
    };
    start_round(&mut m, true);
    assert_eq!(round(&m), ["inside"]);
    assert!(m.locations[0].missions.selected().count() == 3);
    // Leaving to 1: its own mission is deselected, the automatic one of
    // another connection stays selected but is not played.
    m.selected_location = Some(1);
    start_round(&mut m, false);
    assert_eq!(round(&m), ["cargo1"]);
    let selected: Vec<_> = m.locations[0]
        .missions
        .selected()
        .map(|m| m.prefab.identifier.as_str())
        .collect();
    assert_eq!(selected, ["cargo1", "auto"]);
}

const SAVED: &str = r#"
    <missions future="1">
      <mission prefabid="cargo1" destinationindex="1" TimesAttempted="2" origin="3" worldstepssinceunlocked="4" selected="true" WorldStepsUntilExpiry="3" />
      <mission prefabid="modded" destinationindex="1" TimesAttempted="0" origin="0" worldstepssinceunlocked="9" selected="false" odd="x" />
      <mission prefabid="INSIDE" destinationindex="0" TimesAttempted="0" origin="0" worldstepssinceunlocked="0" selected="false" later="y"><child /></mission>
      <mission prefabid="cargo2" destinationindex="2" TimesAttempted="0" origin="0" worldstepssinceunlocked="1" selected="false" PathLocationIndices="0,2" />
    </missions>
    <plugin a="b" />"#;

fn location_text(m: &CampaignMap, c: &MapContent, i: usize) -> String {
    let map = save::write(m, c);
    let i = i.to_string();
    let l = map
        .elements()
        .map(|(_, e)| e)
        .find(|e| e.is("location") && e.attr("i") == Some(&i))
        .unwrap()
        .clone();
    l.write(LAYOUT)
}

#[test]
fn saved_missions_round_trip() {
    let c = content();
    let xml = map_xml(SAVED);
    let (m, issues) = load_text(&xml, &c);
    assert_eq!(issues.len(), 1, "the missing prefab: {issues:?}");
    let list: Vec<_> = m.locations[0].missions.available().collect();
    assert_eq!(here(&m, 0), ["cargo1", "inside", "cargo2"]);
    assert_eq!((list[0].locations, list[0].origin), ([0, 1], Some(3)));
    assert_eq!(
        (list[0].times_attempted, list[0].steps_since_unlocked),
        (2, 4)
    );
    assert_eq!((list[0].steps_until_expiry, list[0].selected), (3, true));
    assert_eq!(
        (list[1].steps_until_expiry, list[1].in_location()),
        (-1, true)
    );
    assert_eq!((&list[2].path[..], list[2].destination()), (&[0, 2][..], 2));
    // Unchanged: the element is written as it was read, with the unknown
    // prefab, attributes and children in place.
    let source = RawDocument::parse(&xml).unwrap().root;
    let before = source.elements().map(|(_, e)| e).next().unwrap().clone();
    let of = |l: &RawElement| l.child("missions").unwrap().write(LAYOUT);
    let after = RawDocument::parse(&location_text(&m, &c, 0)).unwrap().root;
    assert_eq!(of(&after), of(&before));
    let names: Vec<&str> = after.elements().map(|(_, e)| e.name()).collect();
    assert_eq!(names, ["Level", "missions", "plugin"]);
}

#[test]
fn changed_missions_are_written_from_state() {
    let c = content();
    let (mut m, _) = load_text(&map_xml(SAVED), &c);
    let list = m.locations[0].missions.available_mut();
    list.remove(0);
    list[0].selected = true;
    let new = unlock_by_identifier(&mut m, &c, 0, "retry", Some(0), &mut rng()).unwrap();
    new.steps_until_expiry = 3;
    let text = location_text(&m, &c, 0);
    let l = RawDocument::parse(&text).unwrap().root;
    let missions = l.child("missions").unwrap();
    let ids: Vec<_> = missions
        .elements()
        .filter_map(|(_, e)| e.attr("prefabid"))
        .collect();
    assert_eq!(ids.len(), 4);
    assert!(ids.contains(&"modded") && ids.contains(&"retry") && !ids.contains(&"cargo1"));
    assert!(text.contains(r#"odd="x""#) && text.contains(r#"later="y""#));
    // A new record has the original's attributes in its order.
    assert!(
        text.contains(
            r#"<mission prefabid="retry" destinationindex="1" TimesAttempted="0" origin="0" worldstepssinceunlocked="0" selected="false" WorldStepsUntilExpiry="3""#
        ),
        "{text}"
    );
    // Loading it again gives the same missions.
    let (again, _) = load_text(&save::write(&m, &c).write(LAYOUT), &c);
    let a: Vec<_> = m.locations[0].missions.available().collect();
    let b: Vec<_> = again.locations[0].missions.available().collect();
    assert_eq!(a.len(), b.len());
    for x in a {
        assert!(b.contains(&x), "{x:?}");
    }
    // Without missions there is no element.
    m.locations[0].missions.clear();
    assert!(!location_text(&m, &c, 0).contains("missions"));
}

#[test]
fn odd_records_are_read_like_the_original() {
    let c = content();
    let (m, _) = load_text(
        &map_xml(
            r#"<missions>
          <mission prefabid="cargo1" destinationindex="99" origin="99" PathLocationIndices="0,77,1"/>
          <mission prefabid="cargo2" destinationindex="1" PathLocationIndices="0,1,6,99,2"/>
        </missions><missions><mission prefabid="inside"/></missions>"#,
        ),
        &c,
    );
    let list: Vec<_> = m.locations[0].missions.available().collect();
    assert_eq!(list.len(), 2, "only the first element counts");
    // The other end of the first connection; the missing step count is −1.
    assert_eq!((list[0].locations, list[0].origin), ([0, 1], Some(0)));
    assert_eq!(
        (list[0].steps_since_unlocked, list[0].steps_until_expiry),
        (-1, -1)
    );
    assert!(list[0].path.is_empty(), "the path misses its destination");
    assert_eq!(list[1].path, [0, 1, 6]);
    assert_eq!(list[1].destination(), 6);
}

#[test]
fn generation_draws_do_not_depend_on_missions() {
    use super::super::{GenerationOptions, generate};
    let options = GenerationOptions::single_player("draws");
    let texts = fixtures::texts();
    let bare = fixtures::content();
    let with = content();
    let a = generate(&bare, &texts, &options, &mut rng()).unwrap();
    let b = generate(&with, &texts, &options, &mut rng()).unwrap();
    assert!(fixtures::advanced_by(&a.synced, &b.synced, 0));
    for (x, y) in a.map.locations.iter().zip(&b.map.locations) {
        assert_eq!(x.location_type, y.location_type);
        assert_eq!(x.name_identifier, y.name_identifier);
        // Abandoned outposts have their mission from the start.
        let expected = usize::from(y.is_type("Abandoned") && !x.initial_missions.is_empty());
        assert_eq!(y.missions.available().count(), expected);
    }
}
