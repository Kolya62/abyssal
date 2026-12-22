// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The round's missions and the factions' automatic missions with
//! hand-written fixtures (`missions.md` §16.1: round list, automatic
//! missions).
//!
//! The map: 0 Outpost (alpha, current, selected destination 1) — 1 City,
//! 2 Abandoned, 3 Capital (alpha); 1 — 6 None — 4, 5 EndLocation.

use abyssal_content::factions::{AutomaticMission, AutomaticMissionPlace};
use abyssal_content::missions::{MissionContent, MissionPackage, MissionSource};
use abyssal_xml::Document;

use super::super::content::FactionDef;
use super::super::missions::tests::{map, rng};
use super::super::{fixtures, missions};
use super::*;

const MISSIONS: &str = r#"<Missions>
  <CargoMission identifier="crates" type="Cargo"><LocationType from="any" to="any"/></CargoMission>
  <CustomMission identifier="inside" type="x"><LocationType identifier="anyoutpost"/></CustomMission>
  <CustomMission identifier="hidden" type="h" showinmenus="false"><LocationType from="any" to="any"/></CustomMission>
  <BeaconMission identifier="beaconeasy" type="Beacon" issideobjective="true" maxleveldifficulty="30"/>
  <BeaconMission identifier="beaconhard" type="Beacon" issideobjective="true" minleveldifficulty="31"/>
  <MonsterMission identifier="ground1" type="Monster" tags="huntinggrounds,easy" issideobjective="true" commonness="0"/>
  <MonsterMission identifier="ground2" type="Monster" tags="huntinggrounds" issideobjective="true" commonness="0"/>
  <MonsterMission identifier="ground3" type="Monster" tags="huntinggrounds,hard" issideobjective="true" commonness="0"/>
  <GotoMission identifier="finale" type="GoTo" tags="endlevel_locationconnection_1" commonness="0"/>
  <CustomMission identifier="raid1" type="Raid" tags="raid" disallowmissionsofsametype="true"><LocationType from="any" to="any"/></CustomMission>
  <CustomMission identifier="raid2" type="Raid" tags="raid" disallowmissionsofsametype="true"><LocationType from="any" to="any"/></CustomMission>
  <CustomMission identifier="feast" type="Feast" tags="feast"><LocationType identifier="any"/></CustomMission>
</Missions>"#;

fn content() -> MapContent {
    let doc = Document::parse(MISSIONS).unwrap();
    fixtures::content().with_missions(MissionContent::build(&[MissionSource {
        root: &doc.root,
        priority: 0,
        package: MissionPackage::default(),
        folder: String::new(),
        resolve: &|_| None,
    }]))
}

fn offer(m: &mut CampaignMap, c: &MapContent, id: &str, at: [usize; 2], selected: bool) {
    let mut x = Mission::new(c.missions.get(id).unwrap(), at);
    x.selected = selected;
    missions::add(m, at[0], x);
}

fn list(
    m: &mut CampaignMap,
    c: &MapContent,
    outpost: bool,
    playable: &dyn Fn(&MissionPrefab) -> bool,
) -> Vec<String> {
    let level = if outpost {
        m.locations[0].level.clone()
    } else {
        m.connections[0].level.clone()
    }
    .unwrap();
    let extras = Extras {
        content: c,
        level: &level,
        factions: FactionInput {
            reputation: &|_| 0.0,
            passed_levels: 3,
        },
        playable,
    };
    let out = build(m, outpost, Some(&extras));
    for (i, x) in out.iter().enumerate() {
        assert_eq!((x.round_slot, x.in_round), (Some(i), true));
    }
    out.iter().map(|m| m.prefab.identifier.clone()).collect()
}

fn setup(c: &MapContent) -> CampaignMap {
    let mut m = map(c);
    m.selected_connection = Some(0);
    m.selected_location = Some(1);
    m
}

#[test]
fn selected_missions_then_the_destinations_automatic_ones() {
    let c = content();
    let mut m = setup(&c);
    offer(&mut m, &c, "inside", [0, 0], false);
    offer(&mut m, &c, "crates", [0, 1], true);
    offer(&mut m, &c, "crates", [0, 3], true);
    offer(&mut m, &c, "hidden", [1, 0], false);
    offer(&mut m, &c, "hidden", [0, 1], false);
    assert_eq!(list(&mut m, &c, true, &|_| true), ["inside"]);
    assert_eq!(
        list(&mut m, &c, false, &|_| true),
        ["crates", "hidden", "hidden"]
    );
    // The round's copies know their place in the lists.
    let slots: Vec<_> = m.locations[0]
        .missions
        .available()
        .map(|m| m.round_slot)
        .collect();
    assert_eq!(slots, [None, Some(0), None, Some(1)]);
    let there = m.locations[1].missions.available().next().unwrap();
    assert_eq!(there.round_slot, Some(2));
}

/// The pick of a fresh generator with the level seed.
fn expected(seed: &str, weights: &[f32]) -> usize {
    let mut g = MtRandom::new(string_to_int(seed)).unwrap();
    weighted_index(&mut g, weights).unwrap()
}

#[test]
fn side_objectives_of_the_level() {
    let c = content();
    let mut m = setup(&c);
    let level = m.connections[0].level.as_mut().unwrap();
    level.has_beacon_station = true;
    level.has_hunting_grounds = true;
    let seed = level.seed.clone();
    // Difficulty 10: only the easy beacon; the threshold is 25.
    let grounds = sorted(&c, |p| p.has_tag(HUNTING_GROUNDS));
    let weights: Vec<f32> = grounds
        .iter()
        .map(|p| match &*p.identifier {
            // inverse_lerp(80, 25, 10) = 1 and inverse_lerp(35, 80, 10) = 0.
            "ground1" => 2.0,
            "ground3" => 0.5,
            _ => 1.0,
        })
        .collect();
    let ground = grounds[expected(&seed, &weights)].identifier.clone();
    let both = vec!["beaconeasy".to_owned(), ground.clone()];
    assert_eq!(list(&mut m, &c, false, &|_| true), both);
    // They are not stored anywhere.
    assert_eq!(m.locations[0].missions.available().count(), 0);
    // An active beacon needs nobody; what cannot be played is left out.
    let only_monsters =
        |p: &MissionPrefab| p.class == Some(abyssal_content::missions::MissionClass::Monster);
    assert_eq!(
        list(&mut m, &c, false, &only_monsters),
        std::slice::from_ref(&ground)
    );
    m.connections[0].level.as_mut().unwrap().is_beacon_active = true;
    assert_eq!(list(&mut m, &c, false, &|_| true), [ground]);
}

#[test]
fn the_end_levels_mission() {
    let c = content();
    let mut m = setup(&c);
    m.end_locations = vec![4, 1];
    m.connections[0].level.as_mut().unwrap().biome = "abyssend".into();
    assert_eq!(list(&mut m, &c, false, &|_| true), ["finale"]);
    m.end_locations = vec![1, 4];
    assert!(list(&mut m, &c, false, &|_| true).is_empty(), "other tag");
}

fn auto(tag: &str) -> AutomaticMission {
    AutomaticMission {
        tag: tag.into(),
        place: AutomaticMissionPlace::LocationConnection,
        reputation: [-100.0, 100.0],
        probability: [1.0, 1.0],
        max_from_faction_outpost: None,
        max_from_current: 0,
        only_between_own_outposts: false,
    }
}

fn with_auto(list: Vec<AutomaticMission>) -> MapContent {
    let mut c = content();
    let f = c
        .factions
        .iter_mut()
        .find(|f| f.identifier == "alpha")
        .unwrap();
    f.automatic_missions = list;
    c
}

fn input<'a>(reputation: &'a dyn Fn(&FactionDef) -> f32) -> FactionInput<'a> {
    FactionInput {
        reputation,
        passed_levels: 3,
    }
}

#[test]
fn automatic_missions_of_the_level() {
    let c = with_auto(vec![auto("raid"), auto("raid"), auto("feast")]);
    let m = map(&c);
    let run =
        |c: &MapContent, connection| automatic::for_connection(&m, c, connection, &input(&|_| 0.0));
    // One of its type; "feast" only works inside locations.
    let got = run(&c, 0);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].locations, [0, 1], "alpha owns 0, not 1");
    // The same draws give the same mission; the seed text ends with the
    // number of passed levels.
    let candidates = c.missions.with_tag("raid");
    let mut g = MtRandom::new(string_to_int("c03")).unwrap();
    use abyssal_core::random::GameRng;
    g.next_double();
    let pick = weighted_index(&mut g, &[1.0, 1.0]).unwrap();
    assert_eq!(got[0].prefab.identifier, candidates[pick].identifier);
    // Stored the other way round (2, 0): the owner is the start.
    assert_eq!(run(&c, 1)[0].locations, [0, 2]);
    // Both ends belong to the faction: one more draw decides.
    let both = run(&c, 2);
    let mut g = MtRandom::new(string_to_int("c23")).unwrap();
    g.next_double();
    weighted_index(&mut g, &[1.0, 1.0]);
    let swapped = g.next_double() < 0.5;
    assert_eq!(both[0].locations, if swapped { [3, 0] } else { [0, 3] });
}

#[test]
fn conditions_of_automatic_missions() {
    let m = map(&content());
    let count = |a: AutomaticMission, reputation: f32, connection| {
        let c = with_auto(vec![a]);
        automatic::for_connection(&m, &c, connection, &input(&|_| reputation)).len()
    };
    let far = |f: fn(&mut AutomaticMission)| {
        let mut a = auto("raid");
        f(&mut a);
        a
    };
    // Reputation range and the interpolated chance.
    let hated = far(|a| {
        a.reputation = [-100.0, -50.0];
        a.probability = [1.0, 0.0];
    });
    assert_eq!(count(hated.clone(), 0.0, 0), 0);
    assert_eq!(count(hated.clone(), -100.0, 0), 1);
    assert_eq!(count(hated, -50.0, 0), 0);
    // Only between outposts of the faction.
    let own = far(|a| a.only_between_own_outposts = true);
    assert_eq!([0, 2].map(|c| count(own.clone(), 0.0, c)), [0, 1]);
    // Elsewhere: not a part of the level.
    assert_eq!(count(far(|a| a.max_from_current = 2), 0.0, 0), 0);
    assert_eq!(
        count(far(|a| a.place = AutomaticMissionPlace::Outpost), 0.0, 0),
        0
    );
}

#[test]
fn automatic_missions_across_the_map() {
    let mut near = auto("raid");
    near.max_from_current = 1;
    near.max_from_faction_outpost = Some(1);
    let mut feast = auto("feast");
    feast.place = AutomaticMissionPlace::Outpost;
    feast.max_from_current = 1;
    let c = with_auto(vec![near, feast]);
    let mut m = map(&c);
    m.discovered = vec![0, 1, 3];
    automatic::across_map(&mut m, &c, &input(&|_| 0.0), &mut rng());
    let ids = |m: &CampaignMap, l: usize| -> Vec<(String, [usize; 2])> {
        m.locations[l]
            .missions
            .available()
            .map(|m| (m.prefab.mission_type.clone(), m.locations))
            .collect()
    };
    // Discovered places next to the current one, but not itself; a
    // connection needs one discovered end. Connection 4 (1 — 6) has no
    // alpha end, so nobody starts there.
    assert!(ids(&m, 1).contains(&("Feast".into(), [1, 1])));
    assert!(ids(&m, 3).contains(&("Feast".into(), [3, 3])));
    assert!(ids(&m, 2).is_empty(), "not discovered");
    assert!(!ids(&m, 0).iter().any(|(t, _)| t == "Feast"));
    let raids: Vec<_> = [0, 3]
        .into_iter()
        .flat_map(|l| ids(&m, l))
        .filter(|(t, _)| t == "Raid")
        .collect();
    assert_eq!(raids.len(), 3, "{raids:?}");
    // Not a second one of the type in the same connection.
    automatic::across_map(&mut m, &c, &input(&|_| 0.0), &mut rng());
    let again = [0, 3]
        .into_iter()
        .flat_map(|l| ids(&m, l))
        .filter(|(t, _)| t == "Raid")
        .count();
    assert_eq!(again, 3);
}

#[test]
fn a_long_mission_goes_on() {
    let doc = Document::parse(
        r#"<Missions><CustomMission identifier="far" discoverpathasprogressing="true"/>
          <CustomMission identifier="stubborn" continuepathcondition="OnlyWhenFailed"/>
          <CustomMission identifier="timed" timelimitworldsteps="1"/></Missions>"#,
    )
    .unwrap();
    let c = fixtures::content().with_missions(MissionContent::build(&[MissionSource {
        root: &doc.root,
        priority: 0,
        package: MissionPackage::default(),
        folder: String::new(),
        resolve: &|_| None,
    }]));
    let mut m = map(&c);
    let mission = |id: &str, path: &[usize]| {
        let mut x = Mission::new(c.missions.get(id).unwrap(), [path[0], path[1]]);
        x.origin = Some(3);
        x.path = path.to_vec();
        x
    };
    let far = mission("far", &[0, 1, 6, 4]);
    assert!(!missions::continue_path(&mut m, &far, false));
    assert!(missions::continue_path(&mut m, &far, true));
    let next = m.locations[1].missions.available().next().unwrap().clone();
    assert_eq!((next.locations, next.origin), ([1, 6], Some(3)));
    assert_eq!(
        (next.path.as_slice(), next.destination()),
        (&[1, 6, 4][..], 4)
    );
    assert!(m.discovered.contains(&1) && m.discovered.contains(&6));
    // The last leg has its result like any mission.
    let last = mission("far", &[6, 4]);
    assert!(!missions::continue_path(&mut m, &last, true));
    let stubborn = mission("stubborn", &[0, 1, 6]);
    assert!(!missions::continue_path(&mut m, &stubborn, true));
    assert!(missions::continue_path(&mut m, &stubborn, false));
    // A time limit leaves a result for the campaign to act on.
    offer(&mut m, &c, "timed", [0, 1], false);
    missions::world_step(&mut m, Some(0));
    let outcomes = missions::take_outcomes(&mut m);
    assert_eq!(outcomes.len(), 1);
    assert!(!outcomes[0].completed && outcomes[0].mission.failed);
    assert!(missions::take_outcomes(&mut m).is_empty());
}
