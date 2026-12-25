// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The round summary's content: header, crew rows with their status, the
//! factions' reputation changes and the world steps of the round. The
//! frame itself is drawn by `abyssal-ui` (`campaign-ui/05-round-summary.md`).
//!
//! Rules: `docs/specs/round-flow.md` §12.

use super::path_notice::PathNotice;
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
    /// The cause of death: a text key or the text itself (dark red).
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
    /// The locked path this faction opens.
    pub notice: Option<PathNotice>,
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

/// A mission of the summary (`missions.md` §9.4).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SummaryMission {
    /// The prefab (its icon and colour).
    pub identifier: String,
    /// Name, with the package line of mods.
    pub header: String,
    /// Difficulty icons.
    pub difficulty: u32,
    /// The reputation line's label and value, joined by the language's
    /// colon rule and shown first.
    pub reputation: Option<(String, String)>,
    /// The other texts, in order.
    pub texts: Vec<String>,
    /// Completed (`Some(true)`) or failed (`Some(false)`).
    pub state: Option<bool>,
}

/// Somebody who fought in a round of two teams.
#[derive(Debug, Clone, PartialEq)]
pub struct FighterRow {
    /// Who, and how they are.
    pub row: CrewRow,
    /// How many they have killed.
    pub kills: u32,
    /// How often they have died.
    pub deaths: u32,
}

/// One team of the summary of a round between two (`net-pvp.md` §6).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TeamSummary {
    /// Its name in the mission.
    pub name: String,
    /// Its people, whoever has killed the most first.
    pub crew: Vec<FighterRow>,
    /// It has won (or lost); nothing if nobody has.
    pub won: Option<bool>,
}

/// What the summary of a round between two teams shows instead of the crew.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DuelSummary {
    /// The teams.
    pub teams: [TeamSummary; 2],
    /// People came back: how often they have killed and died matters, not how they are.
    pub counts: bool,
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
    /// Mission entries (empty → `nomission`).
    pub missions: Vec<SummaryMission>,
    /// What the events of the round have logged, without what stays after it.
    pub events: Vec<SummaryEvent>,
    /// How a traitor's task ended.
    pub traitor: Option<TraitorOutcome>,
    /// The two teams of a round between them, instead of [`Self::crew`].
    pub duel: Option<DuelSummary>,
}

/// A logged event of the round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryEvent {
    /// The prefab.
    pub event: String,
    /// Its entries.
    pub texts: Vec<String>,
    /// Completed or failed.
    pub state: Option<bool>,
}

/// How a traitor's task ended (`net-traitors.md` §6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitorOutcome {
    /// The event.
    pub event: String,
    /// Whom the crew has accused: the name of the character.
    pub accused: Option<String>,
    /// They were right.
    pub right: bool,
    /// The task was done.
    pub done: bool,
    /// What a wrong accusation has cost.
    pub penalty: i32,
}

/// The events of the round for its summary.
pub fn logged_events(sim: &abyssal_sim::Simulation) -> Vec<SummaryEvent> {
    use abyssal_content::events::actions::EventState;
    { sim.event_log().into_iter() }
        .filter(|e| !e.entries.iter().all(|(_, stays)| *stays))
        .map(|e| SummaryEvent {
            texts: { e.entries.into_iter() }
                .filter(|(_, stays)| !stays)
                .map(|(text, _)| text)
                .collect(),
            state: match e.state {
                EventState::Incomplete => None,
                state => Some(state == EventState::Completed),
            },
            event: e.event,
        })
        .collect()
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
