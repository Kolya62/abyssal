// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Messages over Steam's relay: how they are framed, cut up and put together.
//!
//! Rules: `docs/specs/net-steam.md` §3. What the two sides do with them: [`client`], [`server`].

pub mod client;
pub mod flood;
pub mod server;

use std::collections::HashMap;

use crate::bitstream::BitReader;
use crate::compress::{prepare_for_sending, read_incoming};
use crate::error::NetResult;
use crate::headers::{ConnectionInitialization, DeliveryMethod, DisconnectReason, PacketHeader};
use crate::netstruct::{NetRead, NetSerialize, NetWrite, from_reader, to_bytes};
use crate::peer::PeerPacketHeaders;
use crate::structs::{PeerDisconnect, read_peer_message, write_peer_message};

/// The most bytes of a piece.
pub const PIECE: usize = 1100;
/// A message of this size or more is sent reliably, whatever was meant.
const TOO_LARGE: usize = 1170 - 4;
/// The most messages in the making from one player.
const MOST_UNFINISHED: usize = 64;
/// The largest message that is put together.
const MOST_BYTES: usize = 10 * 1024 * 1024;

/// A piece of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// Which it is, from 0.
    pub number: u16,
    /// How many there are.
    pub count: u16,
    /// Which message it belongs to.
    pub message: u16,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

impl NetSerialize for Piece {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_u16(self.number);
        w.write_u16(self.count);
        w.write_u16(self.message);
        w.write_array_len(self.bytes.len(), PIECE as i32);
        w.write_bytes(&self.bytes);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        let (number, count, message) = (r.read_u16()?, r.read_u16()?, r.read_u16()?);
        let len = r.read_array_len(PIECE as i32)?;
        let bytes = r.read_bytes(len)?;
        Ok(Self {
            number,
            count,
            message,
            bytes,
        })
    }
}

/// Puts messages together.
#[derive(Debug, Clone, Default)]
pub struct Gatherer {
    unfinished: HashMap<u16, Vec<Option<Vec<u8>>>>,
}

impl Gatherer {
    /// Takes a piece; returns the message once its last piece is there. Pieces that contradict the
    /// others are dropped.
    pub fn take(&mut self, piece: Piece) -> Option<Vec<u8>> {
        let count = usize::from(piece.count);
        let known = self.unfinished.contains_key(&piece.message);
        if count == 0 || count * PIECE > MOST_BYTES || piece.bytes.len() > PIECE {
            return None;
        }
        if !known && self.unfinished.len() >= MOST_UNFINISHED {
            tracing::debug!("too many messages in pieces at once");
            return None;
        }
        let pieces = { self.unfinished.entry(piece.message) }.or_insert_with(|| vec![None; count]);
        if pieces.len() != count {
            return None;
        }
        *pieces.get_mut(usize::from(piece.number))? = Some(piece.bytes);
        if pieces.iter().any(Option::is_none) {
            return None;
        }
        let pieces = self.unfinished.remove(&piece.message)?;
        Some(pieces.into_iter().flatten().flatten().collect())
    }
}

/// A message ready for Steam, and whether it has to arrive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// Steam sends it until it has arrived.
    pub reliable: bool,
}

fn packet(
    flags: PacketHeader,
    step: Option<ConnectionInitialization>,
    delivery: DeliveryMethod,
    body: &[u8],
) -> Packet {
    let headers = PeerPacketHeaders {
        delivery_method: delivery,
        packet_header: flags,
        initialization: step,
    };
    let mut bytes = to_bytes(&headers);
    bytes.extend_from_slice(body);
    let reliable = delivery == DeliveryMethod::Reliable || bytes.len() >= TOO_LARGE;
    Packet { bytes, reliable }
}

/// A side of a connection: it differs in one flag and in how steps are packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The player who joins.
    Client,
    /// The player who hosts.
    Server,
}

impl Side {
    fn flag(self) -> PacketHeader {
        match self {
            Self::Client => PacketHeader::NONE,
            Self::Server => PacketHeader::IS_SERVER_MESSAGE,
        }
    }
}

/// Writes what one side sends to the other.
#[derive(Debug, Clone)]
pub struct Writer {
    side: Side,
    /// The number of the next message in pieces.
    next: u16,
}

impl Writer {
    /// For a new connection.
    #[must_use]
    pub fn new(side: Side) -> Self {
        Self { side, next: 0 }
    }

    /// A step of the handshake.
    #[must_use]
    pub fn step(&self, step: ConnectionInitialization, body: &[u8]) -> Packet {
        let flags = PacketHeader::IS_CONNECTION_INITIALIZATION_STEP | self.side.flag();
        let body = match self.side {
            Side::Client => body.to_vec(),
            Side::Server => wrap_step(body),
        };
        packet(flags, Some(step), DeliveryMethod::Reliable, &body)
    }

    /// A message of the game, in one packet or in several.
    #[must_use]
    pub fn message(
        &mut self,
        payload: &[u8],
        delivery: DeliveryMethod,
        compress: bool,
    ) -> Vec<Packet> {
        let prepared = prepare_for_sending(payload, compress);
        if prepared.data.len() <= PIECE {
            let packed = if prepared.compressed {
                PacketHeader::IS_COMPRESSED
            } else {
                PacketHeader::NONE
            };
            let body = write_peer_message(&prepared.data);
            return vec![packet(packed | self.side.flag(), None, delivery, &body)];
        }
        let Ok(count) = u16::try_from(payload.len().div_ceil(PIECE)) else {
            tracing::error!("a message of {} bytes is too large", payload.len());
            return Vec::new();
        };
        let message = self.next;
        self.next = self.next.wrapping_add(1);
        let flags = PacketHeader::IS_DATA_FRAGMENT | self.side.flag();
        let pieces = (0..count).zip(payload.chunks(PIECE));
        pieces
            .map(|(number, bytes)| {
                let piece = Piece {
                    number,
                    count,
                    message,
                    bytes: bytes.to_vec(),
                };
                packet(flags, None, DeliveryMethod::Reliable, &to_bytes(&piece))
            })
            .collect()
    }

    /// The end of the connection.
    #[must_use]
    pub fn goodbye(&self, why: &PeerDisconnect) -> Packet {
        let flags = PacketHeader::IS_DISCONNECT_MESSAGE | self.side.flag();
        packet(flags, None, DeliveryMethod::Reliable, &to_bytes(why))
    }

    /// A sign of life.
    #[must_use]
    pub fn heartbeat(&self) -> Packet {
        let flags = PacketHeader::IS_HEARTBEAT_MESSAGE | self.side.flag();
        packet(flags, None, DeliveryMethod::Unreliable, &[])
    }
}

/// A server's step is packed once more: the number of a lobby, always 0, and the body.
fn wrap_step(body: &[u8]) -> Vec<u8> {
    let mut w = NetWrite::new();
    w.write_array_len(body.len(), crate::structs::ARRAY_MAX_U16);
    w.write_u64(0);
    w.write_bytes(body);
    w.finish()
}

fn unwrap_step(r: &mut BitReader) -> NetResult<Vec<u8>> {
    let mut nr = NetRead::begin(r)?;
    let len = nr.read_array_len(crate::structs::ARRAY_MAX_U16)?;
    nr.read_u64()?;
    nr.read_bytes(len)
}

/// What a message of the other side is.
#[derive(Debug, Clone, PartialEq)]
pub enum Read {
    /// A step of the handshake with its body.
    Step(ConnectionInitialization, Vec<u8>),
    /// A whole message of the game.
    Message(Vec<u8>),
    /// The other side ends the connection.
    Goodbye(PeerDisconnect),
    /// Nothing for the game: a sign of life, a piece of what is not complete, or something that is
    /// not for this side.
    Nothing,
}

/// Reads a message that the other side has sent. `side` is the one that reads.
pub fn read(side: Side, bytes: &[u8], gatherer: &mut Gatherer) -> NetResult<Read> {
    let mut r = BitReader::new(bytes);
    let headers = from_reader::<PeerPacketHeaders>(&mut r)?;
    let flags = headers.packet_header;
    let from_server = flags.contains(PacketHeader::IS_SERVER_MESSAGE);
    if from_server != (side == Side::Client) {
        return Ok(Read::Nothing);
    }
    let goodbye = flags.contains(PacketHeader::IS_DISCONNECT_MESSAGE);
    let alive = flags.contains(PacketHeader::IS_HEARTBEAT_MESSAGE)
        || flags.contains(PacketHeader::IS_DOS_PROTECTION_MESSAGE);
    // A server looks for the end first and does not mind why.
    if goodbye && side == Side::Server {
        let why = PeerDisconnect::with_reason(DisconnectReason::Disconnected);
        return Ok(Read::Goodbye(why));
    }
    if side == Side::Server && alive {
        return Ok(Read::Nothing);
    }
    if flags.is_connection_initialization_step() {
        let Some(step) = headers.initialization else {
            return match side {
                Side::Client => Ok(Read::Nothing),
                Side::Server => Err(crate::error::NetError::Malformed(
                    "a step that is none".to_owned(),
                )),
            };
        };
        let body = match side {
            Side::Client => unwrap_step(&mut r)?,
            Side::Server => {
                let rest = r.bits_remaining() / 8;
                r.read_bytes(rest)?
            }
        };
        return Ok(Read::Step(step, body));
    }
    if flags.contains(PacketHeader::IS_DATA_FRAGMENT) {
        let whole = gatherer.take(from_reader::<Piece>(&mut r)?);
        return Ok(whole.map_or(Read::Nothing, Read::Message));
    }
    if alive {
        return Ok(Read::Nothing);
    }
    if goodbye {
        return Ok(Read::Goodbye(from_reader::<PeerDisconnect>(&mut r)?));
    }
    let buffer = read_peer_message(&mut r)?;
    Ok(Read::Message(read_incoming(
        &buffer,
        flags.is_compressed(),
    )?))
}

/// The reason of the game for the end of a connection by Steam.
#[must_use]
pub fn reason_of(reason: abyssal_steam::CloseReason) -> PeerDisconnect {
    use abyssal_steam::CloseReason;
    PeerDisconnect::with_reason(match reason {
        CloseReason::Closed => DisconnectReason::Disconnected,
        CloseReason::TimedOut => DisconnectReason::SteamP2PTimeOut,
        CloseReason::Failed => DisconnectReason::SteamP2PError,
        CloseReason::Unknown => DisconnectReason::Unknown,
    })
}

#[cfg(test)]
mod tests;
