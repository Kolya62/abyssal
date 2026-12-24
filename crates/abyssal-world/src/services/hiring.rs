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

use abyssal_core::collections::HashSet;
use std::collections::BTreeMap;
use std::sync::Arc;

use abyssal_content::jobs::{CharacterInfo, JobPrefab};
use abyssal_content::talents::stats::StatType;
use abyssal_core::random::{MtRandom, weighted_index};
use abyssal_formats::save::session as saved;
use abyssal_sim::EntityId;
use abyssal_sim::sim::components::Unsynced;

use crate::campaign::reputation;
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

/// The candidates of one location.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Offer {
    /// The location type they were made for: another type discards them.
    location_type: String,
    /// Likewise the second faction.
    second_faction: Option<String>,
    /// Everybody on offer, the pending ones too.
    pub available: Vec<Candidate>,
    /// Info ids of the pending hires, in the order they were added.
    pub pending: Vec<u16>,
}

impl Offer {
    /// The candidate with an info id.
    pub fn candidate(&self, id: u16) -> Option<&Candidate> {
        self.available.iter().find(|c| c.info.id == id)
    }

    /// The pending hires in order.
    pub fn pending_hires(&self) -> impl Iterator<Item = &Candidate> {
        self.pending.iter().filter_map(|id| self.candidate(*id))
    }
}

/// The offers of the locations visited since the session began.
#[derive(Debug, Clone, Default)]
pub struct Hiring {
    offers: BTreeMap<usize, Offer>,
}

impl Hiring {
    /// Every candidate anywhere (tests give them long names).
    pub fn everybody(&mut self) -> impl Iterator<Item = &mut Candidate> {
        self.offers.values_mut().flat_map(|o| &mut o.available)
    }
}

/// A member of the crew list.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    /// Index of the record in the campaign's crew.
    pub record: usize,
    /// The character in the running round (`None`: hired just now).
    pub character: Option<EntityId>,
    /// The character's info.
    pub info: CharacterInfo,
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

/// Makes the candidates of the current location if there are none (§9.3).
pub fn prepare(view: &mut RoundView<'_>, content: &RoundContent) {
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
            && o.second_faction == location.secondary_faction
            && !o.available.is_empty()
    }) {
        return;
    }
    let mut offer = Offer {
        location_type: kind.clone(),
        second_faction: location.secondary_faction.clone(),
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
        .filter(|(_, r)| !r.is_on_reserve_bench)
        .map(|(record, r)| {
            let character = live(view, record);
            let info = character
                .and_then(|id| view.sim.character_info(id).cloned())
                .unwrap_or_else(|| {
                    info_from_record(
                        r,
                        &content.characters,
                        &content.crew,
                        &mut ids,
                        &mut rng,
                        &mut Vec::new(),
                    )
                });
            Member {
                record,
                character,
                info,
            }
        })
        .collect()
}

fn live(view: &RoundView<'_>, record: usize) -> Option<EntityId> {
    view.campaign
        .crew_records
        .iter()
        .find(|(r, _)| *r == record)
        .map(|(_, id)| *id)
}

/// Crew members in active service, new hires and the dead of this round too.
pub fn crew_size(view: &RoundView<'_>) -> usize {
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

/// No room for another pending hire.
pub fn full(view: &RoundView<'_>) -> bool {
    offer(view).map_or(0, |o| o.pending.len()) + crew_size(view) >= MAX_CREW
}

/// Marks a candidate for hiring; false when there is no room.
pub fn add_pending(view: &mut RoundView<'_>, id: u16) -> bool {
    if full(view) {
        return false;
    }
    let Some(o) = offer_mut(view) else {
        return false;
    };
    if o.candidate(id).is_none() {
        return false;
    }
    if !o.pending.contains(&id) {
        o.pending.push(id);
    }
    true
}

/// Puts a pending hire back; a name given meanwhile is forgotten.
pub fn remove_pending(view: &mut RoundView<'_>, id: u16) {
    let Some(o) = offer_mut(view) else { return };
    o.pending.retain(|p| *p != id);
    if let Some(c) = o.available.iter_mut().find(|c| c.info.id == id) {
        c.info.name.clone_from(&c.info.original_name);
    }
}

/// Puts every pending hire back.
pub fn clear_pending(view: &mut RoundView<'_>) {
    for id in offer(view).map(|o| o.pending.clone()).unwrap_or_default() {
        remove_pending(view, id);
    }
}

/// The price of all pending hires together.
pub fn total(view: &RoundView<'_>) -> i32 {
    offer(view)
        .into_iter()
        .flat_map(Offer::pending_hires)
        .map(|c| price(view, &c.info))
        .fold(0, i32::saturating_add)
}

/// Hires the pending candidates in order, paying for each, until one
/// cannot be hired. Returns how many joined; with at least one, the pending
/// list is empty afterwards.
pub fn validate(view: &mut RoundView<'_>, content: &RoundContent) -> usize {
    // Somebody hired just now is not hired again.
    let new: HashSet<i32> = crew(view, content)
        .iter()
        .filter(|m| m.character.is_none())
        .map(|m| m.info.original_identity_hash())
        .collect();
    let wanted: Vec<Candidate> = offer(view)
        .into_iter()
        .flat_map(Offer::pending_hires)
        .filter(|c| !new.contains(&c.info.original_identity_hash()))
        .cloned()
        .collect();
    let all = wanted
        .iter()
        .map(|c| price(view, &c.info))
        .fold(0, i32::saturating_add);
    if super::balance(view) < all {
        return 0;
    }
    let mut hired = 0;
    for c in wanted {
        let cost = price(view, &c.info);
        if !enough_reputation(view, content, &c) || !super::pay(view, content, cost) {
            break;
        }
        if let Some(o) = offer_mut(view) {
            o.available.retain(|a| a.info.id != c.info.id);
        }
        if let Some(campaign) = view.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
            campaign.crew.characters.push(record(content, &c));
        }
        tracing::info!("hired {} for {cost}", c.info.name);
        hired += 1;
    }
    if hired > 0 {
        clear_pending(view);
    }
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
    if let Some((set, npc)) = &c.npc {
        r.npc_set_id = Some(set.clone());
        r.npc_id = Some(npc.clone());
    }
    r.faction = c.requirement.clone();
    r
}

/// Whether a crew member can be fired: somebody must stay.
pub fn can_fire(view: &RoundView<'_>) -> bool {
    crew_size(view) > 1
}

/// Fires a crew member: the record leaves the campaign, the character stays
/// where it is for the rest of the round.
pub fn fire(view: &mut RoundView<'_>, record: usize) -> bool {
    if !can_fire(view) {
        return false;
    }
    let Some(c) = view.session.as_deref_mut().and_then(|s| s.campaign_mut()) else {
        return false;
    };
    if record >= c.crew.characters.len() {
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

/// Who gets another name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    /// A crew member, by record.
    Crew(usize),
    /// A pending hire, by info id.
    Pending(u16),
}

/// Renames somebody; false for an empty or unchanged name.
pub fn rename(view: &mut RoundView<'_>, who: Named, name: &str) -> bool {
    let name = clean_name(name);
    if name.is_empty() {
        return false;
    }
    match who {
        Named::Pending(id) => {
            let candidate = offer_mut(view)
                .filter(|o| o.pending.contains(&id))
                .and_then(|o| o.available.iter_mut().find(|c| c.info.id == id));
            match candidate {
                Some(c) if c.info.name != name => c.info.name = name,
                _ => return false,
            }
        }
        Named::Crew(record) => {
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
