// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Making a loaded submarine an AI crew's vessel (`missions.md` §7.9
//! "Start" step 2) and what a mission asks about it.

use abyssal_content::jobs::Team;

use crate::EntityId;
use crate::sim::ai::items;
use crate::sim::info::SubAccess;
use crate::sim::info::idcard::{IdCard, add_tag};
use crate::sim::level::LevelState;
use crate::sim::sub_level::SubDepths;
use crate::sim::supplies::PlacedOrigin;
use crate::sim::walls::WallState;
use crate::sim::water::HullState;
use crate::sim::wiring::PanelState;
use crate::sim::{EntityOrder, ReactorState, Simulation, SubIndex};

/// How the submarine of an AI crew is prepared.
#[derive(Debug, Clone, Copy)]
pub struct Vessel {
    /// The submarine.
    pub sub: usize,
    /// Its team.
    pub team: Team,
    /// Its walls stand at least this real-world depth (m).
    pub depth: f32,
    /// Only its crew's cards open its doors.
    pub own_cards: bool,
    /// Nobody can rewire it.
    pub lock_panels: bool,
    /// Taking its items is stealing.
    pub no_stealing: bool,
}

impl Simulation {
    /// Prepares a submarine and everything connected to it.
    pub fn prepare_vessel(&mut self, v: &Vessel) {
        let subs = self.connected_submarines(v.sub);
        self.neutralize_ballast(v.sub);
        let reactor = self
            .items_with_tag("reactor")
            .into_iter()
            .filter(|&i| self.can_be_used(i))
            .filter_map(|i| items::entity_of(self.world(), i))
            .find(|&e| {
                let world = self.world();
                world.get::<SubIndex>(e).is_some_and(|s| s.0 == v.sub)
                    && world.get::<ReactorState>(e).is_some()
            });
        if let Some(r) = reactor {
            crate::sim::machines::devices::power_up_immediately(self.world_mut(), r);
        }
        self.enable_maintain_position(v.sub);
        self.set_immune_to_ballast_flora(v.sub, true);
        let world = self.world_mut();
        if let Some(mut access) = world.get_resource_mut::<SubAccess>()
            && let Some(s) = access.0.get_mut(v.sub)
        {
            s.team = v.team;
            s.require_specific_cards = v.own_cards;
        }
        let deeper = world
            .get_resource_mut::<SubDepths>()
            .and_then(|mut d| {
                let own = d.crush.get_mut(v.sub)?;
                let deeper = *own < v.depth;
                if deeper {
                    *own = v.depth;
                }
                Some(deeper)
            })
            .unwrap_or_default();
        for e in world.resource::<EntityOrder>().structures.clone() {
            if deeper
                && let Some(mut w) = world.get_mut::<WallState>(e)
                && w.sub == v.sub
            {
                w.crush_depth = v.depth;
            }
        }
        for e in world.resource::<EntityOrder>().items.clone() {
            if !world
                .get::<SubIndex>(e)
                .is_some_and(|s| subs.contains(&s.0))
            {
                continue;
            }
            if v.lock_panels
                && let Some(mut p) = world.get_mut::<PanelState>(e)
            {
                p.locked = true;
            }
            if v.no_stealing {
                world.entity_mut(e).insert(PlacedOrigin {
                    spawned_in_non_player: true,
                    allow_stealing: false,
                    module_index: -1,
                    container_index: -1,
                });
            }
        }
    }

    /// The cards a member of an AI crew carries open its own submarine;
    /// with `own` they are bound to it but work elsewhere too.
    pub fn give_crew_cards(&mut self, character: EntityId, sub: usize, own: bool) {
        let cards = self.carried_items(character);
        let world = self.world_mut();
        let id = world
            .get_resource::<SubAccess>()
            .and_then(|a| a.0.get(sub))
            .map(|s| s.specific_id);
        for e in cards {
            let Some(e) = items::entity_of(world, e) else {
                continue;
            };
            if world.get::<IdCard>(e).is_none() {
                continue;
            }
            add_tag(world, e, "id_pirate");
            add_tag(world, e, "id_aicrew");
            if let (true, Some(id), Some(mut c)) = (own, id, world.get_mut::<IdCard>(e)) {
                c.submarine_specific_id = id;
                c.restrict_to_specific_submarine = false;
            }
        }
    }

    /// The submarine lies so deep that the water crushes it, or too deep to
    /// matter (`missions.md` §6.5); `main` = the crew's submarine.
    pub fn submarine_lost(&self, sub: usize, main: usize) -> bool {
        let at = |s| self.physics().submarine_world_position(s);
        let Some(p) = at(sub) else {
            return true;
        };
        let deep = self.world().get_resource::<LevelState>().is_some_and(|l| {
            l.info
                .at_damage_depth(p[1], self.submarine_crush_depth(sub))
                || p[1] < l.info.bottom / 2.0
        });
        deep || p[1] < at(main).map_or(0.0, |m| m[1].min(0.0)) - 100_000.0
    }

    /// The share of a submarine's rooms that is under water (rooms that are
    /// meant to be wet do not count).
    pub fn flooded_share(&self, sub: usize) -> f32 {
        let world = self.world();
        let subs = self.connected_submarines(sub);
        let (water, volume) = world
            .resource::<EntityOrder>()
            .hulls
            .iter()
            .filter_map(|&h| world.get::<HullState>(h))
            .filter(|h| subs.contains(&h.sub) && !h.is_wet_room)
            .fold((0.0, 0.0), |(w, v), h| (w + h.water, v + h.volume()));
        if volume > 0.0 { water / volume } else { 0.0 }
    }
}
