// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The session of a multiplayer campaign: a server creates or loads it, a
//! client gets it as the bytes of the server's save.
//!
//! Rules: `docs/specs/net-campaign.md` §13.2, §13.4, §15.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::CampaignSettings;
use abyssal_core::random::MtRandom;
use abyssal_formats::save::archive::SaveArchive;
use abyssal_formats::save::character_data_path;
use abyssal_formats::save::session::{
    Campaign, CampaignKind, CharacterData, MAX_MONEY, OwnedSub, PlayerRecord, Session,
    SettingsRecord, Wallet,
};
use abyssal_formats::save::write::{WriteOptions, write_characters, write_multiplayer_save};

use super::{GameSession, create_folder, data, starting_map, starting_sub};
use crate::flow::BuildError;
use crate::map::GenerationMode;
use crate::round::RoundContent;

/// What a server begins a campaign with.
#[derive(Debug, Clone, PartialEq)]
pub struct MultiplayerSetup {
    /// The submarine file.
    pub sub: PathBuf,
    /// Where the campaign is saved.
    pub save_path: PathBuf,
    /// The seed of the map.
    pub seed: String,
    /// The campaign settings.
    pub settings: CampaignSettings,
    /// The bank's salary in percent, the default of everybody who joins.
    pub salary: i32,
}

/// The save of a multiplayer campaign as it was at one moment. Packing and
/// writing it takes a while, so that happens on a thread of its own.
#[derive(Debug, Clone)]
pub struct MultiplayerSave {
    archive: SaveArchive,
    players: Box<CharacterData>,
    path: PathBuf,
}

/// A save that has been packed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackedSave {
    /// Its bytes, for the clients.
    pub bytes: Arc<[u8]>,
    /// Why the file could not be written, if so.
    pub trouble: Option<String>,
}

impl MultiplayerSave {
    /// Packs the save and writes it, with the players' characters beside it
    /// and a backup of what was there.
    pub fn write(self) -> Result<PackedSave, String> {
        let bytes = self.archive.to_bytes().map_err(|e| e.to_string())?;
        let written = create_folder(&self.path).and_then(|()| {
            let players = self.players.to_bytes();
            write_multiplayer_save(&self.path, &bytes, &players, WriteOptions::default())
                .map_err(|e| e.to_string())
        });
        Ok(PackedSave {
            bytes: bytes.into(),
            trouble: written.err(),
        })
    }
}

/// Puts one player's character into the file beside `save`, in place of an older one of the same
/// player; the others stay as they are (`net-campaign.md` §14.3, ironman mode).
pub fn write_character(save: &Path, record: &PlayerRecord) -> Result<(), String> {
    let path = character_data_path(save);
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (mut all, issues) = CharacterData::parse(&bytes).map_err(|e| e.to_string())?;
    for issue in issues {
        tracing::warn!("{}: {issue}", path.display());
    }
    all.set(record.clone());
    write_characters(save, &all.to_bytes()).map_err(|e| e.to_string())
}

impl GameSession {
    /// Everything a save of the campaign needs, as it is now. `now` is the
    /// save time (Unix seconds).
    pub fn save_later(&mut self, content: &RoundContent, now: i64) -> MultiplayerSave {
        self.prepare_for_save(content, now);
        self.saved(false);
        MultiplayerSave {
            archive: self.archive.clone(),
            players: self.players.clone().unwrap_or_default(),
            path: self.save_path.clone(),
        }
    }

    /// Creates a campaign on a server. Nobody is in it yet.
    pub fn new_multiplayer(
        setup: MultiplayerSetup,
        content: &RoundContent,
        unsynced_seed: u32,
    ) -> Result<Self, BuildError> {
        // Neither is sent by the client who sets the campaign up.
        let settings = CampaignSettings {
            preset_name: String::new(),
            tutorial_enabled: false,
            ..setup.settings
        };
        let (entry, price) = starting_sub(&setup.sub)?;
        let mut unsynced = MtRandom::from_u32(unsynced_seed);
        let generated = starting_map(
            &setup.seed,
            &settings,
            content,
            GenerationMode::DedicatedServer,
            &mut unsynced,
        )?;
        // Unlike in single player the submarine is paid for in any case.
        let money = content.presets.initial_money(&settings);
        let balance = money.saturating_sub(price).clamp(0, MAX_MONEY);
        let campaign = Campaign {
            settings: SettingsRecord {
                settings,
                ..SettingsRecord::default()
            },
            wallet: Wallet {
                balance,
                reward_distribution: setup.salary,
                ..Wallet::default()
            },
            ..Campaign::multiplayer()
        };
        let mut session = Session::new();
        session.is_multiplayer = true;
        session.submarine.clone_from(&entry.name);
        session.map_seed = Some(setup.seed);
        session
            .content_packages
            .clone_from(&content.content_packages);
        session.owned_submarines = vec![OwnedSub {
            name: entry.name.clone(),
            ..OwnedSub::default()
        }];
        session.campaign = Some(campaign);
        let archive = SaveArchive {
            session,
            subs: vec![entry],
            other: Vec::new(),
        };
        let mut created = Self::created(archive, setup.save_path, generated, unsynced, content);
        created.players = Some(Box::default());
        Ok(created)
    }

    /// Loads a campaign on a server: `load` is read, later saves go to
    /// `save`. The players' characters come from the file beside `load`;
    /// without it the campaign goes on, but nobody has a character.
    pub fn load_multiplayer(
        load: &Path,
        save: &Path,
        content: &RoundContent,
        unsynced_seed: u32,
    ) -> Result<Self, BuildError> {
        let (archive, issues) = SaveArchive::read_file(load)
            .map_err(|e| data(format!("loading save \"{}\" failed: {e}", load.display())))?;
        for issue in &issues {
            tracing::warn!("save: {issue}");
        }
        must_be_multiplayer(&archive)?;
        let mut session = Self::from_archive(
            archive,
            (load, save),
            content,
            GenerationMode::DedicatedServer,
            unsynced_seed,
        )?;
        let path = character_data_path(load);
        let players = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| CharacterData::parse(&bytes).map_err(|e| e.to_string()));
        session.players = Some(match players {
            Ok((players, _)) => Box::new(players),
            Err(e) => {
                tracing::error!("the players' characters {}: {e}", path.display());
                Box::default()
            }
        });
        Ok(session)
    }

    /// The campaign a client plays along, from the bytes its server has
    /// sent. It has no path: a client never saves it.
    pub fn from_server(
        bytes: &[u8],
        content: &RoundContent,
        unsynced_seed: u32,
    ) -> Result<Self, BuildError> {
        let (archive, issues) = SaveArchive::read_download(bytes)
            .map_err(|e| data(format!("the server's save cannot be read: {e}")))?;
        for issue in &issues {
            tracing::warn!("the server's save: {issue}");
        }
        must_be_multiplayer(&archive)?;
        let nowhere = Path::new("");
        Self::from_archive(
            archive,
            (nowhere, nowhere),
            content,
            GenerationMode::Client,
            unsynced_seed,
        )
    }

    /// Whether several players play this campaign.
    #[must_use]
    pub fn is_multiplayer(&self) -> bool {
        self.campaign()
            .is_some_and(|c| c.kind == CampaignKind::MultiPlayer)
    }

    /// The bytes of the save as the campaign is now, for the file and for
    /// the clients. `now` is the save time (Unix seconds).
    pub fn pack(&mut self, content: &RoundContent, now: i64) -> Result<Vec<u8>, BuildError> {
        self.prepare_for_save(content, now);
        self.archive.to_bytes().map_err(data)
    }

    /// Writes what [`Self::pack`] has made, with the players' characters
    /// beside it, and a backup of what was there.
    pub fn write_packed(&mut self, bytes: &[u8]) -> Result<(), BuildError> {
        create_folder(&self.save_path).map_err(BuildError::Io)?;
        let players = self.players.as_deref().cloned().unwrap_or_default();
        write_multiplayer_save(
            &self.save_path,
            bytes,
            &players.to_bytes(),
            WriteOptions::default(),
        )
        .map_err(|e| BuildError::Io(e.to_string()))?;
        self.saved(false);
        Ok(())
    }
}

fn must_be_multiplayer(archive: &SaveArchive) -> Result<(), BuildError> {
    let kind = archive.session.campaign.as_ref().map(|c| c.kind);
    if kind == Some(CampaignKind::MultiPlayer) {
        Ok(())
    } else {
        Err(data("the save has no multiplayer campaign"))
    }
}

#[cfg(test)]
#[path = "multiplayer_tests.rs"]
mod tests;
