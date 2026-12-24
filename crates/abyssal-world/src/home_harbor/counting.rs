// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Counting the outpost the player is at: its people, light, furniture and
//! devices. What was counted last holds while nobody is there.
//!
//! Rules: `docs/specs/home-harbor/02-resources.md` §14.

use abyssal_content::home_harbor::HomeHarbor;
use abyssal_content::home_harbor::economy::Kind;
use abyssal_core::random::{MtRandom, value};
use abyssal_sim::sim::census::{Census, Room};
use abyssal_sim::{EntityKind, Simulation};

use super::generators::Generator;
use super::outpost::leave;
use super::stocking::Stockroom;
use crate::map::{CampaignMap, MapContent};
use crate::round::level::RoundLevel;
use crate::round::{RoundContent, RoundView};
use crate::store::own_shop;

// Matches original behaviour: a room is lit when its lights add up to more
// than this part of its width and height.
const LIT: f32 = 0.1;

/// An inhabitant.
struct Person {
    job: String,
    /// Levels of the skills that are asked for, by name.
    skills: Vec<(String, f32)>,
}

/// The rooms with enough light, in percent.
fn lit(rooms: &[Room]) -> f32 {
    let lit = rooms.iter().filter(|r| r.light / r.extent > LIT).count();
    if lit == 0 {
        return 0.0;
    }
    lit as f32 / rooms.len() as f32 * 100.0
}

/// How much a kind of resource there is, for the kinds that are counted.
fn amount(data: &HomeHarbor, kind: &Kind, census: &Census, people: &[Person]) -> Option<f32> {
    let is = |item: usize, name: &str| data.items.named(name).contains(&item);
    Some(match kind {
        Kind::Lighting => lit(&census.rooms),
        Kind::People {
            jobs,
            per_job,
            skill,
            from_level,
            per_skill: [low, high],
        } => people.iter().fold(0.0, |sum, p| {
            let named = !p.job.is_empty() && jobs.iter().any(|j| j.eq_ignore_ascii_case(&p.job));
            let level = p.skills.iter().find(|(s, _)| s == skill).map(|s| s.1);
            let by_skill = level.filter(|l| l >= from_level).map_or(0.0, |level| {
                let range = 100.0 - from_level;
                let part = if range == 0.0 {
                    0.0
                } else {
                    ((level - from_level) / range).clamp(0.0, 1.0)
                };
                low + (high - low) * part
            });
            sum + if named { *per_job } else { 0.0 } + by_skill
        }),
        Kind::Furnished {
            needs,
            without,
            counted,
            range: [least, most],
        } => {
            let rooms = census.rooms.iter().filter(|r| {
                let count = |name: &str| r.items.iter().filter(|i| is(**i, name)).count();
                let wanted = |name: &String| needs.iter().filter(|n| *n == name).count();
                let of_group = |i: &&usize| counted.iter().any(|c| is(**i, c));
                let group = r.items.iter().filter(of_group).count() as i32;
                without.iter().all(|w| count(w) == 0)
                    && needs.iter().all(|n| count(n) >= wanted(n))
                    && (counted.is_empty() || (*least..=*most).contains(&group))
            });
            rooms.count() as f32
        }
        _ => return None,
    })
}

/// The outpost is counted anew after a change, and whoever keeps shop there
/// has one.
pub fn settle(round: &mut RoundView<'_>, content: &RoundContent) {
    count(round, &content.map);
    open_shops(round, content);
}

/// The shops at the workstations of the player's own outpost
/// (`docs/specs/home-harbor/08-devices.md` §8).
fn open_shops(round: &mut RoundView<'_>, content: &RoundContent) {
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let Some(here) = session.map.current_location else {
        return;
    };
    let Some(loc) = session.map.locations.get_mut(here) else {
        return;
    };
    if !loc.outpost.as_ref().is_some_and(|o| o.player_owned) {
        return;
    }
    let mut keys = round.sim.workstation_shops();
    keys.retain(|k| !loc.stores.get(k).is_some_and(own_shop::is));
    if keys.is_empty() {
        return;
    }
    let goods = crate::store::campaign::content_of(content);
    let mut rng = round.sim.unsynced();
    let mut stores = std::mem::take(&mut loc.stores);
    let view = crate::store::campaign::view_of(loc, &goods, 0);
    for key in keys {
        own_shop::open(&mut stores, &key, &view, &goods, &mut rng);
    }
    loc.stores = stores;
    round.sim.set_unsynced(rng);
}

/// Counts the outpost of the round. Nothing happens away from one, or
/// without the DLC.
pub fn count(round: &mut RoundView<'_>, content: &MapContent) {
    let data = &content.home_harbor;
    let (Some(sub), false) = (round.level.start_outpost, data.resources.is_empty()) else {
        return;
    };
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let parts = parts_of(round.sim, round.level, sub);
    let mut census = round.sim.census(sub, &parts);
    // Matches original behaviour: what the outpost's making switched off
    // (doors to nowhere and their ladders) is not in the round, but counts.
    let records = &round.records.submarines;
    for e in parts
        .iter()
        .filter_map(|&s| records.get(s))
        .flat_map(|s| &s.entities)
    {
        if let EntityKind::Item(item) = &e.kind
            && e.disabled
            && !e.hidden_in_game
            && !item.non_interactable
        {
            *census.devices.entry(item.prefab).or_default() += 1;
        }
    }
    let mut skills: Vec<&str> = Vec::new();
    for r in &data.resources {
        if let Kind::People { skill, .. } = &r.behavior.kind
            && !skill.is_empty()
            && !skills.contains(&skill.as_str())
        {
            skills.push(skill);
        }
    }
    // The dead count until the player has left: they are missed later.
    let theirs = round.info.npcs.iter().map(|n| n.0);
    let own = round.campaign.dwellers.iter().map(|d| d.character);
    let ids: Vec<_> = if round.campaign.team1_outpost {
        own.collect()
    } else {
        theirs.collect()
    };
    let people: Vec<Person> = ids
        .into_iter()
        .map(|id| {
            let info = round.sim.character_info_snapshot(id);
            let level = |s: &&str| ((*s).to_owned(), round.sim.skill_level(id, s));
            Person {
                job: info.and_then(|i| i.job).unwrap_or_default(),
                skills: skills.iter().map(level).collect(),
            }
        })
        .collect();
    let Some(here) = session.map.current_location else {
        return;
    };
    let Some(loc) = session.map.locations.get_mut(here) else {
        return;
    };
    let Some(mut outpost) = loc.outpost.take() else {
        return;
    };
    if let Some(stock) = &mut outpost.stock {
        for r in &data.resources {
            if let Some(n) = amount(data, &r.behavior.kind, &census, &people) {
                stock.measure(data, &r.identifier, n);
            }
        }
    }
    outpost.devices = Some(census.devices);
    let makers = round.sim.makers(&parts);
    outpost.generators = makers.iter().map(Generator::of).collect();
    outpost.look(content, loc, here);
    let place = outpost.place(content, loc, here);
    let much = super::generators::herds_outgrow(&content.home_harbor, &outpost, &place);
    round.sim.set_herds_outgrow(much);
    loc.outpost = Some(outpost);
}

/// The submarines of the outpost: itself and the outposts docked to it.
pub(crate) fn parts_of(sim: &Simulation, level: &RoundLevel, sub: usize) -> Vec<usize> {
    let outposts = &level.generated_outposts;
    let mut parts = sim.connected_submarines(sub);
    parts.retain(|s| *s == sub || outposts.iter().any(|o| o.submarine == *s));
    parts
}

/// The player comes to an outpost: what it has is put into its cabinets.
pub(crate) fn arrive(
    sim: &mut Simulation,
    level: &RoundLevel,
    map: &mut CampaignMap,
    content: &MapContent,
    rng: &mut MtRandom,
) {
    let data = &content.home_harbor;
    let Some(sub) = level.start_outpost.filter(|_| !data.resources.is_empty()) else {
        return;
    };
    let Some(here) = map.current_location else {
        return;
    };
    let Some(loc) = map.locations.get_mut(here) else {
        return;
    };
    let Some(mut outpost) = loc.outpost.take() else {
        return;
    };
    let place = outpost.place(content, loc, here);
    if let Some(stock) = &outpost.stock {
        let parts = parts_of(sim, level, sub);
        let mut room = Stockroom {
            data,
            sim,
            sub,
            parts: &parts,
        };
        outpost.no_room = room.fill(stock, &place, rng);
    }
    loc.outpost = Some(outpost);
}

/// An event looks at what the outpost has: the goods that are there now
/// count.
pub(crate) fn recount(round: &mut RoundView<'_>, content: &MapContent) {
    count_goods(round, content, false);
}

/// An event changed what the outpost has: so do its cabinets.
pub(crate) fn refill(round: &mut RoundView<'_>, content: &MapContent) {
    if let Some(s) = round.session.as_deref_mut() {
        arrive(round.sim, round.level, &mut s.map, content, &mut s.unsynced);
    }
}

/// What was taken from the cabinets or brought there. `leaving`: the log
/// tells of it.
fn count_goods(round: &mut RoundView<'_>, content: &MapContent, leaving: bool) {
    let data = &content.home_harbor;
    let sub = round.level.start_outpost;
    let Some(sub) = sub.filter(|_| !data.resources.is_empty()) else {
        return;
    };
    let Some(map) = round.session.as_deref_mut().map(|s| &mut s.map) else {
        return;
    };
    let step = map.world_step_count;
    let Some(here) = map.current_location else {
        return;
    };
    let Some(loc) = map.locations.get_mut(here) else {
        return;
    };
    let Some(mut outpost) = loc.outpost.take() else {
        return;
    };
    let place = outpost.place(content, loc, here);
    if let Some(stock) = &mut outpost.stock {
        let parts = parts_of(round.sim, round.level, sub);
        let mut room = Stockroom {
            data,
            sim: round.sim,
            sub,
            parts: &parts,
        };
        room.count(stock, &place, &outpost.no_room, leaving.then_some(step));
    }
    if leaving {
        outpost.no_room.clear();
    }
    outpost.look(content, loc, here);
    loc.outpost = Some(outpost);
}

/// What the outpost lacks, or has plenty of, starts events when the player
/// comes.
pub(crate) fn start_events(round: &mut RoundView<'_>, content: &MapContent) {
    let data = &content.home_harbor;
    if round.level.start_outpost.is_none() || data.resources.is_empty() {
        return;
    }
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let Some(here) = session.map.current_location else {
        return;
    };
    let Some(loc) = session.map.locations.get(here) else {
        return;
    };
    let Some((outpost, stock)) = loc
        .outpost
        .as_ref()
        .and_then(|o| Some((o, o.stock.as_ref()?)))
    else {
        return;
    };
    let place = outpost.place(content, loc, here);
    let named = |list: &[String], id: &str| {
        list.is_empty() || list.iter().any(|x| x.eq_ignore_ascii_case(id))
    };
    for r in data
        .resources
        .iter()
        .filter(|r| stock.has(data, &r.identifier))
    {
        for t in &r.behavior.events {
            if value(&mut session.unsynced) <= t.probability
                && named(&t.factions, place.faction.as_deref().unwrap_or(""))
                && named(&t.location_types, &place.location_type)
                && t.conditions
                    .iter()
                    .all(|c| stock.holds_between(data, &place, c, (stock, &place)))
                && let Err(e) = round.sim.trigger_event(&t.event, &t.tag)
            {
                tracing::error!("event of the resource \"{}\": {e}", r.identifier);
            }
        }
    }
}

/// The player leaves the outpost.
pub fn depart(round: &mut RoundView<'_>, content: &MapContent) {
    count_goods(round, content, true);
    count(round, content);
    if let Some(session) = round.session.as_deref_mut() {
        leave(&mut session.map, content);
    }
}
