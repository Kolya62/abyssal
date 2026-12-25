// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reliable messages larger than a packet: cutting them up and putting them together again. Ported
//! from Lidgren.Network (MIT, `THIRD_PARTY_NOTICES.md`): `NetPeer.Fragmentation`,
//! `NetFragmentationHelper`.
//!
//! Rules: `docs/specs/net-lidgren.md` ("Fragmentation").

use std::collections::HashMap;

use crate::lidgren::{FragmentHeader, HEADER_BYTE_SIZE, bytes_to_hold_bits};

/// The largest message put together (bytes): nobody may make us reserve more.
const MAX_MESSAGE: usize = 10 * 1024 * 1024;
/// The most messages in the making at once.
const MAX_GROUPS: usize = 64;
/// Group numbers start again from 1 here.
const LAST_GROUP: u32 = 65_534;

/// Cuts messages up.
#[derive(Debug, Clone, Default)]
pub struct Splitter {
    last_group: u32,
}

/// A piece of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// Its header.
    pub header: FragmentHeader,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// The largest chunk with which header and data stay below `mtu`.
fn chunk_size(group: u32, total: usize, mtu: usize) -> usize {
    let header = |chunk: usize, count: usize| {
        FragmentHeader {
            group,
            total_bits: (total * 8) as u32,
            chunk_byte_size: chunk as u32,
            chunk_number: count as u32,
        }
        .encoded_len()
    };
    let naive = mtu - HEADER_BYTE_SIZE - 4;
    let mut chunk = mtu - HEADER_BYTE_SIZE - header(naive, total / naive);
    loop {
        chunk -= 1;
        let size = chunk + header(chunk, total.div_ceil(chunk)) + HEADER_BYTE_SIZE;
        if size + 1 < mtu || chunk <= 1 {
            return chunk;
        }
    }
}

impl Splitter {
    /// Cuts `payload` up if it does not fit into a packet of `mtu` bytes with its header.
    pub fn split(&mut self, payload: &[u8], mtu: usize) -> Option<Vec<Piece>> {
        if payload.len() + HEADER_BYTE_SIZE <= mtu {
            return None;
        }
        self.last_group += 1;
        if self.last_group >= LAST_GROUP {
            self.last_group = 1;
        }
        let group = self.last_group;
        let chunk = chunk_size(group, payload.len(), mtu);
        Some(
            payload
                .chunks(chunk)
                .enumerate()
                .map(|(i, bytes)| Piece {
                    header: FragmentHeader {
                        group,
                        total_bits: (payload.len() * 8) as u32,
                        chunk_byte_size: chunk as u32,
                        chunk_number: i as u32,
                    },
                    bytes: bytes.to_vec(),
                })
                .collect(),
        )
    }
}

#[derive(Debug, Clone)]
struct Group {
    data: Vec<u8>,
    have: Vec<bool>,
}

/// Puts messages together.
#[derive(Debug, Clone, Default)]
pub struct Joiner {
    groups: HashMap<u32, Group>,
}

impl Joiner {
    /// Takes a piece; returns the message once its last piece is there. Pieces that contradict
    /// their header are dropped.
    pub fn take(&mut self, header: &FragmentHeader, bytes: &[u8]) -> Option<(u32, Vec<u8>)> {
        let total = bytes_to_hold_bits(header.total_bits);
        let chunk = header.chunk_byte_size as usize;
        let number = header.chunk_number as usize;
        if header.group == 0 || chunk == 0 || total == 0 || total > MAX_MESSAGE {
            return None;
        }
        let count = total.div_ceil(chunk);
        let known = self.groups.len() < MAX_GROUPS || self.groups.contains_key(&header.group);
        if number >= count || !known {
            tracing::debug!("a piece {number} of {count} is dropped");
            return None;
        }
        let group = self.groups.entry(header.group).or_insert_with(|| Group {
            data: vec![0; total],
            have: vec![false; count],
        });
        if group.data.len() != total || group.have.len() != count {
            return None;
        }
        let start = number * chunk;
        let place = group.data.get_mut(start..start + bytes.len())?;
        place.copy_from_slice(bytes);
        group.have[number] = true;
        if !group.have.iter().all(|&h| h) {
            return None;
        }
        let group = self.groups.remove(&header.group)?;
        Some((header.total_bits, group.data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_message_survives_in_any_order() {
        let payload: Vec<u8> = (0..20_000u32).map(|i| (i * 7) as u8).collect();
        let mut splitter = Splitter::default();
        assert!(splitter.split(&payload[..1000], 1408).is_none());
        let pieces = splitter.split(&payload, 1408).expect("too large");
        for p in &pieces {
            let size = HEADER_BYTE_SIZE + p.header.encoded_len() + p.bytes.len();
            assert!(size < 1408, "{size}");
        }
        let mut joiner = Joiner::default();
        let mut done = None;
        for p in pieces.iter().rev() {
            assert!(done.is_none());
            done = joiner.take(&p.header, &p.bytes);
        }
        assert_eq!(done, Some((160_000, payload)));
        assert!(joiner.groups.is_empty());
    }

    #[test]
    fn false_headers_are_harmless() {
        let mut joiner = Joiner::default();
        let header = |total_bits, chunk_byte_size, chunk_number| FragmentHeader {
            group: 1,
            total_bits,
            chunk_byte_size,
            chunk_number,
        };
        assert!(joiner.take(&header(800, 0, 0), &[1]).is_none());
        assert!(joiner.take(&header(800, 10, 10), &[1; 10]).is_none());
        assert!(joiner.take(&header(u32::MAX, 10, 0), &[1; 10]).is_none());
        assert!(joiner.take(&header(800, 10, 9), &[1; 11]).is_none());
        assert!(joiner.take(&header(400, 10, 0), &[1; 10]).is_none());
    }
}
