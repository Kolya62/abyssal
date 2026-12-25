// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The map of a client follows its server's.
//!
//! Rules: `docs/specs/net-campaign.md` §3.2.

use super::content::{MapContent, id_eq};
use super::missions::{self, Mission};
use super::model::CampaignMap;

/// A mission the server offers where the crew is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The mission's identifier.
    pub mission: String,
    /// The place among the location's connections of the one it leads
    /// along; `None`: it takes place here.
    pub connection: Option<usize>,
}

/// Makes the missions of the current location equal to the server's, in its
/// order: missions are chosen by their place in the list. What is there
/// already is kept, with its state. `chosen` are places in `offers`.
pub fn follow_missions(
    map: &mut CampaignMap,
    content: &MapContent,
    offers: &[Offer],
    chosen: &[usize],
) {
    let Some(here) = map.current_location else {
        return;
    };
    let Some(location) = map.locations.get_mut(here) else {
        return;
    };
    let mut old = std::mem::take(location.missions.available_mut());
    let connections = location.connections.clone();
    let mut list: Vec<Mission> = Vec::with_capacity(offers.len());
    for (place, offer) in offers.iter().enumerate() {
        let there = match offer.connection {
            None => Some(here),
            Some(c) => connections
                .get(c)
                .and_then(|&c| map.connections.get(c))
                .map(|c| c.other(here)),
        };
        let (Some(prefab), Some(there)) = (content.missions.get(&offer.mission), there) else {
            tracing::error!("the server offers an unknown mission: {offer:?}");
            continue;
        };
        let known = old.iter().position(|m| {
            id_eq(&m.prefab.identifier, &prefab.identifier) && m.locations[1] == there
        });
        let mut mission = match known {
            Some(i) => old.remove(i),
            None => {
                let new = Mission::new(prefab, [here, there]);
                missions::adjust_level(map, here, &new);
                new
            }
        };
        // Of those that lead somewhere only the ones to the chosen
        // destination can be chosen.
        mission.selected =
            chosen.contains(&place) && (there == here || map.selected_location == Some(there));
        list.push(mission);
    }
    if let Some(location) = map.locations.get_mut(here) {
        *location.missions.available_mut() = list;
    }
}

#[cfg(test)]
mod tests {
    use super::super::missions::tests::{content, here, map, rng};
    use super::*;
    use crate::map::missions::unlock_by_identifier;

    fn offer(mission: &str, connection: Option<usize>) -> Offer {
        Offer {
            mission: mission.to_owned(),
            connection,
        }
    }

    /// Location 0 has the connections 0 (to 1, chosen), 1 (to 2), 2 (to 3).
    #[test]
    fn the_missions_become_the_servers_in_its_order() {
        let c = content();
        let mut m = map(&c);
        m.selected_location = Some(1);
        unlock_by_identifier(&mut m, &c, 0, "cargo1", Some(0), &mut rng());
        unlock_by_identifier(&mut m, &c, 0, "zero", Some(1), &mut rng());
        m.locations[0].missions.available_mut()[0].times_attempted = 4;
        let offers = [
            offer("beacon", Some(1)),
            offer("CARGO1", Some(0)),
            offer("inside", None),
            offer("unheard-of", Some(0)),
            offer("cargo1", Some(9)),
        ];
        follow_missions(&mut m, &c, &offers, &[0, 1, 2]);
        assert_eq!(here(&m, 0), ["beacon", "cargo1", "inside"]);
        let list: Vec<&Mission> = m.locations[0].missions.available().collect();
        assert_eq!(list[1].times_attempted, 4, "it is the old one");
        assert_eq!(
            [list[0], list[1], list[2]].map(|m| m.locations[1]),
            [2, 1, 0]
        );
        // The first leads somewhere the crew does not want to go.
        assert_eq!(
            [list[0], list[1], list[2]].map(|m| m.selected),
            [false, true, true]
        );
        let level = m.connections[1].level.as_ref().expect("a level");
        assert!(level.has_beacon_station, "a new mission changes its level");

        follow_missions(&mut m, &c, &[], &[]);
        assert!(here(&m, 0).is_empty());
    }
}
