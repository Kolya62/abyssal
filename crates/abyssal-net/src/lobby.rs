// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby `SyncIds` segment bodies of a lobby update (`UpdateLobby`).
//!
//! Rules: `docs/specs/net-ingame-framing.md` / `net-session-segments.md`. The lobby update's
//! `SyncIds` segment differs from the in-game one: the client sends its name/job/team/ready and the
//! server sends the lobby state (settings, selected sub/mode, seed, …). Sources:
//! `GameClient.SendLobbyUpdate` / `ReadLobbyUpdate`, `GameServer.ClientWriteLobby`.
//!
//! The server's full **initial** update (`ClientWriteInitial` / `ReadInitialUpdate`: the sub and
//! mode lists) is deferred — a server lobby `SyncIds` with `isInitialUpdate` set is read only up to
//! that flag. The `ServerSettings` blob is carried as opaque length-prefixed bytes (its own
//! serializer is a separate body). Everything else is modelled and verified against the capture.

use crate::bitstream::{BitReader, BitWriter};
use crate::campaign::update::CampaignUpdate;
use crate::error::NetResult;
use crate::replication::ClientCampaignSync;

/// The client → server lobby `SyncIds` segment (`GameClient.SendLobbyUpdate`). Fully bounded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientLobbySyncIds {
    /// The lobby update id the client has.
    pub lobby_update_id: u16,
    /// The last chat-message id the client has.
    pub chat_last_id: u16,
    /// The last client-list update id the client has.
    pub last_client_list_update_id: u16,
    /// Whether the client ticked "away from keyboard".
    pub afk_selected: bool,
    /// The client's name-change id.
    pub name_id: u16,
    /// The client's chosen name.
    pub name: String,
    /// The first preferred job identifier (empty for none).
    pub preferred_job: String,
    /// The preferred team (`CharacterTeamType` as a plain byte here).
    pub team_preference: u8,
    /// The campaign ack block, if in a campaign.
    pub campaign: Option<ClientCampaignSync>,
}

impl ClientLobbySyncIds {
    /// Writes the segment content (after `start_new_segment(SyncIds)` in a lobby update).
    pub fn write(&self, w: &mut BitWriter) {
        w.write_u16(self.lobby_update_id);
        w.write_u16(self.chat_last_id);
        w.write_u16(self.last_client_list_update_id);
        w.write_bool(self.afk_selected);
        w.write_u16(self.name_id);
        w.write_string(&self.name);
        w.write_string(&self.preferred_job);
        w.write_byte(self.team_preference);
        ClientCampaignSync::write_block(w, &self.campaign);
    }

    /// Reads the segment content.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        Ok(Self {
            lobby_update_id: r.read_u16()?,
            chat_last_id: r.read_u16()?,
            last_client_list_update_id: r.read_u16()?,
            afk_selected: r.read_bool()?,
            name_id: r.read_u16()?,
            name: r.read_string()?,
            preferred_job: r.read_string()?,
            team_preference: r.read_byte()?,
            campaign: ClientCampaignSync::read_block(r)?,
        })
    }
}

/// The least/greatest traitor danger level (`TraitorEventPrefab`), the ranged bounds of that field.
pub const TRAITOR_DANGER_MIN: i32 = 1;
/// See [`TRAITOR_DANGER_MIN`].
pub const TRAITOR_DANGER_MAX: i32 = 3;

/// The `ClientPermissions.ConsoleCommands` flag; when set, a console-command list follows.
const PERMISSION_CONSOLE_COMMANDS: u32 = 0x80;
/// The greatest `ClientPermissions` value (`All`), the ranged upper bound of the permissions field.
pub const CLIENT_PERMISSIONS_MAX: i32 = 0x7_FFFF;

/// A submarine entry in the initial lobby update (`ClientWriteInitial`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LobbySub {
    /// The submarine's name.
    pub name: String,
    /// The submarine file's MD5 hash string.
    pub hash: String,
    /// The `SubmarineClass` byte (0 undefined, 1 scout, 2 attack, 3 transport).
    pub sub_class: u8,
    /// Whether the submarine is tagged as a shuttle.
    pub is_shuttle: bool,
    /// Whether the client's required content packages are installed for it.
    pub required_content_installed: bool,
}

/// A client's permissions block (`Client.WritePermissions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LobbyPermissions {
    /// The session id the permissions are for.
    pub session_id: u8,
    /// The `ClientPermissions` flag bits.
    pub permissions: u32,
    /// The permitted console-command identifiers (only when the console-commands flag is set).
    pub console_commands: Vec<String>,
}

impl LobbyPermissions {
    /// Writes the permissions block.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_byte(self.session_id);
        w.write_ranged_i32(self.permissions as i32, 0, CLIENT_PERMISSIONS_MAX);
        if self.permissions & PERMISSION_CONSOLE_COMMANDS != 0 {
            w.write_u16(self.console_commands.len() as u16);
            for c in &self.console_commands {
                w.write_string(c);
            }
        }
    }

    /// Reads the permissions block.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let session_id = r.read_byte()?;
        let permissions = r.read_ranged_i32(0, CLIENT_PERMISSIONS_MAX)? as u32;
        let console_commands = if permissions & PERMISSION_CONSOLE_COMMANDS != 0 {
            let count = r.read_u16()?;
            let mut v = Vec::with_capacity(count as usize);
            for _ in 0..count {
                v.push(r.read_string()?);
            }
            v
        } else {
            Vec::new()
        };
        Ok(Self {
            session_id,
            permissions,
            console_commands,
        })
    }
}

/// The initial lobby update inserted into a server lobby `SyncIds` when a client first joins
/// (`ClientWriteInitial`): the submarine list, lobby flags, and the client's permissions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitialLobbyUpdate {
    /// The joining client's session id.
    pub session_id: u8,
    /// The available submarines.
    pub subs: Vec<LobbySub>,
    /// Whether a round is already running.
    pub game_started: bool,
    /// Whether spectating is allowed.
    pub allow_spectating: bool,
    /// Whether AFK is allowed.
    pub allow_afk: bool,
    /// Whether the server is in permadeath respawn mode.
    pub permadeath: bool,
    /// Whether ironman mode is on.
    pub ironman: bool,
    /// The client's permissions.
    pub permissions: LobbyPermissions,
}

impl InitialLobbyUpdate {
    /// Writes the initial update.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_byte(self.session_id);
        w.write_u16(self.subs.len() as u16);
        for s in &self.subs {
            w.write_string(&s.name);
            w.write_string(&s.hash);
            w.write_byte(s.sub_class);
            w.write_bool(s.is_shuttle);
            w.write_bool(s.required_content_installed);
        }
        w.write_bool(self.game_started);
        w.write_bool(self.allow_spectating);
        w.write_bool(self.allow_afk);
        w.write_bool(self.permadeath);
        w.write_bool(self.ironman);
        self.permissions.write(w);
    }

    /// Reads the initial update.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let session_id = r.read_byte()?;
        let sub_count = r.read_u16()?;
        let mut subs = Vec::with_capacity(sub_count as usize);
        for _ in 0..sub_count {
            subs.push(LobbySub {
                name: r.read_string()?,
                hash: r.read_string()?,
                sub_class: r.read_byte()?,
                is_shuttle: r.read_bool()?,
                required_content_installed: r.read_bool()?,
            });
        }
        Ok(Self {
            session_id,
            subs,
            game_started: r.read_bool()?,
            allow_spectating: r.read_bool()?,
            allow_afk: r.read_bool()?,
            permadeath: r.read_bool()?,
            ironman: r.read_bool()?,
            permissions: LobbyPermissions::read(r)?,
        })
    }
}

/// The bounded body of a server lobby `SyncIds` when the lobby was updated. The `ServerSettings`
/// blob is opaque length-prefixed bytes; `initial` is present on the first (initial) update.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerLobbyState {
    /// The lobby update id.
    pub update_id: u16,
    /// The `ServerSettings` blob (opaque; its own serializer is a separate body).
    pub settings: Vec<u8>,
    /// The initial sub/mode/permissions block, present only on the first update to a client.
    pub initial: Option<InitialLobbyUpdate>,
    /// Selected submarine name and hash.
    pub select_sub_name: String,
    /// See [`ServerLobbyState::select_sub_name`].
    pub select_sub_hash: String,
    /// The enemy submarine (name, hash) when a separate one is used (PvP).
    pub enemy_sub: Option<(String, String)>,
    /// Whether a respawn shuttle is used.
    pub using_shuttle: bool,
    /// Shuttle name and hash.
    pub shuttle_name: String,
    /// See [`ServerLobbyState::shuttle_name`].
    pub shuttle_hash: String,
    /// Whether submarine voting is allowed.
    pub allow_sub_voting: bool,
    /// Whether game-mode voting is allowed.
    pub allow_mode_voting: bool,
    /// Whether voice chat is enabled.
    pub voice_chat_enabled: bool,
    /// Whether spectating is allowed.
    pub allow_spectating: bool,
    /// Whether AFK is allowed.
    pub allow_afk: bool,
    /// Traitor probability.
    pub traitor_probability: f32,
    /// Traitor danger level (ranged `1..=3`).
    pub traitor_danger_level: i32,
    /// Allowed mission-type identifiers.
    pub mission_types: Vec<String>,
    /// The selected game-mode index.
    pub mode_index: u8,
    /// The level seed.
    pub level_seed: String,
    /// The level difficulty.
    pub level_difficulty: f32,
    /// Bot count.
    pub bot_count: u8,
    /// Bot spawn mode is "fill" (vs "normal").
    pub bot_spawn_fill: bool,
    /// Auto-restart timer, when auto-restart is enabled.
    pub auto_restart: Option<f32>,
}

/// The server → client lobby `SyncIds` segment (`GameServer.ClientWriteLobby`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServerLobbySyncIds {
    /// The state of the lobby, if it has changed since the client last heard of it.
    pub state: Option<Box<ServerLobbyState>>,
    /// The campaign, if that is the chosen mode and one has been begun.
    pub campaign: Option<Box<CampaignUpdate>>,
    /// The last chat message of this client the server has (`None` is written as 0).
    pub last_chat: Option<u16>,
}

impl ServerLobbySyncIds {
    /// Writes the segment content.
    pub fn write(&self, w: &mut BitWriter) {
        match &self.state {
            None => {
                w.write_bool(false);
                w.write_pad_bits();
            }
            Some(s) => {
                w.write_bool(true);
                w.write_pad_bits();
                w.write_u16(s.update_id);
                w.write_u16(s.settings.len() as u16);
                w.write_bytes(&s.settings);
                match &s.initial {
                    Some(initial) => {
                        w.write_bool(true); // isInitialUpdate
                        initial.write(w);
                    }
                    None => w.write_bool(false),
                }
                w.write_string(&s.select_sub_name);
                w.write_string(&s.select_sub_hash);
                match &s.enemy_sub {
                    Some((n, h)) => {
                        w.write_bool(true);
                        w.write_string(n);
                        w.write_string(h);
                    }
                    None => w.write_bool(false),
                }
                w.write_bool(s.using_shuttle);
                w.write_string(&s.shuttle_name);
                w.write_string(&s.shuttle_hash);
                w.write_bool(s.allow_sub_voting);
                w.write_bool(s.allow_mode_voting);
                w.write_bool(s.voice_chat_enabled);
                w.write_bool(s.allow_spectating);
                w.write_bool(s.allow_afk);
                w.write_f32(s.traitor_probability);
                w.write_ranged_i32(
                    s.traitor_danger_level,
                    TRAITOR_DANGER_MIN,
                    TRAITOR_DANGER_MAX,
                );
                w.write_var_u32(s.mission_types.len() as u32);
                for m in &s.mission_types {
                    w.write_string(m);
                }
                w.write_byte(s.mode_index);
                w.write_string(&s.level_seed);
                w.write_f32(s.level_difficulty);
                w.write_byte(s.bot_count);
                w.write_bool(s.bot_spawn_fill);
                match s.auto_restart {
                    Some(t) => {
                        w.write_bool(true);
                        w.write_f32(t);
                    }
                    None => w.write_bool(false),
                }
            }
        }
        CampaignUpdate::write_optional(self.campaign.as_deref(), w);
        w.write_u16(self.last_chat.unwrap_or(0));
    }

    /// Reads the segment content.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let lobby_updated = r.read_bool()?;
        r.read_pad_bits();
        if !lobby_updated {
            return Ok(Self {
                state: None,
                campaign: CampaignUpdate::read_optional(r)?,
                last_chat: Some(r.read_u16()?),
            });
        }
        let update_id = r.read_u16()?;
        let settings_len = r.read_u16()? as usize;
        let settings = r.read_bytes(settings_len)?;
        let initial = if r.read_bool()? {
            Some(InitialLobbyUpdate::read(r)?)
        } else {
            None
        };
        let select_sub_name = r.read_string()?;
        let select_sub_hash = r.read_string()?;
        let enemy_sub = if r.read_bool()? {
            Some((r.read_string()?, r.read_string()?))
        } else {
            None
        };
        let using_shuttle = r.read_bool()?;
        let shuttle_name = r.read_string()?;
        let shuttle_hash = r.read_string()?;
        let allow_sub_voting = r.read_bool()?;
        let allow_mode_voting = r.read_bool()?;
        let voice_chat_enabled = r.read_bool()?;
        let allow_spectating = r.read_bool()?;
        let allow_afk = r.read_bool()?;
        let traitor_probability = r.read_f32()?;
        let traitor_danger_level = r.read_ranged_i32(TRAITOR_DANGER_MIN, TRAITOR_DANGER_MAX)?;
        let mission_type_count = r.read_var_u32();
        let mut mission_types = Vec::with_capacity(mission_type_count as usize);
        for _ in 0..mission_type_count {
            mission_types.push(r.read_string()?);
        }
        let mode_index = r.read_byte()?;
        let level_seed = r.read_string()?;
        let level_difficulty = r.read_f32()?;
        let bot_count = r.read_byte()?;
        let bot_spawn_fill = r.read_bool()?;
        let auto_restart = if r.read_bool()? {
            Some(r.read_f32()?)
        } else {
            None
        };
        let campaign = CampaignUpdate::read_optional(r)?;
        let last_chat = Some(r.read_u16()?);
        let state = Box::new(ServerLobbyState {
            update_id,
            settings,
            initial,
            select_sub_name,
            select_sub_hash,
            enemy_sub,
            using_shuttle,
            shuttle_name,
            shuttle_hash,
            allow_sub_voting,
            allow_mode_voting,
            voice_chat_enabled,
            allow_spectating,
            allow_afk,
            traitor_probability,
            traitor_danger_level,
            mission_types,
            mode_index,
            level_seed,
            level_difficulty,
            bot_count,
            bot_spawn_fill,
            auto_restart,
        });
        Ok(Self {
            state: Some(state),
            campaign,
            last_chat,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_state(state: ServerLobbyState) -> ServerLobbySyncIds {
        ServerLobbySyncIds {
            state: Some(Box::new(state)),
            // The number behind the campaign block must be found in any case.
            campaign: Some(Box::default()),
            last_chat: Some(7),
        }
    }

    #[test]
    fn client_lobby_sync_ids_round_trips() {
        let c = ClientLobbySyncIds {
            lobby_update_id: 4,
            chat_last_id: 1,
            last_client_list_update_id: 2,
            afk_selected: false,
            name_id: 1,
            name: "Captain".to_owned(),
            preferred_job: "captain".to_owned(),
            team_preference: 1,
            campaign: None,
        };
        let mut w = BitWriter::new();
        c.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(ClientLobbySyncIds::read(&mut r).unwrap(), c);
    }

    #[test]
    fn server_lobby_sync_ids_round_trips() {
        // Not updated.
        let mut w = BitWriter::new();
        let nothing = ServerLobbySyncIds {
            state: None,
            campaign: None,
            last_chat: Some(3),
        };
        nothing.write(&mut w);
        let bytes = w.finish();
        assert_eq!(
            ServerLobbySyncIds::read(&mut BitReader::new(&bytes)).unwrap(),
            nothing
        );

        // Updated (non-initial).
        let updated = with_state(ServerLobbyState {
            update_id: 7,
            settings: vec![0xDE, 0xAD, 0xBE, 0xEF],
            initial: None,
            select_sub_name: "Dugong".to_owned(),
            select_sub_hash: "abc123".to_owned(),
            enemy_sub: None,
            using_shuttle: true,
            shuttle_name: "Shuttle".to_owned(),
            shuttle_hash: "def456".to_owned(),
            allow_sub_voting: false,
            allow_mode_voting: false,
            voice_chat_enabled: true,
            allow_spectating: true,
            allow_afk: true,
            traitor_probability: 0.0,
            traitor_danger_level: 1,
            mission_types: vec!["salvage".to_owned(), "monster".to_owned()],
            mode_index: 0,
            level_seed: "abyssal".to_owned(),
            level_difficulty: 20.0,
            bot_count: 0,
            bot_spawn_fill: false,
            auto_restart: None,
        });
        let mut w = BitWriter::new();
        updated.write(&mut w);
        let bytes = w.finish();
        assert_eq!(
            ServerLobbySyncIds::read(&mut BitReader::new(&bytes)).unwrap(),
            updated
        );
    }

    #[test]
    fn initial_lobby_update_round_trips() {
        let initial = with_state(ServerLobbyState {
            update_id: 1,
            settings: vec![1, 2, 3],
            initial: Some(InitialLobbyUpdate {
                session_id: 1,
                subs: vec![
                    LobbySub {
                        name: "Dugong".to_owned(),
                        hash: "abc".to_owned(),
                        sub_class: 1,
                        is_shuttle: false,
                        required_content_installed: true,
                    },
                    LobbySub {
                        name: "Kastrull".to_owned(),
                        hash: "def".to_owned(),
                        sub_class: 2,
                        is_shuttle: false,
                        required_content_installed: true,
                    },
                ],
                game_started: false,
                allow_spectating: true,
                allow_afk: true,
                permadeath: false,
                ironman: false,
                permissions: LobbyPermissions {
                    session_id: 1,
                    permissions: 0x80 | 0x1, // ConsoleCommands | ManageRound
                    console_commands: vec!["godmode".to_owned(), "spawn".to_owned()],
                },
            }),
            select_sub_name: "Dugong".to_owned(),
            select_sub_hash: "abc".to_owned(),
            enemy_sub: None,
            using_shuttle: false,
            shuttle_name: "Shuttle".to_owned(),
            shuttle_hash: "x".to_owned(),
            allow_sub_voting: false,
            allow_mode_voting: false,
            voice_chat_enabled: false,
            allow_spectating: true,
            allow_afk: true,
            traitor_probability: 0.0,
            traitor_danger_level: 2,
            mission_types: Vec::new(),
            mode_index: 0,
            level_seed: "s".to_owned(),
            level_difficulty: 10.0,
            bot_count: 0,
            bot_spawn_fill: false,
            auto_restart: Some(60.0),
        });
        let mut w = BitWriter::new();
        initial.write(&mut w);
        let bytes = w.finish();
        assert_eq!(
            ServerLobbySyncIds::read(&mut BitReader::new(&bytes)).unwrap(),
            initial
        );
    }

    #[test]
    fn a_full_lobby_update_round_trips() {
        use crate::client_list::{CharacterTeamType, ClientListEntry, ClientListSegment};
        use crate::headers::ServerNetSegment;
        use crate::segment_table::read_segment_table;
        use crate::update::{ServerUpdate, read_server_update, write_server_update};

        let sync = ServerLobbySyncIds {
            state: None,
            campaign: None,
            last_chat: Some(0),
        };
        let clients = ClientListSegment {
            update_id: 1,
            team1_count: 1,
            team2_count: 0,
            clients: vec![ClientListEntry {
                name: "Captain".to_owned(),
                preferred_job: "captain".to_owned(),
                team_id: CharacterTeamType::Team1,
                preferred_team: CharacterTeamType::Team1,
                name_id: 1,
                account_id: None,
                other_matching_ids: Vec::new(),
                session_id: 1,
                character_id: 0,
                karma: 100.0,
                muted: false,
                in_game: false,
                has_permissions: false,
                is_owner: true,
                is_downloading: false,
            }],
        };

        let mut w = BitWriter::new();
        let mut table = write_server_update(&mut w, ServerUpdate::Lobby);
        table.start_new_segment(&w, ServerNetSegment::SyncIds);
        sync.write(&mut w);
        table.start_new_segment(&w, ServerNetSegment::ClientList);
        clients.write(&mut w);
        table.finish(&mut w);
        let bytes = w.finish();

        let mut r = BitReader::new(&bytes);
        assert_eq!(read_server_update(&mut r).unwrap(), ServerUpdate::Lobby);
        let entries = read_segment_table::<ServerNetSegment>(&mut r).unwrap();
        assert_eq!(entries.len(), 2);
        r.set_bit_position(entries[0].start_bit);
        assert_eq!(ServerLobbySyncIds::read(&mut r).unwrap(), sync);
        r.set_bit_position(entries[1].start_bit);
        assert_eq!(ClientListSegment::read(&mut r).unwrap(), clients);
    }
}
