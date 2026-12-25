// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The disembark perks: who may choose them, and what they may cost.
//!
//! Rules: `docs/specs/net-pvp.md` §5.

use std::sync::Arc;

use abyssal_content::missions::MissionPrefab;
use abyssal_content::perks::Perk;
use abyssal_sim::Simulation;
use abyssal_world::round::mission_mode::never_with_submarines;
use abyssal_world::round::perks::{Favoured, cost, grant};
use abyssal_world::round::{BuiltRound, RoundContent};

use super::{NewCrew, ServerSession};
use crate::bitstream::BitReader;
use crate::client_session::permission;
use crate::duel::{TEAMS, numbers};
use crate::error::{NetError, NetResult};
use crate::server_settings::Setting;
use crate::transport::Datagram;

impl<S: Datagram> ServerSession<S> {
    fn known_perks(&self) -> &[Arc<Perk>] {
        self.content.as_ref().map_or(&[], |c| &c.crew.perks.all)
    }

    /// Nobody has to choose what costs nothing.
    pub(super) fn choose_free_perks(&mut self) {
        let free: Vec<String> = { self.known_perks().iter() }
            .filter(|p| p.cost == 0)
            .map(|p| p.identifier.clone())
            .collect();
        for list in &mut self.settings.perks {
            for perk in &free {
                if list.iter().all(|p| !p.eq_ignore_ascii_case(perk)) {
                    list.push(perk.clone());
                }
            }
        }
    }

    /// Whether a client may choose the perks: with the right to change the settings, or if none of
    /// the others (in a duel: of those who want the same team) has it.
    fn may_choose_perks(&self, k: usize) -> bool {
        let who = &self.clients[k];
        let team = super::teams::wished(who);
        let duel = self.duel_chosen();
        if who.may(permission::MANAGE_SETTINGS) {
            return true;
        }
        if duel && super::teams::index(team).is_none() {
            return false;
        }
        let mut others = self.clients.iter().enumerate().filter(|(i, _)| *i != k);
        !others.any(|(_, c)| {
            (!duel || super::teams::wished(c) == team) && c.may(permission::MANAGE_SETTINGS)
        })
    }

    /// A client chooses perks.
    pub(super) fn read_perks(&mut self, k: usize, r: &mut BitReader) -> NetResult<()> {
        let most = self.known_perks().len();
        let mut chosen: [Vec<String>; 2] = Default::default();
        for list in &mut chosen {
            if r.bits_remaining() < 8 {
                return Err(NetError::Malformed("no perks in the message".to_owned()));
            }
            let count = r.read_var_u32() as usize;
            if count > most {
                return Err(NetError::Malformed(format!("{count} perks of {most}")));
            }
            for _ in 0..count {
                let number = r.read_u32()?;
                let known = self.known_perks().iter().find(|p| p.numeric_id == number);
                match known.map(|p| p.identifier.clone()) {
                    Some(perk) if !list.contains(&perk) => list.push(perk),
                    Some(_) => {}
                    None => tracing::warn!("a client chooses the unknown perk {number:#x}"),
                }
            }
        }
        if !self.may_choose_perks(k) {
            let text = format!("{} may not choose perks.", self.clients[k].name);
            self.log(&text);
            return Ok(());
        }
        if self.settings.perks != chosen {
            self.settings.perks = chosen;
            self.lobby_changed();
            self.events.push_back(super::HostEvent::SettingsChanged);
        }
        Ok(())
    }

    /// The perks of the round that is about to begin, by their numbers; `None`: they cost more than
    /// is allowed.
    pub(super) fn perks_of_the_round(
        &self,
        mission: Option<&MissionPrefab>,
    ) -> Option<[Vec<u32>; 2]> {
        let mut perks = numbers(&self.settings.perks);
        if !self.duel_chosen() {
            perks[1].clear();
        }
        let allowed = self.settings.int(Setting::DisembarkPointAllowance);
        let content = self.content.as_ref();
        let duel = self.duel_chosen();
        let types = self.mission_types();
        // Then they cost nothing: nobody could choose them.
        let useless =
            |c: &RoundContent| mission.is_some() && never_with_submarines(c, &types, duel);
        let fair = |list: &Vec<u32>| {
            content.is_none_or(|c| useless(c) || cost(&c.crew.perks.of_numbers(list)) <= allowed)
        };
        if !perks.iter().all(fair) {
            return None;
        }
        // Every one of them is about a submarine.
        if mission.is_some_and(|m| !m.level.load_submarines) {
            return Some(Default::default());
        }
        Some(perks)
    }

    /// Puts the cargo the settings add aboard every team's submarine (`net-round-start.md` §7).
    pub(super) fn deliver_extra_cargo(&self, built: &mut BuiltRound) {
        let lines: Vec<(String, i32)> = { self.settings.extra_cargo.iter() }
            .map(|(item, count)| (item.clone(), i32::from(*count)))
            .collect();
        if lines.is_empty() {
            return;
        }
        let homes = if built.sim.duel().is_some() {
            TEAMS.map(|team| built.sim.home_submarine(team))
        } else {
            [Some(built.info.main_sub), None]
        };
        for home in homes.into_iter().flatten() {
            // Rounds in an outpost have no submarine it could come with.
            let sub = built.records.submarines.get(home);
            if sub.is_some_and(|s| s.sub_type.eq_ignore_ascii_case("player")) {
                built.sim.deliver_cargo(home, &lines);
            }
        }
    }

    /// Gives the crews of a new round what their perks bring.
    pub(super) fn grant_perks(
        &self,
        built: &mut BuiltRound,
        new: &NewCrew,
        chosen: &[Vec<u32>; 2],
    ) {
        let Some(content) = &self.content else { return };
        let duel = built.sim.duel().is_some();
        for (team, perks) in TEAMS.into_iter().zip(chosen) {
            if !duel && team != TEAMS[0] {
                break;
            }
            let sim: &mut Simulation = &mut built.sim;
            let everybody =
                { new.players.iter().map(|(_, a)| a.id) }.chain(new.bots.iter().copied());
            let crew: Vec<_> = everybody
                .filter(|&c| !duel || sim.character_info(c).is_some_and(|i| i.team == team))
                .collect();
            // Their things are where they are: some rounds begin in the outpost.
            let outpost = built.level.start_outpost.filter(|_| {
                let first = crew.first().and_then(|&c| sim.character_brief(c));
                first.is_some_and(|b| b.sub.is_some() && b.sub == built.level.start_outpost)
            });
            let place = outpost.or(if duel {
                sim.home_submarine(team)
            } else {
                Some(built.info.main_sub)
            });
            let perks = content.crew.perks.of_numbers(perks);
            if let Some(place) = place {
                let to = Favoured {
                    crew: &crew,
                    place,
                    perks: &perks,
                };
                grant(sim, &content.prefabs, to);
            }
        }
    }
}
