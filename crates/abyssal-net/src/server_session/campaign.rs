// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign in a server's session: who sets it up, what clients are told of it and how they
//! get its save.
//!
//! Rules: `docs/specs/net-campaign.md` §2, §3, §4.1, §11, §13; ADR 0034 §3.

use super::*;
use crate::campaign::flags::UpdateIds;
use crate::campaign::setup::{BackupRequest, CampaignSetup, NewCampaign};
use crate::campaign::update::CampaignUpdate;
use crate::codec::read_wire;
use crate::replication::ClientCampaignSync;
use crate::round_messages::MULTIPLAYER_CAMPAIGN;
use crate::server_campaign::ServerCampaign;
use crate::server_campaign::prepare::{CampaignOrder, Preparation, ReadyCampaign, settings_of};
use crate::server_campaign::saves::SaveShelf;
use abyssal_formats::save::session::PlayerRecord;
use abyssal_world::campaign::players::Who;
use abyssal_world::round::RoundContent;
use abyssal_world::session::multiplayer::{MultiplayerSave, MultiplayerSetup};
use abyssal_world::store::StoreContent;
use abyssal_world::store::campaign::content_of;
use campaign_money::{PurseWatch, StoresWatch};
use campaign_people::CrewWatch;
use campaign_requests::Wish;
use campaign_votes::VoteBox;
use clinic::ClinicDesk;
use std::sync::Arc;

/// What a campaign nobody has named is called if the game has no text for it.
const DEFAULT_NAME: &str = "Save";

/// The campaigns of a server.
#[derive(Debug, Default)]
pub(super) struct CampaignDesk {
    /// Without content there are no campaigns.
    content: Option<Arc<RoundContent>>,
    shelf: SaveShelf,
    /// The number of the last campaign.
    last_number: u8,
    pub(super) current: Option<ServerCampaign>,
    /// A campaign is being made ready.
    preparing: bool,
    /// Who waits for it.
    asked: Option<u8>,
    /// The round starts when it is ready.
    go_on: bool,
    /// The campaign is as it was saved last: no round has been played since.
    pub(super) fresh: bool,
    /// Who gives up their character.
    pub(super) discards: Vec<Who>,
    /// What clients want of the campaign, with their numbers.
    pub(super) wishes: Vec<(u8, Wish)>,
    /// The goods of the stores, made from the content when somebody trades.
    stores: Option<Arc<StoreContent>>,
    /// What the clients know of everybody's money.
    pub(super) purses: PurseWatch,
    /// What they know of the stores of the location.
    pub(super) seen_stores: StoresWatch,
    /// What they know of the crew's bots.
    pub(super) crew: CrewWatch,
    /// Who looks at whom at the clinic.
    pub(super) clinic: ClinicDesk,
    /// The votes of the round.
    pub(super) votes: VoteBox,
    /// The number of the campaign whose save is being written, and what is to be written after it.
    pub(super) saving: Option<u8>,
    pub(super) next_save: Option<(u8, MultiplayerSave)>,
    /// Characters that are dead for good and have to be in the file whatever happens to the round
    /// (ironman mode).
    pub(super) epitaphs: Vec<PlayerRecord>,
    /// When the next round starts by itself.
    pub(super) next_start: Option<f64>,
    /// How the round ends with the next tick.
    pub(super) leave: Option<Leave>,
}

impl CampaignDesk {
    /// The goods of the stores.
    pub(super) fn store_content(&mut self, content: &RoundContent) -> Arc<StoreContent> {
        let make = || Arc::new(content_of(content));
        Arc::clone(self.stores.get_or_insert_with(make))
    }
}

impl<S: Datagram> ServerSession<S> {
    /// Lets clients play campaigns: with this content, saved here.
    pub fn offer_campaigns(&mut self, content: Arc<RoundContent>, shelf: SaveShelf) {
        // Made here, not when somebody trades: it takes a moment.
        self.desk.stores = Some(Arc::new(content_of(&content)));
        self.desk.content = Some(content);
        self.desk.shelf = shelf;
    }

    /// The campaign, whether or not its mode is the chosen one.
    #[must_use]
    pub fn campaign(&self) -> Option<&ServerCampaign> {
        self.desk.current.as_ref()
    }

    /// The campaign, for changing it.
    pub fn campaign_mut(&mut self) -> Option<&mut ServerCampaign> {
        self.desk.current.as_mut()
    }

    /// Whether a campaign is being made ready, so that no round can start.
    pub(super) fn preparing(&self) -> bool {
        self.desk.preparing
    }

    pub(super) fn campaign_mode(&self) -> bool {
        self.settings
            .is(Setting::GameModeIdentifier, MULTIPLAYER_CAMPAIGN)
    }

    /// Whether a client may do something in the campaign while everybody is in the lobby: with the
    /// permission, or if nobody else has it.
    pub(super) fn may_manage(&self, k: usize, what: u32) -> bool {
        let has = |c: &Client| c.owner || c.may(what);
        let me = &self.clients[k];
        has(me)
            || me.may(permission::MANAGE_CAMPAIGN)
            || self.clients.len() == 1
            || !self.clients.iter().any(has)
    }

    /// Whether the rules of the campaign allow a command to somebody without its permission: who may
    /// choose the way also starts the round that leads there.
    pub(super) fn may_command(&self, k: usize, command: &ServerCommand) -> bool {
        use permission::{MANAGE_MAP, MANAGE_ROUND};
        let enough: &[u32] = match command {
            ServerCommand::StartRound { .. } => &[MANAGE_ROUND, MANAGE_MAP],
            ServerCommand::EndRound { .. } => &[MANAGE_ROUND],
            // Every part of it has its own rule.
            ServerCommand::Campaign(_) => return self.campaign_mode(),
            _ => &[],
        };
        self.campaign_mode() && enough.iter().any(|p| self.may_manage(k, *p))
    }

    // ---- setting one up ----

    /// Shows a client the saves it can choose from: once when the campaign's mode is chosen or the
    /// client comes later, if there is no campaign and the client may begin one.
    pub(super) fn offer_setup(&mut self, k: usize) {
        if !self.campaign_mode() || self.desk.current.is_some() || self.desk.content.is_none() {
            self.clients[k].saves_shown = false;
        } else if !self.clients[k].saves_shown && self.may_manage(k, permission::MANAGE_ROUND) {
            self.clients[k].saves_shown = true;
            let saves = self.desk.shelf.list();
            self.send(k, ServerPacketHeader::CampaignSetupInfo, |w| saves.write(w));
        }
    }

    /// A client asks for the backups of a save.
    pub(super) fn read_backup_request(&mut self, k: usize, r: &mut BitReader) -> NetResult<()> {
        r.read_byte()?;
        let request: BackupRequest = read_wire(r)?;
        if !matches!(self.phase, Phase::Lobby) || !self.may_manage(k, permission::MANAGE_ROUND) {
            return Ok(());
        }
        match self.desk.shelf.backups(&request.path) {
            Some(list) => self.send(k, ServerPacketHeader::SendBackupIndices, |w| list.write(w)),
            None => self.refuse_path(k, &request.path),
        }
        Ok(())
    }

    fn refuse_path(&mut self, k: usize, path: &str) {
        let name = &self.clients[k].name;
        let text = format!("{name} asked for a save that is none of this server's: {path:?}.");
        self.log(&text);
    }

    /// A client begins or loads a campaign.
    pub(super) fn read_setup(&mut self, k: usize, r: &mut BitReader) -> NetResult<()> {
        r.read_byte()?;
        let setup = CampaignSetup::read(r)?;
        if !matches!(self.phase, Phase::Lobby) || self.preparing() {
            let text = "CampaignStartFailedRoundRunning";
            self.tell(k, ChatMessageType::MessageBox, text);
            return Ok(());
        }
        if !self.may_manage(k, permission::MANAGE_ROUND) {
            let text = format!("{} may not begin a campaign.", self.clients[k].name);
            self.log(&text);
            return Ok(());
        }
        let order = match setup {
            CampaignSetup::New(new) => self.order_new(k, &new),
            CampaignSetup::Load { path, backup } => self.order_saved(k, &path, backup),
        };
        if let Some(order) = order {
            self.prepare_campaign(Some(k), order, true);
        }
        Ok(())
    }

    fn order_new(&mut self, k: usize, new: &NewCampaign) -> Option<CampaignOrder> {
        let voted = self.vote_status().subs;
        let voted = voted.and_then(|v| v.into_iter().max_by_key(|(_, count)| *count));
        let wanted = |s: &&crate::sub_list::ListedSub| match &voted {
            Some((name, _)) => s.info.name == *name,
            None => {
                s.info.name == new.names.submarine && s.hash.eq_ignore_ascii_case(&new.names.hash)
            }
        };
        let Some(sub) = self.subs.offered().find(wanted) else {
            let name = &new.names.submarine;
            let text = format!("CampaignStartFailedSubNotFound~[subname]={name}");
            self.tell(k, ChatMessageType::MessageBox, &text);
            return None;
        };
        let sub = sub.info.path.clone();
        let texts = self.desk.content.as_ref().map(|c| Arc::clone(&c.texts));
        let default_name = texts
            .as_ref()
            .and_then(|t| t.current.get("SaveFile.DefaultName"))
            .filter(|t| !t.is_empty())
            .unwrap_or(DEFAULT_NAME);
        let Some(save_path) = self.desk.shelf.free_path(&new.names.save, default_name) else {
            self.log("There is no folder for campaigns.");
            return None;
        };
        let settings = settings_of(&new.rules);
        self.settings.remember_campaign(&settings);
        self.events.push_back(HostEvent::SettingsChanged);
        let salary = self.settings.number(Setting::NewCampaignDefaultSalary);
        Some(CampaignOrder::New(MultiplayerSetup {
            sub,
            save_path,
            seed: new.names.seed.clone(),
            settings,
            salary: salary.round_ties_even() as i32,
        }))
    }

    fn order_saved(&mut self, k: usize, path: &str, backup: Option<u32>) -> Option<CampaignOrder> {
        let Some(save) = self.desk.shelf.find(path) else {
            self.refuse_path(k, path);
            return None;
        };
        let load = match backup {
            None => save.clone(),
            Some(index) => match self.desk.shelf.backup(&save, index) {
                Some(load) => load,
                None => {
                    self.refuse_path(k, &format!("{path}, backup {index}"));
                    return None;
                }
            },
        };
        let Some(save) = self.desk.shelf.home_of(&save) else {
            self.log("There is no folder for campaigns.");
            return None;
        };
        Some(CampaignOrder::Load { load, save })
    }

    /// A client goes on from the last save of the campaign.
    pub(super) fn continue_campaign(&mut self, k: usize) {
        let may = self.may_manage(k, permission::MANAGE_CAMPAIGN)
            || self.may_manage(k, permission::MANAGE_MAP);
        if !may || !matches!(self.phase, Phase::Lobby) || self.desk.current.is_none() {
            return;
        }
        if self.preparing() {
            self.desk.go_on = true;
        } else if self.desk.fresh {
            self.ask_to_start();
        } else {
            self.reload(true);
        }
    }

    /// Has a campaign made ready. `k` is who wants it, `go_on`: then its round starts.
    pub(super) fn prepare_campaign(&mut self, k: Option<usize>, order: CampaignOrder, go_on: bool) {
        let Some(content) = self.desk.content.clone() else {
            self.log("This server has no campaigns.");
            return;
        };
        let name = k.map_or("The server", |k| self.clients[k].name.as_str());
        let text = match &order {
            CampaignOrder::New(new) => {
                format!("{name} begins the campaign {}.", new.save_path.display())
            }
            CampaignOrder::Load { load, .. } => {
                format!("{name} loads the campaign {}.", load.display())
            }
        };
        self.log(&text);
        // 0 means "no campaign" in the question whether clients are ready.
        self.desk.last_number = self.desk.last_number.wrapping_add(1).max(1);
        self.desk.asked = k.map(|k| self.clients[k].id);
        self.desk.preparing = true;
        self.desk.go_on = go_on;
        self.desk.next_start = None;
        self.events
            .push_back(HostEvent::PrepareCampaign(Box::new(Preparation {
                order,
                content,
                number: self.desk.last_number,
                respawn_mode: self.settings.text(Setting::RespawnMode).to_owned(),
            })));
    }

    /// The owner has made the campaign ready it was asked for, or could not.
    pub fn campaign_ready(&mut self, ready: Result<ReadyCampaign, String>) {
        let asked = self.desk.asked.take();
        self.desk.preparing = false;
        let go_on = std::mem::take(&mut self.desk.go_on);
        match ready {
            Ok(ready) => {
                let names = sub_names(&self.subs);
                self.desk.current = Some(ServerCampaign::new(ready, &names));
                // What is on its way is of a campaign nobody plays any more.
                self.files.stop(FileKind::CampaignSave);
                let mode = Value::Text(MULTIPLAYER_CAMPAIGN.to_owned());
                self.settings.set(Setting::GameModeIdentifier, mode);
                self.lobby_changed();
                self.log("The campaign is ready.");
                self.desk.fresh = true;
                if go_on && !self.clients.is_empty() {
                    self.ask_to_start();
                }
            }
            Err(why) => {
                self.log(&format!("The campaign cannot begin: {why}"));
                if let Some(k) = self.clients.iter().position(|c| Some(c.id) == asked) {
                    self.tell(k, ChatMessageType::Error, &why);
                }
            }
        }
    }

    /// Leaves the campaign. Its last save stays as it is.
    pub(super) fn quit_campaign(&mut self, k: usize) {
        if self.desk.current.take().is_none() {
            return;
        }
        self.desk.next_start = None;
        let text = format!("{} has left the campaign.", self.clients[k].name);
        self.log(&text);
        self.files.stop(FileKind::CampaignSave);
        let mode = Value::Text(GAME_MODES[0].to_owned());
        self.settings.set(Setting::GameModeIdentifier, mode);
        self.lobby_changed();
    }

    // ---- telling clients ----

    /// What this client does not know of the campaign yet.
    pub(super) fn campaign_block(&self, k: usize) -> Option<Box<CampaignUpdate>> {
        let campaign = self.desk.current.as_ref()?;
        self.campaign_mode()
            .then(|| campaign.block(&self.clients[k].copy, &self.who(k)))
    }

    /// A client has said what it has.
    pub(super) fn campaign_heard(&mut self, k: usize, sync: Option<ClientCampaignSync>) {
        let copy = &mut self.clients[k].copy;
        match sync {
            Some(s) => {
                copy.heard(s.campaign_id, s.last_save_id, UpdateIds(s.flag_update_ids));
                if s.character_discarded {
                    self.wants_new_character(k);
                }
            }
            None => copy.heard_nothing(),
        }
        // Whoever had not got everything when they were asked has it now.
        let campaign = self.desk.current.as_ref();
        if matches!(self.phase, Phase::Asking { .. })
            && campaign.is_some_and(|c| c.is_known_to(&self.clients[k].copy))
        {
            self.clients[k].ready = true;
        }
    }

    /// Looks for changes and sends the save to those who do not have it.
    pub(super) fn step_campaign(&mut self) {
        if !self.campaign_mode() {
            return;
        }
        self.give_up_characters(None);
        let here: Vec<Who> = (0..self.clients.len()).map(|k| self.who(k)).collect();
        let Some(campaign) = self.desk.current.as_mut() else {
            return;
        };
        campaign.meet_in_lobby(&here);
        campaign.update(&sub_names(&self.subs), self.now);
        if campaign.session().is_some() && !self.desk.wishes.is_empty() {
            self.serve_wishes_in_lobby();
        }
        let Some(campaign) = self.desk.current.as_mut() else {
            return;
        };
        for client in &mut self.clients {
            let busy = self.files.busy_with(client.id);
            let Some(save) = campaign.save_for(&mut client.copy, busy, self.now) else {
                continue;
            };
            let name = campaign.save_name();
            if !self
                .files
                .start(client.id, FileKind::CampaignSave, &name, save)
            {
                // Too much is going on; its turn comes.
                client.copy.forget_sent();
            }
        }
    }

    /// A client asks for the save because a transfer has failed.
    pub(super) fn save_wanted(&mut self, k: usize) {
        self.clients[k].copy.forget_sent();
    }
}

/// The names of the submarines in the order of their numbers on the wire.
pub(super) fn sub_names(subs: &SubList) -> Vec<&str> {
    subs.offered().map(|s| s.info.name.as_str()).collect()
}
