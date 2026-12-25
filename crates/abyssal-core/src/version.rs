// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Game version numbers as written in content packages (`gameversion="1.15.41.0"`).

use std::fmt;
use std::str::FromStr;

/// The game version Abyssal reproduces, and stamps into what it writes.
pub const TARGET_GAME_VERSION: GameVersion = GameVersion::new(1, 15, 41, 0);

/// Game versions Abyssal can play with, the target first. Content and saves from other versions load
/// with a warning. 1.15.40.0 differs from the target in nothing but how bots look for safety, which
/// no client notices.
pub const SUPPORTED_GAME_VERSIONS: &[GameVersion] =
    &[TARGET_GAME_VERSION, GameVersion::new(1, 15, 40, 0)];

/// A four-part version number (`major.minor.build.revision`).
///
/// Missing trailing parts parse as zero, so `"1.15"` equals `"1.15.0.0"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GameVersion {
    /// Major version.
    pub major: u32,
    /// Minor version.
    pub minor: u32,
    /// Build number.
    pub build: u32,
    /// Revision number.
    pub revision: u32,
}

impl GameVersion {
    /// The version to name to other players with these files installed: both sides of a session must
    /// have the same one, and the hashes of the files give away the real one anyway.
    #[must_use]
    pub fn to_play_as(installed: Option<Self>) -> Self {
        { installed.filter(Self::is_supported) }.unwrap_or(TARGET_GAME_VERSION)
    }

    /// Creates a version from its four parts.
    pub const fn new(major: u32, minor: u32, build: u32, revision: u32) -> Self {
        Self {
            major,
            minor,
            build,
            revision,
        }
    }

    /// Returns true if Abyssal targets exactly this version.
    pub fn is_supported(&self) -> bool {
        SUPPORTED_GAME_VERSIONS.contains(self)
    }
}

impl fmt::Display for GameVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}.{}.{}.{}",
            self.major, self.minor, self.build, self.revision
        )
    }
}

/// Error returned when a version string is not `N[.N[.N[.N]]]`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid game version {0:?}")]
pub struct ParseVersionError(pub String);

impl FromStr for GameVersion {
    type Err = ParseVersionError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ParseVersionError(s.to_owned());
        let mut parts = [0u32; 4];
        let mut count = 0;
        for piece in s.trim().split('.') {
            let slot = parts.get_mut(count).ok_or_else(err)?;
            *slot = piece.trim().parse().map_err(|_| err())?;
            count += 1;
        }
        if count == 0 {
            return Err(err());
        }
        let [major, minor, build, revision] = parts;
        Ok(Self::new(major, minor, build, revision))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_and_short_versions() {
        assert_eq!(
            "1.15.40.0".parse::<GameVersion>(),
            Ok(GameVersion::new(1, 15, 40, 0))
        );
        assert_eq!(
            "1.15".parse::<GameVersion>(),
            Ok(GameVersion::new(1, 15, 0, 0))
        );
    }

    #[test]
    fn rejects_garbage() {
        assert!("".parse::<GameVersion>().is_err());
        assert!("1.x".parse::<GameVersion>().is_err());
        assert!("1.2.3.4.5".parse::<GameVersion>().is_err());
    }

    #[test]
    fn orders_numerically() {
        let a: GameVersion = "1.9.0.0".parse().unwrap();
        let b: GameVersion = "1.15.40.0".parse().unwrap();
        assert!(a < b);
        assert!(b.is_supported());
    }

    #[test]
    fn plays_as_what_is_installed_if_it_can() {
        let older = GameVersion::new(1, 15, 40, 0);
        assert_eq!(GameVersion::to_play_as(Some(older)), older);
        let unknown = GameVersion::new(1, 9, 0, 0);
        assert_eq!(GameVersion::to_play_as(Some(unknown)), TARGET_GAME_VERSION);
        assert_eq!(GameVersion::to_play_as(None), TARGET_GAME_VERSION);
    }
}
