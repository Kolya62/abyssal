// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign in a client's session: the copy it keeps, what it takes over from the server's
//! updates, and setting a campaign up.
//!
//! Rules: `docs/specs/net-campaign.md` §2, §3.2, §11, §13.3 (what a client waits for before it
//! builds a round), §13.4; ADR 0034 §2.
//!
//! The session keeps a copy of the campaign for the lobby. A round is built from a clone of it, and
//! while it runs the news goes there; afterwards the copy hears everything again.

use super::campaign_people::Hearsay;
use super::campaign_trade::Dealings;
use super::*;
use crate::bridge::campaign as bridge;
use crate::campaign::crew::CrewState;
use crate::campaign::flags::{CampaignFlag, UpdateIds};
use crate::campaign::setup::{BackupList, BackupRequest, CampaignSetup, SaveList};
use crate::campaign::update::{CampaignUpdate, Numbered};
use crate::character_events::CharacterInfoState;
use crate::replication::ClientCampaignSync;
use crate::round_build::Lent;
use crate::round_messages::{CampaignRoundStart, MULTIPLAYER_CAMPAIGN};
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::session::GameSession;
use abyssal_world::store::Tab;
use std::sync::Arc;

/// Seconds of a round after which somebody without a permission may stand in for those who cannot
/// use theirs.
const STAND_IN_AFTER: f32 = 60.0;
/// Seconds a client waits for the save a round is built from.
const SAVE_TIMEOUT: f64 = 100.0;

/// Seconds a server has for offering its saves by itself.
const OFFER_TIMEOUT: f64 = 2.0;

/// Whether the server has offered its saves since there was a reason to.
#[derive(Debug, Default)]
pub(super) struct SavesOffer {
    /// Since when they are wanted.
    since: Option<f64>,
    /// It has, or was asked.
    pub(super) done: bool,
}

impl SavesOffer {
    /// Whether to ask now; true once.
    fn is_overdue(&mut self, wanted: bool, now: f64) -> bool {
        if !wanted {
            *self = Self::default();
            return false;
        }
        let since = *self.since.get_or_insert(now);
        let overdue = !self.done && now - since > OFFER_TIMEOUT;
        self.done |= overdue;
        overdue
    }
}

/// The campaign of the server as this client knows it.
#[derive(Debug)]
pub struct ClientCampaign {
    /// Its number on the server.
    number: u8,
    /// The round this client was in last.
    round: u8,
    /// The save it has (0: none yet).
    pub(super) save: u16,
    /// The newest save the server has.
    newest: u16,
    pub(super) parts: UpdateIds,
    first_round: bool,
    /// The campaign, once the save has come.
    pub(super) session: Option<Box<GameSession>>,
    pub(super) content: Option<Arc<RoundContent>>,
    /// This client is in a round: news is for the campaign of the round.
    pub(super) in_round: bool,
    /// The last news for the round. The server repeats what is not acknowledged, so the last is
    /// enough.
    pub(super) waiting: Option<Box<CampaignUpdate>>,
    /// The bots and those who can be hired, as the server told last.
    pub(super) crew: Option<Box<CrewState>>,
    /// What has been said of the people and is not taken over yet.
    pub(super) hearsay: Hearsay,
    /// What the player does in the round.
    pub(super) dealings: Dealings,
    /// The character this player has in the campaign.
    own: Option<CharacterInfoState>,
    /// The player wants another one than this (its number).
    discard: Option<u16>,
}

impl ClientCampaign {
    fn new(number: u8) -> Self {
        Self {
            number,
            round: 0,
            save: 0,
            newest: 0,
            parts: UpdateIds::default(),
            first_round: false,
            session: None,
            content: None,
            in_round: false,
            waiting: None,
            crew: None,
            hearsay: Hearsay::default(),
            dealings: Dealings::default(),
            own: None,
            discard: None,
        }
    }

    /// Hear everything again.
    fn forget_parts(&mut self) {
        self.parts
            .step_back(CampaignFlag::ALL.into_iter().collect());
    }

    /// The server begins a round.
    fn begin_round(&mut self, start: &CampaignRoundStart) {
        if is_newer(start.save_id, self.newest) {
            self.newest = start.save_id;
        }
        if self.round != start.round_id {
            self.round = start.round_id;
            self.forget_parts();
        }
    }

    /// Whether this client has the save the round is built from.
    fn has_save_of(&self, start: &CampaignRoundStart) -> bool {
        self.session.is_some() && !is_newer(start.save_id, self.save)
    }

    /// The round runs, with a campaign of its own.
    pub(super) fn enter_round(&mut self) {
        self.in_round = true;
        // The new round has a copy of its own.
        self.hearsay.crew = true;
        // There may have been news while it was being built.
        self.forget_parts();
    }

    /// The round is over for this client.
    pub(super) fn leave_round(&mut self) {
        if std::mem::take(&mut self.in_round) {
            self.waiting = None;
            self.dealings = Dealings::default();
            self.hearsay = Hearsay::default();
            self.forget_parts();
        }
    }

    /// Its number on the server.
    #[must_use]
    pub fn number(&self) -> u8 {
        self.number
    }

    /// The campaign, if this client has the save. Until it has the newest one
    /// ([`Self::is_current`]) it shows the past.
    #[must_use]
    pub fn session(&self) -> Option<&GameSession> {
        self.session.as_deref()
    }

    /// Whether this client has the server's newest save.
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.save != 0 && self.save == self.newest
    }

    /// The character this player has in the campaign. Without one a new one is made from what the
    /// player has chosen in the lobby.
    #[must_use]
    pub fn own_character(&self) -> Option<&CharacterInfoState> {
        self.own.as_ref().filter(|c| Some(c.id) != self.discard)
    }

    /// No round of it has been finished yet.
    #[must_use]
    pub fn first_round(&self) -> bool {
        self.first_round
    }

    /// Whether this client has everything a round is built from.
    pub(super) fn matches(&self, query: &QueryStartGame) -> bool {
        self.number == query.campaign_id
            && self.save == query.campaign_save_id
            && self.parts.0 == query.campaign_update_ids
    }

    fn sync(&self) -> Option<ClientCampaignSync> {
        (self.save != 0).then_some(ClientCampaignSync {
            last_save_id: self.save,
            campaign_id: self.number,
            flag_update_ids: self.parts.0,
            character_discarded: self.discard.is_some(),
        })
    }

    /// Whether to use a part. Its number is remembered if so, and also if it is of a round this
    /// client is not in: the server need not send that again.
    fn takes<'a, T>(
        &mut self,
        flag: CampaignFlag,
        part: Option<&'a Numbered<T>>,
        update: &CampaignUpdate,
        needs_save: bool,
    ) -> Option<&'a T> {
        let part = part?;
        if self.in_round && self.dealings.holds(flag) {
            return None;
        }
        if update.round_id != self.round && flag != CampaignFlag::Character {
            self.parts.set(flag, part.id);
            return None;
        }
        let usable =
            is_newer(part.id, self.parts.get(flag)) && (!needs_save || update.save_id == self.save);
        usable.then(|| {
            self.parts.set(flag, part.id);
            &part.state
        })
    }

    /// Takes over what the server has told. `subs` are the names in its list of submarines.
    /// Returns whether anything changed.
    fn take(&mut self, update: &CampaignUpdate, subs: &[&str]) -> bool {
        self.first_round = update.first_round;
        let mut changed = false;
        if is_newer(update.save_id, self.newest) {
            self.newest = update.save_id;
            changed = true;
        }
        // Without a save there is nothing the parts could change; the server repeats them.
        if let Some(mut session) = self.session.take() {
            changed |= self.take_into(&mut session, update, subs);
            self.session = Some(session);
        }
        changed
    }

    /// Takes over the parts of an update into a copy of the campaign.
    pub(super) fn take_into(
        &mut self,
        s: &mut GameSession,
        update: &CampaignUpdate,
        subs: &[&str],
    ) -> bool {
        use CampaignFlag as F;
        let Some(content) = self.content.clone() else {
            return false;
        };
        let mut changed = false;
        s.first_round = update.first_round;
        if let Some(p) = self.takes(F::Repairs, update.repairs.as_ref(), update, false) {
            bridge::apply_repairs(s, p);
            changed = true;
        }
        if let Some(p) = self.takes(F::Map, update.map.as_ref(), update, true) {
            bridge::apply_map(s, &content, p);
            changed = true;
        }
        if let Some(p) = self.takes(F::OwnedSubs, update.owned_subs.as_ref(), update, false) {
            bridge::apply_owned_subs(s, p, subs);
            changed = true;
        }
        if let Some(p) = self.takes(F::Upgrades, update.refit.as_ref(), update, true) {
            bridge::apply_refit(s, &content, p);
            changed = true;
        }
        if let Some(p) = self.takes(F::BuyCrate, update.buy_crate.as_ref(), update, true) {
            bridge::apply_crates(s, Tab::Buy, p);
            changed = true;
        }
        if let Some(p) = self.takes(
            F::SubSellCrate,
            update.sub_sell_crate.as_ref(),
            update,
            true,
        ) {
            bridge::apply_crates(s, Tab::SellSub, p);
            changed = true;
        }
        if let Some(p) = self.takes(F::Purchases, update.purchases.as_ref(), update, true) {
            bridge::apply_purchases(s, p);
            changed = true;
        }
        if let Some(p) = self.takes(F::Sales, update.sales.as_ref(), update, true) {
            bridge::apply_sales(s, p);
            changed = true;
        }
        if let Some(p) = self.takes(F::Reputation, update.standings.as_ref(), update, true) {
            bridge::apply_standings(s, &content, p);
            changed = true;
        }
        if let Some(p) = self.takes(F::Character, update.character.as_ref(), update, true) {
            self.own = p.clone();
            // It is gone, or there is a new one: the wish has been granted.
            let id = self.own.as_ref().map(|c| c.id);
            self.discard = self.discard.filter(|d| Some(*d) == id);
            changed = true;
        }
        changed
    }
}

impl<S: Datagram> ClientSession<S> {
    /// The campaign the server plays.
    #[must_use]
    pub fn campaign(&self) -> Option<&ClientCampaign> {
        self.campaign.as_ref()
    }

    /// Whether this client may do something in the campaign while everybody is in the lobby
    /// ([`permission`]): with the permission, or if nobody else has it.
    #[must_use]
    pub fn may_manage(&self, what: u32) -> bool {
        let lobby = &self.lobby;
        let others = lobby
            .clients
            .iter()
            .filter(|c| c.session_id != lobby.my_session_id);
        let has = |id: u8| {
            let of = lobby.permissions.get(&id);
            of.is_some_and(|p| p.permissions & what == what)
        };
        lobby.may(what)
            || lobby.may(permission::MANAGE_CAMPAIGN)
            || lobby.me().is_some_and(|me| me.is_owner)
            || !others.into_iter().any(|c| c.is_owner || has(c.session_id))
    }

    /// The same during a round: whoever has the permission but is not in the round, or cannot act,
    /// does not stand in the way for ever.
    #[must_use]
    pub fn may_manage_in(&self, sim: &Simulation, what: u32) -> bool {
        let lobby = &self.lobby;
        let begun = { self.round.as_ref() }.is_some_and(|r| r.round_time() >= STAND_IN_AFTER);
        let has = |c: &ClientListEntry| {
            let of = lobby.permissions.get(&c.session_id);
            c.is_owner || of.is_some_and(|p| p.permissions & what == what)
        };
        let able = |c: &ClientListEntry| {
            let brief = sim.character_brief(EntityId(c.character_id));
            c.in_game && brief.is_some_and(|b| b.alive && !b.incapacitated)
        };
        lobby.may(what)
            || lobby.may(permission::MANAGE_CAMPAIGN)
            || lobby.me().is_some_and(|me| me.is_owner)
            || !{ lobby.clients.iter() }
                .filter(|c| c.session_id != lobby.my_session_id)
                .any(|c| has(c) && (!begun || able(c)))
    }

    /// Begins or loads a campaign on the server. The server answers a wish it refuses with a
    /// message.
    pub fn begin_campaign(&mut self, setup: &CampaignSetup) {
        self.send(ClientPacketHeader::CampaignSetupInfo, |w| setup.write(w));
    }

    /// Gives up the character this player has in the campaign, to play another from the next round
    /// on.
    pub fn discard_character(&mut self) {
        if let Some(campaign) = &mut self.campaign {
            campaign.discard = campaign.own.as_ref().map(|c| c.id);
        }
    }

    /// Whether the player has given up their character and the server does not know yet.
    pub(super) fn character_given_up(&self) -> bool {
        self.campaign.as_ref().is_some_and(|c| c.discard.is_some())
    }

    /// Asks for the backups of a save the server has offered. They come as
    /// [`SessionEvent::Backups`].
    pub fn request_backups(&mut self, path: &str) {
        let request = BackupRequest {
            path: path.to_owned(),
        };
        self.send(ClientPacketHeader::RequestBackupIndices, |w| {
            write_wire(&request, w);
        });
    }

    /// Asks for the campaign's save again.
    pub(super) fn request_save(&mut self) {
        let request = FileRequest::Want {
            kind: FileKind::CampaignSave,
            what: None,
        };
        self.send(ClientPacketHeader::FileRequest, |w| request.write(w));
    }

    /// The owner has read the save of [`SessionEvent::CampaignSave`], or could not.
    pub fn campaign_loaded(
        &mut self,
        loaded: Result<GameSession, String>,
        content: Arc<RoundContent>,
    ) {
        let mut session = match loaded {
            Ok(session) => session,
            Err(e) => {
                // Asking again would bring the same bytes; the server sends the next save anyway.
                tracing::error!("the campaign cannot be read: {e}");
                return;
            }
        };
        // The save knows which campaign it is of.
        let number = session.archive.session.campaign_id;
        let number = number.map_or(0, |n| n.clamp(0, 255) as u8);
        if self.campaign.as_ref().is_none_or(|c| c.number != number) {
            self.campaign = Some(ClientCampaign::new(number));
        }
        let Some(campaign) = &mut self.campaign else {
            return;
        };
        if let Some(old) = campaign.session.take() {
            session.map_memory = old.map_memory;
        }
        session.first_round = campaign.first_round;
        campaign.session = Some(Box::new(session));
        campaign.content = Some(content);
        // Never 0, or the server would send it for ever.
        campaign.newest = campaign.newest.max(1);
        campaign.save = campaign.newest;
        // There may have been changes since it was saved.
        campaign.forget_parts();
        self.events.push_back(SessionEvent::CampaignChanged);
        self.build_when_ready();
    }

    /// What the owner builds the round of [`SessionEvent::BuildRound`] from, if it is one of the
    /// campaign.
    #[must_use]
    pub fn lend_campaign(&self, start: &StartGame) -> Option<Lent> {
        if !matches!(start.source, RoundSource::Campaign(_)) {
            return None;
        }
        Some(Lent {
            session: self.campaign.as_ref()?.session.clone()?,
            shuttle: self.lobby.shuttle.clone(),
        })
    }

    /// The server begins a round of the campaign. Returns why this client cannot take part.
    pub(super) fn begin_campaign_round(&mut self, start: &StartGame) -> Result<(), String> {
        let RoundSource::Campaign(round) = &start.source else {
            return Ok(());
        };
        let same = |c: &&mut ClientCampaign| c.number == round.campaign_id;
        match self.campaign.as_mut().filter(same) {
            Some(campaign) => {
                campaign.leave_round();
                campaign.begin_round(round);
                Ok(())
            }
            None => Err("the server plays another campaign".to_owned()),
        }
    }

    /// Whether the save is there that a round needs.
    pub(super) fn has_save_for(&self, start: &StartGame) -> bool {
        match &start.source {
            RoundSource::Single(_) => true,
            RoundSource::Campaign(round) => {
                let campaign = self.campaign.as_ref();
                campaign.is_some_and(|c| c.has_save_of(round))
            }
        }
    }

    /// The round that begins has waited for its save for too long.
    pub(super) fn save_overdue(&self, since: f64, now: f64) -> bool {
        let start = self.asking.as_ref();
        now - since > SAVE_TIMEOUT && start.is_some_and(|s| !self.has_save_for(s))
    }

    /// Call right after every tick of the round's simulation: how the missions stand and what has
    /// changed in the campaign, as the server says.
    pub fn after_tick(&mut self, round: &mut RoundView<'_>, dt: f32) {
        if let Some(running) = &mut self.round {
            running.after_tick(round, dt);
            let own = running.own();
            if own.is_some_and(|c| round.sim.character_alive(c)) {
                self.forget_death();
            }
        }
        self.take_role(round);
        self.deal(round, dt);
    }

    /// What the server says about the campaign in an update.
    pub(super) fn take_campaign(&mut self, update: Option<Box<CampaignUpdate>>) {
        let Some(update) = update else {
            return;
        };
        let other = |c: &ClientCampaign| c.number != update.campaign_id;
        let mut changed = false;
        if self.campaign.as_ref().is_none_or(other) {
            self.campaign = Some(ClientCampaign::new(update.campaign_id));
            changed = true;
        }
        let subs: Vec<&str> = self.lobby.subs.iter().map(|s| s.name.as_str()).collect();
        if let Some(campaign) = &mut self.campaign {
            if campaign.in_round {
                campaign.first_round = update.first_round;
                if is_newer(update.save_id, campaign.newest) {
                    campaign.newest = update.save_id;
                }
                campaign.waiting = Some(update);
            } else {
                changed |= campaign.take(&update, &subs);
            }
        }
        if changed {
            self.events.push_back(SessionEvent::CampaignChanged);
        }
    }

    /// The mode of the lobby has been told: without the campaign's there is no campaign.
    pub(super) fn check_campaign_mode(&mut self) {
        let mode = crate::GAME_MODES.get(usize::from(self.lobby.mode));
        if mode != Some(&MULTIPLAYER_CAMPAIGN) && self.campaign.take().is_some() {
            self.events.push_back(SessionEvent::CampaignChanged);
        }
    }

    /// What this client has, for its updates.
    pub(super) fn campaign_sync(&self) -> Option<ClientCampaignSync> {
        self.campaign.as_ref().and_then(ClientCampaign::sync)
    }

    /// The original's server offers its saves only when somebody in charge selects the campaign's mode,
    /// even if it is selected already. So a player who could begin a campaign, and is offered
    /// nothing, selects it again, once.
    pub(super) fn ask_for_saves(&mut self, now: f64) {
        let lobby = &self.lobby;
        let campaign = { crate::GAME_MODES.get(usize::from(lobby.mode)) }
            .is_some_and(|m| *m == MULTIPLAYER_CAMPAIGN);
        let wanted = campaign
            && self.phase == Phase::Lobby
            && self.campaign.is_none()
            && !lobby.round_running
            && lobby.may(permission::SELECT_MODE)
            && self.may_manage(permission::MANAGE_ROUND);
        if self.saves_offer.is_overdue(wanted, now) {
            self.command(&ServerCommand::SelectMode(u16::from(self.lobby.mode)));
        }
    }

    /// The saves of the server.
    pub(super) fn read_saves(&mut self, r: &mut BitReader) -> NetResult<()> {
        r.read_byte()?;
        let saves = SaveList::read(r)?;
        self.saves_offer.done = true;
        self.events.push_back(SessionEvent::SavesOffered(saves));
        Ok(())
    }

    /// The backups of one of them.
    pub(super) fn read_backups(&mut self, r: &mut BitReader) -> NetResult<()> {
        r.read_byte()?;
        let backups = BackupList::read(r)?;
        self.events.push_back(SessionEvent::Backups(backups));
        Ok(())
    }

    /// Whether the news of a file is about the campaign; then it is dealt with here.
    pub(super) fn take_save(&mut self, news: FileNews) -> Option<FileNews> {
        match news {
            FileNews::Received {
                kind: FileKind::CampaignSave,
                data,
                ..
            } => {
                self.events
                    .push_back(SessionEvent::CampaignSave(data.into()));
                None
            }
            // A server on this machine names the file instead of sending it, but another program
            // may write it meanwhile: the bytes are wanted.
            FileNews::Here {
                kind: FileKind::CampaignSave,
                path,
            } if path.ends_with(".save") => {
                match std::fs::read(&path) {
                    Ok(data) => self
                        .events
                        .push_back(SessionEvent::CampaignSave(data.into())),
                    Err(e) => tracing::error!("the campaign's save {path}: {e}"),
                }
                None
            }
            FileNews::Failed { name } if name.ends_with(".save") => {
                self.request_save();
                None
            }
            other => Some(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(round: u8, save: u16) -> CampaignUpdate {
        CampaignUpdate {
            campaign_id: 1,
            round_id: round,
            save_id: save,
            ..CampaignUpdate::default()
        }
    }

    fn part(id: u16) -> Numbered<u8> {
        Numbered { id, state: 7 }
    }

    #[test]
    fn a_silent_server_is_asked_for_its_saves_once() {
        let mut offer = SavesOffer::default();
        assert!(!offer.is_overdue(false, 0.0));
        assert!(!offer.is_overdue(true, 5.0), "it has a moment");
        assert!(offer.is_overdue(true, 7.5));
        assert!(!offer.is_overdue(true, 60.0), "once");
        // After a campaign everything begins again; this time it offers them by itself.
        assert!(!offer.is_overdue(false, 100.0));
        assert!(!offer.is_overdue(true, 101.0));
        offer.done = true;
        assert!(!offer.is_overdue(true, 110.0));
    }

    #[test]
    fn a_part_is_used_once_and_with_the_right_save() {
        use CampaignFlag::{Map, Repairs};
        let mut c = ClientCampaign::new(1);
        c.save = 3;
        let now = update(0, 3);
        assert_eq!(c.takes(Map, Some(&part(1)), &now, true), Some(&7));
        assert_eq!(c.takes(Map, Some(&part(1)), &now, true), None);
        assert_eq!(c.takes(Map, None::<&Numbered<u8>>, &now, true), None);
        // The server has saved again: its map belongs to that save.
        let ahead = update(0, 4);
        assert_eq!(c.takes(Map, Some(&part(2)), &ahead, true), None);
        assert_eq!(c.parts.get(Map), 1, "it is wanted again");
        assert_eq!(c.takes(Repairs, Some(&part(2)), &ahead, false), Some(&7));
    }

    #[test]
    fn a_part_of_another_round_is_only_acknowledged() {
        use CampaignFlag::{Character, Map};
        let mut c = ClientCampaign::new(1);
        c.save = 3;
        let other = update(5, 3);
        assert_eq!(c.takes(Map, Some(&part(9)), &other, true), None);
        assert_eq!(c.parts.get(Map), 9);
        // Everybody in the lobby may know who they are.
        assert_eq!(c.takes(Character, Some(&part(9)), &other, true), Some(&7));
    }

    #[test]
    fn without_a_save_a_client_says_it_has_nothing() {
        let mut c = ClientCampaign::new(4);
        assert!(c.sync().is_none() && !c.is_current());
        assert!(c.take(&update(0, 2), &[]), "there is a save to come");
        assert!(!c.take(&update(0, 2), &[]));
        assert!(!c.is_current());
        c.save = 2;
        assert!(c.is_current());
        assert_eq!(
            c.sync().map(|s| (s.campaign_id, s.last_save_id)),
            Some((4, 2))
        );
        let mut query = QueryStartGame {
            campaign_id: 4,
            campaign_save_id: 2,
            ..QueryStartGame::default()
        };
        assert!(c.matches(&query));
        query.campaign_update_ids[3] = 1;
        assert!(!c.matches(&query));
    }
}
