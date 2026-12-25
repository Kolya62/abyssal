// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The players' characters of a multiplayer campaign: given to them when a
//! round starts, written back when it ends. They are not in the crew list;
//! each has a record in the file beside the save.
//!
//! Rules: `docs/specs/net-campaign.md` §14.

use abyssal_content::jobs::CharacterInfo;
use abyssal_formats::save::session::{self as saved, PlayerRecord};
use abyssal_sim::sim::info::crew::Arrival;
use abyssal_sim::sim::net::death::Fate;
use abyssal_sim::sim::purse::Purse;
use abyssal_sim::{EntityId, Simulation};

use super::capture::{self, ItemIndex, Records};
use super::death::{self, Fallen, Losses};
use super::money;
use super::orders::{OrderReader, OrderWriter};
use crate::round::crew::{self, SavedFrom};
use crate::round::{BuiltRound, RoundContent};
use crate::session::GameSession;

/// A player as the records know them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Who {
    /// Their name.
    pub name: String,
    /// Their account; empty if unknown.
    pub account: String,
    /// Where they come from.
    pub address: String,
}

/// A player's character in a round.
#[derive(Debug, Clone, PartialEq)]
pub struct Seat {
    /// Whose it is.
    pub who: Who,
    /// The character.
    pub character: EntityId,
    /// The number of its info: the id of somebody who is gone can belong to
    /// another by now.
    pub number: u16,
    /// The player is still on the server.
    pub present: bool,
    /// What is known of its death ([`death::watch`]).
    pub fallen: Option<Fallen>,
}

impl Seat {
    /// How the character is.
    #[must_use]
    pub fn fate(&self, sim: &Simulation) -> Fate {
        let info = sim.character_info(self.character);
        if info.is_some_and(|i| i.id == self.number) {
            sim.fate(self.character)
        } else {
            Fate::Gone
        }
    }
}

/// The record of a player.
#[must_use]
pub fn record<'a>(session: &'a GameSession, who: &Who) -> Option<&'a PlayerRecord> {
    session.players.as_ref()?.of(&who.account, &who.address)
}

/// The same, to change it.
pub(super) fn record_mut<'a>(
    session: &'a mut GameSession,
    who: &Who,
) -> Option<&'a mut PlayerRecord> {
    let mut records = session.players.as_mut()?.records.iter_mut();
    records.find(|r| r.belongs_to(&who.account, &who.address))
}

/// The character a player has in the campaign, to appear in a round. `None`:
/// they have to create one, or theirs is dead for good.
pub fn character_of(
    content: &RoundContent,
    session: &mut GameSession,
    who: &Who,
) -> Option<CharacterInfo> {
    if is_gone(session, who) {
        return None;
    }
    known_character(content, session, who)
}

/// The same, also if it is dead for good.
pub fn known_character(
    content: &RoundContent,
    session: &mut GameSession,
    who: &Who,
) -> Option<CharacterInfo> {
    let record = session.players.as_ref()?.of(&who.account, &who.address)?;
    let person = record.character.as_ref()?;
    let mut issues = Vec::new();
    let mut info = crew::info_from_record(
        person,
        &content.characters,
        &content.crew,
        &mut session.info_ids,
        &mut session.unsynced,
        &mut issues,
    );
    for issue in issues {
        tracing::warn!("the character of {}: {issue}", who.name);
    }
    // Whoever lost everything begins with the things of the job again.
    info.start_items_given = record.inventory.is_some();
    // Everybody knows them by the number they got first.
    if person.info_id == 0 {
        if let Some(person) = record_mut(session, who).and_then(|r| r.character.as_mut()) {
            person.info_id = info.id;
        }
    } else {
        info.id = person.info_id;
    }
    Some(info)
}

/// Whether the character of this player is dead for good.
#[must_use]
pub fn is_gone(session: &GameSession, who: &Who) -> bool {
    { record(session, who).and_then(|r| r.character.as_ref()) }.is_some_and(|c| c.permanently_dead)
}

/// A player gives their own character another name, which they may do once after they have gone on as
/// a bot (`net-campaign.md` §7.4). Returns whether they could.
pub fn rename(round: &mut BuiltRound, who: &Who, name: &str) -> bool {
    let seat = { round.campaign.seats.iter() }.find(|s| s.who == *who);
    let character = seat.map(|s| s.character);
    let session = round.session.as_mut();
    let record = session.and_then(|s| record_mut(s, who));
    let person = record.and_then(|r| r.character.as_mut());
    let Some(person) = person.filter(|c| c.renaming_enabled && !name.is_empty()) else {
        return false;
    };
    name.clone_into(&mut person.name);
    person.renaming_enabled = false;
    if let Some(id) = character {
        round.sim.rename_character(id, name);
    }
    true
}

/// The player gives up their character. Returns whether there was one.
pub fn discard(session: &mut GameSession, who: &Who) -> bool {
    let Some(players) = &mut session.players else {
        return false;
    };
    let mut money = 0;
    let before = players.records.len();
    players.records.retain(|r| {
        let theirs = r.belongs_to(&who.account, &who.address);
        if theirs {
            money += r.wallet.as_ref().map_or(0, |w| w.balance);
        }
        !theirs
    });
    let found = players.records.len() < before;
    if let Some(c) = session.campaign_mut().filter(|_| money > 0) {
        c.wallet.balance = c.wallet.balance.saturating_add(money).min(saved::MAX_MONEY);
    }
    found
}

/// A player's character has appeared: it gets back what its record says it
/// had, or a record if it is new. `ids` tells what became of the ids of the
/// save.
pub fn arrive(
    content: &RoundContent,
    round: &mut BuiltRound,
    who: &Who,
    arrival: &Arrival,
    ids: Option<&OrderReader>,
) {
    let known = round.session.as_mut().and_then(|s| record_mut(s, who));
    let known = known.map(|record| {
        // Now they are here.
        record.waiting_for_shuttle = false;
        record.clone()
    });
    match known {
        Some(record) => give_back(content, round, &record, arrival, ids),
        None => enroll(content, round, who, arrival.id),
    }
    death::inherit(round, who, arrival.id);
    let record = round.session.as_ref().and_then(|s| record(s, who));
    let mut purse = money::of_wallet(record.and_then(|r| r.wallet.as_ref()));
    // The salary outlives the wallet.
    let person = record.and_then(|r| r.character.as_ref());
    if let Some(last) = person.map(|p| p.last_reward_distribution)
        && last >= 0
    {
        purse.salary = last;
    }
    round.sim.set_purse(arrival.id, purse);
    take_seat(round, who, arrival.id);
}

/// This is the character of the player in this round.
pub(super) fn take_seat(round: &mut BuiltRound, who: &Who, character: EntityId) {
    let number = round.sim.character_info(character).map_or(0, |i| i.id);
    round.campaign.seats.retain(|s| s.who != *who);
    round.campaign.seats.push(Seat {
        who: who.clone(),
        character,
        number,
        present: true,
        fallen: None,
    });
}

fn give_back(
    content: &RoundContent,
    round: &mut BuiltRound,
    record: &PlayerRecord,
    arrival: &Arrival,
    ids: Option<&OrderReader>,
) {
    let (id, name) = (arrival.id, &record.name);
    let sim = &mut round.sim;
    if let Some(h) = &record.health {
        let severed = crew::severed_joints(h);
        for e in sim.load_saved_health(id, &crew::saved_afflictions(h), &severed) {
            tracing::error!("the character of {name}: {e}");
        }
    }
    if let (Some(inventory), Some(session)) = (&record.inventory, &round.session) {
        let from = SavedFrom {
            prefabs: &content.prefabs,
            version: session.saved_version(),
        };
        let brief = sim.character_brief(id);
        let (sub, at) = brief.map_or((None, [0.0; 2]), |b| (b.sub, b.position));
        let sources = &mut round.campaign.item_sources;
        for e in crew::restore_inventory(sim, id, inventory, from, sub, at, sources) {
            tracing::warn!("the character of {name}: {e}");
        }
        if let Some(home) = &arrival.home {
            sim.give_id_card_tags(id, home);
        }
    }
    if let (Some(orders), Some(ids)) = (&record.orders, ids) {
        // Whoever gave them may have a new character by now.
        let givers: Vec<(i32, EntityId)> = { sim.session_crew().into_iter() }
            .filter_map(|c| Some((sim.character_info(c)?.identity_hash(), c)))
            .collect();
        let giver = |hash| givers.iter().find(|(h, _)| *h == hash).map(|(_, c)| *c);
        let list = ids.orders(sim, orders, &giver);
        sim.restore_orders(id, list);
    }
    sim.load_talents(id);
}

/// A new character gets a record at once: the campaign may be saved before
/// the round ends.
fn enroll(content: &RoundContent, round: &mut BuiltRound, who: &Who, character: EntityId) {
    round.sim.load_talents(character);
    let salary = { round.session.as_ref().and_then(GameSession::campaign) }
        .map_or(0, |c| c.wallet.reward_distribution);
    let mut record = PlayerRecord {
        name: who.name.clone(),
        address: who.address.clone(),
        account: who.account.clone(),
        wallet: Some(saved::Wallet {
            reward_distribution: salary,
            ..saved::Wallet::default()
        }),
        ..PlayerRecord::default()
    };
    write_as_is(content, round, &mut record, character);
    put_record(round, who, record);
}

/// What somebody has in their wallet, and their salary, go into their record.
pub(super) fn keep_purse(record: &mut PlayerRecord, purse: Purse) {
    record.wallet = Some(money::to_wallet(purse, record.wallet.take()));
    keep_salary(record, purse.salary);
}

/// The salary somebody has is that of their next character too, even without a wallet.
pub(super) fn keep_salary(record: &mut PlayerRecord, salary: i32) {
    if let Some(person) = &mut record.character {
        person.last_reward_distribution = salary;
    }
}

/// This is the player's record from now on.
pub(super) fn put_record(round: &mut BuiltRound, who: &Who, record: PlayerRecord) {
    let session = round.session.as_mut();
    if let Some(players) = session.and_then(|s| s.players.as_mut()) {
        let records = &mut players.records;
        records.retain(|r| !r.belongs_to(&who.account, &who.address));
        players.set(record);
    }
}

/// Writes a character into a record at a moment at which nothing else is saved.
pub(super) fn write_as_is(
    content: &RoundContent,
    round: &BuiltRound,
    record: &mut PlayerRecord,
    character: EntityId,
) {
    with_writer(content, round, &mut |records, orders| {
        write_back(content, record, &round.sim, character, records, orders);
    });
}

/// The bots a campaign gets once join the crew list, with what they carry.
pub fn enlist(content: &RoundContent, round: &mut BuiltRound, bots: &[EntityId]) {
    let mut records = Vec::new();
    for &id in bots {
        let Some(info) = round.sim.character_info(id) else {
            continue;
        };
        let index = round.sim.member_state(id).map_or(-1, |m| m.list_index);
        let mut record = crew::record_from_info(info, index, &capture::job_name(content));
        with_writer(content, round, &mut |written, orders| {
            capture::update_crew_record(
                &mut record,
                &round.sim,
                id,
                false,
                written,
                orders,
                &capture::job_name(content),
            );
        });
        records.push((record, id));
    }
    let session = round.session.as_mut();
    let Some(campaign) = session.and_then(GameSession::campaign_mut) else {
        return;
    };
    campaign.crew.has_bots = true;
    for (record, id) in records {
        let index = campaign.crew.characters.len();
        campaign.crew.characters.push(record);
        round.campaign.crew_records.push((index, id));
        round.info.crew.push(id);
    }
}

/// Lends what writing a character's record takes, for a moment at which the
/// submarine is not written.
fn with_writer(
    content: &RoundContent,
    round: &BuiltRound,
    write: &mut dyn FnMut(&Records<'_>, &OrderWriter<'_>),
) {
    let items = ItemIndex::new(round.sim.item_saves());
    let live = super::live::Live::new(&round.sim, &content.prefabs);
    let origins = super::round_end::origin_marks(round);
    let records = Records {
        items: &items,
        sources: &round.campaign.item_sources,
        live: &live,
        origins: &origins,
    };
    let ids = Default::default();
    let main = round.info.main_sub;
    let orders = OrderWriter::new(&round.sim, &round.records.submarines, main, &ids, false);
    write(&records, &orders);
}

/// Writes the characters of the round's players into their records
/// (§14.2). `seats` are taken: whoever does not play the next round keeps the
/// record of this one.
pub(super) fn write_all(
    content: &RoundContent,
    sim: &Simulation,
    seats: Vec<Seat>,
    losses: Losses,
    players: &mut saved::CharacterData,
    records: &Records<'_>,
    orders: &OrderWriter<'_>,
) {
    for seat in seats {
        let who = &seat.who;
        let theirs = |r: &&mut PlayerRecord| r.belongs_to(&who.account, &who.address);
        let Some(record) = players.records.iter_mut().find(theirs) else {
            // Given up during the round.
            continue;
        };
        let fate = seat.fate(sim);
        let purse = sim.purse(seat.character);
        let abandoned = seat.fallen.as_ref().is_some_and(|f| f.disconnected);
        match fate {
            Fate::Alive => {
                write_back(content, record, sim, seat.character, records, orders);
                keep_purse(record, purse);
            }
            // The body has disappeared: they are as they were when it died.
            Fate::Gone if abandoned => {
                if let Some(left) = seat.fallen.and_then(Fallen::left_behind) {
                    *record = left;
                }
            }
            // They will find everything as they left it.
            Fate::Abandoned if seat.present => {}
            Fate::Abandoned => {
                let health = record.health.take();
                write_back(content, record, sim, seat.character, records, orders);
                keep_purse(record, purse);
                record.health = health;
            }
            Fate::Dead | Fate::Gone => {
                // Usually the record knows who they were since they have died.
                if fate == Fate::Dead && seat.fallen.is_none() {
                    write_back(content, record, sim, seat.character, records, orders);
                    keep_salary(record, purse.salary);
                }
                record.reset();
                let exposed = seat.fallen.map_or(1.0, |f| f.exposed[0]);
                if let Some(person) = &mut record.character {
                    death::after_death(person, &content.crew, losses.skills * exposed);
                }
            }
        }
    }
}

/// Writes a character into its player's record.
fn write_back(
    content: &RoundContent,
    record: &mut PlayerRecord,
    sim: &Simulation,
    character: EntityId,
    records: &Records<'_>,
    orders: &OrderWriter<'_>,
) {
    let names = capture::job_name(content);
    let mut person = match (record.character.take(), sim.character_info(character)) {
        (Some(person), _) => person,
        (None, Some(info)) => crew::record_from_info(info, -1, &names),
        (None, None) => return,
    };
    // A player's record has these beside the person, the crew list's within.
    person.inventory = record.inventory.take();
    person.health = record.health.take();
    person.orders = record.orders.take();
    capture::update_crew_record(&mut person, sim, character, false, records, orders, &names);
    person.crew_list_index = -1;
    if let Some(info) = sim.character_info(character) {
        person.info_id = info.id;
    }
    // Whether there are belongings to give back tells that for a player.
    person.start_items_given = false;
    record.inventory = person.inventory.take();
    record.health = person.health.take();
    record.orders = person.orders.take();
    record.character = Some(person);
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_formats::save::session::CharacterData;

    fn who(name: &str) -> Who {
        Who {
            name: name.to_owned(),
            account: format!("{}{name}", saved::UNAUTHENTICATED),
            address: "127.0.0.1".to_owned(),
        }
    }

    #[test]
    fn players_on_one_machine_are_told_apart_by_their_accounts() {
        let mut data = CharacterData::default();
        for name in ["Ann", "Bo"] {
            let who = who(name);
            data.set(PlayerRecord {
                name: who.name,
                account: who.account,
                address: who.address,
                ..PlayerRecord::default()
            });
        }
        assert_eq!(data.records.len(), 2);
        let bo = who("Bo");
        let found = data.of(&bo.account, &bo.address).map(|r| r.name.as_str());
        assert_eq!(found, Some("Bo"));
    }
}
