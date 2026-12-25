// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The game session: created for a new campaign or loaded from a save,
//! owned by exactly one party at a time (the flow, a build job or the live
//! round), and written back as a save. What a multiplayer campaign does
//! differently is in [`multiplayer`].
//!
//! Rules: `docs/specs/round-flow.md` §1–§3, §10, §13.2;
//! `docs/specs/save-format.md` §7, §8, §12; `docs/specs/campaign-setup.md`
//! §7.2; ADR 0021 §3.
//!
//! The session keeps the whole loaded save model ([`SaveArchive`]):
//! everything Abyssal does not model yet (factions, cargo, upgrades, event
//! history, unknown elements and entries) is written back unchanged. The
//! campaign map is the live model of `crate::map`, written into the
//! archive when saving.

pub mod multiplayer;

use std::path::{Path, PathBuf};

use abyssal_config::CampaignSettings;
use abyssal_content::characters::appearance::HeadChoice;
use abyssal_content::jobs::InfoIdCounter;
use abyssal_core::random::MtRandom;
use abyssal_formats::save::archive::{SaveArchive, SubEntry};
use abyssal_formats::save::session::{
    Campaign, CampaignKind, CharacterData, MAX_MONEY, OwnedSub, Session, SettingsRecord, Wallet,
};
use abyssal_formats::save::write::{WriteOptions, gzip, write_multiplayer_save};

use crate::flow::{BuildError, SavePayload, SaveRequest};
use crate::map::drawing::MapMemory;
use crate::map::save::LoadOptions;
use crate::map::{
    CampaignMap, Generated, GenerationMode, GenerationOptions, StoreTexts, WorldHostility, generate,
};
use crate::round::RoundContent;
use crate::round::crew::{create_info, random_variant};

/// What the New Game panel hands over (`campaign-setup.md` §7.2).
#[derive(Debug, Clone, PartialEq)]
pub struct NewCampaignSetup {
    /// The submarine file.
    pub sub: PathBuf,
    /// The numbered save path *P*.
    pub save_path: PathBuf,
    /// The seed text (may be empty, `campaign-map.md` §2.6).
    pub seed: String,
    /// The campaign settings.
    pub settings: CampaignSettings,
    /// The crew in column order: job identifier and name.
    pub crew: Vec<(String, String)>,
    /// The panel's choices for `crew`, same order (`campaign-setup.md`
    /// §6.4): job variant and head. Missing entries are rolled when the
    /// first round starts.
    pub appearance: Vec<MemberAppearance>,
}

/// What the New Game panel chose for a crew member besides job and name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemberAppearance {
    /// The job variant (item set).
    pub variant: i32,
    /// Head preset, attachments and colours (`None`: rolled).
    pub head: Option<HeadChoice>,
}

/// A crew member of a new campaign that has no record yet: its info is
/// created when the first round starts, right before the on-load save
/// (round-flow §5.4 step 3c).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMember {
    /// Job identifier.
    pub job: String,
    /// The name the player kept or typed.
    pub name: String,
    /// The job variant chosen in the panel (`None`: rolled).
    pub variant: Option<i32>,
    /// The head chosen in the panel (`None`: rolled).
    pub head: Option<HeadChoice>,
}

/// The running campaign (round-flow §1).
#[derive(Debug, Clone)]
pub struct GameSession {
    /// Load path *L* (a backup when loaded from one).
    pub load_path: PathBuf,
    /// Save path *P*.
    pub save_path: PathBuf,
    /// The save model: session document, submarine entries, other entries.
    pub archive: SaveArchive,
    /// The campaign map.
    pub map: CampaignMap,
    /// The synced (server-and-client) stream, as map generation or loading
    /// left it (`random.md` §3).
    pub synced: MtRandom,
    /// The client-only stream.
    pub unsynced: MtRandom,
    /// Created in this session and before its first level transition.
    pub first_round: bool,
    /// The on-load save was written (or the session was loaded).
    pub saved_on_start: bool,
    /// New crew members without records yet (new campaign).
    pub pending_crew: Vec<NewMember>,
    /// Info ids handed out so far (`character-info.md` §5.7).
    pub info_ids: InfoIdCounter,
    /// Store crates, purchases and sales (`store.md` §5–§7); written into
    /// the campaign's `cargo` element when saving.
    pub trade: crate::store::Trade,
    /// The level the next round loads, set by a level transition
    /// (round-flow §8; the original's `NextLevel`). `None` = the initial
    /// level of §4.
    pub next_round: Option<NextRound>,
    /// What bots left in the outpost came aboard: the next round says so.
    pub items_relocated: bool,
    /// The level data of the round that runs or ran last (`map` save:
    /// `currentlocationconnection`, root `nextleveltype`).
    pub round_level: Option<crate::map::LevelData>,
    /// The summary of the round that just ended, shown over the next round
    /// until closed (round-flow §11 step 3).
    pub pending_summary: Option<crate::campaign::RoundSummary>,
    /// The outpost services between saves: candidates for hire.
    pub services: crate::services::Services,
    /// What the map screen keeps while the session lives.
    pub map_memory: MapMemory,
    /// The campaign's part of Home & Harbor; `None` without the DLC.
    pub home_harbor: Option<Box<crate::home_harbor::Progress>>,
    /// The players' characters, saved beside the save. Only the server of a
    /// multiplayer campaign has them.
    pub players: Option<Box<CharacterData>>,
    /// The experience of dead characters for the next ones of their players
    /// (`net-campaign.md` §14.3). Never saved, as in the original.
    pub kept_experience: Vec<crate::campaign::death::KeptExperience>,
}

/// The next round's level (round-flow §7.5 "Load a new level").
#[derive(Debug, Clone, PartialEq)]
pub struct NextRound {
    /// The level data.
    pub data: crate::map::LevelData,
    /// Mirror flag, computed before the transition changed the location.
    pub mirror: bool,
}

fn data(e: impl std::fmt::Display) -> BuildError {
    BuildError::Data(e.to_string())
}

/// The map's hostility and its level difficulty multiplier `m`
/// (`campaign-map.md` §2.6): the `LevelDifficultyMultiplier` definition,
/// missing → an error and 1.
fn hostility(settings: &CampaignSettings, content: &RoundContent) -> (WorldHostility, f32) {
    use abyssal_config::campaign::WorldHostility as H;
    let h = settings.world_hostility;
    let m = match content
        .presets
        .definition("LevelDifficultyMultiplier", h.name())
    {
        Some(v) => v as f32,
        None => {
            tracing::error!(
                "campaign settings: no LevelDifficultyMultiplier value for {:?}; using 1",
                h.name()
            );
            1.0
        }
    };
    let w = match h {
        H::Low => WorldHostility::Low,
        H::Medium => WorldHostility::Medium,
        H::High => WorldHostility::High,
        H::Hellish => WorldHostility::Hellish,
    };
    (w, m)
}

/// Whether radiation spreads over the map: never with Home & Harbor.
fn radiation(settings: &CampaignSettings, content: &RoundContent) -> bool {
    settings.radiation_enabled && !content.map.home_harbor.is_on()
}

/// The submarine a campaign begins with, as the save's entry, and its price
/// (round-flow §2 step 1).
fn starting_sub(sub: &Path) -> Result<(SubEntry, i32), BuildError> {
    // Step 1: "copy" the sub. Abyssal keeps no temp folder
    // (save-format §12.9): the file's bytes become the save's entry.
    let bytes = std::fs::read(sub).map_err(|e| {
        BuildError::Io(format!(
            "copying the submarine \"{}\" failed: {e}",
            sub.display()
        ))
    })?;
    let (_, compressed) = abyssal_formats::sub_file::effective_path(sub)
        .ok_or_else(|| data(format!("not a submarine file: {}", sub.display())))?;
    let doc =
        abyssal_formats::sub_file::parse_submarine_bytes(sub, &bytes, compressed).map_err(data)?;
    let info = abyssal_formats::sub_info::SubInfo::from_root(sub, &doc.root);
    if doc.root.children.is_empty() {
        return Err(data(format!(
            "the submarine \"{}\" is empty",
            sub.display()
        )));
    }
    let name = info.name.clone();
    let entry = SubEntry {
        name: name.clone(),
        entry_name: format!("{name}.sub"),
        data: if compressed { bytes } else { gzip(&bytes) },
    };
    Ok((entry, info.price))
}

/// The map a campaign begins with (round-flow §2 step 2d.4).
fn starting_map(
    seed: &str,
    settings: &CampaignSettings,
    content: &RoundContent,
    mode: GenerationMode,
    unsynced: &mut MtRandom,
) -> Result<Generated, BuildError> {
    let (world_hostility, m) = hostility(settings, content);
    let opts = GenerationOptions {
        seed: seed.to_owned(),
        level_difficulty_multiplier: m,
        world_hostility,
        tutorial_enabled: settings.tutorial_enabled,
        radiation_enabled: radiation(settings, content),
        campaign_endings: 0,
        single_player: mode == GenerationMode::Client,
        mode,
    };
    let texts = StoreTexts {
        english: &content.texts.english,
        current: &content.texts.current,
    };
    let mut generated = generate(&content.map, &texts, &opts, unsynced).map_err(data)?;
    // `campaign-map.md` §6.1 step 8: the start location's stores.
    let stores = crate::store::campaign::content_of(content);
    crate::store::campaign::ensure_current(&mut generated.map, &stores, unsynced);
    Ok(generated)
}

impl GameSession {
    /// Loads a single-player campaign save (round-flow §3, `save-format.md`
    /// §7): `load` is read, later saves go to `save`.
    pub fn load(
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
        if archive.session.is_multiplayer {
            return Err(data(format!(
                "\"{}\" is a multiplayer save",
                load.display()
            )));
        }
        let kind = archive.session.campaign.as_ref().map(|c| c.kind);
        if kind != Some(CampaignKind::SinglePlayer) {
            return Err(data(format!(
                "\"{}\" has no single-player campaign",
                load.display()
            )));
        }
        Self::from_archive(
            archive,
            (load, save),
            content,
            GenerationMode::Client,
            unsynced_seed,
        )
    }

    /// The session of a save that has been read. `paths`: *L* and *P*.
    fn from_archive(
        mut archive: SaveArchive,
        paths: (&Path, &Path),
        content: &RoundContent,
        mode: GenerationMode,
        unsynced_seed: u32,
    ) -> Result<Self, BuildError> {
        let Some(campaign) = &archive.session.campaign else {
            return Err(data("the save has no campaign"));
        };
        // §3 step 3g: no map → the load fails.
        if campaign.map.slot.is_none() {
            return Err(data(
                "failed to load the campaign save file (older, incompatible version)",
            ));
        }
        let settings = &campaign.settings.settings;
        let (_, m) = hostility(settings, content);
        let opts = LoadOptions {
            radiation_enabled: radiation(settings, content),
            mode,
            level_difficulty_multiplier: m,
        };
        let mut unsynced = MtRandom::from_u32(unsynced_seed);
        let texts = StoreTexts {
            english: &content.texts.english,
            current: &content.texts.current,
        };
        let loaded = crate::map::save::load(
            &campaign.map.element,
            &content.map,
            &texts,
            &opts,
            &mut unsynced,
        )
        .map_err(data)?;
        let mut map = loaded.map;
        // Stores of the save (`store.md` §11) against the loaded content.
        // A save without stores at its current location (Abyssal's own
        // saves from before the stores existed) gets them now; saves of the
        // original always have them.
        let stores = crate::store::campaign::content_of(content);
        crate::store::campaign::ensure_current(&mut map, &stores, &mut unsynced);
        let trade = crate::store::Trade::from_cargo(&campaign.cargo);
        let home_harbor = archive.session.campaign.as_mut().and_then(|c| {
            let known = |id: &str| content.prefabs.item(id).is_some();
            crate::home_harbor::Progress::load(&content.map.home_harbor, &known, c, &map)
        });
        Ok(Self {
            home_harbor: home_harbor.map(Box::new),
            players: None,
            kept_experience: Vec::new(),
            load_path: paths.0.to_path_buf(),
            save_path: paths.1.to_path_buf(),
            trade,
            archive,
            map,
            synced: loaded.synced,
            map_memory: MapMemory::new(loaded.crack_lines),
            unsynced,
            first_round: false,
            saved_on_start: true,
            pending_crew: Vec::new(),
            info_ids: InfoIdCounter::default(),
            next_round: None,
            items_relocated: false,
            round_level: None,
            pending_summary: None,
            services: crate::services::Services::default(),
        })
    }

    /// Creates a new campaign (round-flow §2 steps 1–3).
    pub fn new_campaign(
        setup: NewCampaignSetup,
        content: &RoundContent,
        unsynced_seed: u32,
    ) -> Result<Self, BuildError> {
        let (entry, price) = starting_sub(&setup.sub)?;
        let name = entry.name.clone();
        // Step 2d.1: the wallet.
        let mut balance = content.presets.initial_money(&setup.settings);
        // Step 2d.4: the map.
        let mut unsynced = MtRandom::from_u32(unsynced_seed);
        let generated = starting_map(
            &setup.seed,
            &setup.settings,
            content,
            GenerationMode::Client,
            &mut unsynced,
        )?;
        // Step 2d.5: a default crew whose infos are discarded; only its
        // unsynced draws remain.
        let mut ids = InfoIdCounter::default();
        for job in &content.crew.jobs.jobs {
            for _ in 0..job.initial_count.max(0) {
                let variant = random_variant(job, &mut unsynced);
                let _ = create_info(
                    &content.characters,
                    &content.crew,
                    "human",
                    Some((std::sync::Arc::clone(job), variant)),
                    "",
                    &mut ids,
                    &mut unsynced,
                );
            }
        }
        // Step 2e: the sub price only if affordable, then the clamp.
        if price <= balance {
            balance -= price;
        }
        balance = balance.clamp(0, MAX_MONEY);
        let campaign = Campaign {
            settings: SettingsRecord {
                settings: setup.settings.clone(),
                ..SettingsRecord::default()
            },
            wallet: Wallet {
                balance,
                ..Wallet::default()
            },
            ..Campaign::default()
        };
        let mut session = Session::new();
        session.submarine = name.clone();
        session.map_seed = Some(setup.seed.clone());
        session.content_packages = content.content_packages.clone();
        session.owned_submarines = vec![OwnedSub {
            name,
            ..OwnedSub::default()
        }];
        session.campaign = Some(campaign);
        let archive = SaveArchive {
            session,
            subs: vec![entry],
            other: Vec::new(),
        };
        // Step 3: the setup's crew replaces the default crew.
        let pending_crew = setup
            .crew
            .into_iter()
            .enumerate()
            .map(|(i, (job, name))| {
                let chosen = setup.appearance.get(i);
                NewMember {
                    job,
                    name,
                    variant: chosen.map(|a| a.variant),
                    head: chosen.and_then(|a| a.head),
                }
            })
            .collect();
        let mut created = Self::created(archive, setup.save_path, generated, unsynced, content);
        created.pending_crew = pending_crew;
        created.info_ids = ids;
        Ok(created)
    }

    /// The session of a campaign that has just been created.
    fn created(
        archive: SaveArchive,
        save_path: PathBuf,
        generated: Generated,
        unsynced: MtRandom,
        content: &RoundContent,
    ) -> Self {
        let has_dlc = !content.map.home_harbor.resources.is_empty();
        Self {
            home_harbor: has_dlc.then(Box::default),
            players: None,
            kept_experience: Vec::new(),
            load_path: save_path.clone(),
            save_path,
            archive,
            map: generated.map,
            synced: generated.synced,
            map_memory: MapMemory::new(generated.crack_lines),
            unsynced,
            first_round: true,
            saved_on_start: false,
            pending_crew: Vec::new(),
            info_ids: InfoIdCounter::default(),
            trade: crate::store::Trade::default(),
            next_round: None,
            items_relocated: false,
            round_level: None,
            pending_summary: None,
            services: crate::services::Services::default(),
        }
    }

    /// The campaign element.
    pub fn campaign(&self) -> Option<&Campaign> {
        self.archive.session.campaign.as_ref()
    }

    /// The campaign element, mutably.
    pub fn campaign_mut(&mut self) -> Option<&mut Campaign> {
        self.archive.session.campaign.as_mut()
    }

    /// The campaign settings.
    pub fn settings(&self) -> CampaignSettings {
        self.campaign()
            .map(|c| c.settings.settings.clone())
            .unwrap_or_default()
    }

    /// The current submarine's entry.
    pub fn current_sub(&self) -> Option<&SubEntry> {
        let name = &self.archive.session.submarine;
        self.archive.subs.iter().find(|s| &s.name == name)
    }

    /// The game version that wrote the session document.
    pub fn saved_version(&self) -> abyssal_sim::submarine::Version {
        let text = self.archive.session.version.to_string();
        abyssal_sim::submarine::parse_version(&text).unwrap_or_default()
    }

    /// Brings the session document up to date for writing
    /// (`save-format.md` §5.1, §5.11): the map element and the root's list
    /// attributes. `now` is the save time (Unix seconds).
    pub fn prepare_for_save(&mut self, content: &RoundContent, now: i64) {
        // `currentlocationconnection` (`campaign-map.md` §13.1): the
        // connection of the next level when it is a connection level; else
        // the loaded connection level's when the current location has no
        // outpost.
        let next = self.next_round.as_ref().map(|n| &n.data);
        let current = self.map.current_location;
        let conn_with = |data: &crate::map::LevelData, only_current: bool| {
            let map = &self.map;
            map.connections.iter().position(|c| {
                (!only_current || current.is_some_and(|l| c.locations.contains(&l)))
                    && c.level.as_ref().is_some_and(|l| l.seed == data.seed)
            })
        };
        let current_has_outpost = current
            .and_then(|i| self.map.locations.get(i))
            .is_some_and(|l| l.has_outpost(&content.map, self.map.radiation.as_ref()));
        if next.is_some() || self.round_level.is_some() {
            self.map.current_location_connection = match next {
                Some(d) if d.level_type == crate::map::LevelType::LocationConnection => {
                    Some(conn_with(d, true).map_or(-1, |c| c as i32))
                }
                _ => match &self.round_level {
                    Some(d)
                        if d.level_type == crate::map::LevelType::LocationConnection
                            && !current_has_outpost =>
                    {
                        Some(conn_with(d, false).map_or(-1, |c| c as i32))
                    }
                    _ => None,
                },
            };
        }
        let map_el = crate::map::save::write(&self.map, &content.map);
        let current = self
            .map
            .current_location
            .and_then(|i| self.map.locations.get(i));
        let s = &mut self.archive.session;
        s.save_time = now;
        if let Some(l) = current {
            s.current_location = l.name_identifier.clone();
            s.current_location_name_format_index = l.name_format_index;
            s.location_type = l.location_type.clone();
        }
        // Root `nextleveltype`: the next level's type, else the loaded
        // level's, else the selection's.
        let next_level = self
            .next_round
            .as_ref()
            .map(|n| &n.data)
            .or(self.round_level.as_ref())
            .or_else(|| {
                self.map
                    .selected_connection
                    .and_then(|c| self.map.connections.get(c))
                    .and_then(|c| c.level.as_ref())
            })
            .or_else(|| current.and_then(|l| l.level.as_ref()))
            .map(|l| l.level_type.as_str().to_owned());
        if let Some(t) = next_level {
            s.next_level_type = t;
        }
        s.map_seed = Some(self.map.seed.clone());
        if let Some(c) = &mut s.campaign {
            c.map.element = map_el;
            c.cargo = self.trade.to_cargo();
            if let Some(progress) = &self.home_harbor {
                progress.write(c);
            }
        }
    }

    /// A save request for the writer (`save-format.md` §8.3, §12.9).
    pub fn save_request(&self, on_load: bool) -> SaveRequest {
        SaveRequest {
            path: self.save_path.clone(),
            on_load,
            payload: Box::new(ArchivePayload {
                archive: self.archive.clone(),
                players: self.players.clone(),
            }),
        }
    }

    /// After a normal save the session's paths become (*P*, *P*)
    /// (`save-format.md` §8.3 step 3).
    pub fn saved(&mut self, on_load: bool) {
        if !on_load {
            self.load_path = self.save_path.clone();
        }
    }
}

/// A whole save, encoded and written on the writer thread.
struct ArchivePayload {
    archive: SaveArchive,
    players: Option<Box<CharacterData>>,
}

impl SavePayload for ArchivePayload {
    fn write(self: Box<Self>, path: &Path, on_load: bool) -> Result<Option<PathBuf>, String> {
        create_folder(path)?;
        let options = WriteOptions { on_load };
        match &self.players {
            Some(players) => self.archive.to_bytes().and_then(|bytes| {
                write_multiplayer_save(path, &bytes, &players.to_bytes(), options)
            }),
            None => self.archive.write_file(path, options),
        }
        .map_err(|e| e.to_string())
    }
}

/// Creates the folder a save goes to.
fn create_folder(save: &Path) -> Result<(), String> {
    match save.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))
        }
        _ => Ok(()),
    }
}

/// The current time in Unix seconds (the save time; ADR 0021 §4 rule 2
/// allows the clock only for this).
pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}
