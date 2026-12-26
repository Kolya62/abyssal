// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The messages about achievements, numbers and cheats.
//!
//! Rules: `docs/specs/achievements.md` §5.3.

use crate::bitstream::{BitReader, BitWriter};
use crate::campaign::fields::net_struct;
use crate::campaign::number_enum;
use crate::error::NetResult;

number_enum! {
    /// A number Steam keeps of a player.
    pub enum Number {
        /// How often the game was started.
        Launches = 0,
        /// Monsters killed.
        Monsters = 1,
        /// Humans killed.
        Humans = 2,
        /// Kilometres travelled.
        Kilometres = 3,
        /// Hours in the submarine editor.
        EditorHours = 4,
        /// Metres travelled.
        Metres = 5,
        /// Minutes in the submarine editor.
        EditorMinutes = 6,
    }
}

net_struct! {
    /// A number has grown (`AchievementStat`, server to client).
    pub struct Growth {
        /// Which.
        pub number: Number,
        /// By how much.
        pub amount: f32,
    }
}

/// What the console of the server has changed (`DebugValues`, server to client).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebugValues {
    /// Cheats are on.
    pub cheats: bool,
    /// How much faster plants grow.
    pub plants: f32,
}

impl Default for DebugValues {
    fn default() -> Self {
        Self {
            cheats: false,
            plants: 1.0,
        }
    }
}

impl DebugValues {
    /// Writes the body of the message.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_bool(self.cheats);
        w.write_f32(self.plants);
    }

    /// Reads the body of the message.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        Ok(Self {
            cheats: r.read_bool()?,
            plants: r.read_f32()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::fields::{read_fields, write_fields};

    fn bytes(write: impl FnOnce(&mut BitWriter)) -> Vec<u8> {
        let mut w = BitWriter::new();
        write(&mut w);
        w.finish()
    }

    #[test]
    fn a_grown_number_is_a_bit_field_and_a_float() {
        let growth = Growth {
            number: Number::Humans,
            amount: 1.0,
        };
        let sent = bytes(|w| write_fields(&growth, w));
        // Three bits for the number, lowest first, and the mark of the last byte; then the float.
        assert_eq!(sent, [0b1000_0010, 0, 0, 0x80, 0x3F]);
        let mut r = BitReader::new(&sent);
        assert_eq!(read_fields::<Growth>(&mut r).unwrap(), growth);
        // There is no eighth number.
        let mut r = BitReader::new(&[0b1000_0111, 0, 0, 0x80, 0x3F]);
        assert!(read_fields::<Growth>(&mut r).is_err());
    }

    #[test]
    fn debug_values_are_a_bit_and_a_float() {
        let on = DebugValues {
            cheats: true,
            ..DebugValues::default()
        };
        let sent = bytes(|w| on.write(w));
        // The float follows the bit at once: 1.0 is 0x3F80_0000, moved up by one.
        assert_eq!(sent, [0x01, 0x00, 0x00, 0x7F, 0x00]);
        assert_eq!(DebugValues::read(&mut BitReader::new(&sent)).unwrap(), on);
        assert!(DebugValues::read(&mut BitReader::new(&sent[..2])).is_err());
    }
}
