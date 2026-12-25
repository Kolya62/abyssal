// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a campaign round is going to be, before anything of it is loaded:
//! its level and its missions.
//!
//! Rules: `docs/specs/round-flow.md` §4, §5.1 step 4; `docs/specs/missions.md`
//! §5.2; `docs/specs/net-campaign.md` §13.3 (how a server names the level and
//! how a client compares the missions).

use std::sync::Arc;

use abyssal_content::missions::{MissionClass, MissionPrefab};

use super::{InitialLevel, RoundContent, initial_level};
use crate::campaign::transition;
use crate::map::missions::Mission;
use crate::map::{CampaignMap, LevelData, LevelType};
use crate::missions;
use crate::session::{GameSession, NextRound};

/// A level by its place on the campaign map, as both sides of a multiplayer
/// campaign name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LevelPlace {
    /// The location whose level it is.
    pub location: Option<usize>,
    /// The connection whose level it is.
    pub connection: Option<usize>,
    /// The selected location.
    pub selected: Option<usize>,
    /// The level is mirrored.
    pub mirror: bool,
}

impl LevelPlace {
    /// The level the next round of a multiplayer campaign loads: where the
    /// last transition led, else the initial one, which is never mirrored
    /// there.
    #[must_use]
    pub fn next(session: &GameSession) -> Option<Self> {
        let map = &session.map;
        let (data, mirror) = match &session.next_round {
            Some(next) => (next.data.clone(), next.mirror),
            None => (initial_level(map).data?, false),
        };
        // The level data of the map can have changed since.
        let same = |level: &Option<LevelData>| {
            { level.as_ref() }
                .is_some_and(|l| l.seed == data.seed && l.level_type == data.level_type)
        };
        let location = map.locations.iter().position(|l| same(&l.level));
        let connection = map.connections.iter().position(|c| same(&c.level));
        (location.is_some() || connection.is_some()).then_some(Self {
            location,
            connection: connection.filter(|_| location.is_none()),
            selected: map.selected_location,
            mirror,
        })
    }

    /// Makes this the level of the session's next round.
    pub fn select(&self, session: &mut GameSession) -> Result<(), String> {
        let map = &mut session.map;
        match self.selected.filter(|&l| l < map.locations.len()) {
            Some(l) => transition::select_location(map, l),
            None => transition::clear_selection(map),
        }
        let data = match (self.location, self.connection) {
            (Some(l), _) => map.locations.get(l).and_then(|l| l.level.clone()),
            (None, Some(c)) => map.connections.get(c).and_then(|c| c.level.clone()),
            (None, None) => None,
        };
        let data = data.ok_or_else(|| format!("the map has no level at {self:?}"))?;
        session.next_round = Some(NextRound {
            data,
            mirror: self.mirror,
        });
        Ok(())
    }
}

/// A campaign round before it is built.
#[derive(Debug, Clone)]
pub struct CampaignPlan {
    pub(super) session: GameSession,
    pub(super) level: InitialLevel,
    pub(super) missions: Vec<Mission>,
}

impl CampaignPlan {
    /// Plans the next round of `session`: the level of a transition
    /// (round-flow §8, §11 step 2), else the initial one (§4 step 1), and its
    /// missions.
    #[must_use]
    pub fn new(content: &RoundContent, mut session: GameSession) -> Self {
        // Start = the current location, end = the selected one.
        let level = match session.next_round.take() {
            Some(n) => InitialLevel {
                data: Some(n.data),
                mirror: n.mirror,
                start: session.map.current_location,
                end: session.map.selected_location,
            },
            None => initial_level(&session.map),
        };
        session.round_level.clone_from(&level.data);
        let outpost = is_outpost(level.data.as_ref());
        let missions = super::round_missions(content, &mut session, level.data.as_ref(), outpost);
        Self {
            session,
            level,
            missions,
        }
    }

    /// The round takes place at an outpost.
    #[must_use]
    pub fn is_outpost(&self) -> bool {
        is_outpost(self.level.data.as_ref())
    }

    /// Its missions.
    pub fn missions(&self) -> impl Iterator<Item = &Arc<MissionPrefab>> {
        self.missions.iter().map(|m| &m.prefab)
    }

    /// Puts the missions into the order of a server, which plays the ones it
    /// names in `order`.
    pub fn follow(&mut self, order: &[String]) -> Result<(), String> {
        let mut left: Vec<Option<Mission>> = self.missions.drain(..).map(Some).collect();
        let mut own = left.iter().flatten().map(|m| m.prefab.identifier.clone());
        let differ = format!(
            "the server plays other missions: {order:?} instead of {:?}",
            own.by_ref().collect::<Vec<_>>()
        );
        let mut moved = vec![None; left.len()];
        for name in order {
            let same = |m: &Option<Mission>| {
                { m.as_ref() }.is_some_and(|m| m.prefab.identifier.eq_ignore_ascii_case(name))
            };
            let at = left.iter().position(same).ok_or_else(|| differ.clone())?;
            let slot = self.missions.len();
            moved[at] = Some(slot);
            if let Some(mut mission) = left[at].take() {
                mission.round_slot = Some(slot);
                self.missions.push(mission);
            }
        }
        if left.iter().any(Option::is_some) {
            return Err(differ);
        }
        // The map knows its missions by their place in the round.
        let of_the_map = &mut self.session.map.locations;
        for m in { of_the_map.iter_mut() }.flat_map(|l| l.missions.available_mut()) {
            m.round_slot = m.round_slot.and_then(|s| moved.get(s).copied().flatten());
        }
        Ok(())
    }

    /// How many targets every salvage mission has and how many kinds every
    /// mineral mission wants (0 for others).
    #[must_use]
    pub fn target_counts(&self) -> Vec<usize> {
        let map: &CampaignMap = &self.session.map;
        { self.missions.iter() }
            .map(|m| match m.prefab.class {
                Some(MissionClass::Salvage) => {
                    let seed = missions::salvage_seed_on(map, m);
                    missions::salvage::targets(&m.prefab, &seed).len()
                }
                Some(MissionClass::Mineral) => missions::mineral::wanted(&m.prefab).len(),
                _ => 0,
            })
            .collect()
    }
}

fn is_outpost(level: Option<&LevelData>) -> bool {
    level.is_some_and(|d| d.level_type == LevelType::Outpost)
}
