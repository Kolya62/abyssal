// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What follows when the people of an outpost die: the others mourn them,
//! and an outpost with hardly anybody left can be claimed.
//!
//! Rules: `docs/specs/home-harbor/03-ownership.md` §7.

use abyssal_content::home_harbor::economy::{Kind, Operator};
use abyssal_sim::EntityId;

use crate::missions::outpost::HOSTAGES_KILLED;
use abyssal_content::missions::MissionClass;

use super::dwellers;
use super::log::{Entry, Reason};
use crate::map::LevelType;
use crate::round::npcs::Population;
use crate::round::{RoundContent, RoundView};

/// The events that offer it, by tag.
const CLAIMABLE: &str = "outpostclaimable";
const CONQUERED: &str = "outpostconquered";

/// What is watched.
#[derive(Debug, Clone, Default)]
pub struct Watch {
    /// Who lived when it was looked last; none: nobody has looked.
    living: Option<Vec<EntityId>>,
    /// The offers were made.
    offered: bool,
    conquered: bool,
}

/// Whether the outpost could be given to the player, and whether so few
/// live there that it is offered.
fn may_be_claimed(round: &RoundView<'_>, content: &RoundContent) -> (bool, bool) {
    let none = (false, false);
    let Some(session) = round.session.as_deref() else {
        return none;
    };
    let loc = round
        .campaign
        .level
        .start
        .and_then(|i| session.map.locations.get(i));
    let Some(loc) = loc else { return none };
    let Some(ty) = content.map.location_type(&loc.location_type) else {
        return none;
    };
    let owned = loc.outpost.as_ref().is_none_or(|o| o.player_owned);
    let prebuilt = round
        .level
        .start_outpost_record()
        .is_none_or(|o| o.modules.is_empty());
    if owned || prebuilt || !ty.claimable || !super::ownership::may_change(&content.map, loc) {
        return none;
    }
    let population = Population {
        replace_after: ty.replace_killed_characters_after,
        threshold: ty.insufficient_population_threshold,
    };
    (true, population.below_threshold(loc))
}

/// A mission to clear this outpost: whether there is one and whether it is
/// done.
fn cleared(round: &RoundView<'_>) -> (bool, bool) {
    let mut all = { round.campaign.missions.list.iter() }
        .filter(|m| m.mission.prefab.class == Some(MissionClass::AbandonedOutpost))
        .peekable();
    let any = all.peek().is_some();
    (
        any,
        all.any(|m| m.mission.state > 0 && m.mission.state != HOSTAGES_KILLED),
    )
}

/// Looks at who is left, once in a while.
pub fn watch(round: &mut RoundView<'_>, content: &RoundContent) {
    let data = &content.map.home_harbor;
    let at_outpost =
        { round.campaign.level.data.as_ref() }.is_some_and(|d| d.level_type == LevelType::Outpost);
    if data.resources.is_empty() || !at_outpost || round.level.start_outpost.is_none() {
        return;
    }
    let alive = |round: &RoundView<'_>, id: EntityId| {
        let brief = round.sim.character_brief(id);
        brief.is_some_and(|b| b.alive && !b.removed)
    };
    let own = round.campaign.team1_outpost;
    let first = round.campaign.claims.living.is_none();
    let before = round.campaign.claims.living.take().unwrap_or_else(|| {
        let theirs = round.info.npcs.iter().map(|n| n.0);
        theirs.collect()
    });
    let now: Vec<EntityId> = { before.iter().copied() }
        .filter(|&id| alive(round, id))
        .collect();
    let deaths = before.len() - now.len();
    let left = now.len();
    round.campaign.claims.living = Some(now);
    if deaths > 0 && !first {
        if own {
            dwellers::count_living(round);
        }
        mourn(round, content, deaths);
    }
    if own {
        return;
    }
    let (possible, few) = may_be_claimed(round, content);
    // Killed here and now: taken by force.
    if deaths > 0 && !first && possible && !round.campaign.claims.conquered {
        let threshold = { round.session.as_deref() }.and_then(|s| {
            let loc = s.map.locations.get(round.campaign.level.start?)?;
            let ty = content.map.location_type(&loc.location_type)?;
            let known = loc.base_population > -1 && loc.initial_population > 0;
            let left = left as f32 / loc.initial_population as f32;
            Some(known && left < ty.insufficient_population_threshold)
        });
        if threshold == Some(true) {
            round.campaign.claims.conquered = true;
            remember_conquest(round);
            offer(round, CONQUERED);
        }
    }
    let (mission, done) = cleared(round);
    if possible && few && !round.campaign.claims.offered && (done || first && !mission) {
        round.campaign.claims.offered = true;
        offer(round, CLAIMABLE);
    }
}

fn offer(round: &mut RoundView<'_>, tag: &str) {
    if let Err(e) = round.sim.trigger_event("", tag) {
        tracing::warn!("event \"{tag}\": {e}");
    }
}

fn remember_conquest(round: &mut RoundView<'_>) {
    let at = round.campaign.level.start;
    let map = round.session.as_deref_mut().map(|s| &mut s.map);
    if let Some(loc) = map.zip(at).and_then(|(m, i)| m.locations.get_mut(i)) {
        let faction = loc.faction.clone();
        if let Some(o) = &mut loc.outpost {
            o.set_conquered(true, faction.as_deref());
        }
    }
}

/// Resources that a death takes something from.
fn mourn(round: &mut RoundView<'_>, content: &RoundContent, deaths: usize) {
    let data = &content.map.home_harbor;
    let at = round.campaign.level.start;
    let Some((map, at)) = round.session.as_deref_mut().map(|s| &mut s.map).zip(at) else {
        return;
    };
    let step = map.world_step_count;
    let Some(loc) = map.locations.get_mut(at) else {
        return;
    };
    let Some(mut outpost) = loc.outpost.take() else {
        return;
    };
    for _ in 0..deaths {
        let mut place = outpost.place(&content.map, loc, at);
        let Some(stock) = &mut outpost.stock else {
            break;
        };
        for r in data.resources.iter().filter(|r| r.on_death.0 != 0.0) {
            if !stock.has(data, &r.identifier) {
                continue;
            }
            let (less, steps) = r.on_death;
            let before = stock.amount(data, &place, &r.identifier);
            if matches!(r.behavior.kind, Kind::Variable(_)) {
                stock.add_effect(
                    data,
                    &place,
                    &r.identifier,
                    (Operator::Subtract, less),
                    steps,
                );
            } else {
                stock.add(data, &mut place, &r.identifier, -less);
            }
            let entry = Entry {
                reason: Reason::Text("economylog.resourcelostduetodeath".to_owned()),
                resource: r.identifier.clone(),
                change: stock.amount(data, &place, &r.identifier) - before,
                location: None,
                related: None,
            };
            stock.log.add(step, entry);
        }
        outpost.keep_place(loc, &place);
    }
    outpost.look(&content.map, loc, at);
    loc.outpost = Some(outpost);
}
