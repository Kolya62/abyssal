// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Abyssal's networking: the original game's wire protocol, reproduced exactly so
//! Abyssal and original clients and servers interoperate (`docs/ARCHITECTURE.md` §12,
//! `docs/adr/0032-phase-6-networking-and-emulator-support.md`).
//!
//! What exists so far is the foundation: the bit-level message stream
//! (`docs/specs/net-bitstream.md`), the `[NetworkSerialize]` struct serializer and the
//! protocol's header enums (`docs/specs/net-serialize.md`). The Lidgren UDP transport, the
//! connection/handshake layer and the Steam layer come on top of them.

pub mod bans;
pub mod bitstream;
pub mod body_sync;
pub mod box_watch;
pub mod bridge;
pub mod campaign;
pub mod channels;
pub mod character_events;
pub mod chat;
pub mod chat_filter;
pub mod circuit_box;
pub mod client_error;
pub mod client_list;
pub mod client_peer;
pub mod client_requests;
pub mod client_round;
pub mod client_session;
pub mod codec;
pub mod compress;
pub mod connection;
pub mod duel;
pub mod endpoint;
pub mod entity_spawner;
pub mod error;
pub mod event_dispatch;
pub mod event_messages;
pub mod event_queue;
pub mod files;
pub mod finalize_tail;
pub mod fragments;
pub mod game_world;
pub mod headers;
pub mod honours;
pub mod host;
pub mod ids;
pub mod ingame;
pub mod item_events;
pub mod karma;
pub mod lidgren;
pub mod listing;
pub mod lobby;
pub mod map_events;
pub mod map_watch;
pub mod mission_messages;
pub mod mods;
pub mod net_peer;
pub mod netstruct;
pub mod orders;
pub mod peer;
pub mod people_watch;
pub mod property_change;
pub mod relay;
pub mod replication;
pub mod respawn;
pub mod rights;
pub mod round_build;
pub mod round_messages;
pub mod round_scripts;
pub mod script_messages;
pub mod segment_table;
pub mod server_campaign;
pub mod server_commands;
pub mod server_crew;
pub mod server_log;
pub mod server_missions;
pub mod server_peer;
pub mod server_round;
pub mod server_session;
pub mod server_settings;
pub mod server_watch;
mod sim_stores;
pub mod structs;
pub mod sub_list;
pub mod traitors;
pub mod transport;
pub mod update;
pub mod voice;
pub mod vote;
pub mod who;

pub use bitstream::{BitReader, BitWriter, bits_to_hold, consts};
pub use body_sync::{
    AppliedPosition, CharacterColliderStore, PhysicsBodyStore, apply_body_position,
    apply_entity_character_position, apply_entity_physics_position, apply_entity_position,
    body_position_state, entity_physics_position_update, write_body_position,
};
pub use chat::{
    ChatMessageType, ChatMode, ClientChatMessage, PlayerConnectionChangeType, ServerChatMessage,
};
pub use client_list::{CharacterTeamType, ClientListEntry, ClientListSegment, VoteType};
pub use compress::{Prepared, prepare_for_sending, read_incoming};
pub use entity_spawner::{
    CharacterSpawn, IdCardData, ItemPlacement, ItemSpawn, SPAWNER_ENTITY_ID, SpawnableType,
    SpawnedOrder, SpawnedPerson, SpawnerEvent,
};
pub use error::{NetError, NetResult};
pub use event_dispatch::{EntityEventBody, Layout, Layouts, RESPAWN_MANAGER_ID};
pub use game_world::GameWorld;
pub use ingame::{
    IngameApply, apply_character_input, apply_client_ingame_input, apply_server_ingame_positions,
    compose_character_position, compose_server_ingame, cursor_angle_to_wire, cursor_from_wire,
    movement_input_from_states, physics_position_headers, route_character_control,
    write_ingame_positions,
};
pub use lidgren::{FragmentHeader, MessageType, RawMessage, read_packet, write_packet};
pub use lobby::{
    ClientLobbySyncIds, InitialLobbyUpdate, LobbyPermissions, LobbySub, ServerLobbyState,
    ServerLobbySyncIds,
};
pub use netstruct::{NetEnum, NetRead, NetSerialize, NetWrite, from_bytes, to_bytes};
pub use peer::PeerPacketHeaders;
pub use replication::{
    CharacterInputSegment, CharacterInputState, CharacterPositionBody, CharacterSelection,
    ClientCampaignSync, ClientCharacterInput, ClientIngameSyncIds, EntityEvent, EntityEventBatch,
    EntityEventInitialSegment, EntityPositionHeader, EntityPositionUpdate, PhysicsBodyState,
    ServerIngameSyncIds, SpectatingPos,
};
pub use round_messages::{
    CampaignRoundStart, CharacterInfoUpdate, EndGame, JobPreference, MissionResult,
    NetCharacterInfo, PlainTail, QueryStartGame, RoundFinalize, RoundSettings, RoundSource,
    SingleRound, StartGame, StartGameResponse, SubRef, TraitorResults, level_checks_in_wire_order,
};
pub use segment_table::{SegmentEntry, SegmentTableWriter, read_segment_table};
pub use update::{
    ClientUpdate, ServerUpdate, read_client_update, read_server_update, write_client_update,
    write_server_update,
};
pub use vote::{ClientVote, VoteStatus};

/// The game modes of the lobby, in the order of their numbers on the wire.
pub const GAME_MODES: [&str; 4] = ["sandbox", "mission", "pvp", "multiplayercampaign"];
