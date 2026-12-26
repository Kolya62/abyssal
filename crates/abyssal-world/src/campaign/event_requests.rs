// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Answers the campaign requests of scripted events: missions, reputation,
//! money, paths, metadata, mission states and changes of a location, with
//! the messages the player sees.
//!
//! Rules: `docs/specs/event-actions.md` §8, §9.5, §10.11, §10.12, §10.19,
//! §10.24, §10.27;
//! `docs/specs/missions.md` §9.3.

use abyssal_content::events::actions::{
    DataOp, ModifyLocationDef, PriceOperation, ReputationTarget,
};
use abyssal_sim::sim::events::{CampaignRequest, MissionRequest};
use abyssal_sim::sim::npcs::FactionReputation;

use super::map_news::{self, MapNews};
use super::mission_action;
use super::reputation;
use super::round_state::{Message, RoundNotice};
use abyssal_content::missions::MissionPrefab;

use abyssal_content::home_harbor::events::{Deed, Move, Question};

use crate::home_harbor::{counting, dwellers, events as harbor, ownership, people};
use crate::map::StoreTexts;
use crate::map::missions::{self, Mission};
use crate::map::model::Location;
use crate::map::rules::{ChangeTypeOptions, change_type};
use crate::round::{RoundContent, RoundTexts, RoundView};
use crate::session::GameSession;

/// The factions' standing as the simulation reads it.
pub fn faction_reputations(
    session: &GameSession,
    content: &RoundContent,
) -> Vec<FactionReputation> {
    crate::store::campaign::factions(session.campaign(), &content.map)
        .into_iter()
        .map(|f| FactionReputation {
            identifier: f.identifier,
            value: f.value,
            min: f.min as f32,
            max: f.max as f32,
        })
        .collect()
}

impl RoundTexts {
    /// A text in the current language, else in English.
    pub fn lookup(&self, tag: &str) -> Option<String> {
        self.current
            .get(tag)
            .or_else(|| self.english.get(tag))
            .map(abyssal_l10n::unescape)
    }
}

/// Answers one request; `parent` = the mission whose result asks.
pub(super) fn answer(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    request: CampaignRequest,
    parent: Option<&Mission>,
) {
    match request {
        CampaignRequest::Mission(m) => unlock_mission(round, content, *m, parent),
        CampaignRequest::Crew { who, joined } => {
            if joined {
                people::recruit(round, content, who);
            } else {
                people::strike_off(round, who);
            }
        }
        CampaignRequest::Metadata { key, value } => {
            if let Some(c) = round.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
                let value = super::facts::to_save(&value);
                let text = value.text();
                super::feats::remembered(round.sim, &key, &value);
                c.metadata.set(&key, value);
                map_news::note(round, |_| {
                    Some(MapNews::Memory {
                        operation: DataOp::Set,
                        key,
                        value: text,
                    })
                });
            }
        }
        CampaignRequest::MissionState { def, mission } => {
            crate::missions::state_action(round, content, &def, mission);
        }
        CampaignRequest::ModifyLocation { def, event } => {
            modify_location(round, content, &def, parent, &event);
        }
        CampaignRequest::PriceMultiplier {
            multiplier,
            operation,
            mechanical,
        } => {
            let map = round.session.as_deref_mut().map(|s| &mut s.map);
            let here = map.and_then(|m| m.locations.get_mut(m.current_location?));
            if let Some(l) = here {
                let value = changed_multiplier(l, multiplier, operation, mechanical);
                if mechanical {
                    l.mechanical_price_multiplier = value;
                } else {
                    l.price_multiplier = value;
                }
            }
        }
        CampaignRequest::Reputation {
            target,
            faction,
            increase,
            range,
            event,
        } => change_reputation(round, content, target, &faction, increase, range, &event),
        CampaignRequest::Money { amount, payee } => super::money::give(round, payee, amount),
        CampaignRequest::HomeHarbor { deed, mission } => {
            let ends = harbor_ends(round, parent, mission);
            if let Deed::Ownership { owned, force, at } = *deed {
                if let Some(i) = ends.and_then(|e| e.of_ownership(at)) {
                    change_hands(round, content, i, owned, force);
                }
            } else if matches!(*deed, Deed::Manage) {
                round.campaign.notices.push(RoundNotice::ManageOutpost);
            } else if let Deed::Ending(slideshow) = *deed {
                round.campaign.notices.push(RoundNotice::Ending(slideshow));
            } else if let Some((s, ends)) = round.session.as_deref_mut().zip(ends) {
                harbor::carry_out(s, &content.map, &deed, &ends);
            }
        }
        CampaignRequest::Residents { what, who } => {
            for id in who {
                match &what {
                    Move::In => people::move_in(round, content, id),
                    Move::Out => people::move_out(round, content, id),
                    Move::OffWork(steps, why) => {
                        people::set_off_work(round, content, id, *steps, why);
                    }
                }
            }
        }
        CampaignRequest::Service { action, what } => {
            let words = people::serve(round, content, &what);
            round.sim.answer_event_talk(action, words);
        }
        CampaignRequest::Question {
            action,
            question,
            mission,
        } => {
            let sends = matches!(*question, Question::Mission { .. });
            let tells = sends || matches!(*question, Question::Expedition { .. });
            if sends || matches!(*question, Question::Resource { recount: true, .. }) {
                counting::recount(round, &content.map);
            }
            let ends = harbor_ends(round, parent, mission);
            let asked = round.session.as_deref_mut().zip(ends);
            let mut sent = None;
            let yes = asked
                .is_some_and(|(s, ends)| harbor::ask(s, &content.map, &question, &ends, &mut sent));
            if yes && sends {
                counting::refill(round, &content.map);
            }
            round.sim.answer_event_question(action, yes);
            if let Some(prefab) = sent.filter(|_| tells) {
                tell_unlocked(round, content, &prefab);
            }
        }
        CampaignRequest::UnlockPath => unlock_paths(round, content),
        CampaignRequest::UnhideEncounter => crate::missions::unhide_encounters(round, content),
    }
}

/// The locations an action of the DLC can mean; `mission` = the round's
/// mission whose event it is.
fn harbor_ends(
    round: &RoundView<'_>,
    parent: Option<&Mission>,
    mission: Option<usize>,
) -> Option<harbor::Ends> {
    let listed = mission.and_then(|i| round.campaign.missions.list.get(i));
    let mission = parent.or(listed.map(|m| &m.mission));
    let level = &round.campaign.level;
    let map = &round.session.as_deref()?.map;
    let mut ends = harbor::Ends::new(map, [level.start, level.end], mission);
    ends.in_outpost = round.level.start_outpost.is_some();
    if let Some(content) = &round.campaign.content {
        let data = &content.map.home_harbor.modules;
        let placed = crate::home_harbor::shop::placed(round).iter();
        let of = |m: &abyssal_sim::outpost::PlacedModuleInfo| {
            let own = crate::home_harbor::orders::definition(content, &m.file)?;
            data.iter().position(|d| std::ptr::eq(d, own))
        };
        ends.standing = placed.filter_map(of).collect();
    }
    Some(ends)
}

/// `SetOutpostOwnershipAction`: the outpost at `index` becomes the player's,
/// or is not any more.
fn change_hands(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    index: usize,
    owned: bool,
    force: bool,
) {
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let texts = StoreTexts {
        english: &content.texts.english,
        current: &content.texts.current,
    };
    let (map, unsynced) = (&mut session.map, &mut session.unsynced);
    if !ownership::set_owned(map, &content.map, &texts, index, (owned, force), unsynced) {
        return;
    }
    if let Some(p) = &mut session.home_harbor {
        p.outposts_changed(&session.map);
    }
    let loc = &session.map.locations[index];
    let name = loc.display_name.clone();
    let team = { content.map.location_type(&loc.location_type) }.map(|t| t.outpost_team);
    let here = session.map.current_location == Some(index) && round.level.start_outpost.is_some();
    if here {
        round.campaign.team1_outpost = owned;
        round.sim.set_makers_owned(owned);
        if owned {
            dwellers::convert(round, content);
        } else {
            dwellers::let_go(round);
        }
        if let Some(sub) = round.level.start_outpost {
            if let Some(t) = team {
                round.sim.set_outpost_team(sub, t.into());
            }
            if owned {
                // Everything there is the crew's from now on.
                round.campaign.origins.clear();
                round.sim.hand_over_outpost(sub, &content.prefabs);
            } else {
                round.sim.secure_outpost(sub, false);
            }
        }
        super::round_state::hand_over_theft_rules(round);
        // What the crew was told to do was for another owner.
        for c in round.sim.session_crew() {
            round.sim.clear_orders(c);
        }
        counting::recount(round, &content.map);
        counting::settle(round, content);
        // The way on needs nobody's leave now.
        if owned && round.sim.finish_path_events() {
            unlock_paths(round, content);
        }
    }
    let t = |tag: &str| content.texts.lookup(tag).unwrap_or_else(|| tag.to_owned());
    let what = if owned {
        "outpostclaimedpopup"
    } else {
        "outpostlostpopup"
    };
    round.campaign.notices.push(RoundNotice::Message(Message {
        header: t(&format!("{what}.title")),
        text: t(&format!("{what}.text")).replace("[outpostname]", &name),
    }));
}

/// `SetPriceMultiplierAction` (§10.20), within 0.1 and 10.
fn changed_multiplier(l: &Location, value: f32, op: PriceOperation, mechanical: bool) -> f32 {
    let now = if mechanical {
        l.mechanical_price_multiplier
    } else {
        l.price_multiplier
    };
    // Matches original behaviour: `Min` and `Max` always look at the
    // ordinary multiplier.
    let new = match op {
        PriceOperation::Set => value,
        PriceOperation::Multiply => now * value,
        PriceOperation::Min => value.min(l.price_multiplier),
        PriceOperation::Max => value.max(l.price_multiplier),
    };
    new.clamp(0.1, 10.0)
}

/// `ModifyLocationAction` (§10.12).
fn modify_location(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    def: &ModifyLocationDef,
    parent: Option<&Mission>,
    event: &str,
) {
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let map = &mut session.map;
    let target = match def.target {
        Some(t) => mission_action::target_location(map, t, parent),
        None => map
            .locations
            .iter()
            .position(|l| l.is_type(&def.target_type)),
    };
    let Some(at) = target.filter(|t| *t < map.locations.len()) else {
        return;
    };
    let texts = StoreTexts {
        english: &content.texts.english,
        current: &content.texts.current,
    };
    let faction = |id: &str| {
        let f = content.map.faction(id).map(|f| f.identifier.clone());
        if f.is_none() {
            tracing::error!("event {event}: no faction \"{id}\"");
        }
        f
    };
    if !def.faction.is_empty()
        && let Some(f) = faction(&def.faction)
    {
        let l = &mut map.locations[at];
        l.previous_faction = l.faction.replace(f);
    }
    if !def.secondary_faction.is_empty()
        && let Some(f) = faction(&def.secondary_faction)
    {
        map.locations[at].secondary_faction = Some(f);
    }
    if !def.location_type.is_empty() {
        match content.map.location_type_index(&def.location_type) {
            None => tracing::error!("event {event}: no location type \"{}\"", def.location_type),
            Some(_) if map.locations[at].type_changes_blocked(&content.map) => {}
            Some(ty) => {
                let critically_radiated =
                    map.locations[at].is_critically_radiated(map.radiation.as_ref());
                change_type(
                    &content.map,
                    &texts,
                    &mut map.locations[at],
                    ty,
                    ChangeTypeOptions {
                        create_stores: true,
                        unlock_missions: true,
                        critically_radiated,
                    },
                    &mut session.unsynced,
                );
                missions::settle(map, &content.map, &mut session.unsynced);
            }
        }
    }
    let l = &mut map.locations[at];
    if !def.name.is_empty() {
        l.raw_name = None;
        l.name_identifier.clone_from(&def.name);
        l.display_name = content
            .texts
            .lookup(&def.name)
            .unwrap_or_else(|| def.name.clone());
    }
    if def.reset_killed {
        l.killed_characters.clear();
    }
    if def.clear_missions {
        l.missions.clear();
    }
    map_news::note(round, |round| map_news::of_place(round, at));
}

fn unlock_mission(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    request: MissionRequest,
    parent: Option<&Mission>,
) {
    let MissionRequest {
        action,
        def,
        mut generator,
        ..
    } = request;
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let texts = StoreTexts {
        english: &content.texts.english,
        current: &content.texts.current,
    };
    let unlocked = mission_action::run(
        &mut session.map,
        &content.map,
        &texts,
        &def,
        &mut generator,
        &mut session.unsynced,
        parent,
    );
    round.sim.return_mission_generator(action, generator);
    let Some(u) = unlocked else { return };
    if def.notification {
        tell_unlocked(round, content, &u.prefab);
    }
    map_news::note(round, |round| {
        map_news::of_mission(round, content, u.location, &u.prefab, def.notification)
    });
}

/// The message box about a new mission.
fn tell_unlocked(round: &mut RoundView<'_>, content: &RoundContent, prefab: &MissionPrefab) {
    let t = |tag: &str| content.texts.lookup(tag);
    let name = crate::missions::texts::header(&t, prefab);
    map_news::tell_mission(round, content, &prefab.identifier, &name);
}

fn change_reputation(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    target: ReputationTarget,
    faction: &str,
    increase: f32,
    [min, max]: [f32; 2],
    event: &str,
) {
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let here = session
        .map
        .current_location
        .and_then(|c| session.map.locations.get(c))
        .and_then(|l| l.faction.clone());
    let id = match target {
        ReputationTarget::Faction => faction.to_owned(),
        // A location without a faction has no reputation.
        ReputationTarget::Location => match here {
            Some(f) => f,
            None => return,
        },
        ReputationTarget::None => {
            tracing::error!("event {event}: ReputationAction without a TargetType");
            return;
        }
    };
    let (Some(f), Some(c)) = (content.map.faction(&id), session.campaign_mut()) else {
        tracing::error!("event {event}: no faction \"{id}\"");
        return;
    };
    let old = reputation::value(c, f);
    let crew = crate::store::CrewStats::of(round.sim);
    reputation::add(c, &crew, f, increase, f32::MAX, 0.0);
    let v = reputation::value(c, f);
    if v < min {
        reputation::set(c, f, min);
    } else if v > max {
        reputation::set(c, f, max);
    }
    let change = reputation::Change {
        faction: f.identifier.clone(),
        old,
        new: reputation::value(c, f),
    };
    if change.increase() != 0 {
        round.campaign.notices.push(RoundNotice::Reputation(change));
    }
}

/// `UnlockPathAction`: every locked connection of the current location, one
/// box each.
fn unlock_paths(round: &mut RoundView<'_>, content: &RoundContent) {
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let map = &mut session.map;
    let connections = map
        .current_location
        .and_then(|c| map.locations.get(c))
        .map(|l| l.connections.clone())
        .unwrap_or_default();
    let mut open = Vec::new();
    for number in connections {
        let Some(c) = map.connections.get_mut(number).filter(|c| c.locked) else {
            continue;
        };
        c.locked = false;
        open.push(number);
    }
    for number in open {
        map_news::tell_path(round, content);
        map_news::note(round, |_| u16::try_from(number).ok().map(MapNews::Path));
    }
}
