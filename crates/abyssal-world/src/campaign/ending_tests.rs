// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use super::*;
use crate::map::fixtures;
use crate::map::missions::tests::{content, here, map, rng};

/// A map after a long campaign: everything the end resets is set.
fn played(c: &MapContent) -> CampaignMap {
    let mut m = map(c);
    for i in 0..m.locations.len() {
        m.discover(i);
        m.visit(i, true, true, i == 3);
    }
    for conn in &mut m.connections {
        conn.passed = true;
        conn.locked = true;
        if let Some(l) = &mut conn.level {
            l.is_beacon_active = true;
            l.event_history = vec!["seen".into()];
        }
    }
    unlock_by_identifier(&mut m, c, 0, "retry", None, &mut rng()).unwrap();
    let l = &mut m.locations[0];
    l.last_type_change_message = Some("it burnt down".into());
    l.turns_in_radiation = 40;
    l.location_type = "Abandoned".into();
    m.current_location = m.end_locations.last().copied();
    m.selected_location = Some(1);
    m.selected_connection = Some(0);
    m
}

fn reset(m: &mut CampaignMap, c: &MapContent) {
    reset_map(m, c, &fixtures::texts(), &mut rng(), &mut rng());
}

#[test]
fn the_map_starts_over() {
    let c = content();
    let mut m = played(&c);
    let times = m.locations[2].times_visited;
    let seeds = [0, 1].map(|i| m.locations[i].level.as_ref().unwrap().seed.clone());
    reset(&mut m, &c);
    assert_eq!(m.current_location, m.start_location);
    assert_eq!((m.selected_location, m.selected_connection), (None, None));
    assert_eq!(m.discovered, [0], "only the start is known");
    assert_eq!(m.furthest_discovered, Some(0));
    assert!(m.visited.is_empty() && m.visited_remotely.is_empty());
    assert_eq!(m.locations[2].times_visited, times, "visits stay counted");
    let start = &m.locations[0];
    assert_eq!(start.location_type, "Outpost", "back to its first type");
    assert_eq!(start.last_type_change_message, None);
    assert_eq!(start.turns_in_radiation, 0);
    assert!(!here(&m, 0).contains(&"retry"), "old jobs are gone");
    for l in &m.locations {
        let hardest = c.biome(l.biome.as_deref().unwrap()).unwrap();
        let level = l.level.as_ref().unwrap();
        assert_eq!(level.difficulty, hardest.adjusted_max_difficulty());
        assert!(level.event_history.is_empty());
    }
    for conn in &m.connections {
        let level = conn.level.as_ref().unwrap();
        assert!(!conn.passed);
        assert!(conn.locked, "locks are not touched");
        assert!(!level.is_beacon_active && level.event_history.is_empty());
        assert_eq!(level.difficulty, conn.difficulty);
    }
    // The seeds of the levels as they were, not of the new ones.
    let road = m.connections[0].level.as_ref().unwrap();
    assert_eq!(road.seed, seeds.concat());
    let there = m.locations[1].level.as_ref().unwrap();
    assert_eq!(there.seed, format!("{}1", m.locations[1].name_identifier));
}

#[test]
fn places_that_keep_their_type_keep_it() {
    let c = content();
    let mut m = played(&c);
    m.locations[0].forbid_type_changes = true;
    reset(&mut m, &c);
    assert_eq!(m.locations[0].location_type, "Abandoned");
}

#[test]
fn forced_outposts_and_the_radiation() {
    let c = content();
    let mut m = played(&c);
    let end = m.end_locations[1];
    let level = m.locations[end].level.as_mut().unwrap();
    level.forced_outpost_params = Some("lastplace".into());
    if let Some(r) = &mut m.radiation {
        r.amount = 700.0;
    }
    reset(&mut m, &c);
    let level = m.locations[end].level.as_ref().unwrap();
    assert_eq!(level.forced_outpost_params.as_deref(), Some("lastplace"));
    if let (Some(r), Some(p)) = (&m.radiation, &c.params.radiation) {
        assert_eq!(r.amount, p.starting_radiation);
    }
}

#[test]
fn the_story_starts_over_but_the_run_is_remembered() {
    let mut c = Campaign::default();
    for key in [
        "campaign.endings",
        "Campaign.location.id",
        "upgrade.hull.reinforce",
        "tiermodifiers.weapons",
        "tiermodifieroverride",
        "reputation.faction.coalition",
        "lastchance",
    ] {
        c.metadata.set(key, MetaValue::Int(3));
    }
    c.event_log.events.push(Default::default());
    reset_story(&mut c);
    let left: Vec<_> = c.metadata.entries.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(left.len(), 5, "{left:?}");
    assert!(c.metadata.get("reputation.faction.coalition").is_none());
    assert!(c.metadata.get("lastchance").is_none());
    assert!(c.event_log.events.is_empty());
    assert_eq!(endings(&c.metadata), 3);
}
