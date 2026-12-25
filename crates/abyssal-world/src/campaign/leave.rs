// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Leaving from the campaign map: the location the map shows as the
//! party's, choosing a destination, what the player is warned about, and
//! ending the round now.
//!
//! Rules: `docs/specs/round-flow.md` §7.6; `docs/specs/campaign-map.md`
//! §10.1; `docs/specs/campaign-ui/01-campaign-map.md` §1, §6.3, §6.4.

use abyssal_content::characters::ai::choose as choose_ai;
use abyssal_content::jobs::Team;
use abyssal_content::talents::stats::StatType;
use abyssal_sim::sim::sub_level::SubDepths;
use abyssal_sim::{EntityKind, Simulation};

use super::round_state::{exit_input, refresh_transition};
use super::transition::{self, Available, LoadedLevel, TransitionKind};
use crate::map::{CampaignMap, LevelType};
use crate::round::{RoundContent, RoundView};
use crate::session::GameSession;
use crate::store::CrewStats;

// Matches original behaviour: `round-flow.md` §7.6.
/// Summed condition of the reactor fuel below which it counts as low.
pub(super) const LOW_FUEL: f32 = 200.0;
/// Share of the dry rooms' volume under water that counts as flooded.
const FLOODED: f32 = 0.25;
/// Crush depth of a submarine without walls (m).
const DEFAULT_CRUSH_DEPTH: f32 = 3500.0;

fn is_outpost_level(level: &LoadedLevel) -> bool {
    level
        .data
        .as_ref()
        .is_some_and(|d| d.level_type == LevelType::Outpost)
}

/// The location the map shows as the party's (`01-campaign-map.md` §1
/// **D**).
pub fn displayed_location(
    map: &CampaignMap,
    level: &LoadedLevel,
    available: &Available,
) -> Option<usize> {
    if level.data.is_none() {
        return map.current_location;
    }
    if !is_outpost_level(level) && available.kind == TransitionKind::NextEmpty {
        return level.end.or(map.current_location);
    }
    level.start.or(map.current_location)
}

/// Selects a destination (`None` clears it) and re-evaluates the available
/// transition. A destination that is not a neighbour of the displayed
/// location, or behind a locked connection, is refused.
pub fn choose_destination(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    destination: Option<usize>,
) -> bool {
    let from = round
        .session
        .as_deref()
        .and_then(|s| displayed_location(&s.map, &round.campaign.level, &round.campaign.available));
    let Some(s) = round.session.as_deref_mut() else {
        return false;
    };
    match (from, destination) {
        (_, None) => transition::clear_selection(&mut s.map),
        (Some(from), Some(to)) => {
            let open = s
                .map
                .connection_between(from, to)
                .and_then(|c| s.map.connections.get(c))
                .is_some_and(|c| !c.locked);
            if !open || from == to {
                return false;
            }
            transition::select_from(&mut s.map, from, to);
        }
        (None, Some(_)) => return false,
    }
    refresh_transition(round, content);
    true
}

/// A submarine and everything docked to it, near or far.
pub fn connected(round: &RoundView<'_>, sub: usize) -> Vec<usize> {
    let mut subs = vec![sub];
    let mut next = 0;
    while let Some(&s) = subs.get(next) {
        next += 1;
        for d in round.sim.docked_to(s) {
            if !subs.contains(&d) {
                subs.push(d);
            }
        }
    }
    subs
}

/// The main submarine and the player submarines connected to it.
fn player_subs(round: &RoundView<'_>) -> Vec<usize> {
    let mut subs = vec![round.info.main_sub];
    let mut next = 0;
    while let Some(&s) = subs.get(next) {
        next += 1;
        for d in round.sim.docked_to(s) {
            let player = round
                .records
                .submarines
                .get(d)
                .is_some_and(|r| r.sub_type.eq_ignore_ascii_case("player"));
            if player && !subs.contains(&d) {
                subs.push(d);
            }
        }
    }
    subs
}

/// The mission limit (`missions.md` §5.1) with what the crew's talents add.
pub fn mission_limit(session: &GameSession, sim: &Simulation) -> usize {
    let extra = CrewStats::of(sim).best(StatType::ExtraMissionCount) as i32;
    usize::try_from(session.settings().max_mission_count.saturating_add(extra)).unwrap_or(0)
}

/// The submarine is low on reactor fuel in a friendly outpost and none was
/// bought (§7.6 "Click" step 1).
pub fn low_fuel(round: &RoundView<'_>, content: &RoundContent) -> bool {
    if !round.info.friendly_outpost || !is_outpost_level(&round.campaign.level) {
        return false;
    }
    let is_fuel = |tags: &[String]| tags.iter().any(|t| t.eq_ignore_ascii_case("reactorfuel"));
    let bought = round.session.as_deref().is_some_and(|s| {
        s.trade
            .purchased
            .iter()
            .flat_map(|(_, lines)| lines)
            .any(|l| {
                content
                    .prefabs
                    .items
                    .iter()
                    .find(|p| p.identifier.eq_ignore_ascii_case(&l.item))
                    .is_some_and(|p| is_fuel(&p.tags))
            })
    });
    if bought {
        return false;
    }
    use crate::services::shipyard;
    let chosen = shipyard::pending_switch(round).and_then(|p| {
        let sub = shipyard::owned(round)
            .into_iter()
            .find(|s| s.name == p.name)?;
        Some((sub.low_fuel, p.transfer))
    });
    match chosen {
        // The crew takes its things along: only when both lack fuel.
        Some((low, true)) => low && main_low_fuel(round),
        Some((low, false)) => low,
        None => main_low_fuel(round),
    }
}

/// The reactor fuel aboard now is below the limit.
fn main_low_fuel(round: &RoundView<'_>) -> bool {
    let is_fuel = |tags: &[String]| tags.iter().any(|t| t.eq_ignore_ascii_case("reactorfuel"));
    let subs = player_subs(round);
    let fuel: f32 = round
        .sim
        .item_saves()
        .iter()
        .filter(|i| subs.contains(&i.sub) && is_fuel(&i.tags))
        .map(|i| i.condition.0)
        .sum();
    fuel < LOW_FUEL
}

/// Why leaving an outpost is not safe (§7.6 "Map Start button" step 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Dangers {
    /// Much of the submarine is under water.
    pub flooded: bool,
    /// Something hostile is inside.
    pub monsters: bool,
}

impl Dangers {
    /// Something is wrong.
    pub fn any(self) -> bool {
        self.flooded || self.monsters
    }
}

/// The outpost safety check.
pub fn dangers(round: &RoundView<'_>, content: &RoundContent) -> Dangers {
    if !is_outpost_level(&round.campaign.level) {
        return Dangers::default();
    }
    let subs = player_subs(round);
    let water = round.sim.hull_snapshots();
    let (mut volume, mut wet) = (0.0, 0.0);
    for &s in &subs {
        let Some(sub) = round.records.submarines.get(s) else {
            continue;
        };
        for e in &sub.entities {
            let EntityKind::Hull(h) = &e.kind else {
                continue;
            };
            if h.is_wet_room {
                continue;
            }
            volume += e.rect.w as f32 * e.rect.h as f32;
            wet += water
                .iter()
                .find(|w| w.id == e.id)
                .map_or(h.water, |w| w.water);
        }
    }
    let monsters = round.sim.character_briefs().iter().any(|c| {
        let prefab = content.characters.get(&c.species);
        c.alive
            && !c.removed
            && c.hull.is_some()
            && c.sub.is_some_and(|s| subs.contains(&s))
            && !c.species.eq_ignore_ascii_case("human")
            && !matches!(c.team, Team::Team1 | Team::FriendlyNpc)
            && prefab.is_none_or(|p| {
                !p.params.group.eq_ignore_ascii_case("pest")
                    && choose_ai(&p.element, "").pet.is_none()
            })
    });
    Dangers {
        flooded: volume > 0.0 && wet / volume >= FLOODED,
        monsters,
    }
}

/// The crush depth of the main submarine's walls in metres
/// (`01-campaign-map.md` §6.4; `services::shipyard::next_crush_depth` adds
/// what is bought and chosen for the next journey).
pub fn crush_depth(round: &RoundView<'_>) -> f32 {
    round
        .sim
        .world()
        .get_resource::<SubDepths>()
        .and_then(|d| d.crush.get(round.info.main_sub))
        .copied()
        .filter(|c| c.is_finite())
        .unwrap_or(DEFAULT_CRUSH_DEPTH)
}

/// The submarines that stay behind when `sub` leaves (§7.4).
pub fn left_behind(round: &RoundView<'_>, sub: usize) -> Vec<usize> {
    exit_input(round).left_behind(sub)
}

/// What "end the round now" does (§7.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Departure {
    /// Nothing: there is no transition.
    Impossible,
    /// The map must be used to choose where to go.
    ChooseOnMap,
    /// This many submarines would stay behind: ask first.
    LeavesBehind(usize, TransitionKind),
    /// The next level loads.
    Ready(TransitionKind),
}

/// "End the round now" (§7.6).
pub fn depart(round: &mut RoundView<'_>, content: &RoundContent) -> Departure {
    refresh_transition(round, content);
    let a = &round.campaign.available;
    let (kind, Some(leaving)) = (a.kind, a.leaving) else {
        return Departure::Impossible;
    };
    if kind == TransitionKind::None {
        return Departure::Impossible;
    }
    if a.next.is_none() {
        if let Some(s) = round.session.as_deref_mut() {
            transition::clear_selection(&mut s.map);
        }
        return Departure::ChooseOnMap;
    }
    match exit_input(round).left_behind(leaving).len() {
        0 => Departure::Ready(kind),
        n => Departure::LeavesBehind(n, kind),
    }
}

/// The transition a player's command carries out on a server
/// (`net-campaign.md` §13.5), if there is one that leads somewhere.
pub fn depart_on_command(
    round: &mut RoundView<'_>,
    content: &RoundContent,
) -> Option<TransitionKind> {
    refresh_transition(round, content);
    // The way back to a place without an outpost: the crew turns around there.
    if round.campaign.available.kind == TransitionKind::BackEmpty
        && let Some(end) = round.campaign.level.end
        && let Some(s) = round.session.as_deref_mut()
    {
        transition::select_location(&mut s.map, end);
        refresh_transition(round, content);
    }
    let a = &round.campaign.available;
    (a.kind != TransitionKind::None && a.next.is_some()).then_some(a.kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::missions::tests::{content, map};

    #[test]
    fn the_map_shows_the_party_where_it_can_leave() {
        let m = map(&content());
        let level = |of: Option<&crate::map::LevelData>| LoadedLevel {
            data: of.cloned(),
            start: Some(0),
            end: Some(1),
            ..LoadedLevel::default()
        };
        let at = |level: &LoadedLevel, kind| {
            let available = Available {
                kind,
                ..Available::default()
            };
            displayed_location(&m, level, &available)
        };
        let connection = level(m.connections[0].level.as_ref());
        assert_eq!(at(&connection, TransitionKind::None), Some(0));
        assert_eq!(at(&connection, TransitionKind::Next), Some(0));
        assert_eq!(at(&connection, TransitionKind::NextEmpty), Some(1));
        let outpost = level(m.locations[0].level.as_ref());
        assert_eq!(at(&outpost, TransitionKind::Leave), Some(0));
        assert_eq!(at(&level(None), TransitionKind::None), m.current_location);
    }
}
