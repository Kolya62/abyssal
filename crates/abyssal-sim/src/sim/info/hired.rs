// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What hiring, firing and renaming do in the running round: a new hire
//! made from an NPC prefab gets that prefab's items, a fired member's info
//! leaves the crew, a new name reaches the ID cards.
//!
//! Rules: docs/specs/character-info.md §8 step 1, §9.2 "Rename";
//! docs/specs/round-flow.md §16.2, §16.3.

use abyssal_content::outposts::npcs::HumanPrefab;
use abyssal_core::random::weighted_index;

use super::crew::SpawnPoint;
use super::idcard::{IdCard, cards_of, tags};
use super::{Info, entity_of};
use crate::EntityId;
use crate::sim::ai::items::inventory_items;
use crate::sim::crew::CrewState;
use crate::sim::inventory::Placements;
use crate::sim::supplies::PlacedOrigin;
use crate::sim::{EntityOrder, Simulation, Unsynced};

impl Simulation {
    /// Initialises a spawned hire that came from an NPC prefab: one of the
    /// prefab's item sets, or the job items when the prefab has none; then
    /// as [`Simulation::initialize_crew_member`].
    pub fn initialize_hired_npc(
        &mut self,
        character: EntityId,
        prefab: &HumanPrefab,
        point: Option<&SpawnPoint>,
    ) {
        let Some(e) = entity_of(self.world(), character) else {
            return;
        };
        let fresh = self
            .character_info(character)
            .is_some_and(|i| !i.start_items_given);
        if fresh && !prefab.item_sets.is_empty() {
            let weights: Vec<f32> = prefab.item_sets.iter().map(|s| s.commonness).collect();
            let set = {
                let mut rng = self.world_mut().resource_mut::<Unsynced>();
                weighted_index(&mut rng.0, &weights)
            };
            for item in set.map_or(&[][..], |k| &prefab.item_sets[k].items) {
                for _ in 0..item.amount.max(0) {
                    self.create_npc_item(character, item, None, point, false);
                }
            }
            // They are the crew's own: taking them is no theft.
            for item in inventory_items(self.world(), e) {
                self.world_mut().entity_mut(item).remove::<PlacedOrigin>();
            }
            for card in cards_of(self.world(), e) {
                if let Some(mut c) = self.world_mut().get_mut::<IdCard>(card) {
                    c.submarine_specific_id = 0;
                }
            }
            if let Some(mut info) = self.world_mut().get_mut::<Info>(e) {
                info.0.start_items_given = true;
            }
        }
        self.initialize_crew_member(character, point);
    }

    /// Takes a fired member's info out of the crew; the character stays
    /// where it is until the round ends.
    pub fn forget_crew_info(&mut self, character: EntityId) {
        if let Some(mut crew) = self.world_mut().get_resource_mut::<CrewState>() {
            crew.infos.retain(|m| *m != character);
        }
    }

    /// Somebody who is still in the round belongs to the crew again.
    pub fn remember_crew_info(&mut self, character: EntityId) {
        if entity_of(self.world(), character).is_none() {
            return;
        }
        if let Some(mut crew) = self.world_mut().get_resource_mut::<CrewState>()
            && !crew.infos.contains(&character)
        {
            crew.infos.push(character);
        }
    }

    /// Gives a character another name. Name tags of the old name on ID
    /// cards and duffel bags change with it.
    pub fn rename_character(&mut self, character: EntityId, name: &str) -> bool {
        let Some(e) = entity_of(self.world(), character) else {
            return false;
        };
        let old = match self.world_mut().get_mut::<Info>(e) {
            Some(mut info) if !name.is_empty() => std::mem::replace(&mut info.0.name, name.into()),
            _ => return false,
        };
        let items = self
            .world()
            .get_resource::<EntityOrder>()
            .map(|o| o.items.clone())
            .unwrap_or_default();
        for item in items {
            let mut list = tags(self.world(), item);
            let named = list.iter().any(|t| {
                ["identitycard", "despawncontainer"]
                    .iter()
                    .any(|n| t.eq_ignore_ascii_case(n))
            });
            // Only the part up to a second colon counts as the name.
            let tag = list.iter_mut().find(|t| {
                let mut parts = t.split(':');
                parts.next() == Some("name") && parts.next() == Some(old.as_str())
            });
            let Some(tag) = tag.filter(|_| named) else {
                continue;
            };
            *tag = format!("name:{name}");
            let Some(id) = super::game_id(self.world(), item) else {
                continue;
            };
            if let Some(mut all) = self.world_mut().get_resource_mut::<Placements>()
                && let Some(p) = all.0.get_mut(&id)
            {
                p.tags = list;
            }
            if let Some(mut card) = self.world_mut().get_mut::<IdCard>(item) {
                card.owner_name = name.to_owned();
            }
        }
        true
    }
}
