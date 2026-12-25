// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The medical clinic, whose list of treatments all players share.
//!
//! Rules: `docs/specs/net-campaign.md` §8. Both directions are a byte for what it is about, from the
//! server another for whose request it answers, and a serialized struct if there is more to say.

use super::fields::{NetCodec, NetFields, net_struct};
use super::number_enum;
use crate::bitstream::{BitReader, BitWriter};
use crate::codec::{ReadCodec, Wire, WriteCodec};
use crate::error::{NetError, NetResult};
use crate::netstruct::{NetRead, NetWrite};

net_struct! {
    /// An affliction and what its treatment costs.
    pub struct NetAffliction {
        /// The affliction.
        pub affliction: String,
        /// Its strength, all limbs together.
        pub strength: u16,
        /// The vitality it takes.
        pub vitality: i32,
        /// The price.
        pub price: u16,
    }
}

net_struct! {
    /// A crew member with afflictions.
    pub struct Patient {
        /// The id of the character info (0: nobody).
        pub info: i32,
        /// The afflictions.
        pub afflictions: Vec<NetAffliction>,
    }
}

net_struct! {
    /// A treatment that is taken off the list.
    pub struct Dropped {
        /// Whose; only who it is counts.
        pub patient: Patient,
        /// Which; only what it is counts.
        pub affliction: NetAffliction,
    }
}

number_enum! {
    /// What came of healing.
    pub enum HealResult {
        /// Something went wrong.
        Unknown = 0,
        /// Paid and healed.
        Done = 1,
        /// Not enough money.
        TooExpensive = 2,
        /// The outpost is fighting the crew.
        Refused = 3,
    }
}

number_enum! {
    /// Whose request a message of the server answers.
    pub enum ClinicReply {
        /// The receiver's own.
        Yours = 0,
        /// Somebody else's, or nobody's.
        News = 1,
    }
}

mod kind {
    pub const AFFLICTIONS: u8 = 0;
    pub const AFFLICTIONS_CHANGED: u8 = 1;
    pub const UNSUBSCRIBE: u8 = 2;
    pub const PENDING: u8 = 3;
    pub const ADD: u8 = 4;
    pub const REMOVE: u8 = 5;
    pub const CLEAR: u8 = 6;
    pub const HEAL: u8 = 7;
    pub const ADD_EVERYTHING: u8 = 8;
}

fn unknown(kind: u8) -> NetError {
    NetError::Malformed(format!("nothing at the clinic is numbered {kind}"))
}

/// What a client asks of the clinic (`Medical`, client to server).
#[derive(Debug, Clone, PartialEq)]
pub enum ClinicRequest {
    /// What somebody suffers from, and news of it for a minute. The list goes empty.
    Afflictions(Patient),
    /// No more news.
    Unsubscribe,
    /// The list as it is.
    Pending,
    /// Put these treatments of somebody on the list.
    Add(Patient),
    /// Take one off.
    Remove(Dropped),
    /// Empty the list.
    Clear,
    /// Pay and heal.
    Heal,
    /// Put everything of everybody on the list.
    AddEverything,
}

impl ClinicRequest {
    fn kind(&self) -> u8 {
        match self {
            Self::Afflictions(_) => kind::AFFLICTIONS,
            Self::Unsubscribe => kind::UNSUBSCRIBE,
            Self::Pending => kind::PENDING,
            Self::Add(_) => kind::ADD,
            Self::Remove(_) => kind::REMOVE,
            Self::Clear => kind::CLEAR,
            Self::Heal => kind::HEAL,
            Self::AddEverything => kind::ADD_EVERYTHING,
        }
    }

    fn of_kind(kind: u8) -> NetResult<Self> {
        Ok(match kind {
            kind::AFFLICTIONS => Self::Afflictions(Patient::default()),
            kind::UNSUBSCRIBE => Self::Unsubscribe,
            kind::PENDING => Self::Pending,
            kind::ADD => Self::Add(Patient::default()),
            kind::REMOVE => Self::Remove(Dropped::default()),
            kind::CLEAR => Self::Clear,
            kind::HEAL => Self::Heal,
            kind::ADD_EVERYTHING => Self::AddEverything,
            other => return Err(unknown(other)),
        })
    }

    /// Whether a struct follows the byte.
    fn has_more(&self) -> bool {
        matches!(self, Self::Afflictions(_) | Self::Add(_) | Self::Remove(_))
    }

    fn more<C: NetCodec>(&mut self, c: &mut C) -> NetResult<()> {
        match self {
            Self::Afflictions(patient) | Self::Add(patient) => patient.fields(c),
            Self::Remove(dropped) => dropped.fields(c),
            _ => Ok(()),
        }
    }

    /// Writes the request.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_byte(self.kind());
        if self.has_more() {
            write_more(w, |out| self.clone().more(out));
        }
    }

    /// Reads a request.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let mut request = Self::of_kind(r.read_byte()?)?;
        if request.has_more() {
            request.more(&mut NetRead::begin(r)?)?;
        }
        Ok(request)
    }
}

/// What the clinic says.
#[derive(Debug, Clone, PartialEq)]
pub enum ClinicNews {
    /// What the crew member the client asked for suffers from.
    Afflictions(Patient),
    /// It has changed.
    AfflictionsChanged(Patient),
    /// The list.
    Pending(Vec<Patient>),
    /// These have been put on the list; an entry replaces the one of the same patient.
    Added(Vec<Patient>),
    /// This has been taken off.
    Removed(Dropped),
    /// The list is empty.
    Cleared,
    /// Somebody wanted to pay.
    Healed(HealResult),
}

impl ClinicNews {
    fn kind(&self) -> u8 {
        match self {
            Self::Afflictions(_) => kind::AFFLICTIONS,
            Self::AfflictionsChanged(_) => kind::AFFLICTIONS_CHANGED,
            Self::Pending(_) => kind::PENDING,
            Self::Added(_) => kind::ADD,
            Self::Removed(_) => kind::REMOVE,
            Self::Cleared => kind::CLEAR,
            Self::Healed(_) => kind::HEAL,
        }
    }

    fn of_kind(kind: u8) -> NetResult<Self> {
        Ok(match kind {
            kind::AFFLICTIONS => Self::Afflictions(Patient::default()),
            kind::AFFLICTIONS_CHANGED => Self::AfflictionsChanged(Patient::default()),
            kind::PENDING => Self::Pending(Vec::new()),
            kind::ADD => Self::Added(Vec::new()),
            kind::REMOVE => Self::Removed(Dropped::default()),
            kind::CLEAR => Self::Cleared,
            kind::HEAL => Self::Healed(HealResult::default()),
            other => return Err(unknown(other)),
        })
    }

    fn more<C: NetCodec>(&mut self, c: &mut C) -> NetResult<()> {
        match self {
            Self::Afflictions(patient) | Self::AfflictionsChanged(patient) => patient.fields(c),
            Self::Pending(list) | Self::Added(list) => list.fields(c),
            Self::Removed(dropped) => dropped.fields(c),
            Self::Healed(result) => result.fields(c),
            Self::Cleared => Ok(()),
        }
    }

    /// Writes the message; `reply` says whose request it answers.
    pub fn write(&self, reply: ClinicReply, w: &mut BitWriter) {
        w.write_byte(self.kind());
        let written = { reply }.code(&mut WriteCodec(w));
        debug_assert!(written.is_ok());
        if *self != Self::Cleared {
            write_more(w, |out| self.clone().more(out));
        }
    }

    /// Reads a message and whose request it answers.
    pub fn read(r: &mut BitReader) -> NetResult<(Self, ClinicReply)> {
        let mut news = Self::of_kind(r.read_byte()?)?;
        let mut reply = ClinicReply::default();
        reply.code(&mut ReadCodec(r))?;
        if news != Self::Cleared {
            news.more(&mut NetRead::begin(r)?)?;
        }
        Ok((news, reply))
    }
}

fn write_more(w: &mut BitWriter, more: impl FnOnce(&mut NetWrite) -> NetResult<()>) {
    let mut out = NetWrite::new();
    // Writing cannot fail: every method of the writer returns `Ok`.
    let written = more(&mut out);
    debug_assert!(written.is_ok(), "writing failed: {written:?}");
    out.write_into(w);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patient() -> Patient {
        Patient {
            info: 0x0102,
            afflictions: vec![NetAffliction {
                affliction: "ab".to_owned(),
                strength: 50,
                vitality: -3,
                price: 0x0304,
            }],
        }
    }

    fn written(request: &ClinicRequest) -> Vec<u8> {
        let mut w = BitWriter::new();
        request.write(&mut w);
        w.finish()
    }

    #[test]
    fn every_request_round_trips() {
        for request in [
            ClinicRequest::Afflictions(Patient {
                info: 9,
                afflictions: Vec::new(),
            }),
            ClinicRequest::Unsubscribe,
            ClinicRequest::Pending,
            ClinicRequest::Add(patient()),
            ClinicRequest::Remove(Dropped {
                patient: patient(),
                affliction: patient().afflictions.remove(0),
            }),
            ClinicRequest::Clear,
            ClinicRequest::Heal,
            ClinicRequest::AddEverything,
        ] {
            let bytes = written(&request);
            let mut r = BitReader::new(&bytes);
            assert_eq!(ClinicRequest::read(&mut r).as_ref(), Ok(&request));
            assert_eq!(r.bits_remaining(), 0);
        }
    }

    #[test]
    fn a_request_byte_by_byte() {
        assert_eq!(written(&ClinicRequest::Heal), [7]);
        assert_eq!(
            written(&ClinicRequest::Add(patient())),
            [
                4, // what
                1, 0, 0x80, // one affliction, in 16 bits
                0x02, 0x01, 0, 0, // who
                2, b'a', b'b', 50, 0, 0xFD, 0xFF, 0xFF, 0xFF, 0x04, 0x03
            ]
        );
    }

    #[test]
    fn all_news_round_trip() {
        for news in [
            ClinicNews::Afflictions(patient()),
            ClinicNews::AfflictionsChanged(patient()),
            ClinicNews::Pending(vec![patient(), Patient::default()]),
            ClinicNews::Added(Vec::new()),
            ClinicNews::Removed(Dropped::default()),
            ClinicNews::Cleared,
            ClinicNews::Healed(HealResult::Refused),
        ] {
            for reply in [ClinicReply::Yours, ClinicReply::News] {
                let mut w = BitWriter::new();
                news.write(reply, &mut w);
                let bytes = w.finish();
                let mut r = BitReader::new(&bytes);
                assert_eq!(ClinicNews::read(&mut r), Ok((news.clone(), reply)));
                assert_eq!(r.bits_remaining(), 0);
            }
        }
    }

    #[test]
    fn news_byte_by_byte() {
        let mut w = BitWriter::new();
        ClinicNews::Healed(HealResult::TooExpensive).write(ClinicReply::News, &mut w);
        // The result is two bits of the bit field.
        assert_eq!(w.finish(), [7, 1, 0x80 | 2]);
        let mut w = BitWriter::new();
        ClinicNews::Cleared.write(ClinicReply::Yours, &mut w);
        assert_eq!(w.finish(), [6, 0]);
    }

    #[test]
    fn nonsense_is_refused() {
        // A request with a number only news have, and one nobody has.
        assert!(ClinicRequest::read(&mut BitReader::new(&[1, 0x80])).is_err());
        assert!(ClinicRequest::read(&mut BitReader::new(&[9])).is_err());
        // An answer to neither.
        assert!(ClinicNews::read(&mut BitReader::new(&[6, 2])).is_err());
        // A list of 65535 patients in an empty message.
        let bytes = [3, 0, 0x7F, 0x7F, 0x83];
        assert!(ClinicNews::read(&mut BitReader::new(&bytes)).is_err());
    }
}
