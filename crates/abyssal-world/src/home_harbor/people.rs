// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the player decides about the people of their outpost: who works
//! where, who joins the crew and who leaves it to live there.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §6.

use std::sync::Arc;

use abyssal_content::home_harbor::events::Service;
use abyssal_content::jobs::JobPrefab;
use abyssal_formats::save::session::MAX_MONEY;
use abyssal_sim::EntityId;
use abyssal_sim::sim::makers::MakerView;

use super::dwellers::{self, Dweller, Living};
use super::log::{Entry, Reason};
use crate::round::{RoundContent, RoundView};
use crate::services::hiring::{MAX_CREW, crew_size};

/// The job of inhabitants without one of their own.
const COMMON_JOB: &str = "outpostdweller";
/// The job of those whose skills belong to no other.
const ANY_JOB: &str = "assistant";
/// The resource that counts who lives there.
const PEOPLE: &str = "basepopulation";

/// Why somebody stays where they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// They are not there, or not alive.
    Gone,
    /// They cannot work now.
    OffWork,
    /// There is no room in the crew.
    CrewFull,
    /// The player themselves, or the last one of the crew.
    Needed,
}

/// Whether an inhabitant cannot work now, and the text that says why.
pub fn off_work(d: &Dweller) -> Option<&str> {
    let why = if d.reason.is_empty() {
        "dwellerui.unavailable"
    } else {
        &d.reason
    };
    (d.off_work != 0).then_some(why)
}

/// The workstations of the outpost, in the order of the menu; those of one
/// place in it by `name`.
pub fn stations(round: &mut RoundView<'_>, name: impl Fn(&MakerView) -> String) -> Vec<MakerView> {
    let Some(sub) = round.level.start_outpost else {
        return Vec::new();
    };
    let mut all = round.sim.makers(&[sub]);
    all.retain(|m| m.def.station().is_some());
    all.sort_by_cached_key(|m| (m.def.station().map_or(0, |s| s.menu_order), name(m)));
    all
}

/// Sends an inhabitant to a workstation, or takes them off with `None`.
pub fn assign(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    who: EntityId,
    station: Option<i32>,
) -> Result<(), Refusal> {
    let all = &round.campaign.dwellers;
    let d = { all.iter().find(|d| d.character == who) }.ok_or(Refusal::Gone)?;
    if station.is_some() && off_work(&d.data).is_some() {
        return Err(Refusal::OffWork);
    }
    let item = match station {
        Some(id) => Some(round.sim.workstation(id).ok_or(Refusal::Gone)?),
        None => None,
    };
    round.sim.set_workplace(who, item);
    super::counting::settle(round, content);
    Ok(())
}

fn alive(round: &RoundView<'_>, who: EntityId) -> bool {
    let brief = round.sim.character_brief(who);
    brief.is_some_and(|b| b.alive && !b.removed)
}

/// The job somebody gets in the crew; `None`: they keep their own.
fn crew_job(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    who: EntityId,
) -> Option<Arc<JobPrefab>> {
    let own = round.sim.own_job(who)?;
    let common = |j: &JobPrefab| j.identifier.eq_ignore_ascii_case(COMMON_JOB);
    if !own.prefab.hidden && !common(&own.prefab) {
        return None;
    }
    let jobs = &content.crew.jobs;
    let mut rng = round.sim.unsynced();
    // As whole numbers, like the player sees them.
    let best = own.skills.iter().map(|s| s.level as i32).max();
    let found = match best {
        None => jobs.random_job(&mut rng).map(|(j, _)| j),
        Some(best) => {
            let is_best = |id: &str| {
                let mut all = own.skills.iter();
                all.any(|s| s.level as i32 == best && s.identifier.eq_ignore_ascii_case(id))
            };
            let fits = |j: &&Arc<JobPrefab>| {
                let first = j.primary_skill();
                !j.hidden && !common(j) && first.is_some_and(|s| is_best(&s.identifier))
            };
            let all: Vec<_> = jobs.jobs.iter().filter(fits).collect();
            if all.is_empty() {
                None
            } else {
                use abyssal_core::random::GameRng as _;
                Some(Arc::clone(all[rng.next_below(all.len() as i32) as usize]))
            }
        }
    };
    round.sim.set_unsynced(rng);
    found.or_else(|| jobs.get(ANY_JOB).cloned())
}

/// Counts after somebody came or went, and writes it into the log.
fn moved(round: &mut RoundView<'_>, content: &RoundContent, by: i32) {
    let Some(at) = round.campaign.level.start else {
        return;
    };
    let step = round.session.as_deref().map(|s| s.map.world_step_count);
    let location = |round: &mut RoundView<'_>, then: &mut dyn FnMut(&mut crate::map::Location)| {
        let s = round.session.as_deref_mut();
        if let Some(l) = s.and_then(|s| s.map.locations.get_mut(at)) {
            then(l);
        }
    };
    let amount = |round: &RoundView<'_>| {
        let map = &round.session.as_deref()?.map;
        let o = map.locations.get(at)?.outpost.as_deref()?;
        let told = o.told_as(&content.map, PEOPLE)?;
        let n = o.amount_of(map, &content.map, at, &told);
        Some((told, n))
    };
    let before = amount(round);
    counted(round, content, by);
    let after = amount(round);
    let (Some((told, before)), Some((_, after)), Some(step)) = (before, after, step) else {
        return;
    };
    location(round, &mut |l| {
        if let Some(stock) = l.outpost.as_mut().and_then(|o| o.stock.as_mut()) {
            stock.log.add(
                step,
                Entry {
                    reason: Reason::General("PlayerResourceTransfer".to_owned()),
                    resource: told.clone(),
                    change: after - before,
                    location: Some(at),
                    related: None,
                },
            );
        }
    });
}

/// Somebody of the outpost lives there from now on (an event says so). A
/// crew member leaves the crew for it.
pub fn move_in(round: &mut RoundView<'_>, content: &RoundContent, who: EntityId) {
    let lives = round.campaign.dwellers.iter().any(|d| d.character == who);
    if lives || !alive(round, who) {
        tracing::warn!("character {} cannot move into the outpost", who.0);
        return;
    }
    let mut live = round.campaign.crew_records.iter();
    if let Some((record, _)) = live.find(|(_, c)| *c == who) {
        let record = *record;
        leave_crew(round, content, record, who);
        return;
    }
    let common = content.crew.jobs.get(COMMON_JOB).cloned();
    round.sim.make_dweller(who, common.as_ref());
    settle(round, content, who);
    counted(round, content, 1);
}

/// Somebody does not live there any more; they stay until the round ends.
pub fn move_out(round: &mut RoundView<'_>, content: &RoundContent, who: EntityId) {
    let mut all = round.campaign.dwellers.iter();
    let Some(at) = all.position(|d| d.character == who) else {
        tracing::warn!("character {} does not live in the outpost", who.0);
        return;
    };
    round.campaign.dwellers.remove(at);
    round.sim.end_residence(who);
    counted(round, content, -1);
}

/// Somebody does not work for so many world steps (below 0: until told
/// otherwise), or can again with 0.
pub fn set_off_work(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    who: EntityId,
    steps: i32,
    reason: &str,
) {
    let mut all = round.campaign.dwellers.iter_mut();
    let Some(d) = all.find(|d| d.character == who) else {
        tracing::error!("character {} does not live in the outpost", who.0);
        return;
    };
    d.data.off_work = steps;
    d.data.reason = if steps == 0 {
        String::new()
    } else {
        reason.to_owned()
    };
    if steps != 0 {
        round.sim.set_workplace(who, None);
        super::counting::settle(round, content);
    }
}

/// One more or less lives there.
fn counted(round: &mut RoundView<'_>, content: &RoundContent, by: i32) {
    if let Some(at) = round.campaign.level.start
        && let Some(s) = round.session.as_deref_mut()
        && let Some(l) = s.map.locations.get_mut(at)
    {
        l.base_population = (l.base_population + by).max(0);
        if let Some(o) = &mut l.outpost {
            o.dwellers.visit_changed(by);
        }
    }
    super::counting::settle(round, content);
}

fn settle(round: &mut RoundView<'_>, content: &RoundContent, who: EntityId) {
    if let Some(info) = round.sim.character_info(who) {
        let person = dwellers::record_of(content, info, -1);
        round.campaign.dwellers.push(Living {
            character: who,
            data: Dweller::new(person),
        });
    }
}

/// Somebody of the outpost does something for the player; returns what they
/// say, or nothing when the outpost is not the player's.
pub fn serve(round: &mut RoundView<'_>, content: &RoundContent, what: &Service) -> Option<String> {
    let at = round.session.as_deref()?.map.current_location?;
    let owned = |l: &crate::map::Location| l.outpost.as_ref().is_some_and(|o| o.player_owned);
    if !{ round.session.as_deref()?.map.locations.get(at) }.is_some_and(owned) {
        tracing::error!("a service of the outpost: it is not the player's");
        return None;
    }
    let text = |key: &str| {
        let own = content.texts.current.get_pinned(key);
        let any = own.or_else(|| content.texts.english.get_pinned(key));
        any.map_or_else(|| key.to_owned(), abyssal_l10n::unescape)
    };
    match what {
        Service::Money => {
            let session = round.session.as_deref_mut()?;
            let o = session.map.locations.get_mut(at)?.outpost.as_mut()?;
            let sum = std::mem::take(&mut o.wallet);
            if sum <= 0 {
                return Some(text("outpostmanagermenu.collectmoney.nothing"));
            }
            let c = session.campaign_mut()?;
            c.wallet.balance = c.wallet.balance.saturating_add(sum).clamp(0, MAX_MONEY);
            let words = text("outpostmanagermenu.collectmoney.collected");
            Some(words.replace("[amount]", &grouped(sum)))
        }
        Service::Cleanup { text: key, .. } => {
            let n = round.sim.clean_submarines(what);
            tracing::info!("{n} things were taken out of the submarine");
            Some(text(key))
        }
        Service::Status => {
            let map = &round.session.as_deref()?.map;
            let o = map.locations.get(at)?.outpost.as_deref()?;
            let people = round.campaign.dwellers.len().to_string();
            let mut out = text("outpoststatus.population").replace("[count]", &people);
            let mut lines: Vec<String> = Vec::new();
            for s in o.listed(map, &content.map, at) {
                let name = if s.resource.name.is_empty() {
                    text(&format!("resource.{}", s.resource.identifier))
                } else {
                    text(&s.resource.name)
                };
                let words = match super::overview::amount_key(s.resource, s.amount) {
                    "" => s.amount.to_string(),
                    key => text(key),
                };
                let line = text("outpoststatus.resourceline");
                lines.push(line.replace("[name]", &name).replace("[amount]", &words));
            }
            lines.sort();
            out.push_str("\n\n");
            if lines.is_empty() {
                out.push_str(&text("outpoststatus.noresources"));
            } else {
                out.push_str(&text("outpoststatus.resources"));
                out.push('\n');
                out.push_str(&lines.join("\n"));
            }
            Some(out)
        }
    }
}

/// A sum with commas, as the game writes money.
fn grouped(n: i32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// An inhabitant joins the crew.
pub fn to_crew(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    who: EntityId,
) -> Result<(), Refusal> {
    let all = &round.campaign.dwellers;
    let at = { all.iter().position(|d| d.character == who) }.ok_or(Refusal::Gone)?;
    if !alive(round, who) {
        return Err(Refusal::Gone);
    }
    if off_work(&all[at].data).is_some() {
        return Err(Refusal::OffWork);
    }
    if crew_size(round) >= MAX_CREW {
        return Err(Refusal::CrewFull);
    }
    let job = crew_job(round, content, who);
    if !round.sim.dweller_to_crew(who, job.as_ref()) {
        return Err(Refusal::Gone);
    }
    let kept = round.campaign.dwellers.remove(at);
    sign_on(round, content, who, Some(&kept));
    moved(round, content, -1);
    Ok(())
}

/// Somebody of the round gets a record among the crew's.
fn sign_on(round: &mut RoundView<'_>, content: &RoundContent, who: EntityId, was: Option<&Living>) {
    let known = round.campaign.crew_records.iter().any(|(_, w)| *w == who);
    let Some(info) = round.sim.character_info(who).filter(|_| !known) else {
        return;
    };
    // New members come last in the crew list.
    let mut person = dwellers::record_of(content, info, i32::MAX);
    if let Some(was) = was {
        person.npc_set_id.clone_from(&was.data.person.npc_set_id);
        person.npc_id.clone_from(&was.data.person.npc_id);
    }
    let s = round.session.as_deref_mut();
    if let Some(c) = s.and_then(|s| s.campaign_mut()) {
        c.crew.characters.push(person);
        let index = c.crew.characters.len() - 1;
        round.campaign.crew_records.push((index, who));
    }
}

/// An event made somebody one of the crew: from now on they are saved with
/// it.
pub fn recruit(round: &mut RoundView<'_>, content: &RoundContent, who: EntityId) {
    let all = &mut round.campaign.dwellers;
    let at = all.iter().position(|d| d.character == who);
    let was = at.map(|k| all.remove(k));
    sign_on(round, content, who, was.as_ref());
}

/// An event took somebody from the crew.
pub(crate) fn strike_off(round: &mut RoundView<'_>, who: EntityId) {
    let mut all = round.campaign.crew_records.iter();
    if let Some(record) = all.find(|(_, w)| *w == who).map(|r| r.0) {
        forget(round, record);
    }
}

/// Takes a record out of the crew's; those behind it move up.
fn forget(round: &mut RoundView<'_>, record: usize) {
    if let Some(c) = round.session.as_deref_mut().and_then(|s| s.campaign_mut())
        && record < c.crew.characters.len()
    {
        c.crew.characters.remove(record);
    }
    let rows = &mut round.campaign.crew_records;
    rows.retain(|(r, _)| *r != record);
    for (r, _) in rows.iter_mut().filter(|(r, _)| *r > record) {
        *r -= 1;
    }
}

/// A crew member stays in the outpost for good. `record`: their place in
/// the crew's records.
pub fn to_outpost(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    record: usize,
) -> Result<(), Refusal> {
    let mut live = round.campaign.crew_records.iter();
    let (_, who) = *live.find(|(r, _)| *r == record).ok_or(Refusal::Gone)?;
    if !alive(round, who) || super::shop::outpost(round).is_none() {
        return Err(Refusal::Gone);
    }
    if round.sim.controlled() == Some(who) || crew_size(round) <= 1 {
        return Err(Refusal::Needed);
    }
    leave_crew(round, content, record, who);
    Ok(())
}

fn leave_crew(round: &mut RoundView<'_>, content: &RoundContent, record: usize, who: EntityId) {
    let common = content.crew.jobs.get(COMMON_JOB).cloned();
    round.sim.crew_to_dweller(who, common.as_ref());
    forget(round, record);
    settle(round, content, who);
    moved(round, content, 1);
}
