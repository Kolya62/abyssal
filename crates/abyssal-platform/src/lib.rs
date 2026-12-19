// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Platform integration: finding the game install and the original user data
//! folder, Steam library discovery, and case-insensitive path resolution.

pub mod install;
pub mod paths;
pub mod steam;
pub mod user_data;

pub use install::{DiscoveryError, GameInstall, InstallSource};
pub use paths::CaseInsensitiveResolver;
pub use user_data::OriginalUserData;

/// Steam app id of the original game.
pub const GAME_STEAM_APP_ID: u32 = 602_960;

/// Environment variable that points to the game install.
pub const GAME_DIR_ENV: &str = "ABYSSAL_GAME_DIR";
