// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The entity-spawner event body: the entities the server creates and removes at runtime.
//!
//! Rules: docs/specs/net-entity-events.md §3.
//!
//! The spawner is the reserved singleton entity `0xFFFF` (`EntityId::SPAWNER` in `abyssal-sim`);
//! decoding its events in id order gives the `entity id -> kind (+ prefab)` map that every other
//! entity's event body is dispatched by (§2, §6).

use std::f32::consts::TAU;

use crate::bitstream::{BitReader, BitWriter};
use crate::character_events::{CharacterInfoState, INTERACTION_STORE, StatusState};
use crate::codec::{
    Codec, Int, ReadCodec, Wire, WriteCodec, list_u8, read_wire, wire_struct, write_wire,
};
use crate::error::{NetError, NetResult};

/// The reserved entity id of the spawner singleton (`net-entity-events.md` §2). Matches
/// `abyssal_sim::EntityId::SPAWNER`; kept here so `abyssal-net` needs no dependency on it to
/// recognise a spawner event.
pub const SPAWNER_ENTITY_ID: u16 = 65535;

/// What the spawner creates (`net-entity-events.md` §3): the `spawnableType` byte of a spawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnableType {
    /// An item.
    Item,
    /// A character (player, NPC or creature).
    Character,
}

impl SpawnableType {
    /// The wire byte of this type.
    pub fn to_byte(self) -> u8 {
        match self {
            SpawnableType::Item => 0,
            SpawnableType::Character => 1,
        }
    }

    /// The type for a wire byte, or [`NetError::Malformed`] for an unknown one.
    pub fn from_byte(b: u8) -> NetResult<Self> {
        match b {
            0 => Ok(SpawnableType::Item),
            1 => Ok(SpawnableType::Character),
            other => Err(NetError::Malformed(format!(
                "unknown spawnableType {other}"
            ))),
        }
    }
}

/// Where a spawned item is placed (`net-entity-events.md` §3.1): loose in the world, or inside
/// another entity's inventory.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemPlacement {
    /// Loose in the world (`inventoryId == 0`).
    World {
        /// World x (metres).
        pos_x: f32,
        /// World y (metres).
        pos_y: f32,
        /// Facing, `0 .. 2π`, quantized to 8 bits.
        rotation: f32,
        /// The submarine the position is relative to (`0` = none).
        submarine_id: u16,
    },
    /// Inside another entity's inventory (`inventoryId > 0`).
    Inventory {
        /// The owner entity whose inventory holds the item.
        inventory_id: u16,
        /// Which `ItemContainer` component on the owner.
        container_index: u8,
        /// The slot within that container (`255` = none).
        slot_index: u8,
    },
}

impl Default for ItemPlacement {
    fn default() -> Self {
        Self::World {
            pos_x: 0.0,
            pos_y: 0.0,
            rotation: 0.0,
            submarine_id: 0,
        }
    }
}

impl Wire for ItemPlacement {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut owner = match self {
            Self::World { .. } => 0,
            Self::Inventory { inventory_id, .. } => *inventory_id,
        };
        c.u16(&mut owner)?;
        if C::READING && owner != 0 {
            *self = Self::Inventory {
                inventory_id: owner,
                container_index: 0,
                slot_index: 0,
            };
        }
        match self {
            Self::World {
                pos_x,
                pos_y,
                rotation,
                submarine_id,
            } => {
                c.f32(pos_x)?;
                c.f32(pos_y)?;
                c.ranged_f32(rotation, 0.0, TAU, 8)?;
                c.u16(submarine_id)
            }
            Self::Inventory {
                container_index,
                slot_index,
                ..
            } => {
                c.u8(container_index)?;
                c.u8(slot_index)
            }
        }
    }
}

wire_struct! {
    /// The ID-card block of an item spawn (`net-entity-events.md` §3.1), present when the item carries
    /// identity data. The `*_index_plus1` fields are the original's "index + 1" encoding (`0` = none).
    pub struct IdCardData {
        /// Id of the submarine this card is tied to.
        pub submarine_specific_id: i32,
        /// Whether the card only works on its specific submarine.
        pub restrict_to_specific_submarine: bool,
        /// Card owner's name.
        pub owner_name: String,
        /// Card owner's tags (comma-joined).
        pub owner_tags: String,
        /// Beard index + 1 (`0` = none).
        pub beard_index_plus1: u8,
        /// Hair index + 1.
        pub hair_index_plus1: u8,
        /// Moustache index + 1.
        pub moustache_index_plus1: u8,
        /// Face-attachment index + 1.
        pub face_attachment_index_plus1: u8,
        /// Hair colour (R, G, B).
        pub hair_color: [u8; 3],
        /// Facial-hair colour (R, G, B).
        pub facial_hair_color: [u8; 3],
        /// Skin colour (R, G, B).
        pub skin_color: [u8; 3],
        /// Owner's job identifier.
        pub owner_job_id: String,
        /// Portrait sheet column.
        pub sheet_index_x: u8,
        /// Portrait sheet row.
        pub sheet_index_y: u8,
    }
}

wire_struct! {
    /// A spawned item (`net-entity-events.md` §3.1). Fully specified, so it round-trips.
    pub struct ItemSpawn {
        /// The prefab's original (English) name.
        pub prefab_original_name: String,
        /// The prefab identifier; with the name, identifies the prefab.
        pub prefab_identifier: String,
        /// A non-default description, if the item carries one.
        pub description: Option<String>,
        /// The new item's entity id.
        pub entity_id: u16,
        /// Where the item is placed.
        pub placement: ItemPlacement,
        /// Whether on-inserted status effects were applied on the previous round.
        pub on_inserted_effects_applied_on_previous_round: bool,
        /// Physics body type (`0` = no body).
        pub body_type: u8,
        /// Whether it spawned in a non-player outpost or submarine.
        pub spawned_in_non_player_outpost_or_submarine: bool,
        /// Whether it may be stolen.
        pub allow_stealing: bool,
        /// Whether it may be sold if spawned in the current outpost.
        pub allow_selling_when_spawned_in_current_outpost: bool,
        /// Item quality, `0 .. 3`.
        pub quality: Int<0, 3>,
        /// Team id.
        pub team_id: u8,
        /// Identity data, when the item is an ID card.
        pub id_card: Option<IdCardData>,
        /// Added and removed tags (comma-joined), when the tags changed from the prefab's.
        pub changed_tags: Option<(String, String)>,
        /// A written name (e.g. on a tag), if any.
        pub written_name: Option<String>,
    }
}

/// An order a spawned character already has.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpawnedOrder {
    /// The order prefab's uint identifier.
    pub order: u32,
    /// Its target entity (0 = none).
    pub target: u16,
    /// Who gave it.
    pub giver: Option<u16>,
    /// The index of its option.
    pub option: u8,
    /// Its priority.
    pub priority: u8,
    /// A position as the target: x, y and the hull (0 = none).
    pub position: Option<OrderPosition>,
}

wire_struct! {
    /// A position an order points at.
    pub struct OrderPosition {
        /// World position (px).
        pub at: [f32; 2],
        /// The hull (0 = none).
        pub hull: u16,
    }
}

impl Wire for SpawnedOrder {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.u32(&mut self.order)?;
        c.u16(&mut self.target)?;
        self.giver.code(c)?;
        c.u8(&mut self.option)?;
        c.u8(&mut self.priority)?;
        self.position.code(c)
    }
}

/// What a character with a `CharacterInfo` (every human) has besides.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpawnedPerson {
    /// The session id of the client that controls it (0 = the host's own character).
    pub owner: Option<u8>,
    /// The health multiplier of its NPC prefab.
    pub health_multiplier: f32,
    /// Money.
    pub balance: i32,
    /// Its share of mission rewards in percent.
    pub reward_share: Int<0, 100>,
    /// The team.
    pub team: u8,
    /// Controlled by AI.
    pub ai: bool,
    /// The species of the info.
    pub info_species: String,
    /// The info.
    pub info: CharacterInfoState,
    /// It belongs to the start outpost.
    pub outpost_npc: bool,
    /// The campaign interaction it offers.
    pub interaction: u8,
    /// The merchant, if it keeps a store.
    pub merchant: Option<String>,
    /// Its faction.
    pub faction: String,
    /// Its orders.
    pub orders: Vec<SpawnedOrder>,
}

impl Wire for SpawnedPerson {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        self.owner.code(c)?;
        c.f32(&mut self.health_multiplier)?;
        c.i32(&mut self.balance)?;
        self.reward_share.code(c)?;
        c.u8(&mut self.team)?;
        c.bool(&mut self.ai)?;
        c.string(&mut self.info_species)?;
        self.info.code(c)?;
        c.bool(&mut self.outpost_npc)?;
        c.u8(&mut self.interaction)?;
        if self.interaction == INTERACTION_STORE {
            c.string(self.merchant.get_or_insert_default())?;
        }
        c.string(&mut self.faction)?;
        list_u8(&mut self.orders, 66, c)
    }
}

/// A spawned character (`net-entity-events.md` §3.2).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CharacterSpawn {
    /// The new character's entity id.
    pub entity_id: u16,
    /// The species identifier (the character prefab), e.g. `human`, `crawler`.
    pub species_name: String,
    /// The generation seed.
    pub seed: String,
    /// World position (px).
    pub position: [f32; 2],
    /// Whether the character is enabled.
    pub enabled: bool,
    /// Whether an event disabled it.
    pub disabled_by_event: bool,
    /// Whether it was loaded from a save.
    pub is_loaded_from_save: bool,
    /// Its person; `None` for a creature.
    pub person: Option<Box<SpawnedPerson>>,
    /// Its health, unless the message got too long for it.
    pub status: Option<StatusState>,
}

/// The number of limb healths of a species with a seed: the width of the limb index in the health
/// block depends on it.
pub type LimbHealths<'a> = &'a dyn Fn(&str, &str) -> i32;

impl CharacterSpawn {
    pub(crate) fn code<C: Codec>(
        &mut self,
        limb_healths: LimbHealths<'_>,
        c: &mut C,
    ) -> NetResult<()> {
        // The flag says "has no info".
        let mut creature = self.person.is_none();
        c.bool(&mut creature)?;
        c.u16(&mut self.entity_id)?;
        c.string(&mut self.species_name)?;
        c.string(&mut self.seed)?;
        self.position.code(c)?;
        c.bool(&mut self.enabled)?;
        c.bool(&mut self.disabled_by_event)?;
        c.bool(&mut self.is_loaded_from_save)?;
        if C::READING {
            self.person = (!creature).then(Box::default);
        }
        if let Some(person) = &mut self.person {
            person.code(c)?;
        }
        let mut has_status = self.status.is_some();
        c.bool(&mut has_status)?;
        if C::READING {
            self.status = has_status.then(StatusState::default);
        }
        match &mut self.status {
            Some(status) => status.code(limb_healths(&self.species_name, &self.seed), c),
            None => Ok(()),
        }
    }
}

/// A single spawner event body (`net-entity-events.md` §3).
#[derive(Debug, Clone, PartialEq)]
pub enum SpawnerEvent {
    /// An entity was removed.
    Remove {
        /// The entity to remove.
        entity_id: u16,
    },
    /// An item was spawned (fully decoded). Boxed: this variant is far larger than the others.
    SpawnItem(Box<ItemSpawn>),
    /// A character was spawned.
    SpawnCharacter(Box<CharacterSpawn>),
}

impl SpawnerEvent {
    /// Reads one spawner event from the start of an event body.
    pub fn read(limb_healths: LimbHealths<'_>, r: &mut BitReader) -> NetResult<Self> {
        let is_remove = r.read_bool()?;
        if is_remove {
            return Ok(SpawnerEvent::Remove {
                entity_id: r.read_u16()?,
            });
        }
        Ok(match SpawnableType::from_byte(r.read_byte()?)? {
            SpawnableType::Item => SpawnerEvent::SpawnItem(Box::new(read_wire(r)?)),
            SpawnableType::Character => {
                let mut character = Box::<CharacterSpawn>::default();
                character.code(limb_healths, &mut ReadCodec(r))?;
                SpawnerEvent::SpawnCharacter(character)
            }
        })
    }

    /// Writes a spawner event.
    pub fn write(&self, limb_healths: LimbHealths<'_>, w: &mut BitWriter) -> NetResult<()> {
        match self {
            SpawnerEvent::Remove { entity_id } => {
                w.write_bool(true);
                w.write_u16(*entity_id);
            }
            SpawnerEvent::SpawnItem(item) => {
                w.write_bool(false);
                w.write_byte(SpawnableType::Item.to_byte());
                write_wire(&**item, w);
            }
            SpawnerEvent::SpawnCharacter(character) => {
                w.write_bool(false);
                w.write_byte(SpawnableType::Character.to_byte());
                character.clone().code(limb_healths, &mut WriteCodec(w))?;
            }
        }
        Ok(())
    }

    /// The entity id this event spawns or removes.
    pub fn entity_id(&self) -> u16 {
        match self {
            SpawnerEvent::Remove { entity_id } => *entity_id,
            SpawnerEvent::SpawnItem(item) => item.entity_id,
            SpawnerEvent::SpawnCharacter(ch) => ch.entity_id,
        }
    }

    /// The kind spawned, or `None` for a removal.
    pub fn spawned_kind(&self) -> Option<SpawnableType> {
        match self {
            SpawnerEvent::Remove { .. } => None,
            SpawnerEvent::SpawnItem(_) => Some(SpawnableType::Item),
            SpawnerEvent::SpawnCharacter(_) => Some(SpawnableType::Character),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HUMAN: fn(&str, &str) -> i32 = |_, _| 6;

    fn roundtrip(ev: &SpawnerEvent) -> SpawnerEvent {
        let mut w = BitWriter::new();
        ev.write(&HUMAN, &mut w).expect("write");
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        SpawnerEvent::read(&HUMAN, &mut r).expect("read")
    }

    #[test]
    fn a_removal_round_trips() {
        let ev = SpawnerEvent::Remove { entity_id: 4231 };
        assert_eq!(roundtrip(&ev), ev);
        assert_eq!(ev.entity_id(), 4231);
        assert_eq!(ev.spawned_kind(), None);
    }

    #[test]
    fn an_item_spawned_in_the_world_round_trips() {
        let ev = SpawnerEvent::SpawnItem(Box::new(ItemSpawn {
            prefab_original_name: "Wrench".to_owned(),
            prefab_identifier: "wrench".to_owned(),
            description: None,
            entity_id: 981,
            placement: ItemPlacement::World {
                pos_x: 1200.5,
                pos_y: -340.25,
                // 0 quantizes cleanly, so the ranged float round-trips exactly.
                rotation: 0.0,
                submarine_id: 65532,
            },
            on_inserted_effects_applied_on_previous_round: false,
            body_type: 2,
            spawned_in_non_player_outpost_or_submarine: false,
            allow_stealing: true,
            allow_selling_when_spawned_in_current_outpost: false,
            quality: Int(1),
            team_id: 1,
            id_card: None,
            changed_tags: None,
            written_name: None,
        }));
        assert_eq!(roundtrip(&ev), ev);
        assert_eq!(ev.spawned_kind(), Some(SpawnableType::Item));
    }

    #[test]
    fn an_id_card_in_an_inventory_with_tags_and_a_name_round_trips() {
        let ev = SpawnerEvent::SpawnItem(Box::new(ItemSpawn {
            prefab_original_name: "ID Card".to_owned(),
            prefab_identifier: "idcard".to_owned(),
            description: Some("a worn card".to_owned()),
            entity_id: 1042,
            placement: ItemPlacement::Inventory {
                inventory_id: 657,
                container_index: 0,
                slot_index: 255,
            },
            on_inserted_effects_applied_on_previous_round: true,
            body_type: 0,
            spawned_in_non_player_outpost_or_submarine: true,
            allow_stealing: false,
            allow_selling_when_spawned_in_current_outpost: true,
            quality: Int(0),
            team_id: 2,
            id_card: Some(IdCardData {
                submarine_specific_id: 65532,
                restrict_to_specific_submarine: true,
                owner_name: "Dana".to_owned(),
                owner_tags: "captain,human".to_owned(),
                beard_index_plus1: 0,
                hair_index_plus1: 3,
                moustache_index_plus1: 0,
                face_attachment_index_plus1: 1,
                hair_color: [10, 20, 30],
                facial_hair_color: [0, 0, 0],
                skin_color: [200, 170, 140],
                owner_job_id: "captain".to_owned(),
                sheet_index_x: 1,
                sheet_index_y: 2,
            }),
            changed_tags: Some(("mytag".to_owned(), "oldtag".to_owned())),
            written_name: Some("Dana's card".to_owned()),
        }));
        assert_eq!(roundtrip(&ev), ev);
    }

    #[test]
    fn characters_round_trip_as_creatures_and_as_people() {
        let mut character = CharacterSpawn {
            entity_id: 6083,
            species_name: "crawler".to_owned(),
            seed: "abc".to_owned(),
            position: [12.5, -3.0],
            enabled: true,
            status: Some(StatusState::default()),
            ..CharacterSpawn::default()
        };
        for _ in 0..2 {
            let event = SpawnerEvent::SpawnCharacter(Box::new(character.clone()));
            assert_eq!(roundtrip(&event), event);
            assert_eq!(event.entity_id(), 6083);
            assert_eq!(event.spawned_kind(), Some(SpawnableType::Character));
            character.person = Some(Box::new(SpawnedPerson {
                owner: Some(1),
                health_multiplier: 1.0,
                balance: 100,
                reward_share: Int(10),
                team: 1,
                info_species: "human".to_owned(),
                interaction: INTERACTION_STORE,
                merchant: Some("merchant".to_owned()),
                orders: vec![SpawnedOrder {
                    order: 3,
                    giver: Some(9),
                    position: Some(OrderPosition::default()),
                    ..SpawnedOrder::default()
                }],
                ..SpawnedPerson::default()
            }));
            character.status = None;
        }
    }

    #[test]
    fn an_unknown_spawnable_type_is_rejected() {
        let mut w = BitWriter::new();
        w.write_bool(false);
        w.write_byte(9);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert!(matches!(
            SpawnerEvent::read(&HUMAN, &mut r),
            Err(NetError::Malformed(_))
        ));
    }
}
