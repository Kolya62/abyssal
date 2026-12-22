// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The dead in the wrecks: a human with the items of its corpse prefab that
//! is killed at once, with bites and burns, or a husk that only plays dead.
//!
//! Rules: `docs/specs/level-ruins-wrecks.md` §6 step 5.7–5.8, §6.1. Which
//! corpse lies where is chosen in `abyssal-world` (`round::corpses`).
//!
//! Not modelled: the husk keeps its own look instead of the human's
//! (`afflictions.md` §7.2 conversion).

use std::sync::Arc;

use abyssal_content::characters::ai::AiState;
use abyssal_content::characters::{CharacterPrefabs, LimbType};
use abyssal_content::jobs::{CharacterInfo, Team};
use abyssal_content::outposts::npcs::HumanPrefab;
use abyssal_core::random::{range_f32, range_i32, value, weighted_index};
use bevy_ecs::prelude::{Component, Entity, World};

use super::ai::enemy::{EnemyAis, set_state};
use super::ai::items::entity_of;
use super::campaign::{CampaignEvent, push_event};
use super::characters::health::{CauseOfDeath, CauseOfDeathType};
use super::characters::{Character, Ragdoll, SpawnError};
use super::events::CampaignRequest;
use super::info::SpawnPoint;
use super::{Simulation, Unsynced};
use crate::EntityId;

// Matches original behaviour: chances of the wounds (`level-ruins-wrecks.md`
// §6 step 5.8).
const BURN_CHANCE: f32 = 0.1;
const BITE_CHANCE: f32 = 0.3;
const LIMB_BITE_CHANCE: f32 = 0.5;

/// A corpse to create.
#[derive(Debug, Clone)]
pub struct CorpseSpawn {
    /// Its prefab (items).
    pub prefab: Arc<HumanPrefab>,
    /// Its info with the job.
    pub info: CharacterInfo,
    /// World position.
    pub position: [f32; 2],
    /// The spawn point it lies at (ID card tags).
    pub point: Option<SpawnPoint>,
    /// It is a husk that plays dead.
    pub husk: bool,
    /// Least and most money in its pockets.
    pub money: [i32; 2],
}

/// Money a body carries (§6 step 5.9).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Purse(pub i32);

/// The player takes hold of a body: its money goes to the bank.
pub(crate) fn loot(world: &mut World, looter: Entity, body: Entity) {
    if !super::ai::reactions::is_player(world, looter)
        || world.get::<Character>(body).is_none_or(|c| c.alive)
    {
        return;
    }
    let Some(Purse(amount)) = world.entity_mut(body).take::<Purse>() else {
        return;
    };
    if amount > 0 {
        let request = CampaignRequest::Money { amount };
        push_event(world, CampaignEvent::Request(request));
    }
}

impl Simulation {
    /// Creates a corpse (§6 steps 5.7–5.8).
    pub fn spawn_corpse(
        &mut self,
        characters: &CharacterPrefabs,
        corpse: CorpseSpawn,
    ) -> Result<EntityId, SpawnError> {
        let CorpseSpawn {
            prefab,
            mut info,
            position,
            point,
            husk,
            money,
        } = corpse;
        info.team = Team::None;
        info.start_items_given = true;
        if husk && let Some(species) = self.husk_species(characters, &info.species) {
            let id = self.spawn_character(characters, &species, position)?;
            self.create_character_inventory(characters, id, &info.name);
            self.give_corpse_items(id, &prefab, point.as_ref());
            self.play_dead(id);
            self.fill_purse(id, money);
            return Ok(id);
        }
        let id = self.spawn_with_info(characters, info, position)?;
        self.give_corpse_items(id, &prefab, point.as_ref());
        self.kill_as_corpse(id);
        self.keep_corpse(id);
        self.fill_purse(id, money);
        Ok(id)
    }

    /// The money a body carries.
    pub fn carried_money(&self, id: EntityId) -> i32 {
        entity_of(self.world(), id)
            .and_then(|e| self.world().get::<Purse>(e))
            .map_or(0, |p| p.0)
    }

    /// Gives a character between `least` and just under `most` money.
    pub fn fill_purse(&mut self, id: EntityId, [least, most]: [i32; 2]) {
        if least < 0 || most <= 0 {
            return;
        }
        let world = self.world_mut();
        let amount = range_i32(&mut world.resource_mut::<Unsynced>().0, least, most);
        if let Some(e) = entity_of(world, id) {
            world.entity_mut(e).insert(Purse(amount));
        }
    }

    /// Replaces a character by its husk form with what it carried; without
    /// one it stays as it is.
    pub fn turn_into_husk(&mut self, characters: &CharacterPrefabs, id: EntityId) -> EntityId {
        let Some((species, at)) = self
            .character_brief(id)
            .and_then(|b| Some((self.husk_species(characters, &b.species)?, b.position)))
        else {
            return id;
        };
        let husk = match self.spawn_character(characters, &species, at) {
            Ok(h) => h,
            Err(e) => {
                tracing::error!("{species}: {e}");
                return id;
            }
        };
        self.create_character_inventory(characters, husk, "");
        for item in self.held_and_worn_items(id) {
            if !self.equip_item(husk, item) && !self.put_in_character(husk, item, None, None) {
                self.drop_item(item, Some(id));
            }
        }
        self.remove_character(id);
        husk
    }

    /// The husk form of a species, when it exists.
    fn husk_species(&self, characters: &CharacterPrefabs, species: &str) -> Option<String> {
        let husk = self
            .affliction_prefabs()?
            .prefabs
            .iter()
            .find_map(|p| p.husk.as_ref())?;
        let name = format!("{species}{}", husk.husked_species_name);
        characters.get(&name).map(|p| p.identifier.clone())
    }

    /// §6.1: one item set, chosen on the unsynced stream.
    fn give_corpse_items(
        &mut self,
        id: EntityId,
        prefab: &HumanPrefab,
        point: Option<&SpawnPoint>,
    ) {
        let weights: Vec<f32> = prefab.item_sets.iter().map(|s| s.commonness).collect();
        let pick = weighted_index(&mut self.world_mut().resource_mut::<Unsynced>().0, &weights);
        let Some(set) = pick.and_then(|k| prefab.item_sets.get(k)) else {
            return;
        };
        for item in &set.items {
            for _ in 0..item.amount.max(0) {
                self.create_npc_item(id, item, None, point, true);
            }
        }
    }

    fn play_dead(&mut self, id: EntityId) {
        let world = self.world_mut();
        let Some(e) = entity_of(world, id) else {
            return;
        };
        let Some(mut ai) = world
            .get_resource_mut::<EnemyAis>()
            .and_then(|mut a| a.0.remove(&e))
        else {
            return;
        };
        ai.can_play_dead = true;
        set_state(world, e, &mut ai, AiState::PlayDead);
        if let Some(mut ais) = world.get_resource_mut::<EnemyAis>() {
            ais.0.insert(e, ai);
        }
    }

    /// Dead of an unknown cause, without oxygen, sometimes bitten or burnt.
    fn kill_as_corpse(&mut self, id: EntityId) {
        self.kill_without_log(id);
        let max = |sim: &Self, name: &str, burn: bool| {
            sim.affliction_prefabs().and_then(|r| {
                let p = r.prefabs.get(r.index(name)?)?;
                let alpha = if burn {
                    p.burn_overlay_alpha
                } else {
                    p.damage_overlay_alpha
                };
                Some((p.max_strength, alpha))
            })
        };
        let main = entity_of(self.world(), id)
            .and_then(|e| self.world().get::<Ragdoll>(e))
            .map(|rd| {
                let limbs: Vec<(usize, bool)> = rd
                    .limbs
                    .iter()
                    .enumerate()
                    .map(|(i, l)| (i, l.limb_type == LimbType::Head))
                    .collect();
                (rd.main_limb(), limbs)
            });
        let Some((main, limbs)) = main else { return };
        if let Some((strength, _)) = max(self, "oxygenlow", false) {
            self.apply_affliction(id, "oxygenlow", strength, main, true);
        }
        let (bites, burns) = (max(self, "bitewounds", false), max(self, "burn", true));
        let mut wounds: Vec<(usize, &str, f32)> = Vec::new();
        {
            let rng = &mut self.world_mut().resource_mut::<Unsynced>().0;
            let burnt = value(rng) < BURN_CHANCE;
            let bitten = value(rng) < BITE_CHANCE;
            for (limb, head) in limbs {
                let strength = |rng: &mut _, (max, alpha): (f32, f32)| {
                    let max = if alpha > 0.0 { max / alpha } else { max };
                    let s = range_f32(rng, 0.0, max);
                    if head {
                        s
                    } else {
                        s.min(range_f32(rng, 0.0, max))
                    }
                };
                if bitten
                    && (head || value(rng) < LIMB_BITE_CHANCE)
                    && let Some(m) = bites
                {
                    wounds.push((limb, "bitewounds", strength(rng, m)));
                }
                if burnt && let Some(m) = burns {
                    wounds.push((limb, "burn", strength(rng, m)));
                }
            }
        }
        for (limb, name, strength) in wounds {
            self.apply_affliction(id, name, strength, Some(limb), true);
        }
    }

    /// Kills a character without a log line; the cause is unknown.
    pub(crate) fn kill_without_log(&mut self, id: EntityId) {
        self.kill_with_cause(
            id,
            CauseOfDeath {
                kind: CauseOfDeathType::Unknown,
                affliction: None,
                killer: None,
            },
        );
    }
}
