// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Between the lobby screen and the session: what the server says as the screen wants it, and what
//! the player does as messages.
//!
//! Rules: `docs/specs/net-lobby-screen.md`, `docs/specs/net-lobby.md`.

use abyssal_core::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use abyssal_config::{OnlineSettings, VoiceMode};
use abyssal_formats::save::{Backup, SaveRecord};
use abyssal_net::bridge::people::info_of_state;
use abyssal_net::campaign::setup::{
    BackupList, CampaignSetup, Date, LevelKind, NewCampaign, NewCampaignNames, RespawnKind,
    SaveEntry, SaveList,
};
use abyssal_net::chat::{ChatMessageType, ChatMode};
use abyssal_net::client_list::CharacterTeamType;
use abyssal_net::client_session::{MyChoices, ServerCommand, SubRole, permission};
use abyssal_net::round_messages::{JobPreference, NetCharacterInfo};
use abyssal_net::server_campaign::prepare::rules_of;
use abyssal_net::server_settings::{ServerSettings, Setting, SettingsChange, Value};
use abyssal_net::vote::ClientVote;
use abyssal_ui::Color;
use abyssal_ui::screens::host_server::PlayStyle;
use abyssal_ui::screens::net_lobby as ui;
use abyssal_ui::screens::net_lobby::{LobbyAction, LobbyData, LobbySetting};
use abyssal_ui::screens::new_game::SubEntry;

use super::admin::{can_be_kicked, rights_of};
use super::link::{Heard, Link};

/// The species of the players' characters.
const HUMAN: &str = "human";
/// The most lines of chat that are kept.
const MAX_LINES: usize = 200;
/// The names of [`PlayStyle`]s on the wire, in their order.
const PLAY_STYLES: [PlayStyle; 5] = PlayStyle::ALL;

/// The player's choices from the settings.
#[must_use]
pub fn choices(online: &OnlineSettings) -> MyChoices {
    let name = online.name.trim();
    let name = if name.is_empty() { "Player" } else { name };
    let [hair, beard, moustache, face_attachment] = online.attachments;
    let [skin_color, hair_color, facial_hair_color] = online.colors;
    MyChoices {
        name: name.to_owned(),
        character: NetCharacterInfo {
            new_name: String::new(),
            head_tags: online.head_tags.clone(),
            hair,
            beard,
            moustache,
            face_attachment,
            skin_color,
            hair_color,
            facial_hair_color,
            jobs: online
                .jobs
                .iter()
                .map(|(job, variant)| JobPreference {
                    job: job.clone(),
                    variant: *variant,
                })
                .collect(),
        },
        ..MyChoices::default()
    }
}

/// Remembers the player's choices.
pub fn remember(online: &mut OnlineSettings, me: &MyChoices) {
    let c = &me.character;
    online.name.clone_from(&me.name);
    online.head_tags.clone_from(&c.head_tags);
    online.attachments = [c.hair, c.beard, c.moustache, c.face_attachment];
    online.colors = [c.skin_color, c.hair_color, c.facial_hair_color];
    online.jobs = c.jobs.iter().map(|j| (j.job.clone(), j.variant)).collect();
}

/// A save of the server as the lists of saves show it.
fn save_view(save: &SaveEntry) -> SaveRecord {
    let path = PathBuf::from(&save.path);
    SaveRecord {
        // The server may run on another system than this one.
        name: save
            .path
            .rsplit(['/', '\\'])
            .next()
            .and_then(|n| n.strip_suffix(".save"))
            .unwrap_or(&save.path)
            .to_owned(),
        path,
        time: save.date.map(Date::unix),
        submarine: save.submarine.clone(),
        packages: save.packages.clone(),
        accent: save.color.map(|[r, g, b]| format!("{r},{g},{b},255")),
        compatible: true,
        multiplayer: true,
        respawn_mode: match save.respawn {
            RespawnKind::Never => "None",
            RespawnKind::MidRound => "MidRound",
            RespawnKind::BetweenRounds => "BetweenRounds",
            RespawnKind::Permadeath => "Permadeath",
        }
        .to_owned(),
        map_seed: String::new(),
        location: String::new(),
        name_format: -1,
        location_type: String::new(),
        next_level: String::new(),
    }
}

/// The backups of a save of the server as the box shows them.
#[must_use]
pub fn backups_view(list: &BackupList) -> Vec<Backup> {
    let backups = list.backups.iter().map(|b| Backup {
        path: PathBuf::new(),
        index: b.index,
        time: b.date.unix(),
        location: b.location.clone(),
        name_format: b.name_format,
        location_type: b.location_type.clone(),
        next_level: match b.level {
            LevelKind::Connection => "LocationConnection",
            LevelKind::Outpost => "Outpost",
        }
        .to_owned(),
    });
    backups.collect()
}

/// What stays the same while the lobby is open.
pub struct LobbyModel {
    subs: HashMap<String, Arc<SubEntry>>,
    lines: Vec<ui::LobbyChatLine>,
    next_line: u64,
    ready: bool,
    saves: Option<Arc<Vec<SaveRecord>>>,
    rights: Arc<ui::RightsView>,
}

impl LobbyModel {
    /// `subs` are this machine's submarines.
    #[must_use]
    pub fn new(subs: &[SubEntry]) -> Self {
        Self {
            subs: subs
                .iter()
                .map(|s| (s.info.name.to_lowercase(), Arc::new(s.clone())))
                .collect(),
            lines: Vec::new(),
            next_line: 1,
            ready: false,
            saves: None,
            rights: Arc::default(),
        }
    }

    /// The rights there are on servers.
    pub fn set_rights(&mut self, rights: Arc<ui::RightsView>) {
        self.rights = rights;
    }

    /// The rights there are on servers.
    #[must_use]
    pub fn rights(&self) -> &ui::RightsView {
        &self.rights
    }

    /// This machine has other submarines now.
    pub fn set_subs(&mut self, subs: &[SubEntry]) {
        self.subs = Self::new(subs).subs;
    }

    /// The server has offered its saved campaigns.
    pub fn offer(&mut self, saves: &SaveList) {
        let records = saves.0.iter().map(save_view).collect();
        self.saves = Some(Arc::new(records));
    }

    /// Adds what has been said.
    pub fn hear(&mut self, link: &Link, messages: &[Heard], sounds: bool) {
        for Heard { time, message } in messages {
            let [r, g, b, a] = message.custom_color.unwrap_or(line_color(message.kind));
            self.lines.push(ui::LobbyChatLine {
                id: self.next_line,
                time: time.clone(),
                prefix: match message.kind {
                    ChatMessageType::Private => ui::ChatPrefix::Private,
                    ChatMessageType::Team => ui::ChatPrefix::Team,
                    _ => ui::ChatPrefix::None,
                },
                sender: message.sender_name.clone(),
                text: link.words(message),
                color: Color::rgba(r, g, b, a),
                sound: sounds.then_some(abyssal_ui::UiSound::ChatMessage),
            });
            self.next_line += 1;
        }
        let surplus = self.lines.len().saturating_sub(MAX_LINES);
        self.lines.drain(..surplus);
    }

    /// The lobby as the screen shows it now.
    #[must_use]
    pub fn data(&self, link: &Link, text: &dyn Fn(&str) -> Option<String>) -> LobbyData {
        let lobby = link.session.lobby();
        let s = &lobby.settings;
        let me = link.session.choices();
        let votes = |list: &Option<Vec<(String, u8)>>, name: &str| {
            let list = list.as_deref().unwrap_or_default();
            let found = list.iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
            found.map_or(0, |(_, count)| u32::from(*count))
        };
        let subs: Vec<ui::LobbySub> = lobby
            .subs
            .iter()
            .enumerate()
            .filter(|(i, _)| !lobby.hidden_subs.iter().any(|h| usize::from(*h) == *i))
            .map(|(_, sub)| {
                let local = self.subs.get(&sub.name.to_lowercase()).cloned();
                let here = abyssal_net::round_messages::SubRef {
                    name: sub.name.clone(),
                    hash: sub.hash.clone(),
                };
                let status = if link.session.subs().find(&here).is_some() {
                    ui::SubStatus::Installed
                } else if local.is_some() {
                    ui::SubStatus::Mismatch
                } else {
                    ui::SubStatus::Missing
                };
                let key = format!("submarine.name.{}", sub.name.to_lowercase());
                ui::LobbySub {
                    key: ui::SubKey {
                        name: sub.name.clone(),
                        hash: sub.hash.clone(),
                    },
                    display_name: text(&key).unwrap_or_else(|| sub.name.clone()),
                    class: local
                        .as_ref()
                        .map(|l| l.info.class.key())
                        .unwrap_or_default(),
                    tier: local.as_ref().map_or(1, |l| l.info.tier),
                    price: local.as_ref().map_or(0, |l| l.info.price),
                    shuttle: sub.is_shuttle,
                    campaign_compatible: local
                        .as_ref()
                        .is_some_and(|l| l.info.campaign_compatible()),
                    status,
                    votes: votes(&lobby.votes.subs, &sub.name),
                    votes_team2: votes(&lobby.votes.enemy_subs, &sub.name),
                    local,
                    ..ui::LobbySub::default()
                }
            })
            .collect();
        let chosen = |wanted: &abyssal_net::round_messages::SubRef| {
            subs.iter()
                .position(|s| s.key.name == wanted.name && s.key.hash == wanted.hash)
        };
        let may = |what| lobby.may(what);
        let modes = abyssal_net::GAME_MODES
            .iter()
            .map(|m| ui::LobbyMode {
                votes: votes(&lobby.votes.modes, m),
                ..ui::LobbyMode::new(m)
            })
            .collect();
        LobbyData {
            server: ui::ServerView {
                name: s.text(Setting::ServerName).to_owned(),
                message: s.text(Setting::ServerMessageText).to_owned(),
                play_style: PLAY_STYLES
                    .get(usize::from(lobby.summary.play_style))
                    .copied()
                    .unwrap_or(PlayStyle::Casual),
                public: lobby.summary.public,
                tags: ui::ServerTags {
                    karma: s.on(Setting::KarmaEnabled),
                    traitors: lobby.traitor_probability > 0.0,
                    voip: s.on(Setting::VoiceChatEnabled),
                    friendly_fire: s.on(Setting::AllowFriendlyFire),
                    modded: false,
                },
                favorite: false,
            },
            background: None,
            modes,
            selected_mode: usize::from(lobby.mode),
            selected_sub: chosen(&lobby.sub),
            selected_enemy_sub: lobby.enemy_sub.as_ref().and_then(chosen),
            selected_shuttle: chosen(&lobby.shuttle),
            subs,
            starting_money: 0,
            mission_types: { link.mission_types().iter() }
                .map(|t| ui::LobbyMissionType {
                    identifier: t.identifier.clone(),
                    coop: t.coop,
                    pvp: t.pvp,
                    accent: None,
                    selected: { lobby.mission_types.iter() }
                        .any(|m| m.eq_ignore_ascii_case(&t.identifier)),
                })
                .collect(),
            outposts: { link.outposts_to_choose(text).into_iter() }
                .map(|(identifier, name)| ui::Choice { identifier, name })
                .collect(),
            settings: settings_view(lobby),
            perks: perks_view(link),
            clients: lobby
                .clients
                .iter()
                .map(|c| (c, rights_of(lobby, c.session_id)))
                .map(|(c, (flags, commands))| ui::LobbyClient {
                    id: c.session_id,
                    name: c.name.clone(),
                    job: Some(c.preferred_job.clone()).filter(|j| !j.is_empty()),
                    team: team_view(c.preferred_team),
                    volume: link.voice.volume(c.session_id),
                    muted: if link.voice.is_muted(c.session_id) {
                        ui::Muted::Locally
                    } else if c.muted {
                        ui::Muted::Globally
                    } else {
                        ui::Muted::No
                    },
                    karma: None,
                    ping: lobby.pings.get(&c.session_id).map(|p| u32::from(*p)),
                    in_game: c.in_game,
                    owner: c.is_owner,
                    me: c.session_id == lobby.my_session_id,
                    ready: false,
                    spectating: false,
                    downloading: c.is_downloading,
                    can_be_kicked: can_be_kicked(c.is_owner, flags),
                    flags,
                    commands,
                })
                .collect(),
            team_sizes: lobby.team_sizes.map(i32::from),
            chat: self.lines.clone(),
            me: ui::MyCharacter {
                ready: self.ready,
                kept: kept_view(link, text).map(Box::new),
                ..my_character(me)
            },
            may: ui::LobbyPermissions {
                select_sub: may(permission::SELECT_SUB),
                select_mode: may(permission::SELECT_MODE),
                manage_settings: may(permission::MANAGE_SETTINGS),
                manage_round: may(permission::MANAGE_ROUND),
                kick: may(permission::KICK),
                ban: may(permission::BAN),
                unban: may(permission::UNBAN),
                manage_permissions: may(permission::MANAGE_PERMISSIONS),
                server_log: may(permission::SERVER_LOG),
            },
            owner: link.hosting(),
            round_running: lobby.round_running,
            campaign_running: link.session.campaign().is_some(),
            may_set_up: link.session.may_manage(permission::MANAGE_ROUND),
            saves: self.saves.clone(),
            transfer: transfer_view(link, text),
            microphone: match link.voice.microphone() {
                (VoiceMode::Disabled, _) => ui::Microphone::Disabled,
                (_, true) => ui::Microphone::Unavailable,
                _ => ui::Microphone::Enabled,
            },
            rights: Arc::clone(&self.rights),
            log: Arc::clone(&link.log),
        }
    }

    /// Carries out what the player has done. Returns the actions that are not the session's
    /// business.
    pub fn act(
        &mut self,
        link: &mut Link,
        online: &mut OnlineSettings,
        actions: Vec<LobbyAction>,
    ) -> Vec<LobbyAction> {
        let mut rest = Vec::new();
        for action in actions {
            let mut me = link.session.choices().clone();
            match action {
                LobbyAction::SelectSub { sub, enemy } => {
                    let role = if enemy {
                        SubRole::EnemySub
                    } else {
                        SubRole::Sub
                    };
                    let hash = sub.hash;
                    link.session
                        .command(&ServerCommand::SelectSub { role, hash });
                }
                LobbyAction::SelectShuttle(sub) => {
                    link.session.command(&ServerCommand::SelectSub {
                        role: SubRole::Shuttle,
                        hash: sub.hash,
                    });
                }
                LobbyAction::VoteSub(sub) => {
                    let check = link
                        .session
                        .subs()
                        .find(&abyssal_net::round_messages::SubRef {
                            name: sub.name,
                            hash: sub.hash.clone(),
                        });
                    link.session.vote(&ClientVote::Sub {
                        equality_check_val: check.map_or(0, |s| s.check_value),
                        hash: Some(sub.hash),
                    });
                }
                LobbyAction::SelectMode(mode) => {
                    if let Ok(mode) = u16::try_from(mode) {
                        link.session.command(&ServerCommand::SelectMode(mode));
                    }
                }
                LobbyAction::VoteMode(mode) => {
                    if let Some(mode) = abyssal_net::GAME_MODES.get(mode) {
                        link.session.vote(&ClientVote::Mode {
                            mode_identifier: (*mode).to_owned(),
                        });
                    }
                }
                LobbyAction::CancelTransfer => link.session.cancel_download(),
                LobbyAction::AddMissionType(kind) => {
                    link.session.change_settings(&SettingsChange {
                        add_mission_type: kind,
                        ..SettingsChange::default()
                    })
                }
                LobbyAction::RemoveMissionType(kind) => {
                    link.session.change_settings(&SettingsChange {
                        remove_mission_type: kind,
                        ..SettingsChange::default()
                    });
                }
                LobbyAction::Setting(setting) => {
                    let change = setting_change(&link.session.lobby().settings, setting);
                    link.session.change_settings(&change);
                }
                LobbyAction::Name(name) => me.name = name,
                LobbyAction::Appearance(looks) => take_appearance(&mut me.character, &looks),
                LobbyAction::Jobs(jobs) => take_jobs(&mut me.character, &jobs),
                LobbyAction::Team(team) => {
                    me.team = match team {
                        ui::Team::None => 0,
                        ui::Team::Team1 => 1,
                        ui::Team::Team2 => 2,
                    };
                }
                LobbyAction::Perks { team, perks } => {
                    let extras = link.session.lobby().summary.extras.as_ref();
                    let mut chosen = extras.map(|e| e.perks.clone()).unwrap_or_default();
                    if let Some(list) = chosen.get_mut(team) {
                        *list = perks;
                    }
                    link.session.choose_perks(&chosen);
                }
                LobbyAction::GiveUpCharacter => link.session.change_character(),
                LobbyAction::Spectate(on) => me.spectate = on,
                LobbyAction::Afk(on) => me.afk = on,
                LobbyAction::Ready(on) => {
                    self.ready = on;
                    link.session.vote(&ClientVote::StartRound(on));
                }
                LobbyAction::Chat { text, team } => {
                    let kind = if team {
                        ChatMessageType::Team
                    } else {
                        ChatMessageType::Default
                    };
                    link.session.say(&text, kind, ChatMode::None);
                }
                LobbyAction::StartRound => link.session.command(&ServerCommand::StartRound {
                    continue_campaign: link.session.campaign().is_some(),
                }),
                LobbyAction::NewCampaign {
                    name,
                    seed,
                    settings,
                } => {
                    let sub = link.session.lobby().sub.clone();
                    let new = NewCampaign {
                        names: NewCampaignNames {
                            save: name,
                            seed,
                            submarine: sub.name,
                            hash: sub.hash,
                        },
                        rules: rules_of(&settings),
                    };
                    let setup = CampaignSetup::New(Box::new(new));
                    link.session.begin_campaign(&setup);
                }
                LobbyAction::LoadCampaign { path, backup } => {
                    let setup = CampaignSetup::Load { path, backup };
                    link.session.begin_campaign(&setup);
                }
                LobbyAction::RequestBackups(path) => link.session.request_backups(&path),
                LobbyAction::QuitCampaign => link.session.command(&ServerCommand::EndRound {
                    save: false,
                    quit_campaign: !link.session.lobby().round_running,
                }),
                LobbyAction::EndRound => link.end_round(),
                LobbyAction::JoinRound => link.session.join_round(),
                LobbyAction::Kick { client, reason } => {
                    if let Some(name) = name_of(link, client) {
                        link.session.command(&ServerCommand::Kick { name, reason });
                    }
                }
                LobbyAction::Ban {
                    client,
                    reason,
                    duration,
                } => {
                    if let Some(name) = name_of(link, client) {
                        let hours = duration.map_or(0, |d| d.days * 24 + d.hours);
                        link.session.command(&ServerCommand::Ban {
                            name,
                            reason,
                            seconds: f64::from(hours) * 3600.0,
                        });
                    }
                }
                LobbyAction::Mute { client, muted } => link.voice.mute(client, muted),
                LobbyAction::Volume { client, volume } => link.voice.set_volume(client, volume),
                LobbyAction::VoteKick(client) => {
                    link.session.vote(&ClientVote::Kick { session_id: client });
                }
                LobbyAction::SetRights {
                    client,
                    flags,
                    commands,
                } => {
                    let block = abyssal_net::lobby::LobbyPermissions {
                        session_id: client,
                        permissions: flags,
                        console_commands: commands,
                    };
                    link.session.command(&ServerCommand::SetRights(block));
                }
                other => rest.push(other),
            }
            if me != *link.session.choices() {
                remember(online, &me);
                link.session.set_choices(me);
            }
        }
        rest
    }

    /// The round is over or begins: nobody is ready for the next one yet.
    pub fn reset_ready(&mut self) {
        self.ready = false;
    }
}

/// What the player has chosen, as the screens show it.
#[must_use]
pub fn my_character(me: &MyChoices) -> ui::MyCharacter {
    let jobs = me.character.jobs.iter();
    ui::MyCharacter {
        name: me.name.clone(),
        appearance: appearance_view(&me.character),
        jobs: jobs
            .map(|j| ui::JobChoice {
                identifier: j.job.clone(),
                variant: usize::from(j.variant),
            })
            .collect(),
        team: match me.team {
            1 => ui::Team::Team1,
            2 => ui::Team::Team2,
            _ => ui::Team::None,
        },
        spectate: me.spectate,
        afk: me.afk,
        ready: false,
        changes_pending: false,
        kept: None,
    }
}

/// Takes over who the player wants to be.
pub fn take_character(me: &mut MyChoices, new: &ui::MyCharacter) {
    me.name.clone_from(&new.name);
    take_appearance(&mut me.character, &new.appearance);
    take_jobs(&mut me.character, &new.jobs);
}

fn take_jobs(c: &mut NetCharacterInfo, jobs: &[ui::JobChoice]) {
    let job = |j: &ui::JobChoice| JobPreference {
        job: j.identifier.clone(),
        variant: u8::try_from(j.variant).unwrap_or(0),
    };
    c.jobs = jobs.iter().map(job).collect();
}

/// The character this player has in the campaign (`net-campaign.md` §14.4).
fn kept_view(link: &Link, text: &dyn Fn(&str) -> Option<String>) -> Option<ui::KeptCharacter> {
    let own = link.session.campaign()?.own_character()?;
    let content = link.content();
    let info = info_of_state(content, HUMAN, own);
    let named = |key: String, id: &str| text(&key).unwrap_or_else(|| id.to_owned());
    let job = info.job.as_ref();
    let skills = job.map(|j| {
        let known = j.skills.iter();
        known
            .filter(|s| !content.crew.skill_settings.is_outpost_skill(&s.identifier))
            .map(|s| {
                (
                    named(format!("SkillName.{}", s.identifier), &s.identifier),
                    s.level,
                )
            })
            .collect()
    });
    let [forever, ironman] = link.session.permadeath();
    Some(ui::KeptCharacter {
        name: info.name.clone(),
        head: info.head.as_ref().map(|h| h.choice),
        job: job.map_or_else(String::new, |j| {
            named(format!("JobName.{}", j.identifier()), j.identifier())
        }),
        skills: skills.unwrap_or_default(),
        dead: own.permanently_dead.then_some(ironman),
        replaceable: !forever,
    })
}

fn name_of(link: &Link, client: u8) -> Option<String> {
    let clients = &link.session.lobby().clients;
    let found = clients.iter().find(|c| c.session_id == client);
    found.map(|c| c.name.clone())
}

fn team_view(team: CharacterTeamType) -> ui::Team {
    match team {
        CharacterTeamType::Team1 => ui::Team::Team1,
        CharacterTeamType::Team2 => ui::Team::Team2,
        _ => ui::Team::None,
    }
}

fn opaque(c: [u8; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

fn appearance_view(c: &NetCharacterInfo) -> ui::Appearance {
    ui::Appearance {
        tags: c.head_tags.clone(),
        hair: i32::from(c.hair),
        beard: i32::from(c.beard),
        moustache: i32::from(c.moustache),
        face_attachment: i32::from(c.face_attachment),
        hair_color: opaque(c.hair_color),
        facial_hair_color: opaque(c.facial_hair_color),
        skin_color: opaque(c.skin_color),
    }
}

/// Takes over what the player has chosen to look like.
pub fn take_appearance(c: &mut NetCharacterInfo, looks: &ui::Appearance) {
    let index = |i: i32| u8::try_from(i).unwrap_or(0);
    let rgb = |c: [u8; 4]| [c[0], c[1], c[2]];
    c.head_tags.clone_from(&looks.tags);
    c.hair = index(looks.hair);
    c.beard = index(looks.beard);
    c.moustache = index(looks.moustache);
    c.face_attachment = index(looks.face_attachment);
    c.hair_color = rgb(looks.hair_color);
    c.facial_hair_color = rgb(looks.facial_hair_color);
    c.skin_color = rgb(looks.skin_color);
}

/// The file that is coming (`net-lobby-screen.md` §10).
fn transfer_view(link: &Link, text: &dyn Fn(&str) -> Option<String>) -> Option<ui::FileTransfer> {
    let (name, have, size) = link.session.download()?;
    let title = text("DownloadingFile").unwrap_or_else(|| "[filename]".to_owned());
    Some(ui::FileTransfer {
        title: title.replace("[filename]", name),
        progress_text: transfer_text(have, size),
        progress: (have as f32 / size.max(1) as f32).min(1.0),
    })
}

/// What stands on the bar of a transfer.
#[must_use]
pub fn transfer_text(have: usize, size: usize) -> String {
    format!("{} / {}", readable_size(have), readable_size(size))
}

/// A size in the largest unit of which there is at least one.
fn readable_size(bytes: usize) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    let number = format!("{size:.1}");
    format!("{} {}", number.trim_end_matches(".0"), UNITS[unit])
}

/// The perks chosen on the server, and whether this player may choose others (`net-pvp.md` §5).
fn perks_view(link: &Link) -> ui::PerksView {
    let lobby = link.session.lobby();
    let duel = usize::from(lobby.mode) == abyssal_net::duel::MODE;
    let mine = link.session.choices().team;
    let may_choose = lobby.may(permission::MANAGE_SETTINGS)
        || (!duel || mine != 0)
            && !lobby.clients.iter().any(|c| {
                c.session_id != lobby.my_session_id
                    && (!duel || c.preferred_team as u8 == mine)
                    && rights_of(lobby, c.session_id).0 & permission::MANAGE_SETTINGS != 0
            });
    ui::PerksView {
        chosen: { lobby.summary.extras.as_ref() }
            .map(|e| e.perks.clone())
            .unwrap_or_default(),
        allowance: lobby.settings.int(Setting::DisembarkPointAllowance),
        may_choose,
        useless: link.perks_are_useless(),
    }
}

fn settings_view(lobby: &abyssal_net::client_session::Lobby) -> ui::LobbySettings {
    let s = &lobby.settings;
    ui::LobbySettings {
        level_seed: lobby.level_seed.clone(),
        difficulty: lobby.difficulty,
        biome: s.text(Setting::Biome).to_owned(),
        outpost: s.text(Setting::SelectedOutpostName).to_owned(),
        bot_count: lobby.bots,
        bot_spawn_mode: if lobby.bots_fill {
            ui::BotSpawnMode::Fill
        } else {
            ui::BotSpawnMode::Normal
        },
        traitor_probability: lobby.traitor_probability,
        traitor_danger: u8::try_from(lobby.traitor_danger).unwrap_or(1),
        traitors_min_players: u8::try_from(s.int(Setting::TraitorsMinPlayerCount)).unwrap_or(1),
        respawn_mode: ui::RespawnMode::ALL
            .into_iter()
            .find(|m| s.is(Setting::RespawnMode, m.name()))
            .unwrap_or_default(),
        use_shuttle: lobby.using_shuttle,
        respawn_interval: s.number(Setting::RespawnInterval),
        min_respawn_ratio: s.number(Setting::MinRespawnRatio),
        max_transport_time: s.number(Setting::MaxTransportTime),
        skill_loss_on_death: s.number(Setting::SkillLossPercentageOnDeath),
        skill_loss_on_respawn: s.number(Setting::SkillLossPercentageOnImmediateRespawn),
        replace_cost: s.number(Setting::ReplaceCostPercentage),
        allow_bot_takeover: s.on(Setting::AllowBotTakeoverOnPermadeath),
        ironman: s.on(Setting::IronmanMode),
        auto_restart: lobby.auto_restart.is_some(),
        restart_countdown: lobby.auto_restart.unwrap_or(0.0),
        vote_subs: lobby.sub_voting,
        vote_modes: lobby.mode_voting,
        allow_spectating: lobby.allow_spectating,
        allow_afk: lobby.allow_afk,
        allow_vote_kick: s.on(Setting::AllowVoteKick),
        pvp_win_score: s.int(Setting::WinScorePvP),
        pvp_stun_resist: s.number(Setting::PvPStunResist),
        pvp_track_opponent: s.on(Setting::TrackOpponentInPvP),
        pvp_spawn_monsters: s.on(Setting::PvPSpawnMonsters),
        pvp_spawn_wrecks: s.on(Setting::PvPSpawnWrecks),
        pvp_players_choose: s.is(Setting::PvpTeamSelectionMode, "PlayerChoice"),
        pvp_balance_threshold: s.int(Setting::PvpAutoBalanceThreshold),
    }
}

/// The message for a changed setting.
fn setting_change(now: &ServerSettings, setting: LobbySetting) -> SettingsChange {
    use LobbySetting as L;
    let text = |t: &str| Value::Text(t.to_owned());
    let (which, value) = match setting {
        L::LevelSeed(seed) => {
            return SettingsChange {
                level_seed: Some(seed),
                ..SettingsChange::default()
            };
        }
        L::TraitorDangerStep(step) => {
            return SettingsChange {
                traitor_danger: i8::try_from(step.signum()).unwrap_or(0),
                ..SettingsChange::default()
            };
        }
        L::Difficulty(v) => (Setting::SelectedLevelDifficulty, Value::Float(v)),
        L::Biome(v) => (Setting::Biome, Value::Text(v)),
        L::Outpost(v) => (Setting::SelectedOutpostName, Value::Text(v)),
        L::BotCount(v) => (Setting::BotCount, Value::Int(i32::from(v))),
        L::BotSpawnMode(v) => (
            Setting::BotSpawnMode,
            text(match v {
                ui::BotSpawnMode::Normal => "Normal",
                ui::BotSpawnMode::Fill => "Fill",
            }),
        ),
        L::TraitorProbability(v) => (Setting::TraitorProbability, Value::Float(v)),
        L::TraitorsMinPlayers(v) => (Setting::TraitorsMinPlayerCount, Value::Int(i32::from(v))),
        L::RespawnMode(v) => (Setting::RespawnMode, text(v.name())),
        L::UseShuttle(v) => (Setting::UseRespawnShuttle, Value::Bool(v)),
        L::RespawnInterval(v) => (Setting::RespawnInterval, Value::Float(v)),
        L::MinRespawnRatio(v) => (Setting::MinRespawnRatio, Value::Float(v)),
        L::MaxTransportTime(v) => (Setting::MaxTransportTime, Value::Float(v)),
        L::SkillLossOnDeath(v) => (Setting::SkillLossPercentageOnDeath, Value::Float(v)),
        L::SkillLossOnRespawn(v) => (
            Setting::SkillLossPercentageOnImmediateRespawn,
            Value::Float(v),
        ),
        L::ReplaceCost(v) => (Setting::ReplaceCostPercentage, Value::Float(v)),
        L::AllowBotTakeover(v) => (Setting::AllowBotTakeoverOnPermadeath, Value::Bool(v)),
        L::Ironman(v) => (Setting::IronmanMode, Value::Bool(v)),
        L::AutoRestart(v) => (Setting::AutoRestart, Value::Bool(v)),
        L::PvpWinScore(v) => (Setting::WinScorePvP, Value::Int(v)),
        L::PvpStunResist(v) => (Setting::PvPStunResist, Value::Float(v)),
        L::PvpTrackOpponent(v) => (Setting::TrackOpponentInPvP, Value::Bool(v)),
        L::PvpSpawnMonsters(v) => (Setting::PvPSpawnMonsters, Value::Bool(v)),
        L::PvpSpawnWrecks(v) => (Setting::PvPSpawnWrecks, Value::Bool(v)),
    };
    let mut wanted = now.clone();
    if !wanted.set(which, value) {
        tracing::warn!("a wrong value for {}", which.name());
    }
    SettingsChange {
        properties: wanted.properties(std::iter::once(which)),
        ..SettingsChange::default()
    }
}

/// The colour of a kind of message (`chat.md` §2).
fn line_color(kind: ChatMessageType) -> [u8; 4] {
    use abyssal_sim::sim::crew::chat::ChatKind as K;
    match kind {
        ChatMessageType::Error => K::Error,
        ChatMessageType::Dead => K::Dead,
        ChatMessageType::Server => K::Server,
        ChatMessageType::Radio => K::Radio,
        ChatMessageType::Private => K::Private,
        _ => K::Default,
    }
    .color()
}
