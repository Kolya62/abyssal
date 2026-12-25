// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hiring at an outpost: the candidates of a location, the pending hires,
//! prices, validating them into the crew, firing and renaming.
//!
//! Rules: `docs/specs/round-flow.md` §16.1–§16.3; `docs/specs/campaign-map.md`
//! §9.3; `docs/specs/campaign-ui/02-crew-hiring.md` §1, §3, §5.
//!
//! The crew is the campaign's list of records; a record without a character
//! in the running round is a new hire, and spawns with the next round.
//!
//! In a multiplayer campaign (`docs/specs/net-campaign.md` §7) the list has only bots, some of them on
//! the reserve bench ([`bench`]). The server has it; a client keeps what the server says
//! ([`told`]) and asks for every change.

pub mod bench;
pub mod replace;
pub mod told;

use abyssal_core::collections::HashSet;
use std::collections::BTreeMap;
use std::sync::Arc;

use abyssal_content::jobs::{CharacterInfo, JobPrefab};
use abyssal_content::talents::stats::StatType;
use abyssal_core::random::{MtRandom, weighted_index};
use abyssal_formats::save::session as saved;
use abyssal_sim::EntityId;
use abyssal_sim::sim::components::Unsynced;

use crate::campaign::asks::{CampaignAsk, CrewAsk};
use crate::campaign::reputation;
use crate::campaign::round_state::CampaignRole;
use crate::round::crew::{create_info, info_from_record, random_variant, record_from_info};
use crate::round::{RoundContent, RoundView, npcs};
use crate::store::CrewStats;

// Matches original behaviour: crew size, candidates, name length
// (`round-flow.md` §16.1, `campaign-ui/02-crew-hiring.md` §5.7).
/// Most crew members in active service.
pub const MAX_CREW: usize = 16;
/// Candidates of a location besides those of its factions.
pub const MAX_CANDIDATES: usize = 6;
/// Longest name of a crew member.
pub const MAX_NAME: usize = 32;

/// Somebody who can be hired.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// The character; its info id names the candidate.
    pub info: CharacterInfo,
    /// The NPC set and NPC it was made from (faction candidates).
    pub npc: Option<(String, String)>,
    /// The NPC's title, shown instead of the job.
    pub title: Option<String>,
    /// The faction and the reputation it asks for.
    pub requirement: Option<(String, f32)>,
}

/// Somebody who is to be hired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pending {
    /// Their info id.
    pub id: u16,
    /// They go to the reserve bench, not into active service.
    pub bench: bool,
}

/// The candidates of one location.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Offer {
    /// The location type they were made for: another type discards them.
    location_type: String,
    /// Likewise its factions.
    factions: [Option<String>; 2],
    /// Everybody on offer, the pending ones too.
    pub available: Vec<Candidate>,
    /// The pending hires, in the order they were added.
    pub pending: Vec<Pending>,
}

impl Offer {
    /// The candidate with an info id.
    pub fn candidate(&self, id: u16) -> Option<&Candidate> {
        self.available.iter().find(|c| c.info.id == id)
    }

    /// The pending hires in order.
    pub fn pending_hires(&self) -> impl Iterator<Item = &Candidate> {
        self.pending.iter().filter_map(|p| self.candidate(p.id))
    }

    /// Whether and how a candidate is to be hired.
    pub fn pending(&self, id: u16) -> Option<Pending> {
        self.pending.iter().find(|p| p.id == id).copied()
    }

    /// How many are to be hired into active service.
    pub fn joining(&self) -> usize {
        self.pending.iter().filter(|p| !p.bench).count()
    }
}

/// The offers of the locations visited since the session began.
#[derive(Debug, Clone, Default)]
pub struct Hiring {
    offers: BTreeMap<usize, Offer>,
    /// On a client: the bots of the crew as the server says.
    told: Vec<Member>,
    /// Changes when the server says something.
    revision: u64,
}

impl Hiring {
    /// Every candidate anywhere (tests give them long names).
    pub fn everybody(&mut self) -> impl Iterator<Item = &mut Candidate> {
        self.offers.values_mut().flat_map(|o| &mut o.available)
    }

    /// Changes when a client's server says something about the crew.
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

/// A member of the crew list.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    /// Index of the record in the campaign's crew; on a client the place in what the server told.
    pub record: usize,
    /// The character in the running round (`None`: not here, or hired just
    /// now).
    pub character: Option<EntityId>,
    /// The character's info; its id names the member.
    pub info: CharacterInfo,
    /// They sit on the reserve bench.
    pub bench: bool,
}

/// How many of the pending hires have joined.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hired {
    /// Into active service.
    pub active: usize,
    /// Onto the reserve bench.
    pub bench: usize,
}

impl Hired {
    /// Everybody.
    pub fn count(self) -> usize {
        self.active + self.bench
    }
}

/// The offer of the current location.
pub fn offer<'a>(view: &'a RoundView<'_>) -> Option<&'a Offer> {
    let s = view.session.as_deref()?;
    s.services.hiring.offers.get(&s.map.current_location?)
}

fn offer_mut<'a>(view: &'a mut RoundView<'_>) -> Option<&'a mut Offer> {
    let s = view.session.as_deref_mut()?;
    s.services.hiring.offers.get_mut(&s.map.current_location?)
}

fn is_client(view: &RoundView<'_>) -> bool {
    view.campaign.role == CampaignRole::Client
}

/// Asks the server for something, on a client.
fn ask(view: &mut RoundView<'_>, what: CrewAsk) {
    if is_client(view) {
        view.campaign.asks.push(CampaignAsk::Crew(what));
    }
}

/// Makes the candidates of the current location if there are none (§9.3).
/// A client waits for those of the server.
pub fn prepare(view: &mut RoundView<'_>, content: &RoundContent) {
    if is_client(view) {
        return;
    }
    let Some(session) = view.session.as_deref_mut() else {
        return;
    };
    let Some(here) = session.map.current_location else {
        return;
    };
    let Some(location) = session.map.locations.get(here) else {
        return;
    };
    let kind = &location.location_type;
    let factions = [&location.faction, &location.secondary_faction].map(Option::clone);
    // Leaving a location forgets who was to be hired there.
    for (_, o) in session
        .services
        .hiring
        .offers
        .iter_mut()
        .filter(|(l, _)| **l != here)
    {
        o.pending.clear();
    }
    if session.services.hiring.offers.get(&here).is_some_and(|o| {
        o.location_type.eq_ignore_ascii_case(kind)
            && o.factions == factions
            && !o.available.is_empty()
    }) {
        return;
    }
    let mut offer = Offer {
        location_type: kind.clone(),
        factions,
        ..Offer::default()
    };
    let mut rng = view
        .sim
        .world()
        .get_resource::<Unsynced>()
        .map_or_else(|| session.unsynced.clone(), |u| u.0.clone());
    let in_crew: Vec<&str> = session
        .archive
        .session
        .campaign
        .iter()
        .flat_map(|c| &c.crew.characters)
        .filter(|r| !r.is_on_reserve_bench)
        .filter_map(|r| r.job.as_ref())
        .map(|j| j.identifier.as_str())
        .collect();
    let offered = content
        .map
        .location_type(kind)
        .map_or(&[][..], |t| &t.hireables);
    let job = |id: &str| content.crew.jobs.get(id).cloned();
    let hire = |job: Arc<JobPrefab>, ids: &mut _, rng: &mut MtRandom| {
        let variant = random_variant(&job, rng);
        create_info(
            &content.characters,
            &content.crew,
            "human",
            Some((job, variant)),
            "",
            ids,
            rng,
        )
    };
    let plain = |info| Candidate {
        info,
        npc: None,
        title: None,
        requirement: None,
    };
    let ids = &mut session.info_ids;
    let mut left = if offered.is_empty() {
        0
    } else {
        MAX_CANDIDATES
    };
    for h in offered {
        if h.always_if_missing
            && !in_crew.iter().any(|j| j.eq_ignore_ascii_case(&h.job))
            && let Some(j) = job(&h.job)
        {
            offer.available.push(plain(hire(j, ids, &mut rng)));
            left = left.saturating_sub(1);
        }
    }
    let weights: Vec<f32> = offered.iter().map(|h| h.commonness).collect();
    for _ in 0..left {
        let pick = weighted_index(&mut rng, &weights).and_then(|i| job(&offered[i].job));
        if let Some(j) = pick {
            offer.available.push(plain(hire(j, ids, &mut rng)));
        }
    }
    let mut issues = Vec::new();
    for faction in [&location.faction, &location.secondary_faction] {
        let Some(f) = faction.as_deref().and_then(|f| content.map.faction(f)) else {
            continue;
        };
        for h in &f.hireables {
            let Some(prefab) = content.outposts.npc_sets.find(&h.npc_set, &h.npc) else {
                issues.push(format!(
                    "faction {}: no NPC \"{}\" in the set \"{}\" to hire",
                    f.identifier, h.npc, h.npc_set
                ));
                continue;
            };
            offer.available.push(Candidate {
                info: npcs::npc_info(content, prefab, ids, &mut rng, &mut issues),
                npc: Some((prefab.npc_set.clone(), prefab.identifier.clone())),
                title: npc_title(content, prefab),
                requirement: Some((f.identifier.clone(), h.min_reputation)),
            });
        }
    }
    for i in issues {
        tracing::error!("hiring: {i}");
    }
    session.services.hiring.offers.insert(here, offer);
    if let Some(mut u) = view.sim.world_mut().get_resource_mut::<Unsynced>() {
        u.0 = rng;
    }
}

/// An NPC's title (`character-info.md` §5 step 8).
fn npc_title(
    content: &RoundContent,
    prefab: &abyssal_content::outposts::npcs::HumanPrefab,
) -> Option<String> {
    std::iter::once(&prefab.identifier)
        .chain(&prefab.store_identifiers)
        .find_map(|id| {
            let key = format!("npctitle.{id}");
            let t = &content.texts;
            t.current
                .get_pinned(&key)
                .or_else(|| t.english.get_pinned(&key))
        })
        .filter(|t| !t.trim().is_empty())
        .map(abyssal_l10n::unescape)
}

/// The crew in active service, in crew order.
pub fn crew(view: &RoundView<'_>, content: &RoundContent) -> Vec<Member> {
    let mut all = members(view, content);
    all.retain(|m| !m.bench);
    all
}

/// The crew with those on the reserve bench, in crew order.
pub fn members(view: &RoundView<'_>, content: &RoundContent) -> Vec<Member> {
    if is_client(view) {
        return told::members(view);
    }
    let Some(c) = view.session.as_deref().and_then(|s| s.campaign()) else {
        return Vec::new();
    };
    // Only records with broken data draw from this.
    let mut rng = MtRandom::from_u32(0);
    let mut ids = Default::default();
    c.crew
        .characters
        .iter()
        .enumerate()
        .map(|(record, r)| {
            let character = live(view, record);
            let here = character.and_then(|id| view.sim.character_info(id).cloned());
            let info = here.unwrap_or_else(|| {
                let mut info = info_from_record(
                    r,
                    &content.characters,
                    &content.crew,
                    &mut ids,
                    &mut rng,
                    &mut Vec::new(),
                );
                info.id = r.info_id;
                info
            });
            Member {
                record,
                character,
                info,
                bench: r.is_on_reserve_bench,
            }
        })
        .collect()
}

/// Gives a number to everybody of the crew list who is not in the round and has none yet: on the wire
/// a person is their info id.
pub fn number(view: &mut RoundView<'_>) {
    let here: HashSet<usize> = view.campaign.crew_records.iter().map(|(r, _)| *r).collect();
    let Some(session) = view.session.as_deref_mut() else {
        return;
    };
    let ids = &mut session.info_ids;
    let Some(campaign) = session.archive.session.campaign.as_mut() else {
        return;
    };
    for (i, r) in campaign.crew.characters.iter_mut().enumerate() {
        if r.info_id == 0 && !here.contains(&i) {
            r.info_id = ids.new_info();
        }
    }
}

/// The record of the crew member with an info id.
/// The place in the crew list of whoever has this info id.
pub(crate) fn record_of(view: &RoundView<'_>, id: u16) -> Option<usize> {
    let c = view.session.as_deref()?.campaign()?;
    (0..c.crew.characters.len()).find(|&i| match live(view, i) {
        Some(e) => view.sim.character_info(e).is_some_and(|info| info.id == id),
        None => id != 0 && c.crew.characters[i].info_id == id,
    })
}

/// The character of a member of the crew list, if they are in the round.
pub(crate) fn live(view: &RoundView<'_>, record: usize) -> Option<EntityId> {
    view.campaign
        .crew_records
        .iter()
        .find(|(r, _)| *r == record)
        .map(|(_, id)| *id)
}

/// Crew members in active service, new hires and the dead of this round too.
/// Matches original behaviour: a client counts the players as well.
pub fn crew_size(view: &RoundView<'_>) -> usize {
    if is_client(view) {
        let bots = told::list(view).iter().filter(|m| !m.bench);
        return bots.count() + view.campaign.player_characters.len();
    }
    view.session
        .as_deref()
        .and_then(|s| s.campaign())
        .map_or(0, |c| {
            c.crew
                .characters
                .iter()
                .filter(|r| !r.is_on_reserve_bench)
                .count()
        })
}

/// What a candidate costs: the salary with the crew's talents for the job.
pub fn price(view: &RoundView<'_>, info: &CharacterInfo) -> i32 {
    let job = info.job.as_ref().map_or("", |j| j.identifier());
    let crew = CrewStats::of(view.sim);
    let talents = crew.sum_saved_with_all(StatType::HireCostMultiplier, job);
    price_with(info.salary, talents)
}

fn price_with(salary: i32, talents: f32) -> i32 {
    (salary as f32 * (1.0 + talents.max(-1.0))) as i32
}

/// The faction trusts the player enough.
pub fn enough_reputation(
    view: &RoundView<'_>,
    content: &RoundContent,
    candidate: &Candidate,
) -> bool {
    let Some((faction, least)) = &candidate.requirement else {
        return true;
    };
    let value = view
        .session
        .as_deref()
        .and_then(|s| s.campaign())
        .zip(content.map.faction(faction))
        .map_or(0.0, |(c, f)| reputation::value(c, f));
    trusted(value, *least)
}

fn trusted(value: f32, least: f32) -> bool {
    value.round_ties_even() >= least
}

/// No room for another pending hire in active service.
pub fn full(view: &RoundView<'_>) -> bool {
    offer(view).map_or(0, Offer::joining) + crew_size(view) >= MAX_CREW
}

/// Marks a candidate for hiring, into active service or onto the reserve bench; false when there is
/// no room.
pub fn add_pending(view: &mut RoundView<'_>, id: u16, bench: bool) -> bool {
    if !bench && full(view) {
        return false;
    }
    let Some(o) = offer_mut(view) else {
        return false;
    };
    if o.candidate(id).is_none() {
        return false;
    }
    if o.pending(id).is_none() {
        o.pending.push(Pending { id, bench });
    }
    tell_pending(view);
    true
}

/// Puts a pending hire back; a name given meanwhile is forgotten.
pub fn remove_pending(view: &mut RoundView<'_>, id: u16) {
    let Some(o) = offer_mut(view) else { return };
    o.pending.retain(|p| p.id != id);
    reset_names(o);
    tell_pending(view);
}

/// Puts every pending hire back.
pub fn clear_pending(view: &mut RoundView<'_>) {
    let Some(o) = offer_mut(view) else { return };
    o.pending.clear();
    reset_names(o);
    tell_pending(view);
}

/// Replaces the list of pending hires as a client wishes: whoever is not on offer is left out, and so
/// is whoever finds no room.
pub fn set_pending(view: &mut RoundView<'_>, wanted: &[Pending]) {
    let mut room = MAX_CREW.saturating_sub(crew_size(view));
    let Some(o) = offer_mut(view) else { return };
    o.pending.clear();
    for p in wanted {
        let known = o.candidate(p.id).is_some() && o.pending(p.id).is_none();
        if known && (p.bench || room > 0) {
            room -= usize::from(!p.bench);
            o.pending.push(*p);
        }
    }
    reset_names(o);
}

/// Whoever is not to be hired has their first name again.
fn reset_names(o: &mut Offer) {
    let Offer {
        available, pending, ..
    } = o;
    for c in available {
        if !pending.iter().any(|p| p.id == c.info.id) {
            c.info.name.clone_from(&c.info.original_name);
        }
    }
}

fn tell_pending(view: &mut RoundView<'_>) {
    let list = offer(view).map(|o| o.pending.clone()).unwrap_or_default();
    ask(view, CrewAsk::Pending(list));
}

/// The price of all pending hires together.
pub fn total(view: &RoundView<'_>) -> i32 {
    offer(view)
        .into_iter()
        .flat_map(Offer::pending_hires)
        .map(|c| price(view, &c.info))
        .fold(0, i32::saturating_add)
}

/// Hires the pending candidates in order, paying for each. Alone it stops at the first who cannot be
/// hired, and with at least one new member the pending list is empty afterwards. A server goes on with
/// the next and keeps who is left. A client believes that everybody joins, and asks for it.
pub fn validate(view: &mut RoundView<'_>, content: &RoundContent) -> Hired {
    // Somebody hired just now is not hired again.
    let new: HashSet<i32> = members(view, content)
        .iter()
        .filter(|m| m.character.is_none())
        .map(|m| m.info.original_identity_hash())
        .collect();
    let role = view.campaign.role;
    let wanted: Vec<(Candidate, bool)> = offer(view)
        .into_iter()
        .flat_map(|o| {
            o.pending
                .iter()
                .filter_map(move |p| Some((o.candidate(p.id)?, p.bench)))
        })
        .filter(|(c, _)| !new.contains(&c.info.original_identity_hash()))
        .map(|(c, bench)| (c.clone(), bench))
        .collect();
    let prices = wanted.iter().map(|(c, _)| price(view, &c.info));
    let all = prices.fold(0, i32::saturating_add);
    if role != CampaignRole::Server && super::balance(view) < all {
        return Hired::default();
    }
    let mut hired = Hired::default();
    let mut left = Vec::new();
    for (c, bench) in wanted {
        let cost = price(view, &c.info);
        let trusted = enough_reputation(view, content, &c);
        let room = bench || role == CampaignRole::Client || crew_size(view) < MAX_CREW;
        let paid =
            trusted && room && (role == CampaignRole::Client || super::pay(view, content, cost));
        if !paid {
            if role == CampaignRole::Alone {
                break;
            }
            left.push(Pending {
                id: c.info.id,
                bench,
            });
            continue;
        }
        if let Some(o) = offer_mut(view) {
            o.available.retain(|a| a.info.id != c.info.id);
        }
        if bench {
            hired.bench += 1;
        } else {
            hired.active += 1;
        }
        if role == CampaignRole::Client {
            continue;
        }
        if let Some(campaign) = view.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
            let mut r = record(content, &c);
            r.is_on_reserve_bench = bench;
            campaign.crew.characters.push(r);
        }
        tracing::info!("hired {} for {cost}", c.info.name);
    }
    if hired.count() == 0 {
        return hired;
    }
    if let Some(o) = offer_mut(view) {
        o.pending.clone_from(&left);
        reset_names(o);
    }
    ask(view, CrewAsk::Hire { left });
    hired
}

/// The crew record of a new hire.
fn record(content: &RoundContent, c: &Candidate) -> saved::CharacterInfo {
    let job_name = |id: &str| {
        content
            .texts
            .current
            .get_pinned(&format!("JobName.{id}"))
            .map_or_else(|| id.to_owned(), abyssal_l10n::unescape)
    };
    // New members come last in the crew list.
    let mut r = record_from_info(&c.info, i32::MAX, &job_name);
    r.info_id = c.info.id;
    if let Some((set, npc)) = &c.npc {
        r.npc_set_id = Some(set.clone());
        r.npc_id = Some(npc.clone());
    }
    r.faction = c.requirement.clone();
    r
}

/// Whether somebody in active service can be fired: somebody must stay.
/// Those on the reserve bench always can.
pub fn can_fire(view: &RoundView<'_>) -> bool {
    crew_size(view) > 1
}

/// Fires the crew member with an info id: the record leaves the campaign, the character stays where it
/// is for the rest of the round. A server leaves it to the clients that somebody stays.
pub fn fire(view: &mut RoundView<'_>, id: u16) -> bool {
    if is_client(view) {
        let bench = { told::list(view).iter() }
            .find(|m| m.info.id == id)
            .map(|m| m.bench);
        if !bench.is_some_and(|b| b || can_fire(view)) {
            return false;
        }
        told::forget(view, id);
        ask(view, CrewAsk::Fire(id));
        return true;
    }
    let Some(record) = record_of(view, id) else {
        return false;
    };
    let free = view.campaign.role == CampaignRole::Server || can_fire(view);
    let Some(c) = view.session.as_deref_mut().and_then(|s| s.campaign_mut()) else {
        return false;
    };
    if !free && !c.crew.characters[record].is_on_reserve_bench {
        return false;
    }
    let gone = c.crew.characters.remove(record);
    tracing::info!("fired {}", gone.name);
    let character = live(view, record);
    let rows = &mut view.campaign.crew_records;
    rows.retain(|(r, _)| *r != record);
    for (r, _) in rows.iter_mut().filter(|(r, _)| *r > record) {
        *r -= 1;
    }
    if let Some(id) = character {
        view.sim.forget_crew_info(id);
    }
    true
}

/// A typed name as it is kept (`campaign-setup.md` §6.3).
pub fn clean_name(text: &str) -> String {
    text.trim()
        .replace("\r\n", " ")
        .replace(['\n', '\r'], " ")
        .chars()
        .take(MAX_NAME)
        .map(|c| if c < ' ' { '?' } else { c })
        .collect()
}

/// Who gets another name, by info id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    /// A crew member.
    Crew(u16),
    /// A pending hire.
    Pending(u16),
}

/// Renames somebody; false for an empty or unchanged name. A client asks, and the name changes when
/// the server says so.
pub fn rename(view: &mut RoundView<'_>, who: Named, name: &str) -> bool {
    let name = clean_name(name);
    if name.is_empty() {
        return false;
    }
    if is_client(view) {
        let (info, in_crew) = match who {
            Named::Crew(id) => (id, true),
            Named::Pending(id) => (id, false),
        };
        ask(
            view,
            CrewAsk::Rename {
                info,
                name,
                in_crew,
            },
        );
        return true;
    }
    match who {
        Named::Pending(id) => {
            // On a server the list with somebody just added may still be on its way.
            let server = view.campaign.role == CampaignRole::Server;
            let candidate = offer_mut(view)
                .filter(|o| server || o.pending(id).is_some())
                .and_then(|o| o.available.iter_mut().find(|c| c.info.id == id));
            match candidate {
                Some(c) if c.info.name != name => c.info.name = name,
                _ => return false,
            }
        }
        Named::Crew(id) => {
            let Some(record) = record_of(view, id) else {
                return false;
            };
            let Some(r) = view
                .session
                .as_deref_mut()
                .and_then(|s| s.campaign_mut())
                .and_then(|c| c.crew.characters.get_mut(record))
                .filter(|r| r.name != name)
            else {
                return false;
            };
            r.name.clone_from(&name);
            if let Some(id) = live(view, record) {
                view.sim.rename_character(id, &name);
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_follow_the_talents() {
        assert_eq!(price_with(2025, 0.0), 2025);
        assert_eq!(price_with(2025, -0.1), 1822);
        assert_eq!(price_with(2025, -1.5), 0, "never less than nothing");
    }

    #[test]
    fn reputation_is_rounded_before_it_is_compared() {
        assert!(trusted(19.5, 20.0));
        assert!(!trusted(19.4, 20.0));
        assert!(trusted(-3.0, -5.0));
    }

    #[test]
    fn names_are_cleaned_and_cut() {
        assert_eq!(clean_name("  Ann\r\nLee\n "), "Ann Lee");
        assert_eq!(clean_name("a\tb"), "a?b");
        assert_eq!(clean_name(&"ж".repeat(40)).chars().count(), MAX_NAME);
        assert_eq!(clean_name(" \n"), "");
    }
}
