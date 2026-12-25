// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Votes of the crew about submarines and the bank's money.
//!
//! Rules: `docs/specs/net-campaign.md` §12.

use super::*;
use crate::campaign::votes::{
    Ballot, CampaignVote, RunningVote, SubChange, VoteStage, VoteSubject, VoteTopic,
};
use abyssal_world::campaign::money::{Actor, on_behalf_of, transfer};
use abyssal_world::services::shipyard;
use campaign_requests::Wish;

/// Seconds after a failed vote during which the same client cannot start one on the same topic.
const PAUSE: f64 = 60.0;

/// Something to vote about.
#[derive(Debug, Clone)]
struct Motion {
    starter: u8,
    topic: VoteTopic,
    about: VoteSubject,
}

/// The vote that runs.
#[derive(Debug)]
struct OpenVote {
    motion: Motion,
    since: f64,
    ballots: Vec<(u8, Ballot)>,
    /// How it has ended, for the last message about it.
    over: Option<bool>,
}

/// The votes of a round.
#[derive(Debug, Default)]
pub(super) struct VoteBox {
    open: Option<OpenVote>,
    waiting: VecDeque<Motion>,
    /// Who has failed with what, and when.
    failed: Vec<(u8, VoteTopic, f64)>,
}

/// How a vote stands; `None`: it goes on.
fn decided(yes: usize, no: usize, voters: usize, ratio: f32, time_is_up: bool) -> Option<bool> {
    if voters == 0 {
        // Nobody else is in the round.
        return Some(true);
    }
    let share = |n: usize, of: usize| n as f32 / of as f32;
    if share(no, voters) > 1.0 - ratio {
        Some(false)
    } else if share(yes, voters) >= ratio {
        Some(true)
    } else if time_is_up {
        // Whoever has not answered does not count.
        Some(yes + no > 0 && share(yes, yes + no) >= ratio)
    } else {
        None
    }
}

impl OpenVote {
    fn count(&self, voters: &[u8], ballot: Ballot) -> Vec<u8> {
        { self.ballots.iter() }
            .filter(|(id, b)| *b == ballot && voters.contains(id))
            .map(|(id, _)| *id)
            .collect()
    }
}

impl<S: Datagram> ServerSession<S> {
    /// Those who may answer a vote: everybody in the round but the one who started it.
    fn voters(&self, starter: u8) -> Vec<u8> {
        { self.clients.iter() }
            .filter(|c| c.in_game && c.id != starter)
            .map(|c| c.id)
            .collect()
    }

    /// A client answers a vote or wants to start one.
    pub(super) fn take_campaign_vote(&mut self, k: usize, vote: CampaignVote) {
        let client = &self.clients[k];
        if !client.in_game || !self.campaign_round() {
            return;
        }
        let id = client.id;
        match vote {
            CampaignVote::Answer(topic, ballot) => {
                if let Some(open) = &mut self.desk.votes.open
                    && open.motion.topic == topic
                    && open.motion.starter != id
                {
                    open.ballots.retain(|(b, _)| *b != id);
                    open.ballots.push((id, ballot));
                }
            }
            CampaignVote::Sub(topic, sub) => self.wish(k, Wish::Motion(topic, sub)),
            // Players ask for money with a transfer (§6.2).
            CampaignVote::Money { .. } => {}
        }
    }

    /// A client wants a vote about a submarine.
    pub(super) fn propose(
        &mut self,
        round: &mut BuiltRound,
        k: usize,
        topic: VoteTopic,
        sub: SubChange,
    ) {
        let actor = self.actor(&round.sim, k);
        let content = match &self.phase {
            Phase::Round(running) => Arc::clone(running.round.content()),
            _ => return,
        };
        let listed = self.subs.offered().find(|s| s.info.name == sub.name);
        let possible = on_behalf_of(&mut round.view(), actor, |view| {
            let owned = shipyard::is_owned(view, &sub.name);
            let affordable = listed.is_some_and(|s| {
                let price = shipyard::price(view, &content, &s.info);
                s.info.campaign_compatible() && abyssal_world::services::balance(view) >= price
            });
            match topic {
                VoteTopic::Switch => owned,
                _ => owned || affordable,
            }
        });
        if possible {
            self.open_vote(k, topic, VoteSubject::Sub(sub));
        }
    }

    /// Starts a vote, or lets it wait for the one that runs.
    pub(super) fn open_vote(&mut self, k: usize, topic: VoteTopic, about: VoteSubject) {
        let now = self.now;
        let starter = self.clients[k].id;
        let votes = &mut self.desk.votes;
        votes.failed.retain(|(.., at)| now - at < PAUSE);
        let failed = { votes.failed.iter() }.find(|(id, t, _)| *id == starter && *t == topic);
        if let Some((.., at)) = failed {
            let left = (PAUSE - (now - at)) as i32;
            let text = format!("voterejectedpleasewait~[time]={left}");
            self.tell(k, ChatMessageType::ServerMessageBox, &text);
            return;
        }
        let motion = Motion {
            starter,
            topic,
            about,
        };
        if votes.open.is_some() {
            votes.waiting.push_back(motion);
            return;
        }
        votes.open = Some(OpenVote {
            motion,
            since: now,
            ballots: Vec::new(),
            over: None,
        });
        self.log(&format!(
            "{} starts a vote ({topic:?}).",
            self.clients[k].name
        ));
        self.send_votes();
    }

    /// Ends the vote if it is decided. Call after every tick.
    pub(super) fn step_votes(&mut self, round: &mut BuiltRound) {
        let Some(open) = &self.desk.votes.open else {
            return;
        };
        let voters = self.voters(open.motion.starter);
        let count = |ballot| open.count(&voters, ballot).len();
        let seconds = f64::from(self.settings.number(Setting::VoteTimeout));
        let result = decided(
            count(Ballot::Yes),
            count(Ballot::No),
            voters.len(),
            self.settings.number(Setting::VoteRequiredRatio),
            self.now - open.since >= seconds,
        );
        let Some(accepted) = result else {
            return;
        };
        let motion = open.motion.clone();
        let done = accepted && self.carry_out(round, &motion);
        let votes = &mut self.desk.votes;
        if !accepted {
            votes.failed.push((motion.starter, motion.topic, self.now));
        }
        if let Some(open) = &mut votes.open {
            open.over = Some(done);
        }
        self.log(&format!(
            "The vote ({:?}) has {}.",
            motion.topic,
            if done { "passed" } else { "failed" }
        ));
        self.send_votes();
        let votes = &mut self.desk.votes;
        votes.open = votes.waiting.pop_front().map(|motion| OpenVote {
            motion,
            since: self.now,
            ballots: Vec::new(),
            over: None,
        });
        self.send_votes();
    }

    /// Does what has been decided. False if it cannot be paid.
    fn carry_out(&self, round: &mut BuiltRound, motion: &Motion) -> bool {
        let Phase::Round(running) = &self.phase else {
            return false;
        };
        let content = running.round.content();
        let k = self.clients.iter().position(|c| c.id == motion.starter);
        let actor = k.map(|k| self.actor(&round.sim, k));
        match &motion.about {
            VoteSubject::Money { to, amount, .. } => {
                let to = running.round.character(*to);
                to.is_some() && transfer(&mut round.view(), None, to, *amount)
            }
            VoteSubject::Sub(sub) => {
                let listed = self.subs.offered().find(|s| s.info.name == sub.name);
                // Whoever has left cannot pay.
                on_behalf_of(&mut round.view(), actor.unwrap_or_default(), |view| {
                    let owned = shipyard::is_owned(view, &sub.name);
                    let bought = motion.topic == VoteTopic::Switch
                        || owned
                        || (actor.is_some_and(|a: Actor| a.character.is_some())
                            && listed.is_some_and(|s| shipyard::buy(view, content, &s.info)));
                    bought
                        && (motion.topic == VoteTopic::Buy
                            || shipyard::switch(view, content, &sub.name, sub.move_items))
                })
            }
        }
    }

    /// The vote that runs, as everybody is told.
    pub(super) fn running_vote(&self) -> Option<RunningVote> {
        let open = self.desk.votes.open.as_ref()?;
        let voters = self.voters(open.motion.starter);
        let sub = match &open.motion.about {
            VoteSubject::Sub(sub) => Some(sub.clone()),
            VoteSubject::Money { .. } => None,
        };
        let seconds = self.settings.number(Setting::VoteTimeout);
        Some(RunningVote {
            topic: open.motion.topic,
            yes: open.count(&voters, Ballot::Yes),
            no: open.count(&voters, Ballot::No),
            voters: u8::try_from(voters.len()).unwrap_or(u8::MAX),
            stage: match open.over {
                Some(passed) => VoteStage::Over { passed, sub },
                None => VoteStage::Started {
                    starter: open.motion.starter,
                    seconds: seconds.clamp(0.0, 255.0) as u8,
                    about: open.motion.about.clone(),
                },
            },
        })
    }

    /// The round is over: nobody votes any more.
    pub(super) fn forget_votes(&mut self) {
        let had = self.desk.votes.open.is_some();
        self.desk.votes = VoteBox::default();
        if had {
            self.send_votes();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vote_is_decided_as_soon_as_nothing_can_change_it() {
        assert_eq!(decided(0, 0, 0, 0.6, false), Some(true), "alone");
        assert_eq!(decided(1, 0, 3, 0.6, false), None);
        assert_eq!(decided(2, 0, 3, 0.6, false), Some(true));
        assert_eq!(decided(0, 1, 3, 0.6, false), None);
        assert_eq!(decided(0, 2, 3, 0.6, false), Some(false));
        // When the time is up only those count who have answered.
        assert_eq!(decided(1, 0, 3, 0.6, true), Some(true));
        assert_eq!(decided(1, 1, 5, 0.6, true), Some(false));
        assert_eq!(decided(0, 0, 3, 0.6, true), Some(false));
    }
}
