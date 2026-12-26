// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Locating and validating the user's game install.

use std::path::{Path, PathBuf};

use crate::{GAME_DIR_ENV, steam};

/// Path of the core content package, relative to the install root.
pub const VANILLA_PACKAGE: &str = "Content/ContentPackages/Vanilla.xml";

/// The game's bundle on macOS, and where the game is inside it.
const BUNDLE: &str = "Barotrauma.app";
const IN_BUNDLE: &str = "Contents/MacOS";

/// The bundle an install root lies in (`….app/Contents/MacOS`).
fn bundle_of(root: &Path) -> Option<&Path> {
    let bundle = root.parent()?.parent()?;
    let app = bundle
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"));
    (app && root.ends_with(IN_BUNDLE)).then_some(bundle)
}

/// A validated game install. Abyssal only ever reads from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameInstall {
    /// Install root (the folder that contains `Content/`).
    pub root: PathBuf,
    /// Where the path came from.
    pub source: InstallSource,
}

/// How the install was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallSource {
    /// Given explicitly (command line or launcher setting).
    Explicit,
    /// From the `ABYSSAL_GAME_DIR` environment variable.
    Environment,
    /// Found in a Steam library.
    Steam,
}

/// Why no usable install was found.
#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    /// A path was given but it is not a game install.
    #[error("{path} is not a game install: {reason}")]
    Invalid {
        /// The rejected path.
        path: PathBuf,
        /// What is missing.
        reason: String,
    },
    /// Nothing was given and no Steam library contains the game.
    #[error(
        "game install not found; pass --game-dir or set {GAME_DIR_ENV} (searched Steam libraries: {searched:?})"
    )]
    NotFound {
        /// Steam libraries that were checked.
        searched: Vec<PathBuf>,
    },
}

impl GameInstall {
    /// Finds the install: explicit path first, then `ABYSSAL_GAME_DIR`, then
    /// Steam libraries (all usual Steam folders, `libraryfolders.vdf`, the
    /// app manifest's folder name, and on Windows the registry). An explicit or environment path that is invalid is an
    /// error rather than silently falling back, so the user sees the problem.
    pub fn discover(explicit: Option<&Path>) -> Result<Self, DiscoveryError> {
        if let Some(path) = explicit {
            return Self::open(path, InstallSource::Explicit);
        }
        if let Some(path) = std::env::var_os(GAME_DIR_ENV).filter(|p| !p.is_empty()) {
            return Self::open(Path::new(&path), InstallSource::Environment);
        }
        let libraries = steam::library_folders();
        let candidates = libraries
            .iter()
            .map(|l| steam::game_dir_in(l))
            .chain(steam::registered_install_dirs());
        for candidate in candidates {
            if let Ok(install) = Self::open(&candidate, InstallSource::Steam) {
                return Ok(install);
            }
        }
        Err(DiscoveryError::NotFound {
            searched: libraries,
        })
    }

    /// Validates `path` as an install root. On macOS the game is inside a
    /// bundle; the bundle and the folder around it are accepted for it.
    pub fn open(path: &Path, source: InstallSource) -> Result<Self, DiscoveryError> {
        let inside = [IN_BUNDLE.to_owned(), format!("{BUNDLE}/{IN_BUNDLE}")];
        let real = { inside.iter().map(|i| path.join(i)) }
            .find(|p| !path.join(VANILLA_PACKAGE).is_file() && p.join(VANILLA_PACKAGE).is_file());
        let path = real.as_deref().unwrap_or(path);
        let invalid = |reason: &str| DiscoveryError::Invalid {
            path: path.to_path_buf(),
            reason: reason.to_owned(),
        };
        if !path.is_dir() {
            return Err(invalid("folder does not exist"));
        }
        if !path.join(VANILLA_PACKAGE).is_file() {
            return Err(invalid(&format!("{VANILLA_PACKAGE} is missing")));
        }
        let has_game_binary = ["Barotrauma.dll", "Barotrauma.exe", "Barotrauma"]
            .iter()
            .any(|name| path.join(name).is_file());
        if !has_game_binary {
            return Err(invalid("game executable (Barotrauma.dll) is missing"));
        }
        Ok(Self {
            root: path.to_path_buf(),
            source,
        })
    }

    /// Path of the core content package file.
    pub fn vanilla_package(&self) -> PathBuf {
        self.root.join(VANILLA_PACKAGE)
    }

    /// Folder for the user's local mods (inside the install).
    pub fn local_mods_dir(&self) -> PathBuf {
        self.root.join("LocalMods")
    }

    /// Where Steam puts the Workshop items its user has subscribed to: in the
    /// library the install lies in, else in any of this machine.
    pub fn steam_workshop_dirs(&self) -> Vec<PathBuf> {
        let libraries = match steam::library_of(&self.root) {
            Some(own) => vec![own],
            None => steam::library_folders(),
        };
        let dirs = libraries.iter().map(|l| steam::workshop_dir_in(l));
        dirs.filter(|d| d.is_dir()).collect()
    }

    /// Folder that holds DLC packages: inside the install, on macOS beside the
    /// game's bundle.
    pub fn dlc_dir(&self) -> PathBuf {
        let beside = bundle_of(&self.root).and_then(Path::parent);
        beside.unwrap_or(&self.root).join("DLC")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_in_a_bundle_of_macos() {
        let base = std::env::temp_dir().join(format!("abyssal-bundle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let folder = base.join("steamapps/common/Barotrauma");
        let inside = folder.join("Barotrauma.app/Contents/MacOS");
        std::fs::create_dir_all(inside.join("Content/ContentPackages")).unwrap();
        std::fs::write(inside.join(VANILLA_PACKAGE), "").unwrap();
        std::fs::write(inside.join("Barotrauma.dll"), "").unwrap();
        for path in [&folder, &folder.join("Barotrauma.app"), &inside] {
            let install = GameInstall::open(path, InstallSource::Explicit).unwrap();
            assert_eq!(install.root, inside);
            assert_eq!(install.dlc_dir(), folder.join("DLC"));
            assert!(
                install.steam_workshop_dirs().is_empty(),
                "nothing was downloaded"
            );
        }
        let items = base.join("steamapps/workshop/content/602960");
        std::fs::create_dir_all(&items).unwrap();
        let install = GameInstall::open(&folder, InstallSource::Steam).unwrap();
        assert_eq!(install.steam_workshop_dirs(), [items]);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn dlc_is_inside_an_install_without_a_bundle() {
        let install = GameInstall {
            root: PathBuf::from("/games/Barotrauma"),
            source: InstallSource::Explicit,
        };
        assert_eq!(install.dlc_dir(), Path::new("/games/Barotrauma/DLC"));
    }

    fn fake_install(dir: &Path) {
        std::fs::create_dir_all(dir.join("Content/ContentPackages")).unwrap();
        std::fs::write(dir.join(VANILLA_PACKAGE), "<contentpackage/>").unwrap();
        std::fs::write(dir.join("Barotrauma.dll"), "").unwrap();
    }

    #[test]
    fn accepts_a_valid_install_and_rejects_others() {
        let tmp = std::env::temp_dir().join(format!("abyssal-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(matches!(
            GameInstall::open(&tmp, InstallSource::Explicit),
            Err(DiscoveryError::Invalid { .. })
        ));
        fake_install(&tmp);
        let install = GameInstall::discover(Some(&tmp)).unwrap();
        assert_eq!(install.source, InstallSource::Explicit);
        assert!(install.vanilla_package().is_file());
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
