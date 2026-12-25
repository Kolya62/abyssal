// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The medical clinic on the server: one list of treatments for all, and news of the patients
//! somebody looks at.
//!
//! Rules: `docs/specs/net-campaign.md` §8.

use super::*;
use crate::bridge::crew as bridge;
use crate::campaign::clinic::{ClinicNews, ClinicReply, ClinicRequest, HealResult, Patient};
use abyssal_world::campaign::money::on_behalf_of;
use abyssal_world::services::clinic::{self, Healed, Treatment, told};

// Matches original behaviour: how long news of a patient go on, how often they come, and how many
// requests are too many.
/// Seconds somebody is told of a patient.
const WATCH_TIME: f64 = 60.0;
/// Seconds between two looks at the patients.
const LOOK_INTERVAL: f64 = 1.0;
/// Requests of a client in [`LIMIT_TIME`] seconds.
const MOST_REQUESTS: u32 = 20;
const LIMIT_TIME: f64 = 5.0;

/// Somebody who looks at a patient.
#[derive(Debug, Clone)]
struct Watcher {
    client: u8,
    patient: i32,
    until: f64,
    told: Vec<Treatment>,
}

/// The requests of a client.
#[derive(Debug, Clone, Copy)]
struct Count {
    client: u8,
    until: f64,
    requests: u32,
    /// The log has said that there are too many of them.
    noted: f64,
}

/// What the clinic remembers of the clients.
#[derive(Debug, Default)]
pub(super) struct ClinicDesk {
    watchers: Vec<Watcher>,
    counts: Vec<Count>,
    next_look: f64,
}

/// What came of a request against the flood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flood {
    Fine,
    /// Too many: ignored.
    TooMany,
    /// The same, and it is to be noted.
    Noted,
}

impl ClinicDesk {
    fn count(&mut self, client: u8, now: f64) -> Flood {
        self.counts.retain(|c| c.until >= now || c.noted >= now);
        let known = self.counts.iter().position(|c| c.client == client);
        let at = known.unwrap_or_else(|| {
            self.counts.push(Count {
                client,
                until: now + LIMIT_TIME,
                requests: 0,
                noted: f64::NEG_INFINITY,
            });
            self.counts.len() - 1
        });
        let c = &mut self.counts[at];
        if c.until < now {
            (c.until, c.requests) = (now + LIMIT_TIME, 0);
        }
        c.requests += 1;
        if c.requests <= MOST_REQUESTS {
            Flood::Fine
        } else if c.noted >= now {
            Flood::TooMany
        } else {
            c.noted = now + LIMIT_TIME;
            Flood::Noted
        }
    }
}

impl<S: Datagram> ServerSession<S> {
    /// Whether a client asks too much of the clinic.
    fn clinic_is_flooded(&mut self, k: usize) -> bool {
        let client = &self.clients[k];
        if client.owner || client.may(permission::SPAM_IMMUNITY) {
            return false;
        }
        let (id, name) = (client.id, client.log_name());
        let flood = self.desk.clinic.count(id, self.now);
        if flood == Flood::Noted {
            let text = format!("{name} is sending too many packets!");
            self.note(LogKind::DoSProtection, &text);
        }
        flood != Flood::Fine
    }

    fn clinic_says(&mut self, news: &ClinicNews, asked: usize) {
        for k in 0..self.clients.len() {
            let reply = if k == asked {
                ClinicReply::Yours
            } else {
                ClinicReply::News
            };
            self.send(k, ServerPacketHeader::Medical, |w| news.write(reply, w));
        }
    }

    /// Answers a client at the clinic.
    pub(super) fn serve_clinic(
        &mut self,
        round: &mut BuiltRound,
        k: usize,
        request: &ClinicRequest,
        content: &Arc<RoundContent>,
    ) {
        let id = self.clients[k].id;
        if *request == ClinicRequest::Unsubscribe {
            self.desk.clinic.watchers.retain(|w| w.client != id);
            return;
        }
        if self.clinic_is_flooded(k) {
            return;
        }
        let actor = self.actor(&round.sim, k);
        let mut view = round.view();
        let listed = |list: &[told::Listed]| -> Vec<Patient> {
            { list.iter() }
                .map(|(n, t)| bridge::patient(*n, t))
                .collect()
        };
        match request {
            ClinicRequest::Unsubscribe => {}
            ClinicRequest::Afflictions(wanted) => {
                let found = told::examine(&view, content, wanted.info);
                let answer = match &found {
                    Some((number, list)) => bridge::patient(*number, list),
                    None => Patient::default(),
                };
                if let Some((_, told)) = found {
                    let watchers = &mut self.desk.clinic.watchers;
                    watchers.retain(|w| w.client != id);
                    watchers.push(Watcher {
                        client: id,
                        patient: wanted.info,
                        until: self.now + WATCH_TIME,
                        told,
                    });
                }
                self.whisper(k, &ClinicNews::Afflictions(answer));
            }
            ClinicRequest::Pending => {
                let news = ClinicNews::Pending(listed(&told::list(&view)));
                self.send(k, ServerPacketHeader::Medical, |w| {
                    news.write(ClinicReply::News, w);
                });
            }
            ClinicRequest::Add(patient) => {
                let names = patient.afflictions.iter().map(|a| a.affliction.clone());
                let names: Vec<String> = names.collect();
                if let Some(entry) = told::put(&mut view, content, patient.info, &names) {
                    self.clinic_says(&ClinicNews::Added(listed(&[entry])), k);
                }
            }
            ClinicRequest::AddEverything => {
                clinic::add_everybody(&mut view, content);
                let all = listed(&told::list(&view));
                self.clinic_says(&ClinicNews::Added(all), k);
            }
            ClinicRequest::Remove(dropped) => {
                let affliction = &dropped.affliction.affliction;
                told::take_off(&mut view, dropped.patient.info, affliction);
                self.clinic_says(&ClinicNews::Removed(dropped.clone()), k);
            }
            ClinicRequest::Clear => {
                if clinic::pending(&view).is_some_and(|c| !c.pending.is_empty()) {
                    clinic::clear(&mut view);
                    self.clinic_says(&ClinicNews::Cleared, k);
                }
            }
            ClinicRequest::Heal => {
                let price = clinic::pending(&view).map_or(0, clinic::Clinic::total);
                let healed = on_behalf_of(&mut view, actor, |view| clinic::heal(view, content));
                let result = match healed {
                    Some(Healed::Done) => HealResult::Done,
                    Some(Healed::Refused) => HealResult::Refused,
                    Some(Healed::TooExpensive) => HealResult::TooExpensive,
                    None => HealResult::Unknown,
                };
                if result == HealResult::Done {
                    let name = &self.clients[k].name;
                    self.log(&format!("{name} has the crew treated for {price} marks."));
                }
                self.clinic_says(&ClinicNews::Healed(result), k);
            }
        }
    }

    /// News of patients: whoever misses them gets the next.
    fn whisper(&mut self, k: usize, news: &ClinicNews) {
        self.send_unreliable(k, ServerPacketHeader::Medical, |w| {
            news.write(ClinicReply::News, w);
        });
    }

    /// Tells how the patients are whom somebody looks at. Call after every tick.
    pub(super) fn step_clinic(&mut self, round: &mut BuiltRound, content: &RoundContent) {
        if self.now < self.desk.clinic.next_look {
            return;
        }
        self.desk.clinic.next_look = self.now + LOOK_INTERVAL;
        let mut view = round.view();
        clinic::prune(&mut view);
        let now = self.now;
        self.desk.clinic.watchers.retain(|w| w.until >= now);
        let mut news = Vec::new();
        for w in &mut self.desk.clinic.watchers {
            if let Some((number, list)) = told::examine(&view, content, w.patient)
                && list != w.told
            {
                let patient = bridge::patient(number, &list);
                news.push((w.client, ClinicNews::AfflictionsChanged(patient)));
                w.told = list;
            }
        }
        for (id, news) in news {
            if let Some(k) = self.clients.iter().position(|c| c.id == id) {
                self.whisper(k, &news);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_many_requests_are_ignored_and_noted_once() {
        let mut desk = ClinicDesk::default();
        for _ in 0..MOST_REQUESTS {
            assert_eq!(desk.count(1, 10.0), Flood::Fine);
        }
        assert_eq!(desk.count(1, 10.0), Flood::Noted);
        assert_eq!(desk.count(1, 11.0), Flood::TooMany);
        assert_eq!(desk.count(2, 11.0), Flood::Fine, "that is another client");
        assert_eq!(desk.count(1, 15.5), Flood::Fine, "the time is over");
    }
}
