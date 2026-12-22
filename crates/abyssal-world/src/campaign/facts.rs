// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the simulation's events read of the campaign: its metadata, the
//! bank, the missions, the level's difficulty and the factions' standing.
//! The campaign owns these; the simulation has a copy that is renewed after
//! every tick and before anything else reads it.
//!
//! Rules: `docs/specs/event-actions.md` §9.4–§9.7, §9.11, §9.12;
//! `docs/specs/save-format.md` §5.10 (value types).

use abyssal_formats::save::session::MetaValue as Saved;
use abyssal_sim::sim::events::{CampaignFacts, MetaValue, MissionFact, TradeFact};

use crate::map::missions::Mission;
use crate::round::{RoundContent, RoundView};

/// A stored value as events compare it.
pub fn to_sim(v: &Saved) -> MetaValue {
    match v {
        Saved::Bool(b) => MetaValue::Bool(*b),
        Saved::Int(i) => MetaValue::Int(*i),
        Saved::Float(f) => MetaValue::Float(*f),
        Saved::String(s) => MetaValue::Str(s.clone()),
        Saved::Identifier(_) | Saved::Other { .. } => MetaValue::Other(v.text()),
    }
}

/// A value an event stored, for the save.
pub fn to_save(v: &MetaValue) -> Saved {
    match v {
        MetaValue::Bool(b) => Saved::Bool(*b),
        MetaValue::Int(i) => Saved::Int(*i),
        MetaValue::Float(f) => Saved::Float(*f),
        MetaValue::Str(s) => Saved::String(s.clone()),
        MetaValue::Other(s) => Saved::Identifier(s.clone()),
    }
}

fn fact(m: &Mission) -> MissionFact {
    MissionFact {
        identifier: m.prefab.identifier.clone(),
        tags: m.prefab.tags.clone(),
        state: m.state,
    }
}

/// A bought or sold item.
fn traded(content: &RoundContent, item: &str, quantity: i32) -> TradeFact {
    let prefab = content.prefabs.item(item);
    TradeFact {
        identifier: item.to_owned(),
        tags: prefab
            .and_then(|i| content.prefabs.items.get(i))
            .map_or_else(Vec::new, |p| p.tags.clone()),
        quantity,
    }
}

/// Renews the simulation's copy.
pub fn sync(round: &mut RoundView<'_>, content: &RoundContent) {
    let Some(session) = round.session.as_deref() else {
        return;
    };
    let Some(c) = session.campaign() else {
        return;
    };
    let metadata = c
        .metadata
        .entries
        .iter()
        .map(|e| (e.key.clone(), to_sim(&e.value)))
        .collect();
    let map = &session.map;
    let here = map.current_location.and_then(|l| map.locations.get(l));
    let outpost = round
        .campaign
        .level
        .data
        .as_ref()
        .is_some_and(|d| d.level_type == crate::map::LevelType::Outpost);
    let destination = map.selected_location;
    let current = &round.campaign.missions.list;
    let mut selected: Vec<MissionFact> = here
        .into_iter()
        .flat_map(|l| l.missions.selected())
        .filter(|m| {
            if outpost {
                m.in_location()
            } else {
                destination.is_some_and(|d| m.locations.contains(&d))
            }
        })
        .map(fact)
        .collect();
    // The extras of the round belong to the selection.
    let listed = |slot: usize| {
        here.is_some_and(|l| l.missions.available().any(|m| m.round_slot == Some(slot)))
    };
    selected.extend(
        current
            .iter()
            .enumerate()
            .filter(|(i, _)| !listed(*i))
            .map(|(_, m)| fact(&m.mission)),
    );
    let facts = CampaignFacts {
        balance: Some(c.wallet.balance),
        difficulty: round.campaign.level.data.as_ref().map(|d| d.difficulty),
        current: Some(current.iter().map(|m| fact(&m.mission)).collect()),
        selected: Some(selected),
        available: here.map(|l| l.missions.available().map(fact).collect()),
        purchased: session
            .trade
            .purchased
            .iter()
            .map(|(_, lines)| {
                lines
                    .iter()
                    .map(|l| traded(content, &l.item, l.quantity))
                    .collect()
            })
            .collect(),
        sold: session
            .trade
            .sold
            .iter()
            .map(|(_, items)| items.iter().map(|i| traded(content, &i.item, 1)).collect())
            .collect(),
    };
    let factions = super::event_requests::faction_reputations(session, content);
    round.sim.set_campaign_metadata(metadata);
    round.sim.set_campaign_facts(facts);
    round.sim.set_faction_reputations(factions);
}
