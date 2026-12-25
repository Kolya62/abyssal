// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A player whose character is dead for good goes on as one of the crew's bots.
//!
//! Rules: `docs/specs/net-campaign.md` §7.4, §14.2.
//!
//! The bot stays in the crew list until the next save, as the original's clients expect it. It is told
//! apart from the others there by its info id, which is also in the player's record
//! ([`leave_crew_list`]).

use abyssal_content::jobs::Team;
use abyssal_formats::save::session::{self as saved, CharacterInfo, PlayerRecord};
use abyssal_sim::EntityId;
use abyssal_sim::sim::components::Unsynced;
use abyssal_sim::sim::info::{Arrival, SpawnPoint};
use abyssal_sim::sim::purse::Purse;

use super::death::Entrance;
use super::players::{self, Who};
use crate::round::crew::{self, Berth, SavedFrom};
use crate::round::{BuiltRound, RoundContent, outpost_crew_points};
use crate::services::hiring;

/// Somebody a player may want to go on as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stand {
    /// They can be hired here.
    Candidate,
    /// They belong to the crew and are not in the round: just hired, or on the bench.
    Away {
        /// They are on the reserve bench.
        bench: bool,
    },
    /// They are in the round.
    Here(EntityId),
}

/// Who has this info id, if one can go on as them at all.
pub fn find(round: &mut BuiltRound, id: u16) -> Option<Stand> {
    let mut view = round.view();
    if hiring::offer(&view).is_some_and(|o| o.candidate(id).is_some()) {
        return Some(Stand::Candidate);
    }
    hiring::number(&mut view);
    let record = hiring::record_of(&view, id)?;
    if let Some(character) = hiring::live(&view, record) {
        let free = view.sim.character_alive(character) && !view.sim.players().contains(&character);
        return free.then_some(Stand::Here(character));
    }
    let member = view
        .session
        .as_deref()?
        .campaign()?
        .crew
        .characters
        .get(record)?;
    let taken = { view.session.as_deref()?.players.iter() }
        .flat_map(|p| &p.records)
        .any(|r| is_of(r, id));
    let bench = member.is_on_reserve_bench;
    (!taken).then_some(Stand::Away { bench })
}

/// Whether this player goes on as the bot with this info id.
fn is_of(record: &PlayerRecord, id: u16) -> bool {
    id != 0 && record.character.as_ref().is_some_and(|c| c.info_id == id)
}

/// Where the crew's people appear in the outpost, if the round is at one.
fn outpost_points(round: &BuiltRound) -> Vec<SpawnPoint> {
    { round.level.start_outpost_record() }
        .map(|outpost| outpost_crew_points(&round.sim, &round.records, outpost))
        .unwrap_or_default()
}

/// Somebody of the crew list who is not in the round appears: from the bench in the submarine, else in
/// the outpost, or the other way if there is no place. They are in active service then.
pub fn appear(content: &RoundContent, round: &mut BuiltRound, id: u16) -> Option<Arrival> {
    let index = hiring::record_of(&round.view(), id)?;
    let main = round.info.main_sub;
    let outpost = outpost_points(round);
    let session = round.session.as_mut()?;
    let from = SavedFrom {
        prefabs: &content.prefabs,
        version: session.saved_version(),
    };
    let record = session.campaign()?.crew.characters.get(index)?.clone();
    let sim = &mut round.sim;
    let mut issues = Vec::new();
    let mut unsynced = sim.world().get_resource::<Unsynced>()?.0.clone();
    let mut info = crew::info_from_record(
        &record,
        &content.characters,
        &content.crew,
        &mut session.info_ids,
        &mut unsynced,
        &mut issues,
    );
    for issue in issues {
        tracing::warn!("{}: {issue}", record.name);
    }
    // The clients know them by it.
    info.id = id;
    info.team = Team::Team1;
    let job = info.job.as_ref().map(|j| j.identifier().to_owned());
    let aboard = sim.crew_point(main, job);
    let ashore = outpost.first();
    let point = if record.is_on_reserve_bench {
        aboard.as_ref().or(ashore)
    } else {
        ashore.or(aboard.as_ref())
    }?;
    let at = sim.spawn_point_position(point);
    let character = match sim.spawn_with_info(&content.characters, info, at) {
        Ok(character) => character,
        Err(e) => {
            tracing::warn!("{} cannot appear: {e}", record.name);
            return None;
        }
    };
    let berth = Berth {
        home: aboard.as_ref(),
        sub: point.sub,
        at,
    };
    let sources = &mut round.campaign.item_sources;
    crew::equip_member(content, sim, character, &record, &berth, from, sources);
    sim.give_id_card_tags(character, point);
    sim.load_talents(character);
    sim.add_to_crew(character);
    sim.set_crew_list_index(character, record.crew_list_index);
    if let Some(member) = member_mut(round, index) {
        member.is_on_reserve_bench = false;
    }
    round.campaign.crew_records.push((index, character));
    round.info.crew.push(character);
    Some(Arrival {
        id: character,
        home: aboard,
    })
}

fn member_mut(round: &mut BuiltRound, index: usize) -> Option<&mut CharacterInfo> {
    let campaign = round.session.as_mut()?.campaign_mut()?;
    campaign.crew.characters.get_mut(index)
}

/// What new characters get.
fn usual_salary(round: &BuiltRound) -> i32 {
    let campaign = round.session.as_ref().and_then(|s| s.campaign());
    campaign.map_or(0, |c| c.wallet.reward_distribution)
}

/// The salary of the player's dead character, or what new characters get.
fn salary_of(round: &BuiltRound, who: &Who) -> i32 {
    let mut seats = round.campaign.seats.iter().filter(|s| s.who == *who);
    let fallen = seats.next().and_then(|s| s.fallen.as_ref());
    fallen.map_or_else(|| usual_salary(round), |f| f.salary)
}

/// The record of a player who goes on as this member of the crew. The old one is given up.
fn new_record(
    round: &mut BuiltRound,
    who: &Who,
    (index, id): (usize, u16),
    salary: i32,
) -> Option<PlayerRecord> {
    let member = member_mut(round, index)?;
    member.info_id = id;
    member.is_on_reserve_bench = false;
    let person = CharacterInfo {
        // They may choose a name of their own, once.
        renaming_enabled: true,
        last_reward_distribution: salary,
        inventory: None,
        health: None,
        orders: None,
        ..member.clone()
    };
    players::discard(round.session.as_mut()?, who);
    Some(PlayerRecord {
        name: who.name.clone(),
        address: who.address.clone(),
        account: who.account.clone(),
        character: Some(person),
        wallet: Some(saved::Wallet {
            reward_distribution: salary,
            ..saved::Wallet::default()
        }),
        ..PlayerRecord::default()
    })
}

/// The player goes on as a bot that is in the round. `hired`: it has appeared for them just now, and
/// so has the salary they had. Returns whether they could.
pub fn go_on_as(
    content: &RoundContent,
    round: &mut BuiltRound,
    who: &Who,
    character: EntityId,
    hired: bool,
) -> bool {
    let Some(id) = round.sim.character_info(character).map(|i| i.id) else {
        return false;
    };
    let salary = if hired {
        salary_of(round, who)
    } else {
        usual_salary(round)
    };
    let index = hiring::record_of(&round.view(), id);
    let Some(mut record) = index.and_then(|i| new_record(round, who, (i, id), salary)) else {
        return false;
    };
    let purse = Purse {
        salary,
        ..round.sim.purse(character)
    };
    round.sim.set_purse(character, purse);
    players::write_as_is(content, round, &mut record, character);
    players::keep_purse(&mut record, purse);
    players::put_record(round, who, record);
    players::take_seat(round, who, character);
    true
}

/// The player goes on as somebody of the bench who comes with the next shuttle. Returns whether they
/// could.
pub fn wait_for_shuttle(round: &mut BuiltRound, who: &Who, id: u16) -> bool {
    let index = hiring::record_of(&round.view(), id);
    let salary = salary_of(round, who);
    let Some(mut record) = index.and_then(|i| new_record(round, who, (i, id), salary)) else {
        return false;
    };
    record.waiting_for_shuttle = true;
    players::put_record(round, who, record);
    // The old body is nobody's any more.
    round.campaign.seats.retain(|s| s.who != *who);
    debug_assert_eq!(super::death::entrance(round, who), Entrance::Chosen);
    true
}

/// The members of the crew list who are players' characters by now: they are saved with those, not
/// twice.
pub(super) fn leave_crew_list(session: &saved::Session, players: &[PlayerRecord]) -> Vec<usize> {
    let Some(campaign) = &session.campaign else {
        return Vec::new();
    };
    let members = campaign.crew.characters.iter().enumerate();
    members
        .filter(|(_, m)| players.iter().any(|r| is_of(r, m.info_id)))
        .map(|(i, _)| i)
        .collect()
}
