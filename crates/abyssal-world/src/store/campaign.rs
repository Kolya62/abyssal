// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The stores in a campaign session: store content from the round content,
//! the location view, faction standings from the campaign metadata, the
//! store service after loading or creating a campaign, and the round-start
//! cargo delivery.
//!
//! Rules: `docs/specs/store.md` §2.5, §3.7.1, §5.6, §11;
//! `docs/specs/round-flow.md` §5.4 step 3a.

use abyssal_core::random::MtRandom;
use abyssal_formats::save::session::{Campaign, MetaValue};
use abyssal_sim::sim::supplies::CargoDelivery;
use abyssal_sim::{EntityId, Simulation};

use super::content::StoreContent;
use super::price::FactionStanding;
use super::stock::{LocationView, apply_loaded, create_stores};
use crate::map::{CampaignMap, Location, MapContent};
use crate::round::RoundContent;
use crate::session::GameSession;

/// The store content of a round's content.
pub fn content_of(rc: &RoundContent) -> StoreContent {
    StoreContent::build(&rc.prefabs, &rc.outposts, &rc.map)
}

/// What the store logic reads of a location; `extra_specials` from the
/// crew (`ExtraSpecialSalesCount`, 0 without talents).
pub fn view_of<'a>(
    loc: &'a Location,
    content: &'a StoreContent,
    extra_specials: i32,
) -> LocationView<'a> {
    LocationView {
        settings: content.settings_for(&loc.location_type),
        type_keys: content.keys_for(&loc.location_type),
        difficulty: loc.level.as_ref().map_or(0.0, |l| l.difficulty),
        faction: loc.faction.as_deref(),
        secondary_faction: loc.secondary_faction.as_deref(),
        steps_since_visited: loc.world_steps_since_visited,
        extra_specials,
        own_outpost: loc.outpost.as_ref().is_some_and(|o| o.player_owned),
    }
}

/// The campaign's factions with their reputation (`reputation.faction.<id>`
/// in the metadata, else the initial value; never above the maximum).
pub fn factions(campaign: Option<&Campaign>, map: &MapContent) -> Vec<FactionStanding> {
    map.factions
        .iter()
        .map(|f| {
            let key = format!("reputation.faction.{}", f.identifier);
            let stored = campaign.and_then(|c| {
                c.metadata
                    .entries
                    .iter()
                    .find(|e| e.key.eq_ignore_ascii_case(&key))
                    .and_then(|e| match &e.value {
                        MetaValue::Float(v) => Some(*v),
                        MetaValue::Int(v) => Some(*v as f32),
                        _ => None,
                    })
            });
            FactionStanding {
                identifier: f.identifier.clone(),
                value: stored.unwrap_or(f.initial_reputation).min(f.max_reputation),
                min: f.min_reputation as i32,
                max: f.max_reputation as i32,
            }
        })
        .collect()
}

/// After loading a save (§11): every location's loaded stores are checked
/// against the content and missing records are created; rebuilds asked for
/// by type changes are carried out.
pub fn after_load(map: &mut CampaignMap, content: &StoreContent, rng: &mut MtRandom) {
    for loc in &mut map.locations {
        let Location {
            stores,
            location_type,
            level,
            faction,
            secondary_faction,
            world_steps_since_visited,
            outpost,
            ..
        } = loc;
        let view = LocationView {
            settings: content.settings_for(location_type),
            type_keys: content.keys_for(location_type),
            difficulty: level.as_ref().map_or(0.0, |l| l.difficulty),
            faction: faction.as_deref(),
            secondary_faction: secondary_faction.as_deref(),
            steps_since_visited: *world_steps_since_visited,
            extra_specials: content.extra_specials,
            own_outpost: outpost.as_ref().is_some_and(|o| o.player_owned),
        };
        apply_loaded(stores, &view, content, rng);
    }
}

/// The current location's stores exist (campaign start, arrival:
/// `campaign-map.md` §6.1 step 8, §10.3) and pending rebuilds are done.
pub fn ensure_current(map: &mut CampaignMap, content: &StoreContent, rng: &mut MtRandom) {
    after_load(map, content, rng);
    let Some(cur) = map.current_location else {
        return;
    };
    let Some(loc) = map.locations.get_mut(cur) else {
        return;
    };
    let Location {
        stores,
        location_type,
        level,
        faction,
        secondary_faction,
        world_steps_since_visited,
        outpost,
        ..
    } = loc;
    let view = LocationView {
        settings: content.settings_for(location_type),
        type_keys: content.keys_for(location_type),
        difficulty: level.as_ref().map_or(0.0, |l| l.difficulty),
        faction: faction.as_deref(),
        secondary_faction: secondary_faction.as_deref(),
        steps_since_visited: *world_steps_since_visited,
        extra_specials: content.extra_specials,
        own_outpost: outpost.as_ref().is_some_and(|o| o.player_owned),
    };
    create_stores(stores, &view, content, false, rng);
}

/// Round start, single player (`round-flow.md` §5.4 step 3a, `store.md`
/// §5.6): the purchased lines that were not delivered immediately go to
/// the main sub as cargo and the purchased list is cleared.
pub fn deliver_round_cargo(
    session: &mut GameSession,
    sim: &mut Simulation,
    main_sub: usize,
) -> CargoDelivery {
    let (lines, buyers): (Vec<(String, i32)>, Vec<i32>) = session
        .trade
        .take_cargo()
        .into_iter()
        .map(|(item, qty, buyer)| ((item, qty), buyer))
        .unzip();
    let delivery = sim.deliver_cargo(main_sub, &lines);
    session.trade.unclaimed = delivery
        .bought
        .iter()
        .filter_map(|&(line, item)| Some((item, *buyers.get(line)?)))
        .filter(|&(_, buyer)| buyer != 0)
        .collect();
    session.trade.last_delivery = Some(delivery.clone());
    delivery
}

/// Bought ID cards become their buyers' once the crew is there (§5.7,
/// `round-flow.md` §5.4 step 3h).
pub fn claim_bought_cards(
    session: &mut GameSession,
    sim: &mut Simulation,
    crew: &[EntityId],
    main_sub: usize,
) {
    for (item, buyer) in std::mem::take(&mut session.trade.unclaimed) {
        let owner = crew.iter().copied().find(|&c| {
            sim.character_info(c)
                .is_some_and(|i| i.identity_hash() == buyer)
        });
        if let Some(owner) = owner {
            sim.initialize_bought_card(item, owner, main_sub);
        }
    }
}

/// Single-player save-and-quit (`store.md` §7.1, §11; `round-flow.md`
/// §14.1): in a friendly outpost the round's sales and purchases update
/// the current location's stock first; stores marked by a mid-round type
/// change are rebuilt; the crates are emptied.
pub fn save_and_quit(session: &mut GameSession, rc: &RoundContent, friendly_outpost: bool) {
    let content = content_of(rc);
    let Some(cur) = session.map.current_location else {
        return;
    };
    if let Some(loc) = session.map.locations.get_mut(cur) {
        session
            .trade
            .end_round(&mut loc.stores, &content, friendly_outpost);
    }
    let mut rng = session.unsynced.clone();
    for loc in &mut session.map.locations {
        let Location {
            stores,
            location_type,
            level,
            faction,
            secondary_faction,
            world_steps_since_visited,
            outpost,
            ..
        } = loc;
        let view = LocationView {
            settings: content.settings_for(location_type),
            type_keys: content.keys_for(location_type),
            difficulty: level.as_ref().map_or(0.0, |l| l.difficulty),
            faction: faction.as_deref(),
            secondary_faction: secondary_faction.as_deref(),
            steps_since_visited: *world_steps_since_visited,
            extra_specials: content.extra_specials,
            own_outpost: outpost.as_ref().is_some_and(|o| o.player_owned),
        };
        super::stock::round_end_rebuild(stores, &view, &content, &mut rng);
    }
    session.unsynced = rng;
}
