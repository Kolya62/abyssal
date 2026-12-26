// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The rounds of a campaign in a server's session: how one begins, who plays what in it, and how it
//! leads to the next.
//!
//! Rules: `docs/specs/net-campaign.md` §13.3, §13.5, §14; ADR 0034 §3, §6, §7.
//!
//! The campaign's session is lent to the round. After a transition it comes back and is saved, and
//! the next round begins. A round that ends otherwise is thrown away with its session: the campaign
//! goes on from the last save, which is read again at once.

use super::*;
use crate::round_build::{Lent, ServerRoundJob};
use crate::round_messages::MULTIPLAYER_CAMPAIGN;
use crate::server_campaign::prepare::CampaignOrder;
use abyssal_formats::save::session::UNAUTHENTICATED;
use abyssal_world::campaign::players::{self, Who};
use abyssal_world::campaign::{SessionSignal, TransitionKind, leave, round_end};
use abyssal_world::campaign::{death, feats};
use abyssal_world::flow::RoundBuilder;
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, settle_crew};
use abyssal_world::session::multiplayer::{MultiplayerSave, PackedSave};
use abyssal_world::session::unix_now;

/// Seconds from the end of a round to the start of the next.
const NEXT_ROUND_AFTER: f64 = 2.5;
/// Seconds until a round of the campaign ends whose crew is down: usually, on a server that starts
/// again by itself, and if somebody might still be saved or nobody can come back.
const CREW_DOWN_DELAYS: [f64; 3] = [2.0, 5.0, 120.0];

/// The numbers of character infos come from the campaign, for its bots and candidates, and from the
/// round, for new players. On the wire everybody is told apart by them, so one goes on where the other
/// has stopped. `lend`: the round is going to number somebody; else it has.
pub(super) fn share_numbers(built: &mut BuiltRound, lend: bool) {
    let Some(session) = &mut built.session else {
        return;
    };
    if lend {
        built.sim.set_info_ids(session.info_ids);
    } else {
        session.info_ids = built.sim.info_ids();
    }
}

/// How a round of the campaign is to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Leave {
    /// It leads on by itself.
    To(TransitionKind),
    /// A player wants to go wherever the way leads.
    OnCommand,
    /// It is saved in the outpost, and everybody returns to the lobby.
    Save,
    /// Nothing is saved.
    Abandon,
}

impl<S: Datagram> ServerSession<S> {
    /// Whether the round that is asked for, built or played is one of the campaign.
    pub(super) fn campaign_round(&self) -> bool {
        let start = match &self.phase {
            Phase::Lobby => return false,
            Phase::Asking { start, .. } | Phase::Building(start) => start,
            Phase::Round(running) => &running.start,
        };
        matches!(start.source, RoundSource::Campaign(_))
    }

    /// A player as the campaign's records know them.
    pub(super) fn who(&self, k: usize) -> Who {
        let client = &self.clients[k];
        Who {
            name: client.name.clone(),
            // Whoever has proven nothing is known by the name (net-lobby.md).
            account: { client.who.accounts.first() }.map_or_else(
                || format!("{UNAUTHENTICATED}{}", client.name),
                |account| account.as_str().to_owned(),
            ),
            address: client.who.endpoint.address_text(),
        }
    }

    // ---- the beginning ----

    /// Asks everybody whether they have the campaign as it is now.
    pub(super) fn ask_for_campaign(&mut self) {
        if self.desk.saving.is_some() {
            // Nobody can have the newest save yet.
            self.desk.next_start = Some(self.now);
            return;
        }
        let Some(campaign) = &self.desk.current else {
            let text = "TryStartGameError.CannotStartMultiplayerCampaign";
            self.tell_all(ChatMessageType::Error, text, None);
            return;
        };
        let session = campaign.session();
        let sub = session.map_or_else(String::new, |s| s.archive.session.submarine.clone());
        let query = QueryStartGame {
            sub: SubRef {
                name: sub,
                hash: String::new(),
            },
            shuttle: self.shuttle.clone(),
            campaign_id: campaign.number(),
            campaign_save_id: campaign.save_number(),
            campaign_update_ids: campaign.part_numbers().0,
            ..QueryStartGame::default()
        };
        let mut start = Box::new(self.round_start(MULTIPLAYER_CAMPAIGN, None));
        // Filled in when the round begins: until then the map may change.
        start.source = RoundSource::Campaign(Default::default());
        let query = QueryStartGame {
            using_shuttle: start.settings.using_shuttle,
            ..query
        };
        self.desk.next_start = None;
        self.ask(&query, start);
    }

    /// A round of the campaign begins: it gets its number and its level. Returns whether it can.
    pub(super) fn begin_campaign_round(&mut self, start: &mut StartGame) -> bool {
        if !matches!(start.source, RoundSource::Campaign(_)) {
            return true;
        }
        let campaign = self.desk.current.as_mut();
        let Some(round) = campaign.and_then(|c| c.begin_round()) else {
            self.log("The map of the campaign has no level to go to.");
            return false;
        };
        start.source = RoundSource::Campaign(round);
        self.desk.fresh = false;
        true
    }

    /// The work of building the round of [`HostEvent::BuildRound`]. A campaign goes with it.
    pub fn round_job(
        &mut self,
        content: &Arc<RoundContent>,
        start: Box<StartGame>,
    ) -> ServerRoundJob {
        let lent = matches!(start.source, RoundSource::Campaign(_))
            .then(|| self.desk.current.as_mut()?.lend())
            .flatten();
        ServerRoundJob {
            content: Arc::clone(content),
            subs: self.subs.clone(),
            players: self.player_count(),
            respawn: self.respawn_rules(),
            times: self.settings.event_times(),
            seed: self.rng.u32(..),
            lent: lent.map(|session| Lent {
                session,
                shuttle: self.shuttle.clone(),
            }),
            start,
        }
    }

    /// The start message for somebody who comes while the round runs.
    pub(super) fn start_now(&self, start: &StartGame) -> StartGame {
        let mut start = start.clone();
        if let (RoundSource::Campaign(round), Some(campaign)) =
            (&mut start.source, &self.desk.current)
        {
            *round = campaign.round_now(round);
        }
        start
    }

    // ---- who plays what ----

    /// Gives those their character who have one in the campaign.
    pub(super) fn recall(&self, built: &mut BuiltRound, players: &mut [(u8, Player)]) {
        let (Some(session), Some(content)) = (&mut built.session, &self.content) else {
            return;
        };
        for (id, player) in players {
            if let Some(k) = self.clients.iter().position(|c| c.id == *id) {
                let kept = players::character_of(content, session, &self.who(k));
                player.kept = kept.map(Box::new);
            }
        }
    }

    /// Whether the character of this client is dead for good, so that they only watch.
    pub(super) fn is_gone(
        &self,
        session: Option<&abyssal_world::session::GameSession>,
        k: usize,
    ) -> bool {
        session.is_some_and(|s| players::is_gone(s, &self.who(k)))
    }

    /// Those who have just appeared get what the campaign knows of them, or a place in it.
    pub(super) fn seat(&mut self, round: &ServerRound, built: &mut BuiltRound, new: &NewCrew) {
        let content = round.content();
        for (id, arrival) in &new.players {
            if let Some(k) = self.clients.iter().position(|c| c.id == *id) {
                players::arrive(content, built, &self.who(k), arrival, round.saved_ids());
            }
        }
        if let Some(campaign) = &mut self.desk.current {
            campaign.people_changed();
        }
    }

    /// The crew of a round of the campaign that has just been built.
    pub(super) fn settle(&mut self, round: &ServerRound, built: &mut BuiltRound, new: &NewCrew) {
        self.seat(round, built, new);
        let content = Arc::clone(round.content());
        let campaign = built.session.as_ref().and_then(|s| s.campaign());
        if campaign.is_some_and(|c| !c.crew.has_bots) {
            players::enlist(&content, built, &new.bots);
            // The campaign has a crew now, which must not be made up again after a restart.
            if let Some(session) = &mut built.session {
                let save = session.save_later(&content, unix_now());
                self.save(save);
            }
        }
        let members: Vec<_> = { new.players.iter().map(|(_, a)| a.id) }
            .chain(built.info.crew.iter().copied())
            .collect();
        settle_crew(&content, built, &members);
    }

    /// How many bots join a campaign that has never had any.
    pub(super) fn new_bots(&self, built: &BuiltRound, wanted: usize) -> usize {
        let campaign = built.session.as_ref().and_then(|s| s.campaign());
        match campaign {
            Some(c) if c.crew.has_bots => 0,
            _ => wanted,
        }
    }

    /// A client gives up their character, so that the next one may be another.
    pub(super) fn wants_new_character(&mut self, k: usize) {
        let who = self.who(k);
        if self.desk.current.is_some() && !self.desk.discards.contains(&who) {
            self.desk.discards.push(who);
        }
    }

    /// Takes away the characters nobody wants any more; the campaign may be part of a round.
    pub(super) fn give_up_characters(&mut self, round: Option<&mut BuiltRound>) {
        if self.desk.discards.is_empty() {
            return;
        }
        let Some(campaign) = &mut self.desk.current else {
            self.desk.discards.clear();
            return;
        };
        let (session, seats) = match round {
            Some(round) => (round.session.as_mut(), &round.campaign.seats[..]),
            None => (campaign.session_mut(), &[][..]),
        };
        // Without a session the round has it, and is asked itself.
        let Some(session) = session else {
            return;
        };
        let mut discards = std::mem::take(&mut self.desk.discards);
        // The one they play now stays theirs until the round is over; the dead can be given up, but
        // not if they are dead for good.
        let lives = |who: &Who| { seats.iter() }.any(|s| s.who == *who && s.fallen.is_none());
        discards.retain(|who| !lives(who) && !players::is_gone(session, who));
        let mut names = Vec::new();
        for who in discards {
            if players::discard(session, &who) {
                names.push(who.name);
            }
        }
        if !names.is_empty() {
            campaign.people_changed();
            self.log(&format!("{} want another character.", names.join(", ")));
        }
    }

    // ---- saving ----

    fn save(&mut self, save: MultiplayerSave) {
        let number = self.desk.current.as_ref().map_or(0, |c| c.number());
        self.write(number, save);
    }

    fn write(&mut self, number: u8, save: MultiplayerSave) {
        if self.desk.saving.is_some() {
            // Of two that wait only the newer one matters.
            self.desk.next_save = Some((number, save));
        } else {
            self.desk.saving = Some(number);
            self.events
                .push_back(HostEvent::SaveCampaign(SaveJob(Box::new(save))));
        }
    }

    /// The owner has carried out the [`HostEvent::SaveCampaign`].
    pub fn campaign_saved(&mut self, saved: Result<PackedSave, String>) {
        let number = self.desk.saving.take();
        match saved {
            Ok(saved) => {
                if let Some(why) = &saved.trouble {
                    let text = format!("The campaign could not be written: {why}");
                    self.log(&text);
                    self.tell_all(ChatMessageType::Error, &text, None);
                }
                // Meanwhile there may be another one.
                let current = self.desk.current.as_mut();
                if let Some(campaign) = current.filter(|c| Some(c.number()) == number) {
                    campaign.saved(saved.bytes);
                }
            }
            Err(why) => self.log(&format!("The campaign could not be saved: {why}")),
        }
        if let Some((number, save)) = self.desk.next_save.take() {
            self.write(number, save);
        } else {
            self.write_epitaphs();
        }
    }

    // ---- the round goes on ----

    /// What the campaign does after a tick. The round may be over afterwards.
    pub(super) fn after_campaign_tick(&mut self, round: &mut BuiltRound, signal: SessionSignal) {
        if let Phase::Round(running) = &self.phase {
            let content = Arc::clone(running.round.content());
            self.step_deaths(round, &content);
        }
        self.give_up_characters(Some(round));
        round.campaign.loot_is_private =
            self.settings.is(Setting::LootedMoneyDestination, "Wallet");
        let here: Vec<Who> = (0..self.clients.len()).map(|k| self.who(k)).collect();
        if let (Some(campaign), Some(session)) = (&mut self.desk.current, &mut round.session) {
            campaign.meet(&here, session);
        }
        if let (Some(campaign), Some(session)) = (&mut self.desk.current, &round.session) {
            campaign.look(session, &campaign::sub_names(&self.subs), self.now);
        }
        if !self.desk.wishes.is_empty()
            && let Phase::Round(running) = &self.phase
        {
            let content = Arc::clone(running.round.content());
            self.serve_wishes(round, &content);
        }
        self.step_votes(round);
        self.tell_money(round);
        if let Phase::Round(running) = &self.phase {
            let content = Arc::clone(running.round.content());
            self.step_crew(round, &content);
            self.step_clinic(round, &content);
        }
        let by_itself = match signal {
            SessionSignal::None => None,
            SessionSignal::Transition(kind) => Some(Leave::To(kind)),
            SessionSignal::GameOver => Some(Leave::Abandon),
        };
        let leave = self.desk.leave.take().or(by_itself);
        if let Some(leave) = leave {
            self.leave(round, leave);
        }
    }

    /// How long the round goes on although the crew is down, or `None` if it is not.
    pub(super) fn crew_down_delay(
        &self,
        down: bool,
        saveable: bool,
        last_chance: bool,
    ) -> Option<f64> {
        let [usual, restart, long] = CREW_DOWN_DELAYS;
        let permadeath = self.permadeath();
        down.then(|| {
            if permadeath {
                long
            } else if self.settings.on(Setting::AutoRestart) {
                if saveable { long } else { restart }
            } else if saveable || last_chance {
                long
            } else {
                usual
            }
        })
    }

    fn leave(&mut self, round: &mut BuiltRound, leave: Leave) {
        let content = match &self.phase {
            Phase::Round(running) => Arc::clone(running.round.content()),
            _ => return,
        };
        let kind = match leave {
            Leave::To(kind) => Some(kind),
            Leave::OnCommand => leave::depart_on_command(&mut round.view(), &content),
            Leave::Save if round.info.friendly_outpost => {
                self.save_and_quit(round, &content);
                return;
            }
            Leave::Save | Leave::Abandon => {
                self.abandon(round, &content, false);
                return;
            }
        };
        let Some(kind) = kind else {
            self.log("The crew cannot leave: there is no way on from here.");
            return;
        };
        if self.anybody_left(round) {
            self.travel(round, &content, kind);
        } else {
            self.abandon(round, &content, true);
        }
    }

    /// Whether somebody is in the round with a living character.
    fn anybody_left(&self, round: &BuiltRound) -> bool {
        let Phase::Round(running) = &self.phase else {
            return false;
        };
        let alive = |c: &Client| {
            let character = running.round.character(c.id);
            character.is_some_and(|c| round.sim.character_alive(c))
        };
        self.clients.iter().any(|c| c.in_game && alive(c))
    }

    /// Notes who is still here, and what the dead lose.
    fn before_saving(&self, round: &mut BuiltRound) {
        let here: Vec<Who> = (0..self.clients.len()).map(|k| self.who(k)).collect();
        for seat in &mut round.campaign.seats {
            seat.present = here.contains(&seat.who);
        }
        round.campaign.losses = self.losses();
    }

    /// The crew goes to another level: the campaign is saved, and the next round follows.
    fn travel(&mut self, round: &mut BuiltRound, content: &RoundContent, kind: TransitionKind) {
        self.log(&format!("The crew travels on ({}).", kind.name()));
        if let Some(campaign) = &mut self.desk.current {
            campaign.renumber();
        }
        self.before_saving(round);
        death::keep_experience(round);
        let end = round_end::end_round(content, round, kind, false);
        self.step_honours(&mut round.sim);
        let saved = end.save.is_some() || end.ending;
        self.bring_home(round, content);
        // After the end of the campaign everybody meets in the lobby.
        self.desk.next_start = (saved && !end.ending).then_some(self.now + NEXT_ROUND_AFTER);
        self.end_campaign_round(kind, saved);
    }

    /// Everybody returns to the lobby from an outpost, where the campaign is saved.
    fn save_and_quit(&mut self, round: &mut BuiltRound, content: &Arc<RoundContent>) {
        self.before_saving(round);
        if !self.traitors.active.is_empty() {
            // Their task is judged by them.
            round.sim.run_round_end_actions();
        }
        let builder = RoundBuilderImpl::new(Arc::clone(content));
        let saved = match builder.capture_save(round) {
            Ok(save) => save.is_some(),
            Err(e) => {
                self.log(&format!("The campaign could not be saved: {e}"));
                false
            }
        };
        feats::end(&mut round.view());
        self.step_honours(&mut round.sim);
        self.bring_home(round, content);
        self.end_campaign_round(TransitionKind::None, saved);
    }

    /// The session comes back from the round that is over, and is saved.
    fn bring_home(&mut self, round: &mut BuiltRound, content: &RoundContent) {
        if let Phase::Round(running) = &mut self.phase {
            running.round.missions.ended(&round.campaign.missions);
        }
        self.end_traitors(round);
        self.tell_events();
        let Some(mut session) = round.session.take().map(Box::new) else {
            return;
        };
        let save = session.save_later(content, unix_now());
        if let Some(campaign) = &mut self.desk.current {
            campaign.take_back(session);
        }
        // It is what the save says.
        self.desk.fresh = true;
        self.save(save);
    }

    /// The round is over and nothing of it counts: the campaign is read from its last save again.
    /// `go_on`: the next round starts as soon as that is done.
    fn abandon(&mut self, round: &mut BuiltRound, content: &RoundContent, go_on: bool) {
        if let Phase::Round(running) = &mut self.phase {
            running.round.missions.end(&mut round.view(), content);
        }
        feats::end(&mut round.view());
        self.step_honours(&mut round.sim);
        self.end_traitors(round);
        round.session = None;
        self.end_campaign_round(TransitionKind::None, false);
        self.reload(go_on);
    }

    /// Reads the last save again.
    pub(super) fn reload(&mut self, go_on: bool) {
        let Some(campaign) = &self.desk.current else {
            return;
        };
        let order = CampaignOrder::Load {
            load: campaign.load_path().to_owned(),
            save: campaign.save_path().to_owned(),
        };
        self.prepare_campaign(None, order, go_on);
    }

    fn end_campaign_round(&mut self, kind: TransitionKind, saved: bool) {
        self.ending = false;
        self.forget_votes();
        self.forget_money();
        self.desk.crew = Default::default();
        self.desk.clinic = Default::default();
        self.desk.wishes.clear();
        self.desk.leave = None;
        let Phase::Round(running) = std::mem::replace(&mut self.phase, Phase::Lobby) else {
            return;
        };
        let end = EndGame {
            transition: kind.number(),
            saved,
            duration: running.round.duration() as f32,
            missions: running.round.missions.results().to_vec(),
            ..EndGame::default()
        };
        self.end_message(end);
        self.lobby_changed();
        self.log("Round ended.");
        self.events.push_back(HostEvent::RoundEnded);
    }
}

/// A save for the owner to write ([`MultiplayerSave::write`]) on another thread.
#[derive(Debug, Clone)]
pub struct SaveJob(pub Box<MultiplayerSave>);

impl PartialEq for SaveJob {
    /// Two saves are never the same: this is only for events in tests.
    fn eq(&self, _: &Self) -> bool {
        false
    }
}
