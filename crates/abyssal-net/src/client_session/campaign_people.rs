// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The people of a campaign in a client's session: the crew's bots, those who can be hired, the
//! clinic, and the ready check.
//!
//! What the server says goes into the round's copy of the campaign after the next tick
//! ([`ClientSession::follow_people`]); the windows read it there and leave their wishes in
//! `CampaignRound::asks`.
//!
//! Rules: `docs/specs/net-campaign.md` §7, §8.

use super::*;
use crate::bridge::crew as bridge;
use crate::campaign::clinic::{ClinicNews, ClinicReply, ClinicRequest, HealResult, Patient};
use crate::campaign::crew::{CrewRequest, CrewState, ReserveToggle};
use crate::campaign::ready_check::{ReadyAnswer, ReadyCheckNews, ReadyCheckRequest};
use crate::codec::{read_wire, write_wire};
use abyssal_world::campaign::asks::{ClinicAsk, CrewAsk};
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::services::clinic::{Healed, Treatment, told};
use abyssal_world::services::hiring;

/// What a client hears of the people of its campaign before it can take it over.
#[derive(Debug, Default)]
pub(super) struct Hearsay {
    /// The crew has to be taken over again: something was said, or a round begins.
    pub(super) crew: bool,
    clinic: Vec<(ClinicNews, bool)>,
}

/// A ready check as the player sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadyCheckView {
    /// Who asks (empty: the server).
    pub author: String,
    /// It is this player.
    pub own: bool,
    /// When it has begun, and how many seconds there are.
    pub since: f64,
    /// Its time.
    pub seconds: u8,
    /// Everybody who is asked, and what they have said.
    pub answers: Vec<(u8, ReadyAnswer)>,
    /// What this player has said.
    pub mine: ReadyAnswer,
    /// Everybody has answered, or the time is up.
    pub over: bool,
}

impl ReadyCheckView {
    fn note(&mut self, client: u8, answer: ReadyAnswer) {
        if let Some((_, a)) = self.answers.iter_mut().find(|(c, _)| *c == client) {
            *a = answer;
        }
    }

    /// How many are ready, and how many were asked.
    #[must_use]
    pub fn count(&self) -> [usize; 2] {
        let ready = self.answers.iter().filter(|(_, a)| *a == ReadyAnswer::Yes);
        [ready.count(), self.answers.len()]
    }
}

impl<S: Datagram> ClientSession<S> {
    /// The bots of the crew and those who can be hired, as the server has told.
    #[must_use]
    pub fn crew_state(&self) -> Option<&CrewState> {
        self.campaign.as_ref()?.crew.as_deref()
    }

    /// Hires, fires, renames, or changes the list of those to be hired. The server answers with
    /// [`SessionEvent::CrewChanged`].
    pub fn ask_crew(&mut self, request: &CrewRequest) {
        self.send(ClientPacketHeader::Crew, |w| write_wire(request, w));
    }

    /// Moves a bot between active service and the reserve bench; `pending`: somebody who is to be
    /// hired.
    pub fn toggle_bench(&mut self, info: u16, pending: bool) {
        let toggle = ReserveToggle { info, pending };
        self.send(ClientPacketHeader::ToggleReserveBench, |w| {
            write_wire(&toggle, w);
        });
    }

    /// Asks the clinic. It answers with [`SessionEvent::Clinic`].
    pub fn ask_clinic(&mut self, request: &ClinicRequest) {
        self.send(ClientPacketHeader::Medical, |w| request.write(w));
    }

    pub(super) fn read_crew(&mut self, r: &mut BitReader) -> NetResult<()> {
        r.read_byte()?;
        let state: CrewState = read_wire(r)?;
        if let Some(campaign) = &mut self.campaign {
            // A name or a dismissal that has not been taken over yet must not get lost.
            let old = campaign.crew.take().filter(|_| campaign.hearsay.crew);
            let mut state = state;
            if let Some(old) = old {
                state.renamed = state.renamed.or(old.renamed);
            }
            campaign.crew = Some(Box::new(state));
            campaign.hearsay.crew = true;
            self.events.push_back(SessionEvent::CrewChanged);
        }
        Ok(())
    }

    pub(super) fn read_clinic(&mut self, r: &mut BitReader) -> NetResult<()> {
        r.read_byte()?;
        let (news, reply) = ClinicNews::read(r)?;
        if let Some(campaign) = self.campaign.as_mut().filter(|c| c.in_round) {
            let mine = reply == ClinicReply::Yours;
            campaign.hearsay.clinic.push((news.clone(), mine));
        }
        self.events.push_back(SessionEvent::Clinic(Box::new(news)));
        Ok(())
    }

    /// Takes over what the server has said of the people.
    pub(super) fn follow_people(&mut self, round: &mut RoundView<'_>, content: &RoundContent) {
        let Some(campaign) = self.campaign.as_mut() else {
            return;
        };
        // Candidates of a place this client does not know yet wait for its save.
        if campaign.is_current()
            && std::mem::take(&mut campaign.hearsay.crew)
            && let Some(state) = &mut campaign.crew
        {
            hiring::told::follow(round, content, bridge::told_by(content, state));
            state.renamed = None;
        }
        for (news, mine) in std::mem::take(&mut campaign.hearsay.clinic) {
            follow_clinic(round, news, mine);
        }
    }

    pub(super) fn ask_about_crew(&mut self, ask: &CrewAsk) {
        match (bridge::crew_request(ask), ask) {
            (Some(request), _) => self.ask_crew(&request),
            (None, CrewAsk::Bench { info, pending }) => self.toggle_bench(*info, *pending),
            (None, CrewAsk::GoOnAs(info)) => self.go_on_as(*info),
            (None, _) => {}
        }
    }

    pub(super) fn ask_at_clinic(&mut self, ask: &ClinicAsk) {
        self.ask_clinic(&bridge::clinic_request(ask));
    }

    // ---- the ready check ----

    /// The ready check that runs or was the last.
    #[must_use]
    pub fn ready_check(&self) -> Option<&ReadyCheckView> {
        self.ready_check.as_ref()
    }

    /// Asks whether everybody is ready.
    pub fn start_ready_check(&mut self) {
        self.send_ready(ReadyCheckRequest::Start);
    }

    /// Says whether this player is ready.
    pub fn answer_ready_check(&mut self, yes: bool) {
        let answer = if yes {
            ReadyAnswer::Yes
        } else {
            ReadyAnswer::No
        };
        let me = self.lobby.my_session_id;
        if let Some(check) = &mut self.ready_check {
            check.mine = answer;
            check.note(me, answer);
        }
        self.send_ready(ReadyCheckRequest::Answer(answer));
    }

    fn send_ready(&mut self, request: ReadyCheckRequest) {
        self.send(ClientPacketHeader::ReadyCheck, |w| write_wire(&request, w));
    }

    pub(super) fn read_ready_check(&mut self, r: &mut BitReader, now: f64) -> NetResult<()> {
        r.read_byte()?;
        let news: ReadyCheckNews = read_wire(r)?;
        let me = self.lobby.my_session_id;
        match news {
            ReadyCheckNews::Start(_) if self.round.is_none() => {
                // This client cannot show it.
                self.send_ready(ReadyCheckRequest::Answer(ReadyAnswer::No));
            }
            ReadyCheckNews::Start(start) => {
                let own = start.author_id == Some(me);
                let seconds = start.until.0.saturating_sub(start.since.0).clamp(1, 255);
                let mut check = ReadyCheckView {
                    author: start.author,
                    own,
                    // The clocks of two computers differ more than the message was on its way.
                    since: now,
                    seconds: seconds as u8,
                    answers: { start.asked.into_iter() }
                        .map(|c| (c, ReadyAnswer::None))
                        .collect(),
                    mine: ReadyAnswer::None,
                    over: false,
                };
                if let Some(author) = start.author_id {
                    check.note(author, ReadyAnswer::Yes);
                }
                self.ready_check = Some(check);
                if own {
                    self.answer_ready_check(true);
                }
            }
            ReadyCheckNews::Answer { answer, client } => {
                if let Some(check) = &mut self.ready_check {
                    check.note(client, answer);
                }
            }
            ReadyCheckNews::End(answers) => {
                if let Some(check) = self.ready_check.as_mut().filter(|c| !c.over) {
                    for a in answers {
                        check.note(a.client, a.answer);
                    }
                    check.over = true;
                    let count = check.count();
                    self.events.push_back(SessionEvent::ReadyCheckOver(count));
                }
            }
        }
        Ok(())
    }
}

fn follow_clinic(round: &mut RoundView<'_>, news: ClinicNews, mine: bool) {
    let list = |all: Vec<Patient>| -> Vec<(i32, Vec<Treatment>)> {
        { all.into_iter() }
            .map(|p| (p.info, bridge::treatments(&p.afflictions)))
            .collect()
    };
    match news {
        ClinicNews::Afflictions(p) | ClinicNews::AfflictionsChanged(p) => {
            told::heard(round, p.info, bridge::treatments(&p.afflictions));
        }
        ClinicNews::Pending(all) => told::follow(round, list(all), true),
        ClinicNews::Added(some) => told::follow(round, list(some), false),
        ClinicNews::Removed(d) => {
            told::take_off(round, d.patient.info, &d.affliction.affliction);
        }
        ClinicNews::Cleared => told::cleared(round),
        ClinicNews::Healed(result) => {
            let result = match result {
                HealResult::Done => Healed::Done,
                HealResult::TooExpensive => Healed::TooExpensive,
                HealResult::Refused => Healed::Refused,
                HealResult::Unknown => return,
            };
            told::healed(round, result, mine);
        }
    }
}
