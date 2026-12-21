// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The round summary's content: header, crew rows with their status, the
//! factions' reputation changes and the world steps of the round. The
//! frame itself is drawn by `abyssal-ui` (`campaign-ui/05-round-summary.md`).
//!
//! Rules: `docs/specs/round-flow.md` §12.

use super::transition::TransitionKind;

/// A crew row's status (round-flow §12 "Crew panel").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrewStatus {
    /// `StatusOK` (green).
    Ok,
    /// `Injured` (dark orange): vitality ÷ max < 0.8.
    Injured,
    /// `Unconscious` (dark orange).
    Unconscious,
    /// `CampaignCrew.NewHire` (blue).
    NewHire,
    /// Dead or absent without a cause: `CauseOfDeathDescription.Unknown`.
    Unknown,
    /// A cause-of-death text key (dark red).
    Dead(String),
}

impl CrewStatus {
    /// The status text key.
    pub fn text_key(&self) -> &str {
        match self {
            Self::Ok => "StatusOK",
            Self::Injured => "Injured",
            Self::Unconscious => "Unconscious",
            Self::NewHire => "CampaignCrew.NewHire",
            Self::Unknown => "CauseOfDeathDescription.Unknown",
            Self::Dead(k) => k,
        }
    }
}

/// One crew row.
#[derive(Debug, Clone, PartialEq)]
pub struct CrewRow {
    /// Name.
    pub name: String,
    /// Job identifier.
    pub job: Option<String>,
    /// Status.
    pub status: CrewStatus,
    /// The controlled character's row.
    pub controlled: bool,
}

/// One faction's reputation line.
#[derive(Debug, Clone, PartialEq)]
pub struct ReputationRow {
    /// Faction identifier.
    pub faction: String,
    /// Value at the round start.
    pub start: f32,
    /// Value now.
    pub value: f32,
    /// Min and max.
    pub range: (f32, f32),
    /// Menu order.
    pub menu_order: i32,
}

/// The summary's header (round-flow §12 "Header").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// Text key.
    pub key: &'static str,
    /// `[location]`.
    pub location: String,
    /// `[sub]`.
    pub sub: String,
}

/// The round summary (round-flow §12).
#[derive(Debug, Clone, PartialEq)]
pub struct RoundSummary {
    /// The transition that ended the round.
    pub kind: TransitionKind,
    /// The game-over state (§13.1): Close hidden, Quit and Load shown.
    pub game_over: bool,
    /// Header.
    pub header: Header,
    /// Crew rows by crew list index.
    pub crew: Vec<CrewRow>,
    /// Factions by menu order then identifier.
    pub reputation: Vec<ReputationRow>,
    /// Whole world steps of the round.
    pub world_steps: i32,
    /// Mission entries (missions are not modelled yet: empty →
    /// `nomission`).
    pub missions: Vec<String>,
}

/// The header key for a transition kind (round-flow §12): `game_over`
/// wins; `None` kinds pick by the main sub's exit.
pub fn header_key(kind: TransitionKind, game_over: bool, main_at_end: bool) -> &'static str {
    if game_over {
        return "RoundSummaryGameOver";
    }
    match kind {
        TransitionKind::Leave => "RoundSummaryLeaving",
        TransitionKind::Next => "RoundSummaryProgress",
        TransitionKind::NextEmpty => "RoundSummaryProgressToEmptyLocation",
        TransitionKind::Back => "RoundSummaryReturn",
        TransitionKind::Same => "RoundSummarySaveAndReturnToSameLocation",
        TransitionKind::BackEmpty => "RoundSummaryReturnToEmptyLocation",
        TransitionKind::Teleport => "RoundSummaryTeleportToLocation",
        TransitionKind::None | TransitionKind::End => {
            if main_at_end {
                "RoundSummaryProgress"
            } else {
                "RoundSummaryReturn"
            }
        }
    }
}

/// Which end of the level names the header's location: true = the end
/// location (round-flow §12).
pub fn header_uses_end(kind: TransitionKind, main_at_end: bool) -> bool {
    match kind {
        TransitionKind::Next | TransitionKind::NextEmpty => true,
        TransitionKind::None | TransitionKind::End => main_at_end,
        _ => false,
    }
}

/// The status of a living crew member.
pub fn alive_status(unconscious: bool, vitality_ratio: f32) -> CrewStatus {
    if unconscious {
        CrewStatus::Unconscious
    } else if vitality_ratio < 0.8 {
        CrewStatus::Injured
    } else {
        CrewStatus::Ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_keys_follow_the_kind() {
        assert_eq!(
            header_key(TransitionKind::Leave, false, false),
            "RoundSummaryLeaving"
        );
        assert_eq!(
            header_key(TransitionKind::Next, true, true),
            "RoundSummaryGameOver"
        );
        assert_eq!(
            header_key(TransitionKind::None, false, true),
            "RoundSummaryProgress"
        );
        assert!(header_uses_end(TransitionKind::NextEmpty, false));
        assert!(!header_uses_end(TransitionKind::Back, true));
    }

    #[test]
    fn status_matrix() {
        assert_eq!(alive_status(true, 1.0), CrewStatus::Unconscious);
        assert_eq!(alive_status(false, 0.79), CrewStatus::Injured);
        assert_eq!(alive_status(false, 0.8), CrewStatus::Ok);
        assert_eq!(CrewStatus::NewHire.text_key(), "CampaignCrew.NewHire");
    }
}
