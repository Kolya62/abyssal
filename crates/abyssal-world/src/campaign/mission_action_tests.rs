// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `MissionAction` on the fixture map of `map::missions` (`event-actions.md`
//! §8, §15): the location search, creating a location, levels leading to
//! it, the generator, discovery and expiry.
//!
//! The map: 0 Outpost (x 200, current) — 1 City (500), 2 Abandoned (350),
//! 3 Capital (100); 1 — 6 None (900) — 4, 5 EndLocation.

use abyssal_content::events::actions::ActionKind;
use abyssal_content::events::{EventContent, EventSource};
use abyssal_xml::Document;

use super::*;
use crate::map::fixtures;
use crate::map::missions::tests::{content, here, map, rng};

/// An action with these attributes; `extended` before them: the DLC's.
fn def(attrs: &str) -> MissionActionDef {
    let (action, attrs) = match attrs.strip_prefix("extended ") {
        Some(rest) => ("MissionActionExtended", rest),
        None => ("MissionAction", attrs),
    };
    let xml = format!(
        r#"<RandomEvents><EventPrefabs><ScriptedEvent identifier="e"><{action} {attrs}/></ScriptedEvent></EventPrefabs></RandomEvents>"#
    );
    let doc = Document::parse(&xml).unwrap();
    let c = EventContent::build(
        &[EventSource {
            root: &doc.root,
            priority: 0,
            package: "Test",
            path: "e.xml",
            core: true,
        }],
        &[],
    );
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    let e = c.prefab("e").unwrap().scripted().unwrap().clone();
    match &e.actions[0].kind {
        ActionKind::Mission(m) => (**m).clone(),
        other => panic!("{other:?}"),
    }
}

fn unlock_seeded(m: &mut CampaignMap, attrs: &str, seed: u32) -> Option<Unlocked> {
    let mut g = MtRandom::from_u32(seed);
    run(
        m,
        &content(),
        &fixtures::texts(),
        &def(attrs),
        &mut g,
        &mut rng(),
        None,
    )
}

fn at(m: &mut CampaignMap, attrs: &str) -> Option<usize> {
    unlock_seeded(m, attrs, 1).map(|u| u.location)
}

#[test]
fn the_current_location_with_expiry_and_origin() {
    let c = content();
    let mut m = map(&c);
    m.discovered.clear();
    let u = unlock_seeded(&mut m, r#"missiontag="cargo" expireafter="3""#, 5).unwrap();
    assert_eq!(u.location, 0);
    let list: Vec<_> = m.locations[0].missions.available().collect();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].prefab.identifier, u.prefab.identifier);
    assert_eq!((list[0].origin, list[0].steps_until_expiry), (Some(0), 3));
    assert_eq!(m.discovered, [0]);
    // The same seed on the same map gives the same mission.
    let again = unlock_seeded(&mut map(&c), r#"missiontag="cargo""#, 5).unwrap();
    assert_eq!(again.prefab.identifier, u.prefab.identifier);
    // A mission with its own time limit does not expire.
    assert!(at(&mut m, r#"missionidentifier="timed" expireafter="3""#).is_some());
    let timed = m.locations[0].missions.available().last().unwrap();
    assert_eq!(timed.steps_until_expiry, -1);
    // Already there: nothing is unlocked.
    assert!(at(&mut m, r#"missionidentifier="timed""#).is_none());
    // Not discovered without a notification.
    m.discovered.clear();
    assert!(
        at(
            &mut m,
            r#"missionidentifier="retry" createunlocknotification="false""#
        )
        .is_some()
    );
    assert!(m.discovered.is_empty());
}

#[test]
fn the_search_walks_outwards() {
    let c = content();
    let base = map(&c);
    let find = |attrs: &str| {
        at(
            &mut base.clone(),
            &format!(r#"missionidentifier="retry" {attrs}"#),
        )
    };
    assert_eq!(find(r#"locationtype="City""#), Some(1));
    // `anyoutpost` finds the start itself, from distance 1 the first
    // neighbour in connection order.
    assert_eq!(find(r#"locationtype="anyoutpost""#), Some(0));
    assert_eq!(
        find(r#"locationtype="anyoutpost" minlocationdistance="1""#),
        Some(1)
    );
    assert_eq!(find(r#"locationtype="None" maxlocationdistance="1""#), None);
    assert_eq!(
        find(r#"locationtype="None" maxlocationdistance="2""#),
        Some(6)
    );
    // The Capital lies to the left: found only by the second search, and
    // the faction must own the location.
    assert_eq!(find(r#"locationtype="Capital""#), Some(3));
    assert_eq!(
        find(r#"locationtype="Capital" requiredfaction="alpha""#),
        Some(3)
    );
    assert_eq!(
        find(r#"locationtype="Capital" requiredfaction="beta""#),
        None
    );
    assert_eq!(find(r#"locationtype="City" maxmapposition="0.3""#), None);
    assert_eq!(find(r#"locationtype="City" minleveldifficulty="30""#), None);
    assert_eq!(find(r#"locationtype="City" allowedbiomes="deeps""#), None);
    assert_eq!(
        find(r#"locationtype="City" allowedbiomes="deeps,SHALLOWS""#),
        Some(1)
    );
}

#[test]
fn same_ring_neighbours_come_up_again() {
    // A triangle 0–1–2: walking from 0, location 2 is a neighbour of 1 that
    // was not checked yet, so it is seen again at distance 2.
    let c = content();
    let mut m = map(&c);
    let mut link = m.connections[0].clone();
    link.locations = [1, 2];
    m.connections.push(link);
    let i = m.connections.len() - 1;
    m.locations[1].connections.push(i);
    m.locations[2].connections.push(i);
    let attrs = r#"missionidentifier="retry" locationtype="Abandoned" minlocationdistance="2""#;
    assert_eq!(at(&mut m, attrs), Some(2));
    assert_eq!(at(&mut map(&c), attrs), None);
}

#[test]
fn creating_a_location() {
    let c = content();
    let mut m = map(&c);
    let attrs = r#"missionidentifier="retry" locationtype="Capital,City" minlocationdistance="4" requiredfaction="beta" createlocationifnotfound="true""#;
    // The only empty location may not change its type: an outpost far enough
    // away is wanted, there is none.
    assert!(m.locations[6].forbid_type_changes);
    assert_eq!(at(&mut m.clone(), attrs), None);
    m.locations[6].forbid_type_changes = false;
    // It is 2 steps away: closer than min(max(4, 3), max).
    assert_eq!(at(&mut m.clone(), attrs), None);
    // With a maximum of 2 the distance wanted is 2.
    let attrs = r#"missionidentifier="retry" locationtype="Capital,City" minlocationdistance="2" maxlocationdistance="2" requiredfaction="beta" createlocationifnotfound="true""#;
    assert_eq!(at(&mut m, attrs), Some(6));
    let l = &m.locations[6];
    assert!(l.is_type("Capital"), "the first type of the list");
    assert_eq!(l.display_name, "The Capital");
    assert_eq!(l.faction.as_deref(), Some("beta"));
    assert!(l.stores.rebuild_requested && m.discovered.contains(&6));
    assert_eq!(here(&m, 6), ["retry"]);
}

/// The DLC's own rules: only in an outpost of the player's, or where a
/// shortcut ends, and the place can get one.
#[test]
fn a_place_of_the_players_or_with_a_shortcut() {
    use crate::home_harbor::Outpost;
    let c = content();
    let mut m = map(&c);
    let ask =
        |more: &str| format!(r#"extended missionidentifier="retry" locationtype="City" {more}"#);
    let city = at(&mut m.clone(), &ask("")).expect("a city");
    for (rule, set) in [
        (
            r#"requireplayerowned="true""#,
            (|o: &mut Outpost| o.player_owned = true) as fn(&mut Outpost),
        ),
        (r#"requireshortcut="true""#, |o| o.has_shortcut = true),
    ] {
        assert_eq!(at(&mut m.clone(), &ask(rule)), None, "{rule}");
        let mut m = m.clone();
        let mut o = Outpost::default();
        set(&mut o);
        m.locations[city].outpost = Some(Box::new(o));
        assert_eq!(at(&mut m, &ask(rule)), Some(city), "{rule}");
    }
    m.locations[city].outpost = Some(Box::default());
    let makes = ask(r#"createshortcut="true""#);
    assert_eq!(at(&mut m, &makes), Some(city));
    assert!(m.locations[city].outpost.as_ref().unwrap().has_shortcut);
}

#[test]
fn in_a_level_leading_to_the_location() {
    let c = content();
    let mut m = map(&c);
    // `cargo1` goes from outposts: of the City's neighbours only 0 fits.
    let attrs =
        r#"missionidentifier="cargo1" locationtype="City" unlockinlevelleadingtolocation="true""#;
    m.current_location = Some(6);
    m.discovered.clear();
    let u = unlock_seeded(&mut m, attrs, 9).unwrap();
    assert_eq!(u.location, 0);
    let mission = m.locations[0].missions.available().next().unwrap();
    assert_eq!((mission.locations, mission.origin), ([0, 1], Some(0)));
    assert_eq!(m.discovered, [0]);
    // The order of the connections comes from the generator: every
    // neighbour of the City gets its turn.
    let mut seen: Vec<usize> = (0..40)
        .filter_map(|s| {
            unlock_seeded(
                &mut map(&c),
                r#"missionidentifier="retry" locationtype="City" unlockinlevelleadingtolocation="true""#,
                s,
            )
        })
        .map(|u| u.location)
        .collect();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen, [0, 6]);
}
