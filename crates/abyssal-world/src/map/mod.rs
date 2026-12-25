// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign map: generation from the map seed, the location and
//! connection model, the level data handed to level generation, the
//! campaign start and the `<map>` element of the campaign save.
//!
//! Rules: `docs/specs/campaign-map.md` (§2–§8, §12, §13). Not here yet:
//! type changes per world step (§9.4), stores (§9.2), hires (§9.3), world
//! steps and transitions (§10), radiation steps (§12) and the map screen
//! (§14).

pub mod automatic;
pub mod content;
pub mod drawing;
pub mod follow;
pub mod generate;
pub mod level_data;
pub mod missions;
pub mod model;
pub mod names;
pub mod round_list;
pub mod rules;
pub mod save;
pub mod selection;
pub mod type_change;

#[cfg(test)]
pub(crate) mod fixtures;
#[cfg(test)]
mod tests;

pub use content::{LevelType, MapContent, MapContentFiles};
pub use generate::{Generated, GenerationMode, GenerationOptions, WorldHostility, generate};
pub use model::{CampaignMap, Connection, LevelData, Location};
pub use names::{MapTexts, SimpleTexts, StoreTexts};
pub use save::{LoadOptions, Loaded};

/// Why a map could not be generated or loaded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MapError {
    /// The seed hashes to a value the generator cannot take (`int.MinValue`).
    #[error("seed {0:?} cannot seed the random generator")]
    Seed(String),
    /// Generation failed (the original throws or cannot continue).
    #[error("map generation failed: {0}")]
    Generation(String),
    /// The saved map cannot be loaded.
    #[error("the saved map cannot be loaded: {0}")]
    Load(String),
}
