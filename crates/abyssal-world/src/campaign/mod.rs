// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign between and around rounds: level exits and transitions,
//! the round end with its summary, world steps, reputation, and capturing
//! the live round into the save.
//!
//! Rules: `docs/specs/round-flow.md` §7–§10, §12–§14;
//! `docs/specs/campaign-map.md` §9.4, §10, §12; `docs/specs/reputation.md`;
//! `docs/specs/submarine-format.md` §4.9; `docs/specs/save-format.md` §5.9,
//! §8.2, §12.7.

pub mod asks;
pub mod capture;
pub mod creatures;
pub mod death;
pub mod ending;
pub mod event_history;
pub mod event_requests;
pub mod facts;
pub mod feats;
pub mod header;
pub mod leave;
pub mod linked;
pub mod live;
pub mod map_news;
pub mod mission_action;
pub mod money;
pub mod orders;
pub mod origins;
pub mod path_notice;
pub mod players;
mod radiation;
pub mod reputation;
pub mod round_end;
pub mod round_state;
pub mod summary;
pub mod takeover;
pub mod talents;
pub mod teleport;
pub mod transition;
pub mod world_step;

#[cfg(test)]
mod capture_tests;
#[cfg(test)]
mod tests;

/// The target game version as written into regenerated documents
/// (`save-format.md` §12.6).
pub const TARGET_VERSION: &str = "1.15.41.0";

/// [`TARGET_VERSION`] as a number.
pub fn target_version() -> abyssal_sim::submarine::Version {
    abyssal_sim::submarine::parse_version(TARGET_VERSION).unwrap_or_default()
}

pub use round_state::{CampaignRole, CampaignRound, RoundNotice, SessionSignal};
pub use summary::RoundSummary;
pub use transition::TransitionKind;
