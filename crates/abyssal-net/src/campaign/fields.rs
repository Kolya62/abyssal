// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! One description of a serialized struct for both directions.
//!
//! Rules: `docs/specs/net-serialize.md`. What [`Wire`](crate::codec::Wire) is for packed messages,
//! [`NetFields`] is for the structs the original serializes field by field: flags, ranged numbers
//! and list lengths go into the bit field in front, everything else behind it.

use crate::error::{NetError, NetResult};
use crate::netstruct::{DEFAULT_ARRAY_MAX_SIZE, NetRead, NetWrite};

/// A direction: reading into fields or writing them out.
pub trait NetCodec {
    /// `true` when the fields are being filled from a message.
    const READING: bool;

    /// A flag.
    fn flag(&mut self, v: &mut bool) -> NetResult<()>;
    /// A whole number in `min..=max`, in the bit field.
    fn ranged(&mut self, v: &mut i32, min: i32, max: i32) -> NetResult<()>;
    /// A byte.
    fn byte(&mut self, v: &mut u8) -> NetResult<()>;
    /// 16 bits.
    fn short(&mut self, v: &mut u16) -> NetResult<()>;
    /// 32 bits.
    fn word(&mut self, v: &mut u32) -> NetResult<()>;
    /// A float.
    fn float(&mut self, v: &mut f32) -> NetResult<()>;
    /// A text.
    fn text(&mut self, v: &mut String) -> NetResult<()>;
}

impl NetCodec for NetWrite {
    const READING: bool = false;

    fn flag(&mut self, v: &mut bool) -> NetResult<()> {
        self.write_bool(*v);
        Ok(())
    }
    fn ranged(&mut self, v: &mut i32, min: i32, max: i32) -> NetResult<()> {
        self.write_ranged_i32((*v).clamp(min, max), min, max);
        Ok(())
    }
    fn byte(&mut self, v: &mut u8) -> NetResult<()> {
        self.write_byte(*v);
        Ok(())
    }
    fn short(&mut self, v: &mut u16) -> NetResult<()> {
        self.write_u16(*v);
        Ok(())
    }
    fn word(&mut self, v: &mut u32) -> NetResult<()> {
        self.write_u32(*v);
        Ok(())
    }
    fn float(&mut self, v: &mut f32) -> NetResult<()> {
        self.write_f32(*v);
        Ok(())
    }
    fn text(&mut self, v: &mut String) -> NetResult<()> {
        self.write_string(v);
        Ok(())
    }
}

impl NetCodec for NetRead<'_, '_> {
    const READING: bool = true;

    fn flag(&mut self, v: &mut bool) -> NetResult<()> {
        *v = self.read_bool()?;
        Ok(())
    }
    fn ranged(&mut self, v: &mut i32, min: i32, max: i32) -> NetResult<()> {
        let n = self.read_ranged_i32(min, max)?;
        // The bits can hold more than the range.
        if !(min..=max).contains(&n) {
            return Err(NetError::Malformed(format!(
                "{n} is outside of {min}..={max}"
            )));
        }
        *v = n;
        Ok(())
    }
    fn byte(&mut self, v: &mut u8) -> NetResult<()> {
        *v = self.read_byte()?;
        Ok(())
    }
    fn short(&mut self, v: &mut u16) -> NetResult<()> {
        *v = self.read_u16()?;
        Ok(())
    }
    fn word(&mut self, v: &mut u32) -> NetResult<()> {
        *v = self.read_u32()?;
        Ok(())
    }
    fn float(&mut self, v: &mut f32) -> NetResult<()> {
        *v = self.read_f32()?;
        Ok(())
    }
    fn text(&mut self, v: &mut String) -> NetResult<()> {
        *v = self.read_string()?;
        Ok(())
    }
}

/// A serialized struct, or a part of one.
pub trait NetFields {
    /// Codes the fields in order.
    fn fields<C: NetCodec>(&mut self, c: &mut C) -> NetResult<()>;
}

macro_rules! plain {
    ($($ty:ty => $method:ident),+ $(,)?) => {$(
        impl NetFields for $ty {
            fn fields<C: NetCodec>(&mut self, c: &mut C) -> NetResult<()> {
                c.$method(self)
            }
        }
    )+};
}

plain!(
    bool => flag,
    u8 => byte,
    u16 => short,
    u32 => word,
    f32 => float,
    String => text,
);

impl NetFields for i32 {
    fn fields<C: NetCodec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut bits = *self as u32;
        c.word(&mut bits)?;
        *self = bits as i32;
        Ok(())
    }
}

/// A flag in the bit field, then the value if it is set.
impl<T: NetFields + Default> NetFields for Option<T> {
    fn fields<C: NetCodec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut some = self.is_some();
        c.flag(&mut some)?;
        if C::READING {
            *self = some.then(T::default);
        }
        match self {
            Some(v) => v.fields(c),
            None => Ok(()),
        }
    }
}

/// A list whose length may be anything a 16-bit number holds.
impl<T: NetFields + Default> NetFields for Vec<T> {
    fn fields<C: NetCodec>(&mut self, c: &mut C) -> NetResult<()> {
        list(self, DEFAULT_ARRAY_MAX_SIZE, c)
    }
}

impl<const N: usize> NetFields for [u8; N] {
    fn fields<C: NetCodec>(&mut self, c: &mut C) -> NetResult<()> {
        self.iter_mut().try_for_each(|b| c.byte(b))
    }
}

/// Codes a list of at most `max` elements.
pub fn list<T: NetFields + Default, C: NetCodec>(
    items: &mut Vec<T>,
    max: i32,
    c: &mut C,
) -> NetResult<()> {
    let mut count = i32::try_from(items.len()).unwrap_or(max).min(max);
    c.ranged(&mut count, 0, max)?;
    let count = usize::try_from(count).unwrap_or(0);
    if C::READING {
        items.clear();
        // One by one: a false count ends with the message, before much memory is taken for it.
        for _ in 0..count {
            let mut item = T::default();
            item.fields(c)?;
            items.push(item);
        }
        return Ok(());
    }
    items.iter_mut().take(count).try_for_each(|v| v.fields(c))
}

/// Defines a serialized struct whose fields are coded in the order they are written.
macro_rules! net_struct {
    ($(#[$m:meta])* pub struct $name:ident { $($(#[$fm:meta])* pub $field:ident: $ty:ty,)* }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Default, PartialEq)]
        pub struct $name { $($(#[$fm])* pub $field: $ty,)* }

        impl $crate::campaign::fields::NetFields for $name {
            fn fields<C: $crate::campaign::fields::NetCodec>(
                &mut self,
                c: &mut C,
            ) -> $crate::error::NetResult<()> {
                $($crate::campaign::fields::NetFields::fields(&mut self.$field, c)?;)*
                Ok(())
            }
        }
    };
}
pub(crate) use net_struct;

/// Writes a struct at the writer's position.
pub fn write_fields<T: NetFields + Clone>(value: &T, w: &mut crate::bitstream::BitWriter) {
    let mut out = NetWrite::new();
    // Writing cannot fail: every method of the writer returns `Ok`.
    let result = value.clone().fields(&mut out);
    debug_assert!(result.is_ok(), "writing failed: {result:?}");
    out.write_into(w);
}

/// Reads a struct at the reader's position.
pub fn read_fields<T: NetFields + Default>(r: &mut crate::bitstream::BitReader) -> NetResult<T> {
    let mut value = T::default();
    value.fields(&mut NetRead::begin(r)?)?;
    Ok(value)
}

/// What the tests of the structs share.
#[cfg(test)]
pub(crate) mod testing {
    use super::{NetFields, read_fields, write_fields};
    use crate::bitstream::{BitReader, BitWriter};

    /// The bytes of a struct.
    pub fn bytes_of<T: NetFields + Clone>(value: &T) -> Vec<u8> {
        let mut w = BitWriter::new();
        write_fields(value, &mut w);
        w.finish()
    }

    /// Writes a struct and reads it back; cut short at any byte it must not panic.
    pub fn round_trip<T: NetFields + Default + Clone + PartialEq + std::fmt::Debug>(value: &T) {
        let bytes = bytes_of(value);
        let mut r = BitReader::new(&bytes);
        assert_eq!(&read_fields::<T>(&mut r).expect("reads back"), value);
        assert_eq!(r.bits_remaining(), 0);
        for n in 0..bytes.len() {
            // Without the bit field there is no struct.
            let cut = read_fields::<T>(&mut BitReader::new(&bytes[..n]));
            assert!(n > 0 || cut.is_err());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{bytes_of, round_trip};
    use super::*;
    use crate::bitstream::BitReader;

    net_struct! {
        /// A sample.
        pub struct Sample {
            /// Flag.
            pub on: bool,
            /// Number.
            pub amount: i32,
            /// Optional id.
            pub id: Option<u16>,
            /// Names.
            pub names: Vec<String>,
        }
    }

    #[test]
    fn flags_and_lengths_come_first() {
        let sample = Sample {
            on: true,
            amount: -2,
            id: Some(0x0201),
            names: vec!["x".to_owned()],
        };
        // on 1, id 1, length 1 in 16 bits: 1110000|000000 00000 in groups of seven.
        assert_eq!(
            bytes_of(&sample),
            [
                0b0000_0111,
                0,
                0b1000_0000,
                0xFE,
                0xFF,
                0xFF,
                0xFF,
                0x01,
                0x02,
                1,
                b'x'
            ]
        );
        round_trip(&sample);
        round_trip(&Sample::default());
    }

    #[test]
    fn a_false_length_is_an_error() {
        // The length 65535 and nothing behind it.
        let bytes = [0x7F, 0x7F, 0b1000_0011];
        assert!(read_fields::<Vec<u32>>(&mut BitReader::new(&bytes)).is_err());
    }
}
