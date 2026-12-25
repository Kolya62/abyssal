// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The bytes of messages over the relay.

use super::*;
use crate::netstruct::from_bytes;
use crate::structs::ServerPeerPassword;

/// Packs bits as the headers do: the least significant first, the end marked in the last byte.
fn headers(delivery: u8, flags: u8, step: Option<u8>) -> Vec<u8> {
    let mut bits = vec![delivery & 1];
    bits.extend((0..7).map(|k| flags >> k & 1));
    match step {
        None => bits.push(0),
        Some(step) => {
            bits.push(1);
            bits.extend((0..3).map(|k| step >> k & 1));
        }
    }
    let mut out: Vec<u8> = { bits.chunks(7) }
        .map(|seven| seven.iter().enumerate().map(|(k, b)| b << k).sum())
        .collect();
    if let Some(last) = out.last_mut() {
        *last |= 0x80;
    }
    out
}

#[test]
fn the_first_message_is_the_header_alone() {
    let step = ConnectionInitialization::ConnectionStarted;
    let hello = Writer::new(Side::Client).step(step, &[]);
    assert!(hello.reliable);
    let expected = headers(1, 0x2, Some(crate::netstruct::NetEnum::to_i32(step) as u8));
    assert_eq!(hello.bytes, expected);
}

#[test]
fn a_servers_step_is_wrapped() {
    let writer = Writer::new(Side::Server);
    let step = ConnectionInitialization::Password;
    let body = to_bytes(&ServerPeerPassword {
        salt: Some(7),
        retries_left: Some(1),
    });
    let packet = writer.step(step, &body);
    let header = headers(
        1,
        0x2 | 0x8,
        Some(crate::netstruct::NetEnum::to_i32(step) as u8),
    );
    assert_eq!(packet.bytes[..header.len()], header);
    // The length in the bits, then the lobby and the body as they are.
    let rest = &packet.bytes[header.len()..];
    let end = rest.len() - body.len();
    assert_eq!(rest[end..], body);
    assert_eq!(rest[end - 8..end], [0; 8]);
    let mut gatherer = Gatherer::default();
    let read = read(Side::Client, &packet.bytes, &mut gatherer).unwrap();
    assert_eq!(read, Read::Step(step, body));
}

#[test]
fn a_client_answers_plainly() {
    let step = ConnectionInitialization::Password;
    let packet = Writer::new(Side::Client).step(step, &[1, 2, 3]);
    let read = read(Side::Server, &packet.bytes, &mut Gatherer::default()).unwrap();
    assert_eq!(read, Read::Step(step, vec![1, 2, 3]));
}

/// What a side reads of what the other has sent.
fn through(from: Side, packets: &[Packet]) -> Vec<Read> {
    let to = match from {
        Side::Client => Side::Server,
        Side::Server => Side::Client,
    };
    let mut gatherer = Gatherer::default();
    let read = |p: &Packet| read(to, &p.bytes, &mut gatherer).unwrap();
    let all = packets.iter().map(read);
    all.filter(|r| *r != Read::Nothing).collect()
}

/// Bytes that cannot be compressed.
fn noise(len: usize) -> Vec<u8> {
    let mut x = 12345u32;
    let next = |_| {
        x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (x >> 16) as u8
    };
    (0..len).map(next).collect()
}

#[test]
fn messages_go_whole_packed_or_in_pieces() {
    for side in [Side::Client, Side::Server] {
        let mut writer = Writer::new(side);
        let mut send = |payload: &[u8]| {
            let packets = writer.message(payload, DeliveryMethod::Unreliable, true);
            assert_eq!(through(side, &packets), [Read::Message(payload.to_vec())]);
            packets
        };
        let short = send(&[1, 2, 3]);
        assert!(short.len() == 1 && !short[0].reliable);
        // Short enough only when packed.
        let packed = send(&[7; 5000]);
        assert!(packed.len() == 1 && packed[0].bytes.len() < 200);
        // Whole, but too large to be lost.
        assert_eq!(send(&noise(1100)).len(), 1);
        let pieces = send(&noise(1101));
        assert_eq!(pieces.len(), 2);
        assert!(pieces.iter().all(|p| p.reliable));
        assert_eq!(send(&noise(4 * 1100)).len(), 4);
    }
}

#[test]
fn a_piece_has_its_numbers_before_its_bytes() {
    let mut writer = Writer::new(Side::Client);
    let payload = noise(2300);
    for message in 0..2u8 {
        let packets = writer.message(&payload, DeliveryMethod::Reliable, false);
        let header = headers(1, 0x20, None);
        for (k, packet) in packets.iter().enumerate() {
            let body = &packet.bytes[header.len()..];
            assert_eq!(packet.bytes[..header.len()], header);
            // 1100 takes eleven bits: two bytes of bits, then three numbers.
            assert_eq!(body[2..8], [k as u8, 0, 3, 0, message, 0]);
            let piece: Piece = from_bytes(body).unwrap();
            assert_eq!(
                piece.bytes,
                payload[k * 1100..payload.len().min((k + 1) * 1100)]
            );
        }
    }
}

#[test]
fn pieces_come_in_any_order_and_false_ones_are_dropped() {
    let piece = |message, number, count, byte| Piece {
        number,
        count,
        message,
        bytes: vec![byte; 3],
    };
    let mut gatherer = Gatherer::default();
    assert_eq!(gatherer.take(piece(1, 2, 3, 30)), None);
    assert_eq!(gatherer.take(piece(2, 0, 2, 90)), None);
    assert_eq!(gatherer.take(piece(1, 0, 3, 10)), None);
    // Another count, a number too high, none at all.
    assert_eq!(gatherer.take(piece(1, 1, 4, 99)), None);
    assert_eq!(gatherer.take(piece(1, 3, 3, 99)), None);
    assert_eq!(gatherer.take(piece(3, 0, 0, 99)), None);
    assert_eq!(gatherer.take(piece(4, 0, u16::MAX, 99)), None);
    let whole = gatherer.take(piece(1, 1, 3, 20)).unwrap();
    assert_eq!(whole, [10, 10, 10, 20, 20, 20, 30, 30, 30]);
    // The number may be used again.
    assert_eq!(gatherer.take(piece(1, 0, 1, 5)), Some(vec![5; 3]));

    let mut gatherer = Gatherer::default();
    for message in 0..200 {
        assert_eq!(gatherer.take(piece(message, 0, 2, 1)), None);
    }
    assert_eq!(gatherer.unfinished.len(), MOST_UNFINISHED);
}

#[test]
fn each_side_only_hears_the_other() {
    let mut gatherer = Gatherer::default();
    let why = PeerDisconnect {
        reason: DisconnectReason::Kicked,
        additional_information: "enough".to_owned(),
    };
    let (client, server) = (Writer::new(Side::Client), Writer::new(Side::Server));
    let kicked = server.goodbye(&why).bytes;
    let read_as = |side, bytes: &[u8], g: &mut Gatherer| read(side, bytes, g).unwrap();
    assert_eq!(
        read_as(Side::Client, &kicked, &mut gatherer),
        Read::Goodbye(why.clone())
    );
    assert_eq!(read_as(Side::Server, &kicked, &mut gatherer), Read::Nothing);
    // A server does not mind why somebody leaves.
    let left = PeerDisconnect::with_reason(DisconnectReason::Disconnected);
    assert_eq!(
        read_as(Side::Server, &client.goodbye(&why).bytes, &mut gatherer),
        Read::Goodbye(left)
    );
    let alive = client.heartbeat();
    assert!(!alive.reliable);
    assert_eq!(alive.bytes, headers(0, 0x10, None));
    assert_eq!(
        read_as(Side::Server, &alive.bytes, &mut gatherer),
        Read::Nothing
    );
    assert!(read(Side::Server, &[], &mut gatherer).is_err());
    // A step without a step.
    assert!(read(Side::Server, &headers(1, 0x2, None), &mut gatherer).is_err());
}
