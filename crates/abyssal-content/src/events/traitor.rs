// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What traitor events have besides their actions.
//!
//! Rules: `docs/specs/net-traitors.md` §1.

use std::sync::Arc;

use abyssal_xml::{Element, values};

use super::Issues;
use super::prefab::ScriptedDef;
use crate::prefabs::attrs::{bool_or, f32_or, i32_or, str_or};
use crate::status_effects::conditional::{CompareOp, Comparison, parse_conditional};

/// The least and the greatest danger.
pub const DANGER: std::ops::RangeInclusive<i32> = 1..=3;

/// A traitor event.
#[derive(Debug, Clone, Default)]
pub struct TraitorDef {
    /// Its actions.
    pub scripted: Arc<ScriptedDef>,
    /// `dangerlevel` (1–3).
    pub danger: i32,
    /// `requiredpreviousdangerlevel` (0–2).
    pub previous_danger: i32,
    /// `requirepreviousdangerlevelcompleted`: only as a follow-up.
    pub follow_up_only: bool,
    /// `minplayercount`.
    pub min_players: i32,
    /// `secondarytraitoramount`.
    pub helpers: i32,
    /// `secondarytraitorpercentage`.
    pub helper_percentage: f32,
    /// `allowaccusingsecondarytraitor`.
    pub helpers_count: bool,
    /// `moneypenaltyforunfoundedtraitoraccusation`.
    pub penalty: i32,
    /// `requiredcompletedtags`, lower case.
    pub follows: Vec<String>,
    /// `stealpercentageofexperience`.
    pub steals_experience: f32,
    /// `ischainable`.
    pub chainable: bool,
    /// Reputations a campaign needs.
    pub reputations: Vec<ReputationNeed>,
    /// Missions the round needs.
    pub missions: Vec<MissionNeed>,
    /// What the level must be like.
    pub levels: Vec<LevelNeed>,
}

/// `ReputationRequirement`.
#[derive(Debug, Clone, PartialEq)]
pub struct ReputationNeed {
    /// `faction`.
    pub faction: String,
    /// The comparison.
    pub op: CompareOp,
    /// With a number, or (`None`) with a faction, which compares the first one with itself.
    pub value: Option<f32>,
}

/// `MissionRequirement`: the first one that is set counts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MissionNeed {
    /// `missionidentifier`.
    pub identifier: String,
    /// `missiontag`.
    pub tag: String,
    /// `missiontype`.
    pub kind: String,
}

impl MissionNeed {
    /// Whether a mission is the one.
    #[must_use]
    pub fn matches(&self, identifier: &str, tags: &[String], kind: &str) -> bool {
        if !self.identifier.is_empty() {
            self.identifier.eq_ignore_ascii_case(identifier)
        } else if !self.tag.is_empty() {
            tags.iter().any(|t| t.eq_ignore_ascii_case(&self.tag))
        } else {
            !self.kind.is_empty() && self.kind.eq_ignore_ascii_case(kind)
        }
    }
}

/// `LevelRequirement`.
#[derive(Debug, Clone, Default)]
pub struct LevelNeed {
    /// In an outpost (`Some(true)`), between locations (`Some(false)`), or anywhere.
    pub outpost: Option<bool>,
    /// `locationtype`, lower case; empty: any.
    pub location_types: Vec<String>,
    /// `mindifficulty`.
    pub min_difficulty: f32,
    /// `mindifficultyincampaign`.
    pub min_difficulty_in_campaign: f32,
    /// One item of the round meets all of these.
    pub item: Vec<Comparison>,
}

impl TraitorDef {
    /// Reads the data of a `TraitorEvent` element.
    pub fn parse(
        el: &Element,
        identifier: &str,
        scripted: Arc<ScriptedDef>,
        issues: &mut Issues,
    ) -> Self {
        let danger = i32_or(el, "dangerlevel", 1).clamp(*DANGER.start(), *DANGER.end());
        let mut def = Self {
            scripted,
            danger,
            previous_danger: i32_or(el, "requiredpreviousdangerlevel", danger - 1)
                .clamp(0, DANGER.end() - 1),
            follow_up_only: bool_or(el, "requirepreviousdangerlevelcompleted", false),
            min_players: i32_or(el, "minplayercount", 0),
            helpers: i32_or(el, "secondarytraitoramount", 0),
            helper_percentage: f32_or(el, "secondarytraitorpercentage", 0.0),
            helpers_count: bool_or(el, "allowaccusingsecondarytraitor", true),
            penalty: i32_or(el, "moneypenaltyforunfoundedtraitoraccusation", 100),
            follows: values::identifier_list(str_or(el, "requiredcompletedtags"))
                .map(str::to_lowercase)
                .collect(),
            steals_experience: f32_or(el, "stealpercentageofexperience", 0.0),
            chainable: bool_or(el, "ischainable", true),
            ..Self::default()
        };
        for child in &el.children {
            if child.is("reputationrequirement") {
                match ReputationNeed::parse(child) {
                    Some(need) => def.reputations.push(need),
                    None => issues.error(format!(
                        "traitor event \"{identifier}\": a reputation is compared with nothing"
                    )),
                }
            } else if child.is("missionrequirement") {
                let text = |name| str_or(child, name).trim().to_owned();
                let need = MissionNeed {
                    identifier: text("missionidentifier"),
                    tag: text("missiontag"),
                    kind: text("missiontype"),
                };
                if need == MissionNeed::default() {
                    issues.error(format!(
                        "traitor event \"{identifier}\": a mission is required, but not which"
                    ));
                }
                def.missions.push(need);
            } else if child.is("levelrequirement") {
                def.levels.push(LevelNeed::parse(child, issues));
            }
        }
        def
    }
}

impl ReputationNeed {
    fn parse(el: &Element) -> Option<Self> {
        let (op, value) = CompareOp::split(str_or(el, "reputation").trim());
        let value = Some(value.trim()).filter(|v| !v.is_empty())?;
        Some(Self {
            faction: str_or(el, "faction").trim().to_owned(),
            op,
            value: values::parse_f32(value).ok(),
        })
    }
}

impl LevelNeed {
    fn parse(el: &Element, issues: &mut Issues) -> Self {
        let min = f32_or(el, "mindifficulty", 0.0);
        let mut errors = Vec::new();
        let item = { el.children.iter() }
            .filter(|c| c.is("itemconditional"))
            .flat_map(|c| parse_conditional(c, &mut errors))
            .collect();
        for e in errors {
            issues.error(e);
        }
        Self {
            outpost: match str_or(el, "leveltype").trim().to_lowercase().as_str() {
                "outpost" => Some(true),
                "locationconnection" => Some(false),
                _ => None,
            },
            location_types: values::identifier_list(str_or(el, "locationtype"))
                .map(str::to_lowercase)
                .collect(),
            min_difficulty: min,
            min_difficulty_in_campaign: f32_or(el, "mindifficultyincampaign", min.max(5.0)),
            item,
        }
    }
}
