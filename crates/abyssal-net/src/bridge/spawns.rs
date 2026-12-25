// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Spawn records: what appears, from the server's simulation to the client's.
//!
//! Rules: `docs/specs/net-entity-events.md` §3, `docs/specs/net-client-simulation.md` §2.

use abyssal_content::prefabs::ItemPrefab;
use abyssal_sim::sim::info::idcard::IdCard;
use abyssal_sim::sim::net::spawns::{NetCharacter, NetItem, NetPlace};
use abyssal_sim::sim::purse::Purse;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::round::RoundContent;

use super::characters::joins_crew;
use super::people::{info_of_state, info_state, team_number, team_of_number};
use super::status::{apply_status, status_state};
use crate::codec::Int;
use crate::entity_spawner::{CharacterSpawn, IdCardData, ItemPlacement, ItemSpawn, SpawnedPerson};

/// `BodyType` of a body that moves.
const DYNAMIC: u8 = 2;
/// The slot byte that means "any".
const NO_SLOT: u8 = 255;
/// The component that is a radio.
const RADIO: &str = "wificomponent";

/// The submarines' entity ids, in the order of the round's records.
#[derive(Debug, Clone, Default)]
pub struct SubIds(pub Vec<u16>);

impl SubIds {
    fn id(&self, sub: Option<usize>) -> u16 {
        sub.and_then(|s| self.0.get(s).copied()).unwrap_or(0)
    }

    fn index(&self, id: u16) -> Option<usize> {
        self.0.iter().position(|&s| s == id)
    }
}

fn has_component(prefab: &ItemPrefab, name: &str) -> bool {
    prefab
        .components
        .iter()
        .any(|c| c.name.eq_ignore_ascii_case(name))
}

fn rgb(c: [u8; 4]) -> [u8; 3] {
    [c[0], c[1], c[2]]
}

fn opaque(c: [u8; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

fn split(list: &str) -> impl Iterator<Item = String> + '_ {
    list.split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

fn card_data(card: &IdCard) -> IdCardData {
    let one_more = |i: i32| u8::try_from(i + 1).unwrap_or(0);
    let [hair, beard, moustache, face] = card.owner_indices;
    IdCardData {
        submarine_specific_id: card.submarine_specific_id,
        restrict_to_specific_submarine: card.restrict_to_specific_submarine,
        owner_name: card.owner_name.clone(),
        owner_tags: card.owner_tags.join(","),
        beard_index_plus1: one_more(beard),
        hair_index_plus1: one_more(hair),
        moustache_index_plus1: one_more(moustache),
        face_attachment_index_plus1: one_more(face),
        hair_color: rgb(card.owner_colors[0]),
        facial_hair_color: rgb(card.owner_colors[1]),
        skin_color: rgb(card.owner_colors[2]),
        owner_job_id: card.owner_job_id.clone(),
        sheet_index_x: card.owner_sheet_index[0] as u8,
        sheet_index_y: card.owner_sheet_index[1] as u8,
    }
}

fn card_of(data: &IdCardData, team: u8) -> IdCard {
    let one_less = |i: u8| i32::from(i) - 1;
    IdCard {
        team: team_of_number(team),
        submarine_specific_id: data.submarine_specific_id,
        restrict_to_specific_submarine: data.restrict_to_specific_submarine,
        owner_tags: split(&data.owner_tags).collect(),
        description: String::new(),
        owner_name: data.owner_name.clone(),
        owner_job_id: data.owner_job_id.clone(),
        owner_indices: [
            one_less(data.hair_index_plus1),
            one_less(data.beard_index_plus1),
            one_less(data.moustache_index_plus1),
            one_less(data.face_attachment_index_plus1),
        ],
        owner_colors: [data.hair_color, data.facial_hair_color, data.skin_color].map(opaque),
        owner_sheet_index: [f32::from(data.sheet_index_x), f32::from(data.sheet_index_y)],
    }
}

/// Describes an item that has just appeared; `None` if it is gone already.
#[must_use]
pub fn item_spawn(
    sim: &Simulation,
    content: &RoundContent,
    subs: &SubIds,
    id: u16,
) -> Option<ItemSpawn> {
    let item = sim.net_item(EntityId(id))?;
    let prefab = content.prefabs.items.get(item.prefab)?;
    let placement = match item.place {
        NetPlace::World {
            position,
            rotation,
            sub,
        } => ItemPlacement::World {
            pos_x: position[0],
            pos_y: position[1],
            rotation: crate::replication::wrap_angle_two_pi(rotation),
            submarine_id: subs.id(sub),
        },
        NetPlace::Inventory {
            owner,
            component,
            slot,
        } => ItemPlacement::Inventory {
            inventory_id: owner.0,
            container_index: u8::try_from(component).unwrap_or(0),
            slot_index: slot.and_then(|s| u8::try_from(s).ok()).unwrap_or(NO_SLOT),
        },
    };
    let changed_tags = item.tags.as_ref().map(|tags| {
        let without = |a: &[String], b: &[String]| {
            a.iter()
                .filter(|t| !b.iter().any(|u| u.eq_ignore_ascii_case(t)))
                .cloned()
                .collect::<Vec<_>>()
                .join(",")
        };
        (without(tags, &prefab.tags), without(&prefab.tags, tags))
    });
    let has_card = has_component(prefab, "idcard");
    Some(ItemSpawn {
        prefab_original_name: prefab.name.clone(),
        prefab_identifier: prefab.identifier.clone(),
        description: None,
        entity_id: id,
        placement,
        on_inserted_effects_applied_on_previous_round: false,
        body_type: if sim.physics().body(EntityId(id)).is_some() || prefab.body.is_some() {
            DYNAMIC
        } else {
            0
        },
        spawned_in_non_player_outpost_or_submarine: !item.allow_stealing,
        allow_stealing: item.allow_stealing,
        allow_selling_when_spawned_in_current_outpost: true,
        quality: Int(item.quality.clamp(0, 3)),
        team_id: item.card.as_ref().map_or_else(
            || {
                if has_component(prefab, RADIO) {
                    owner_team(sim, EntityId(id))
                } else {
                    0
                }
            },
            |c| team_number(c.team),
        ),
        id_card: has_card.then(|| card_data(&item.card.clone().unwrap_or_default())),
        changed_tags,
        written_name: has_component(prefab, "nametag").then(String::new),
    })
}

/// The team of whoever carries an item, for its radio.
fn owner_team(sim: &Simulation, item: EntityId) -> u8 {
    let holder = sim.inventories().and_then(|s| {
        let inv = s.owning_character_inventory(item)?;
        s.get(inv)?.owner_character()
    });
    holder
        .and_then(|c| sim.net_character(c))
        .map_or(1, |c| team_number(c.team))
}

/// Creates an item from its record.
pub fn spawn_item(
    sim: &mut Simulation,
    content: &RoundContent,
    subs: &SubIds,
    spawn: &ItemSpawn,
) -> bool {
    let Some(prefab) = content
        .prefabs
        .find_item_for_sub(&spawn.prefab_identifier, &spawn.prefab_original_name)
    else {
        tracing::warn!("no item \"{}\"", spawn.prefab_identifier);
        return false;
    };
    let tags = spawn.changed_tags.as_ref().map(|(added, removed)| {
        let removed: Vec<String> = split(removed).collect();
        let mut tags: Vec<String> = content.prefabs.items[prefab]
            .tags
            .iter()
            .filter(|t| !removed.iter().any(|r| r.eq_ignore_ascii_case(t)))
            .cloned()
            .collect();
        tags.extend(split(added));
        tags
    });
    let place = match spawn.placement {
        ItemPlacement::World {
            pos_x,
            pos_y,
            rotation,
            submarine_id,
        } => NetPlace::World {
            position: [pos_x, pos_y],
            rotation,
            sub: subs.index(submarine_id),
        },
        ItemPlacement::Inventory {
            inventory_id,
            container_index,
            slot_index,
        } => NetPlace::Inventory {
            owner: EntityId(inventory_id),
            component: usize::from(container_index),
            slot: (slot_index != NO_SLOT).then_some(usize::from(slot_index)),
        },
    };
    let made = sim.net_spawn_item(&NetItem {
        id: EntityId(spawn.entity_id),
        prefab,
        place,
        quality: spawn.quality.0,
        allow_stealing: spawn.allow_stealing,
        tags,
        card: spawn.id_card.as_ref().map(|d| card_of(d, spawn.team_id)),
    });
    if made && sim.duel().is_some() && has_component(&content.prefabs.items[prefab], RADIO) {
        sim.set_radio_team(EntityId(spawn.entity_id), team_of_number(spawn.team_id));
    }
    made
}

/// Describes a character that has just appeared; `owner` is the client that controls it.
#[must_use]
pub fn character_spawn(sim: &Simulation, id: u16, owner: Option<u8>) -> Option<CharacterSpawn> {
    let c = sim.net_character(EntityId(id))?;
    let purse = sim.purse(c.id);
    let person = c.info.as_ref().map(|info| {
        Box::new(SpawnedPerson {
            owner,
            health_multiplier: sim
                .character_health(c.id)
                .map_or(1.0, |h| h.prefab_health_multiplier),
            balance: purse.money,
            reward_share: Int(purse.salary),
            team: team_number(c.team),
            ai: owner.is_none(),
            info_species: info.species.clone(),
            info: info_state(info),
            outpost_npc: sim.outpost_npc(c.id).is_some(),
            interaction: 0,
            merchant: None,
            faction: String::new(),
            orders: Vec::new(),
        })
    });
    Some(CharacterSpawn {
        entity_id: id,
        species_name: c.species.clone(),
        seed: c.seed.clone(),
        position: c.position,
        enabled: sim.character(c.id).is_some_and(|(ch, _)| ch.enabled),
        disabled_by_event: false,
        is_loaded_from_save: false,
        person,
        status: status_state(sim, id),
    })
}

/// Creates a character from its record.
pub fn spawn_character(sim: &mut Simulation, content: &RoundContent, spawn: &CharacterSpawn) {
    let id = EntityId(spawn.entity_id);
    let person = spawn.person.as_deref();
    let info = person.map(|p| info_of_state(content, &p.info_species, &p.info));
    let made = sim.net_spawn_character(
        &content.characters,
        &NetCharacter {
            id,
            species: spawn.species_name.clone(),
            seed: spawn.seed.clone(),
            position: spawn.position,
            team: person.map_or(abyssal_content::jobs::Team::None, |p| {
                team_of_number(p.team)
            }),
            info,
        },
    );
    if let Err(e) = made {
        tracing::warn!("the server's character {}: {e}", spawn.entity_id);
        return;
    }
    if let Some(health) = sim.character_health_mut(id) {
        health.told_when_dead = true;
        if let Some(p) = person {
            health.prefab_health_multiplier = p.health_multiplier;
        }
    }
    if let Some(p) = person {
        let purse = Purse {
            money: p.balance,
            salary: p.reward_share.0,
        };
        sim.set_purse(id, purse);
    }
    sim.set_character_enabled(id, spawn.enabled);
    if let Some(status) = &spawn.status {
        apply_status(sim, spawn.entity_id, status);
    }
    if joins_crew(sim, id) {
        sim.add_to_crew(id);
    }
}
