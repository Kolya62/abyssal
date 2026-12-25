// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Finding the Steam API library inside an install, by file name (ADR 0019). No check for whether
//! it is Valve's genuine file — an emulator replacement loads the same way.

use std::path::{Path, PathBuf};

/// A Steam API library found in an install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamLibrary {
    /// The library file's path.
    pub path: PathBuf,
    /// A hint that the install uses a Steam emulator (a `steam_settings` folder or a backed-up
    /// genuine library sits next to it). Informational only — Abyssal loads the library either
    /// way (ADR 0032).
    pub looks_like_emulator: bool,
}

/// The Steam library file names Abyssal looks for, most specific first, for the current platform.
#[must_use]
pub fn steam_library_file_names() -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        &["steam_api64.dll", "steam_api.dll"]
    } else if cfg!(target_os = "macos") {
        &["libsteam_api.dylib", "libsteam_api64.dylib"]
    } else {
        &["libsteam_api.so", "libsteam_api64.so"]
    }
}

/// Searches `install_dir` (and the handful of subfolders games put the library in) for the Steam
/// API library. Returns the first match, or `None` when the install ships none for this platform
/// (for example a Windows build on native Linux) — in which case Steam features are simply
/// unavailable and the no-Steam path applies.
#[must_use]
pub fn locate_steam_library(install_dir: &Path) -> Option<SteamLibrary> {
    let subdirs = [
        install_dir.to_path_buf(),
        install_dir.join("bin"),
        install_dir.join("Barotrauma_Data"),
        install_dir.join("Barotrauma_Data").join("Plugins"),
        install_dir.join("osx").join("bin"),
        install_dir.join("linux64"),
    ];
    for dir in &subdirs {
        for name in steam_library_file_names() {
            let path = dir.join(name);
            if path.is_file() {
                return Some(SteamLibrary {
                    looks_like_emulator: emulator_markers_present(dir),
                    path,
                });
            }
        }
    }
    None
}

/// Whether the usual Steam-emulator markers sit in `dir`.
fn emulator_markers_present(dir: &Path) -> bool {
    dir.join("steam_settings").is_dir()
        || dir.join("steam_appid.txt").is_file()
        || steam_library_file_names()
            .iter()
            .any(|n| dir.join(format!("{n}.bak")).exists())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("abyssal-steam-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finds_the_platform_library_and_flags_an_emulator() {
        let dir = scratch("emu");
        let lib_name = steam_library_file_names()[0];
        fs::write(dir.join(lib_name), b"not a real library").unwrap();
        fs::create_dir_all(dir.join("steam_settings")).unwrap();
        fs::write(dir.join(format!("{lib_name}.bak")), b"backup").unwrap();

        let found = locate_steam_library(&dir).expect("library not found");
        assert_eq!(found.path, dir.join(lib_name));
        assert!(found.looks_like_emulator);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn genuine_install_is_not_flagged_as_emulator() {
        let dir = scratch("genuine");
        let lib_name = steam_library_file_names()[0];
        fs::write(dir.join(lib_name), b"not a real library").unwrap();

        let found = locate_steam_library(&dir).expect("library not found");
        assert!(!found.looks_like_emulator);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_library_returns_none() {
        let dir = scratch("empty");
        assert!(locate_steam_library(&dir).is_none());
        fs::remove_dir_all(&dir).unwrap();
    }
}
