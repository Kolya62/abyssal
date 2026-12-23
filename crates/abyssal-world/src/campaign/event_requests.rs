// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Answers the campaign requests of scripted events: missions, reputation,
//! money, paths, metadata, mission states and changes of a location, with
//! the messages the player sees.
//!
//! Rules: `docs/specs/event-actions.md` §8, §9.5, §10.11, §10.12, §10.19,
//! §10.24, §10.27;
//! `docs/specs/missions.md` §9.3.

use abyssal_content::events::actions::{ModifyLocationDef, PriceOperation, ReputationTarget};
use abyssal_formats::save::session::MAX_MONEY;
use abyssal_sim::sim::events::{CampaignRequest, MissionRequest};
use abyssal_sim::sim::npcs::FactionReputation;

use super::mission_action;
use super::reputation;
use super::round_state::{BoxIcon, NoticeBox, RoundNotice};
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
        CampaignRequest::Metadata { key, value } => {
            if let Some(c) = round.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
                c.metadata.set(&key, super::facts::to_save(&value));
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
        CampaignRequest::Money { amount } => {
            if let Some(c) = round.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
                let balance = c.wallet.balance.saturating_add(amount);
                c.wallet.balance = balance.clamp(0, MAX_MONEY);
            }
        }
        CampaignRequest::UnlockPath => unlock_paths(round, content),
        CampaignRequest::UnhideEncounter => crate::missions::unhide_encounters(round, content),
    }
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
    if let Some(u) = unlocked.filter(|_| def.notification) {
        let t = |tag: &str| content.texts.lookup(tag);
        let text = t("missionunlocked").unwrap_or_else(|| "missionunlocked".to_owned());
        round.campaign.notices.push(RoundNotice::Box(NoticeBox {
            header: String::new(),
            text: text.replace(
                "[missionname]",
                &crate::missions::texts::header(&t, &u.prefab),
            ),
            icon: BoxIcon::Mission(u.prefab.identifier.clone()),
        }));
    }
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
    for c in connections {
        let Some(c) = map.connections.get_mut(c).filter(|c| c.locked) else {
            continue;
        };
        c.locked = false;
        round.campaign.notices.push(RoundNotice::Box(NoticeBox {
            header: String::new(),
            text: content
                .texts
                .lookup("pathunlockedgeneric")
                .unwrap_or_else(|| "pathunlockedgeneric".to_owned()),
            icon: BoxIcon::Style("UnlockPathIcon"),
        }));
    }
}
