// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Choosing the missions of the next round on the campaign map: which
//! missions the map lists for a destination, ticking them, and the mission
//! limit.
//!
//! Rules: `docs/specs/missions.md` §5.1, §9.1.

use super::missions::{Mission, in_connection};
use super::model::CampaignMap;

/// Why a mission is listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListedKind {
    /// A mission of the shown location in the connection: can be ticked.
    Main,
    /// A side objective of the connection: selected by itself.
    Side,
    /// A mission inside the destination, for information.
    NextLocation,
}

/// A mission by its place in the map: the location that offers it and the
/// index in that location's available list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MissionRef {
    /// The location.
    pub location: usize,
    /// Index among [`super::missions::LocationMissions::available`].
    pub index: usize,
}

/// The mission a reference names.
pub fn mission(map: &CampaignMap, r: MissionRef) -> Option<&Mission> {
    map.locations
        .get(r.location)?
        .missions
        .available()
        .nth(r.index)
}

fn at(map: &CampaignMap, location: usize) -> impl Iterator<Item = (MissionRef, &Mission)> {
    map.locations
        .get(location)
        .into_iter()
        .flat_map(|l| l.missions.available())
        .enumerate()
        .map(move |(index, m)| (MissionRef { location, index }, m))
}

/// The entries of the mission list (§9.1) for the connection from `here` to
/// `destination`: the missions towards it, then its own ones, side
/// objectives last. No [`ListedKind::Main`] or [`ListedKind::Side`] entry
/// means the list starts with "no mission".
pub fn listed(map: &CampaignMap, here: usize, destination: usize) -> Vec<(MissionRef, ListedKind)> {
    let kind = |m: &Mission| {
        if m.prefab.side_objective {
            ListedKind::Side
        } else {
            ListedKind::Main
        }
    };
    let mut out: Vec<(MissionRef, ListedKind)> = at(map, here)
        .filter(|(_, m)| m.prefab.show_in_menus && m.locations[1] == destination)
        .map(|(r, m)| (r, kind(m)))
        .collect();
    // Side objectives of this level count whichever end offers them.
    out.extend(
        at(map, destination)
            .filter(|(_, m)| {
                m.prefab.show_in_menus && m.prefab.side_objective && m.locations[1] == here
            })
            .map(|(r, _)| (r, ListedKind::Side)),
    );
    out.extend(
        at(map, destination)
            .filter(|(_, m)| m.prefab.show_in_menus && m.in_location())
            .map(|(r, _)| (r, ListedKind::NextLocation)),
    );
    out.sort_by_key(|(r, _)| mission(map, *r).is_some_and(|m| m.prefab.side_objective));
    out
}

/// The missions a connection shows on the map (§9.5).
pub fn on_map(map: &CampaignMap, connection: usize) -> Vec<&Mission> {
    let mut out = in_connection(map, connection);
    out.retain(|m| m.prefab.presentation.on_map);
    out
}

fn counts(m: &Mission, destination: usize) -> bool {
    m.locations.contains(&destination) && !m.prefab.side_objective && m.prefab.show_in_menus
}

/// Selected missions that count towards the limit for a destination.
/// `skip_round`: leave out those of the running round (the label).
pub fn selected_count(map: &CampaignMap, destination: usize, skip_round: bool) -> usize {
    map.current_location
        .and_then(|c| map.locations.get(c))
        .into_iter()
        .flat_map(|l| l.missions.selected())
        .filter(|m| counts(m, destination) && !(skip_round && m.in_round))
        .count()
}

/// Ticks or unticks a mission of the list (§5.1). A mission that cannot be
/// ticked, or one more than `max` allows, stays as it is. Returns whether
/// anything changed.
pub fn select_mission(
    map: &mut CampaignMap,
    r: MissionRef,
    destination: usize,
    selected: bool,
    max: usize,
) -> bool {
    let Some(m) = mission(map, r) else {
        return false;
    };
    let tickable = m.prefab.show_in_menus && !m.prefab.side_objective && !m.in_location();
    if !tickable || m.selected == selected {
        return false;
    }
    if selected && selected_count(map, destination, false) >= max {
        return false;
    }
    let list = map.locations[r.location].missions.available_mut();
    list[r.index].selected = selected;
    true
}

/// Ticks exactly these missions of the current location, given by their places
/// in its list, as far as they can be ticked and `max` allows for each
/// destination: the choice of a client in multiplayer.
pub fn choose_missions(map: &mut CampaignMap, chosen: &[usize], max: usize) {
    let Some(here) = map.current_location.filter(|l| *l < map.locations.len()) else {
        return;
    };
    let mut counts: Vec<(usize, usize)> = Vec::new();
    let list = map.locations[here].missions.available_mut();
    for (i, m) in list.iter_mut().enumerate() {
        if !m.prefab.show_in_menus || m.prefab.side_objective || m.in_location() {
            continue;
        }
        let to = m.locations[1];
        let at = counts
            .iter()
            .position(|(d, _)| *d == to)
            .unwrap_or_else(|| {
                counts.push((to, 0));
                counts.len() - 1
            });
        m.selected = chosen.contains(&i) && counts[at].1 < max;
        counts[at].1 += usize::from(m.selected);
    }
}

/// The list offers a mission of the current location but none is ticked:
/// leaving asks first (`round-flow.md` §7.6 step 2).
pub fn forgot_missions(map: &CampaignMap, here: usize, destination: usize) -> bool {
    let Some(current) = map.current_location else {
        return false;
    };
    let list: Vec<&Mission> = listed(map, here, destination)
        .into_iter()
        .filter(|(_, k)| *k == ListedKind::Main)
        .filter_map(|(r, _)| mission(map, r))
        .collect();
    !list.iter().any(|m| m.selected) && list.iter().any(|m| m.locations.contains(&current))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::MapContent;
    use crate::map::missions::start_round;
    use crate::map::missions::tests::{content, map};

    /// Adds a mission between two locations.
    fn add(m: &mut CampaignMap, c: &MapContent, id: &str, at: [usize; 2]) {
        let prefab = c.missions.get(id).expect("mission");
        m.locations[at[0]]
            .missions
            .available_mut()
            .push(Mission::new(prefab, at));
    }

    fn setup() -> (MapContent, CampaignMap) {
        let c = content();
        let mut m = map(&c);
        m.selected_location = None;
        for id in ["cargo1", "cargo2", "retry", "auto"] {
            add(&mut m, &c, id, [0, 1]);
        }
        add(&mut m, &c, "cargo1", [0, 3]);
        add(&mut m, &c, "inside", [1, 1]);
        add(&mut m, &c, "cargo3", [1, 0]);
        (c, m)
    }

    fn names(m: &CampaignMap, to: usize) -> Vec<(String, ListedKind)> {
        listed(m, 0, to)
            .into_iter()
            .map(|(r, k)| (mission(m, r).unwrap().prefab.identifier.clone(), k))
            .collect()
    }

    #[test]
    fn the_list_has_the_missions_there_then_those_inside() {
        let (_, m) = setup();
        let main = |s: &str| (s.to_owned(), ListedKind::Main);
        assert_eq!(
            names(&m, 1),
            [
                main("cargo1"),
                main("cargo2"),
                main("retry"),
                ("inside".to_owned(), ListedKind::NextLocation)
            ],
            "neither the hidden mission nor the one coming from there"
        );
        assert_eq!(names(&m, 3), [main("cargo1")]);
        assert!(names(&m, 2).is_empty());
    }

    #[test]
    fn side_objectives_come_last_from_either_end() {
        let (_, mut m) = setup();
        for (l, i) in [(0, 0), (1, 1)] {
            let x = &mut m.locations[l].missions.available_mut()[i];
            std::sync::Arc::make_mut(&mut x.prefab).side_objective = true;
        }
        let kinds: Vec<ListedKind> = names(&m, 1).into_iter().map(|(_, k)| k).collect();
        use ListedKind::*;
        assert_eq!(kinds, [Main, Main, NextLocation, Side, Side]);
        // They cannot be ticked.
        let side = listed(&m, 0, 1)[3].0;
        assert!(!select_mission(&mut m, side, 1, true, 9));
    }

    #[test]
    fn the_limit_counts_per_destination() {
        let (_, mut m) = setup();
        let list: Vec<MissionRef> = listed(&m, 0, 1).into_iter().map(|(r, _)| r).collect();
        assert!(forgot_missions(&m, 0, 1));
        assert!(select_mission(&mut m, list[0], 1, true, 2));
        assert!(!select_mission(&mut m, list[0], 1, true, 2), "already");
        assert!(select_mission(&mut m, list[1], 1, true, 2));
        assert!(!select_mission(&mut m, list[2], 1, true, 2), "the limit");
        assert!(!select_mission(&mut m, list[3], 1, true, 9), "inside");
        assert_eq!(selected_count(&m, 1, true), 2);
        // Another destination has its own count; the selection stays.
        let other = listed(&m, 0, 3)[0].0;
        assert!(select_mission(&mut m, other, 3, true, 2));
        assert_eq!(selected_count(&m, 1, false), 2);
        assert!(!forgot_missions(&m, 0, 1));
        assert!(!forgot_missions(&m, 0, 2), "nothing to choose from");
        assert!(select_mission(&mut m, list[0], 1, false, 2));
        assert!(select_mission(&mut m, list[2], 1, true, 2));
        // Those of the running round leave the label, not the limit.
        m.selected_location = Some(1);
        start_round(&mut m, false);
        assert_eq!(selected_count(&m, 1, true), 0);
        assert_eq!(selected_count(&m, 1, false), 2);
    }
}
