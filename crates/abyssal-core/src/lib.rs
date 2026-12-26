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

/// What a release is called: the version of the game it is for, then Abyssal's own
/// (`docs/ARCHITECTURE.md` §17).
#[must_use]
pub fn release_name() -> String {
    format!("{TARGET_GAME_VERSION}-{ENGINE_VERSION}")
}

#[cfg(test)]
mod tests {
    /// The packages take their name from `Cargo.toml`.
    #[test]
    fn a_release_is_named_after_the_game_and_abyssal() {
        let manifest = include_str!("../../../Cargo.toml");
        let of = |key: &str| {
            { manifest.lines() }
                .find_map(|l| {
                    l.strip_prefix(key)?
                        .strip_prefix(" = \"")?
                        .strip_suffix('"')
                })
                .expect("a version")
        };
        let name = format!("{}-{}", of("game-version"), of("version"));
        assert_eq!(super::release_name(), name);
    }
}
