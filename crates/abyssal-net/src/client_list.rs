// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client-list segment of a lobby / in-game update, and the session enums it shares.
//!
//! Rules: `docs/specs/net-session-segments.md`. The server sends the connected-client list as one
//! segment (`ServerNetSegment.ClientList`): a header (update id, team counts, client count) and a
//! `TempClient` `[NetworkSerialize]` struct per client, each padded to the next byte. Modelled with
//! the struct serializer (`netstruct.rs`); the per-client entry keeps the wire form (strings for
//! account ids and jobs), leaving resolution to the game session.

use crate::bitstream::{BitReader, BitWriter};
use crate::error::NetResult;
use crate::netstruct::{
    DEFAULT_ARRAY_MAX_SIZE, NetEnum, NetRead, NetSerialize, NetWrite, from_reader, to_bytes,
};

/// Which team a character (and so a client) is on. A ranged enum (`0..=3`, 2 bits) in a struct's
/// bit field.
#[allow(missing_docs)] // The names are the protocol's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(i32)]
pub enum CharacterTeamType {
    #[default]
    None = 0,
    Team1 = 1,
    Team2 = 2,
    FriendlyNpc = 3,
}

impl NetEnum for CharacterTeamType {
    const MIN: i32 = 0;
    const MAX: i32 = 3;
    fn to_i32(self) -> i32 {
        self as i32
    }
    fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::None),
            1 => Some(Self::Team1),
            2 => Some(Self::Team2),
            3 => Some(Self::FriendlyNpc),
            _ => None,
        }
    }
}

/// The kind of a lobby/in-game vote. Defined for completeness; the per-type vote payloads are
/// deferred with the lobby/campaign work, so this enum's on-wire encoding is not fixed here.
#[allow(missing_docs)] // The names are the protocol's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum VoteType {
    Unknown = 0,
    Sub = 1,
    Mode = 2,
    EndRound = 3,
    Kick = 4,
    StartRound = 5,
    PurchaseAndSwitchSub = 6,
    PurchaseSub = 7,
    SwitchSub = 8,
    TransferMoney = 9,
    Traitor = 10,
}

impl VoteType {
    /// The greatest value (`member count − 1`).
    pub const MAX_INDEX: i32 = 10;

    /// The integer form.
    #[must_use]
    pub fn to_i32(self) -> i32 {
        self as i32
    }

    /// The vote type for an integer, or `None` if out of range.
    #[must_use]
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Unknown),
            1 => Some(Self::Sub),
            2 => Some(Self::Mode),
            3 => Some(Self::EndRound),
            4 => Some(Self::Kick),
            5 => Some(Self::StartRound),
            6 => Some(Self::PurchaseAndSwitchSub),
            7 => Some(Self::PurchaseSub),
            8 => Some(Self::SwitchSub),
            9 => Some(Self::TransferMoney),
            10 => Some(Self::Traitor),
            _ => None,
        }
    }
}

/// One connected client as it appears in the client list (`TempClient`). Account ids and the
/// preferred job are kept in their wire form (strings); resolving them is the game session's job.
#[derive(Debug, Clone, PartialEq)]
pub struct ClientListEntry {
    /// The client's display name.
    pub name: String,
    /// The preferred-job identifier (empty for none).
    pub preferred_job: String,
    /// The team the client's character is on.
    pub team_id: CharacterTeamType,
    /// The team the client would prefer.
    pub preferred_team: CharacterTeamType,
    /// The client's name-change sequence id.
    pub name_id: u16,
    /// The primary account id (account id, else session id) as a string; `None` if unauthenticated.
    pub account_id: Option<String>,
    /// Other account ids tied to this client (e.g. the owner's), as strings.
    pub other_matching_ids: Vec<String>,
    /// The per-session client id.
    pub session_id: u8,
    /// The client's character id, or 0 when not in a round.
    pub character_id: u16,
    /// The client's karma (100 unless the receiver may see real karma).
    pub karma: f32,
    /// Whether the client is voice-muted.
    pub muted: bool,
    /// Whether the client is in the running round.
    pub in_game: bool,
    /// Whether the client has any permissions.
    pub has_permissions: bool,
    /// Whether the client owns the server.
    pub is_owner: bool,
    /// Whether the client is downloading a file transfer.
    pub is_downloading: bool,
}

impl NetSerialize for ClientListEntry {
    fn net_write(&self, w: &mut NetWrite) {
        // Declaration order is the wire order (the struct carries the attribute, so no reordering).
        w.write_string(&self.name);
        w.write_string(&self.preferred_job);
        w.write_enum(self.team_id);
        w.write_enum(self.preferred_team);
        w.write_u16(self.name_id);
        // AccountInfo (nested, shares this bit field and main message):
        w.write_option(self.account_id.as_deref(), |w, s| w.write_string(s));
        w.write_array_len(self.other_matching_ids.len(), DEFAULT_ARRAY_MAX_SIZE);
        for id in &self.other_matching_ids {
            w.write_string(id);
        }
        w.write_byte(self.session_id);
        w.write_u16(self.character_id);
        w.write_f32(self.karma);
        w.write_bool(self.muted);
        w.write_bool(self.in_game);
        w.write_bool(self.has_permissions);
        w.write_bool(self.is_owner);
        w.write_bool(self.is_downloading);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        let name = r.read_string()?;
        let preferred_job = r.read_string()?;
        let team_id = r.read_enum()?;
        let preferred_team = r.read_enum()?;
        let name_id = r.read_u16()?;
        let account_id = r.read_option(|r| r.read_string())?;
        let count = r.read_array_len(DEFAULT_ARRAY_MAX_SIZE)?;
        let mut other_matching_ids = Vec::with_capacity(count);
        for _ in 0..count {
            other_matching_ids.push(r.read_string()?);
        }
        let session_id = r.read_byte()?;
        let character_id = r.read_u16()?;
        let karma = r.read_f32()?;
        let muted = r.read_bool()?;
        let in_game = r.read_bool()?;
        let has_permissions = r.read_bool()?;
        let is_owner = r.read_bool()?;
        let is_downloading = r.read_bool()?;
        Ok(Self {
            name,
            preferred_job,
            team_id,
            preferred_team,
            name_id,
            account_id,
            other_matching_ids,
            session_id,
            character_id,
            karma,
            muted,
            in_game,
            has_permissions,
            is_owner,
            is_downloading,
        })
    }
}

/// The client-list segment: the update id, the two team counts, and the clients. The count is a
/// byte on the wire, so at most 255 clients are representable (the original's limit is far lower).
#[derive(Debug, Clone, PartialEq)]
pub struct ClientListSegment {
    /// The server's client-list update id (`LastClientListUpdateID`).
    pub update_id: u16,
    /// Number of clients on team 1.
    pub team1_count: u8,
    /// Number of clients on team 2.
    pub team2_count: u8,
    /// The connected clients.
    pub clients: Vec<ClientListEntry>,
}

impl ClientListSegment {
    /// Writes the segment's content to the main message (after the segment table's
    /// `start_new_segment`). Each client is a `[NetworkSerialize]` struct padded to the next byte.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_u16(self.update_id);
        w.write_byte(self.team1_count);
        w.write_byte(self.team2_count);
        w.write_byte(self.clients.len() as u8);
        for client in &self.clients {
            w.write_bytes(&to_bytes(client));
            w.write_pad_bits();
        }
    }

    /// Reads the segment's content from the main message.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let update_id = r.read_u16()?;
        let team1_count = r.read_byte()?;
        let team2_count = r.read_byte()?;
        let count = r.read_byte()?;
        let mut clients = Vec::with_capacity(count as usize);
        for _ in 0..count {
            clients.push(from_reader::<ClientListEntry>(r)?);
            r.read_pad_bits();
        }
        Ok(Self {
            update_id,
            team1_count,
            team2_count,
            clients,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn team_type_round_trips_and_rejects_out_of_range() {
        for v in 0..=3 {
            assert_eq!(CharacterTeamType::from_i32(v).unwrap().to_i32(), v);
        }
        assert_eq!(CharacterTeamType::from_i32(4), None);
        assert_eq!(<CharacterTeamType as NetEnum>::MAX, 3);
    }

    #[test]
    fn vote_type_round_trips_its_whole_range() {
        for v in 0..=VoteType::MAX_INDEX {
            assert_eq!(VoteType::from_i32(v).unwrap().to_i32(), v);
        }
        assert_eq!(VoteType::from_i32(11), None);
        assert_eq!(VoteType::from_i32(-1), None);
    }

    fn sample_entry(variant: u8) -> ClientListEntry {
        match variant {
            0 => ClientListEntry {
                name: "Captain".to_owned(),
                preferred_job: "captain".to_owned(),
                team_id: CharacterTeamType::Team1,
                preferred_team: CharacterTeamType::Team1,
                name_id: 3,
                account_id: Some("STEAM_1:2:3".to_owned()),
                other_matching_ids: vec!["EPIC_abc".to_owned(), "STEAM_1:0:9".to_owned()],
                session_id: 1,
                character_id: 0x2041,
                karma: 100.0,
                muted: false,
                in_game: true,
                has_permissions: true,
                is_owner: true,
                is_downloading: false,
            },
            _ => ClientListEntry {
                name: "Новичок こんにちは".to_owned(),
                preferred_job: String::new(),
                team_id: CharacterTeamType::None,
                preferred_team: CharacterTeamType::FriendlyNpc,
                name_id: 0,
                account_id: None,
                other_matching_ids: Vec::new(),
                session_id: 255,
                character_id: 0,
                karma: 42.5,
                muted: true,
                in_game: false,
                has_permissions: false,
                is_owner: false,
                is_downloading: true,
            },
        }
    }

    #[test]
    fn a_single_entry_round_trips_through_the_struct_serializer() {
        for v in 0..=1 {
            let entry = sample_entry(v);
            let bytes = to_bytes(&entry);
            let got: ClientListEntry = crate::netstruct::from_bytes(&bytes).unwrap();
            assert_eq!(got, entry);
        }
    }

    #[test]
    fn the_client_list_segment_round_trips() {
        let segment = ClientListSegment {
            update_id: 0xABCD,
            team1_count: 1,
            team2_count: 1,
            clients: vec![sample_entry(0), sample_entry(1)],
        };
        let mut w = BitWriter::new();
        segment.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(ClientListSegment::read(&mut r).unwrap(), segment);
    }

    #[test]
    fn an_empty_client_list_round_trips() {
        let segment = ClientListSegment {
            update_id: 7,
            team1_count: 0,
            team2_count: 0,
            clients: Vec::new(),
        };
        let mut w = BitWriter::new();
        segment.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        let got = ClientListSegment::read(&mut r).unwrap();
        assert_eq!(got, segment);
        assert!(got.clients.is_empty());
    }

    #[test]
    fn a_client_list_rides_in_a_server_update() {
        use crate::headers::ServerNetSegment;
        use crate::segment_table::read_segment_table;
        use crate::update::{ServerUpdate, read_server_update, write_server_update};

        let segment = ClientListSegment {
            update_id: 5,
            team1_count: 2,
            team2_count: 0,
            clients: vec![sample_entry(0)],
        };

        let mut w = BitWriter::new();
        let mut table = write_server_update(&mut w, ServerUpdate::Lobby);
        table.start_new_segment(&w, ServerNetSegment::ClientList);
        segment.write(&mut w);
        table.finish(&mut w);
        let bytes = w.finish();

        let mut r = BitReader::new(&bytes);
        assert_eq!(read_server_update(&mut r).unwrap(), ServerUpdate::Lobby);
        let entries = read_segment_table::<ServerNetSegment>(&mut r).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, ServerNetSegment::ClientList);
        r.set_bit_position(entries[0].start_bit);
        assert_eq!(ClientListSegment::read(&mut r).unwrap(), segment);
    }
}
