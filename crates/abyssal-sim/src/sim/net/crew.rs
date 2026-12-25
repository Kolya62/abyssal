// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! People as the network tells them, besides their bodies: what bots do, whose their belongings
//! are, their permanent stats.
//!
//! Rules: `docs/specs/net-client-simulation.md` ("Characters").

use std::collections::HashMap;

use abyssal_content::jobs::Team;
use abyssal_content::talents::stats::{SavedStat, StatType};
use bevy_ecs::prelude::{Resource, World};

use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::ai::ObjectiveView;
use crate::sim::ai::theft::Illegitimate;
use crate::sim::components::EntityIndex;
use crate::sim::info::IdCard;

/// What the server has told of what bots do: on a client they do not think.
#[derive(Resource, Debug, Default)]
struct ToldObjectives(HashMap<EntityId, ObjectiveView>);

/// What a bot does, as the server has told.
pub(crate) fn told_objective(world: &World, bot: EntityId) -> Option<ObjectiveView> {
    let told = world.get_resource::<ToldObjectives>()?;
    told.0.get(&bot).cloned()
}

impl Simulation {
    /// The server tells what a bot does; `None`: nothing that could be shown.
    pub fn net_set_objective(&mut self, bot: EntityId, does: Option<ObjectiveView>) {
        let world = self.world_mut();
        let mut told = world.get_resource_or_init::<ToldObjectives>();
        match does {
            Some(does) => told.0.insert(bot, does),
            None => told.0.remove(&bot),
        };
    }

    /// Everything a character carries, also what is inside something else.
    #[must_use]
    pub fn net_belongings(&self, character: EntityId) -> Vec<EntityId> {
        let slots = |inventory| self.net_slots(inventory).into_iter().flatten();
        let own = self.net_inventory(character, 0).map(slots);
        let mut items: Vec<EntityId> = own.into_iter().flatten().collect();
        let mut k = 0;
        while let Some(&item) = items.get(k) {
            k += 1;
            for component in self.net_containers(item) {
                for inside in self
                    .net_inventory(item, component)
                    .map(slots)
                    .into_iter()
                    .flatten()
                {
                    if !items.contains(&inside) {
                        items.push(inside);
                    }
                }
            }
        }
        items
    }

    /// These items belong to a team from now on.
    pub fn net_change_item_team(&mut self, items: &[EntityId], team: Team, allow_stealing: bool) {
        let world = self.world_mut();
        for &item in items {
            if let Some(mut list) = world.get_resource_mut::<Illegitimate>() {
                if allow_stealing {
                    list.0.remove(&item);
                } else {
                    list.0.insert(item);
                }
            }
            let entity = world.resource::<EntityIndex>().get(item);
            if let Some(mut card) = entity.and_then(|e| world.get_mut::<IdCard>(e)) {
                card.team = team;
                card.submarine_specific_id = 0;
            }
        }
    }

    /// The permanent stats of a character: the number of each kind and its values.
    #[must_use]
    pub fn net_permanent_stats(&self, character: EntityId) -> Vec<(u8, Vec<SavedStat>)> {
        let Some(info) = self.character_info(character) else {
            return Vec::new();
        };
        let kinds = info.talents.saved.kinds();
        kinds
            .map(|(k, values)| (k as u8, values.to_vec()))
            .collect()
    }

    /// The server tells the permanent stats of one kind.
    pub fn net_set_permanent_stats(
        &mut self,
        character: EntityId,
        kind: u8,
        values: Vec<SavedStat>,
    ) {
        let Some(&kind) = StatType::ALL.get(usize::from(kind)) else {
            tracing::warn!("the server tells of the unknown stat {kind}");
            return;
        };
        self.edit_character_info(character, |info| info.talents.saved.replace(kind, values));
    }
}
