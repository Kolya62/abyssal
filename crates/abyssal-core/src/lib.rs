// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Shared foundations for every Abyssal crate: version handling, logging setup
//! and small utilities that have no better home.

pub mod collections;
pub mod command_line;
pub mod dotnet_sort;
pub mod hitch;
pub mod logging;
pub mod perlin;
pub mod random;
pub mod readable_time;
pub mod sha256;
pub mod version;
pub mod voronoi;

pub use version::{GameVersion, SUPPORTED_GAME_VERSIONS, TARGET_GAME_VERSION};

/// Version of Abyssal itself (from `Cargo.toml`).
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");
