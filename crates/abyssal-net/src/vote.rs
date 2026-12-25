// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The `Vote` segments: what a player votes for, and how the votes stand.
//!
//! Rules: docs/specs/net-ingame-framing.md §Vote, docs/specs/net-campaign.md §12.
//!
//! A vote is a type byte, a payload that depends on the type, and padding. The votes of a campaign
//! are in [`crate::campaign::votes`].

use crate::bitstream::{BitReader, BitWriter};
use crate::campaign::votes::{CampaignVote, RunningVote, code_running};
use crate::client_list::VoteType;
use crate::codec::{ReadCodec, WriteCodec, read_wire, write_wire};
use crate::error::{NetError, NetResult};

/// A client's outgoing vote.
#[derive(Debug, Clone, PartialEq)]
pub enum ClientVote {
    /// Vote for a submarine. The hash is sent only when the submarine is unknown client-side
    /// (`equality_check_val <= 0`), so the server can match it by file hash.
    Sub {
        /// The submarine's `EqualityCheckVal`.
        equality_check_val: i32,
        /// The submarine's MD5 hash (present iff `equality_check_val <= 0`).
        hash: Option<String>,
    },
    /// Vote for a game mode, by identifier.
    Mode {
        /// The game-mode identifier.
        mode_identifier: String,
    },
    /// Vote to end the current round.
    EndRound(bool),
    /// Vote to kick the client with this session id.
    Kick {
        /// The target client's session id.
        session_id: u8,
    },
    /// Signal ready / not ready to start the round.
    StartRound(bool),
    /// A vote of the campaign, or the answer to one.
    Campaign(CampaignVote),
    /// Accuse this client of being the traitor (0: nobody).
    Traitor {
        /// The accused client's session id.
        session_id: i32,
    },
}

impl ClientVote {
    /// The vote type.
    #[must_use]
    pub fn vote_type(&self) -> VoteType {
        match self {
            ClientVote::Sub { .. } => VoteType::Sub,
            ClientVote::Mode { .. } => VoteType::Mode,
            ClientVote::EndRound(_) => VoteType::EndRound,
            ClientVote::Kick { .. } => VoteType::Kick,
            ClientVote::StartRound(_) => VoteType::StartRound,
            // The topics have the numbers of the vote types.
            ClientVote::Campaign(vote) => {
                VoteType::from_i32(vote.topic() as i32).unwrap_or(VoteType::Unknown)
            }
            ClientVote::Traitor { .. } => VoteType::Traitor,
        }
    }

    /// Writes the vote message (type byte, payload, trailing pad).
    pub fn write(&self, w: &mut BitWriter) {
        if let ClientVote::Campaign(vote) = self {
            write_wire(vote, w);
            w.write_pad_bits();
            return;
        }
        w.write_byte(self.vote_type().to_i32() as u8);
        match self {
            ClientVote::Sub {
                equality_check_val,
                hash,
            } => {
                w.write_i32(*equality_check_val);
                // The original writes the hash exactly when the value is non-positive.
                if *equality_check_val <= 0 {
                    w.write_string(hash.as_deref().unwrap_or(""));
                }
            }
            ClientVote::Mode { mode_identifier } => w.write_string(mode_identifier),
            ClientVote::EndRound(v) => w.write_bool(*v),
            ClientVote::Kick { session_id } => w.write_byte(*session_id),
            ClientVote::StartRound(v) => w.write_bool(*v),
            ClientVote::Traitor { session_id } => w.write_i32(*session_id),
            ClientVote::Campaign(_) => {}
        }
        w.write_pad_bits();
    }

    /// Reads a vote message. An unknown vote type is [`NetError::Malformed`].
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let type_byte = r.read_byte()?;
        let vote_type = VoteType::from_i32(i32::from(type_byte))
            .ok_or_else(|| NetError::Malformed(format!("unknown vote type byte {type_byte}")))?;
        let vote = match vote_type {
            VoteType::Sub => {
                let equality_check_val = r.read_i32()?;
                let hash = if equality_check_val <= 0 {
                    Some(r.read_string()?)
                } else {
                    None
                };
                ClientVote::Sub {
                    equality_check_val,
                    hash,
                }
            }
            VoteType::Mode => ClientVote::Mode {
                mode_identifier: r.read_string()?,
            },
            VoteType::EndRound => ClientVote::EndRound(r.read_bool()?),
            VoteType::Kick => ClientVote::Kick {
                session_id: r.read_byte()?,
            },
            VoteType::StartRound => ClientVote::StartRound(r.read_bool()?),
            VoteType::Traitor => ClientVote::Traitor {
                session_id: r.read_i32()?,
            },
            VoteType::PurchaseAndSwitchSub
            | VoteType::PurchaseSub
            | VoteType::SwitchSub
            | VoteType::TransferMoney => {
                // The type is a part of the vote.
                r.set_bit_position(r.bit_position() - 8);
                ClientVote::Campaign(read_wire(r)?)
            }
            VoteType::Unknown => {
                return Err(NetError::Malformed("a vote about nothing".to_owned()));
            }
        };
        r.read_pad_bits();
        Ok(vote)
    }
}

/// How the votes stand (`Voting.ServerWrite`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VoteStatus {
    /// Votes for submarines, by name; `None`: nobody votes for submarines.
    pub subs: Option<Vec<(String, u8)>>,
    /// The other team's votes in PvP.
    pub enemy_subs: Option<Vec<(String, u8)>>,
    /// Votes for game modes, by identifier.
    pub modes: Option<Vec<(String, u8)>>,
    /// Votes for ending the round: for it, and how many may vote.
    pub end_round: Option<(u8, u8)>,
    /// Players may vote to kick somebody.
    pub kick: bool,
    /// The campaign's vote that runs or has just been decided.
    pub running: Option<RunningVote>,
    /// The session ids of the clients who are ready to start the round.
    pub ready: Vec<u8>,
}

impl VoteStatus {
    /// Writes the status.
    pub fn write(&self, w: &mut BitWriter) {
        let counts = |list: &[(String, u8)], w: &mut BitWriter| {
            w.write_byte(list.len() as u8);
            for (name, votes) in list {
                w.write_byte(*votes);
                w.write_string(name);
            }
        };
        w.write_bool(self.subs.is_some());
        if let Some(subs) = &self.subs {
            w.write_bool(self.enemy_subs.is_some());
            counts(subs, w);
            if let Some(subs) = &self.enemy_subs {
                counts(subs, w);
            }
        }
        w.write_bool(self.modes.is_some());
        if let Some(modes) = &self.modes {
            counts(modes, w);
        }
        w.write_bool(self.end_round.is_some());
        if let Some((yes, may)) = self.end_round {
            w.write_byte(yes);
            w.write_byte(may);
        }
        w.write_bool(self.kick);
        let written = code_running(&mut self.running.clone(), &mut WriteCodec(w));
        debug_assert!(written.is_ok(), "writing failed: {written:?}");
        let ready = &self.ready[..self.ready.len().min(usize::from(u8::MAX))];
        w.write_byte(ready.len() as u8);
        w.write_bytes(ready);
        w.write_pad_bits();
    }

    /// Reads the status.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        fn counts(r: &mut BitReader) -> NetResult<Vec<(String, u8)>> {
            let count = r.read_byte()?;
            (0..count)
                .map(|_| {
                    let votes = r.read_byte()?;
                    Ok((r.read_string()?, votes))
                })
                .collect()
        }
        let mut status = Self::default();
        if r.read_bool()? {
            let two_teams = r.read_bool()?;
            status.subs = Some(counts(r)?);
            if two_teams {
                status.enemy_subs = Some(counts(r)?);
            }
        }
        if r.read_bool()? {
            status.modes = Some(counts(r)?);
        }
        if r.read_bool()? {
            status.end_round = Some((r.read_byte()?, r.read_byte()?));
        }
        status.kick = r.read_bool()?;
        code_running(&mut status.running, &mut ReadCodec(r))?;
        let ready = r.read_byte()?;
        status.ready = r.read_bytes(usize::from(ready))?;
        r.read_pad_bits();
        Ok(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(v: &ClientVote) {
        let mut w = BitWriter::new();
        v.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(&ClientVote::read(&mut r).unwrap(), v);
    }

    #[test]
    fn lobby_votes_round_trip() {
        round_trip(&ClientVote::Sub {
            equality_check_val: 42,
            hash: None,
        });
        round_trip(&ClientVote::Sub {
            equality_check_val: -1,
            hash: Some("abcdef".to_owned()),
        });
        round_trip(&ClientVote::Sub {
            equality_check_val: 0,
            hash: Some(String::new()),
        });
        round_trip(&ClientVote::Mode {
            mode_identifier: "sandbox".to_owned(),
        });
        round_trip(&ClientVote::EndRound(true));
        round_trip(&ClientVote::EndRound(false));
        round_trip(&ClientVote::Kick { session_id: 7 });
        round_trip(&ClientVote::StartRound(true));
        round_trip(&ClientVote::StartRound(false));
    }

    #[test]
    fn the_status_round_trips() {
        let full = VoteStatus {
            subs: Some(vec![("Dugong".to_owned(), 2)]),
            enemy_subs: Some(Vec::new()),
            modes: Some(vec![("sandbox".to_owned(), 1)]),
            end_round: Some((1, 3)),
            kick: true,
            running: Some(RunningVote {
                voters: 2,
                ..RunningVote::default()
            }),
            ready: vec![1, 4],
        };
        for status in [full, VoteStatus::default()] {
            let mut w = BitWriter::new();
            status.write(&mut w);
            let bytes = w.finish();
            let read = VoteStatus::read(&mut BitReader::new(&bytes)).unwrap();
            assert_eq!(read, status);
        }
    }

    #[test]
    fn a_status_without_votes_byte_by_byte() {
        let status = VoteStatus {
            kick: true,
            ready: vec![3],
            ..VoteStatus::default()
        };
        let mut w = BitWriter::new();
        status.write(&mut w);
        // Four flags, no running vote, one client who is ready.
        assert_eq!(w.finish(), [1 << 3, 1 << 4, 3 << 4, 0]);
    }

    #[test]
    fn campaign_votes_round_trip() {
        use crate::campaign::votes::{Ballot, SubChange, VoteTopic};
        let votes = [
            CampaignVote::Answer(VoteTopic::Money, Ballot::No),
            CampaignVote::Sub(
                VoteTopic::Switch,
                SubChange {
                    name: "Orca".to_owned(),
                    move_items: true,
                },
            ),
        ];
        for vote in votes {
            let vote = ClientVote::Campaign(vote);
            assert!(vote.vote_type().to_i32() >= VoteType::PurchaseAndSwitchSub.to_i32());
            round_trip(&vote);
        }
        round_trip(&ClientVote::Traitor { session_id: 0 });
        // Cut off behind the flag.
        let bytes = [VoteType::TransferMoney.to_i32() as u8, 0];
        assert!(matches!(
            ClientVote::read(&mut BitReader::new(&bytes)),
            Err(NetError::Malformed(_))
        ));
        assert!(ClientVote::read(&mut BitReader::new(&[0, 0])).is_err());
    }
}
