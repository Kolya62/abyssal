// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Background scan of the install's content packages for the Mods tab.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use abyssal_config::{ContentPackageList, StoredPackage};
use abyssal_content::{ContentPackage, EnabledSet, PackageOrigin, PackageRef, StoredList};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall, OriginalUserData};

/// One package row.
#[derive(Debug, Clone)]
pub struct PackageRow {
    /// Display name.
    pub name: String,
    /// Vanilla, DLC, local or Workshop.
    pub origin: PackageOrigin,
    /// Enabled (in Abyssal's stored list, or the original's config while
    /// there is none).
    pub enabled: bool,
    /// Position in the load order (0 = core, then the mod list from the top,
    /// after automatic ordering), if enabled.
    pub position: Option<usize>,
    /// Short hash.
    pub hash: String,
    /// Number of file entries.
    pub files: usize,
    /// The code in it.
    pub code: abyssal_content::ModCode,
    /// What the settings call it when its code may run.
    pub code_key: String,
    /// Reasons the original would refuse it.
    pub refused: Vec<String>,
    /// Warnings.
    pub warnings: Vec<String>,
}

/// Result of a scan.
#[derive(Debug, Clone, Default)]
pub struct ScanResult {
    /// Game version from Vanilla.
    pub game_version: Option<abyssal_core::GameVersion>,
    /// All packages.
    pub packages: Vec<PackageRow>,
    /// Folders that could not be read.
    pub unreadable: Vec<String>,
    /// Total files.
    pub files: usize,
    /// Notes from reading the enabled list (missing packages, order cycles).
    pub notes: Vec<String>,
    /// Text files of the enabled packages (core first), for the game's own
    /// labels of its settings.
    pub texts: Vec<abyssal_l10n::TextFile>,
}

impl ScanResult {
    /// Names of DLC packages found.
    pub fn dlc_names(&self) -> Vec<&str> {
        self.packages
            .iter()
            .filter(|p| p.origin == PackageOrigin::Dlc)
            .map(|p| p.name.as_str())
            .collect()
    }

    /// Number of packages the original would refuse.
    pub fn refused(&self) -> usize {
        self.packages
            .iter()
            .filter(|p| !p.refused.is_empty())
            .count()
    }
}

/// Converts the settings' stored mod list into the form `abyssal-content`
/// resolves (`abyssal-content` does not depend on `abyssal-config`).
pub fn stored_list(list: &ContentPackageList) -> StoredList {
    let reference = |p: &StoredPackage| PackageRef {
        path: p.path.clone(),
        name: p.name.clone(),
    };
    StoredList {
        core: reference(&list.core),
        regular: list.regular.iter().map(reference).collect(),
        auto_order: list.auto_order,
    }
}

/// The settings form of a mod list to store (inverse of [`stored_list`]).
pub fn to_settings(list: &StoredList) -> ContentPackageList {
    let stored = |r: &PackageRef| StoredPackage {
        path: r.path.clone(),
        name: r.name.clone(),
    };
    ContentPackageList {
        core: stored(&list.core),
        regular: list.regular.iter().map(stored).collect(),
        auto_order: list.auto_order,
    }
}

/// Starts a scan on a background thread. `stored` is the settings' mod list
/// (`None` = follow the original's `config_player.xml`).
pub fn start(
    install: GameInstall,
    extra_dirs: Vec<PathBuf>,
    stored: Option<StoredList>,
) -> Receiver<ScanResult> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _ = sender.send(scan(&install, &extra_dirs, stored.as_ref()));
    });
    receiver
}

/// Reads all packages of the install, on this thread.
pub(crate) fn scan(
    install: &GameInstall,
    extra_dirs: &[PathBuf],
    stored: Option<&StoredList>,
) -> ScanResult {
    let user = OriginalUserData::locate().filter(OriginalUserData::exists);
    let discovery = abyssal_content::discover(install, user.as_ref(), extra_dirs);
    let packages = &discovery.packages;
    let loaded = abyssal_content::load_package_files(
        packages,
        packages,
        &install.root,
        &CaseInsensitiveResolver::new(),
    );
    let enabled_set = EnabledSet::resolve(stored, &install.root, packages);
    let enabled: Vec<usize> = enabled_set
        .as_ref()
        .map(|e| e.in_priority_order().collect())
        .unwrap_or_default();
    let notes = enabled_set.map(|e| e.notes).unwrap_or_default();
    let all: Vec<&ContentPackage> = packages.iter().collect();
    let mut texts = Vec::new();
    for &index in &enabled {
        let Some(report) = loaded.iter().find(|r| r.package == index) else {
            continue;
        };
        for (entry, result) in &report.files {
            if entry.kind.eq_ignore_ascii_case("text")
                && let Ok(file) = result
                && let Some(doc) = &file.document
            {
                texts.push(abyssal_l10n::TextFile::from_element(&doc.root));
            }
        }
    }
    let rows = loaded
        .iter()
        .map(|report| {
            let pkg = &packages[report.package];
            let verdict = abyssal_content::assess(pkg, report, &all);
            PackageRow {
                name: pkg.name.clone(),
                origin: pkg.origin,
                enabled: enabled.contains(&report.package),
                position: enabled.iter().position(|&i| i == report.package),
                hash: report.hash.short(),
                files: report.files.len(),
                code: abyssal_content::ModCode::of(pkg),
                code_key: abyssal_content::code_key(pkg),
                refused: verdict.refused,
                warnings: verdict.warnings,
            }
        })
        .collect::<Vec<_>>();
    // Enabled packages first, in load order; the rest in discovery order.
    let mut rows = rows;
    rows.sort_by_key(|r| r.position.unwrap_or(usize::MAX));
    ScanResult {
        game_version: packages
            .iter()
            .find(|p| p.origin == PackageOrigin::Vanilla)
            .and_then(|p| p.game_version),
        files: rows.iter().map(|r| r.files).sum(),
        texts,
        notes,
        packages: rows,
        unreadable: discovery
            .problems
            .iter()
            .map(|p| format!("{}: {}", p.path.display(), p.error))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_conversion_round_trips() {
        let list = ContentPackageList {
            core: StoredPackage {
                path: Some("Content/ContentPackages/Vanilla.xml".into()),
                name: Some("Vanilla".into()),
            },
            regular: vec![StoredPackage {
                path: None,
                name: Some("Mod".into()),
            }],
            auto_order: false,
        };
        let refs = stored_list(&list);
        assert_eq!(refs.regular[0].name.as_deref(), Some("Mod"));
        assert!(!refs.auto_order);
        assert_eq!(to_settings(&refs), list);
    }
}
