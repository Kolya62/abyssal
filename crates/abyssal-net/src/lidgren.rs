// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Lidgren.Network UDP message framing (MIT; `THIRD_PARTY_NOTICES.md`).
//!
//! Rules: `docs/specs/net-lidgren.md`. A UDP packet is a sequence of messages, each a 5-byte
//! header, an optional fragmentation header, then payload bytes. This module encodes and
//! decodes that framing; the live connection state machine (channels, acks, resends,
//! handshake, heartbeats, MTU) is separate.

use crate::error::{NetError, NetResult};

/// Size of a message header in bytes (`NetConstants.HeaderByteSize`).
pub const HEADER_BYTE_SIZE: usize = 5;
/// Channels per delivery method (`NetConstants.NetChannelsPerDeliveryMethod`).
pub const CHANNELS_PER_DELIVERY_METHOD: u8 = 32;
/// Sequence numbers per channel (`NetConstants.NumSequenceNumbers`).
pub const NUM_SEQUENCE_NUMBERS: u16 = 1024;

/// Bytes needed to hold `bits` bits (`NetUtility.BytesToHoldBits`).
#[must_use]
pub fn bytes_to_hold_bits(bits: u32) -> usize {
    (bits as usize).div_ceil(8)
}

/// A Lidgren message type (the first header byte, `NetMessageType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MessageType(pub u8);

#[allow(missing_docs)] // The names are the protocol's (NetMessageType.cs).
impl MessageType {
    pub const UNCONNECTED: Self = Self(0);
    pub const USER_UNRELIABLE: Self = Self(1);
    pub const USER_SEQUENCED_1: Self = Self(2);
    pub const USER_RELIABLE_UNORDERED: Self = Self(34);
    pub const USER_RELIABLE_SEQUENCED_1: Self = Self(35);
    pub const USER_RELIABLE_ORDERED_1: Self = Self(67);
    pub const LIBRARY_ERROR: Self = Self(128);
    pub const PING: Self = Self(129);
    pub const PONG: Self = Self(130);
    pub const CONNECT: Self = Self(131);
    pub const CONNECT_RESPONSE: Self = Self(132);
    pub const CONNECTION_ESTABLISHED: Self = Self(133);
    pub const ACKNOWLEDGE: Self = Self(134);
    pub const DISCONNECT: Self = Self(135);
    pub const DISCOVERY: Self = Self(136);
    pub const DISCOVERY_RESPONSE: Self = Self(137);
    pub const NAT_PUNCH_MESSAGE: Self = Self(138);
    pub const NAT_INTRODUCTION: Self = Self(139);
    pub const EXPAND_MTU_REQUEST: Self = Self(140);
    pub const EXPAND_MTU_SUCCESS: Self = Self(141);
}

impl MessageType {
    /// The user type for a reliable-ordered `channel` (0..32).
    #[must_use]
    pub fn user_reliable_ordered(channel: u8) -> Self {
        Self(Self::USER_RELIABLE_ORDERED_1.0 + channel)
    }

    /// The user type for a reliable-sequenced `channel` (0..32).
    #[must_use]
    pub fn user_reliable_sequenced(channel: u8) -> Self {
        Self(Self::USER_RELIABLE_SEQUENCED_1.0 + channel)
    }

    /// The user type for a sequenced `channel` (0..32).
    #[must_use]
    pub fn user_sequenced(channel: u8) -> Self {
        Self(Self::USER_SEQUENCED_1.0 + channel)
    }

    /// True for a library control message (type >= 128).
    #[must_use]
    pub fn is_library(self) -> bool {
        self.0 >= Self::LIBRARY_ERROR.0
    }

    /// True for a user (application) message (types 1..=98).
    #[must_use]
    pub fn is_user(self) -> bool {
        self.0 >= Self::USER_UNRELIABLE.0 && self.0 <= 98
    }
}

fn varint_len(mut v: u32) -> usize {
    let mut n = 1;
    while v >= 0x80 {
        n += 1;
        v >>= 7;
    }
    n
}

fn write_varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn read_varint(buf: &[u8], mut ptr: usize) -> NetResult<(u32, usize)> {
    let mut result = 0u32;
    let mut shift = 0u32;
    loop {
        let b = *buf.get(ptr).ok_or_else(|| {
            NetError::Malformed("fragmentation header runs past the packet".into())
        })?;
        ptr += 1;
        result |= u32::from(b & 0x7f).wrapping_shl(shift & 31);
        shift += 7;
        if b & 0x80 == 0 {
            break;
        }
        if shift >= 35 {
            return Err(NetError::Malformed("fragmentation var-int too long".into()));
        }
    }
    Ok((result, ptr))
}

/// The fragmentation header of a fragmented message: four base-128 var-ints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FragmentHeader {
    /// Which group of fragments this belongs to.
    pub group: u32,
    /// Total bit length of the whole (reassembled) message.
    pub total_bits: u32,
    /// Byte size of each chunk.
    pub chunk_byte_size: u32,
    /// This chunk's index within the group.
    pub chunk_number: u32,
}

impl FragmentHeader {
    /// Encoded length in bytes.
    #[must_use]
    pub fn encoded_len(&self) -> usize {
        varint_len(self.group)
            + varint_len(self.total_bits)
            + varint_len(self.chunk_byte_size)
            + varint_len(self.chunk_number)
    }

    fn write(&self, out: &mut Vec<u8>) {
        write_varint(out, self.group);
        write_varint(out, self.total_bits);
        write_varint(out, self.chunk_byte_size);
        write_varint(out, self.chunk_number);
    }

    fn read(buf: &[u8]) -> NetResult<(Self, usize)> {
        let (group, p) = read_varint(buf, 0)?;
        let (total_bits, p) = read_varint(buf, p)?;
        let (chunk_byte_size, p) = read_varint(buf, p)?;
        let (chunk_number, p) = read_varint(buf, p)?;
        Ok((
            Self {
                group,
                total_bits,
                chunk_byte_size,
                chunk_number,
            },
            p,
        ))
    }
}

/// One message as it sits in a UDP packet: its type, sequence number, optional fragmentation
/// header, and the data chunk (with its exact bit length, so it re-encodes identically).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMessage {
    /// The message type (first header byte).
    pub message_type: MessageType,
    /// The 15-bit sequence number.
    pub sequence_number: u16,
    /// The fragmentation header, if this message is a fragment.
    pub fragment: Option<FragmentHeader>,
    /// Bit length of the data chunk (excludes the fragmentation header).
    pub payload_bits: u32,
    /// The data chunk, `bytes_to_hold_bits(payload_bits)` bytes.
    pub payload: Vec<u8>,
}

impl RawMessage {
    /// An unfragmented message carrying `payload_bits` bits in `payload`.
    #[must_use]
    pub fn unfragmented(
        message_type: MessageType,
        sequence_number: u16,
        payload_bits: u32,
        payload: Vec<u8>,
    ) -> Self {
        debug_assert_eq!(payload.len(), bytes_to_hold_bits(payload_bits));
        Self {
            message_type,
            sequence_number,
            fragment: None,
            payload_bits,
            payload,
        }
    }

    /// A control message with a byte payload (bit length = `payload.len() * 8`).
    #[must_use]
    pub fn control(message_type: MessageType, sequence_number: u16, payload: Vec<u8>) -> Self {
        let payload_bits = (payload.len() * 8) as u32;
        Self {
            message_type,
            sequence_number,
            fragment: None,
            payload_bits,
            payload,
        }
    }

    /// Appends this message's bytes to `out`.
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.push(self.message_type.0);
        let frag = u16::from(self.fragment.is_some());
        let low = ((self.sequence_number << 1) | frag) as u8;
        out.push(low);
        out.push((self.sequence_number >> 7) as u8);

        let frag_len = self.fragment.map_or(0, |f| f.encoded_len());
        let stored_bits = self.payload_bits + (frag_len as u32) * 8;
        out.push(stored_bits as u8);
        out.push((stored_bits >> 8) as u8);

        if let Some(f) = &self.fragment {
            f.write(out);
        }
        out.extend_from_slice(&self.payload);
    }
}

/// Decodes every message in a UDP packet.
pub fn read_packet(buf: &[u8]) -> NetResult<Vec<RawMessage>> {
    let mut messages = Vec::new();
    let mut ptr = 0usize;
    while ptr < buf.len() {
        if ptr + HEADER_BYTE_SIZE > buf.len() {
            return Err(NetError::Malformed(
                "packet ends inside a message header".into(),
            ));
        }
        let message_type = MessageType(buf[ptr]);
        let low = buf[ptr + 1];
        let high = buf[ptr + 2];
        let frag_flag = low & 1 == 1;
        let sequence_number = u16::from(low >> 1) | (u16::from(high) << 7);
        let stored_bits = u32::from(buf[ptr + 3]) | (u32::from(buf[ptr + 4]) << 8);
        ptr += HEADER_BYTE_SIZE;

        let span_len = bytes_to_hold_bits(stored_bits);
        if ptr + span_len > buf.len() {
            return Err(NetError::Malformed("packet ends inside a payload".into()));
        }
        let span = &buf[ptr..ptr + span_len];

        let (fragment, data_offset) = if frag_flag {
            let (fh, consumed) = FragmentHeader::read(span)?;
            (Some(fh), consumed)
        } else {
            (None, 0)
        };
        let payload_bits = stored_bits.saturating_sub((data_offset as u32) * 8);
        messages.push(RawMessage {
            message_type,
            sequence_number,
            fragment,
            payload_bits,
            payload: span[data_offset..].to_vec(),
        });
        ptr += span_len;
    }
    Ok(messages)
}

/// Encodes a sequence of messages into one UDP packet.
#[must_use]
pub fn write_packet(messages: &[RawMessage]) -> Vec<u8> {
    let mut out = Vec::new();
    for m in messages {
        m.encode(&mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_to_hold_bits_rounds_up() {
        assert_eq!(bytes_to_hold_bits(0), 0);
        assert_eq!(bytes_to_hold_bits(1), 1);
        assert_eq!(bytes_to_hold_bits(8), 1);
        assert_eq!(bytes_to_hold_bits(9), 2);
    }

    #[test]
    fn a_connect_with_no_payload_is_five_header_bytes() {
        let m = RawMessage::control(MessageType::CONNECT, 0, Vec::new());
        let bytes = write_packet(std::slice::from_ref(&m));
        assert_eq!(bytes, vec![131, 0, 0, 0, 0]);
        let back = read_packet(&bytes).unwrap();
        assert_eq!(back, vec![m]);
    }

    #[test]
    fn sequence_number_crosses_the_byte_boundary() {
        let m = RawMessage::control(MessageType::USER_RELIABLE_ORDERED_1, 300, vec![0xAB, 0xCD]);
        let bytes = write_packet(std::slice::from_ref(&m));
        // low = (300<<1)&0xFF = 0x58 = 88, high = 300>>7 = 2.
        assert_eq!(bytes[1], 88);
        assert_eq!(bytes[2], 2);
        let back = read_packet(&bytes).unwrap();
        assert_eq!(back[0].sequence_number, 300);
        assert_eq!(back, vec![m]);
    }

    #[test]
    fn several_messages_in_one_packet_round_trip() {
        let messages = vec![
            RawMessage::control(MessageType::PING, 1, vec![0x01]),
            RawMessage::control(MessageType::USER_UNRELIABLE, 2, vec![1, 2, 3, 4, 5]),
            RawMessage::control(MessageType::ACKNOWLEDGE, 1023, vec![0xFF, 0x00]),
        ];
        let bytes = write_packet(&messages);
        assert_eq!(read_packet(&bytes).unwrap(), messages);
    }

    #[test]
    fn a_partial_bit_length_payload_round_trips() {
        // 12 bits of data -> 2 bytes, the second only half used.
        let m = RawMessage::unfragmented(MessageType::USER_UNRELIABLE, 7, 12, vec![0xFF, 0x0F]);
        let bytes = write_packet(std::slice::from_ref(&m));
        assert_eq!(read_packet(&bytes).unwrap(), vec![m]);
    }

    #[test]
    fn a_fragmented_message_round_trips_with_the_header_in_the_bit_length() {
        let fragment = FragmentHeader {
            group: 200,          // multi-byte var-int
            total_bits: 100_000, // multi-byte var-int
            chunk_byte_size: 1000,
            chunk_number: 5,
        };
        let data = vec![0xDE, 0xAD, 0xBE, 0xEF];
        let m = RawMessage {
            message_type: MessageType::user_reliable_ordered(3),
            sequence_number: 42,
            fragment: Some(fragment),
            payload_bits: (data.len() * 8) as u32,
            payload: data,
        };
        let bytes = write_packet(std::slice::from_ref(&m));
        // The fragment flag is bit 0 of byte 1.
        assert_eq!(bytes[1] & 1, 1);
        // Stored bit length accounts for the fragmentation header bytes.
        let stored = u32::from(bytes[3]) | (u32::from(bytes[4]) << 8);
        assert_eq!(stored, m.payload_bits + (fragment.encoded_len() as u32) * 8);
        assert_eq!(read_packet(&bytes).unwrap(), vec![m]);
    }

    #[test]
    fn a_truncated_packet_is_malformed() {
        assert!(read_packet(&[131, 0]).is_err()); // header cut short
        // Header says 10 payload bytes but none follow.
        assert!(read_packet(&[1, 0, 0, 80, 0]).is_err());
    }

    #[test]
    fn channel_to_type_mapping() {
        assert_eq!(MessageType::user_reliable_ordered(0), MessageType(67));
        assert_eq!(MessageType::user_reliable_ordered(31), MessageType(98));
        assert!(MessageType::CONNECT.is_library());
        assert!(MessageType::USER_UNRELIABLE.is_user());
        assert!(!MessageType::CONNECT.is_user());
    }
}
