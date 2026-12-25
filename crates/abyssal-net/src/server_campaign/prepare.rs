// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Creating and loading a campaign: reading files, making the map, packing the save. It takes a
//! while, so the host does it on another thread.
//!
//! Rules: `docs/specs/net-campaign.md` §13.2.

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_config::CampaignSettings;
use abyssal_config::campaign::{
    FLOAT_SETTINGS, PatdownProbability, StartingBalance, WorldHostility,
};
use abyssal_world::round::RoundContent;
use abyssal_world::session::multiplayer::MultiplayerSetup;
use abyssal_world::session::{GameSession, unix_now};

use crate::campaign::setup::{CampaignRules, Degree, Hostility, MissionLimit, Patdowns};

/// Which campaign.
#[derive(Debug, Clone, PartialEq)]
pub enum CampaignOrder {
    /// A new one.
    New(MultiplayerSetup),
    /// A saved one.
    Load {
        /// The file to read, a save or a backup.
        load: PathBuf,
        /// Where the campaign is saved from now on.
        save: PathBuf,
    },
}

/// A campaign to be made ready.
#[derive(Debug, Clone)]
pub struct Preparation {
    /// Which.
    pub order: CampaignOrder,
    /// The content.
    pub content: Arc<RoundContent>,
    /// Its number on this server.
    pub number: u8,
    /// How dead players come back (the server's setting), for the save.
    pub respawn_mode: String,
}

// Two of them are the same if they are of the same content, not of an equal one.
impl PartialEq for Preparation {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.content, &other.content)
            && (&self.order, self.number) == (&other.order, other.number)
            && self.respawn_mode == other.respawn_mode
    }
}

/// A campaign that can begin.
#[derive(Debug)]
pub struct ReadyCampaign {
    /// The content.
    pub content: Arc<RoundContent>,
    /// The session.
    pub session: Box<GameSession>,
    /// Its number.
    pub number: u8,
    /// The save as clients get it.
    pub save: Arc<[u8]>,
}

impl Preparation {
    /// Does the work. A new campaign is saved. Loading one changes no file: the save the clients
    /// get differs from the file only by the campaign's number.
    pub fn run(self) -> Result<ReadyCampaign, String> {
        let seed = fastrand::u32(..);
        let content = self.content;
        let is_new = matches!(self.order, CampaignOrder::New(_));
        let mut session = match self.order {
            CampaignOrder::New(setup) => GameSession::new_multiplayer(setup, &content, seed),
            CampaignOrder::Load { load, save } => {
                GameSession::load_multiplayer(&load, &save, &content, seed)
            }
        }
        .map_err(|e| e.to_string())?;
        let document = &mut session.archive.session;
        document.campaign_id = Some(i32::from(self.number));
        document.respawn_mode = self.respawn_mode;
        let save = session
            .pack(&content, unix_now())
            .map_err(|e| e.to_string())?;
        if is_new {
            session.write_packed(&save).map_err(|e| e.to_string())?;
        }
        Ok(ReadyCampaign {
            content,
            session: Box::new(session),
            number: self.number,
            save: save.into(),
        })
    }
}

/// The settings a client has chosen for a new campaign. Values its settings window does not
/// offer are brought into the window's range.
#[must_use]
pub fn settings_of(rules: &CampaignRules) -> CampaignSettings {
    let mut settings = CampaignSettings {
        preset_name: String::new(),
        tutorial_enabled: false,
        radiation_enabled: rules.radiation,
        max_mission_count: rules.missions.0,
        world_hostility: match rules.hostility {
            Hostility::Low => WorldHostility::Low,
            Hostility::Medium => WorldHostility::Medium,
            Hostility::High => WorldHostility::High,
            Hostility::Hellish => WorldHostility::Hellish,
        },
        start_item_set: rules.start_items.clone(),
        starting_balance: match rules.start_money {
            Degree::Low => StartingBalance::Low,
            Degree::Medium => StartingBalance::Medium,
            Degree::High => StartingBalance::High,
        },
        crew_vitality_multiplier: rules.crew_vitality,
        non_crew_vitality_multiplier: rules.other_vitality,
        oxygen_multiplier: rules.oxygen,
        fuel_multiplier: rules.fuel,
        mission_reward_multiplier: rules.mission_rewards,
        experience_reward_multiplier: rules.experience,
        shop_price_multiplier: rules.shop_prices,
        shipyard_price_multiplier: rules.shipyard_prices,
        repair_fail_multiplier: rules.repair_failures,
        show_husk_warning: rules.husk_warning,
        patdown_probability: match rules.patdowns {
            Patdowns::Off => PatdownProbability::Off,
            Patdowns::Low => PatdownProbability::Low,
            Patdowns::Medium => PatdownProbability::Medium,
            Patdowns::High => PatdownProbability::High,
        },
    };
    for range in &FLOAT_SETTINGS {
        let value = settings.get_float(range.key).filter(|v| v.is_finite());
        let value = value.unwrap_or(1.0).clamp(range.min, range.max);
        settings.set_float(range.key, value);
    }
    settings
}

/// The other way round, for the message of the client who begins a campaign.
#[must_use]
pub fn rules_of(s: &CampaignSettings) -> CampaignRules {
    CampaignRules {
        radiation: s.radiation_enabled,
        missions: MissionLimit(s.max_mission_count),
        hostility: match s.world_hostility {
            WorldHostility::Low => Hostility::Low,
            WorldHostility::Medium => Hostility::Medium,
            WorldHostility::High => Hostility::High,
            WorldHostility::Hellish => Hostility::Hellish,
        },
        start_items: s.start_item_set.clone(),
        start_money: match s.starting_balance {
            StartingBalance::Low => Degree::Low,
            StartingBalance::Medium => Degree::Medium,
            StartingBalance::High => Degree::High,
        },
        crew_vitality: s.crew_vitality_multiplier,
        other_vitality: s.non_crew_vitality_multiplier,
        oxygen: s.oxygen_multiplier,
        fuel: s.fuel_multiplier,
        mission_rewards: s.mission_reward_multiplier,
        experience: s.experience_reward_multiplier,
        shop_prices: s.shop_price_multiplier,
        shipyard_prices: s.shipyard_price_multiplier,
        repair_failures: s.repair_fail_multiplier,
        husk_warning: s.show_husk_warning,
        patdowns: match s.patdown_probability {
            PatdownProbability::Off => Patdowns::Off,
            PatdownProbability::Low => Patdowns::Low,
            PatdownProbability::Medium => Patdowns::Medium,
            PatdownProbability::High => Patdowns::High,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_the_way_through_the_message() {
        let chosen = CampaignSettings {
            preset_name: String::new(),
            tutorial_enabled: false,
            radiation_enabled: true,
            max_mission_count: 5,
            world_hostility: WorldHostility::Hellish,
            start_item_set: "hard".to_owned(),
            starting_balance: StartingBalance::Low,
            crew_vitality_multiplier: 0.5,
            non_crew_vitality_multiplier: 3.0,
            oxygen_multiplier: 0.2,
            fuel_multiplier: 0.3,
            mission_reward_multiplier: 0.6,
            experience_reward_multiplier: 0.7,
            shop_price_multiplier: 2.5,
            shipyard_price_multiplier: 1.5,
            repair_fail_multiplier: 1.25,
            show_husk_warning: false,
            patdown_probability: PatdownProbability::Off,
        };
        assert_eq!(settings_of(&rules_of(&chosen)), chosen);
    }

    #[test]
    fn impossible_numbers_are_brought_into_range() {
        let rules = CampaignRules {
            oxygen: f32::NAN,
            fuel: 1e30,
            shop_prices: -5.0,
            ..rules_of(&CampaignSettings::default())
        };
        let s = settings_of(&rules);
        assert_eq!(s.oxygen_multiplier, 1.0);
        assert_eq!(s.fuel_multiplier, 2.0);
        assert_eq!(s.shop_price_multiplier, 0.1);
    }
}
