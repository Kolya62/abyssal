// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The ready check on the server: one at a time, for half a minute.
//!
//! Rules: `docs/specs/net-campaign.md` §9.

use super::*;
use crate::campaign::ready_check::{
    FinalAnswer, ReadyAnswer, ReadyCheckNews, ReadyCheckRequest, ReadyCheckStart, UnixTime,
};
use crate::codec::write_wire;
use abyssal_world::session::unix_now;

// Matches original behaviour.
/// Seconds everybody has for an answer.
const TIME: u8 = 30;

/// The ready check that runs.
#[derive(Debug)]
pub(super) struct ReadyCheck {
    until: f64,
    answers: Vec<(u8, ReadyAnswer)>,
}

impl ReadyCheck {
    fn answered(&self) -> bool {
        self.answers.iter().all(|(_, a)| *a != ReadyAnswer::None)
    }
}

impl<S: Datagram> ServerSession<S> {
    /// Whether a client is in the round with a character, or could be.
    fn plays(&self, k: usize) -> bool {
        let client = &self.clients[k];
        let has = match &self.phase {
            Phase::Round(running) => running.round.character(client.id).is_some(),
            _ => false,
        };
        !client.in_game || has
    }

    fn tell_ready_check(&mut self, news: &ReadyCheckNews) {
        for k in 0..self.clients.len() {
            if self.clients[k].in_game && self.plays(k) {
                self.send(k, ServerPacketHeader::ReadyCheck, |w| write_wire(news, w));
            }
        }
    }

    /// A client's part in a ready check.
    pub(super) fn serve_ready_check(&mut self, k: usize, request: ReadyCheckRequest) {
        let id = self.clients[k].id;
        match (request, &mut self.ready_check) {
            (ReadyCheckRequest::Start, None) if matches!(self.phase, Phase::Round(_)) => {
                let asked: Vec<u8> = { 0..self.clients.len() }
                    .filter(|&k| self.plays(k))
                    .map(|k| self.clients[k].id)
                    .collect();
                let author = self.clients[k].name.clone();
                self.log(&format!("{author} asks whether everybody is ready."));
                self.ready_check = Some(ReadyCheck {
                    until: self.now + f64::from(TIME),
                    answers: asked.iter().map(|a| (*a, ReadyAnswer::None)).collect(),
                });
                let since = unix_now();
                self.tell_ready_check(&ReadyCheckNews::Start(ReadyCheckStart {
                    since: UnixTime(since),
                    until: UnixTime(since + i64::from(TIME)),
                    author,
                    author_id: Some(id),
                    asked,
                }));
            }
            (ReadyCheckRequest::Answer(answer), Some(check)) => {
                let Some(theirs) = check.answers.iter_mut().find(|(c, _)| *c == id) else {
                    return;
                };
                theirs.1 = answer;
                // The last answer comes with the end.
                if !check.answered() {
                    self.tell_ready_check(&ReadyCheckNews::Answer { answer, client: id });
                }
            }
            _ => {}
        }
    }

    /// Ends the ready check when it is time.
    pub(super) fn step_ready_check(&mut self) {
        let round = matches!(self.phase, Phase::Round(_));
        let over = |c: &ReadyCheck| c.answered() || self.now >= c.until || !round;
        if self.ready_check.as_ref().is_some_and(over)
            && let Some(check) = self.ready_check.take()
        {
            let answers = { check.answers.into_iter() }
                .map(|(client, answer)| FinalAnswer { client, answer })
                .collect();
            self.tell_ready_check(&ReadyCheckNews::End(answers));
        }
    }
}
