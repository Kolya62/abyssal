// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The original's `[NetworkSerialize]` struct serializer: a bit field for bools, enums,
//! ranged numbers and array lengths, plus a main message for everything else, laid out as
//! `[bit-field][main]`.
//!
//! Rules: `docs/specs/net-serialize.md`. The bit field packs 7 payload bits per byte and
//! marks the last byte with bit 7 so it is self-delimiting.

use crate::bitstream::{BitReader, BitWriter, bits_to_hold};
use crate::error::{NetError, NetResult};

/// Number of payload bits in each bit-field byte (bit 7 is the end marker).
const BOOLS_PER_BYTE: usize = 7;
/// The default `ArrayMaxSize` of `[NetworkSerialize]` (`u16::MAX`).
pub const DEFAULT_ARRAY_MAX_SIZE: i32 = u16::MAX as i32;

/// A plain enum whose wire form is a ranged integer over its least..greatest value.
///
/// For a `[Flags]` enum, `from_i32` keeps the raw value (the original does not look the
/// value up among the members).
pub trait NetEnum: Sized + Copy {
    /// The least value any member takes.
    const MIN: i32;
    /// The greatest value any member takes.
    const MAX: i32;
    /// The value's integer form.
    fn to_i32(self) -> i32;
    /// The member with this value, or `None` if none has it.
    fn from_i32(value: i32) -> Option<Self>;
}

/// A message that serializes as a `[NetworkSerialize]` struct.
pub trait NetSerialize: Sized {
    /// Writes this value's fields, in declaration order, into `w`.
    fn net_write(&self, w: &mut NetWrite);
    /// Reads a value's fields, in declaration order, from `r`.
    fn net_read(r: &mut NetRead) -> NetResult<Self>;
}

/// Accumulates the bit-field part of a message (7 payload bits per byte, end marker in bit 7).
#[derive(Debug, Default, Clone)]
pub struct BitFieldWriter {
    buf: Vec<u8>,
    index: usize,
}

impl BitFieldWriter {
    /// A new, empty bit field.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends one boolean.
    pub fn write_bool(&mut self, b: bool) {
        let array_index = self.index / BOOLS_PER_BYTE;
        if array_index >= self.buf.len() {
            self.buf.push(0);
        }
        let bit_index = self.index % BOOLS_PER_BYTE;
        if b {
            self.buf[array_index] |= 1u8 << bit_index;
        }
        self.index += 1;
    }

    /// Appends `value` as `bits_to_hold(max - min)` booleans of `value - min`.
    pub fn write_integer(&mut self, value: i32, min: i32, max: i32) {
        let range = max.wrapping_sub(min) as u32;
        let num_bits = bits_to_hold(range);
        let write_value = value.wrapping_sub(min) as u32;
        for i in 0..num_bits {
            self.write_bool(write_value & (1u32 << i) != 0);
        }
    }

    /// Appends `value` scaled into `num_bits` booleans over `[min, max]`.
    pub fn write_float(&mut self, value: f32, min: f32, max: f32, num_bits: u32) {
        let range = max - min;
        let unit = (value - min) / range;
        let max_val = 1u32.wrapping_shl(num_bits).wrapping_sub(1);
        let write_value = (max_val as f32 * unit) as u32;
        for i in 0..num_bits {
            self.write_bool(write_value & (1u32 << i) != 0);
        }
    }

    /// Writes the bit field into `out` as bytes, setting the end marker on the last byte.
    pub fn flush_to(mut self, out: &mut BitWriter) {
        if self.buf.is_empty() {
            self.buf.push(0);
        }
        let last = self.buf.len() - 1;
        self.buf[last] |= 1u8 << BOOLS_PER_BYTE;
        for b in &self.buf {
            out.write_byte(*b);
        }
    }
}

/// Reads the bit-field part of a message.
#[derive(Debug, Clone)]
pub struct BitFieldReader {
    buf: Vec<u8>,
    index: usize,
}

impl BitFieldReader {
    /// Reads the bit field from `inc` (bytes up to and including the end-marker byte).
    pub fn from_reader(inc: &mut BitReader) -> NetResult<Self> {
        let mut buf = Vec::new();
        loop {
            if inc.bits_remaining() < 8 {
                return Err(NetError::Malformed(
                    "bit field: end of message before the end marker".to_owned(),
                ));
            }
            let b = inc.read_byte()?;
            buf.push(b);
            if b & (1u8 << BOOLS_PER_BYTE) != 0 {
                break;
            }
        }
        Ok(Self { buf, index: 0 })
    }

    /// Reads one boolean.
    pub fn read_bool(&mut self) -> NetResult<bool> {
        let array_index = self.index / BOOLS_PER_BYTE;
        let bit_index = self.index % BOOLS_PER_BYTE;
        self.index += 1;
        let byte = self
            .buf
            .get(array_index)
            .ok_or_else(|| NetError::Malformed("bit field underrun".to_owned()))?;
        Ok((byte >> bit_index) & 1 != 0)
    }

    /// Reads an integer written by [`BitFieldWriter::write_integer`].
    pub fn read_integer(&mut self, min: i32, max: i32) -> NetResult<i32> {
        let range = max.wrapping_sub(min) as u32;
        let num_bits = bits_to_hold(range);
        let mut value = 0u32;
        for i in 0..num_bits {
            if self.read_bool()? {
                value |= 1u32 << i;
            }
        }
        Ok(min.wrapping_add(value as i32))
    }

    /// Reads a float written by [`BitFieldWriter::write_float`].
    pub fn read_float(&mut self, min: f32, max: f32, num_bits: u32) -> NetResult<f32> {
        let max_int = 1u32.wrapping_shl(num_bits).wrapping_sub(1);
        let mut value = 0u32;
        for i in 0..num_bits {
            if self.read_bool()? {
                value |= 1u32 << i;
            }
        }
        let range = max - min;
        Ok(min + range * value as f32 / max_int as f32)
    }
}

/// Writes a `[NetworkSerialize]` message: bit-field fields and main-message fields are
/// routed to the right stream; [`NetWrite::finish`] lays them out as `[bit-field][main]`.
#[derive(Debug, Default)]
pub struct NetWrite {
    main: BitWriter,
    bits: BitFieldWriter,
}

impl NetWrite {
    /// A new, empty writer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    // --- bit-field fields ---

    /// Writes a boolean.
    pub fn write_bool(&mut self, b: bool) {
        self.bits.write_bool(b);
    }

    /// Writes a plain or flags enum as a ranged integer over its value range.
    pub fn write_enum<E: NetEnum>(&mut self, value: E) {
        self.bits.write_integer(value.to_i32(), E::MIN, E::MAX);
    }

    /// Writes a ranged `i32` into the bit field.
    pub fn write_ranged_i32(&mut self, value: i32, min: i32, max: i32) {
        self.bits.write_integer(value, min, max);
    }

    /// Writes a ranged `f32` into the bit field.
    pub fn write_ranged_f32(&mut self, value: f32, min: f32, max: f32, num_bits: u32) {
        self.bits.write_float(value, min, max, num_bits);
    }

    /// Writes an array length into the bit field (ranged `0..=max_size`).
    pub fn write_array_len(&mut self, len: usize, max_size: i32) {
        self.bits.write_integer(len as i32, 0, max_size);
    }

    /// Writes an optional value: a presence bit, then the value if present.
    pub fn write_option<T>(&mut self, value: Option<T>, write: impl FnOnce(&mut Self, T)) {
        match value {
            Some(v) => {
                self.bits.write_bool(true);
                write(self, v);
            }
            None => self.bits.write_bool(false),
        }
    }

    // --- main-message fields ---

    /// Writes a byte to the main message.
    pub fn write_byte(&mut self, v: u8) {
        self.main.write_byte(v);
    }

    /// Writes a `u16` to the main message.
    pub fn write_u16(&mut self, v: u16) {
        self.main.write_u16(v);
    }

    /// Writes an `i16` to the main message.
    pub fn write_i16(&mut self, v: i16) {
        self.main.write_i16(v);
    }

    /// Writes a `u32` to the main message.
    pub fn write_u32(&mut self, v: u32) {
        self.main.write_u32(v);
    }

    /// Writes an `i32` to the main message (32 bits; use [`NetWrite::write_ranged_i32`] for a
    /// ranged field).
    pub fn write_i32(&mut self, v: i32) {
        self.main.write_i32(v);
    }

    /// Writes a `u64` to the main message.
    pub fn write_u64(&mut self, v: u64) {
        self.main.write_u64(v);
    }

    /// Writes an `i64` to the main message.
    pub fn write_i64(&mut self, v: i64) {
        self.main.write_i64(v);
    }

    /// Writes an `f32` to the main message (32 bits; use [`NetWrite::write_ranged_f32`] for a
    /// ranged field).
    pub fn write_f32(&mut self, v: f32) {
        self.main.write_f32(v);
    }

    /// Writes an `f64` to the main message.
    pub fn write_f64(&mut self, v: f64) {
        self.main.write_f64(v);
    }

    /// Writes a string to the main message.
    pub fn write_string(&mut self, v: &str) {
        self.main.write_string(v);
    }

    /// Writes raw bytes to the main message.
    pub fn write_bytes(&mut self, v: &[u8]) {
        self.main.write_bytes(v);
    }

    /// Writes an RGB colour to the main message.
    pub fn write_color_rgb(&mut self, r: u8, g: u8, b: u8) {
        self.main.write_color_rgb(r, g, b);
    }

    /// Writes an RGBA colour to the main message.
    pub fn write_color_rgba(&mut self, r: u8, g: u8, b: u8, a: u8) {
        self.main.write_color_rgba(r, g, b, a);
    }

    /// Flushes into `out`: the bit field first, then the main-message bytes. Works at any bit
    /// position, so a struct may be embedded in a larger message.
    pub fn write_into(self, out: &mut BitWriter) {
        self.bits.flush_to(out);
        out.write_bytes(&self.main.finish());
    }

    /// The finished message bytes.
    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        let mut out = BitWriter::new();
        self.write_into(&mut out);
        out.finish()
    }
}

/// Serializes a top-level `[NetworkSerialize]` value to bytes.
#[must_use]
pub fn to_bytes<T: NetSerialize>(value: &T) -> Vec<u8> {
    let mut w = NetWrite::new();
    value.net_write(&mut w);
    w.finish()
}

/// Reads a `[NetworkSerialize]` message: the bit field first, then main-message fields.
#[derive(Debug)]
pub struct NetRead<'r, 'buf> {
    main: &'r mut BitReader<'buf>,
    bits: BitFieldReader,
}

impl<'r, 'buf> NetRead<'r, 'buf> {
    /// Begins reading a top-level struct: consumes the bit field from `main`, then main-message
    /// fields are read from `main`'s current position.
    pub fn begin(main: &'r mut BitReader<'buf>) -> NetResult<Self> {
        let bits = BitFieldReader::from_reader(main)?;
        Ok(Self { main, bits })
    }

    // --- bit-field fields ---

    /// Reads a boolean.
    pub fn read_bool(&mut self) -> NetResult<bool> {
        self.bits.read_bool()
    }

    /// Reads a plain or flags enum.
    pub fn read_enum<E: NetEnum>(&mut self) -> NetResult<E> {
        let v = self.bits.read_integer(E::MIN, E::MAX)?;
        E::from_i32(v).ok_or_else(|| NetError::Malformed(format!("enum value {v} out of range")))
    }

    /// Reads a ranged `i32`.
    pub fn read_ranged_i32(&mut self, min: i32, max: i32) -> NetResult<i32> {
        self.bits.read_integer(min, max)
    }

    /// Reads a ranged `f32`.
    pub fn read_ranged_f32(&mut self, min: f32, max: f32, num_bits: u32) -> NetResult<f32> {
        self.bits.read_float(min, max, num_bits)
    }

    /// Reads an array length (ranged `0..=max_size`).
    pub fn read_array_len(&mut self, max_size: i32) -> NetResult<usize> {
        let len = self.bits.read_integer(0, max_size)?;
        if len < 0 {
            return Err(NetError::Malformed(format!("negative array length {len}")));
        }
        Ok(len as usize)
    }

    /// Reads an optional value: a presence bit, then the value if present.
    pub fn read_option<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> NetResult<T>,
    ) -> NetResult<Option<T>> {
        if self.bits.read_bool()? {
            Ok(Some(read(self)?))
        } else {
            Ok(None)
        }
    }

    // --- main-message fields ---

    /// Reads a byte from the main message.
    pub fn read_byte(&mut self) -> NetResult<u8> {
        self.main.read_byte()
    }

    /// Reads a `u16` from the main message.
    pub fn read_u16(&mut self) -> NetResult<u16> {
        self.main.read_u16()
    }

    /// Reads an `i16` from the main message.
    pub fn read_i16(&mut self) -> NetResult<i16> {
        self.main.read_i16()
    }

    /// Reads a `u32` from the main message.
    pub fn read_u32(&mut self) -> NetResult<u32> {
        self.main.read_u32()
    }

    /// Reads an `i32` from the main message.
    pub fn read_i32(&mut self) -> NetResult<i32> {
        self.main.read_i32()
    }

    /// Reads a `u64` from the main message.
    pub fn read_u64(&mut self) -> NetResult<u64> {
        self.main.read_u64()
    }

    /// Reads an `i64` from the main message.
    pub fn read_i64(&mut self) -> NetResult<i64> {
        self.main.read_i64()
    }

    /// Reads an `f32` from the main message.
    pub fn read_f32(&mut self) -> NetResult<f32> {
        self.main.read_f32()
    }

    /// Reads an `f64` from the main message.
    pub fn read_f64(&mut self) -> NetResult<f64> {
        self.main.read_f64()
    }

    /// Reads a string from the main message.
    pub fn read_string(&mut self) -> NetResult<String> {
        self.main.read_string()
    }

    /// Reads `n` raw bytes from the main message.
    pub fn read_bytes(&mut self, n: usize) -> NetResult<Vec<u8>> {
        self.main.read_bytes(n)
    }

    /// Reads an RGB colour from the main message (alpha 255).
    pub fn read_color_rgb(&mut self) -> NetResult<[u8; 4]> {
        self.main.read_color_rgb()
    }

    /// Reads an RGBA colour from the main message.
    pub fn read_color_rgba(&mut self) -> NetResult<[u8; 4]> {
        self.main.read_color_rgba()
    }
}

/// Reads a top-level `[NetworkSerialize]` value from `reader`.
pub fn from_reader<T: NetSerialize>(reader: &mut BitReader) -> NetResult<T> {
    let mut r = NetRead::begin(reader)?;
    T::net_read(&mut r)
}

/// Reads a top-level `[NetworkSerialize]` value from a byte slice.
pub fn from_bytes<T: NetSerialize>(bytes: &[u8]) -> NetResult<T> {
    let mut reader = BitReader::new(bytes);
    from_reader(&mut reader)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_bit_field_is_one_marked_byte() {
        let bits = BitFieldWriter::new();
        let mut out = BitWriter::new();
        bits.flush_to(&mut out);
        // Empty -> a single byte with only the end marker (bit 7) set = 0x80.
        assert_eq!(out.finish(), vec![0x80]);
    }

    #[test]
    fn seven_bools_fit_in_one_byte_then_overflow() {
        let mut bits = BitFieldWriter::new();
        for _ in 0..7 {
            bits.write_bool(true);
        }
        bits.write_bool(true); // 8th bool -> second byte
        let mut out = BitWriter::new();
        bits.flush_to(&mut out);
        let bytes = out.finish();
        // First byte: 7 payload bits set (0x7F), marker NOT on it. Second byte: 1 payload bit
        // (0x01) plus the end marker (0x80) = 0x81.
        assert_eq!(bytes, vec![0x7F, 0x81]);
    }

    #[test]
    fn bit_field_integer_round_trips() {
        let mut bits = BitFieldWriter::new();
        bits.write_integer(5, 0, 10);
        bits.write_integer(-3, -10, 10);
        bits.write_bool(true);
        let mut out = BitWriter::new();
        bits.flush_to(&mut out);
        let bytes = out.finish();
        let mut reader = BitReader::new(&bytes);
        let mut rb = BitFieldReader::from_reader(&mut reader).unwrap();
        assert_eq!(rb.read_integer(0, 10).unwrap(), 5);
        assert_eq!(rb.read_integer(-10, 10).unwrap(), -3);
        assert!(rb.read_bool().unwrap());
    }

    // A small struct exercising both streams and an Option.
    #[derive(Debug, PartialEq)]
    struct Sample {
        flag: bool,
        amount: i32, // ranged 0..=100 -> bit field
        name: String,
        tag: Option<u32>,
    }

    impl NetSerialize for Sample {
        fn net_write(&self, w: &mut NetWrite) {
            w.write_bool(self.flag);
            w.write_ranged_i32(self.amount, 0, 100);
            w.write_string(&self.name);
            w.write_option(self.tag, |w, v| w.write_u32(v));
        }
        fn net_read(r: &mut NetRead) -> NetResult<Self> {
            Ok(Self {
                flag: r.read_bool()?,
                amount: r.read_ranged_i32(0, 100)?,
                name: r.read_string()?,
                tag: r.read_option(|r| r.read_u32())?,
            })
        }
    }

    #[test]
    fn struct_lays_out_bit_field_then_main_and_round_trips() {
        let value = Sample {
            flag: true,
            amount: 42,
            name: "hi".to_owned(),
            tag: Some(0xAABBCCDD),
        };
        let bytes = to_bytes(&value);
        // Bit field: flag(1) + amount(bits_to_hold(100)=7) + option-present(1) = 9 bits -> 2
        // payload bytes. Then main: string "hi" (len 2 + 'h','i') + u32. Decode back.
        let got: Sample = from_bytes(&bytes).unwrap();
        assert_eq!(got, value);

        let none = Sample {
            flag: false,
            amount: 0,
            name: String::new(),
            tag: None,
        };
        let got: Sample = from_bytes(&to_bytes(&none)).unwrap();
        assert_eq!(got, none);
    }
}
