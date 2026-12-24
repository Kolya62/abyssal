// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Missions an outpost sends by itself: goods to a neighbour that lacks
//! them, raids, calls for help.
//!
//! Rules: `docs/specs/home-harbor/02-resources.md` §13.

use std::sync::Arc;

use abyssal_content::home_harbor::HomeHarbor;
use abyssal_content::home_harbor::economy::{Change, Condition, MissionTrigger};
use abyssal_content::missions::MissionPrefab;
use abyssal_core::random::{MtRandom, shuffle, value};

use super::stock::{Place, Stock};
use crate::map::missions::{self, TagOptions};
use crate::map::{CampaignMap, MapContent};

/// Whether a faction (none: nobody's place) fights the player.
pub type Hostile<'a> = dyn Fn(Option<&str>) -> bool + 'a;

/// What sending needs to know of the campaign.
#[derive(Clone, Copy)]
pub struct Campaign<'a> {
    /// The map's content.
    pub content: &'a MapContent,
    /// Who fights the player.
    pub hostile: &'a Hostile<'a>,
    /// The world step.
    pub step: i32,
}

/// The outpost that sends. While it does, it is not on the map.
pub(super) struct Sender<'a> {
    pub at: usize,
    pub stock: &'a mut Stock,
    pub place: &'a mut Place,
}

fn same(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

fn named(list: &[String], id: Option<&str>) -> bool {
    list.iter()
        .any(|x| x.eq_ignore_ascii_case(id.unwrap_or("")))
}

/// The locations up to `most` connections away, nearest first, with the way
/// there from `from` on (that one included).
pub(super) fn ways(map: &CampaignMap, from: usize, most: i32) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![vec![from]];
    let mut next = 0;
    while let Some(way) = out.get(next).cloned() {
        next += 1;
        if way.len() as i32 > most {
            continue;
        }
        let here = way.last().and_then(|&l| map.locations.get(l));
        let connections = here.map(|l| l.connections.as_slice()).unwrap_or_default();
        for c in connections.iter().filter_map(|&c| map.connections.get(c)) {
            let other = c.other(way[way.len() - 1]);
            if out.iter().all(|w| w.last() != Some(&other)) {
                let mut longer = way.clone();
                longer.push(other);
                out.push(longer);
            }
        }
    }
    out.remove(0);
    out
}

impl Campaign<'_> {
    /// Whether a mission of the trigger may go from one location to another.
    fn suits(&self, map: &CampaignMap, t: &MissionTrigger, s: &Sender<'_>, to: usize) -> bool {
        let [Some(here), Some(there)] = [s.at, to].map(|l| map.locations.get(l)) else {
            return false;
        };
        let [ours, theirs] = [here, there].map(|l| l.faction.as_deref());
        let owned = if to == s.at {
            s.place.player_owned
        } else {
            there.outpost.as_ref().is_some_and(|o| o.player_owned)
        };
        let enemy = if owned {
            (self.hostile)(ours)
        } else {
            let foe = ours.and_then(|f| self.content.faction(f));
            let foe = foe.map(|f| f.opposing_faction.as_str());
            same(theirs, foe.filter(|f| !f.is_empty()))
        };
        !(!t.gates && there.is_gate_between_biomes
            || t.entering && map.current_location != Some(to)
            || t.player_owned && !owned
            || t.peaceful && ((self.hostile)(ours) || (self.hostile)(theirs))
            || t.same_faction && !same(ours, theirs)
            || t.no_faction && theirs.is_some()
            || t.other_faction && (theirs.is_none() || same(ours, theirs))
            || t.same_faction_before && !same(there.previous_faction.as_deref(), ours)
            || t.hostile && !enemy)
    }

    /// The first of `ways` whose end suits.
    fn destination(
        &self,
        map: &CampaignMap,
        t: &MissionTrigger,
        s: &Sender<'_>,
        ways: Vec<Vec<usize>>,
    ) -> Option<Vec<usize>> {
        let data = &self.content.home_harbor;
        let of_both = |c: &&Condition| c.of_destination || c.with_destination;
        ways.into_iter().find(|way| {
            let [from, first, ..] = way[..] else {
                return false;
            };
            let to = way[way.len() - 1];
            let there = map.locations.get(to);
            let Some((loc, outpost)) = there.and_then(|l| Some((l, l.outpost.as_ref()?))) else {
                return false;
            };
            let Some(stock) = &outpost.stock else {
                return false;
            };
            if !self.suits(map, t, s, to) {
                return false;
            }
            let on_the_way = map
                .connection_between(from, first)
                .map(|c| missions::in_connection(map, c))
                .unwrap_or_default();
            if on_the_way
                .iter()
                .any(|m| named(&t.not_beside, Some(&m.prefab.mission_type)))
            {
                return false;
            }
            let place = outpost.place(self.content, loc, to);
            let mut asked = t.conditions.iter().filter(of_both);
            asked.all(|c| s.stock.holds_between(data, s.place, c, (stock, &place)))
        })
    }

    /// Sends a mission of `t` if all is right for one: to one of
    /// `candidates` (ways as of [`ways`]), else to anybody in reach.
    /// `resource`: whose trigger it is. The probability is the caller's.
    pub(super) fn send(
        &self,
        map: &mut CampaignMap,
        t: &MissionTrigger,
        s: &mut Sender<'_>,
        resource: Option<&str>,
        candidates: Option<Vec<Vec<usize>>>,
        unsynced: &mut MtRandom,
    ) -> Option<Arc<MissionPrefab>> {
        let data: &HomeHarbor = &self.content.home_harbor;
        let here = map.locations.get(s.at)?;
        let faction = here.faction.clone();
        let refused = |list: &[String], id: Option<&str>| !list.is_empty() && !named(list, id);
        if refused(&t.factions, faction.as_deref())
            || refused(&t.previous_factions, here.previous_faction.as_deref())
            || (t.distance <= 0 && !self.suits(map, t, s, s.at))
        {
            return None;
        }
        let mut own = t
            .conditions
            .iter()
            .filter(|c| !c.of_destination && !c.with_destination);
        if !own.all(|c| {
            s.stock
                .holds_between(data, s.place, c, (&*s.stock, &*s.place))
        }) {
            return None;
        }
        let way = if t.distance > 0 {
            let there = candidates.unwrap_or_else(|| {
                let mut all = ways(map, s.at, t.distance);
                shuffle(unsynced, &mut all);
                all
            });
            Some(self.destination(map, t, s, there)?)
        } else {
            None
        };
        let forced = way
            .as_ref()
            .and_then(|w| map.connection_between(s.at, w[1]));
        let fill = |id: &str| {
            let of = faction.as_deref().unwrap_or("").to_lowercase();
            id.to_lowercase().replace("[faction]", &of)
        };
        let difficulty = |l: &crate::map::Location| l.level.as_ref().map_or(0.0, |d| d.difficulty);
        let difficulty = if t.hardest_so_far {
            let seen = map
                .visited
                .iter()
                .filter(|l| !map.visited_remotely.contains(l));
            seen.filter_map(|&l| map.locations.get(l))
                .map(difficulty)
                .fold(0.0, f32::max)
        } else {
            difficulty(map.locations.get(s.at)?)
        };
        let content = self.content;
        let mission = if t.mission.is_empty() {
            let options = TagOptions {
                generator: None,
                forced,
                difficulty: Some(difficulty),
            };
            missions::unlock_by_tag(map, content, s.at, &fill(&t.tag), options, unsynced)
        } else {
            missions::unlock_by_identifier(map, content, s.at, &fill(&t.mission), forced, unsynced)
        }?;
        mission.origin = Some(s.at);
        let prefab = Arc::clone(&mission.prefab);
        let to = way.as_ref().and_then(|w| w.last().copied());
        if let Some(way) = way.filter(|w| mission.locations.iter().all(|l| w.contains(l))) {
            mission.path = way;
        }
        if t.discover {
            map.discover(s.at);
        }
        tracing::info!("location {} sends {} to {to:?}", s.at, prefab.identifier);

        let own = |id: &str, c: &Change, s: &mut Sender<'_>, rng: &mut MtRandom| {
            let id = if id.is_empty() { resource } else { Some(id) };
            match id {
                Some(id) => {
                    let chance = &mut || value(rng);
                    s.stock
                        .apply_for_mission(data, s.place, id, c, to, self.step, chance);
                }
                None => tracing::error!("a mission trigger changes no resource"),
            }
        };
        for (id, change) in &t.here {
            own(id, change, s, unsynced);
        }
        if let Some(i) = to
            && let Some(loc) = map.locations.get_mut(i)
            && let Some(mut there) = loc.outpost.take()
        {
            let mut place = there.place(content, loc, i);
            if let Some(stock) = &mut there.stock {
                for (id, change) in &t.there {
                    let chance = &mut || value(unsynced);
                    let from = Some(s.at);
                    stock.apply_for_mission(data, &mut place, id, change, from, self.step, chance);
                }
            }
            there.keep_place(loc, &place);
            loc.outpost = Some(there);
        }
        Some(prefab)
    }
}
