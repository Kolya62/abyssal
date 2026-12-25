// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Entity-replication framing: the `EntityPosition`, `EntityEvent` and `EntityEventInitial`
//! segments of an in-game update.
//!
//! Rules: `docs/specs/net-replication.md`. This is the framing only — how entity updates are
//! delimited so a reader can skip an entity or an event whose body it does not understand. The
//! per-entity position bodies and per-component event bodies are kept as opaque byte buffers here
//! and implemented incrementally. Sources: `NetEntityEventManager.cs`, `ServerEntityEventManager.cs`,
//! `ClientEntityEventManager.cs`, `GameServer.cs`/`GameClient.cs` (EntityPosition),
//! `NetworkMember.cs` (`EntityPositionHeader`).

use crate::bitstream::{BitReader, BitWriter};
use crate::campaign::update::CampaignUpdate;
use crate::error::{NetError, NetResult};
use crate::netstruct::{NetRead, NetSerialize, NetWrite, from_reader, to_bytes};

/// The entity id the original uses for "no entity" (`Entity.NullEntityID`); marks a skipped or
/// broken event in a batch.
pub const NULL_ENTITY_ID: u16 = 0;

/// The header of an [`EntityPositionUpdate`] (`EntityPositionHeader`), a `[NetworkSerialize]`
/// struct: the entity id plus enough to detect a client/server entity mismatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityPositionHeader {
    /// Whether the entity is an item (checked against the client's entity).
    pub is_item: bool,
    /// The map-entity prefab's uint identifier (0 for non-map-entities).
    pub prefab_uint_id: u32,
    /// The entity's id.
    pub entity_id: u16,
}

impl NetSerialize for EntityPositionHeader {
    fn net_write(&self, w: &mut NetWrite) {
        // Declaration order: IsItem (bit field), PrefabUintIdentifier (main), EntityId (main).
        w.write_bool(self.is_item);
        w.write_u32(self.prefab_uint_id);
        w.write_u16(self.entity_id);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            is_item: r.read_bool()?,
            prefab_uint_id: r.read_u32()?,
            entity_id: r.read_u16()?,
        })
    }
}

/// One entity's position update: a header and an opaque, length-delimited position body.
///
/// On the wire (after `start_new_segment(EntityPosition)`): pad to a byte, a var-int byte length,
/// the header and body (that many bytes), then pad to a byte. The length makes it self-delimiting,
/// so an unreadable or unknown-entity update is skipped cleanly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityPositionUpdate {
    /// The position header.
    pub header: EntityPositionHeader,
    /// The per-entity position body (opaque here; `ServerWritePosition` / `ClientReadPosition`).
    pub body: Vec<u8>,
}

impl EntityPositionUpdate {
    /// Writes the update to the message.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_pad_bits();
        let mut inner = to_bytes(&self.header);
        inner.extend_from_slice(&self.body);
        w.write_var_u32(inner.len() as u32);
        w.write_bytes(&inner);
        w.write_pad_bits();
    }

    /// Reads an update from the message.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        r.read_pad_bits();
        let length = r.read_var_u32() as usize;
        let start = r.bit_position();
        let header = from_reader::<EntityPositionHeader>(r)?;
        let consumed_bits = r.bit_position() - start;
        if !consumed_bits.is_multiple_of(8) {
            return Err(NetError::Malformed(
                "entity position header is not byte-aligned".to_owned(),
            ));
        }
        let consumed = consumed_bits / 8;
        if consumed > length {
            return Err(NetError::Malformed(
                "entity position header longer than the update".to_owned(),
            ));
        }
        let body = r.read_bytes(length - consumed)?;
        r.read_pad_bits();
        Ok(Self { header, body })
    }
}

/// One entity event: the target entity, the event's content-package hash (vanilla or a plugin's),
/// and an opaque, length-delimited body (the per-component `ServerWrite` / `ClientRead`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityEvent {
    /// The entity the event targets ([`NULL_ENTITY_ID`] for a skipped/broken event).
    pub entity_id: u16,
    /// The event's content-package hash: the vanilla hash for vanilla events, else a plugin's.
    pub type_hash: u32,
    /// The event body (opaque here).
    pub body: Vec<u8>,
}

/// A batch of consecutive entity events, as carried by an `EntityEvent` segment (and inside an
/// `EntityEventInitial` segment). Only the first event's id is on the wire; the i-th event's id is
/// `first_event_id + i`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityEventBatch {
    /// The id of the first event in the batch.
    pub first_event_id: u16,
    /// The events, in id order.
    pub events: Vec<EntityEvent>,
}

impl EntityEventBatch {
    /// The id of the event at `index` (`first_event_id + index`, 16-bit wrapping).
    #[must_use]
    pub fn event_id(&self, index: usize) -> u16 {
        self.first_event_id.wrapping_add(index as u16)
    }

    /// Writes the batch to the message (pad, first id, count, then each event).
    pub fn write(&self, w: &mut BitWriter) {
        w.write_pad_bits();
        w.write_u16(self.first_event_id);
        w.write_byte(self.events.len() as u8);
        for e in &self.events {
            w.write_u16(e.entity_id);
            w.write_u32(e.type_hash);
            w.write_var_u32(e.body.len() as u32);
            w.write_bytes(&e.body);
        }
    }

    /// Reads a batch from the message.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        r.read_pad_bits();
        let first_event_id = r.read_u16()?;
        let count = r.read_byte()?;
        let mut events = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let entity_id = r.read_u16()?;
            let type_hash = r.read_u32()?;
            let len = r.read_var_u32() as usize;
            let body = r.read_bytes(len)?;
            events.push(EntityEvent {
                entity_id,
                type_hash,
                body,
            });
        }
        Ok(Self {
            first_event_id,
            events,
        })
    }
}

/// The `EntityEventInitial` segment: a mid-round-sync header (two counters) followed by an event
/// batch. Sent to a client that is still catching up after joining mid-round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityEventInitialSegment {
    /// How many events the client has not yet received.
    pub unreceived_count: u16,
    /// The id of the first event the client has not yet received.
    pub first_new_id: u16,
    /// The event batch.
    pub batch: EntityEventBatch,
}

impl EntityEventInitialSegment {
    /// Writes the segment to the message.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_u16(self.unreceived_count);
        w.write_u16(self.first_new_id);
        self.batch.write(w);
    }

    /// Reads the segment from the message.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let unreceived_count = r.read_u16()?;
        let first_new_id = r.read_u16()?;
        let batch = EntityEventBatch::read(r)?;
        Ok(Self {
            unreceived_count,
            first_new_id,
            batch,
        })
    }
}

/// The greatest linear velocity a physics body syncs (`NetConfig.MaxPhysicsBodyVelocity`).
pub const MAX_PHYSICS_BODY_VELOCITY: f32 = 64.0;
/// The greatest angular velocity a physics body syncs (`NetConfig.MaxPhysicsBodyAngularVelocity`).
pub const MAX_PHYSICS_BODY_ANGULAR_VELOCITY: f32 = 16.0;

/// Wraps an angle into `[0, 2π)`, as the original's `MathUtils.WrapAngleTwoPi` does before sending.
#[must_use]
pub fn wrap_angle_two_pi(angle: f32) -> f32 {
    let two_pi = std::f32::consts::TAU;
    let t = angle % two_pi;
    if t < 0.0 { t + two_pi } else { t }
}

/// A physics body's networked position state (`PhysicsBody.ServerWrite` / `ClientRead`): the body of
/// a submarine's (and other physics entities') `EntityPosition` update. Position is a full `f32`;
/// rotation and velocities are quantized ranged singles and are present only when the body is awake
/// and/or not fixed-rotation, exactly as the original writes them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicsBodyState {
    /// The body's simulation-space position (full precision).
    pub sim_position: [f32; 2],
    /// Whether the body is awake (velocities follow only when awake).
    pub awake: bool,
    /// Whether the body has fixed rotation (rotation/angular velocity omitted when it does).
    pub fixed_rotation: bool,
    /// The rotation in `[0, 2π)`, sent in 8 bits; meaningful only when not fixed-rotation.
    pub rotation: f32,
    /// The linear velocity, each component 12 bits over `±MAX_PHYSICS_BODY_VELOCITY`; only when awake.
    pub linear_velocity: [f32; 2],
    /// The angular velocity, 8 bits over `±MAX_PHYSICS_BODY_ANGULAR_VELOCITY`; only when awake and
    /// not fixed-rotation.
    pub angular_velocity: f32,
}

impl PhysicsBodyState {
    /// Writes the state to the message, matching `PhysicsBody.ServerWrite` (ends byte-aligned).
    pub fn write(&self, w: &mut BitWriter) {
        let max_vel = MAX_PHYSICS_BODY_VELOCITY;
        let max_ang = MAX_PHYSICS_BODY_ANGULAR_VELOCITY;
        w.write_f32(self.sim_position[0]);
        w.write_f32(self.sim_position[1]);
        w.write_bool(self.awake);
        w.write_bool(self.fixed_rotation);
        if !self.fixed_rotation {
            w.write_ranged_f32(
                wrap_angle_two_pi(self.rotation),
                0.0,
                std::f32::consts::TAU,
                8,
            );
        }
        if self.awake {
            w.write_ranged_f32(
                self.linear_velocity[0].clamp(-max_vel, max_vel),
                -max_vel,
                max_vel,
                12,
            );
            w.write_ranged_f32(
                self.linear_velocity[1].clamp(-max_vel, max_vel),
                -max_vel,
                max_vel,
                12,
            );
            if !self.fixed_rotation {
                w.write_ranged_f32(
                    self.angular_velocity.clamp(-max_ang, max_ang),
                    -max_ang,
                    max_ang,
                    8,
                );
            }
        }
        w.write_pad_bits();
    }

    /// Reads the state from the message.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let max_vel = MAX_PHYSICS_BODY_VELOCITY;
        let max_ang = MAX_PHYSICS_BODY_ANGULAR_VELOCITY;
        let sim_position = [r.read_f32()?, r.read_f32()?];
        let awake = r.read_bool()?;
        let fixed_rotation = r.read_bool()?;
        let rotation = if fixed_rotation {
            0.0
        } else {
            r.read_ranged_f32(0.0, std::f32::consts::TAU, 8)?
        };
        let mut linear_velocity = [0.0f32; 2];
        let mut angular_velocity = 0.0f32;
        if awake {
            linear_velocity = [
                r.read_ranged_f32(-max_vel, max_vel, 12)?,
                r.read_ranged_f32(-max_vel, max_vel, 12)?,
            ];
            if !fixed_rotation {
                angular_velocity = r.read_ranged_f32(-max_ang, max_ang, 8)?;
            }
        }
        r.read_pad_bits();
        Ok(Self {
            sim_position,
            awake,
            fixed_rotation,
            rotation,
            linear_velocity,
            angular_velocity,
        })
    }
}

/// The greatest character target-movement speed synced, each component 12 bits (`Ragdoll.MAX_SPEED`).
pub const MAX_CHARACTER_SPEED: f32 = 20.0;

/// The input part of a character position update: either the recipient's own character (just a
/// network-update id) or another character (input flags + cursor + facing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterInputState {
    /// The update is for the recipient's own character; carries the acknowledged input id.
    Own {
        /// The server's acknowledged client input id.
        last_update_id: u16,
    },
    /// The update is for another character; carries its current input.
    Remote {
        /// Aim key held.
        aiming: bool,
        /// Shoot key held.
        shoot: bool,
        /// Use key held.
        use_tool: bool,
        /// Crouching (humanoid) or swimming in reverse (fish). Present only for humanoid/fish
        /// controllers, which is every normal character.
        crouch_or_reverse: bool,
        /// Attack key held.
        attack: bool,
        /// Cursor angle, `u16` = `65535 * atan2(dy,dx) / 2π`.
        cursor_angle: u16,
        /// Ragdolled, stunned, dead or incapacitated.
        incapacitated: bool,
        /// Facing right (`Dir > 0`).
        facing_right: bool,
    },
}

/// What a character has selected (another character and/or items), in a position update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterSelection {
    /// The selected character's id ([`NULL_ENTITY_ID`] if none).
    pub character_id: u16,
    /// The selected item's id.
    pub item_id: u16,
    /// The selected secondary item's id.
    pub secondary_item_id: u16,
    /// Whether the character is performing CPR; present only when a character is selected.
    pub cpr: Option<bool>,
}

/// A character's networked position body (`Character.ServerWritePosition`), up to the optional
/// health-status block. When `has_status` is true, a `WriteStatus` block follows that this type does
/// not yet model (that is a separate body); such updates are framed but not byte-reproduced here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterPositionBody {
    /// The input part (own character vs another).
    pub input: CharacterInputState,
    /// The selection block, if the character has selected a character/item.
    pub selection: Option<CharacterSelection>,
    /// The collider's simulation-space position (full precision).
    pub sim_position: [f32; 2],
    /// The collider's linear velocity (full precision, clamped to ±64).
    pub linear_velocity: [f32; 2],
    /// The target movement, each component 12 bits over ±20.
    pub target_movement: [f32; 2],
    /// `Some((rotation, angular_velocity))` when the collider is not fixed-rotation; `None` when it
    /// is (both full `f32`).
    pub collider_rotation: Option<(f32, f32)>,
    /// Whether the collider ignores platforms.
    pub ignore_platforms: bool,
    /// Whether a health-status block follows (not modelled here yet).
    pub has_status: bool,
}

impl CharacterPositionBody {
    /// Writes the body up to the status flag (the status block, when `has_status`, is not written).
    pub fn write(&self, w: &mut BitWriter) {
        match self.input {
            CharacterInputState::Own { last_update_id } => {
                w.write_bool(true);
                w.write_u16(last_update_id);
            }
            CharacterInputState::Remote {
                aiming,
                shoot,
                use_tool,
                crouch_or_reverse,
                attack,
                cursor_angle,
                incapacitated,
                facing_right,
            } => {
                w.write_bool(false);
                w.write_bool(aiming);
                w.write_bool(shoot);
                w.write_bool(use_tool);
                w.write_bool(crouch_or_reverse);
                w.write_bool(attack);
                w.write_u16(cursor_angle);
                w.write_bool(incapacitated);
                w.write_bool(facing_right);
            }
        }
        match self.selection {
            Some(s) => {
                w.write_bool(true);
                w.write_u16(s.character_id);
                w.write_u16(s.item_id);
                w.write_u16(s.secondary_item_id);
                if s.character_id != NULL_ENTITY_ID {
                    w.write_bool(s.cpr.unwrap_or(false));
                }
            }
            None => w.write_bool(false),
        }
        w.write_f32(self.sim_position[0]);
        w.write_f32(self.sim_position[1]);
        w.write_f32(self.linear_velocity[0]);
        w.write_f32(self.linear_velocity[1]);
        let m = MAX_CHARACTER_SPEED;
        w.write_ranged_f32(self.target_movement[0].clamp(-m, m), -m, m, 12);
        w.write_ranged_f32(self.target_movement[1].clamp(-m, m), -m, m, 12);
        w.write_bool(self.collider_rotation.is_none()); // fixed_rotation
        if let Some((rotation, angular_velocity)) = self.collider_rotation {
            w.write_f32(rotation);
            w.write_f32(angular_velocity);
        }
        w.write_bool(self.ignore_platforms);
        w.write_bool(self.has_status);
    }

    /// Reads the body up to the status flag. Stops at `has_status` (the status block, when present,
    /// is left unread — that is a separate body).
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let input = if r.read_bool()? {
            CharacterInputState::Own {
                last_update_id: r.read_u16()?,
            }
        } else {
            CharacterInputState::Remote {
                aiming: r.read_bool()?,
                shoot: r.read_bool()?,
                use_tool: r.read_bool()?,
                crouch_or_reverse: r.read_bool()?,
                attack: r.read_bool()?,
                cursor_angle: r.read_u16()?,
                incapacitated: r.read_bool()?,
                facing_right: r.read_bool()?,
            }
        };
        let selection = if r.read_bool()? {
            let character_id = r.read_u16()?;
            let item_id = r.read_u16()?;
            let secondary_item_id = r.read_u16()?;
            let cpr = if character_id != NULL_ENTITY_ID {
                Some(r.read_bool()?)
            } else {
                None
            };
            Some(CharacterSelection {
                character_id,
                item_id,
                secondary_item_id,
                cpr,
            })
        } else {
            None
        };
        let sim_position = [r.read_f32()?, r.read_f32()?];
        let linear_velocity = [r.read_f32()?, r.read_f32()?];
        let m = MAX_CHARACTER_SPEED;
        let target_movement = [r.read_ranged_f32(-m, m, 12)?, r.read_ranged_f32(-m, m, 12)?];
        let fixed_rotation = r.read_bool()?;
        let collider_rotation = if fixed_rotation {
            None
        } else {
            Some((r.read_f32()?, r.read_f32()?))
        };
        let ignore_platforms = r.read_bool()?;
        let has_status = r.read_bool()?;
        Ok(Self {
            input,
            selection,
            sim_position,
            linear_velocity,
            target_movement,
            collider_rotation,
            ignore_platforms,
            has_status,
        })
    }
}

/// The `InputNetFlags` bits that cause an input to carry an `interact` entity id (`Select`,
/// `Use`, `Health`, `Grab`, `Deselect`).
const INPUT_FLAGS_WITH_INTERACT: u16 = 0x80 | 0x100 | 0x1000 | 0x2000 | 0x4000;

/// One queued input frame in a [`CharacterInputSegment`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientCharacterInput {
    /// The `InputNetFlags` bit set (16-bit ranged `0..=0xFFFF`).
    pub states: u16,
    /// The aim angle (`u16`, `65535 * atan2(dy,dx) / 2π`).
    pub aim: u16,
    /// The interacted entity id; present only when `states` has a select/use/health/grab/deselect
    /// flag.
    pub interact: Option<u16>,
}

/// The client → server `CharacterInput` segment: the controlled character's queued inputs
/// (`Character.ClientWriteInput`). Up to 60 input frames, newest-first, each a flag set, an aim
/// angle, and an optional interacted entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterInputSegment {
    /// The id of the latest input the client has sent.
    pub last_network_update_id: u16,
    /// The queued input frames (at most 60).
    pub inputs: Vec<ClientCharacterInput>,
}

impl CharacterInputSegment {
    /// Writes the segment content (after `start_new_segment(CharacterInput)`).
    pub fn write(&self, w: &mut BitWriter) {
        w.write_u16(self.last_network_update_id);
        w.write_byte(self.inputs.len() as u8);
        for inp in &self.inputs {
            w.write_ranged_i32(i32::from(inp.states), 0, 0xFFFF);
            w.write_u16(inp.aim);
            if inp.states & INPUT_FLAGS_WITH_INTERACT != 0 {
                w.write_u16(inp.interact.unwrap_or(0));
            }
        }
    }

    /// Reads the segment content.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let last_network_update_id = r.read_u16()?;
        let count = r.read_byte()?;
        let mut inputs = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let states = r.read_ranged_i32(0, 0xFFFF)? as u16;
            let aim = r.read_u16()?;
            let interact = if states & INPUT_FLAGS_WITH_INTERACT != 0 {
                Some(r.read_u16()?)
            } else {
                None
            };
            inputs.push(ClientCharacterInput {
                states,
                aim,
                interact,
            });
        }
        Ok(Self {
            last_network_update_id,
            inputs,
        })
    }
}

/// The client → server `SpectatingPos` segment: a spectating client's camera position
/// (`Camera.ClientWrite`), two full `f32`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpectatingPos {
    /// The spectator camera's world position.
    pub position: [f32; 2],
}

impl SpectatingPos {
    /// Writes the segment content.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_f32(self.position[0]);
        w.write_f32(self.position[1]);
    }

    /// Reads the segment content.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        Ok(Self {
            position: [r.read_f32()?, r.read_f32()?],
        })
    }
}

/// Number of `MultiPlayerCampaign.NetFlags` values (one per-flag update id in a campaign sync).
pub const CAMPAIGN_NET_FLAG_COUNT: usize = 10;

/// The campaign part of a client's in-game `SyncIds`: the ids the client acknowledges. Present only
/// in a campaign (a non-zero `last_save_id`); bounded (not the campaign state itself).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientCampaignSync {
    /// The last campaign-save id the client has (non-zero).
    pub last_save_id: u16,
    /// The campaign id.
    pub campaign_id: u8,
    /// The per-`NetFlags` acknowledged update ids.
    pub flag_update_ids: [u16; CAMPAIGN_NET_FLAG_COUNT],
    /// Whether the client discarded its campaign character.
    pub character_discarded: bool,
}

impl ClientCampaignSync {
    /// Writes the client campaign-ack block: a non-zero save id, campaign id, the per-`NetFlags`
    /// update ids, and the character-discarded flag. `None` writes a single zero save id.
    pub fn write_block(w: &mut BitWriter, campaign: &Option<ClientCampaignSync>) {
        match campaign {
            Some(c) => {
                w.write_u16(c.last_save_id);
                w.write_byte(c.campaign_id);
                for id in c.flag_update_ids {
                    w.write_u16(id);
                }
                w.write_bool(c.character_discarded);
            }
            None => w.write_u16(0),
        }
    }

    /// Reads the client campaign-ack block (a zero save id means `None`).
    pub fn read_block(r: &mut BitReader) -> NetResult<Option<ClientCampaignSync>> {
        let last_save_id = r.read_u16()?;
        if last_save_id == 0 {
            return Ok(None);
        }
        let campaign_id = r.read_byte()?;
        let mut flag_update_ids = [0u16; CAMPAIGN_NET_FLAG_COUNT];
        for id in &mut flag_update_ids {
            *id = r.read_u16()?;
        }
        Ok(Some(ClientCampaignSync {
            last_save_id,
            campaign_id,
            flag_update_ids,
            character_discarded: r.read_bool()?,
        }))
    }
}

/// The client → server in-game `SyncIds` segment (`GameClient.SendIngameUpdate`). Fully bounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientIngameSyncIds {
    /// The last chat-message id the client has.
    pub chat_last_id: u16,
    /// The last entity-event id the client has received.
    pub entity_event_last_received_id: u16,
    /// The last client-list update id the client has.
    pub last_client_list_update_id: u16,
    /// The campaign ack ids, if in a campaign (a zero save id on the wire means none).
    pub campaign: Option<ClientCampaignSync>,
}

impl ClientIngameSyncIds {
    /// Writes the segment content.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_u16(self.chat_last_id);
        w.write_u16(self.entity_event_last_received_id);
        w.write_u16(self.last_client_list_update_id);
        match &self.campaign {
            Some(c) => {
                w.write_u16(c.last_save_id);
                w.write_byte(c.campaign_id);
                for id in c.flag_update_ids {
                    w.write_u16(id);
                }
                w.write_bool(c.character_discarded);
            }
            None => w.write_u16(0),
        }
    }

    /// Reads the segment content.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let chat_last_id = r.read_u16()?;
        let entity_event_last_received_id = r.read_u16()?;
        let last_client_list_update_id = r.read_u16()?;
        let last_save_id = r.read_u16()?;
        let campaign = if last_save_id == 0 {
            None
        } else {
            let campaign_id = r.read_byte()?;
            let mut flag_update_ids = [0u16; CAMPAIGN_NET_FLAG_COUNT];
            for id in &mut flag_update_ids {
                *id = r.read_u16()?;
            }
            Some(ClientCampaignSync {
                last_save_id,
                campaign_id,
                flag_update_ids,
                character_discarded: r.read_bool()?,
            })
        };
        Ok(Self {
            chat_last_id,
            entity_event_last_received_id,
            last_client_list_update_id,
            campaign,
        })
    }
}

/// The server → client in-game `SyncIds` segment (`GameServer`/`GameClient.ReadIngameUpdate`). The
/// campaign block behind it begins at a byte's start (`docs/specs/net-campaign.md` §3).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServerIngameSyncIds {
    /// The last chat-message id the server has processed from this client.
    pub last_sent_chat_msg_id: u16,
    /// The last entity-event id the server has sent this client.
    pub last_sent_entity_event_id: u16,
    /// The campaign, while one is played.
    pub campaign: Option<Box<CampaignUpdate>>,
}

impl ServerIngameSyncIds {
    /// Writes the segment content.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_u16(self.last_sent_chat_msg_id);
        w.write_u16(self.last_sent_entity_event_id);
        CampaignUpdate::write_optional(self.campaign.as_deref(), w);
    }

    /// Reads the segment content.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let last_sent_chat_msg_id = r.read_u16()?;
        let last_sent_entity_event_id = r.read_u16()?;
        Ok(Self {
            last_sent_chat_msg_id,
            last_sent_entity_event_id,
            campaign: CampaignUpdate::read_optional(r)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_update_round_trips_in_an_unaligned_context() {
        let update = EntityPositionUpdate {
            header: EntityPositionHeader {
                is_item: true,
                prefab_uint_id: 0xDEAD_BEEF,
                entity_id: 0x2041,
            },
            body: vec![1, 2, 3, 4, 5, 6, 7],
        };
        let mut w = BitWriter::new();
        // Deliberately start non-byte-aligned; the update's own pad must realign.
        w.write_bool(true);
        update.write(&mut w);
        let bytes = w.finish();

        let mut r = BitReader::new(&bytes);
        assert!(r.read_bool().unwrap());
        assert_eq!(EntityPositionUpdate::read(&mut r).unwrap(), update);
    }

    #[test]
    fn position_update_with_empty_body_round_trips() {
        let update = EntityPositionUpdate {
            header: EntityPositionHeader {
                is_item: false,
                prefab_uint_id: 0,
                entity_id: 7,
            },
            body: Vec::new(),
        };
        let mut w = BitWriter::new();
        update.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(EntityPositionUpdate::read(&mut r).unwrap(), update);
    }

    #[test]
    fn event_batch_round_trips_and_derives_ids() {
        let batch = EntityEventBatch {
            first_event_id: 0xFFFE, // wraps across the 16-bit boundary
            events: vec![
                EntityEvent {
                    entity_id: 100,
                    type_hash: 0x1111_2222,
                    body: vec![0xAA, 0xBB],
                },
                EntityEvent {
                    entity_id: NULL_ENTITY_ID,
                    type_hash: 0x3333_4444,
                    body: Vec::new(), // a skipped/broken event
                },
                EntityEvent {
                    entity_id: 101,
                    type_hash: 0x1111_2222,
                    body: (0u8..200).collect(), // multi-byte var-int length
                },
            ],
        };
        let mut w = BitWriter::new();
        batch.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        let got = EntityEventBatch::read(&mut r).unwrap();
        assert_eq!(got, batch);
        // Ids are first_event_id + index, wrapping.
        assert_eq!(got.event_id(0), 0xFFFE);
        assert_eq!(got.event_id(1), 0xFFFF);
        assert_eq!(got.event_id(2), 0x0000);
    }

    #[test]
    fn empty_event_batch_round_trips() {
        let batch = EntityEventBatch {
            first_event_id: 5,
            events: Vec::new(),
        };
        let mut w = BitWriter::new();
        batch.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(EntityEventBatch::read(&mut r).unwrap(), batch);
    }

    #[test]
    fn initial_segment_round_trips() {
        let segment = EntityEventInitialSegment {
            unreceived_count: 42,
            first_new_id: 1000,
            batch: EntityEventBatch {
                first_event_id: 1000,
                events: vec![EntityEvent {
                    entity_id: 9,
                    type_hash: 0xABCD_1234,
                    body: vec![1, 2, 3],
                }],
            },
        };
        let mut w = BitWriter::new();
        segment.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(EntityEventInitialSegment::read(&mut r).unwrap(), segment);
    }

    #[test]
    fn physics_body_state_is_byte_stable_and_keeps_position() {
        // Awake, free rotation: position + rotation + linear + angular velocity.
        let state = PhysicsBodyState {
            sim_position: [123.5, -9876.25],
            awake: true,
            fixed_rotation: false,
            rotation: 1.25,
            linear_velocity: [3.5, -12.0],
            angular_velocity: 2.0,
        };
        let mut w = BitWriter::new();
        state.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        let got = PhysicsBodyState::read(&mut r).unwrap();
        // Position is exact (full f32); re-encoding reproduces the bytes (quantized fields are
        // already on a quantization boundary after reading).
        assert_eq!(got.sim_position, state.sim_position);
        let mut w2 = BitWriter::new();
        got.write(&mut w2);
        assert_eq!(w2.finish(), bytes, "physics body re-encode is byte-stable");
    }

    #[test]
    fn physics_body_state_sleeping_fixed_rotation_is_minimal() {
        // Not awake, fixed rotation: just position + the two flags (no rotation/velocity fields).
        let state = PhysicsBodyState {
            sim_position: [1.0, 2.0],
            awake: false,
            fixed_rotation: true,
            rotation: 0.0,
            linear_velocity: [0.0, 0.0],
            angular_velocity: 0.0,
        };
        let mut w = BitWriter::new();
        state.write(&mut w);
        let bytes = w.finish();
        // 2 f32 (64 bits) + 2 bools (2 bits) -> pad to 9 bytes.
        assert_eq!(bytes.len(), 9);
        let mut r = BitReader::new(&bytes);
        assert_eq!(PhysicsBodyState::read(&mut r).unwrap(), state);
    }

    #[test]
    fn character_position_own_and_remote_round_trip() {
        let own = CharacterPositionBody {
            input: CharacterInputState::Own {
                last_update_id: 1234,
            },
            selection: None,
            sim_position: [10.0, -20.5],
            linear_velocity: [1.0, -2.0],
            target_movement: [5.0, 0.0],
            collider_rotation: Some((0.5, -0.25)),
            ignore_platforms: true,
            has_status: false,
        };
        let remote = CharacterPositionBody {
            input: CharacterInputState::Remote {
                aiming: true,
                shoot: false,
                use_tool: true,
                crouch_or_reverse: false,
                attack: true,
                cursor_angle: 40000,
                incapacitated: false,
                facing_right: true,
            },
            selection: Some(CharacterSelection {
                character_id: 0x1000,
                item_id: 0x2000,
                secondary_item_id: NULL_ENTITY_ID,
                cpr: Some(true),
            }),
            sim_position: [100.25, 200.5],
            linear_velocity: [-3.0, 4.0],
            target_movement: [-20.0, 20.0],
            collider_rotation: None, // fixed rotation
            ignore_platforms: false,
            has_status: false,
        };
        for body in [own, remote] {
            let mut w = BitWriter::new();
            body.write(&mut w);
            let bytes = w.finish();
            let mut r = BitReader::new(&bytes);
            let got = CharacterPositionBody::read(&mut r).unwrap();
            // Non-lossy fields survive exactly.
            assert_eq!(got.sim_position, body.sim_position);
            assert_eq!(got.input, body.input);
            assert_eq!(got.selection, body.selection);
            assert_eq!(got.collider_rotation, body.collider_rotation);
            assert_eq!(got.ignore_platforms, body.ignore_platforms);
            assert_eq!(got.has_status, body.has_status);
            // Ranged target_movement is quantized (within one step, ±20 over 12 bits).
            let step = 40.0 / 4095.0;
            assert!((got.target_movement[0] - body.target_movement[0]).abs() <= step);
            assert!((got.target_movement[1] - body.target_movement[1]).abs() <= step);
            // The decode consumes exactly the body (only zero byte-padding left) — the layout fits.
            let rem = bytes.len() * 8 - r.bit_position();
            assert!(
                rem < 8,
                "character body not fully consumed ({rem} bits left)"
            );
        }
    }

    #[test]
    fn character_input_segment_round_trips() {
        let seg = CharacterInputSegment {
            last_network_update_id: 500,
            inputs: vec![
                // No interact flags -> no interact field.
                ClientCharacterInput {
                    states: 0x1 | 0x200, // Left | Aim
                    aim: 12345,
                    interact: None,
                },
                // Use flag -> interact present.
                ClientCharacterInput {
                    states: 0x100 | 0x2, // Use | Right
                    aim: 54321,
                    interact: Some(0x1234),
                },
                // Grab flag -> interact present.
                ClientCharacterInput {
                    states: 0x2000,
                    aim: 0,
                    interact: Some(0xABCD),
                },
            ],
        };
        let mut w = BitWriter::new();
        seg.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(CharacterInputSegment::read(&mut r).unwrap(), seg);
    }

    #[test]
    fn spectating_pos_round_trips() {
        let s = SpectatingPos {
            position: [1234.5, -6789.0],
        };
        let mut w = BitWriter::new();
        s.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(SpectatingPos::read(&mut r).unwrap(), s);
    }

    #[test]
    fn sync_ids_round_trip_both_directions() {
        // Client, no campaign.
        let c = ClientIngameSyncIds {
            chat_last_id: 3,
            entity_event_last_received_id: 7,
            last_client_list_update_id: 2,
            campaign: None,
        };
        let mut w = BitWriter::new();
        c.write(&mut w);
        assert_eq!(
            ClientIngameSyncIds::read(&mut BitReader::new(&w.finish())).unwrap(),
            c
        );
        // Client, campaign.
        let cc = ClientIngameSyncIds {
            chat_last_id: 10,
            entity_event_last_received_id: 20,
            last_client_list_update_id: 30,
            campaign: Some(ClientCampaignSync {
                last_save_id: 5,
                campaign_id: 2,
                flag_update_ids: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
                character_discarded: true,
            }),
        };
        let mut w = BitWriter::new();
        cc.write(&mut w);
        assert_eq!(
            ClientIngameSyncIds::read(&mut BitReader::new(&w.finish())).unwrap(),
            cc
        );
        // Server, without and with a campaign.
        for campaign in [None, Some(Box::default())] {
            let s = ServerIngameSyncIds {
                last_sent_chat_msg_id: 9,
                last_sent_entity_event_id: 99,
                campaign,
            };
            let mut w = BitWriter::new();
            s.write(&mut w);
            assert_eq!(
                ServerIngameSyncIds::read(&mut BitReader::new(&w.finish())).unwrap(),
                s
            );
        }
    }

    #[test]
    fn segments_ride_in_a_server_ingame_update() {
        use crate::headers::ServerNetSegment;
        use crate::segment_table::read_segment_table;
        use crate::update::{ServerUpdate, read_server_update, write_server_update};

        let position = EntityPositionUpdate {
            header: EntityPositionHeader {
                is_item: false,
                prefab_uint_id: 42,
                entity_id: 0x1000,
            },
            body: vec![9, 8, 7, 6],
        };
        let batch = EntityEventBatch {
            first_event_id: 3,
            events: vec![EntityEvent {
                entity_id: 0x1000,
                type_hash: 0x5555_6666,
                body: vec![0x01, 0x02, 0x03],
            }],
        };

        let mut w = BitWriter::new();
        let mut table = write_server_update(
            &mut w,
            ServerUpdate::Ingame {
                sending_time: 1.0,
                end_round_time_remaining: 2.0,
                server_round_duration: 3.0,
            },
        );
        table.start_new_segment(&w, ServerNetSegment::EntityPosition);
        position.write(&mut w);
        table.start_new_segment(&w, ServerNetSegment::EntityEvent);
        batch.write(&mut w);
        table.finish(&mut w);
        let bytes = w.finish();

        let mut r = BitReader::new(&bytes);
        assert!(matches!(
            read_server_update(&mut r).unwrap(),
            ServerUpdate::Ingame { .. }
        ));
        let entries = read_segment_table::<ServerNetSegment>(&mut r).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, ServerNetSegment::EntityPosition);
        assert_eq!(entries[1].id, ServerNetSegment::EntityEvent);

        r.set_bit_position(entries[0].start_bit);
        assert_eq!(EntityPositionUpdate::read(&mut r).unwrap(), position);
        r.set_bit_position(entries[1].start_bit);
        assert_eq!(EntityEventBatch::read(&mut r).unwrap(), batch);
    }
}
