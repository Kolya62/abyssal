// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! One description of a wire layout for both directions.
//!
//! An event body is a list of fields in a fixed order. [`Wire::code`] walks that list once; a
//! [`Codec`] either fills the fields from a message or writes them to one. Reading and writing can
//! therefore not drift apart, which matters with some fifty different bodies
//! (`docs/specs/net-entity-events.md`).

use crate::bitstream::{BitReader, BitWriter};
use crate::error::{NetError, NetResult};

/// A direction: reading into fields or writing them out.
pub trait Codec {
    /// `true` when the fields are being filled from a message.
    const READING: bool;

    /// One bit.
    fn bool(&mut self, v: &mut bool) -> NetResult<()>;
    /// A byte.
    fn u8(&mut self, v: &mut u8) -> NetResult<()>;
    /// 16 bits.
    fn u16(&mut self, v: &mut u16) -> NetResult<()>;
    /// 32 bits.
    fn u32(&mut self, v: &mut u32) -> NetResult<()>;
    /// 32 bits, signed.
    fn i32(&mut self, v: &mut i32) -> NetResult<()>;
    /// A float.
    fn f32(&mut self, v: &mut f32) -> NetResult<()>;
    /// A variable-length unsigned integer.
    fn var_u32(&mut self, v: &mut u32) -> NetResult<()>;
    /// A string.
    fn string(&mut self, v: &mut String) -> NetResult<()>;
    /// An integer in `min..=max`, in as few bits as the range needs.
    fn ranged_i32(&mut self, v: &mut i32, min: i32, max: i32) -> NetResult<()>;
    /// A float in `min..=max` quantized to `bits` bits.
    fn ranged_f32(&mut self, v: &mut f32, min: f32, max: f32, bits: u32) -> NetResult<()>;
    /// Bits left in a message being read (`usize::MAX` when writing): bounds element counts before
    /// anything is allocated for them.
    fn bits_left(&self) -> usize;
}

/// Reads fields from a message.
#[derive(Debug)]
pub struct ReadCodec<'r, 'b>(pub &'r mut BitReader<'b>);

/// Writes fields to a message.
#[derive(Debug)]
pub struct WriteCodec<'w>(pub &'w mut BitWriter);

impl Codec for ReadCodec<'_, '_> {
    const READING: bool = true;

    fn bool(&mut self, v: &mut bool) -> NetResult<()> {
        *v = self.0.read_bool()?;
        Ok(())
    }
    fn u8(&mut self, v: &mut u8) -> NetResult<()> {
        *v = self.0.read_byte()?;
        Ok(())
    }
    fn u16(&mut self, v: &mut u16) -> NetResult<()> {
        *v = self.0.read_u16()?;
        Ok(())
    }
    fn u32(&mut self, v: &mut u32) -> NetResult<()> {
        *v = self.0.read_u32()?;
        Ok(())
    }
    fn i32(&mut self, v: &mut i32) -> NetResult<()> {
        *v = self.0.read_i32()?;
        Ok(())
    }
    fn f32(&mut self, v: &mut f32) -> NetResult<()> {
        *v = self.0.read_f32()?;
        Ok(())
    }
    fn var_u32(&mut self, v: &mut u32) -> NetResult<()> {
        if self.0.bits_remaining() < 8 {
            return Err(NetError::Malformed("no variable integer left".to_owned()));
        }
        *v = self.0.read_var_u32();
        Ok(())
    }
    fn string(&mut self, v: &mut String) -> NetResult<()> {
        *v = self.0.read_string()?;
        Ok(())
    }
    fn ranged_i32(&mut self, v: &mut i32, min: i32, max: i32) -> NetResult<()> {
        *v = self.0.read_ranged_i32(min, max)?;
        Ok(())
    }
    fn ranged_f32(&mut self, v: &mut f32, min: f32, max: f32, bits: u32) -> NetResult<()> {
        *v = self.0.read_ranged_f32(min, max, bits)?;
        Ok(())
    }
    fn bits_left(&self) -> usize {
        self.0.bits_remaining()
    }
}

impl Codec for WriteCodec<'_> {
    const READING: bool = false;

    fn bool(&mut self, v: &mut bool) -> NetResult<()> {
        self.0.write_bool(*v);
        Ok(())
    }
    fn u8(&mut self, v: &mut u8) -> NetResult<()> {
        self.0.write_byte(*v);
        Ok(())
    }
    fn u16(&mut self, v: &mut u16) -> NetResult<()> {
        self.0.write_u16(*v);
        Ok(())
    }
    fn u32(&mut self, v: &mut u32) -> NetResult<()> {
        self.0.write_u32(*v);
        Ok(())
    }
    fn i32(&mut self, v: &mut i32) -> NetResult<()> {
        self.0.write_i32(*v);
        Ok(())
    }
    fn f32(&mut self, v: &mut f32) -> NetResult<()> {
        self.0.write_f32(*v);
        Ok(())
    }
    fn var_u32(&mut self, v: &mut u32) -> NetResult<()> {
        self.0.write_var_u32(*v);
        Ok(())
    }
    fn string(&mut self, v: &mut String) -> NetResult<()> {
        self.0.write_string(v);
        Ok(())
    }
    fn ranged_i32(&mut self, v: &mut i32, min: i32, max: i32) -> NetResult<()> {
        self.0.write_ranged_i32((*v).clamp(min, max), min, max);
        Ok(())
    }
    fn ranged_f32(&mut self, v: &mut f32, min: f32, max: f32, bits: u32) -> NetResult<()> {
        // Matches original behaviour: every ranged float is clamped by its writer. A NaN would
        // leave the range, so it goes out as the lower end.
        let value = if v.is_nan() { min } else { v.clamp(min, max) };
        self.0.write_ranged_f32(value, min, max, bits);
        Ok(())
    }
    fn bits_left(&self) -> usize {
        usize::MAX
    }
}

/// A value with a wire layout.
pub trait Wire {
    /// Codes the value's fields in order.
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()>;
}

/// Reads a value from the reader's position.
pub fn read_wire<T: Wire + Default>(r: &mut BitReader) -> NetResult<T> {
    let mut value = T::default();
    value.code(&mut ReadCodec(r))?;
    Ok(value)
}

/// Writes a value at the writer's position.
pub fn write_wire<T: Wire + Clone>(value: &T, w: &mut BitWriter) {
    // Writing cannot fail: every `WriteCodec` method returns `Ok`, and a layout only reports
    // malformed input.
    let result = value.clone().code(&mut WriteCodec(w));
    debug_assert!(result.is_ok(), "writing failed: {result:?}");
}

macro_rules! primitive {
    ($($ty:ty => $method:ident),+ $(,)?) => {$(
        impl Wire for $ty {
            fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
                c.$method(self)
            }
        }
    )+};
}

primitive!(
    bool => bool,
    u8 => u8,
    u16 => u16,
    u32 => u32,
    i32 => i32,
    f32 => f32,
    String => string,
);

/// A flag, then the value if it is set.
impl<T: Wire + Default> Wire for Option<T> {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut some = self.is_some();
        c.bool(&mut some)?;
        if C::READING {
            *self = some.then(T::default);
        }
        match self {
            Some(v) => v.code(c),
            None => Ok(()),
        }
    }
}

impl<A: Wire, B: Wire> Wire for (A, B) {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        self.0.code(c)?;
        self.1.code(c)
    }
}

impl<T: Wire, const N: usize> Wire for [T; N] {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        self.iter_mut().try_for_each(|v| v.code(c))
    }
}

/// An integer in `MIN..=MAX`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Int<const MIN: i32, const MAX: i32>(pub i32);

impl<const MIN: i32, const MAX: i32> Wire for Int<MIN, MAX> {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.ranged_i32(&mut self.0, MIN, MAX)
    }
}

/// An integer that takes as many bytes as it needs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Var(pub u32);

impl Wire for Var {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.var_u32(&mut self.0)
    }
}

/// A float in `MIN..=MAX`, quantized to `BITS` bits.
///
/// `Quant<0, 1, B>` doubles as "a fraction of a range only the entity knows": quantizing `v` over
/// `a..=b` gives the same bits as quantizing `(v - a) / (b - a)` over `0..=1`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Quant<const MIN: i32, const MAX: i32, const BITS: u32>(pub f32);

impl<const MIN: i32, const MAX: i32, const BITS: u32> Wire for Quant<MIN, MAX, BITS> {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.ranged_f32(&mut self.0, MIN as f32, MAX as f32, BITS)
    }
}

/// A fraction in 8 bits.
pub type Fraction = Quant<0, 1, 8>;
/// A fraction in 16 bits.
pub type Fraction16 = Quant<0, 1, 16>;

/// Codes `count` elements; `min_bits` is the least an element takes, so that a hostile count fails
/// before memory is set aside for it.
pub fn list<T: Wire + Default, C: Codec>(
    items: &mut Vec<T>,
    count: usize,
    min_bits: usize,
    c: &mut C,
) -> NetResult<()> {
    if C::READING {
        if count.saturating_mul(min_bits) > c.bits_left() {
            return Err(NetError::Malformed(format!(
                "{count} elements in a body with {} bits left",
                c.bits_left()
            )));
        }
        items.clear();
        items.resize_with(count, T::default);
    }
    items.iter_mut().take(count).try_for_each(|v| v.code(c))
}

/// A list behind a byte count.
pub fn list_u8<T: Wire + Default, C: Codec>(
    items: &mut Vec<T>,
    min_bits: usize,
    c: &mut C,
) -> NetResult<()> {
    let mut count = items.len().min(usize::from(u8::MAX)) as u8;
    c.u8(&mut count)?;
    list(items, usize::from(count), min_bits, c)
}

/// A list behind a 16-bit count.
pub fn list_u16<T: Wire + Default, C: Codec>(
    items: &mut Vec<T>,
    min_bits: usize,
    c: &mut C,
) -> NetResult<()> {
    let mut count = items.len().min(usize::from(u16::MAX)) as u16;
    c.u16(&mut count)?;
    list(items, usize::from(count), min_bits, c)
}

/// A list behind a ranged count `0..=max`.
pub fn list_ranged<T: Wire + Default, C: Codec>(
    items: &mut Vec<T>,
    max: i32,
    min_bits: usize,
    c: &mut C,
) -> NetResult<()> {
    let mut count = i32::try_from(items.len()).unwrap_or(max).min(max);
    c.ranged_i32(&mut count, 0, max)?;
    list(items, usize::try_from(count).unwrap_or(0), min_bits, c)
}

/// Defines a struct whose fields are coded in the order they are written.
macro_rules! wire_struct {
    ($(#[$m:meta])* pub struct $name:ident { $($(#[$fm:meta])* pub $field:ident: $ty:ty,)* }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Default, PartialEq)]
        pub struct $name { $($(#[$fm])* pub $field: $ty,)* }

        impl $crate::codec::Wire for $name {
            fn code<C: $crate::codec::Codec>(
                &mut self,
                c: &mut C,
            ) -> $crate::error::NetResult<()> {
                $($crate::codec::Wire::code(&mut self.$field, c)?;)*
                let _ = c;
                Ok(())
            }
        }
    };
}
pub(crate) use wire_struct;

#[cfg(test)]
mod tests {
    use super::*;

    wire_struct! {
        /// A sample.
        pub struct Sample {
            /// Flag.
            pub flag: bool,
            /// Small integer.
            pub level: Int<-10, 10>,
            /// Fraction.
            pub part: Fraction,
            /// Optional id.
            pub id: Option<u16>,
            /// Text.
            pub text: String,
        }
    }

    #[test]
    fn a_struct_is_coded_the_same_both_ways() {
        let sample = Sample {
            flag: true,
            level: Int(-7),
            part: Quant(1.0),
            id: Some(513),
            text: "x".to_owned(),
        };
        let mut w = BitWriter::new();
        write_wire(&sample, &mut w);
        // 1 + 5 + 8 + (1 + 16) + (8 + 8) bits.
        assert_eq!(w.len_bits(), 47);
        let bytes = w.finish();
        let back: Sample = read_wire(&mut BitReader::new(&bytes)).expect("reads back");
        assert_eq!(back, sample);
    }

    #[test]
    fn values_out_of_range_are_clamped_when_written() {
        let mut w = BitWriter::new();
        write_wire(&Int::<0, 10>(99), &mut w);
        write_wire(&Quant::<0, 100, 8>(f32::NAN), &mut w);
        write_wire(&Quant::<0, 100, 8>(1e9), &mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(read_wire::<Int<0, 10>>(&mut r), Ok(Int(10)));
        assert_eq!(read_wire::<Quant<0, 100, 8>>(&mut r), Ok(Quant(0.0)));
        assert_eq!(read_wire::<Quant<0, 100, 8>>(&mut r), Ok(Quant(100.0)));
    }

    #[test]
    fn a_hostile_count_is_an_error() {
        let mut items: Vec<u32> = Vec::new();
        let bytes = [0xFF, 0xFF, 1, 2, 3];
        let mut r = BitReader::new(&bytes);
        assert!(list_u16(&mut items, 32, &mut ReadCodec(&mut r)).is_err());
        assert!(items.is_empty());
    }
}
