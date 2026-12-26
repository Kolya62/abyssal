// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Finds a .NET runtime (ADR 0019, addendum): in the install, where `DOTNET_ROOT` says, beside the
//! program, or that of the system.

use std::path::{Path, PathBuf};

/// The version mods are built for.
const MAJOR: u32 = 8;

/// A runtime: the folder with its core library and all libraries of the framework.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The folder.
    pub folder: PathBuf,
}

/// The name of the runtime's own library on this system.
#[must_use]
pub fn core_library() -> &'static str {
    if cfg!(target_os = "windows") {
        "coreclr.dll"
    } else if cfg!(target_os = "macos") {
        "libcoreclr.dylib"
    } else {
        "libcoreclr.so"
    }
}

/// Where systems keep .NET.
fn system_folders() -> Vec<PathBuf> {
    let known: &[&str] = if cfg!(target_os = "windows") {
        &["C:\\Program Files\\dotnet"]
    } else {
        &[
            "/usr/lib/dotnet",
            "/usr/share/dotnet",
            "/usr/lib64/dotnet",
            "/usr/local/share/dotnet",
            // FreeBSD
            "/usr/local/dotnet",
            "/opt/dotnet",
        ]
    };
    known.iter().map(PathBuf::from).collect()
}

/// Whether the folder holds a whole runtime for this system.
fn whole(folder: &Path) -> bool {
    folder.join(core_library()).is_file() && folder.join("System.Private.CoreLib.dll").is_file()
}

/// The newest fitting runtime below a folder with .NET (`shared/Microsoft.NETCore.App/8.0.34`).
fn newest_below(root: &Path) -> Option<PathBuf> {
    let shared = root.join("shared").join("Microsoft.NETCore.App");
    let version = |path: &Path| -> Option<Vec<u32>> {
        let name = path.file_name()?.to_str()?;
        name.split('.').map(|part| part.parse().ok()).collect()
    };
    { std::fs::read_dir(shared).ok()?.flatten() }
        .map(|e| e.path())
        .filter_map(|p| Some((version(&p)?, p)))
        .filter(|(v, p)| v.first() == Some(&MAJOR) && whole(p))
        .max()
        .map(|(_, p)| p)
}

/// Finds a runtime: `install` is the game's folder, `beside` that of the program.
#[must_use]
pub fn find(install: &Path, beside: Option<&Path>) -> Option<Found> {
    let named = std::env::var_os("DOTNET_ROOT").map(PathBuf::from);
    let roots = named
        .into_iter()
        .chain(beside.map(|b| b.join("dotnet")))
        .chain(system_folders());
    let own = Some(install.to_owned()).filter(|i| whole(i));
    let folder = own.or_else(|| roots.into_iter().find_map(|r| newest_below(&r)))?;
    Some(Found { folder })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_fitting_one_is_taken() {
        let base = std::env::temp_dir().join(format!("abyssal-dotnet-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let make = |folder: &Path, library: &str| {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join(library), "").unwrap();
            std::fs::write(folder.join("System.Private.CoreLib.dll"), "").unwrap();
        };
        let shared = base.join("net/shared/Microsoft.NETCore.App");
        for version in ["6.0.36", "8.0.4", "8.0.34", "9.0.1", "8.0.99-preview"] {
            make(&shared.join(version), core_library());
        }
        std::fs::create_dir_all(shared.join("8.0.50")).unwrap();
        assert_eq!(newest_below(&base.join("net")), Some(shared.join("8.0.34")));
        // A runtime for another system does not count.
        let install = base.join("game");
        make(&install, "coreclr.other");
        assert!(!whole(&install));
        make(&install, core_library());
        assert_eq!(find(&install, None).unwrap().folder, install);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
