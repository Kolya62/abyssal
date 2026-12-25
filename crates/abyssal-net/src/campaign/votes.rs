// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The votes of a campaign: buying a submarine, changing to one, sending money. One runs at a time.
//!
//! Rules: `docs/specs/net-campaign.md` §12. The segments around them are in [`crate::vote`].

use super::number_enum;
use crate::codec::{Codec, Wire, list_u8, wire_struct};
use crate::error::{NetError, NetResult};

number_enum! {
    /// What a vote is about.
    pub enum VoteTopic {
        /// Buy a submarine and change to it.
        BuyAndSwitch = 6,
        /// Buy a submarine.
        Buy = 7,
        /// Change to a submarine the crew owns.
        Switch = 8,
        /// Move money between two players or the bank.
        Money = 9,
    }
}

wire_struct! {
    /// The submarine a vote is about.
    pub struct SubChange {
        /// Its name.
        pub name: String,
        /// The things on board move along.
        pub move_items: bool,
    }
}

number_enum! {
    /// A player's answer to the running vote.
    pub enum Ballot {
        /// None.
        None = 0,
        /// Against it.
        No = 1,
        /// For it.
        Yes = 2,
    }
}

/// A player's part in a vote (a `Vote` segment, client to server, behind the topic).
#[derive(Debug, Clone, PartialEq)]
pub enum CampaignVote {
    /// Answers the running vote.
    Answer(VoteTopic, Ballot),
    /// Starts a vote about a submarine.
    Sub(VoteTopic, SubChange),
    /// Starts a vote about money. (Players ask with a transfer from the bank instead, §6.)
    Money {
        /// How much.
        amount: i32,
        /// The session number of who pays (0: the bank).
        from: u8,
        /// The session number of who gets it (0: the bank).
        to: u8,
    },
}

impl Default for CampaignVote {
    fn default() -> Self {
        Self::Answer(VoteTopic::default(), Ballot::None)
    }
}

impl CampaignVote {
    /// What it is about.
    #[must_use]
    pub fn topic(&self) -> VoteTopic {
        match self {
            Self::Answer(topic, _) | Self::Sub(topic, _) => *topic,
            Self::Money { .. } => VoteTopic::Money,
        }
    }
}

impl Wire for CampaignVote {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut topic = self.topic();
        topic.code(c)?;
        let mut starts = !matches!(self, Self::Answer(..));
        c.bool(&mut starts)?;
        if C::READING {
            *self = match (starts, topic) {
                (false, _) => Self::Answer(topic, Ballot::None),
                (true, VoteTopic::Money) => Self::Money {
                    amount: 0,
                    from: 0,
                    to: 0,
                },
                (true, _) => Self::Sub(topic, SubChange::default()),
            };
        }
        match self {
            Self::Answer(_, ballot) => {
                // Matches original behaviour: written with 32 bits, of which the server looks at
                // the lowest eight.
                let mut number = i32::from(*ballot as u8);
                c.i32(&mut number)?;
                *ballot = Ballot::from_number(number & 0xFF).unwrap_or(Ballot::None);
                Ok(())
            }
            Self::Sub(_, sub) => sub.code(c),
            Self::Money { amount, from, to } => {
                c.i32(amount)?;
                c.u8(from)?;
                c.u8(to)
            }
        }
    }
}

/// How far the running vote is.
#[derive(Debug, Clone, PartialEq)]
pub enum VoteStage {
    /// It has begun: ask the player.
    Started {
        /// The session number of who began it.
        starter: u8,
        /// Seconds there are to answer.
        seconds: u8,
        /// What exactly it is about.
        about: VoteSubject,
    },
    /// It goes on (the original never says so).
    Running,
    /// It has been decided.
    Over {
        /// It was accepted.
        passed: bool,
        /// The submarine, if it was about one.
        sub: Option<SubChange>,
    },
}

/// What a vote is about, exactly.
#[derive(Debug, Clone, PartialEq)]
pub enum VoteSubject {
    /// A submarine.
    Sub(SubChange),
    /// Money.
    Money {
        /// The session number of who pays (0: the bank).
        from: u8,
        /// The session number of who gets it (0: the bank).
        to: u8,
        /// How much.
        amount: i32,
    },
}

impl VoteSubject {
    fn empty(topic: VoteTopic) -> Self {
        match topic {
            VoteTopic::Money => Self::Money {
                from: 0,
                to: 0,
                amount: 0,
            },
            _ => Self::Sub(SubChange::default()),
        }
    }
}

mod stage {
    pub const STARTED: u8 = 1;
    pub const RUNNING: u8 = 2;
    pub const PASSED: u8 = 3;
    pub const FAILED: u8 = 4;
}

/// The running vote as the server tells it (in its `Vote` segment, behind how the lobby's votes
/// stand).
#[derive(Debug, Clone, PartialEq)]
pub struct RunningVote {
    /// What it is about.
    pub topic: VoteTopic,
    /// The session numbers of those for it.
    pub yes: Vec<u8>,
    /// The session numbers of those against it.
    pub no: Vec<u8>,
    /// How many may vote: everybody in the round but the one who began it.
    pub voters: u8,
    /// How far it is.
    pub stage: VoteStage,
}

impl Default for RunningVote {
    fn default() -> Self {
        Self {
            topic: VoteTopic::default(),
            yes: Vec::new(),
            no: Vec::new(),
            voters: 0,
            stage: VoteStage::Running,
        }
    }
}

impl RunningVote {
    /// The number of its stage; 0 stands for "no vote" and is not one of them.
    fn stage_number(&self) -> u8 {
        match self.stage {
            VoteStage::Started { .. } => stage::STARTED,
            VoteStage::Running => stage::RUNNING,
            VoteStage::Over { passed: true, .. } => stage::PASSED,
            VoteStage::Over { passed: false, .. } => stage::FAILED,
        }
    }
}

/// Codes the running vote, or that there is none.
pub fn code_running<C: Codec>(vote: &mut Option<RunningVote>, c: &mut C) -> NetResult<()> {
    let mut number = vote.as_ref().map_or(0, RunningVote::stage_number);
    c.u8(&mut number)?;
    if number == 0 {
        *vote = None;
        return Ok(());
    }
    let vote = vote.get_or_insert_default();
    vote.topic.code(c)?;
    list_u8(&mut vote.yes, 8, c)?;
    list_u8(&mut vote.no, 8, c)?;
    c.u8(&mut vote.voters)?;
    if C::READING {
        vote.stage = match number {
            stage::STARTED => VoteStage::Started {
                starter: 0,
                seconds: 0,
                about: VoteSubject::empty(vote.topic),
            },
            stage::RUNNING => VoteStage::Running,
            stage::PASSED | stage::FAILED => VoteStage::Over {
                passed: false,
                sub: None,
            },
            n => return Err(NetError::Malformed(format!("a vote has no stage {n}"))),
        };
    }
    match &mut vote.stage {
        VoteStage::Started {
            starter,
            seconds,
            about,
        } => {
            c.u8(starter)?;
            c.u8(seconds)?;
            match about {
                VoteSubject::Sub(sub) => sub.code(c),
                VoteSubject::Money { from, to, amount } => {
                    c.u8(from)?;
                    c.u8(to)?;
                    c.i32(amount)
                }
            }
        }
        VoteStage::Running => Ok(()),
        VoteStage::Over { passed, sub } => {
            c.bool(passed)?;
            // How a transfer of money ended is all there is to say about it.
            if vote.topic == VoteTopic::Money {
                *sub = None;
                return Ok(());
            }
            sub.get_or_insert_default().code(c)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitstream::{BitReader, BitWriter};
    use crate::campaign::testing::{bytes_of, refuses, round_trip};
    use crate::codec::{ReadCodec, WriteCodec};

    fn running_bytes(vote: &Option<RunningVote>) -> Vec<u8> {
        let mut w = BitWriter::new();
        code_running(&mut vote.clone(), &mut WriteCodec(&mut w)).expect("writes");
        w.finish()
    }

    fn read_running(bytes: &[u8]) -> NetResult<Option<RunningVote>> {
        let mut vote = None;
        code_running(&mut vote, &mut ReadCodec(&mut BitReader::new(bytes)))?;
        Ok(vote)
    }

    fn sub() -> SubChange {
        SubChange {
            name: "a".to_owned(),
            move_items: true,
        }
    }

    #[test]
    fn a_players_part() {
        let answer = CampaignVote::Answer(VoteTopic::Money, Ballot::Yes);
        // The flag, then 32 bits.
        assert_eq!(bytes_of(&answer), [9, 2 << 1, 0, 0, 0, 0]);
        round_trip(&answer);
        let start = CampaignVote::Sub(VoteTopic::Buy, sub());
        assert_eq!(bytes_of(&start), [7, 1 | 1 << 1, b'a' << 1, 1 << 1]);
        round_trip(&start);
        round_trip(&CampaignVote::Money {
            amount: -5,
            from: 1,
            to: 0,
        });
        // An answer that is none does not count.
        let read =
            crate::codec::read_wire::<CampaignVote>(&mut BitReader::new(&[8, 77 << 1, 0, 0, 0, 0]));
        assert_eq!(
            read,
            Ok(CampaignVote::Answer(VoteTopic::Switch, Ballot::None))
        );
        refuses::<CampaignVote>(&[1, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn the_running_vote() {
        let started = RunningVote {
            topic: VoteTopic::BuyAndSwitch,
            yes: vec![2],
            no: Vec::new(),
            voters: 3,
            stage: VoteStage::Started {
                starter: 1,
                seconds: 30,
                about: VoteSubject::Sub(sub()),
            },
        };
        let money = RunningVote {
            topic: VoteTopic::Money,
            stage: VoteStage::Started {
                starter: 1,
                seconds: 30,
                about: VoteSubject::Money {
                    from: 0,
                    to: 1,
                    amount: 300,
                },
            },
            ..started.clone()
        };
        let failed = RunningVote {
            stage: VoteStage::Over {
                passed: false,
                sub: Some(sub()),
            },
            ..started.clone()
        };
        let sent = RunningVote {
            stage: VoteStage::Over {
                passed: true,
                sub: None,
            },
            ..money.clone()
        };
        assert_eq!(
            running_bytes(&Some(started.clone())),
            [1, 6, 1, 2, 0, 3, 1, 30, 1, b'a', 1]
        );
        assert_eq!(
            running_bytes(&Some(money.clone())),
            [1, 9, 1, 2, 0, 3, 1, 30, 0, 1, 0x2C, 1, 0, 0]
        );
        assert_eq!(
            running_bytes(&Some(failed.clone())),
            [4, 6, 1, 2, 0, 3, 1 << 1, b'a' << 1, 1 << 1]
        );
        assert_eq!(running_bytes(&Some(sent.clone())), [3, 9, 1, 2, 0, 3, 1]);
        assert_eq!(running_bytes(&None), [0]);
        for vote in [
            Some(started),
            Some(money),
            Some(failed),
            Some(sent),
            Some(RunningVote::default()),
            None,
        ] {
            assert_eq!(read_running(&running_bytes(&vote)), Ok(vote));
        }
    }

    #[test]
    fn nonsense_is_refused() {
        // Stage 5; a vote about the lobby's submarine; 200 voters in an empty message.
        assert!(read_running(&[5, 6, 0, 0, 0]).is_err());
        assert!(read_running(&[1, 1, 0, 0, 0, 0, 0]).is_err());
        assert!(read_running(&[2, 6, 200, 1, 2]).is_err());
    }
}
