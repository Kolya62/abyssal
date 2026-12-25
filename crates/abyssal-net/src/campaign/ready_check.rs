// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The ready check: somebody asks whether everybody is ready, and sees the answers.
//!
//! Rules: `docs/specs/net-campaign.md` §9. It exists in every mode; only the campaign has the button.

use super::number_enum;
use crate::codec::{Codec, Wire, list_u16, wire_struct};
use crate::error::{NetError, NetResult};

number_enum! {
    /// What a player has answered.
    pub enum ReadyAnswer {
        /// Nothing yet.
        None = 0,
        /// Ready.
        Yes = 1,
        /// Not ready.
        No = 2,
    }
}

mod step {
    pub const START: u8 = 0;
    pub const UPDATE: u8 = 1;
    pub const END: u8 = 2;
}

/// A client's part (`ReadyCheck`, client to server).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReadyCheckRequest {
    /// Ask everybody.
    #[default]
    Start,
    /// This player's answer.
    Answer(ReadyAnswer),
}

impl Wire for ReadyCheckRequest {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut step = match self {
            Self::Start => step::START,
            Self::Answer(_) => step::UPDATE,
        };
        c.u8(&mut step)?;
        if C::READING {
            *self = match step {
                step::START => Self::Start,
                step::UPDATE => Self::Answer(ReadyAnswer::None),
                n => return Err(no_step(n)),
            };
        }
        match self {
            Self::Start => Ok(()),
            Self::Answer(answer) => answer.code(c),
        }
    }
}

fn no_step(n: u8) -> NetError {
    NetError::Malformed(format!("a ready check has no step {n}"))
}

/// Seconds since 1970.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnixTime(pub i64);

impl Wire for UnixTime {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        // 64 bits, the low half first.
        let mut low = self.0 as u32;
        let mut high = (self.0 >> 32) as u32;
        c.u32(&mut low)?;
        c.u32(&mut high)?;
        self.0 = (i64::from(high) << 32) | i64::from(low);
        Ok(())
    }
}

/// A ready check begins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadyCheckStart {
    /// Since when.
    pub since: UnixTime,
    /// Until when answers count.
    pub until: UnixTime,
    /// The name of who asks (empty: the server).
    pub author: String,
    /// Their session number.
    pub author_id: Option<u8>,
    /// The session numbers of all who are asked.
    pub asked: Vec<u8>,
}

impl Wire for ReadyCheckStart {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        self.since.code(c)?;
        self.until.code(c)?;
        c.string(&mut self.author)?;
        self.author_id.code(c)?;
        list_u16(&mut self.asked, 8, c)
    }
}

wire_struct! {
    /// A player and their answer at the end.
    pub struct FinalAnswer {
        /// The session number.
        pub client: u8,
        /// The answer.
        pub answer: ReadyAnswer,
    }
}

/// The server's part (`ReadyCheck`, server to client).
#[derive(Debug, Clone, PartialEq)]
pub enum ReadyCheckNews {
    /// It begins.
    Start(ReadyCheckStart),
    /// Somebody has answered.
    Answer {
        /// The answer.
        answer: ReadyAnswer,
        /// The session number.
        client: u8,
    },
    /// It is over: everybody has answered or the time is up.
    End(Vec<FinalAnswer>),
}

impl Default for ReadyCheckNews {
    fn default() -> Self {
        Self::End(Vec::new())
    }
}

impl Wire for ReadyCheckNews {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut step = match self {
            Self::Start(_) => step::START,
            Self::Answer { .. } => step::UPDATE,
            Self::End(_) => step::END,
        };
        c.u8(&mut step)?;
        if C::READING {
            *self = match step {
                step::START => Self::Start(ReadyCheckStart::default()),
                step::UPDATE => Self::Answer {
                    answer: ReadyAnswer::None,
                    client: 0,
                },
                step::END => Self::End(Vec::new()),
                n => return Err(no_step(n)),
            };
        }
        match self {
            Self::Start(start) => start.code(c),
            Self::Answer { answer, client } => {
                answer.code(c)?;
                c.u8(client)
            }
            Self::End(answers) => list_u16(answers, 16, c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::testing::{bytes_of, refuses, round_trip};

    #[test]
    fn requests() {
        assert_eq!(bytes_of(&ReadyCheckRequest::Start), [0]);
        assert_eq!(
            bytes_of(&ReadyCheckRequest::Answer(ReadyAnswer::No)),
            [1, 2]
        );
        round_trip(&ReadyCheckRequest::Start);
        round_trip(&ReadyCheckRequest::Answer(ReadyAnswer::Yes));
        // Only the server ends it, and there is no third answer.
        refuses::<ReadyCheckRequest>(&[2]);
        refuses::<ReadyCheckRequest>(&[1, 3]);
    }

    #[test]
    fn the_start_byte_by_byte() {
        let start = ReadyCheckNews::Start(ReadyCheckStart {
            since: UnixTime(0x01_0203_0405),
            until: UnixTime(-1),
            author: "A".to_owned(),
            author_id: Some(4),
            asked: vec![4, 5],
        });
        let mut bytes = vec![0, 5, 4, 3, 2, 1, 0, 0, 0];
        bytes.extend([0xFF; 8]);
        // The flag shifts the rest by one bit: the id 4, two ids, 4 and 5.
        bytes.extend([1, b'A', 1 | 4 << 1, 2 << 1, 0, 4 << 1, 5 << 1, 0]);
        assert_eq!(bytes_of(&start), bytes);
        round_trip(&start);
        round_trip(&ReadyCheckNews::Start(ReadyCheckStart::default()));
    }

    #[test]
    fn answers_and_the_end() {
        let answer = ReadyCheckNews::Answer {
            answer: ReadyAnswer::Yes,
            client: 9,
        };
        assert_eq!(bytes_of(&answer), [1, 1, 9]);
        round_trip(&answer);
        let end = ReadyCheckNews::End(vec![FinalAnswer {
            client: 9,
            answer: ReadyAnswer::No,
        }]);
        assert_eq!(bytes_of(&end), [2, 1, 0, 9, 2]);
        round_trip(&end);
        refuses::<ReadyCheckNews>(&[2, 0xFF, 0xFF, 9, 2]);
        refuses::<ReadyCheckNews>(&[3]);
    }
}
