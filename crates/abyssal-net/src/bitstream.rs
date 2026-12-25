// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Bit-level reading and writing of the original's network messages.
//!
//! Rules: `docs/specs/net-bitstream.md`. The one rule everything rests on: bits are
//! packed least-significant-bit first within each byte, and multi-byte integers are
//! little-endian. Writing value `v` in `n` bits puts bit `(v >> i) & 1` at the current
//! position for `i` in `0..n`, then advances. This reproduces Lidgren's `NetBitWriter`
//! (MIT) and the original's `MsgWriter`/`MsgReader` byte for byte, without copying them.

use crate::error::{NetError, NetResult};

/// Constants from the original's `MsgConstants`.
pub mod consts {
    /// Maximum transmission unit the original uses for a single packet.
    pub const MTU: usize = 1170;
    /// Messages longer than this many bytes are sent DEFLATE-compressed.
    pub const COMPRESSION_THRESHOLD: usize = 1000;
    /// A compressed message may not expand past this when decompressed (a guard
    /// against decompression bombs).
    pub const MAX_DECOMPRESSED_SIZE: usize = 10 * 1024 * 1024;
    /// Decompression reads in chunks of this many bytes.
    pub const DECOMPRESSION_CHUNK_SIZE: usize = 8192;
}

/// Number of bits needed to hold the value `x` (Lidgren `BitsToHoldUInt`): `1` for
/// `0` and `1`, then `1 + floor(log2(x))`.
#[must_use]
pub fn bits_to_hold(x: u32) -> u32 {
    let mut bits = 1u32;
    let mut v = x;
    loop {
        v >>= 1;
        if v == 0 {
            break;
        }
        bits += 1;
    }
    bits
}

/// Writes fields into a growable bit buffer in the original's encoding.
///
/// A fresh writer is empty. Each `write_*` appends at the current bit position and
/// advances it. [`BitWriter::finish`] returns the packed bytes.
#[derive(Debug, Clone, Default)]
pub struct BitWriter {
    buf: Vec<u8>,
    bit_pos: usize,
    bit_len: usize,
}

impl BitWriter {
    /// A new, empty writer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A new writer with room for at least `bytes` bytes.
    #[must_use]
    pub fn with_capacity(bytes: usize) -> Self {
        Self {
            buf: Vec::with_capacity(bytes),
            bit_pos: 0,
            bit_len: 0,
        }
    }

    /// The current write position, in bits.
    #[must_use]
    pub fn bit_position(&self) -> usize {
        self.bit_pos
    }

    /// Moves the write position (used to backfill a length written earlier). The
    /// length of the message is the furthest position ever written.
    pub fn set_bit_position(&mut self, bit_pos: usize) {
        self.bit_pos = bit_pos;
    }

    /// The length of the message so far, in bits.
    #[must_use]
    pub fn len_bits(&self) -> usize {
        self.bit_len.max(self.bit_pos)
    }

    /// The length of the message so far, in bytes (rounded up).
    #[must_use]
    pub fn len_bytes(&self) -> usize {
        self.len_bits().div_ceil(8)
    }

    /// True if nothing has been written.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len_bits() == 0
    }

    /// The packed bytes of the message (length = [`BitWriter::len_bytes`]). Unused
    /// bits in the last byte are zero.
    #[must_use]
    pub fn finish(mut self) -> Vec<u8> {
        let len = self.len_bytes();
        self.buf.resize(len, 0);
        self.buf.truncate(len);
        self.buf
    }

    /// Borrows the packed bytes without consuming the writer.
    pub fn as_bytes(&mut self) -> &[u8] {
        let len = self.len_bytes();
        if self.buf.len() < len {
            self.buf.resize(len, 0);
        }
        &self.buf[..len]
    }

    #[inline]
    fn write_bit(&mut self, bit: bool) {
        let byte = self.bit_pos / 8;
        let off = self.bit_pos % 8;
        if byte >= self.buf.len() {
            self.buf.resize(byte + 1, 0);
        }
        let flag = 1u8 << off;
        if bit {
            self.buf[byte] |= flag;
        } else {
            self.buf[byte] &= !flag;
        }
        self.bit_pos += 1;
        if self.bit_pos > self.bit_len {
            self.bit_len = self.bit_pos;
        }
    }

    /// Writes the low `num_bits` bits of `value`, least-significant bit first.
    pub fn write_bits(&mut self, value: u64, num_bits: u32) {
        for i in 0..num_bits {
            self.write_bit((value >> i) & 1 == 1);
        }
    }

    /// Writes a single bit.
    pub fn write_bool(&mut self, val: bool) {
        self.write_bit(val);
    }

    /// Writes 8 bits.
    pub fn write_byte(&mut self, val: u8) {
        self.write_bits(u64::from(val), 8);
    }

    /// Writes 16 bits, little-endian.
    pub fn write_u16(&mut self, val: u16) {
        self.write_bits(u64::from(val), 16);
    }

    /// Writes 16 bits, little-endian (two's complement).
    pub fn write_i16(&mut self, val: i16) {
        self.write_u16(val as u16);
    }

    /// Writes 32 bits, little-endian.
    pub fn write_u32(&mut self, val: u32) {
        self.write_bits(u64::from(val), 32);
    }

    /// Writes 32 bits, little-endian (two's complement).
    pub fn write_i32(&mut self, val: i32) {
        self.write_u32(val as u32);
    }

    /// Writes 64 bits, little-endian.
    pub fn write_u64(&mut self, val: u64) {
        self.write_bits(val, 64);
    }

    /// Writes 64 bits, little-endian (two's complement).
    pub fn write_i64(&mut self, val: i64) {
        self.write_u64(val as u64);
    }

    /// Writes an `f32` as its 32 IEEE-754 bits, little-endian.
    pub fn write_f32(&mut self, val: f32) {
        self.write_u32(val.to_bits());
    }

    /// Writes an `f64` as its 64 IEEE-754 bits, little-endian.
    pub fn write_f64(&mut self, val: f64) {
        self.write_u64(val.to_bits());
    }

    /// Writes a variable-length `u32`: 7 bits per byte, low group first, high bit set
    /// while more groups follow.
    pub fn write_var_u32(&mut self, value: u32) {
        let mut rem = value;
        while rem >= 0x80 {
            self.write_byte((rem as u8) | 0x80);
            rem >>= 7;
        }
        self.write_byte(rem as u8);
    }

    /// Writes a string: its UTF-8 byte length as a `var_u32`, then the UTF-8 bytes. An
    /// empty string writes a single zero.
    pub fn write_string(&mut self, val: &str) {
        let bytes = val.as_bytes();
        self.write_var_u32(bytes.len() as u32);
        self.write_bytes(bytes);
    }

    /// Writes a colour as three bytes R, G, B.
    pub fn write_color_rgb(&mut self, r: u8, g: u8, b: u8) {
        self.write_byte(r);
        self.write_byte(g);
        self.write_byte(b);
    }

    /// Writes a colour as four bytes R, G, B, A.
    pub fn write_color_rgba(&mut self, r: u8, g: u8, b: u8, a: u8) {
        self.write_byte(r);
        self.write_byte(g);
        self.write_byte(b);
        self.write_byte(a);
    }

    /// Writes `val` in the fewest bits that hold `max - min` (the original's ranged
    /// integer). The caller is trusted to pass `min <= val <= max`; only the low bits
    /// are written, matching the original's lack of clamping.
    pub fn write_ranged_i32(&mut self, val: i32, min: i32, max: i32) {
        let range = max.wrapping_sub(min) as u32;
        let num_bits = bits_to_hold(range);
        let rvalue = val.wrapping_sub(min) as u32;
        self.write_bits(u64::from(rvalue), num_bits);
    }

    /// Writes `val` scaled into `num_bits` bits over the range `[min, max]` (the
    /// original's ranged single).
    pub fn write_ranged_f32(&mut self, val: f32, min: f32, max: f32, num_bits: u32) {
        let range = max - min;
        let unit = (val - min) / range;
        let max_val = ((1u64 << num_bits) - 1) as f32;
        self.write_bits((max_val * unit) as u32 as u64, num_bits);
    }

    /// Writes raw bytes (each byte as 8 bits, so a byte-aligned write is a block copy).
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_byte(b);
        }
    }

    /// Advances to the next byte boundary (zero-padding the current byte).
    pub fn write_pad_bits(&mut self) {
        let off = self.bit_pos % 8;
        if off != 0 {
            self.bit_pos += 8 - off;
            if self.bit_pos > self.bit_len {
                self.bit_len = self.bit_pos;
            }
        }
    }
}

/// Reads fields from a bit buffer in the original's encoding.
///
/// Reads that run past the end return [`NetError::Malformed`] instead of panicking,
/// because network data is untrusted.
#[derive(Debug, Clone)]
pub struct BitReader<'a> {
    buf: &'a [u8],
    bit_pos: usize,
}

impl<'a> BitReader<'a> {
    /// A reader over `buf`, positioned at the start.
    #[must_use]
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, bit_pos: 0 }
    }

    /// The current read position, in bits.
    #[must_use]
    pub fn bit_position(&self) -> usize {
        self.bit_pos
    }

    /// Moves the read position.
    pub fn set_bit_position(&mut self, bit_pos: usize) {
        self.bit_pos = bit_pos;
    }

    /// The total length of the buffer, in bits.
    #[must_use]
    pub fn len_bits(&self) -> usize {
        self.buf.len() * 8
    }

    /// Bits left to read from the current position.
    #[must_use]
    pub fn bits_remaining(&self) -> usize {
        self.len_bits().saturating_sub(self.bit_pos)
    }

    #[inline]
    fn ensure_can_read(&self, num_bits: usize) -> NetResult<()> {
        if self.bit_pos + num_bits > self.len_bits() {
            return Err(NetError::Malformed(format!(
                "tried to read {num_bits} bits at bit {}, buffer is {} bytes",
                self.bit_pos,
                self.buf.len()
            )));
        }
        Ok(())
    }

    /// Reads the next `num_bits` bits, least-significant bit first, into a `u64`.
    pub fn read_bits(&mut self, num_bits: u32) -> NetResult<u64> {
        self.ensure_can_read(num_bits as usize)?;
        let mut v = 0u64;
        for i in 0..num_bits {
            let byte = self.bit_pos / 8;
            let off = self.bit_pos % 8;
            let bit = (self.buf[byte] >> off) & 1;
            v |= u64::from(bit) << i;
            self.bit_pos += 1;
        }
        Ok(v)
    }

    /// Reads a single bit.
    pub fn read_bool(&mut self) -> NetResult<bool> {
        Ok(self.read_bits(1)? != 0)
    }

    /// Reads 8 bits.
    pub fn read_byte(&mut self) -> NetResult<u8> {
        Ok(self.read_bits(8)? as u8)
    }

    /// Reads 8 bits without advancing.
    pub fn peek_byte(&self) -> NetResult<u8> {
        let mut clone = self.clone();
        clone.read_byte()
    }

    /// Reads 16 bits, little-endian.
    pub fn read_u16(&mut self) -> NetResult<u16> {
        Ok(self.read_bits(16)? as u16)
    }

    /// Reads 16 bits, little-endian (two's complement).
    pub fn read_i16(&mut self) -> NetResult<i16> {
        Ok(self.read_u16()? as i16)
    }

    /// Reads 32 bits, little-endian.
    pub fn read_u32(&mut self) -> NetResult<u32> {
        Ok(self.read_bits(32)? as u32)
    }

    /// Reads 32 bits, little-endian (two's complement).
    pub fn read_i32(&mut self) -> NetResult<i32> {
        Ok(self.read_u32()? as i32)
    }

    /// Reads 64 bits, little-endian.
    pub fn read_u64(&mut self) -> NetResult<u64> {
        self.read_bits(64)
    }

    /// Reads 64 bits, little-endian (two's complement).
    pub fn read_i64(&mut self) -> NetResult<i64> {
        Ok(self.read_u64()? as i64)
    }

    /// Reads an `f32` from its 32 IEEE-754 bits, little-endian.
    pub fn read_f32(&mut self) -> NetResult<f32> {
        Ok(f32::from_bits(self.read_u32()?))
    }

    /// Reads an `f64` from its 64 IEEE-754 bits, little-endian.
    pub fn read_f64(&mut self) -> NetResult<f64> {
        Ok(f64::from_bits(self.read_u64()?))
    }

    /// Reads a variable-length `u32`. Best-effort, like the original: if the buffer
    /// ends mid-number it returns what it has rather than erroring.
    pub fn read_var_u32(&mut self) -> u32 {
        let mut result = 0u32;
        let mut shift = 0u32;
        while self.bits_remaining() >= 8 {
            // The guard guarantees 8 bits, so this read cannot fail.
            let chunk = self.read_bits(8).unwrap_or(0) as u8;
            result |= u32::from(chunk & 0x7f).wrapping_shl(shift);
            shift += 7;
            if chunk & 0x80 == 0 {
                break;
            }
        }
        result
    }

    /// Reads a string: a `var_u32` byte length, then that many UTF-8 bytes. Invalid
    /// UTF-8 is replaced (as the original's decoder does). A length longer than the
    /// remaining buffer is [`NetError::Malformed`].
    pub fn read_string(&mut self) -> NetResult<String> {
        let byte_len = self.read_var_u32() as usize;
        if byte_len == 0 {
            return Ok(String::new());
        }
        let bytes = self.read_bytes(byte_len)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Reads a colour of three bytes R, G, B (alpha defaults to 255).
    pub fn read_color_rgb(&mut self) -> NetResult<[u8; 4]> {
        let r = self.read_byte()?;
        let g = self.read_byte()?;
        let b = self.read_byte()?;
        Ok([r, g, b, 255])
    }

    /// Reads a colour of four bytes R, G, B, A.
    pub fn read_color_rgba(&mut self) -> NetResult<[u8; 4]> {
        let r = self.read_byte()?;
        let g = self.read_byte()?;
        let b = self.read_byte()?;
        let a = self.read_byte()?;
        Ok([r, g, b, a])
    }

    /// Reads a ranged integer written with [`BitWriter::write_ranged_i32`].
    pub fn read_ranged_i32(&mut self, min: i32, max: i32) -> NetResult<i32> {
        let range = max.wrapping_sub(min) as u32;
        let num_bits = bits_to_hold(range);
        let rvalue = self.read_bits(num_bits)? as u32;
        Ok(min.wrapping_add(rvalue as i32))
    }

    /// Reads a ranged single written with [`BitWriter::write_ranged_f32`].
    pub fn read_ranged_f32(&mut self, min: f32, max: f32, num_bits: u32) -> NetResult<f32> {
        let max_int = ((1u64 << num_bits) - 1) as i32;
        let int_val = self.read_ranged_i32(0, max_int)?;
        let range = max - min;
        Ok(min + range * int_val as f32 / max_int as f32)
    }

    /// Reads `n` raw bytes.
    pub fn read_bytes(&mut self, n: usize) -> NetResult<Vec<u8>> {
        self.ensure_can_read(n * 8)?;
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.read_bits(8)? as u8);
        }
        Ok(out)
    }

    /// Advances to the next byte boundary.
    pub fn read_pad_bits(&mut self) {
        let off = self.bit_pos % 8;
        if off != 0 {
            self.bit_pos += 8 - off;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_to_hold_matches_the_table() {
        assert_eq!(bits_to_hold(0), 1);
        assert_eq!(bits_to_hold(1), 1);
        assert_eq!(bits_to_hold(2), 2);
        assert_eq!(bits_to_hold(3), 2);
        assert_eq!(bits_to_hold(4), 3);
        assert_eq!(bits_to_hold(7), 3);
        assert_eq!(bits_to_hold(255), 8);
        assert_eq!(bits_to_hold(256), 9);
        assert_eq!(bits_to_hold(u32::MAX), 32);
    }

    #[test]
    fn a_single_byte_round_trips_and_packs_low_first() {
        let mut w = BitWriter::new();
        w.write_byte(0b1010_0011);
        let bytes = w.finish();
        // One byte, stored verbatim (LSB-first of a whole byte is the byte itself).
        assert_eq!(bytes, vec![0b1010_0011]);
        let mut r = BitReader::new(&bytes);
        assert_eq!(r.read_byte().unwrap(), 0b1010_0011);
    }

    #[test]
    fn booleans_pack_lsb_first_across_a_byte() {
        let mut w = BitWriter::new();
        // bits: 1,0,1,1 -> byte value 0b0000_1101 = 0x0D
        w.write_bool(true);
        w.write_bool(false);
        w.write_bool(true);
        w.write_bool(true);
        let bytes = w.finish();
        assert_eq!(bytes, vec![0x0D]);
        assert_eq!(w_len_bits(&[true, false, true, true]), 4);
        let mut r = BitReader::new(&bytes);
        assert!(r.read_bool().unwrap());
        assert!(!r.read_bool().unwrap());
        assert!(r.read_bool().unwrap());
        assert!(r.read_bool().unwrap());
    }

    fn w_len_bits(bits: &[bool]) -> usize {
        let mut w = BitWriter::new();
        for &b in bits {
            w.write_bool(b);
        }
        w.len_bits()
    }

    #[test]
    fn integers_are_little_endian() {
        let mut w = BitWriter::new();
        w.write_u16(0x1234);
        w.write_u32(0x89AB_CDEF);
        let bytes = w.finish();
        assert_eq!(bytes[0], 0x34);
        assert_eq!(bytes[1], 0x12);
        assert_eq!(&bytes[2..6], &[0xEF, 0xCD, 0xAB, 0x89]);
        let mut r = BitReader::new(&bytes);
        assert_eq!(r.read_u16().unwrap(), 0x1234);
        assert_eq!(r.read_u32().unwrap(), 0x89AB_CDEF);
    }

    #[test]
    fn signed_and_wide_integers_round_trip() {
        let mut w = BitWriter::new();
        w.write_i16(-12345);
        w.write_i32(-1);
        w.write_u64(0x0123_4567_89AB_CDEF);
        w.write_i64(i64::MIN);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(r.read_i16().unwrap(), -12345);
        assert_eq!(r.read_i32().unwrap(), -1);
        assert_eq!(r.read_u64().unwrap(), 0x0123_4567_89AB_CDEF);
        assert_eq!(r.read_i64().unwrap(), i64::MIN);
    }

    #[test]
    fn floats_round_trip() {
        let mut w = BitWriter::new();
        w.write_f32(1.5);
        w.write_f32(-0.0);
        w.write_f64(std::f64::consts::PI);
        let bytes = w.finish();
        // f32 1.5 = 0x3FC00000, little-endian.
        assert_eq!(&bytes[0..4], &[0x00, 0x00, 0xC0, 0x3F]);
        let mut r = BitReader::new(&bytes);
        assert_eq!(r.read_f32().unwrap(), 1.5);
        assert_eq!(r.read_f32().unwrap(), -0.0);
        assert_eq!(r.read_f64().unwrap(), std::f64::consts::PI);
    }

    #[test]
    fn var_u32_boundaries() {
        for value in [0u32, 1, 127, 128, 129, 16383, 16384, 300, u32::MAX] {
            let mut w = BitWriter::new();
            w.write_var_u32(value);
            let bytes = w.finish();
            let mut r = BitReader::new(&bytes);
            assert_eq!(r.read_var_u32(), value, "value {value}");
        }
        // Known encodings.
        let mut w = BitWriter::new();
        w.write_var_u32(0);
        assert_eq!(w.finish(), vec![0x00]);
        let mut w = BitWriter::new();
        w.write_var_u32(127);
        assert_eq!(w.finish(), vec![0x7F]);
        let mut w = BitWriter::new();
        w.write_var_u32(128);
        assert_eq!(w.finish(), vec![0x80, 0x01]);
        let mut w = BitWriter::new();
        w.write_var_u32(16384);
        assert_eq!(w.finish(), vec![0x80, 0x80, 0x01]);
    }

    #[test]
    fn strings_including_multibyte_and_empty() {
        let mut w = BitWriter::new();
        w.write_string("");
        w.write_string("hello");
        w.write_string("Привет — こんにちは");
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(r.read_string().unwrap(), "");
        assert_eq!(r.read_string().unwrap(), "hello");
        assert_eq!(r.read_string().unwrap(), "Привет — こんにちは");
        // Empty string is a single zero byte.
        let mut w = BitWriter::new();
        w.write_string("");
        assert_eq!(w.finish(), vec![0x00]);
    }

    #[test]
    fn mixed_sub_byte_then_aligned_reads() {
        let mut w = BitWriter::new();
        w.write_bool(true);
        w.write_ranged_i32(5, 0, 10); // bits_to_hold(10) = 4 bits
        w.write_u32(0xDEAD_BEEF); // now unaligned
        w.write_string("abc");
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert!(r.read_bool().unwrap());
        assert_eq!(r.read_ranged_i32(0, 10).unwrap(), 5);
        assert_eq!(r.read_u32().unwrap(), 0xDEAD_BEEF);
        assert_eq!(r.read_string().unwrap(), "abc");
    }

    #[test]
    fn ranged_integer_uses_the_right_number_of_bits() {
        // Range 0..=10 -> bits_to_hold(10) = 4 bits. Five values = 20 bits = 3 bytes.
        let mut w = BitWriter::new();
        for v in 0..=4 {
            w.write_ranged_i32(v, 0, 10);
        }
        assert_eq!(w.len_bits(), 20);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        for v in 0..=4 {
            assert_eq!(r.read_ranged_i32(0, 10).unwrap(), v);
        }
    }

    #[test]
    fn ranged_integer_with_negative_minimum() {
        let mut w = BitWriter::new();
        w.write_ranged_i32(-3, -10, 10); // range 20 -> 5 bits
        w.write_ranged_i32(10, -10, 10);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(r.read_ranged_i32(-10, 10).unwrap(), -3);
        assert_eq!(r.read_ranged_i32(-10, 10).unwrap(), 10);
    }

    #[test]
    fn ranged_single_is_close_enough() {
        let mut w = BitWriter::new();
        w.write_ranged_f32(0.25, 0.0, 1.0, 16);
        w.write_ranged_f32(0.0, -1.0, 1.0, 8);
        w.write_ranged_f32(1.0, 0.0, 1.0, 8);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert!((r.read_ranged_f32(0.0, 1.0, 16).unwrap() - 0.25).abs() < 1.0 / 65535.0);
        assert!((r.read_ranged_f32(-1.0, 1.0, 8).unwrap() - 0.0).abs() < 2.0 / 255.0);
        assert!((r.read_ranged_f32(0.0, 1.0, 8).unwrap() - 1.0).abs() < 1.0 / 255.0);
    }

    #[test]
    fn colors_round_trip() {
        let mut w = BitWriter::new();
        w.write_color_rgb(10, 20, 30);
        w.write_color_rgba(40, 50, 60, 70);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(r.read_color_rgb().unwrap(), [10, 20, 30, 255]);
        assert_eq!(r.read_color_rgba().unwrap(), [40, 50, 60, 70]);
    }

    #[test]
    fn pad_bits_align_to_a_byte() {
        let mut w = BitWriter::new();
        w.write_bool(true);
        w.write_pad_bits();
        w.write_byte(0xFF);
        assert_eq!(w.len_bits(), 16);
        let bytes = w.finish();
        assert_eq!(bytes, vec![0x01, 0xFF]);
        let mut r = BitReader::new(&bytes);
        assert!(r.read_bool().unwrap());
        r.read_pad_bits();
        assert_eq!(r.read_byte().unwrap(), 0xFF);
    }

    #[test]
    fn reading_past_the_end_is_malformed_not_a_panic() {
        let bytes = [0x00u8];
        let mut r = BitReader::new(&bytes);
        assert!(r.read_u32().is_err());
        let mut r = BitReader::new(&bytes);
        let _ = r.read_byte().unwrap();
        assert!(matches!(r.read_byte(), Err(NetError::Malformed(_))));
    }

    #[test]
    fn a_string_longer_than_the_buffer_is_malformed() {
        // var_u32 length 100, but no bytes follow.
        let mut w = BitWriter::new();
        w.write_var_u32(100);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert!(matches!(r.read_string(), Err(NetError::Malformed(_))));
    }

    #[test]
    fn bytes_round_trip_both_aligned_and_not() {
        let payload: Vec<u8> = (0u8..37).collect();
        // Aligned.
        let mut w = BitWriter::new();
        w.write_bytes(&payload);
        let bytes = w.finish();
        assert_eq!(bytes, payload);
        // Unaligned (one bit first).
        let mut w = BitWriter::new();
        w.write_bool(true);
        w.write_bytes(&payload);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert!(r.read_bool().unwrap());
        assert_eq!(r.read_bytes(payload.len()).unwrap(), payload);
    }

    #[test]
    fn set_bit_position_backfills_a_length() {
        let mut w = BitWriter::new();
        // Reserve a byte for a length, write a payload, then backfill the length.
        let len_pos = w.bit_position();
        w.write_byte(0);
        let start = w.bit_position();
        w.write_bytes(&[1, 2, 3, 4]);
        let payload_bytes = (w.bit_position() - start) / 8;
        let end = w.bit_position();
        w.set_bit_position(len_pos);
        w.write_byte(payload_bytes as u8);
        w.set_bit_position(end);
        let bytes = w.finish();
        assert_eq!(bytes, vec![4, 1, 2, 3, 4]);
    }
}
