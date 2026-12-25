// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the tab menu reads from the game: the mode, the crew, the main
//! sub, the talent trees and (in a campaign) factions, missions and the
//! bank. The client fills it; texts are resolved through `MenuTexts`.
//! Rules: docs/specs/tab-menu.md §4.1, §5, §6, §7.1, §8, §12.

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::factions::FactionReputation;
use abyssal_content::jobs::CharacterInfo;
use abyssal_content::talents::TalentTree;
use abyssal_formats::sub_info::SubInfo;

use crate::color::Color;
use crate::hud::inventory::Icon;
use crate::hud::portrait::Portrait;

use super::wallets::{MoneyView, WalletView};

/// The game mode kinds the menu cares about (§1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GameMode {
    /// Sub editor test mode (`play --sub`).
    #[default]
    Test,
    /// A mission round.
    Mission,
    /// A campaign.
    Campaign,
    /// Multiplayer combat.
    Pvp,
    /// A tutorial.
    Tutorial,
}

/// One job skill of a character.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillView {
    /// Identifier.
    pub identifier: String,
    /// `SkillName.<id>` (the identifier when missing).
    pub name: String,
    /// `SkillDescription.<id>` (empty when missing).
    pub description: String,
    /// The skill level.
    pub level: f32,
    /// The effective level with modifiers (`character-info.md` §4.5).
    pub effective: f32,
    /// An outpost skill (hidden in the lists).
    pub outpost: bool,
}

/// A character's job as the menu shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct JobView {
    /// Identifier (talent tree lookup).
    pub identifier: String,
    /// `JobName.<id>`.
    pub name: String,
    /// The job's UI colour.
    pub color: Color,
    /// The job icon.
    pub icon: Option<Icon>,
}

/// A crew member (§4.1).
#[derive(Debug, Clone, PartialEq)]
pub struct MemberView {
    /// Character id.
    pub id: u16,
    /// The info name.
    pub name: String,
    /// The job.
    pub job: Option<JobView>,
    /// The head (portraits).
    pub head: Option<Portrait>,
    /// The personality trait's display name.
    pub trait_name: Option<String>,
    /// Job skills in the info's order.
    pub skills: Vec<SkillView>,
    /// Alive.
    pub alive: bool,
    /// The character's talents (`None`: nothing can be managed).
    pub talents: Option<MemberTalents>,
    /// A player's own money, in a multiplayer campaign.
    pub wallet: Option<WalletView>,
    /// The player's own character in a campaign with permanent death: whether
    /// it may get another name (`net-campaign.md` §14.5).
    pub renaming: Option<bool>,
}

impl MemberView {
    /// Something can be chosen in the talent tree: the dot on the tab
    /// button (`talents/02-trees-and-unlocking.md` §7.3).
    fn has_talent_points(&self, tree: Option<&TalentTree>) -> bool {
        let info = self.talents.as_ref().map(|t| &*t.info);
        info.is_some_and(|i| {
            i.available_talent_points(tree) > 0 && tree.is_some_and(|t| !t.all_unlocked(i))
        })
    }
}

/// What the talent area reads of a character.
#[derive(Debug, Clone, PartialEq)]
pub struct MemberTalents {
    /// The character's info.
    pub info: Arc<CharacterInfo>,
    /// Its talents outside the tree of its job, without hidden ones.
    pub extra: Vec<TalentView>,
}

/// The main sub (§5).
#[derive(Debug, Clone, PartialEq)]
pub struct SubView {
    /// The `.sub` header.
    pub info: SubInfo,
    /// The preview image file (cached PNG).
    pub preview: Option<PathBuf>,
    /// The sub belongs to the vanilla package.
    pub vanilla: bool,
}

/// One talent of a tree (§8.3).
#[derive(Debug, Clone, PartialEq)]
pub struct TalentView {
    /// Identifier.
    pub identifier: String,
    /// The display name.
    pub name: String,
    /// The description (rich text).
    pub description: String,
    /// The icon.
    pub icon: Option<Icon>,
    /// `coloroverride`.
    pub color_override: Option<Color>,
    /// The tracked permanent stat and its maximum.
    pub tracked: Option<(String, f32)>,
    /// A showcase: the talents it stands for.
    pub showcase: Option<Vec<TalentView>>,
}

/// A sub-tree (§8.3).
#[derive(Debug, Clone, PartialEq)]
pub struct SubTreeView {
    /// Identifier.
    pub identifier: String,
    /// The display name.
    pub name: String,
    /// The primary sub-tree.
    pub primary: bool,
    /// Option stages: the talents of each.
    pub stages: Vec<Vec<TalentView>>,
}

/// A job's talent tree.
#[derive(Debug, Clone, PartialEq)]
pub struct TalentTreeView {
    /// The job identifier.
    pub job: String,
    /// Sub-trees in order.
    pub subtrees: Vec<SubTreeView>,
    /// The tree with its rules.
    pub rules: Arc<TalentTree>,
}

/// A faction of the Reputation tab (§7).
#[derive(Debug, Clone, PartialEq)]
pub struct FactionView {
    /// Identifier.
    pub identifier: String,
    /// Localised name.
    pub name: String,
    /// Short description.
    pub short_description: String,
    /// Full description.
    pub description: String,
    /// Icon.
    pub icon: Option<Icon>,
    /// Icon colour.
    pub icon_color: Color,
    /// Background portrait.
    pub portrait: Option<Icon>,
    /// `menuorder`.
    pub menu_order: i32,
    /// Current value.
    pub value: f32,
    /// Value at round start.
    pub round_start: f32,
    /// Normalised value.
    pub normalized: f32,
    /// Minimum.
    pub min: f32,
    /// Maximum.
    pub max: f32,
    /// Recovery threshold.
    pub recovery_threshold: f32,
    /// Recovery per world step.
    pub recovery_per_step: f32,
    /// The path-unlock notice (§7.7).
    pub unlock_notice: Option<UnlockNotice>,
}

/// A locked path to the next biome that this faction opens (§7.7).
#[derive(Debug, Clone, PartialEq)]
pub struct UnlockNotice {
    /// The reputation needed.
    pub required: f32,
    /// The same, 0…1 of the faction's range.
    pub normalized: f32,
    /// The biome's name.
    pub biome: String,
}

impl FactionView {
    /// A faction view from the campaign data contract (§12): texts
    /// resolved by the caller (name, short description, description) and
    /// the round-start value.
    pub fn from_reputation(
        rep: &FactionReputation,
        round_start: f32,
        texts: [String; 3],
        icon: Option<Icon>,
        portrait: Option<Icon>,
    ) -> Self {
        let p = &rep.prefab;
        let [name, short_description, description] = texts;
        let c = p.icon_color;
        Self {
            identifier: p.identifier.clone(),
            name,
            short_description,
            description,
            icon,
            icon_color: Color::rgba(c[0], c[1], c[2], c[3]),
            portrait,
            menu_order: p.menu_order,
            value: rep.value,
            round_start,
            normalized: rep.normalized(),
            min: p.min_reputation,
            max: p.max_reputation,
            recovery_threshold: p.recovery_threshold,
            recovery_per_step: p.recovery_per_world_step,
            unlock_notice: None,
        }
    }
}

/// One mission or event entry (§6.4, §6.5).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MissionEntry {
    /// Header (mission or event name).
    pub header: String,
    /// "[package]" line and its accent colour (non-vanilla missions).
    pub package: Option<(String, Color)>,
    /// Texts (reward, reputation reward, description, messages).
    pub texts: Vec<String>,
    /// Difficulty indicators (0 = none).
    pub difficulty: u32,
    /// Icon.
    pub icon: Option<Icon>,
    /// Icon colour.
    pub icon_color: Color,
    /// Difficulty tool tip.
    pub difficulty_tooltip: Option<String>,
    /// Completed (`Some(true)`) or failed (`Some(false)`) overlay.
    pub state: Option<bool>,
}

/// The location block (§6.2).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LocationView {
    /// Display name.
    pub name: String,
    /// Location type name.
    pub type_name: String,
    /// Faction name.
    pub faction: Option<String>,
    /// Biome name.
    pub biome: String,
    /// Level difficulty.
    pub difficulty: f32,
    /// Portrait and its source size.
    pub portrait: Option<Icon>,
}

/// The Mission tab's data (§6).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MissionTabView {
    /// The location.
    pub location: LocationView,
    /// Round duration in seconds.
    pub round_duration: f32,
    /// Missions shown in menus; `None` = the session's list is null.
    pub missions: Option<Vec<MissionEntry>>,
    /// Logged events.
    pub events: Vec<MissionEntry>,
    /// The event log has unread entries.
    pub unread_events: bool,
}

/// Campaign state (§3.7, §7).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CampaignView {
    /// Factions.
    pub factions: Vec<FactionView>,
    /// Bank balance.
    pub bank: i64,
    /// What else there is to the money when several play.
    pub money: Option<MoneyView>,
}

/// Everything the menu reads in one frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TabMenuModel {
    /// Game mode kind.
    pub mode: GameMode,
    /// A level exists for the round.
    pub level_loaded: bool,
    /// An NPC conversation dialog is open.
    pub conversation_open: bool,
    /// The controlled character.
    pub controlled: Option<u16>,
    /// Crew characters in list order (§4.1).
    pub crew: Vec<MemberView>,
    /// The teams of a round between two, the player's own first (`net-pvp.md` §6).
    pub teams: Vec<DuelTeam>,
    /// The main sub.
    pub sub: Option<SubView>,
    /// Talent trees by job.
    pub trees: Vec<TalentTreeView>,
    /// Campaign state.
    pub campaign: Option<CampaignView>,
    /// Mission tab data (with a level).
    pub mission: Option<MissionTabView>,
    /// The text language (colon rule).
    pub language: String,
}

/// A team of a round between two.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DuelTeam {
    /// Its name.
    pub name: String,
    /// It is the second one (the separatists).
    pub second: bool,
    /// Its colour.
    pub color: Color,
    /// Its people: the character, their kills and deaths.
    pub members: Vec<(u16, [u32; 2])>,
}

impl TabMenuModel {
    /// A crew member.
    pub fn member(&self, id: u16) -> Option<&MemberView> {
        self.crew.iter().find(|m| m.id == id)
    }

    /// The controlled character has talents to choose.
    pub fn talent_dot(&self) -> bool {
        let member = self.controlled.and_then(|c| self.member(c));
        member.is_some_and(|m| {
            let job = m.job.as_ref();
            let tree = job.and_then(|j| self.tree(&j.identifier));
            m.has_talent_points(tree.map(|t| &*t.rules))
        })
    }

    /// A job's talent tree.
    pub fn tree(&self, job: &str) -> Option<&TalentTreeView> {
        self.trees.iter().find(|t| t.job.eq_ignore_ascii_case(job))
    }
}
