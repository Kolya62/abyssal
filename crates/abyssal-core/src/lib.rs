// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Shared foundations for every abyssal crate: version handling, logging setup
//! and small utilities that have no better home.

pub mod logging;
pub mod version;

pub use version::{GameVersion, SUPPORTED_GAME_VERSIONS};

/// Version of abyssal itself (from `Cargo.toml`).
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");
