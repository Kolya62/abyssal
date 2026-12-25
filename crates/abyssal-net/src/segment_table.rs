// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The segment table: how the original delimits the parts of an in-game / lobby update message so
//! a truncated or mismatched message fails obviously instead of reading garbage.
//!
//! Rules: `docs/specs/net-serialize.md` ("Segment tables"). Source:
//! `.../Utils/SegmentTable.cs`. Layout:
//!
//! ```text
//! [TablePointer: i32]   (bit offset from here to the table, filled in at the end)
//! [segment data ...]
//! [NumberOfSegments: u16]
//! [(Identifier: T, Pointer: i32) ...]   (each a [NetworkSerialize] struct; Pointer is a bit
//!                                         offset from the TablePointer location)
//! ```
//!
//! Segments need not be byte-aligned. The writer back-patches the table pointer once it knows
//! where the table starts; the reader follows the pointer, reads the entries, and hands each
//! segment's bit range back to the caller.

use std::marker::PhantomData;

use crate::bitstream::{BitReader, BitWriter};
use crate::error::{NetError, NetResult};
use crate::netstruct::{NetEnum, NetRead, NetWrite};

/// Writes a segment table into a [`BitWriter`]. Call [`SegmentTableWriter::start_writing`], then
/// [`SegmentTableWriter::start_new_segment`] before each segment's content, then
/// [`SegmentTableWriter::finish`].
#[derive(Debug)]
pub struct SegmentTableWriter<T: NetEnum> {
    pointer_location: usize,
    segments: Vec<(T, i32)>,
    _marker: PhantomData<T>,
}

impl<T: NetEnum> SegmentTableWriter<T> {
    /// Begins a table at the message's current position, reserving space for the table pointer.
    pub fn start_writing(msg: &mut BitWriter) -> Self {
        let pointer_location = msg.bit_position();
        msg.write_i32(0); // reserve the table pointer
        Self {
            pointer_location,
            segments: Vec::new(),
            _marker: PhantomData,
        }
    }

    /// Records that a new segment with identifier `value` starts at the message's current
    /// position. Write the segment's content to `msg` after calling this.
    pub fn start_new_segment(&mut self, msg: &BitWriter, value: T) {
        let pointer = (msg.bit_position() - self.pointer_location) as i32;
        self.segments.push((value, pointer));
    }

    /// Writes the table and back-patches the table pointer.
    pub fn finish(self, msg: &mut BitWriter) {
        let table_position = msg.bit_position();

        // Back-patch the reserved table pointer with the bit offset to the table.
        msg.set_bit_position(self.pointer_location);
        msg.write_i32((table_position - self.pointer_location) as i32);
        msg.set_bit_position(table_position);

        msg.write_u16(self.segments.len() as u16);
        for (id, pointer) in self.segments {
            // Each entry is a `Segment<T>` [NetworkSerialize] struct: identifier (enum, bit field)
            // then pointer (i32, main message).
            let mut w = NetWrite::new();
            w.write_enum(id);
            w.write_i32(pointer);
            msg.write_bytes(&w.finish());
        }
    }
}

/// One segment's identifier and bit range within the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentEntry<T> {
    /// The segment's identifier.
    pub id: T,
    /// The bit position where the segment's content starts.
    pub start_bit: usize,
    /// The segment's content length in bits.
    pub len_bits: usize,
}

/// Reads a segment table from `msg`, returning each segment's identifier and bit range. After this
/// call, seek `msg` to each entry's `start_bit` to read its content.
pub fn read_segment_table<T: NetEnum>(msg: &mut BitReader) -> NetResult<Vec<SegmentEntry<T>>> {
    let pointer_location = msg.bit_position();
    let table_offset = msg.read_i32()?;
    if table_offset < 0 {
        return Err(NetError::Malformed(
            "segment table: negative table pointer".to_owned(),
        ));
    }
    let table_position = pointer_location + table_offset as usize;
    if table_position > msg.len_bits() {
        return Err(NetError::Malformed(
            "segment table: table pointer past the end of the message".to_owned(),
        ));
    }

    msg.set_bit_position(table_position);
    let count = msg.read_u16()?;

    let mut raw: Vec<(T, i32)> = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let mut nr = NetRead::begin(msg)?;
        let id: T = nr.read_enum()?;
        let pointer = nr.read_i32()?;
        if pointer < 0 {
            return Err(NetError::Malformed(
                "segment table: negative segment pointer".to_owned(),
            ));
        }
        raw.push((id, pointer));
    }

    let mut entries = Vec::with_capacity(raw.len());
    for i in 0..raw.len() {
        let start = pointer_location + raw[i].1 as usize;
        let end = if i + 1 < raw.len() {
            pointer_location + raw[i + 1].1 as usize
        } else {
            table_position
        };
        if end < start || end > table_position {
            return Err(NetError::Malformed(
                "segment table: segment range is out of order".to_owned(),
            ));
        }
        entries.push(SegmentEntry {
            id: raw[i].0,
            start_bit: start,
            len_bits: end - start,
        });
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::headers::ClientNetSegment;

    #[test]
    fn segment_table_round_trips_three_segments() {
        // Write a header byte, then a table of three segments with varied content, then a trailer.
        let mut w = BitWriter::new();
        w.write_byte(1); // ClientPacketHeader::UpdateIngame, say

        let mut table = SegmentTableWriter::<ClientNetSegment>::start_writing(&mut w);

        table.start_new_segment(&w, ClientNetSegment::SyncIds);
        w.write_u16(0x1234);
        w.write_u16(0x5678);

        table.start_new_segment(&w, ClientNetSegment::ChatMessage);
        w.write_string("hello world");

        table.start_new_segment(&w, ClientNetSegment::SpectatingPos);
        w.write_bool(true); // a single bit, deliberately non-byte-aligned content
        w.write_f32(3.5);

        table.finish(&mut w);
        let bytes = w.finish();

        // Read it back.
        let mut r = BitReader::new(&bytes);
        assert_eq!(r.read_byte().unwrap(), 1);
        let entries = read_segment_table::<ClientNetSegment>(&mut r).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].id, ClientNetSegment::SyncIds);
        assert_eq!(entries[1].id, ClientNetSegment::ChatMessage);
        assert_eq!(entries[2].id, ClientNetSegment::SpectatingPos);

        // Segment 0: two u16s.
        r.set_bit_position(entries[0].start_bit);
        assert_eq!(r.read_u16().unwrap(), 0x1234);
        assert_eq!(r.read_u16().unwrap(), 0x5678);

        // Segment 1: the string.
        r.set_bit_position(entries[1].start_bit);
        assert_eq!(r.read_string().unwrap(), "hello world");

        // Segment 2: a bool and a float.
        r.set_bit_position(entries[2].start_bit);
        assert!(r.read_bool().unwrap());
        assert_eq!(r.read_f32().unwrap(), 3.5);
    }

    #[test]
    fn empty_segment_table_round_trips() {
        let mut w = BitWriter::new();
        let table = SegmentTableWriter::<ClientNetSegment>::start_writing(&mut w);
        table.finish(&mut w);
        let bytes = w.finish();

        let mut r = BitReader::new(&bytes);
        let entries = read_segment_table::<ClientNetSegment>(&mut r).unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    fn a_corrupt_table_pointer_is_malformed() {
        // A table pointer that runs past the message.
        let mut w = BitWriter::new();
        w.write_i32(1_000_000); // bogus table offset
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert!(read_segment_table::<ClientNetSegment>(&mut r).is_err());
    }
}
