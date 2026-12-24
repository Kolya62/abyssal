// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! World steps between rounds: visits, store clearing and updates, event
//! history resets, killed characters, location type changes, faction
//! recovery, daily specials and radiation.
//!
//! Rules: `docs/specs/campaign-map.md` §10.4, §9.4, §12;
//! `docs/specs/reputation.md` §4.6; `docs/specs/store.md` §3.7.

use abyssal_core::random::MtRandom;
use abyssal_formats::save::session::Campaign;

use crate::home_harbor::spreading::Settlers;
use crate::map::type_change::{LocationFacts, TypeChangeInput, TypeChangeNotice, process_location};
use crate::map::{CampaignMap, Location, MapContent, MapTexts};
use crate::round::npcs::Population;
use crate::store::{LocationView, StoreContent};

// Matches original behaviour: stores of a location visited more than this
// many world steps ago are cleared (`campaign-map.md` §10.4 step 2).
/// Clear-stores delay in world steps.
pub const CLEAR_STORES_DELAY: i32 = 10;

/// What happened during the world steps (for logs and the client).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WorldStepReport {
    /// Steps run.
    pub steps: i32,
    /// Location type changes, in order.
    pub type_changes: Vec<TypeChangeNotice>,
    /// Reputation changes from recovery.
    pub reputation: Vec<super::reputation::Change>,
    /// Research points of the player's outposts (Home & Harbor).
    pub research_points: i32,
}

/// Inputs of the world steps.
pub struct WorldStepInput<'a> {
    /// Map content.
    pub content: &'a MapContent,
    /// Store content.
    pub stores: &'a StoreContent,
    /// Location name texts.
    pub texts: &'a dyn MapTexts,
    /// The location the round was played at: its missions do not expire.
    /// `None`: the current one.
    pub round_location: Option<usize>,
    /// Levels passed so far (automatic missions).
    pub passed_levels: i32,
}

fn population_of(content: &MapContent, loc: &Location) -> Population {
    content.location_type(&loc.location_type).map_or(
        Population {
            replace_after: 0,
            threshold: 0.0,
        },
        |t| Population {
            replace_after: t.replace_killed_characters_after,
            threshold: t.insufficient_population_threshold,
        },
    )
}

fn facts(content: &MapContent, loc: &Location) -> LocationFacts {
    let p = population_of(content, loc);
    let fraction = if loc.base_population < 0 {
        1.0
    } else if loc.base_population == 0 {
        0.0
    } else {
        p.population(loc) as f32 / loc.base_population as f32
    };
    LocationFacts {
        population_fraction: fraction,
    }
}

/// Runs `f` with a location's stores and its store view.
fn with_stores<R>(
    loc: &mut Location,
    content: &StoreContent,
    f: impl FnOnce(&mut crate::store::LocationStores, &LocationView<'_>) -> R,
) -> R {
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
    f(stores, &view)
}

/// The stores of a location sell what its factions allow now; none are
/// made.
pub(super) fn refresh_stores(loc: &mut Location, content: &StoreContent, rng: &mut MtRandom) {
    with_stores(loc, content, |stores, view| {
        crate::store::update_stores(stores, view, content, false, rng);
    });
}

/// A location's pending store rebuild (after a type change) is carried
/// out.
fn rebuild_if_requested(loc: &mut Location, content: &StoreContent, rng: &mut MtRandom) {
    if !loc.stores.rebuild_requested {
        return;
    }
    loc.stores.rebuild_requested = false;
    with_stores(loc, content, |stores, view| {
        crate::store::create_stores(stores, view, content, true, rng);
    });
}

fn reset_level_events(level: &mut Option<crate::map::LevelData>) {
    if let Some(l) = level {
        l.exhausted_event_sets.clear();
        l.events_exhausted = false;
        l.finished_events.clear();
    }
}

/// One world step (`campaign-map.md` §10.4 steps 1–7).
fn step(
    map: &mut CampaignMap,
    campaign: &mut Campaign,
    input: &WorldStepInput<'_>,
    settlers: Option<&mut Settlers>,
    unsynced: &mut MtRandom,
    report: &mut WorldStepReport,
) {
    let content = input.content;
    // 1. Missions advance.
    crate::map::missions::world_step(map, input.round_location.or(map.current_location));
    // 2.
    for i in 0..map.locations.len() {
        let visited = map.visited.contains(&i);
        let pop = population_of(content, &map.locations[i]);
        let below = pop.below_threshold(&map.locations[i]);
        let loc = &mut map.locations[i];
        if visited {
            loc.world_steps_since_visited = loc.world_steps_since_visited.saturating_add(1);
            if loc.world_steps_since_visited > CLEAR_STORES_DELAY {
                crate::store::clear_stores(&mut loc.stores);
            }
        } else {
            crate::store::clear_stores(&mut loc.stores);
        }
        reset_level_events(&mut loc.level);
        if !below {
            for k in &mut loc.killed_characters {
                k.world_steps_since_killed = k.world_steps_since_killed.saturating_add(1);
            }
        }
    }
    let discovered: Vec<usize> = map.discovered.clone();
    for d in discovered {
        let x = map.locations.get(d).map(|l| l.position[0]);
        let fx = map
            .furthest_discovered
            .and_then(|f| map.locations.get(f))
            .map(|l| l.position[0]);
        if let Some(x) = x
            && fx.is_none_or(|fx| x > fx)
        {
            map.furthest_discovered = Some(d);
        }
    }
    for c in &mut map.connections {
        reset_level_events(&mut c.level);
    }
    // 3.
    let furthest_x = map
        .furthest_discovered
        .and_then(|f| map.locations.get(f))
        .map_or(f32::MAX, |l| l.position[0]);
    let type_input = TypeChangeInput {
        content,
        texts: input.texts,
    };
    for i in 0..map.locations.len() {
        if Some(i) == map.current_location || map.locations[i].position[0] > furthest_x {
            continue;
        }
        let mut update_stores = map.discovered.contains(&i);
        let may_pick = Some(i) != map.selected_location && !map.locations[i].is_gate_between_biomes;
        // The selected destination and gates skip the type changes
        // entirely (timers and pending changes included, §9.4).
        if may_pick {
            let f = facts(content, &map.locations[i]);
            if process_location(
                map,
                &type_input,
                i,
                true,
                f,
                unsynced,
                &mut report.type_changes,
            ) {
                update_stores = false;
                rebuild_if_requested(&mut map.locations[i], input.stores, unsynced);
            }
        }
        if update_stores {
            with_stores(&mut map.locations[i], input.stores, |stores, view| {
                crate::store::update_stores(stores, view, input.stores, false, unsynced);
            });
        }
    }
    // 4.
    report
        .reputation
        .extend(super::reputation::recover(campaign, content));
    // 5. Automatic missions (`missions.md` §4.6).
    crate::map::automatic::across_map(
        map,
        content,
        &crate::map::automatic::FactionInput {
            reputation: &|f| super::reputation::value(campaign, f),
            passed_levels: input.passed_levels,
        },
        unsynced,
    );
    // 6.
    if let Some(cur) = map.current_location
        && let Some(loc) = map.locations.get_mut(cur)
    {
        with_stores(loc, input.stores, |stores, view| {
            crate::store::update_stores(stores, view, input.stores, true, unsynced);
        });
        loc.world_steps_since_visited = 0;
    }
    // The DLC's outposts, before the step is counted.
    let hostile = |f: Option<&str>| {
        let faction = f.and_then(|f| content.faction(f));
        faction.is_some_and(|f| super::reputation::is_hostile(campaign, f))
    };
    if let Some(s) = settlers {
        s.world_step(map, &type_input, unsynced, &mut report.type_changes);
    }
    let points = crate::home_harbor::outpost::world_step(map, content, &hostile, unsynced);
    report.research_points += points;
    // Finished modules bring a faction, and with it goods.
    for loc in &mut map.locations {
        let owned = loc.outpost.as_ref().filter(|o| o.player_owned);
        let data = &content.home_harbor;
        let new = owned.and_then(|o| crate::home_harbor::orders::brought_faction(data, &o.orders));
        if new.is_some() && crate::home_harbor::orders::set_second_faction(content, loc, new) {
            refresh_stores(loc, input.stores, unsynced);
        }
    }
    // 7.
    map.world_step_count = map.world_step_count.saturating_add(1);
}

/// Runs `steps` world steps, then the daily specials and the radiation
/// (`campaign-map.md` §10.4 last paragraph).
pub fn progress_world(
    map: &mut CampaignMap,
    campaign: &mut Campaign,
    input: &WorldStepInput<'_>,
    mut settlers: Option<&mut Settlers>,
    steps: i32,
    unsynced: &mut MtRandom,
) -> WorldStepReport {
    let mut report = WorldStepReport {
        steps,
        ..WorldStepReport::default()
    };
    for _ in 0..steps.max(0) {
        let settlers = settlers.as_deref_mut();
        step(map, campaign, input, settlers, unsynced, &mut report);
    }
    for _ in 0..steps.max(1) {
        for i in 0..map.locations.len() {
            if !map.discovered.contains(&i) {
                continue;
            }
            with_stores(&mut map.locations[i], input.stores, |stores, view| {
                crate::store::update_specials(stores, view, input.stores, unsynced);
            });
        }
    }
    radiation_step(map, input.content, steps);
    report
}

/// Radiation step (`campaign-map.md` §12 "Step(n)").
pub fn radiation_step(map: &mut CampaignMap, content: &MapContent, steps: i32) {
    let Some(params) = content.params.radiation.as_ref() else {
        return;
    };
    let current = map.current_location;
    let neighbours: Vec<usize> = current
        .and_then(|c| map.locations.get(c))
        .map(|l| {
            l.connections
                .iter()
                .filter_map(|&c| {
                    map.connections
                        .get(c)
                        .map(|x| x.other(current.unwrap_or(0)))
                })
                .collect()
        })
        .unwrap_or_default();
    let Some(rad) = map.radiation.as_mut() else {
        return;
    };
    if !rad.enabled || steps <= 0 {
        return;
    }
    let mut increase = params.radiation_step * steps as f32;
    if params.max_radiation > 0.0 && params.max_radiation < rad.amount + increase {
        increase = params.max_radiation - rad.amount;
    }
    rad.amount += increase;
    let amount = rad.amount;
    let radiation = map.radiation.clone();
    let mut outposts = map
        .locations
        .iter()
        .filter(|l| {
            content
                .location_type(&l.location_type)
                .is_some_and(|t| t.has_outpost)
                && !l.is_critically_radiated(radiation.as_ref())
        })
        .count() as i32;
    for i in 0..map.locations.len() {
        if amount - map.locations[i].position[0] <= 0.0 {
            continue;
        }
        if map.locations[i].is_gate_between_biomes {
            let conns = map.locations[i].connections.clone();
            for c in conns {
                if let Some(c) = map.connections.get_mut(c) {
                    c.locked = false;
                }
            }
            continue;
        }
        if outposts <= params.minimum_outpost_amount {
            break;
        }
        if Some(i) == current || neighbours.contains(&i) {
            continue;
        }
        let was_critical = map.locations[i].is_critically_radiated(radiation.as_ref());
        map.locations[i].turns_in_radiation = map.locations[i].turns_in_radiation.saturating_add(1);
        let has_outpost = content
            .location_type(&map.locations[i].location_type)
            .is_some_and(|t| t.has_outpost);
        if has_outpost
            && !was_critical
            && map.locations[i].is_critically_radiated(radiation.as_ref())
        {
            map.locations[i].missions.clear();
            map.locations[i].initial_missions.clear();
            outposts -= 1;
        }
    }
}
