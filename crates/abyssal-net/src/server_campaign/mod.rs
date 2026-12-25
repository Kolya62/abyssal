// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign of a server: its session between two rounds, its numbers and its newest save.
//!
//! Rules: ADR 0034 §3; `docs/specs/net-campaign.md` §2, §13. What clients ask for and are sent is
//! in [`crate::server_session`].

pub mod prepare;
pub mod saves;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_world::campaign::players::{self, Who};
use abyssal_world::round::{LevelPlace, RoundContent};
use abyssal_world::session::GameSession;

use crate::bridge::campaign::{CampaignParts, CampaignWatch};
use crate::bridge::crew::with_record;
use crate::bridge::people::info_state;
use crate::campaign::flags::{CampaignFlag, UpdateIds};
use crate::campaign::update::{CampaignUpdate, Numbered};
use crate::character_events::CharacterInfoState;
use crate::ids::is_newer;
use crate::round_messages::CampaignRoundStart;
use prepare::ReadyCampaign;

/// Seconds between two looks at what has changed.
const LOOK_INTERVAL: f64 = 0.1;
/// Seconds after which a save is sent again to a client that does not say it has it.
const SEND_AGAIN: f64 = 5.0;

/// What a client has of the campaign.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClientCopy {
    /// The number of the campaign it has.
    campaign: u8,
    /// The save it has loaded (0: none).
    save: u16,
    parts: UpdateIds,
    /// The save sent last, and when it was on its way last.
    sent: Option<(u16, f64)>,
}

/// The campaign.
#[derive(Debug)]
pub struct ServerCampaign {
    content: Arc<RoundContent>,
    /// Between two rounds. While one runs it is part of the round.
    session: Option<Box<GameSession>>,
    /// Where it was loaded from, and where it is saved.
    paths: [PathBuf; 2],
    first_round: bool,
    map_seed: String,
    /// The location that is selected on the map.
    selected: Option<usize>,
    number: u8,
    round: u8,
    save_number: u16,
    save: Arc<[u8]>,
    watch: CampaignWatch,
    next_look: f64,
    /// The characters of the players who are here, as each is told of their own.
    people: Vec<(Who, Option<CharacterInfoState>)>,
    /// Characters have been given out, saved or given up since [`Self::people`] was made.
    people_changed: bool,
}

impl ServerCampaign {
    /// A campaign that has been created or loaded. `subs` are the names in the server's list of
    /// submarines.
    #[must_use]
    pub fn new(ready: ReadyCampaign, subs: &[&str]) -> Self {
        let session = ready.session;
        let parts = CampaignParts::of(&session, &ready.content, subs);
        Self {
            watch: CampaignWatch::new(parts),
            content: ready.content,
            paths: [session.load_path.clone(), session.save_path.clone()],
            first_round: session.first_round,
            map_seed: session.map.seed.clone(),
            selected: session.map.selected_location,
            session: Some(session),
            number: ready.number,
            round: 0,
            // Never 0, which means "none" for a client.
            save_number: 1,
            save: ready.save,
            next_look: 0.0,
            people: Vec::new(),
            people_changed: false,
        }
    }

    /// The session, between two rounds.
    #[must_use]
    pub fn session(&self) -> Option<&GameSession> {
        self.session.as_deref()
    }

    /// The session, for changing it between two rounds. What has changed is told with the next
    /// look.
    pub fn session_mut(&mut self) -> Option<&mut GameSession> {
        self.session.as_deref_mut()
    }

    /// Hands the session over to the round that is going to be built from it.
    pub fn lend(&mut self) -> Option<Box<GameSession>> {
        self.session.take()
    }

    /// Takes the session back when the round is over.
    pub fn take_back(&mut self, session: Box<GameSession>) {
        self.paths = [session.load_path.clone(), session.save_path.clone()];
        self.session = Some(session);
        // Everything may be different now.
        self.next_look = 0.0;
        self.people_changed = true;
    }

    /// Characters of players have been given out, saved or given up.
    pub fn people_changed(&mut self) {
        self.people_changed = true;
    }

    /// Notes which characters the players who are here have, if that may have changed.
    pub fn meet(&mut self, here: &[Who], session: &mut GameSession) {
        let known = |w: &Who| self.people.iter().any(|(k, _)| k == w);
        if !self.people_changed && here.iter().all(known) {
            return;
        }
        if std::mem::take(&mut self.people_changed) {
            self.watch.ids_mut().bump(CampaignFlag::Character);
        }
        self.people = { here.iter() }
            .map(|who| {
                let info = players::known_character(&self.content, session, who);
                let record = players::record(session, who).and_then(|r| r.character.as_ref());
                let state = info.as_ref().map(info_state).zip(record);
                (who.clone(), state.map(|(s, r)| with_record(s, r)))
            })
            .collect();
    }

    /// The same between two rounds.
    pub fn meet_in_lobby(&mut self, here: &[Who]) {
        if let Some(mut session) = self.session.take() {
            self.meet(here, &mut session);
            self.session = Some(session);
        }
    }

    /// Where the campaign was loaded from last.
    #[must_use]
    pub fn load_path(&self) -> &Path {
        &self.paths[0]
    }

    /// Where the campaign is saved.
    #[must_use]
    pub fn save_path(&self) -> &Path {
        &self.paths[1]
    }

    /// The next round begins: it gets a number, and everything counts as changed. Returns what the
    /// clients are told of it, or nothing if the map has no level to go to.
    pub fn begin_round(&mut self) -> Option<CampaignRoundStart> {
        let place = LevelPlace::next(self.session.as_deref()?)?;
        self.round = self.round.wrapping_add(1);
        self.watch.ids_mut().bump_all();
        self.selected = place.selected;
        let index = |i: Option<usize>| i.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1);
        Some(CampaignRoundStart {
            campaign_id: self.number,
            round_id: self.round,
            save_id: self.save_number,
            next_location: index(place.location),
            next_connection: index(place.connection),
            selected_location: index(place.selected),
            mirror_level: place.mirror,
        })
    }

    /// `start` as somebody is told of it who comes while the round runs.
    #[must_use]
    pub fn round_now(&self, start: &CampaignRoundStart) -> CampaignRoundStart {
        let selected = self.selected.and_then(|i| i32::try_from(i).ok());
        CampaignRoundStart {
            save_id: self.save_number,
            selected_location: selected.unwrap_or(-1),
            ..start.clone()
        }
    }

    /// The numbers of the parts.
    #[must_use]
    pub fn part_numbers(&self) -> &UpdateIds {
        self.watch.ids()
    }

    /// A part is told again although it may be the same: a client may have been wrong about it.
    pub fn tell_again(&mut self, flag: CampaignFlag) {
        self.watch.ids_mut().bump(flag);
    }

    /// Something has been changed on purpose: the next look comes at once.
    pub fn look_soon(&mut self) {
        self.next_look = 0.0;
    }

    /// Everything counts as changed.
    pub fn renumber(&mut self) {
        self.watch.ids_mut().bump_all();
    }

    /// The number of the round that runs or ran last.
    #[must_use]
    pub fn round_number(&self) -> u8 {
        self.round
    }

    /// The number of the campaign on this server.
    #[must_use]
    pub fn number(&self) -> u8 {
        self.number
    }

    /// The number of the newest save.
    #[must_use]
    pub fn save_number(&self) -> u16 {
        self.save_number
    }

    /// The campaign has been saved again.
    pub fn saved(&mut self, save: Arc<[u8]>) {
        self.save = save;
        self.save_number = self.save_number.wrapping_add(1).max(1);
    }

    /// The name of the save file.
    #[must_use]
    pub fn save_name(&self) -> String {
        let name = self.save_path().file_name();
        name.map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Looks for changes between two rounds, if it is time to.
    pub fn update(&mut self, subs: &[&str], now: f64) {
        if let Some(session) = self.session.take() {
            self.look(&session, subs, now);
            self.session = Some(session);
        }
    }

    /// Looks for changes in the session of the round that runs, if it is time to.
    pub fn look(&mut self, session: &GameSession, subs: &[&str], now: f64) {
        if now < self.next_look {
            return;
        }
        self.next_look = now + LOOK_INTERVAL;
        self.first_round = session.first_round;
        self.selected = session.map.selected_location;
        self.watch
            .look(CampaignParts::of(session, &self.content, subs));
    }

    /// What a client is told in an update.
    #[must_use]
    pub fn block(&self, copy: &ClientCopy, who: &Who) -> Box<CampaignUpdate> {
        let mut update = CampaignUpdate {
            first_round: self.first_round,
            campaign_id: self.number,
            round_id: self.round,
            save_id: self.save_number,
            map_seed: self.map_seed.clone(),
            ..CampaignUpdate::default()
        };
        // What a client has of another campaign is worth nothing.
        let known = if copy.campaign == self.number {
            copy.parts
        } else {
            let mut behind = *self.watch.ids();
            behind.step_back(CampaignFlag::ALL.into_iter().collect());
            behind
        };
        self.watch.fill(&mut update, &known);
        let character = self.watch.ids().get(CampaignFlag::Character);
        if is_newer(character, known.get(CampaignFlag::Character))
            && let Some((_, own)) = self.people.iter().find(|(w, _)| w == who)
        {
            update.character = Some(Numbered {
                id: character,
                state: own.clone(),
            });
        }
        Box::new(update)
    }

    /// Whether a client has everything there is.
    #[must_use]
    pub fn is_known_to(&self, copy: &ClientCopy) -> bool {
        copy.campaign == self.number
            && copy.save == self.save_number
            && copy.parts == *self.watch.ids()
    }

    /// The save, if this client should be sent it now. `busy`: something else is on its way to it.
    pub fn save_for(&self, copy: &mut ClientCopy, busy: bool, now: f64) -> Option<Arc<[u8]>> {
        copy.wants(self.number, self.save_number, busy, now)
            .then(|| Arc::clone(&self.save))
    }
}

impl ClientCopy {
    /// The client has said what it has: the campaign's number, the save and the parts.
    pub fn heard(&mut self, campaign: u8, save: u16, parts: UpdateIds) {
        self.campaign = campaign;
        self.save = save;
        self.parts = parts;
    }

    /// Whether to send it the save `newest` of campaign `campaign` now.
    fn wants(&mut self, campaign: u8, newest: u16, busy: bool, now: f64) -> bool {
        let has = if self.campaign == campaign {
            self.save
        } else {
            0
        };
        if has != 0 && !is_newer(newest, has) {
            return false;
        }
        if busy {
            // The time counts from the end of the transfer.
            if let Some((_, at)) = &mut self.sent {
                *at = now;
            }
            return false;
        }
        let just_sent = |(save, at): (u16, f64)| save == newest && now - at < SEND_AGAIN;
        if self.sent.is_some_and(just_sent) {
            return false;
        }
        self.sent = Some((newest, now));
        true
    }

    /// The client has said that it has no save.
    pub fn heard_nothing(&mut self) {
        self.save = 0;
    }

    /// The client asks for the save again.
    pub fn forget_sent(&mut self) {
        self.sent = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_is_sent_until_the_client_says_it_has_it() {
        let mut copy = ClientCopy::default();
        assert!(copy.wants(1, 1, false, 10.0));
        // It is under way, then the client loads it.
        assert!(!copy.wants(1, 1, true, 18.0));
        assert!(!copy.wants(1, 1, false, 22.0));
        assert!(copy.wants(1, 1, false, 23.5), "it did not arrive");
        copy.heard(1, 1, UpdateIds::default());
        assert!(!copy.wants(1, 1, false, 60.0));
        // A newer one at once, without waiting for the time of the last.
        assert!(copy.wants(1, 2, false, 60.1));
        copy.heard(1, 2, UpdateIds::default());
        // The same number of another campaign is another save.
        assert!(copy.wants(2, 2, false, 70.0));
        // It asks itself.
        assert!(!copy.wants(2, 2, false, 71.0));
        copy.forget_sent();
        assert!(copy.wants(2, 2, false, 71.0));
        copy.heard(2, 2, UpdateIds::default());
        copy.heard_nothing();
        assert!(copy.wants(2, 2, false, 90.0));
    }

    #[test]
    fn numbers_go_round() {
        let mut copy = ClientCopy::default();
        copy.heard(1, u16::MAX, UpdateIds::default());
        assert!(copy.wants(1, 1, false, 1.0));
    }
}
