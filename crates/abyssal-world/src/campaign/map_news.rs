// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What events change on the campaign's map and in its memory during a round, from the server's copy to
//! those of the clients: a mission, an open path, another kind of place, a value.
//!
//! Rules: `docs/specs/net-campaign.md` §10.

use abyssal_content::events::actions::DataOp;
use abyssal_sim::sim::events::combine_data;

use super::facts::{to_save, to_sim};
use super::round_state::{BoxIcon, CampaignRole, NoticeBox, RoundNotice};
use crate::map::StoreTexts;
use crate::map::missions::{self, Mission};
use crate::map::rules::{ChangeTypeOptions, change_type};
use crate::round::{RoundContent, RoundView};

/// Something an event has changed.
#[derive(Debug, Clone, PartialEq)]
pub enum MapNews {
    /// A mission has been unlocked.
    Mission {
        /// Its prefab.
        mission: String,
        /// The places it begins at and leads to, by their number on the map (−1: nowhere).
        ends: [i32; 2],
        /// Its place in the list of the first of them (−1: it is not there).
        index: i32,
        /// The player is to be told.
        notify: bool,
        /// Its name in the server's language.
        name: String,
        /// Its places are on the map now.
        discovered: bool,
    },
    /// A connection is open, by its number on the map.
    Path(u16),
    /// A location has other owners or is another place.
    Place {
        /// Its number on the map.
        location: u16,
        /// Its type.
        kind: String,
        /// Its factions; empty: none.
        factions: [String; 2],
    },
    /// A value of the campaign's memory.
    Memory {
        /// What happens to it.
        operation: DataOp,
        /// Its name.
        key: String,
        /// The value as text.
        value: String,
    },
}

/// Notes something for the clients, on a server.
pub(super) fn note(
    round: &mut RoundView<'_>,
    news: impl FnOnce(&RoundView<'_>) -> Option<MapNews>,
) {
    if round.campaign.role == CampaignRole::Server
        && let Some(news) = news(round)
    {
        round.campaign.map_news.push(news);
    }
}

/// The news of a mission that has just been unlocked at `location`.
pub(super) fn of_mission(
    round: &RoundView<'_>,
    content: &RoundContent,
    location: usize,
    prefab: &abyssal_content::missions::MissionPrefab,
    notify: bool,
) -> Option<MapNews> {
    let map = &round.session.as_deref()?.map;
    let list = &map.locations.get(location)?.missions;
    let same = |m: &&Mission| m.prefab.identifier == prefab.identifier;
    let index = list.available().collect::<Vec<_>>().iter().rposition(same);
    let ends = index
        .and_then(|i| list.available().nth(i))
        .map(|m| m.locations);
    let number = |i: usize| i32::try_from(i).unwrap_or(-1);
    let t = |tag: &str| content.texts.lookup(tag);
    Some(MapNews::Mission {
        mission: prefab.identifier.clone(),
        ends: ends.unwrap_or([location; 2]).map(number),
        index: index.map_or(-1, number),
        notify,
        name: crate::missions::texts::header(&t, prefab),
        discovered: map.discovered.contains(&location),
    })
}

/// The news of a location as it is now.
pub(super) fn of_place(round: &RoundView<'_>, location: usize) -> Option<MapNews> {
    let l = round.session.as_deref()?.map.locations.get(location)?;
    Some(MapNews::Place {
        location: u16::try_from(location).ok()?,
        kind: l.location_type.clone(),
        factions: [&l.faction, &l.secondary_faction].map(|f| f.clone().unwrap_or_default()),
    })
}

fn tell(round: &mut RoundView<'_>, text: String, icon: BoxIcon) {
    round.campaign.notices.push(RoundNotice::Box(NoticeBox {
        header: String::new(),
        text,
        icon,
    }));
}

/// The box about a new mission.
pub(super) fn tell_mission(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    mission: &str,
    name: &str,
) {
    let text = { content.texts.lookup("missionunlocked") }
        .unwrap_or_else(|| "missionunlocked".to_owned())
        .replace("[missionname]", name);
    tell(round, text, BoxIcon::Mission(mission.to_owned()));
}

/// The box about an open path.
pub(super) fn tell_path(round: &mut RoundView<'_>, content: &RoundContent) {
    let text = { content.texts.lookup("pathunlockedgeneric") }
        .unwrap_or_else(|| "pathunlockedgeneric".to_owned());
    tell(round, text, BoxIcon::Style("UnlockPathIcon"));
}

/// Takes over what the server has told, on a client.
pub fn follow(round: &mut RoundView<'_>, content: &RoundContent, news: MapNews) {
    match news {
        MapNews::Mission {
            mission,
            ends,
            index,
            notify,
            name,
            discovered,
        } => {
            let Some(prefab) = content.map.missions.get(&mission).cloned() else {
                tracing::error!("the server has unlocked the unknown mission \"{mission}\"");
                return;
            };
            if notify {
                tell_mission(round, content, &prefab.identifier, &name);
            }
            unlock(round, content, &prefab.identifier, ends, index, discovered);
        }
        MapNews::Path(number) => {
            let map = round.session.as_deref_mut().map(|s| &mut s.map);
            match map.and_then(|m| m.connections.get_mut(usize::from(number))) {
                Some(c) => {
                    c.locked = false;
                    tell_path(round, content);
                }
                None => tracing::error!("the server opens path {number}, which does not exist"),
            }
        }
        MapNews::Place {
            location,
            kind,
            factions,
        } => become_like(round, content, usize::from(location), &kind, factions),
        MapNews::Memory {
            operation,
            key,
            value,
        } => {
            let campaign = round.session.as_deref_mut().and_then(|s| s.campaign_mut());
            let Some(c) = campaign else { return };
            let now = c.metadata.get(&key).map(to_sim);
            if let Some(v) = combine_data(operation, now.as_ref(), &value) {
                let value = to_save(&v);
                super::feats::remembered(round.sim, &key, &value);
                c.metadata.set(&key, value);
            }
        }
    }
}

fn unlock(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    mission: &str,
    [from, to]: [i32; 2],
    index: i32,
    discovered: bool,
) {
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let (map, unsynced) = (&mut session.map, &mut session.unsynced);
    let known = |i: i32| usize::try_from(i).ok().filter(|i| *i < map.locations.len());
    let (Some(from), to) = (known(from), known(to)) else {
        return;
    };
    if discovered {
        for place in [Some(from), to].into_iter().flatten() {
            map.discover(place);
        }
    }
    let along = to.filter(|to| *to != from).and_then(|to| {
        let mut connections = map.locations[from].connections.iter().copied();
        connections.find(|&c| map.connections.get(c).is_some_and(|c| c.other(from) == to))
    });
    // The news of the map may have been faster than those of the mission.
    let there = |m: &Mission| {
        m.prefab.identifier.eq_ignore_ascii_case(mission) && m.locations[1] == to.unwrap_or(from)
    };
    if !map.locations[from].missions.available().any(there) {
        missions::unlock_by_identifier(map, &content.map, from, mission, along, unsynced);
    }
    let place = map.locations[from].missions.available().position(there);
    if place.and_then(|p| i32::try_from(p).ok()) != Some(index) {
        // The whole list comes with the map.
        tracing::warn!("the mission {mission} is number {place:?} here and {index} at the server");
    }
}

fn become_like(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    at: usize,
    kind: &str,
    factions: [String; 2],
) {
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let map = &mut session.map;
    if at >= map.locations.len() {
        tracing::error!("the server changes location {at}, which does not exist");
        return;
    }
    let texts = StoreTexts {
        english: &content.texts.english,
        current: &content.texts.current,
    };
    let other = !map.locations[at].location_type.eq_ignore_ascii_case(kind);
    match content.map.location_type_index(kind).filter(|_| other) {
        Some(ty) => {
            let critically_radiated =
                map.locations[at].is_critically_radiated(map.radiation.as_ref());
            // Its missions come with the map.
            let options = ChangeTypeOptions {
                create_stores: true,
                unlock_missions: false,
                critically_radiated,
            };
            let place = &mut map.locations[at];
            change_type(
                &content.map,
                &texts,
                place,
                ty,
                options,
                &mut session.unsynced,
            );
        }
        None if other => tracing::error!("the server knows a location type \"{kind}\""),
        None => {}
    }
    let faction = |id: &String| content.map.faction(id).map(|f| f.identifier.clone());
    let l = &mut map.locations[at];
    [l.faction, l.secondary_faction] = [faction(&factions[0]), faction(&factions[1])];
}
