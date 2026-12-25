// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby / in-game update message envelope.
//!
//! Rules: `docs/specs/net-ingame-framing.md` ("The update message envelope"). Each update is a
//! packet-header byte, a few fixed leading fields, and a segment table (`segment_table.rs`) whose
//! segments carry the payload. There are four shapes: client→server lobby and in-game, and
//! server→client lobby and in-game. This module owns the header byte and the leading fields and
//! hands back a started [`SegmentTableWriter`]; the segment *contents* are the game session's job.

use crate::bitstream::{BitReader, BitWriter};
use crate::error::{NetError, NetResult};
use crate::headers::{ClientNetSegment, ClientPacketHeader, ServerNetSegment, ServerPacketHeader};
use crate::segment_table::SegmentTableWriter;

/// A client→server update and its leading fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientUpdate {
    /// A lobby update (`ClientPacketHeader::UpdateLobby`); no leading fields.
    Lobby,
    /// An in-game update (`ClientPacketHeader::UpdateIngame`).
    Ingame {
        /// Whether the client has finished mid-round entity-event syncing. Written as one bit
        /// followed by padding to the next byte.
        mid_round_syncing_done: bool,
    },
}

/// A server→client update and its leading fields.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ServerUpdate {
    /// A lobby update (`ServerPacketHeader::UpdateLobby`); no leading fields.
    Lobby,
    /// An in-game update (`ServerPacketHeader::UpdateIngame`).
    Ingame {
        /// The server's send time (`f32`), used to offset entity interpolation.
        sending_time: f32,
        /// Seconds left before the round ends (`f32`).
        end_round_time_remaining: f32,
        /// How long the round has run on the server (`f32`).
        server_round_duration: f32,
    },
}

/// Writes a client update's header byte and leading fields, then returns a started segment-table
/// writer positioned for the first segment. Write each segment's content after
/// [`SegmentTableWriter::start_new_segment`], then call [`SegmentTableWriter::finish`].
pub fn write_client_update(
    w: &mut BitWriter,
    kind: ClientUpdate,
) -> SegmentTableWriter<ClientNetSegment> {
    match kind {
        ClientUpdate::Lobby => w.write_byte(ClientPacketHeader::UpdateLobby.to_u8()),
        ClientUpdate::Ingame {
            mid_round_syncing_done,
        } => {
            w.write_byte(ClientPacketHeader::UpdateIngame.to_u8());
            w.write_bool(mid_round_syncing_done);
            w.write_pad_bits();
        }
    }
    SegmentTableWriter::start_writing(w)
}

/// Writes a server update's header byte and leading fields, then returns a started segment-table
/// writer.
pub fn write_server_update(
    w: &mut BitWriter,
    kind: ServerUpdate,
) -> SegmentTableWriter<ServerNetSegment> {
    match kind {
        ServerUpdate::Lobby => w.write_byte(ServerPacketHeader::UpdateLobby.to_u8()),
        ServerUpdate::Ingame {
            sending_time,
            end_round_time_remaining,
            server_round_duration,
        } => {
            w.write_byte(ServerPacketHeader::UpdateIngame.to_u8());
            w.write_f32(sending_time);
            w.write_f32(end_round_time_remaining);
            w.write_f32(server_round_duration);
        }
    }
    SegmentTableWriter::start_writing(w)
}

/// Reads a client update's header byte and leading fields. On return the reader is positioned at
/// the segment table; read it with `read_segment_table::<ClientNetSegment>`. A header byte that is
/// not a lobby/in-game update is `Malformed` (the caller dispatches other packet types itself).
pub fn read_client_update(r: &mut BitReader) -> NetResult<ClientUpdate> {
    let header = ClientPacketHeader::from_u8(r.read_byte()?)?;
    match header {
        ClientPacketHeader::UpdateLobby => Ok(ClientUpdate::Lobby),
        ClientPacketHeader::UpdateIngame => {
            let mid_round_syncing_done = r.read_bool()?;
            r.read_pad_bits();
            Ok(ClientUpdate::Ingame {
                mid_round_syncing_done,
            })
        }
        other => Err(NetError::Malformed(format!(
            "expected a lobby or in-game update, got {other:?}"
        ))),
    }
}

/// Reads a server update's header byte and leading fields. On return the reader is positioned at
/// the segment table; read it with `read_segment_table::<ServerNetSegment>`.
pub fn read_server_update(r: &mut BitReader) -> NetResult<ServerUpdate> {
    let header = ServerPacketHeader::from_u8(r.read_byte()?)?;
    match header {
        ServerPacketHeader::UpdateLobby => Ok(ServerUpdate::Lobby),
        ServerPacketHeader::UpdateIngame => {
            let sending_time = r.read_f32()?;
            let end_round_time_remaining = r.read_f32()?;
            let server_round_duration = r.read_f32()?;
            Ok(ServerUpdate::Ingame {
                sending_time,
                end_round_time_remaining,
                server_round_duration,
            })
        }
        other => Err(NetError::Malformed(format!(
            "expected a lobby or in-game update, got {other:?}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{ChatMessageType, ChatMode, ClientChatMessage};
    use crate::segment_table::read_segment_table;

    #[test]
    fn client_lobby_update_envelope_round_trips() {
        let mut w = BitWriter::new();
        let mut table = write_client_update(&mut w, ClientUpdate::Lobby);
        table.start_new_segment(&w, ClientNetSegment::SyncIds);
        w.write_u16(0xAAAA);
        table.finish(&mut w);
        let bytes = w.finish();

        let mut r = BitReader::new(&bytes);
        assert_eq!(read_client_update(&mut r).unwrap(), ClientUpdate::Lobby);
        let entries = read_segment_table::<ClientNetSegment>(&mut r).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, ClientNetSegment::SyncIds);
        r.set_bit_position(entries[0].start_bit);
        assert_eq!(r.read_u16().unwrap(), 0xAAAA);
    }

    #[test]
    fn client_ingame_update_carries_the_leading_flag_and_chat() {
        let chat = ClientChatMessage {
            net_state_id: 9,
            kind: ChatMessageType::Default,
            mode: ChatMode::Local,
            text: "ready".to_owned(),
            order: None,
        };

        let mut w = BitWriter::new();
        let mut table = write_client_update(
            &mut w,
            ClientUpdate::Ingame {
                mid_round_syncing_done: true,
            },
        );
        table.start_new_segment(&w, ClientNetSegment::SyncIds);
        w.write_u16(0x0102);
        w.write_u16(0x0304);
        table.start_new_segment(&w, ClientNetSegment::SpectatingPos);
        // Deliberately non-byte-aligned content inside the table.
        w.write_bool(true);
        w.write_f32(12.5);
        table.start_new_segment(&w, ClientNetSegment::ChatMessage);
        chat.write(&mut w).unwrap();
        table.finish(&mut w);
        let bytes = w.finish();

        let mut r = BitReader::new(&bytes);
        assert_eq!(
            read_client_update(&mut r).unwrap(),
            ClientUpdate::Ingame {
                mid_round_syncing_done: true
            }
        );
        let entries = read_segment_table::<ClientNetSegment>(&mut r).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].id, ClientNetSegment::SyncIds);
        assert_eq!(entries[1].id, ClientNetSegment::SpectatingPos);
        assert_eq!(entries[2].id, ClientNetSegment::ChatMessage);

        r.set_bit_position(entries[0].start_bit);
        assert_eq!(r.read_u16().unwrap(), 0x0102);
        assert_eq!(r.read_u16().unwrap(), 0x0304);

        r.set_bit_position(entries[1].start_bit);
        assert!(r.read_bool().unwrap());
        assert_eq!(r.read_f32().unwrap(), 12.5);

        r.set_bit_position(entries[2].start_bit);
        assert_eq!(ClientChatMessage::read(&mut r).unwrap(), chat);
    }

    #[test]
    fn server_lobby_and_ingame_envelopes_round_trip() {
        // Lobby: no leading fields.
        let mut w = BitWriter::new();
        let mut table = write_server_update(&mut w, ServerUpdate::Lobby);
        table.start_new_segment(&w, ServerNetSegment::ClientList);
        w.write_u16(3);
        table.finish(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(read_server_update(&mut r).unwrap(), ServerUpdate::Lobby);
        let entries = read_segment_table::<ServerNetSegment>(&mut r).unwrap();
        assert_eq!(entries[0].id, ServerNetSegment::ClientList);

        // In-game: three leading floats.
        let kind = ServerUpdate::Ingame {
            sending_time: 1.25,
            end_round_time_remaining: 300.0,
            server_round_duration: 42.5,
        };
        let mut w = BitWriter::new();
        let mut table = write_server_update(&mut w, kind);
        table.start_new_segment(&w, ServerNetSegment::SyncIds);
        w.write_u16(7);
        table.finish(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(read_server_update(&mut r).unwrap(), kind);
        let entries = read_segment_table::<ServerNetSegment>(&mut r).unwrap();
        assert_eq!(entries[0].id, ServerNetSegment::SyncIds);
        r.set_bit_position(entries[0].start_bit);
        assert_eq!(r.read_u16().unwrap(), 7);
    }

    #[test]
    fn a_non_update_header_byte_is_rejected() {
        let mut w = BitWriter::new();
        w.write_byte(ClientPacketHeader::Voice.to_u8());
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert!(read_client_update(&mut r).is_err());
    }
}
