// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a server and its clients tell each other about a multiplayer campaign.
//!
//! Rules: `docs/specs/net-campaign.md`; the design around it: `docs/adr/0034-multiplayer-campaign.md`.
//!
//! These are the wire formats only, as plain values. Each has one description for reading and
//! writing: [`Wire`](crate::codec::Wire) for packed messages, [`NetFields`](fields::NetFields) for
//! the original's serialized structs. Who may send what, and what it does, is not decided here.

pub mod clinic;
pub mod crew;
pub mod fields;
pub mod flags;
pub mod money;
pub mod ready_check;
pub mod request;
pub mod setup;
pub mod trade;
pub mod update;
pub mod votes;

pub use clinic::{ClinicNews, ClinicReply, ClinicRequest, HealResult, NetAffliction, Patient};
pub use crew::{
    BotTakeover, CrewRequest, CrewState, PendingHire, RecipeUnlocked, ReserveToggle, SpawnChoice,
};
pub use flags::{CampaignFlag, FlagSet, UpdateIds};
pub use money::{MoneyTransfer, SalaryChange, WalletNews, WalletUpdate};
pub use ready_check::{ReadyAnswer, ReadyCheckNews, ReadyCheckRequest};
pub use request::CampaignRequest;
pub use setup::{BackupList, BackupRequest, CampaignSetup, NewCampaign, SaveList};
pub use trade::{PurchaseLine, SoldLine, StoreGoods, StoreLines, StoreRejection, StoresMessage};
pub use update::CampaignUpdate;
pub use votes::{CampaignVote, RunningVote};

use crate::codec::{Codec, Wire};
use crate::error::NetResult;

/// "None" where a place on the map is named by its 16-bit index.
const NO_PLACE: u16 = u16::MAX;

/// The index of a place on the campaign map, or none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Place(pub Option<u16>);

impl Wire for Place {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut index = self.0.unwrap_or(NO_PLACE);
        c.u16(&mut index)?;
        self.0 = (index != NO_PLACE).then_some(index);
        Ok(())
    }
}

/// A flag that fills up its byte. It must begin at a byte's start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PaddedFlag(pub bool);

impl Wire for PaddedFlag {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut byte = u8::from(self.0);
        c.u8(&mut byte)?;
        // What stands in the padding means nothing.
        self.0 = byte & 1 != 0;
        Ok(())
    }
}

/// Defines a plain enum by its numbers on the wire: a byte in packed messages, a ranged number in
/// serialized structs. The numbers must be written in ascending order; the first is the default.
macro_rules! number_enum {
    ($(#[$m:meta])* pub enum $name:ident { $($(#[$vm:meta])* $variant:ident = $value:literal,)+ }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum $name { $($(#[$vm])* $variant = $value,)+ }

        impl $name {
            /// Every value, in ascending order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The value with this number.
            pub fn from_number(n: i32) -> $crate::error::NetResult<Self> {
                match n {
                    $($value => Ok(Self::$variant),)+
                    _ => Err($crate::error::NetError::Malformed(format!(
                        concat!("no ", stringify!($name), " {}"), n
                    ))),
                }
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::ALL[0]
            }
        }

        impl $crate::codec::Wire for $name {
            fn code<C: $crate::codec::Codec>(
                &mut self,
                c: &mut C,
            ) -> $crate::error::NetResult<()> {
                let mut n = *self as u8;
                c.u8(&mut n)?;
                *self = Self::from_number(i32::from(n))?;
                Ok(())
            }
        }

        impl $crate::campaign::fields::NetFields for $name {
            fn fields<C: $crate::campaign::fields::NetCodec>(
                &mut self,
                c: &mut C,
            ) -> $crate::error::NetResult<()> {
                let mut n = *self as i32;
                let (least, most) = (Self::ALL[0] as i32, Self::ALL[Self::ALL.len() - 1] as i32);
                c.ranged(&mut n, least, most)?;
                *self = Self::from_number(n)?;
                Ok(())
            }
        }
    };
}
pub(crate) use number_enum;

/// What the tests of the messages share.
#[cfg(test)]
pub(crate) mod testing {
    use crate::bitstream::{BitReader, BitWriter};
    use crate::codec::{Wire, read_wire, write_wire};
    use crate::error::NetError;

    /// The bytes of a value.
    pub fn bytes_of<T: Wire + Clone>(value: &T) -> Vec<u8> {
        let mut w = BitWriter::new();
        write_wire(value, &mut w);
        w.finish()
    }

    /// Writes a value and reads it back; nothing may be left over. Cut short at any byte it must not
    /// panic (nor always fail: a missing text reads as an empty one, as in the original).
    pub fn round_trip<T: Wire + Default + Clone + PartialEq + std::fmt::Debug>(value: &T) {
        let bytes = bytes_of(value);
        let mut r = BitReader::new(&bytes);
        assert_eq!(&read_wire::<T>(&mut r).expect("reads back"), value);
        assert!(r.bits_remaining() < 8, "{} bits left", r.bits_remaining());
        for n in 0..bytes.len() {
            let _ = read_wire::<T>(&mut BitReader::new(&bytes[..n]));
        }
    }

    /// Reading these bytes must fail.
    pub fn refuses<T: Wire + Default + std::fmt::Debug>(bytes: &[u8]) {
        let read = read_wire::<T>(&mut BitReader::new(bytes));
        assert!(matches!(read, Err(NetError::Malformed(_))), "{read:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{bytes_of, round_trip};
    use super::*;

    #[test]
    fn no_place_is_the_largest_number() {
        assert_eq!(bytes_of(&Place(Some(0x0102))), [0x02, 0x01]);
        assert_eq!(bytes_of(&Place(None)), [0xFF, 0xFF]);
        round_trip(&Place(None));
        round_trip(&Place(Some(7)));
    }

    #[test]
    fn a_padded_flag_is_a_whole_byte() {
        assert_eq!(bytes_of(&PaddedFlag(true)), [1]);
        round_trip(&PaddedFlag(false));
    }
}
