// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Karma and the spam filter in a [`ServerSession`].
//!
//! Rules: `docs/specs/net-karma.md`, `docs/specs/net-ingame-framing.md` "Spam filter".

use abyssal_sim::Simulation;

use super::{Phase, ServerSession};
use crate::chat::ChatMessageType;
use crate::chat_filter::Verdict;
use crate::client_session::permission;
use crate::headers::DisconnectReason;
use crate::karma::{BEST, DUBIOUS, Judge, News, Player, Record};
use crate::server_log::LogKind;
use crate::server_settings::{ServerSettings, Setting};
use crate::transport::Datagram;
use crate::who::Who;

/// The longest time that counts as one step: the server may have been busy building a round.
const LONGEST_STEP: f64 = 0.25;
/// Seconds of a tick of the simulation, which some deeds are told for.
const TICK: f32 = 1.0 / 60.0;
/// The most players that are remembered after they have left.
const MOST_FORMER: usize = 200;

/// The judge, and what it knows of those who have left.
#[derive(Debug)]
pub(super) struct Court {
    pub judge: Judge,
    former: Vec<(Who, Record)>,
    at: f64,
}

impl Court {
    pub fn new(settings: &ServerSettings) -> Self {
        Self {
            judge: Judge::new(settings),
            former: Vec::new(),
            at: 0.0,
        }
    }

    /// Somebody has come: whoever comes back has what they left with.
    pub fn joined(&mut self, client: u8, from: Who) {
        let known = self.former.iter().find(|(who, _)| *who == from);
        let record = known.map(|(_, r)| *r).unwrap_or_default();
        self.judge.joined(client, record);
    }

    /// Somebody has left. Those who are thrown out may begin anew one day.
    pub fn left(&mut self, client: u8, from: Who, thrown_out: bool) {
        let record = self.judge.left(client);
        let record = if thrown_out {
            record.forgiven()
        } else {
            record
        };
        self.former.retain(|(who, _)| *who != from);
        if self.former.len() >= MOST_FORMER {
            self.former.remove(0);
        }
        self.former.push((from, record));
    }
}

impl<S: Datagram> ServerSession<S> {
    /// The settings have changed, or a round begins or ends.
    pub(super) fn karma_rules_changed(&mut self) {
        // Whom one is supposed to shoot is no matter of manners.
        let duel = self.duel_chosen() || self.duel_runs();
        self.court.judge.set_rules(&self.settings, duel);
    }

    /// The karma of client `of` as client `to` may know it.
    pub(super) fn shown_karma(&self, of: u8, to: usize) -> f32 {
        if self.clients[to].may(permission::SERVER_LOG) {
            self.court.judge.karma(of)
        } else {
            BEST
        }
    }

    /// Judges what has been done in the round since the last call.
    pub(super) fn step_karma(&mut self, sim: Option<&mut Simulation>) {
        let (now, dt) = (self.now, self.now - self.court.at);
        self.court.at = now;
        for client in &mut self.clients {
            client.filter.pass(dt as f32);
        }
        let (Phase::Round(running), Some(sim)) = (&self.phase, sim) else {
            return;
        };
        sim.watch_deeds(self.court.judge.is_on());
        let mut players = Vec::new();
        for client in &self.clients {
            let character = running.round.character(client.id);
            let conduct = character.and_then(|c| sim.conduct_of(c));
            let player = Player {
                character: character.filter(|_| conduct.is_some()),
                job: conduct.as_ref().map(|c| c.job.clone()).unwrap_or_default(),
                steers: conduct.as_ref().is_some_and(|c| c.steers),
                clown: conduct.is_some_and(|c| c.clown),
                immune: client.may(permission::KARMA_IMMUNITY),
                owner: client.owner,
            };
            players.push((client.id, player));
        }
        let judge = &mut self.court.judge;
        for deed in sim.take_deeds() {
            judge.deed(&deed, now, TICK);
        }
        judge.tick(&players, now, dt.min(LONGEST_STEP) as f32);
        if judge.is_on() {
            for (id, player) in &players {
                let strength = self.court.judge.herpes(*id);
                let Some(character) = player.character else {
                    continue;
                };
                if sim.set_space_herpes(character, strength) {
                    let who = self.name_in_log(*id);
                    self.note(
                        LogKind::Karma,
                        &format!("{who} has contracted space herpes due to low karma."),
                    );
                    self.list_id = self.list_id.wrapping_add(1);
                }
            }
        }
        self.hear_the_judge();
    }

    /// Does what the judge has decided.
    fn hear_the_judge(&mut self) {
        for news in self.court.judge.take_news() {
            match news {
                News::Moved => self.list_id = self.list_id.wrapping_add(1),
                News::Warned(id) => {
                    self.tell_client(id, "KarmaBanWarning");
                    let who = self.name_in_log(id);
                    self.note(
                        LogKind::Karma,
                        &format!("{who} has been warned for having dangerously low karma."),
                    );
                }
                News::Steep(id) => {
                    let who = self.name_in_log(id);
                    self.note(
                        LogKind::Karma,
                        &format!("{who} has lost more than 25 karma in the past minute."),
                    );
                }
                News::Told {
                    client,
                    karma,
                    worse,
                    why,
                } => {
                    let how = if worse { "decreased" } else { "increased" };
                    let text = format!("Your karma has {how} to {karma}. Reason: {why}");
                    self.tell_client(client, &text);
                }
                News::Out { client, ban } => {
                    let Some(k) = self.clients.iter().position(|c| c.id == client) else {
                        continue;
                    };
                    let at = self.settings.int(Setting::KickBanThreshold);
                    if ban {
                        let time = f64::from(self.settings.number(Setting::AutoBanTime));
                        let why = format!("KarmaBanned~[banthreshold]={at}");
                        self.ban(k, &why, Some(time));
                    } else {
                        let why = format!("KarmaKicked~[banthreshold]={at}");
                        self.throw_out(k, DisconnectReason::Kicked, &why);
                    }
                }
            }
        }
    }

    /// Whether a message of client `k` may pass. `weight`: how much it counts.
    pub(super) fn passes_filter(&mut self, k: usize, text: &str, weight: f32) -> bool {
        let client = &mut self.clients[k];
        let exempt = client.owner || client.may(permission::SPAM_IMMUNITY);
        let verdict = client.filter.judge(text, weight, exempt);
        let (id, name) = (client.id, client.name.clone());
        if matches!(verdict, Verdict::Flood | Verdict::Out) {
            self.court.judge.spammed(id, self.now);
        }
        match verdict {
            Verdict::Pass => return true,
            Verdict::Out => self.throw_out(k, DisconnectReason::Kicked, "SpamFilterKicked"),
            Verdict::Flood | Verdict::Silence => {
                let kind = ChatMessageType::BlockedBySpamFilter;
                self.tell(k, kind, "SpamFilterBlocked");
                self.log(&format!("{name} blocked by spam filter"));
            }
        }
        false
    }

    fn tell_client(&mut self, id: u8, text: &str) {
        if let Some(k) = self.clients.iter().position(|c| c.id == id) {
            self.tell(k, ChatMessageType::Server, text);
        }
    }

    /// A client's name as the log shows it: those of low karma stand out.
    pub(super) fn name_in_log(&self, id: u8) -> String {
        let client = self.clients.iter().find(|c| c.id == id);
        let color = if self.court.judge.karma(id) < DUBIOUS {
            "color:#ff9900;"
        } else {
            ""
        };
        client
            .map(|c| format!("‖{color}metadata:{}‖{}‖end‖", c.id, c.name))
            .unwrap_or_default()
    }
}
