// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The original game's per-user data folder (saves, Workshop mods).

use std::path::PathBuf;

/// The original's user data folder, shared with Abyssal so saves and Workshop
/// mods carry over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginalUserData {
    /// Folder root, e.g. `~/.local/share/Daedalic Entertainment GmbH/Barotrauma`.
    pub root: PathBuf,
}

impl OriginalUserData {
    /// Default location for this OS: the platform's local data folder
    /// (`~/.local/share` on Linux, `%LocalAppData%` on Windows) plus the
    /// publisher and game folders. Returns `None` if the OS gives no data folder.
    pub fn locate() -> Option<Self> {
        dirs::data_local_dir().map(|base| Self {
            root: base.join("Daedalic Entertainment GmbH").join("Barotrauma"),
        })
    }

    /// Folder where the Workshop mods are installed.
    pub fn workshop_mods_dir(&self) -> PathBuf {
        self.root.join("WorkshopMods").join("Installed")
    }

    /// Whether the folder exists at all.
    pub fn exists(&self) -> bool {
        self.root.is_dir()
    }
}
